//! As peças das páginas: a linha de um ajuste (com o aviso de conflito e o restaurar) e os controles que a usam.

use super::*;

/// Espera o controle parar (um + segurado, digitar um número) antes de gravar: só o último valor chega, o
/// que o controle tinha no sinal. Até lá, a mudança conta em `pending`, e nada é redesenhado por cima dela.
pub(super) fn debounced<T: 'static>(app: &Rc<Tweaker>, f: impl Fn(&Rc<Tweaker>, T) + 'static) -> impl Fn(T) {
    let weak = Rc::downgrade(app);
    let waiting = Rc::new(Cell::new(false));
    let generation = Rc::new(Cell::new(0u64));
    let f = Rc::new(f);
    move |value: T| {
        let Some(app) = weak.upgrade() else { return };
        if !waiting.replace(true) {
            app.pending.set(app.pending.get() + 1);
        }
        generation.set(generation.get() + 1);
        let mine = generation.get();
        let (generation, f, weak, waiting) = (generation.clone(), f.clone(), weak.clone(), waiting.clone());
        glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
            let Some(app) = weak.upgrade() else { return };
            if generation.get() == mine {
                waiting.set(false);
                app.pending.set(app.pending.get() - 1);
                f(&app, value);
                app.settle();
            }
        });
    }
}

pub(super) fn label(text: &str) -> gtk4::Label {
    let label = gtk4::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    label
}

pub(super) fn page() -> gtk4::Box {
    let page = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    page.set_margin_top(18);
    page.set_margin_bottom(18);
    page.set_margin_start(18);
    page.set_margin_end(18);
    page
}

/// O que uma linha faz além do controle: o botão de restaurar, quando ele aparece e o aviso embaixo.
pub(super) struct Row {
    pub restore: Box<dyn Fn(&Rc<Tweaker>)>,
    pub changed: Box<dyn Fn(&State) -> bool>,
    pub warning: Box<dyn Fn(&State) -> Option<String>>,
}

/// A linha de um ajuste.
pub(super) fn row(app: &Rc<Tweaker>, page: &gtk4::Box, key: Key, title: &str, control: &impl IsA<gtk4::Widget>) {
    row_with(app, page, title, control, Row {
        restore: Box::new(move |app| app.change(key, None)),
        changed: Box::new(move |state| state.tweaks.get(key).is_some()),
        warning: Box::new(move |state| state.conflict(key).map(conflict_text)),
    });
}

/// Uma linha: o nome, o botão de restaurar, o controle e o aviso de conflito. O restaurar aparece com a primeira
/// mudança: antes do controle, para este não sair de baixo do ponteiro e o clique seguinte não a desfazer.
pub(super) fn row_with(app: &Rc<Tweaker>, page: &gtk4::Box, title: &str, control: &impl IsA<gtk4::Widget>, does: Row) {
    let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    let name = label(title);
    name.set_hexpand(true);
    line.append(&name);
    let restore = gtk4::Button::from_icon_name("edit-undo-symbolic");
    restore.set_tooltip_text(Some(&tr("Restore: remove this setting from Sway Tweaks")));
    restore.add_css_class("flat");
    line.append(&restore);
    line.append(control);
    let warning = label("");
    warning.add_css_class("warning");
    warning.add_css_class("caption");
    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    outer.append(&line);
    outer.append(&warning);
    page.append(&outer);
    let weak = Rc::downgrade(app);
    let Row { restore: undo, changed, warning: text } = does;
    restore.connect_clicked(move |_| {
        if let Some(app) = weak.upgrade() {
            undo(&app);
        }
    });
    let restore_ = restore.clone();
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        restore_.set_visible(changed(state));
        let text = text(state);
        warning.set_text(text.as_deref().unwrap_or(""));
        warning.set_visible(text.is_some());
    }));
}

pub(super) fn conflict_text(c: &Conflict) -> String {
    let file = c.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    tr("Set again in {file}, line {line}, which wins over this setting")
        .replace("{file}", &file)
        .replace("{line}", &c.line.to_string())
}

/// O aviso de que outra linha, lida depois, vence o ajuste.
pub(super) fn show_conflict(warning: &gtk4::Label, conflict: Option<&Conflict>) {
    if let Some(c) = conflict {
        warning.set_text(&conflict_text(c));
    }
    warning.set_visible(conflict.is_some());
}

/// Uma lista de escolhas: (valor do Sway, rótulo). O valor vazio é "sem a linha do app".
pub(super) fn choice(app: &Rc<Tweaker>, page: &gtk4::Box, key: Key, title: &str, options: Vec<(&'static str, String)>) {
    let labels: Vec<&str> = options.iter().map(|(_, l)| l.as_str()).collect();
    let dropdown = gtk4::DropDown::from_strings(&labels);
    row(app, page, key, title, &dropdown);
    let values: Vec<&'static str> = options.iter().map(|(v, _)| *v).collect();
    let weak = Rc::downgrade(app);
    let values_ = values.clone();
    dropdown.connect_selected_notify(move |d| {
        if let (Some(app), Some(value)) = (weak.upgrade(), values_.get(d.selected() as usize)) {
            app.change(key, Some(value.to_string()).filter(|v| !v.is_empty()));
        }
    });
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        let value = state.effective(key);
        let words: Vec<&str> = value.split_whitespace().collect();
        let value = words.last().copied().unwrap_or("");
        // O drag_lock do Sway 1.11 tem dois jeitos de estar ligado
        let value = value.strip_suffix("_sticky").unwrap_or(value);
        if let Some(i) = values.iter().position(|v| *v == value) {
            dropdown.set_selected(i as u32);
        }
    }));
}

/// O mesmo valor não é posto de novo: isso apagaria um número digitado e ainda sem o Enter.
pub(super) fn show_number(spin: &gtk4::SpinButton, value: f64) {
    if spin.value() != value {
        spin.set_value(value);
    }
}

pub(super) fn number(app: &Rc<Tweaker>, page: &gtk4::Box, key: Key, title: &str, min: f64, max: f64) {
    let spin = gtk4::SpinButton::with_range(min, max, 1.0);
    row(app, page, key, title, &spin);
    let send = debounced(app, move |app, value: String| app.change(key, Some(value)));
    let weak = Rc::downgrade(app);
    spin.connect_value_changed(move |s| {
        if weak.upgrade().is_some_and(|app| !app.updating.get()) {
            send(s.value_as_int().to_string());
        }
    });
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        if let Ok(n) = state.effective(key).parse::<f64>() {
            show_number(&spin, n);
        }
    }));
}

pub(super) fn switch(app: &Rc<Tweaker>, page: &gtk4::Box, key: Key, title: &str) {
    let toggle = gtk4::Switch::new();
    toggle.set_valign(gtk4::Align::Center);
    row(app, page, key, title, &toggle);
    let weak = Rc::downgrade(app);
    toggle.connect_active_notify(move |t| {
        if let Some(app) = weak.upgrade() {
            app.change(key, Some(if t.is_active() { "yes" } else { "no" }.into()));
        }
    });
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        toggle.set_active(state.effective(key) == "yes");
    }));
}
