//! Draws a model on the CPU, with as many threads as there are.
//!
//! Each pixel keeps the triangle that is nearest to whoever looks, with how near it is, in one number. The smaller one wins,
//! so the threads can draw all over each other's triangles and still get the same picture.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "from places to pixels, all of which are cut to the picture before"
)]

use crate::soup::{Color, Model, Triangle};
use rayon::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::ops::Range;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// How far away from the middle of the model, which has a radius of one, it is looked at from.
const AWAY: f32 = 4.;
/// How large a ball of radius one looks from there: a little larger than from far away.
const LOOKS: f32 = 1.033;
/// The part of the picture that the model fills.
const FILLS: f32 = 0.92;
/// Where the light comes from: over the left shoulder.
const LIGHT: [f32; 3] = [-0.35, 0.45, 0.821];
/// How bright what is turned away from the light still is.
const DIM: f32 = 0.28;
/// How many triangles a thread takes at once.
const SHARE: usize = 4096;
/// After so many pixels a thread looks whether the picture is still waited for.
const LOOKS_AFTER: usize = 1 << 20;
/// No more pixels are looked at for a picture. A model has to have hundreds of layers for that, all of them as large as the
/// picture. It isn't drawn to its end then, as a small file could keep the PC busy for minutes ([`Picture::is_whole`]).
const MOST_WORK: u64 = 8 << 30;
/// In rows longer than this it is worked out which pixels a triangle can have.
const LONG_ROW: usize = 8;
/// The longest side of a picture.
const LONGEST: u32 = 8192;
/// No triangle.
const NOTHING: u64 = u64::MAX;

/// The threads that draw, one less than there are processors: what else goes on has its own. None if they can't start, and
/// the thread that asks draws alone.
static THREADS: LazyLock<Option<rayon::ThreadPool>> = LazyLock::new(|| {
    let all = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    rayon::ThreadPoolBuilder::new()
        .num_threads(all.saturating_sub(1).max(1))
        .thread_name(|nth| format!("model-draw-{nth}"))
        .build()
        .ok()
});

/// From where a model is looked at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// How far it is turned around its height.
    pub turn: f32,
    /// How far down one looks on it: from below at minus a quarter of a turn, from above at a quarter.
    pub tilt: f32,
    /// How much larger it is than when all of it is seen.
    pub zoom: f32,
    /// How far its middle is from that of the picture, in parts of the picture's shorter side.
    pub middle: [f32; 2],
}

impl Default for View {
    /// From the front, a little from the right and from above.
    fn default() -> Self {
        Self {
            turn: -0.6,
            tilt: 0.45,
            zoom: 1.,
            middle: [0.; 2],
        }
    }
}

impl View {
    /// The smallest and the largest [`zoom`](Self::zoom).
    pub const ZOOMS: (f32, f32) = (0.2, 60.);

    /// Turned by parts of a whole turn to the right and down.
    #[must_use]
    pub fn turned(mut self, right: f32, down: f32) -> Self {
        self.turn = (self.turn + right * TAU) % TAU;
        self.tilt = down.mul_add(TAU, self.tilt).clamp(-FRAC_PI_2, FRAC_PI_2);
        self
    }

    /// So many times as large, while what is at the place `at` stays there. It is given as [`middle`](Self::middle) is.
    #[must_use]
    pub fn zoomed(mut self, times: f32, at: [f32; 2]) -> Self {
        let (least, most) = Self::ZOOMS;
        let zoom = (self.zoom * times).clamp(least, most);
        let times = zoom / self.zoom;
        self.zoom = zoom;
        // As far away that the model is out of the picture it needn't be.
        let far = FILLS / 2. * zoom + 0.25;
        self.middle = [0, 1].map(|axis| (self.middle[axis] - at[axis]).mul_add(times, at[axis]).clamp(-far, far));
        self
    }
}

/// A drawn model: blue, green, red and how much hides what is behind.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    /// How many pixels wide it is.
    pub width: u32,
    /// How many it is high.
    pub height: u32,
    /// Four numbers for each.
    pub pixels: Vec<u8>,
    /// Whether all triangles were drawn. A model can have too many large ones for that.
    pub is_whole: bool,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({} x {})", self.width, self.height)
    }
}

