//! The Photos view: pictures and videos side by side, each in its own shape; what one looks at stays where it is while the
//! shapes become known; and the keyboard, the pointer and the zoom do there what they do in the grid.

use super::*;
use crate::components::row_facts::fake::Media;
use crate::components::row_facts::{self, MediaSource};
use crate::explorer::tags;
use glint_core::props::{Known, Said};
use glint_model::entries::{FileEntry, MediaFacts};
use glint_model::grid::TileSize;
use glint_model::props::PropId;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// How wide and how high the photos of the tests are, by turns.
const SIZES: [(u16, u16); 5] = [(1500, 1000), (800, 1200), (1000, 1000), (1920, 1080), (3000, 1000)];

fn name(n: usize) -> String {
    format!("p{n:04}.jpg")
}

/// `C:\x` with `count` photos, and `C:\y` with a few others.
fn photos(count: usize) -> FakeDisk {
    let disk = FakeDisk::new();
    let photo = |dir: &str, n: usize| file(dir, &name(n), 2_000, 1);
    disk.folder("C:\\x", (0..count).map(|n| photo("C:\\x", n)).collect());
    disk.folder("C:\\y", (0..9).map(|n| photo("C:\\y", n)).collect());
    disk
}

/// Files that say of themselves how large the photos in them are.
fn that_say_so(count: usize) -> Arc<Media> {
    let paths: Vec<String> = (0..count).map(|n| format!("C:\\x\\{}", name(n))).collect();
    let facts = |n: usize| {
        let (width, height) = SIZES[n % SIZES.len()];
        MediaFacts {
            width: Some(width.into()),
            height: Some(height.into()),
            ..MediaFacts::default()
        }
    };
    Media::with(
        paths
            .iter()
            .enumerate()
            .map(|(n, path)| (path.as_str(), facts(n)))
            .collect(),
    )
}

/// What Windows makes of the first `count` photos: small pictures in the shapes of theirs.
fn pictures(count: usize) -> Rc<Fake> {
    let thumbs = plain();
    for n in 0..count {
        let (width, height) = SIZES[n % SIZES.len()];
        let small = |side: u16| u32::from(side) * 240 / u32::from(width.max(height));
        let picture = answer(small(width), small(height), [9, 9, 9, 255], true, Origin::Made);
        let path = format!("C:\\x\\{}", name(n));
        thumbs.answers.borrow_mut().insert(path, picture);
    }
    thumbs
}

/// `C:\x` of `disk`, shown as photos.
fn wall(cx: &mut TestAppContext, disk: &FakeDisk, says: Arc<dyn MediaSource>, thumbs: Rc<Fake>) -> Env {
    cx.update(|cx| row_facts::init_with(cx, says));
    let mut env = env(cx, disk, thumbs);
    env.show(ViewMode::Photos);
    env
}

/// `C:\x` with `count` photos whose files say how large they are.
fn wall_of(cx: &mut TestAppContext, count: usize) -> Env {
    wall(cx, &photos(count), that_say_so(count), pictures(count))
}

impl Env {
    fn plan(&self) -> Rc<Plan> {
        let plan = self.grid.read_with(&self.visual, |grid, _| grid.plan.clone());
        plan.expect("the tiles are laid out")
    }

    fn show(&mut self, view: ViewMode) {
        self.explorer
            .update(&mut self.visual, |e, cx| e.set_view(view, None, cx));
        self.settled();
    }

    fn mirror(&mut self, on: bool) {
        testing::set_rtl(on);
        self.explorer.update(&mut self.visual, |_, cx| cx.notify());
        self.settled();
    }

    /// Draws until what is read of the files moves nothing any more.
    fn settled(&mut self) {
        let mut before = None;
        loop {
            self.visual.run_until_parked();
            self.frame();
            let laid = self.grid.read_with(&self.visual, |grid, _| grid.photos.laid());
            if before.replace(laid) == Some(laid) {
                return;
            }
        }
    }

