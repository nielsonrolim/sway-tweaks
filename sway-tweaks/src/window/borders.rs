//! A página "Janelas e bordas".

use super::*;

/// A borda: sem borda, só a linha ou a barra de título, e a espessura.
fn border(app: &Rc<Tweaker>, page: &gtk4::Box, key: Key, title: &str) {
    let kinds = ["none", "pixel", "normal"];
    let kind = gtk4::DropDown::from_strings(&[&tr("No border"), &tr("Line"), &tr("Title bar")]);
    let width = gtk4::SpinButton::with_range(0.0, 20.0, 1.0);
    let both = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    both.append(&kind);
    both.append(&width);
    row(app, page, key, title, &both);
    // O valor sai dos dois controles no momento do sinal
    let value_now = {
        let (kind, width) = (kind.clone(), width.clone());
        move || {
            let k = kinds[kind.selected() as usize % kinds.len()];
            width.set_sensitive(k != "none");
            if k == "none" { "none".to_string() } else { format!("{k} {}", width.value_as_int()) }
        }
    };
    let value_now = Rc::new(value_now);
    let weak = Rc::downgrade(app);
    let v = value_now.clone();
    kind.connect_selected_notify(move |_| {
        if let Some(app) = weak.upgrade() {
            app.change(key, Some(v()));
        }
    });
    let later = debounced(app, move |app, value: String| app.change(key, Some(value)));
    let weak = Rc::downgrade(app);
    width.connect_value_changed(move |_| {
        if weak.upgrade().is_some_and(|app| !app.updating.get()) {
            later(value_now());
        }
    });
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        let value = state.effective(key);
        let words: Vec<&str> = value.split_whitespace().collect();
        if let Some(i) = words.first().and_then(|w| kinds.iter().position(|k| k == w)) {
            kind.set_selected(i as u32);
        }
        width.set_sensitive(words.first() != Some(&"none"));
        if let Some(n) = words.get(1).and_then(|w| w.parse::<f64>().ok()) {
            show_number(&width, n);
        }
    }));
}

fn hex(rgba: &gdk::RGBA) -> String {
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let solid = format!("#{:02x}{:02x}{:02x}", c(rgba.red()), c(rgba.green()), c(rgba.blue()));
    if rgba.is_opaque() { solid } else { format!("{solid}{:02x}", c(rgba.alpha())) }
}

/// As cores de um ajuste, um botão para cada nome. As de uma janela são cinco: borda, fundo, texto, indicador e borda
/// do filho.
pub(super) fn colours(app: &Rc<Tweaker>, page: &gtk4::Box, key: Key, names: &[String], title: &str) {
    let buttons: Vec<gtk4::ColorDialogButton> =
        names.iter().map(|_| gtk4::ColorDialogButton::new(Some(gtk4::ColorDialog::new()))).collect();
    let all = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
    for (button, name) in buttons.iter().zip(names) {
        button.set_tooltip_text(Some(name));
        all.append(button);
    }
    row(app, page, key, title, &all);
    for button in &buttons {
        let weak = Rc::downgrade(app);
        let buttons = buttons.clone();
        button.connect_rgba_notify(move |_| {
            if let Some(app) = weak.upgrade() {
                let value: Vec<String> = buttons.iter().map(|b| hex(&b.rgba())).collect();
                app.change(key, Some(value.join(" ")));
            }
        });
    }
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        let value = state.effective(key);
        let words: Vec<&str> = value.split_whitespace().collect();
        let defaults: Vec<&str> = sway_default(key).split_whitespace().collect();
        for (i, button) in buttons.iter().enumerate() {
            // Uma cor que o config não dá (só 3 ou 4) é a do padrão: o indicador, e a borda do filho é o fundo
            let word = words.get(i).copied().unwrap_or(if i == 4 { words.get(1).copied().unwrap_or(defaults[4]) } else { defaults[i] });
            if let Ok(rgba) = gdk::RGBA::parse(word) {
                button.set_rgba(&rgba);
            }
        }
    }));
}

pub(super) fn page_borders(app: &Rc<Tweaker>) -> gtk4::Box {
    let page = page();
    border(app, &page, Key::DefaultBorder, &tr("Border of tiled windows"));
    border(app, &page, Key::DefaultFloatingBorder, &tr("Border of floating windows"));
    choice(app, &page, Key::HideEdgeBorders, &tr("Hide borders at the screen edges"), vec![
        ("none", tr("Never")),
        ("vertical", tr("Left and right")),
        ("horizontal", tr("Top and bottom")),
        ("both", tr("All edges")),
        ("smart", tr("With a single window")),
        ("smart_no_gaps", tr("With a single window and no gaps")),
    ]);
    choice(app, &page, Key::SmartBorders, &tr("Hide the border of a single window"), vec![
        ("off", tr("Never")),
        ("on", tr("Always")),
        ("no_gaps", tr("When there are no gaps")),
    ]);
    opacity::opacity(app, &page);
    let themed = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    themed.append(&label(&tr("Border colours follow the Swaydesk theme.")));
    let open_theme = gtk4::Button::with_label(&tr("Open Theme"));
    let weak = Rc::downgrade(app);
    open_theme.connect_clicked(move |_| {
        // Uma thread espera o filho, para ele não ficar zumbi enquanto o app está aberto
        match std::process::Command::new("swaydesk-theme-app").spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
            }
            Err(e) => {
                if let Some(app) = weak.upgrade() {
                    app.show_errors(&[format!("swaydesk-theme-app: {e}")]);
                }
            }
        }
    });
    themed.append(&open_theme);
    page.append(&themed);
    let own = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    own.append(&label(&tr("Border colours: border, background, text, indicator and window border")));
    let names = [tr("Border"), tr("Background"), tr("Text"), tr("Indicator"), tr("Window border")];
    colours(app, &own, Key::ClientColor(ClientClass::Focused), &names, &tr("Focused window"));
    colours(app, &own, Key::ClientColor(ClientClass::FocusedInactive), &names, &tr("Focused window of another group"));
    colours(app, &own, Key::ClientColor(ClientClass::Unfocused), &names, &tr("Other windows"));
    colours(app, &own, Key::ClientColor(ClientClass::Urgent), &names, &tr("Urgent window"));
    page.append(&own);
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        themed.set_visible(state.follows_theme);
        own.set_visible(!state.follows_theme);
    }));
    page
}