/// Where the corners of a model come to in a picture.
struct Camera {
    /// What is to the right, up and to whoever looks.
    axes: [[f32; 3]; 3],
    scale: f32,
    middle: [f32; 2],
}

impl Camera {
    fn new(view: &View, width: f32, height: f32) -> Self {
        let (sin_turn, cos_turn) = view.turn.sin_cos();
        let (sin_tilt, cos_tilt) = view.tilt.sin_cos();
        let short = width.min(height);
        Self {
            axes: [
                [cos_turn, -sin_turn, 0.],
                [sin_turn * sin_tilt, cos_turn * sin_tilt, cos_tilt],
                [-sin_turn * cos_tilt, -cos_turn * cos_tilt, sin_tilt],
            ],
            scale: short / 2. * FILLS / LOOKS * view.zoom * AWAY,
            middle: [
                view.middle[0].mul_add(short, width / 2.),
                view.middle[1].mul_add(short, height / 2.),
            ],
        }
    }

    /// `way` as whoever looks has it: to the right, up, and to them.
    fn turned(&self, way: [f32; 3]) -> [f32; 3] {
        self.axes
            .map(|axis| axis[0] * way[0] + axis[1] * way[1] + axis[2] * way[2])
    }

    /// The pixel that a corner is at, and how near it is. That grows evenly along a line in the picture.
    fn seen(&self, corner: [f32; 3]) -> [f32; 3] {
        let [right, up, near] = self.turned(corner);
        let near = 1. / (AWAY - near);
        [
            (right * near).mul_add(self.scale, self.middle[0]),
            (-up * near).mul_add(self.scale, self.middle[1]),
            near,
        ]
    }
}

impl Model {
    /// Draws it as seen from `view`, `plain` where it has no color, on nothing. `fine` pictures have smooth edges and take
    /// longer. None once it no longer `goes_on`, and for a picture without a size.
    #[must_use]
    pub fn draw(
        &self,
        view: &View,
        size: (u32, u32),
        plain: [u8; 3],
        fine: bool,
        goes_on: impl Fn() -> bool + Sync,
    ) -> Option<Picture> {
        let draw = || self.draw_here(view, size, (plain, fine), MOST_WORK, &goes_on);
        THREADS.as_ref().map_or_else(draw, |threads| threads.install(draw))
    }

    fn draw_here(
        &self,
        view: &View,
        (width, height): (u32, u32),
        (plain, fine): ([u8; 3], bool),
        most_work: u64,
        goes_on: &(impl Fn() -> bool + Sync),
    ) -> Option<Picture> {
        let (width, height) = (width.min(LONGEST), height.min(LONGEST));
        if width == 0 || height == 0 {
            return None;
        }
        // Each pixel is made of so many a side.
        let each = if fine && u64::from(width) * u64::from(height) <= 8 << 20 {
            2
        } else {
            1_usize
        };
        let (wide, high) = (width as usize * each, height as usize * each);
        let camera = Camera::new(view, wide as f32, high as f32);
        let nearest: Vec<AtomicU64> = std::iter::repeat_with(|| AtomicU64::new(NOTHING))
            .take(wide * high)
            .collect();
        let (work, is_enough) = (AtomicU64::new(0), AtomicBool::new(false));
        // So many pixels more were looked at: whether that is enough.
        let looked_at = |pixels: usize| {
            let before = work.fetch_add(pixels as u64, Ordering::Relaxed);
            if before + pixels as u64 > most_work || !goes_on() {
                is_enough.store(true, Ordering::Relaxed);
            }
        };
        self.triangles
            .par_chunks(SHARE)
            .enumerate()
            .for_each(|(share, triangles)| {
                let mut pixels = 0;
                for (at, triangle) in triangles.iter().enumerate() {
                    if at == 0 || pixels > LOOKS_AFTER {
                        looked_at(std::mem::take(&mut pixels));
                    }
                    if is_enough.load(Ordering::Relaxed) {
                        return;
                    }
                    let number = (share * SHARE + at) as u64;
                    let corners = triangle.map(|corner| camera.seen(corner));
                    pixels += place(corners, number, &nearest, (wide, high));
                }
                looked_at(pixels);
            });
        if !goes_on() {
            return None;
        }
        let mut pixels = vec![0; width as usize * height as usize * 4];
        pixels
            .par_chunks_mut(width as usize * 4)
            .enumerate()
            .for_each(|(row, line)| {
                // Next to each other it is mostly the same one.
                let mut last = (NOTHING, [0.; 3]);
                let mut color_of = |at: usize| {
                    let number = nearest.get(at).map_or(NOTHING, |cell| cell.load(Ordering::Relaxed)) & 0xFFFF_FFFF;
                    if number == NOTHING & 0xFFFF_FFFF {
                        return None;
                    }
                    if last.0 != number {
                        last = (number, self.lit(number as usize, plain, &camera));
                    }
                    Some(last.1)
                };
                for (column, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let (mut sum, mut hit) = ([0.; 3], 0.);
                    for down in 0..each {
                        for right in 0..each {
                            if let Some(color) = color_of((row * each + down) * wide + column * each + right) {
                                sum = [0, 1, 2].map(|part| sum[part] + color[part]);
                                hit += 1.;
                            }
                        }
                    }
                    let all = (each * each) as f32;
                    let part = |sum: f32| (sum / f32::max(hit, 1.)).round() as u8;
                    *pixel = [
                        part(sum[2]),
                        part(sum[1]),
                        part(sum[0]),
                        (hit / all * 255.).round() as u8,
                    ];
                }
            });
        Some(Picture {
            width,
            height,
            pixels,
            is_whole: !is_enough.into_inner(),
        })
    }