    /// The tiles that are drawn, each with its number.
    fn tiles(&mut self) -> Vec<(usize, Bounds<Pixels>)> {
        let count = self.plan().count();
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let tile = |i: usize| Some((i, window.try_find(("file-grid-tile", i))?.bounds()));
            (0..count).filter_map(tile).collect()
        })
    }

    fn tile(&mut self, i: usize) -> Bounds<Pixels> {
        let tiles = self.tiles();
        let tile = tiles.iter().find(|(at, _)| *at == i);
        tile.unwrap_or_else(|| panic!("tile {i} is not drawn: {tiles:?}")).1
    }

    /// The part of the window that the tiles are in.
    fn body(&mut self) -> Bounds<Pixels> {
        testing::bounds_of(&mut self.visual, "file-grid-body")
    }

    /// The first tile that is in the view, and how much of it is over the view's top, as a share of its height.
    fn at_the_top(&mut self) -> (usize, f32) {
        let top = self.body().top();
        let tiles = self.tiles();
        let (i, tile) = tiles
            .iter()
            .find(|(_, tile)| tile.bottom() > top)
            .expect("tiles are drawn");
        (*i, (top - tile.top()) / tile.size.height)
    }

    fn scroll_to_pixel(&mut self, top: f32) {
        self.grid.update(&mut self.visual, |grid, cx| {
            grid.set_scroll_top(top);
            cx.notify();
        });
        self.frame();
    }

    fn scrolled(&self) -> f32 {
        self.grid.read_with(&self.visual, |grid, _| grid.scroll_top())
    }

    fn focused(&self) -> usize {
        let focus = self.focus().expect("a tile has the keyboard");
        let number = focus.trim_start_matches('p').trim_end_matches(".jpg");
        number.parse().expect("a photo")
    }
}

fn ratio_of(tile: &Bounds<Pixels>) -> f32 {
    f32::from(tile.size.width) / f32::from(tile.size.height)
}

/// The tiles row by row.
fn rows_of(tiles: &[(usize, Bounds<Pixels>)]) -> Vec<Vec<(usize, Bounds<Pixels>)>> {
    let rows = tiles.chunk_by(|(_, a), (_, b)| a.top() == b.top());
    rows.map(<[_]>::to_vec).collect()
}

#[gpui_kit::test]
fn photos_fill_their_rows_each_in_its_own_shape(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 80);
    let (body, tiles) = (env.body(), env.tiles());
    for (i, tile) in &tiles {
        let (width, height) = SIZES[i % SIZES.len()];
        let off = ratio_of(tile) * f32::from(height) / f32::from(width);
        assert!((off - 1.).abs() < 0.02, "photo {i} of {width} x {height}: {tile:?}");
    }
    let rows = rows_of(&tiles);
    assert!(rows.len() > 2, "{} rows", rows.len());
    // All but the last, which goes on below.
    for row in rows.iter().take(rows.len() - 1) {
        let (first, last) = (row[0].1, row[row.len() - 1].1);
        let ends = (first.left() - body.left(), body.right() - last.right());
        assert_eq!(ends.0, px(10.), "half a rem, and half of what is between two photos");
        // The scroll bar has its room there too.
        assert!((f32::from(ends.1) - 22.).abs() < 1.5, "{ends:?}");
        for pair in row.windows(2) {
            assert_eq!(pair[1].1.left() - pair[0].1.right(), px(4.));
            assert_eq!(pair[0].1.size.height, pair[1].1.size.height);
        }
    }
}

#[gpui_kit::test]
fn a_photo_has_the_shape_of_its_thumbnail_where_its_file_says_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let thumbs = plain();
    let upright = answer(80, 120, [9, 9, 9, 255], true, Origin::Made);
    thumbs.answers.borrow_mut().insert("C:\\x\\p0000.jpg".into(), upright);
    let mut env = wall(cx, &photos(3), Media::with(vec![]), thumbs);
    let [upright, none] = [0, 1].map(|i| ratio_of(&env.tile(i)));
    assert!((upright - 2. / 3.).abs() < 0.02, "{upright}");
    // One that can't be read is shown by its type's icon, as in the grid.
    assert!((none - 1.).abs() < 0.02, "{none}");
}

