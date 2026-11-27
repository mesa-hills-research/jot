//! A jot window drawn to pixels by GPUI's screenshot harness, on Mesa's
//! software Vulkan driver: what a text field looks like while its right-click
//! menu is open.

// Named one by one, since `gpui_kit::*` would bring in GPUI's `test`
// attribute in place of the built-in one.
use super::JotApp;
use crate::launch::{init_kit, jot_app, open_window};
use crate::state::{AppState, Settings};
use gpui_kit::writing::Writing;
use gpui_kit::{
    AnyWindowHandle, App, Bounds, Entity, InputEvent as _, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, point, px, size,
};
use gpui_screenshot::{Screenshot, ScreenshotApp};

const TEXT: &str = "Hello world\nSecond line";

/// A jot window, active, with `TEXT` in its editor.
fn jot_window() -> (ScreenshotApp, AnyWindowHandle) {
    let mut app = ScreenshotApp::with_assets(crate::assets::Assets).unwrap();
    app.add_fonts(crate::fonts::bundled_fonts()).unwrap();
    app.update(|cx| {
        init_kit(cx);
        crate::fonts::apply_app_fonts(cx);
        let settings = Settings::default();
        AppState::init_for_test(settings.clone(), Writing::in_memory(), cx);
        crate::actions::init(&settings, cx);
    });
    let window = app
        .open_window_with(size(px(640.), px(400.)), 1., |_, cx| {
            open_window(Vec::new(), cx).ok_or_else(|| anyhow::anyhow!("jot opens a window"))
        })
        .unwrap();
    app.update_window(window, |_, window, cx| {
        let editor = jot(window, cx).read(cx).editor_state(cx);
        editor.update(cx, |editor, cx| {
            editor.set_value(TEXT, window, cx);
            editor.focus(window, cx);
        });
    })
    .unwrap();
    app.run_until_parked();
    (app, window)
}

fn jot(window: &mut Window, cx: &mut App) -> Entity<JotApp> {
    jot_app(window, cx).expect("a jot window")
}

impl JotApp {
    /// The active document's text editor.
    fn editor_state(&self, cx: &App) -> Entity<gpui_kit::component::input::TextareaState> {
        let window_state = self.window_state.read(cx);
        let document = window_state.active_document().unwrap();
        document.read(cx).editor_state.clone()
    }
}

/// Runs `f` on the window and what it left pending.
fn act(app: &mut ScreenshotApp, window: AnyWindowHandle, f: impl FnOnce(&mut Window, &mut App)) {
    app.update_window(window, |_, window, cx| f(window, cx))
        .unwrap();
    app.run_until_parked();
}

fn move_to(app: &mut ScreenshotApp, window: AnyWindowHandle, position: Point<Pixels>) {
    act(app, window, |window, cx| {
        window.dispatch_event(
            MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers: Modifiers::default(),
            }
            .to_platform_input(),
            cx,
        );
    });
}

