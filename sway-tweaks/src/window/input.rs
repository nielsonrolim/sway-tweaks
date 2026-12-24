//! A página "Mouse e touchpad": o que a Central do Swaydesk não ajusta.

use sway_tweaks_logic::input::{config_number, Input};

use super::*;

pub(super) fn page_input(app: &Rc<Tweaker>) -> gtk4::Box {
    let page = page();
    // Sem uma linha no config, cada dispositivo usa o padrão dele (libinput), que o app não tem como saber
    let device = || ("", tr("Device default"));
    let on_off = || vec![device(), ("enabled", tr("On")), ("disabled", tr("Off"))];

    section(&page, &tr("Mouse"));
    scroll_speed(app, &page, Input::MouseScrollFactor);
    choice(app, &page, Key::Input(Input::MouseAccelProfile), &tr("Acceleration"), vec![
        device(),
        ("adaptive", tr("Faster when the hand is faster")),
        ("flat", tr("Always the same")),
    ]);
    choice(app, &page, Key::Input(Input::MouseMiddleEmulation), &tr("Left and right together are the middle button"), on_off());

    section(&page, &tr("Touchpad"));
    scroll_speed(app, &page, Input::TouchpadScrollFactor);
    choice(app, &page, Key::Input(Input::TouchpadScrollMethod), &tr("Scroll with"), vec![
        device(),
        ("two_finger", tr("Two fingers")),
        ("edge", tr("The edge")),
        ("none", tr("Never")),
    ]);
    choice(app, &page, Key::Input(Input::TouchpadClickMethod), &tr("Right and middle click when pressing"), vec![
        device(),
        ("button_areas", tr("By the area pressed")),
        ("clickfinger", tr("By the number of fingers")),
        ("none", tr("Never")),
    ]);
    choice(app, &page, Key::Input(Input::TouchpadTapButtonMap), &tr("Tap with two and three fingers"), vec![
        device(),
        ("lrm", tr("Right click and middle click")),
        ("lmr", tr("Middle click and right click")),
    ]);
    choice(app, &page, Key::Input(Input::TouchpadDrag), &tr("Tap and drag"), on_off());
    choice(app, &page, Key::Input(Input::TouchpadDragLock), &tr("Keep dragging when the finger lifts"), on_off());
    choice(app, &page, Key::Input(Input::TouchpadEvents), &tr("With a mouse connected"), vec![
        device(),
        ("enabled", tr("The touchpad stays on")),
        ("disabled_on_external_mouse", tr("The touchpad turns off")),
    ]);

    section(&page, &tr("Pointer"));
    idle_cursor(app, &page);
    choice(app, &page, Key::Input(Input::HideCursorTyping), &tr("Hide the pointer while typing"), vec![
        ("enable", tr("Yes")),
        ("disable", tr("No")),
    ]);
    page
}

fn section(page: &gtk4::Box, title: &str) {
    let title = label(title);
    title.add_css_class("heading");
    page.append(&title);
}

/// A velocidade da rolagem: 1 é a do dispositivo.
fn scroll_speed(app: &Rc<Tweaker>, page: &gtk4::Box, input: Input) {
    let spin = gtk4::SpinButton::with_range(0.1, 10.0, 0.1);
    // Duas casas: um 0.25 escrito à mão não pode aparecer (nem ser gravado) como 0.2
    spin.set_digits(2);
    decimal(app, page, Key::Input(input), &tr("Scrolling speed"), &spin, 1.0);
}

/// Em segundos na tela, em milissegundos no Sway; 0 é nunca.
fn idle_cursor(app: &Rc<Tweaker>, page: &gtk4::Box) {
    let spin = gtk4::SpinButton::with_range(0.0, 600.0, 1.0);
    // Uma casa: 500 ms é 0,5, e não 0, que quer dizer nunca
    spin.set_digits(1);
    decimal(app, page, Key::Input(Input::HideCursor), &tr("Hide the still pointer after (seconds, 0 is never)"), &spin, 1000.0);
}

/// Um número que o Sway guarda multiplicado por `scale`.
fn decimal(app: &Rc<Tweaker>, page: &gtk4::Box, key: Key, title: &str, spin: &gtk4::SpinButton, scale: f64) {
    row(app, page, key, title, spin);
    let send = debounced(app, move |app, value: String| app.change(key, Some(value)));
    let weak = Rc::downgrade(app);
    let digits = spin.digits();
    spin.connect_value_changed(move |s| {
        if weak.upgrade().is_some_and(|app| !app.updating.get()) {
            send(config_number(s.value(), digits, scale));
        }
    });
    let spin = spin.clone();
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        if let Ok(n) = state.effective(key).parse::<f64>() {
            show_number(&spin, n / scale);
        }
    }));
}