#[gpui_kit::test]
fn a_thumbnail_is_asked_for_as_large_as_the_photo_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let thumbs = pictures(30);
    let mut env = wall(cx, &photos(30), that_say_so(30), thumbs.clone());
    let scale = env.visual.update(|window, _| window.scale_factor());
    for (i, tile) in env.tiles() {
        let path = format!("C:\\x\\{}", name(i));
        let asked = thumbs.asked.borrow();
        let largest = asked.iter().filter(|ask| ask.path == path).map(|ask| ask.size).max();
        let long = f32::from(tile.size.width.max(tile.size.height)) * scale;
        let largest = f32::from(u16::try_from(largest.unwrap_or_default()).expect("a size in pixels"));
        assert!(largest * 1.1 >= long, "photo {i} is {long} long, of {largest}");
    }
}

/// Files that never say anything.
struct Mute;

impl MediaSource for Mute {
    fn read(&self, _: Vec<String>) -> tags::Fut<Vec<Option<MediaFacts>>> {
        Box::pin(std::future::pending())
    }

    fn props(&self, _: Vec<PathBuf>, _: Vec<PropId>, _: Arc<AtomicBool>) -> tags::Fut<Vec<Said>> {
        Box::pin(std::future::pending())
    }

    fn catalog(&self) -> tags::Fut<Arc<[Known]>> {
        Box::pin(std::future::pending())
    }
}

#[gpui_kit::test]
fn the_photos_of_a_folder_wait_a_moment_for_their_shapes_and_no_longer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let thumbs = plain();
    let all = (0..40).map(|n| format!("C:\\x\\{}", name(n)));
    thumbs.held_back.borrow_mut().extend(all);
    let mut env = wall(cx, &photos(40), Arc::new(Mute), thumbs);
    let waits = |env: &Env| env.grid.read_with(&env.visual, |grid, _| grid.photos.shapes().are_read);
    assert!(waits(&env));
    env.visual.executor().advance_clock(Duration::from_millis(200));
    env.settled();
    assert!(!waits(&env), "they are shown as usual photos");
    let ratio = ratio_of(&env.tile(0));
    assert!((ratio - 1.5).abs() < 0.02, "{ratio}");
    // Elsewhere in the folder they are not waited for again.
    env.scroll_to_pixel(300.);
    assert!(!waits(&env));
}

#[gpui_kit::test]
fn what_is_at_the_top_stays_there_while_shapes_become_known(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 900);
    // Far down, where nothing was read yet.
    env.scroll_to_pixel(9_000.);
    let laid = |env: &Env| env.grid.read_with(&env.visual, |grid, _| grid.photos.laid());
    let (before, (first, over)) = (laid(&env), env.at_the_top());
    env.settled();
    assert!(laid(&env) > before, "their shapes came in");
    let tile = env.tile(first);
    let now = (env.body().top() - tile.top()) / tile.size.height;
    assert!(
        (now - over).abs() < 0.02,
        "photo {first} was {over} over the top, and is {now}"
    );
    // And it does not drift from frame to frame.
    let top = env.scrolled();
    for _ in 0..5 {
        env.frame();
    }
    assert!((env.scrolled() - top).abs() < 0.01);
}