fn right_click(app: &mut ScreenshotApp, window: AnyWindowHandle, position: Point<Pixels>) {
    act(app, window, |window, cx| {
        let modifiers = Modifiers::default();
        window.dispatch_event(
            MouseDownEvent {
                position,
                button: MouseButton::Right,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            MouseUpEvent {
                position,
                button: MouseButton::Right,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
    });
}

fn pixel(screenshot: &Screenshot, at: Point<Pixels>) -> [u8; 4] {
    let x = f32::from(at.x) as u32;
    let y = f32::from(at.y) as u32;
    screenshot.image.get_pixel(x, y).0
}

/// How far above the point it opens at a menu's shadow reaches.
const MENU_SHADOW: Pixels = px(6.);

/// Right-clicks `click` on a field whose selection is `selection`, and
/// checks that the field shows the same above the menu, and its shadow, as
/// before the menu opened: the selection's highlight, and the field's focus.
fn right_click_keeps_the_look(
    app: &mut ScreenshotApp,
    window: AnyWindowHandle,
    selection: Bounds<Pixels>,
    click: Point<Pixels>,
    field: &str,
) {
    // The pointer rests where it clicks, so that nothing above changes for
    // its hover.
    move_to(app, window, click);
    let before = app.capture(window).unwrap();
    let highlight = point(selection.left() + px(2.), selection.top() + px(1.));
    let past_the_line = point(selection.right() + px(120.), highlight.y);
    assert_ne!(
        pixel(&before, highlight),
        pixel(&before, past_the_line),
        "{field}: the selection is highlighted before the right-click"
    );

    right_click(app, window, click);
    let with_menu = app.capture(window).unwrap();
    assert_ne!(
        before.image.as_raw(),
        with_menu.image.as_raw(),
        "{field}: the right-click opens the menu"
    );
    assert_eq!(
        changed_above(&before, &with_menu, click.y - MENU_SHADOW),
        None,
        "{field}: above the menu, nothing changes as it opens. The highlight was {:?} and is {:?}",
        pixel(&before, highlight),
        pixel(&with_menu, highlight),
    );
}

/// The box of the pixels above window row `y` that differ between `a` and
/// `b`, as left, top, right and bottom, if any do.
fn changed_above(a: &Screenshot, b: &Screenshot, y: Pixels) -> Option<(u32, u32, u32, u32)> {
    let rows = (f32::from(y).floor() as u32).min(a.image.height());
    let mut changed: Option<(u32, u32, u32, u32)> = None;
    for y in 0..rows {
        for x in 0..a.image.width() {
            if a.image.get_pixel(x, y) != b.image.get_pixel(x, y) {
                let (left, top, right, bottom) = changed.unwrap_or((x, y, x, y));
                changed = Some((left.min(x), top.min(y), right.max(x), bottom.max(y)));
            }
        }
    }
    changed
}

/// A right-click inside a selection made with the mouse keeps its highlight
/// while the menu is open, as an operating system's menu does.
#[test]
fn the_editors_selection_stays_highlighted_with_its_menu_open() {
    let (mut app, window) = jot_window();
    let (start, end, click, selection) = app
        .update_window(window, |_, window, cx| {
            let editor = jot(window, cx).read(cx).editor_state(cx);
            let editor = editor.read(cx);
            let bounds = |range: std::ops::Range<usize>| editor.range_to_bounds(&range).unwrap();
            (
                bounds(0..1).left_center(),
                bounds(10..11).right_center(),
                bounds(8..9).center(),
                bounds(0..11),
            )
        })
        .unwrap();
    act(&mut app, window, |window, cx| {
        let modifiers = Modifiers::default();
        window.dispatch_event(
            MouseDownEvent {
                position: start,
                button: MouseButton::Left,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            MouseMoveEvent {
                position: end,
                pressed_button: Some(MouseButton::Left),
                modifiers,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            MouseUpEvent {
                position: end,
                button: MouseButton::Left,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
    });
    let selected = |app: &mut ScreenshotApp| {
        app.update_window(window, |_, window, cx| {
            jot(window, cx)
                .read(cx)
                .editor_state(cx)
                .read(cx)
                .selected_range()
        })
        .unwrap()
    };
    assert_eq!(selected(&mut app), 0..11);

    right_click_keeps_the_look(&mut app, window, selection, click, "the editor");
    assert_eq!(selected(&mut app), 0..11);
}

/// The Go to Line field keeps its highlight and its focus border while its
/// menu is open.
#[test]
fn the_go_to_line_selection_stays_highlighted_with_its_menu_open() {
    let (mut app, window) = jot_window();
    act(&mut app, window, |window, cx| {
        window.dispatch_action(Box::new(crate::actions::GoToLine), cx);
    });
    let (selection, click) = app
        .update_window(window, |_, window, cx| {
            let input = jot(window, cx).read(cx).goto_line_input.clone();
            input.update(cx, |input, cx| {
                input.set_value("120", window, cx);
                input.select_all(window, cx);
            });
            let input = input.read(cx);
            (
                input.range_to_bounds(&(0..3)).unwrap(),
                input.range_to_bounds(&(1..2)).unwrap().center(),
            )
        })
        .unwrap();
    app.run_until_parked();

    right_click_keeps_the_look(&mut app, window, selection, click, "Go to Line");
    let selected = app
        .update_window(window, |_, window, cx| {
            jot(window, cx)
                .read(cx)
                .goto_line_input
                .read(cx)
                .selected_range()
        })
        .unwrap();
    assert_eq!(selected, 0..3);
}
