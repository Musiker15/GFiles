//! The triangles of a model, each by itself.

use crate::trouble::Trouble;
use serde::{Deserialize, Serialize};

/// The most triangles that are drawn. Of a model with more only its [`Facts`] are given.
pub const MOST_TRIANGLES: usize = 5_000_000;

/// Three corners, each with where it is to the right, to the back and up.
pub(crate) type Triangle = [[f32; 3]; 3];
/// Red, green and blue.
pub(crate) type Color = [u8; 3];

/// What a length of one in the file stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    /// A thousandth of a millimeter.
    Micron,
    /// A millimeter.
    Millimeter,
    /// A centimeter.
    Centimeter,
    /// An inch.
    Inch,
    /// A foot.
    Foot,
    /// A meter.
    Meter,
}

impl Unit {
    /// Its sign, which is the same in every language.
    #[must_use]
    pub fn sign(self) -> &'static str {
        match self {
            Self::Micron => "µm",
            Self::Millimeter => "mm",
            Self::Centimeter => "cm",
            Self::Inch => "in",
            Self::Foot => "ft",
            Self::Meter => "m",
        }
    }
}

/// What is known of a model.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    /// How many triangles it has.
    pub triangles: u64,
    /// How wide, deep and high it is.
    pub size: [f64; 3],
    /// What it is measured in, for the kinds that say so.
    pub unit: Option<Unit>,
}

/// A model that was read.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// What is known of it.
    pub facts: Facts,
    /// Its triangles, in a ball of radius one around the middle. None for one with more than [`MOST_TRIANGLES`].
    pub(crate) triangles: Vec<Triangle>,
    /// The color of each. Empty for a model without colors, and none for a triangle without one.
    pub(crate) colors: Vec<Option<Color>>,
}

impl Model {
    /// A model of these `triangles`, each corner with where it is to the right, to the back and up.
    ///
    /// # Errors
    ///
    /// When there are none.
    pub fn of(triangles: &[[[f64; 3]; 3]], unit: Option<Unit>) -> Result<Self, Trouble> {
        let mut soup = Soup::default();
        for &triangle in triangles {
            soup.add(triangle, None);
        }
        soup.finish(unit)
    }

    /// Whether there is something to draw.
    #[must_use]
    pub fn is_drawn(&self) -> bool {
        !self.triangles.is_empty()
    }
}

/// Triangles as they are read, one after the other.
#[derive(Debug, Default)]
pub(crate) struct Soup {
    /// Where the first corner is. The others are kept by how far they are from it, as a model of a town can be far away
    /// from its zero, where such small numbers don't tell its houses apart.
    origin: Option<[f64; 3]>,
    low: [f64; 3],
    high: [f64; 3],
    count: u64,
    triangles: Vec<Triangle>,
    colors: Vec<Option<Color>>,
}

impl Soup {
    /// Takes in a triangle. One that is nowhere is left out.
    pub(crate) fn add(&mut self, corners: [[f64; 3]; 3], color: Option<Color>) {
        // What is beyond this is no length of anything, and its square is too long for the smaller numbers.
        if corners.iter().flatten().any(|at| !at.is_finite() || at.abs() > 1e15) {
            return;
        }
        let origin = *self.origin.get_or_insert_with(|| {
            (self.low, self.high) = ([f64::MAX; 3], [f64::MIN; 3]);
            corners[0]
        });
        for corner in &corners {
            for (axis, at) in corner.iter().enumerate() {
                self.low[axis] = self.low[axis].min(*at);
                self.high[axis] = self.high[axis].max(*at);
            }
        }
        self.count += 1;
        if self.count > MOST_TRIANGLES as u64 {
            (self.triangles, self.colors) = (Vec::new(), Vec::new());
            return;
        }
        if color.is_some() && self.colors.is_empty() {
            self.colors.resize(self.triangles.len(), None);
        }
        if color.is_some() || !self.colors.is_empty() {
            self.colors.push(color);
        }
        self.triangles.push(corners.map(|corner| {
            let [x, y, z] = corner;
            [x - origin[0], y - origin[1], z - origin[2]].map(small)
        }));
    }