/// What else scrolls ends a wheel's glide where it is. Photos that are laid out anew over the view don't.
#[gpui_kit::test]
fn a_notch_of_the_wheel_goes_all_its_way_while_shapes_become_known(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 900);
    env.visual.update(|_, cx| cx.set_reduce_motion(false));
    // Far down, where nothing was read yet.
    env.scroll_to_pixel(9_000.);
    let laid = |env: &Env| env.grid.read_with(&env.visual, |grid, _| grid.photos.laid());
    let (before, (first, over)) = (laid(&env), env.at_the_top());
    env.wheel(-3., Modifiers::default());
    env.settled();
    assert!(laid(&env) > before, "their shapes came in");
    let mut was = f32::NAN;
    while (env.scrolled() - was).abs() > 0.01 || was.is_nan() {
        was = env.scrolled();
        env.visual.update(Window::simulate_next_frame);
        env.frame();
    }
    let (start, end) = env.plan().line_of(first);
    let gone = env.scrolled() - (start + over * (end - start));
    // Photos on the way have become higher or lower.
    assert!((gone - 100.).abs() < 25., "{gone}");
}

#[gpui_kit::test]
fn the_view_stays_at_the_top_as_the_first_shapes_become_known(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 60);
    assert!(env.scrolled().abs() < 0.01);
    assert_eq!(env.tiles()[0].0, 0);
}

#[gpui_kit::test]
fn up_and_down_go_to_the_photo_over_or_under_and_come_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 120);
    let rows = rows_of(&env.tiles());
    for (i, tile) in rows[0].clone() {
        env.click(i);
        env.press("down");
        let under = env.focused();
        assert!(rows[1].iter().any(|(at, _)| *at == under), "{under} is in the next row");
        let under = env.tile(under);
        let middle = tile.center().x;
        assert!(
            under.left() <= middle + px(4.) && middle <= under.right() + px(4.),
            "under {i}"
        );
        env.press("down");
        env.press("up");
        env.press("up");
        assert_eq!(env.focused(), i, "back where it began");
    }
    env.press("end");
    assert_eq!(env.focused(), 119);
    let (body, last) = (env.body(), env.tile(119));
    assert!(last.bottom() <= body.bottom(), "the last one is in view");
}

#[gpui_kit::test]
fn a_marquee_selects_the_photos_it_touches(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 60);
    for is_rtl in [false, true] {
        env.mirror(is_rtl);
        let (body, tiles) = (env.body(), env.tiles());
        // From beside the first photo to the middle of the second row.
        let edge = if is_rtl {
            body.right() - px(4.)
        } else {
            body.left() + px(4.)
        };
        let from = point(edge, tiles[0].1.center().y);
        let to = point(body.center().x, rows_of(&tiles)[1][0].1.center().y);
        env.visual.update(|window, cx| {
            window.pointer_down(from, MouseButton::Left, cx);
            window.pointer_move(to, Some(MouseButton::Left), cx);
            window.pointer_up(to, MouseButton::Left, cx);
        });
        let (left, right) = (from.x.min(to.x), from.x.max(to.x));
        let touched = |tile: &Bounds<Pixels>| {
            tile.left() < right && tile.right() > left && tile.top() < to.y && tile.bottom() > from.y
        };
        let wanted: Vec<String> = tiles
            .iter()
            .filter(|(_, tile)| touched(tile))
            .map(|(i, _)| name(*i))
            .collect();
        let mut chosen = env.selected();
        chosen.sort();
        assert!(chosen.len() > 2, "{chosen:?}");
        assert_eq!(chosen, wanted, "right to left: {is_rtl}");
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn photos_are_mirrored_where_one_reads_from_the_right(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 60);
    let (body, tiles) = (env.body(), env.tiles());
    env.mirror(true);
    // The scroll bar stays at the right end.
    let bar = 12.;
    for ((i, tile), (_, mirrored)) in tiles.iter().zip(env.tiles()) {
        let ends = (tile.left() - body.left(), body.right() - mirrored.right());
        assert!(
            (f32::from(ends.0) + bar - f32::from(ends.1)).abs() < 1.,
            "photo {i}: {ends:?}"
        );
        assert_eq!(tile.top(), mirrored.top());
    }
    // The left arrow goes on to the next photo there.
    env.click(1);
    env.press("left");
    assert_eq!(env.focused(), 2);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_grid_and_the_photos_show_the_same_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 600);
    env.scroll_to_pixel(6_000.);
    env.settled();
    let (middle, tiles) = (env.body().center(), env.tiles());
    let in_the_middle = tiles.iter().find(|(_, tile)| tile.contains(&middle));
    let (seen, _) = *in_the_middle.unwrap_or(&tiles[tiles.len() / 2]);
    env.click(seen);
    for view in [ViewMode::Grid, ViewMode::Photos] {
        env.show(view);
        let (body, tile) = (env.body(), env.tile(seen));
        assert!(
            tile.top() >= body.top() && tile.bottom() <= body.bottom(),
            "{view:?}: {tile:?}"
        );
    }
    assert_eq!(env.focused(), seen);
}

