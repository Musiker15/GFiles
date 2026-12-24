//! Letters for hop mode on what isn't a row, a tab or a place: the buttons of the bars, the tiles of the home page and
//! the status line.

use glint_kit::kit::prelude::*;
use glint_views::components::hop::{self, Kind, Mark};
use std::cell::Cell;
use std::rc::Rc;

/// What a click does.
pub type Act = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// `el`, called `name`, with letters that do `act`, as a click in its middle would. It has to be the one its children are
/// placed in.
pub fn letters<E: ParentElement>(el: E, name: impl Into<SharedString>, act: &Act) -> E {
    if !hop::active() {
        return el;
    }
    let place = Rc::new(Cell::new(Bounds::default()));
    let (drawn, act) = (place.clone(), act.clone());
    let probe = canvas(move |bounds, _, _| drawn.set(bounds), |_, (), _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full();
    hop::mark(el.child(probe), || {
        Mark::new(Kind::Button, 0, name, move |window, cx| {
            act(&click(place.get().center()), window, cx);
        })
    })
}

fn click(position: Point<Pixels>) -> ClickEvent {
    let down = hop::click(position);
    let up = MouseUpEvent {
        button: down.button,
        position,
        modifiers: down.modifiers,
        click_count: down.click_count,
    };
    ClickEvent::Mouse(MouseClickEvent { down, up })
}

/// `el` with `act` as what a click on it does, and with its letters.
pub fn pressed(
    el: Stateful<Div>,
    name: impl Into<SharedString>,
    act: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let act: Act = Rc::new(act);
    let el = letters(el, name, &act);
    el.on_click(move |event, window, cx| act(event, window, cx))
}

/// The button with `act` as what a click on it does, and with its letters while it can be used.
pub(crate) fn button(
    button: Button,
    name: impl Into<SharedString>,
    enabled: bool,
    act: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let act: Act = Rc::new(act);
    let clicked = act.clone();
    let button = button
        .disabled(!enabled)
        .on_click(move |event, window, cx| clicked(event, window, cx));
    let held = div().relative().flex_none().child(button);
    if enabled { letters(held, name, &act) } else { held }
}