    /// The color of the triangle number `at` in the light: red, green and blue.
    fn lit(&self, at: usize, plain: Color, camera: &Camera) -> [f32; 3] {
        let Some([first, second, third]) = self.triangles.get(at) else {
            return [0.; 3];
        };
        let from_first = |corner: &[f32; 3]| [0, 1, 2].map(|axis| corner[axis] - first[axis]);
        let (one, other) = (from_first(second), from_first(third));
        let across = |up: usize, down: usize| one[up] * other[down] - one[down] * other[up];
        let way = camera.turned([across(1, 2), across(2, 0), across(0, 1)]);
        let long = way[0].hypot(way[1]).hypot(way[2]);
        // Files don't agree on which side of a triangle is its front, so both are.
        let side = if way[2] < 0. { -1. } else { 1. };
        let to_light = if long > 0. {
            (way[0] * LIGHT[0] + way[1] * LIGHT[1] + way[2] * LIGHT[2]) * side / long
        } else {
            1.
        };
        let bright = to_light.max(0.).mul_add(1. - DIM, DIM);
        let color = self.colors.get(at).copied().flatten().unwrap_or(plain);
        color.map(|part| f32::from(part) * bright)
    }
}

/// So much more than the triangle is drawn, for no gap to be between two of them.
const HAIR: f32 = 1e-4;

/// Those of `columns` that a triangle can have in the row whose middle is at `below`, and a few beside them. Of a long thin one
/// that goes across the picture, that is a small part. `shares` is how the shares of two of its corners grow.
fn within(columns: Range<usize>, below: f32, shares: [(f32, f32, f32); 2]) -> Range<usize> {
    let [a, b] = shares.map(|(down, across, zero)| (down, across.mul_add(below, zero)));
    let (mut from, mut to) = (columns.start as f32, columns.end as f32);
    for (grows, start) in [a, b, (-a.0 - b.0, 1. - a.1 - b.1)] {
        // Where the share is as small as it may be.
        let end = (-HAIR - start) / grows;
        if grows > 0. {
            from = from.max(end - 3.);
        } else if grows < 0. {
            to = to.min(end + 3.);
        }
    }
    from as usize..(to as usize).max(from as usize)
}