#[gpui_kit::test]
fn a_folder_is_shown_where_it_was_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = photos(600);
    let mut env = wall(cx, &disk, that_say_so(600), pictures(600));
    env.scroll_to_pixel(4_000.);
    env.settled();
    let first = env.grid.read_with(&env.visual, |grid, _| grid.scroll_top());
    let first = env.plan().seen(first + 1., first + 2.).start;
    env.go("C:\\y");
    env.show(ViewMode::Photos);
    assert!(env.scrolled().abs() < 1.);
    env.go("C:\\x");
    env.settled();
    assert_eq!(
        {
            let top = env.scrolled();
            env.plan().seen(top + 1., top + 2.).start
        },
        first
    );
}

#[gpui_kit::test]
fn the_zoom_makes_photos_larger_and_ends_in_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 200);
    let events = events_of(&mut env);
    // Rows are as high as their photos fill them, so one of them says little: all of them take more room.
    let height = env.plan().length();
    env.wheel(3., Modifiers::control());
    env.settled();
    assert_eq!(env.tile_size(), TileSize::Large);
    assert!(env.plan().length() > height * 1.3);
    env.click(0);
    env.act(&GridReset);
    env.act(&GridSmaller);
    env.settled();
    assert_eq!(env.tile_size(), TileSize::Small);
    assert!(events.borrow().is_empty());
    zoom_over(&mut env, 1, -3.);
    assert!(
        matches!(events.borrow().as_slice(), [FileGridEvent::ZoomOut { anchor: Some(_) }]),
        "{:?}",
        events.borrow()
    );
}

#[gpui_kit::test]
fn folders_and_files_begin_rows_of_their_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let folders = ["a", "b"].map(|name| folder("C:\\x", name));
    let photos = (0..6).map(|n| file("C:\\x", &name(n), 2_000, 1));
    disk.folder("C:\\x", folders.into_iter().chain(photos).collect());
    let mut env = wall(cx, &disk, that_say_so(6), pictures(6));
    let tiles = env.tiles();
    let [a, b, first] = [0, 1, 2].map(|i| tiles[i].1);
    assert_eq!(a.top(), b.top());
    assert!((ratio_of(&a) - 1.).abs() < 0.03, "{a:?}");
    assert!(first.top() >= a.bottom());
    assert_eq!(first.left(), a.left());
    // A folder says its name, and a photo only while it is pointed at.
    assert!(testing::has(&mut env.visual, "a"));
}

