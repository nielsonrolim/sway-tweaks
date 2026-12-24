//! A opacidade das janelas dos apps e a lista "Always opaque", na página "Janelas e bordas".

use super::*;

pub(super) fn opacity(app: &Rc<Tweaker>, page: &gtk4::Box) {
    percent(app, page);
    let hint = label(&tr("The whole window becomes translucent, text and images included. Full-screen windows stay opaque."));
    hint.add_css_class("caption");
    hint.add_css_class("dim-label");
    page.append(&hint);
    opaque_apps(app, page);
}

/// Um config com menos de 80% aparece com o valor dele; a primeira mudança já vai para a faixa do app.
fn percent(app: &Rc<Tweaker>, page: &gtk4::Box) {
    let (min, max) = (f64::from(*RANGE.start()), f64::from(*RANGE.end()));
    let spin = gtk4::SpinButton::with_range(min, max, 1.0);
    row(app, page, Key::WindowOpacity, &tr("Opacity of app windows (%)"), &spin);
    let send = debounced(app, |app, value: String| app.change(Key::WindowOpacity, Some(value)));
    let weak = Rc::downgrade(app);
    spin.connect_value_changed(move |s| {
        if weak.upgrade().is_some_and(|app| !app.updating.get()) {
            send(s.value_as_int().max(i32::from(*RANGE.start())).to_string());
        }
    });
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        if let Ok(n) = state.effective(Key::WindowOpacity).parse::<f64>() {
            spin.set_range(n.min(min), max);
            show_number(&spin, n);
        }
    }));
}

fn opaque_apps(app: &Rc<Tweaker>, page: &gtk4::Box) {
    page.append(&label(&tr("Always opaque (by app ID or window class)")));
    let list = gtk4::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk4::SelectionMode::None);
    page.append(&list);
    let warning = label("");
    warning.add_css_class("warning");
    warning.add_css_class("caption");
    page.append(&warning);
    let add = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let entry = gtk4::Entry::new();
    entry.set_placeholder_text(Some("mpv"));
    entry.set_hexpand(true);
    let button = gtk4::Button::with_label(&tr("Add"));
    add.append(&entry);
    add.append(&button);
    add.append(&open_windows(app));
    page.append(&add);
    let adder = {
        let weak = Rc::downgrade(app);
        let entry = entry.clone();
        move || {
            let Some(app) = weak.upgrade() else { return };
            let name = entry.text().trim().to_string();
            if !valid_name(&name) {
                app.show_errors(&[tr("A name here has only letters, digits, spaces, '.', '-' and '_'.")]);
                return;
            }
            entry.set_text("");
            set_opaque(&app, name, true);
        }
    };
    let adder = Rc::new(adder);
    let a = adder.clone();
    button.connect_clicked(move |_| a());
    entry.connect_activate(move |_| adder());
    let weak = Rc::downgrade(app);
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        for name in state.tweaks.opaque_apps() {
            let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
            line.set_margin_start(6);
            let text = label(name);
            text.set_hexpand(true);
            line.append(&text);
            let remove = gtk4::Button::from_icon_name("list-remove-symbolic");
            remove.set_tooltip_text(Some(&tr("Remove")));
            remove.add_css_class("flat");
            line.append(&remove);
            list.append(&line);
            let (weak, name) = (weak.clone(), name.to_string());
            remove.connect_clicked(move |_| {
                if let Some(app) = weak.upgrade() {
                    set_opaque(&app, name.clone(), false);
                }
            });
        }
        list.set_visible(state.tweaks.opaque_apps().next().is_some());
        show_conflict(&warning, state.conflict(Key::OpaqueRule));
    }));
}

/// O botão que lista os apps das janelas abertas; um clique põe o app na lista.
fn open_windows(app: &Rc<Tweaker>) -> gtk4::MenuButton {
    let menu = gtk4::MenuButton::new();
    menu.set_label(&tr("Open windows"));
    let names = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_policy(gtk4::PolicyType::Never, gtk4::PolicyType::Automatic);
    scroll.set_propagate_natural_height(true);
    scroll.set_max_content_height(300);
    scroll.set_child(Some(&names));
    let popover = gtk4::Popover::new();
    popover.set_child(Some(&scroll));
    menu.set_popover(Some(&popover));
    let weak = Rc::downgrade(app);
    popover.connect_show(move |popover| {
        let (weak, names, popover) = (weak.clone(), names.clone(), popover.downgrade());
        glib::spawn_future_local(async move {
            let open = gio::spawn_blocking(sway::open_apps).await.unwrap_or_default();
            let Some(app) = weak.upgrade() else { return };
            while let Some(child) = names.first_child() {
                names.remove(&child);
            }
            let listed: Vec<String> = app.state.borrow().tweaks.opaque_apps().map(String::from).collect();
            for name in open.into_iter().filter(|name| !listed.contains(name)) {
                let button = gtk4::Button::with_label(&name);
                button.add_css_class("flat");
                let (weak, popover) = (weak.clone(), popover.clone());
                button.connect_clicked(move |_| {
                    if let Some(popover) = popover.upgrade() {
                        popover.popdown();
                    }
                    if let Some(app) = weak.upgrade() {
                        set_opaque(&app, name.clone(), true);
                    }
                });
                names.append(&button);
            }
            if names.first_child().is_none() {
                names.append(&label(&tr("No other window to add")));
            }
        });
    });
    menu
}

/// Põe um app na lista ou o tira, e aplica. Parte do estado de quando começa: um trabalho em curso termina antes.
fn set_opaque(app: &Rc<Tweaker>, name: String, opaque: bool) {
    if app.busy.get() {
        app.when_free(None, move |app| set_opaque(app, name, opaque));
        return;
    }
    let (tweaks, plan, ours) = {
        let state = app.state.borrow();
        let mut tweaks = state.tweaks.clone();
        if !opaque {
            tweaks.remove_opaque_app(&name);
        } else if let Err(e) = tweaks.add_opaque_app(&name) {
            drop(state);
            app.show_errors(&[format!("{}: {}", tr("Invalid value"), e.value)]);
            return;
        }
        let plan = plan(&state, &tweaks);
        (tweaks, plan, state.paths.ours.clone())
    };
    app.in_background(move || save_and_apply(&ours, &tweaks, &plan.commands), |app, errors| app.show_errors(&errors));
}

/// Os comandos que levam a opacidade de `tweaks` às janelas; a hora deixa cada envio diferente do anterior.
pub(super) fn plan(state: &State, tweaks: &Tweaks) -> apply::Apply {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    sway_tweaks_logic::opacity::apply(&state.directives, &state.paths.ours, tweaks, &now.as_millis().to_string())
}