/// Puts the triangle `number`, whose corners are at these places, where it is nearer than what is there: how many pixels it
/// took to look at.
fn place([a, b, c]: Triangle, number: u64, nearest: &[AtomicU64], (wide, high): (usize, usize)) -> usize {
    let least = |axis: usize| a[axis].min(b[axis]).min(c[axis]);
    let most = |axis: usize| a[axis].max(b[axis]).max(c[axis]);
    // The middle of a pixel counts, which is half a pixel in.
    let first = |axis: usize| (least(axis) - 0.5).ceil().max(0.) as usize;
    let until = |axis: usize, end: usize| (most(axis) - 0.5).floor().min(end as f32 - 1.);
    let (right, bottom) = (until(0, wide), until(1, high));
    if right < 0. || bottom < 0. {
        return 0;
    }
    let twice = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    // It is seen from its edge, or too thin to have the middle of a pixel.
    if twice.abs() < 1e-12 || !twice.is_finite() {
        return 0;
    }
    // How much of a corner there is at a place: one at the corner itself, none at the side opposite, and in between evenly.
    let share = |from: [f32; 3], to: [f32; 3]| {
        let (down, across) = ((from[1] - to[1]) / twice, (to[0] - from[0]) / twice);
        (down, across, -(down * from[0] + across * from[1]))
    };
    let (of_a, of_b) = (share(b, c), share(c, a));
    let (rows, columns) = (first(1)..bottom as usize + 1, first(0)..right as usize + 1);
    let mut looked_at = rows.len();
    for row in rows {
        let below = row as f32 + 0.5;
        let columns = if columns.len() > LONG_ROW {
            within(columns.clone(), below, [of_a, of_b])
        } else {
            columns.clone()
        };
        looked_at += columns.len();
        for column in columns {
            let beside = column as f32 + 0.5;
            let at = |(down, across, zero): (f32, f32, f32)| down.mul_add(beside, across.mul_add(below, zero));
            let (in_a, in_b) = (at(of_a), at(of_b));
            let in_c = 1. - in_a - in_b;
            if in_a < -HAIR || in_b < -HAIR || in_c < -HAIR {
                continue;
            }
            let near = in_a.mul_add(a[2], in_b.mul_add(b[2], in_c * c[2]));
            // From one to none, as the nearest that anything can be is one away from the edge of the ball.
            let far = (1. - near * (AWAY - 1.)).clamp(0., 1.);
            let key = (u64::from((far * 4_294_967_000.0) as u32) << 32) | number;
            if let Some(cell) = nearest.get(row * wide + column)
                && key < cell.load(Ordering::Relaxed)
            {
                cell.fetch_min(key, Ordering::Relaxed);
            }
        }
    }
    looked_at
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const GRAY: [u8; 3] = [200; 3];

    fn square(x: f64, side: f64) -> [[[f64; 3]; 3]; 2] {
        // Upright, across to the right and up, at `x` to the back.
        let at = |right: f64, up: f64| [right * side, x, up * side];
        [
            [at(-1., -1.), at(1., -1.), at(1., 1.)],
            [at(-1., -1.), at(1., 1.), at(-1., 1.)],
        ]
    }

    const FRONT: View = View {
        turn: 0.,
        tilt: 0.,
        zoom: 1.,
        middle: [0.; 2],
    };

    fn pixel(picture: &Picture, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * picture.width + x) * 4) as usize;
        picture.pixels[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn what_is_in_front_hides_what_is_behind_from_either_side() {
        let mut model = Model::of(&[square(-1., 0.5), square(1., 1.)].concat(), None).unwrap();
        model.colors = [[255, 0, 0], [0, 0, 255]].map(|color| [Some(color); 2]).concat();
        let red = |[blue, _, red, _]: [u8; 4]| red > 100 && blue == 0;
        let front = model.draw(&FRONT, (100, 100), GRAY, false, || true).unwrap();
        assert!(red(pixel(&front, 50, 50)), "the small one is in front");
        assert!(
            !red(pixel(&front, 50, 30)) && pixel(&front, 50, 30)[0] > 100,
            "and the other around it"
        );
        assert_eq!(pixel(&front, 1, 1), [0; 4]);
        let back = model
            .draw(&FRONT.turned(0.5, 0.), (100, 100), GRAY, false, || true)
            .unwrap();
        assert!(!red(pixel(&back, 50, 50)));
    }

    #[test]
    fn up_is_up_and_right_is_right_however_it_is_turned() {
        // A mark at the top right, seen from the front.
        let mut triangles = square(0., 1.).to_vec();
        triangles.push([[0.6, -0.1, 0.6], [1., -0.1, 0.6], [1., -0.1, 1.]]);
        let mut model = Model::of(&triangles, None).unwrap();
        model.colors = vec![None, None, Some([255, 0, 0])];
        let where_is = |view: View| {
            let picture = model.draw(&view, (100, 100), [0, 200, 0], false, || true).unwrap();
            let marks = (0..100).flat_map(|y| (0..100).map(move |x| (x, y)));
            let marks: Vec<_> = marks.filter(|&(x, y)| pixel(&picture, x, y)[2] > 60).collect();
            let count = u32::try_from(marks.len()).unwrap().max(1);
            let sum = marks.iter().fold((0, 0), |sum, at| (sum.0 + at.0, sum.1 + at.1));
            (sum.0 / count, sum.1 / count)
        };
        let (x, y) = where_is(FRONT);
        assert!(x > 65 && y < 35, "{x} {y}");
        // The model follows the mouse: to the right, what is in front goes to the right.
        let mut ahead = Model::of(&[square(-1., 0.2), square(1., 0.2)].concat(), None).unwrap();
        ahead.colors = [Some([255, 0, 0]), None].map(|color| [color; 2]).concat();
        let picture = ahead
            .draw(&FRONT.turned(0.1, 0.), (100, 100), [0, 200, 0], false, || true)
            .unwrap();
        let reds: Vec<u32> = (0..100).filter(|&x| pixel(&picture, x, 50)[2] > 60).collect();
        assert!(reds.iter().all(|&x| x > 50) && !reds.is_empty(), "{reds:?}");
        // Dragged down, more of its top is seen: what is in front goes down.
        let picture = ahead
            .draw(&FRONT.turned(0., 0.1), (100, 100), [0, 200, 0], false, || true)
            .unwrap();
        let reds: Vec<u32> = (0..100).filter(|&y| pixel(&picture, 50, y)[2] > 60).collect();
        assert!(reds.iter().all(|&y| y > 50) && !reds.is_empty(), "{reds:?}");
    }

    #[test]
    fn two_triangles_of_a_side_have_no_gap_and_all_of_it_is_in_the_picture() {
        let model = Model::of(&square(0., 1.), None).unwrap();
        for step in 0..40_u8 {
            let view = FRONT.turned(f32::from(step) / 200., f32::from(step) / 300.);
            let picture = model.draw(&view, (120, 90), GRAY, true, || true).unwrap();
            for y in 0..90 {
                let hit: Vec<u32> = (0..120).filter(|&x| pixel(&picture, x, y)[3] > 0).collect();
                if let (Some(first), Some(last)) = (hit.first(), hit.last()) {
                    assert_eq!(hit.len() as u32, last - first + 1, "a gap in line {y} of step {step}");
                    assert!(y > 0 && y < 89 && *first > 0 && *last < 119, "cut off in step {step}");
                }
            }
        }
    }

    #[test]
    fn zooming_keeps_the_place_under_the_pointer_and_tilting_ends_at_the_top() {
        let view = FRONT.zoomed(4., [0.2, -0.1]);
        assert!((view.zoom - 4.).abs() < 1e-6);
        // What was in the middle is three times as far from there as it was.
        assert!(
            (view.middle[0] + 0.6).abs() < 1e-6 && (view.middle[1] - 0.3).abs() < 1e-6,
            "{view:?}"
        );
        let back = view.zoomed(0.25, [0.2, -0.1]);
        assert!(back.middle.iter().all(|at| at.abs() < 1e-6), "{back:?}");
        assert!((FRONT.zoomed(1e9, [0.; 2]).zoom - View::ZOOMS.1).abs() < 1e-3);
        assert!((FRONT.turned(0., 5.).tilt - TAU / 4.).abs() < 1e-6);
    }

    #[test]
    fn a_picture_nobody_waits_for_isnt_made() {
        let model = Model::of(&square(0., 1.), None).unwrap();
        assert_eq!(model.draw(&FRONT, (10, 10), GRAY, true, || false), None);
        assert_eq!(model.draw(&FRONT, (0, 10), GRAY, true, || true), None);
    }

    /// Numbers that are different each time and the same in each run.
    fn some_numbers() -> impl FnMut() -> f32 {
        let mut seed = 7_u32;
        move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 65_536.
        }
    }

    #[test]
    fn a_row_has_all_pixels_of_the_triangle_and_few_others() {
        let (wide, high) = (300_usize, 200_usize);
        let mut some = some_numbers();
        for nth in 0..600 {
            // Every third is long and thin, and they reach over the edges.
            let mut corner = || [some().mul_add(400., -50.), some().mul_add(300., -50.), 0.3];
            let mut corners = [corner(), corner(), corner()];
            if nth % 3 == 0 {
                corners[2] = [corners[1][0] + 1.5, corners[1][1] + 0.7, 0.3];
            }
            let nearest: Vec<_> = std::iter::repeat_with(|| AtomicU64::new(NOTHING))
                .take(wide * high)
                .collect();
            let looked_at = place(corners, 1, &nearest, (wide, high));
            let mut hits = 0;
            for (at, cell) in nearest.iter().enumerate() {
                let (beside, below) = ((at % wide) as f32 + 0.5, (at / wide) as f32 + 0.5);
                // On which side of each edge it is, and how far.
                let sides = [0, 1, 2].map(|nth| {
                    let (from, to) = (corners[nth], corners[(nth + 1) % 3]);
                    (to[0] - from[0]) * (below - from[1]) - (to[1] - from[1]) * (beside - from[0])
                });
                let is_hit = cell.load(Ordering::Relaxed) != NOTHING;
                hits += usize::from(is_hit);
                // Right at an edge it can be either.
                let inside = sides.iter().all(|side| *side > 0.5) || sides.iter().all(|side| *side < -0.5);
                assert!(is_hit || !inside, "{beside} {below} of {corners:?}");
            }
            assert!(looked_at <= hits + high * 16, "{looked_at} pixels for {hits}");
        }
    }

    #[test]
    fn a_picture_says_when_it_isnt_whole() {
        let model = Model::of(&square(0., 1.).repeat(100), None).unwrap();
        let draw = |most| {
            model
                .draw_here(&FRONT, (100, 100), (GRAY, false), most, &|| true)
                .unwrap()
        };
        assert!(draw(MOST_WORK).is_whole);
        assert!(!draw(20_000).is_whole);
    }

    /// A few bytes can say that one large thing is there a million times.
    #[test]
    fn many_layers_are_left_when_nobody_waits_for_them() {
        let model = Model::of(&square(0., 1.).repeat(100_000), None).unwrap();
        let start = std::time::Instant::now();
        let goes_on = || start.elapsed().as_millis() < 100;
        assert_eq!(
            model.draw(&FRONT.zoomed(9., [0.; 2]), (1000, 800), GRAY, false, goes_on),
            None
        );
        let took = start.elapsed();
        assert!(took.as_secs() < 5, "it went on for {took:?}");
    }

    /// How long it takes, to be read by a person: `cargo test -p fg-models --release -- --ignored --nocapture`.
    #[test]
    #[ignore = "measures"]
    fn how_long_a_large_one_takes() {
        let side = 1000_u32;
        let at = |x: u32, y: u32| {
            let (x, y) = (f64::from(x) / f64::from(side), f64::from(y) / f64::from(side));
            [x, y, (x * 20.).sin() * (y * 20.).cos() * 0.1]
        };
        let squares = (0..side).flat_map(|x| (0..side).map(move |y| (x, y)));
        let triangles: Vec<_> = squares
            .flat_map(|(x, y)| {
                let [a, b, c, d] = [at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1)];
                [[a, b, c], [b, d, c]]
            })
            .collect();
        let model = Model::of(&triangles, None).unwrap();
        for fine in [false, true] {
            let now = std::time::Instant::now();
            let _ = model.draw(&View::default(), (1600, 1200), GRAY, fine, || true);
            println!("{} triangles, fine {fine}: {:?}", triangles.len(), now.elapsed());
        }
    }
}