#[gpui_kit::test]
fn a_video_says_how_long_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let files: Vec<FileEntry> = ["one.mp4", "two.jpg"].map(|name| file("C:\\x", name, 9, 1)).into();
    disk.folder("C:\\x", files);
    let facts = |duration| MediaFacts {
        width: Some(1920),
        height: Some(1080),
        duration,
        ..MediaFacts::default()
    };
    let says = Media::with(vec![
        ("C:\\x\\one.mp4", facts(Some(185.))),
        ("C:\\x\\two.jpg", facts(None)),
    ]);
    let thumbs = plain();
    for name in ["one.mp4", "two.jpg"] {
        let frame = answer(192, 108, [9, 9, 9, 255], true, Origin::Made);
        thumbs.answers.borrow_mut().insert(format!("C:\\x\\{name}"), frame);
    }
    let mut env = wall(cx, &disk, says, thumbs);
    // What the files say of themselves is read on another thread.
    env.settle(|env| testing::has_id(&mut env.visual, ("file-grid-length", 0usize)));
    let has_length = [0usize, 1].map(|i| testing::has_id(&mut env.visual, ("file-grid-length", i)));
    assert_eq!(has_length, [true, false]);
}

#[gpui_kit::test]
fn the_box_that_renames_an_upright_photo_is_wide_enough_and_stays_in_the_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 30);
    env.click(0);
    env.act(&GridSmaller);
    env.settled();
    let body = env.body();
    // The second photo is upright, and the first one begins the row.
    for i in [1, 0] {
        env.click(i);
        env.explorer.update(&mut env.visual, |e, cx| e.begin_rename(None, cx));
        env.frame();
        env.settle(|env| testing::has_id(&mut env.visual, "file-grid-rename"));
        let (field, tile) = (testing::bounds_of(&mut env.visual, "file-grid-rename"), env.tile(i));
        assert!(field.size.width >= px(120.), "{field:?} in {tile:?}");
        assert!(field.left() >= body.left() && field.right() <= body.right());
        assert!(field.bottom() <= tile.bottom() + px(2.) && field.top() >= tile.top() - px(8.));
        env.press("escape");
    }
}

/// The selected photo leaves the view as any other does, and isn't held in it.
#[gpui_kit::test]
fn the_wheel_goes_past_a_selected_photo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 600);
    env.click(4);
    for (key, lines) in [("home", -3.), ("end", 3.)] {
        env.press(key);
        env.settled();
        for notch in 0..12 {
            let (first, over) = env.at_the_top();
            env.wheel(lines, Modifiers::default());
            env.settled();
            let (start, end) = env.plan().line_of(first);
            let gone = env.scrolled() - (start + over * (end - start));
            assert!(
                (gone.abs() - 100.).abs() < 25. && (gone > 0.) == (lines < 0.),
                "notch {notch} from {key}: {gone}"
            );
        }
    }
}

/// The selected one is held where it is, but one that is half out of the view isn't pulled back into it.
#[gpui_kit::test]
fn a_selected_photo_on_its_way_out_is_not_pulled_back_by_new_shapes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 900);
    // Far down, where nothing was read yet.
    env.scroll_to_pixel(9_000.);
    let (body, tiles) = (env.body(), env.tiles());
    let (seen, _) = *tiles.iter().find(|(_, tile)| tile.top() > body.top()).expect("a tile");
    env.click(seen);
    let (start, end) = env.plan().line_of(seen);
    env.scroll_to_pixel(start + (end - start) * 0.5);
    let laid = |env: &Env| env.grid.read_with(&env.visual, |grid, _| grid.photos.laid());
    let (before, (first, over)) = (laid(&env), env.at_the_top());
    env.settled();
    assert!(laid(&env) > before, "their shapes came in");
    let tile = env.tile(first);
    let now = (env.body().top() - tile.top()) / tile.size.height;
    assert!((now - over).abs() < 0.05, "photo {first}: {over}, now {now}");
}