    /// The model that they are.
    ///
    /// # Errors
    ///
    /// When there are none.
    pub(crate) fn finish(mut self, unit: Option<Unit>) -> Result<Model, Trouble> {
        let origin = self.origin.ok_or(Trouble::Empty)?;
        let size = [0, 1, 2].map(|axis| self.high[axis] - self.low[axis]);
        let middle = [0, 1, 2].map(|axis| small(f64::midpoint(self.low[axis], self.high[axis]) - origin[axis]));
        let far = |corner: &[f32; 3]| {
            let from = [0, 1, 2].map(|axis| corner[axis] - middle[axis]);
            from[0].mul_add(from[0], from[1].mul_add(from[1], from[2] * from[2]))
        };
        let radius = self.triangles.iter().flatten().map(far).fold(0_f32, f32::max).sqrt();
        // All its corners are in one place.
        if self.count <= MOST_TRIANGLES as u64 && !(radius > 0. && radius.is_finite()) {
            return Err(Trouble::Empty);
        }
        for corner in self.triangles.iter_mut().flatten() {
            *corner = [0, 1, 2].map(|axis| (corner[axis] - middle[axis]) / radius);
        }
        let facts = Facts {
            triangles: self.count,
            size,
            unit,
        };
        Ok(Model {
            facts,
            triangles: self.triangles,
            colors: self.colors,
        })
    }
}

/// `at` as the smaller number that is drawn with.
#[expect(clippy::cast_possible_truncation, reason = "as near as such a number can be")]
fn small(at: f64) -> f32 {
    at as f32
}

/// A corner of a file in which the second number is up, as in OBJ and glTF.
pub(crate) fn stood_up([x, y, z]: [f64; 3]) -> [f64; 3] {
    [x, -z, y]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_far_from_its_zero_keeps_its_shape() {
        let far = [5e6, 6e6, 100.];
        let at = |x: f64, y: f64| [far[0] + x, far[1] + y, far[2]];
        let model = Model::of(&[[at(0., 0.), at(0.25, 0.), at(0., 0.5)]], None).unwrap();
        assert_eq!(model.facts.size, [0.25, 0.5, 0.]);
        let [a, b, c] = model.triangles[0];
        assert!(
            (b[0] - a[0]) * 2. - (c[1] - a[1]) < 1e-6 && b[0] > a[0],
            "{a:?} {b:?} {c:?}"
        );
        let longest = [a, b, c]
            .iter()
            .map(|at| at[0].hypot(at[1]).hypot(at[2]))
            .fold(0., f32::max);
        assert!((longest - 1.).abs() < 1e-6);
    }

    #[test]
    fn colors_start_with_the_first_that_has_one_and_what_is_nowhere_is_left_out() {
        let mut soup = Soup::default();
        let one = [[0.; 3], [1., 0., 0.], [0., 1., 0.]];
        soup.add(one, None);
        soup.add([[f64::NAN; 3]; 3], None);
        soup.add([[0.; 3], [1e300, 0., 0.], [0., 1., 0.]], None);
        soup.add(one, Some([1, 2, 3]));
        soup.add(one, None);
        let model = soup.finish(Some(Unit::Meter)).unwrap();
        assert_eq!(model.facts.triangles, 3);
        assert_eq!(model.colors, [None, Some([1, 2, 3]), None]);
        assert_eq!(Model::of(&[], None), Err(Trouble::Empty));
        assert_eq!(Model::of(&[[[4.; 3]; 3]], None), Err(Trouble::Empty), "a point");
    }

    #[test]
    fn of_a_model_with_too_many_triangles_only_the_facts_are_kept() {
        let mut soup = Soup::default();
        for _ in 0..=MOST_TRIANGLES {
            soup.add([[0.; 3], [1., 0., 0.], [0., 1., 2.]], Some([0; 3]));
        }
        let model = soup.finish(None).unwrap();
        assert_eq!((model.facts.triangles, model.facts.size), (5_000_001, [1., 1., 2.]));
        assert!(!model.is_drawn() && model.colors.is_empty());
    }
}
