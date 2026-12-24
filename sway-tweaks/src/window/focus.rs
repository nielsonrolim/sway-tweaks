//! A página "Foco e mouse".

use super::*;

pub(super) fn page_focus(app: &Rc<Tweaker>) -> gtk4::Box {
    let page = page();
    choice(app, &page, Key::FocusFollowsMouse, &tr("Focus follows the mouse"), vec![
        ("yes", tr("Yes")),
        ("no", tr("No")),
        ("always", tr("Always, even across screens")),
    ]);
    choice(app, &page, Key::MouseWarping, &tr("Move the mouse with the focus"), vec![
        ("output", tr("To another screen")),
        ("container", tr("To the focused window")),
        ("none", tr("Never")),
    ]);
    choice(app, &page, Key::FocusOnWindowActivation, &tr("When a window asks for attention"), vec![
        ("urgent", tr("Mark it as urgent")),
        ("focus", tr("Focus it")),
        ("smart", tr("Focus it if it is visible")),
        ("none", tr("Do nothing")),
    ]);
    floating_modifier(app, &page);
    page
}

/// A tecla para arrastar (botão esquerdo) e redimensionar (botão direito) janelas, e o sentido dos botões.
fn floating_modifier(app: &Rc<Tweaker>, page: &gtk4::Box) {
    let key = Key::FloatingModifier;
    let mods = ["none", "Mod4", "Mod1", "Ctrl", "Shift"];
    let modifier = gtk4::DropDown::from_strings(&[&tr("None"), "Super", "Alt", "Ctrl", "Shift"]);
    let modes = ["normal", "inverse"];
    let mode = gtk4::DropDown::from_strings(&[&tr("Left button moves"), &tr("Right button moves")]);
    let both = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    both.append(&modifier);
    both.append(&mode);
    row(app, page, key, &tr("Key to move and resize windows with the mouse"), &both);
    let send = {
        let weak = Rc::downgrade(app);
        let (modifier, mode) = (modifier.clone(), mode.clone());
        move || {
            let Some(app) = weak.upgrade() else { return };
            let m = mods[modifier.selected() as usize % mods.len()];
            mode.set_sensitive(m != "none");
            let value = if m == "none" { "none".to_string() } else { format!("{m} {}", modes[mode.selected() as usize % 2]) };
            app.change(key, Some(value));
        }
    };
    let send = Rc::new(send);
    let s = send.clone();
    modifier.connect_selected_notify(move |_| s());
    mode.connect_selected_notify(move |_| send());
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        let value = state.effective(key);
        let words: Vec<&str> = value.split_whitespace().collect();
        let m = match words.first().copied() {
            Some("Alt") => "Mod1",
            Some("Super") => "Mod4",
            Some("Control") => "Ctrl",
            other => other.unwrap_or("none"),
        };
        // Um modificador que a lista não tem (um $mod, Mod3) fica como está no config, sem seleção certa
        if let Some(i) = mods.iter().position(|x| *x == m) {
            modifier.set_selected(i as u32);
        }
        mode.set_selected(u32::from(words.get(1) == Some(&"inverse")));
        mode.set_sensitive(m != "none");
    }));
}