#[gpui_kit::test]
fn the_wheel_goes_little_by_little_over_the_heads_of_closed_groups(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let others = ["a.txt", "b.pdf", "c.zip", "d.mp3"].map(|name| file("C:\\x", name, 9, 1));
    let photos = (0..200).map(|n| file("C:\\x", &name(n), 2_000, 1));
    disk.folder("C:\\x", others.into_iter().chain(photos).collect());
    let mut env = grouped(wall(cx, &disk, that_say_so(200), pictures(200)));
    // The photos come after the others then.
    env.explorer.update(&mut env.visual, |e, cx| e.set_group_desc(true, cx));
    env.settled();
    let photos_at = env.explorer.read_with(&env.visual, |e, _| {
        let rows = &e.pane_tab(0).expect("a tab").rows;
        let heads = &rows.groups().expect("groups").headers;
        heads.iter().map(|head| head.count).position(|count| count > 9)
    });
    let photos_at = photos_at.expect("the photos' group");
    assert!(photos_at > 1, "{photos_at}");
    env.explorer.update(&mut env.visual, |e, cx| {
        for group in 0..photos_at {
            e.close_group(group, true, cx);
        }
    });
    env.settled();
    for notch in 1..=6u8 {
        env.wheel(-0.3, Modifiers::default());
        env.settled();
        let wanted = f32::from(notch) * 10.;
        assert!((env.scrolled() - wanted).abs() < 1., "{} of {wanted}", env.scrolled());
    }
}

/// `C:\x` with two folders and `count` photos, grouped by kind.
fn grouped_wall(cx: &mut TestAppContext, count: usize) -> Env {
    let disk = FakeDisk::new();
    let folders = ["a", "b"].map(|name| folder("C:\\x", name));
    let photos = (0..count).map(|n| file("C:\\x", &name(n), 2_000, 1));
    disk.folder("C:\\x", folders.into_iter().chain(photos).collect());
    disk.folder("C:\\y", vec![file("C:\\y", "one.jpg", 1, 1)]);
    grouped(wall(cx, &disk, that_say_so(count), pictures(count)))
}

/// The photos of `env`, grouped by kind.
fn grouped(mut env: Env) -> Env {
    glint_model::habits::set_habits(glint_model::habits::Habits {
        all_layouts: true,
        ..glint_model::habits::habits()
    });
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_group(glint_model::groups::GroupBy::Kind, cx);
    });
    env.settled();
    env
}

#[gpui_kit::test]
fn the_head_of_a_closed_first_group_stays_in_reach(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = grouped_wall(cx, 300);
    let head_is_seen = |env: &mut Env| {
        let body = env.body();
        let head = env
            .visual
            .update(|window, _| Some(window.try_find(("file-group", 0usize))?.bounds()));
        head.is_some_and(|head| head.top() >= body.top() - px(1.))
    };
    assert!(head_is_seen(&mut env));
    env.explorer.update(&mut env.visual, |e, cx| e.close_group(0, true, cx));
    env.settled();
    assert!(head_is_seen(&mut env), "closed, at {}", env.scrolled());
    env.scroll_to_pixel(900.);
    env.settled();
    env.scroll_to_pixel(0.);
    env.settled();
    assert!(head_is_seen(&mut env), "gone back to, at {}", env.scrolled());
    env.go("C:\\y");
    env.go("C:\\x");
    env.settled();
    assert!(head_is_seen(&mut env), "opened again, at {}", env.scrolled());
}

/// What a marquee began beside stays its end, though the photos over it turn out higher or lower.
#[gpui_kit::test]
fn a_marquee_drawn_upwards_selects_nothing_below_its_start(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 900);
    env.scroll_to_pixel(9_000.);
    env.settled();
    let (body, tiles) = (env.body(), env.tiles());
    let rows = rows_of(&tiles);
    let begun = rows
        .iter()
        .rfind(|row| row[0].1.center().y < body.bottom() - px(60.))
        .expect("a row");
    let last = begun[begun.len() - 1].0;
    let from = point(body.left() + px(4.), begun[0].1.center().y);
    let to = point(body.right() - px(30.), body.top() + px(4.));
    env.visual.update(|window, cx| {
        window.pointer_down(from, MouseButton::Left, cx);
        window.pointer_move(to, Some(MouseButton::Left), cx);
    });
    let before = env.scrolled();
    for _ in 0..40 {
        env.visual.executor().advance_clock(Duration::from_millis(40));
        env.visual.run_until_parked();
        env.frame();
    }
    env.visual
        .update(|window, cx| window.pointer_up(to, MouseButton::Left, cx));
    assert!(env.scrolled() < before - 600., "from {before} to {}", env.scrolled());
    let mut chosen = env.selected();
    chosen.sort();
    let lowest = chosen.last().expect("photos are selected");
    assert!(*lowest >= name(begun[0].0), "{lowest} of {begun:?}");
    assert!(*lowest <= name(last), "{lowest} is under {}", name(last));
}

#[gpui_kit::test]
fn a_filter_that_hides_the_focused_photo_leaves_the_view_far_down(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 600);
    env.click(0);
    env.press("end");
    env.settled();
    assert_eq!(env.focused(), 599);
    env.explorer
        .update(&mut env.visual, |e, cx| e.set_filter("p02", None, cx));
    env.settled();
    let plan = env.plan();
    assert_eq!(plan.count(), 100);
    let most = plan.length() - f32::from(env.body().size.height);
    assert!(env.scrolled() > most - 200., "{} of {most}", env.scrolled());
}

/// `C:\x` of `disk` is read again.
fn read_again(env: &mut Env) {
    env.explorer
        .update(&mut env.visual, |e, cx| e.reload(None, cx).detach());
    env.settled();
}

#[gpui_kit::test]
fn the_selected_photo_stays_where_it_is_as_others_come(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = photos(600);
    let mut env = wall(cx, &disk, that_say_so(600), pictures(600));
    env.scroll_to_pixel(6_000.);
    env.settled();
    let (body, tiles) = (env.body(), env.tiles());
    let (seen, _) = *tiles
        .iter()
        .find(|(_, tile)| tile.top() > body.top() + px(100.))
        .expect("a tile");
    env.click(seen);
    env.settled();
    let before = env.tile(seen).center().y;
    let more = (0..40).map(|n| file("C:\\x", &format!("a{n:02}.jpg"), 2_000, 1));
    let all = (0..600).map(|n| file("C:\\x", &name(n), 2_000, 1));
    disk.folder("C:\\x", more.chain(all).collect());
    read_again(&mut env);
    assert_eq!(env.focused(), seen);
    let after = env.tile(seen + 40).center().y;
    assert!((before - after).abs() < px(60.), "from {before} to {after}");
}

#[gpui_kit::test]
fn an_edited_picture_takes_its_new_shape(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = photos(3);
    let thumbs = plain();
    let shaped = |width, height| answer(width, height, [9, 9, 9, 255], true, Origin::Made);
    let path = "C:\\x\\p0000.jpg";
    thumbs.answers.borrow_mut().insert(path.into(), shaped(80, 120));
    let mut env = wall(cx, &disk, Media::with(vec![]), thumbs.clone());
    assert!(ratio_of(&env.tile(0)) < 1.);
    // Turned on its side by another program.
    thumbs.answers.borrow_mut().insert(path.into(), shaped(120, 80));
    let others = (1..3).map(|n| file("C:\\x", &name(n), 2_000, 1));
    disk.folder(
        "C:\\x",
        [file("C:\\x", &name(0), 2_100, 7)].into_iter().chain(others).collect(),
    );
    read_again(&mut env);
    let ratio = ratio_of(&env.tile(0));
    assert!((ratio - 1.5).abs() < 0.03, "{ratio}");
}

#[gpui_kit::test]
fn a_photo_shows_that_it_is_selected_and_its_check_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 6);
    glint_model::habits::set_habits(glint_model::habits::Habits {
        check_boxes: true,
        ..glint_model::habits::habits()
    });
    env.click(2);
    env.frame();
    let rings = [1usize, 2].map(|i| testing::has_id(&mut env.visual, ("file-grid-ring", i)));
    assert_eq!(rings, [false, true]);
    assert!(testing::has_id(&mut env.visual, ("file-grid-check", 2usize)));
}
