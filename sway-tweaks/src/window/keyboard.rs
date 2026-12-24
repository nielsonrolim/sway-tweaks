//! A página "Teclado": o Caps Lock e a tecla Compose; e, sem a Central do Swaydesk, os layouts e a repetição.

use sway_tweaks_logic::keyboard::{self, Group, Layout, Named};

use super::*;

const OPTIONS: Key = Key::Input(Input::KeyboardOptions);
const LAYOUT: Key = Key::Input(Input::KeyboardLayout);
const VARIANT: Key = Key::Input(Input::KeyboardVariant);

pub(super) fn page_keyboard(app: &Rc<Tweaker>) -> gtk4::Box {
    let page = page();
    if !swaydesk_settings() {
        let catalog = Rc::new(catalog());
        layout(app, &page, 0, &tr("Layout"), &catalog);
        layout(app, &page, 1, &tr("Second layout"), &catalog);
        option(app, &page, Group::Switch, &tr("Switch between the two with"), vec![
            ("", tr("No key")),
            ("grp:alt_shift_toggle", tr("Alt+Shift")),
            ("grp:ctrl_shift_toggle", tr("Ctrl+Shift")),
            ("grp:caps_toggle", tr("Caps Lock")),
        ]);
        number(app, &page, Key::Input(Input::RepeatDelay), &tr("A held key repeats after (milliseconds)"), 100.0, 2000.0);
        number(app, &page, Key::Input(Input::RepeatRate), &tr("Repeats per second"), 1.0, 100.0);
    }
    option(app, &page, Group::CapsLock, &tr("The Caps Lock key is"), vec![
        ("", tr("Caps Lock")),
        ("ctrl:nocaps", tr("Ctrl")),
        ("caps:escape", tr("Esc")),
        ("caps:none", tr("Off")),
    ]);
    option(app, &page, Group::Compose, &tr("Compose key, to type characters like ñ or €"), vec![
        ("", tr("None")),
        ("compose:ralt", tr("Right Alt")),
        ("compose:rctrl", tr("Right Ctrl")),
        ("compose:rwin", tr("Right Super")),
        ("compose:menu", tr("Menu")),
    ]);
    page
}

/// A Central do Swaydesk instalada: ela já tem os layouts, a repetição e o básico do mouse.
pub(super) fn swaydesk_settings() -> bool {
    glib::find_program_in_path("swaydesk-settings").is_some()
}

/// O valor que o teclado usa: o de uma linha lida depois do nosso arquivo, quando há uma.
fn in_use(state: &State, key: Key) -> String {
    match state.conflict(key) {
        Some(_) => state.without_ours(key).unwrap_or_default(),
        None => state.effective(key),
    }
}

fn from_settings(conflict: &Conflict) -> bool {
    conflict.file.file_name().is_some_and(|n| n == keyboard::SETTINGS_FILE)
}

/// A Central gravou o `xkb_options`: a escolha é dela, mesmo quando um arquivo do usuário, lido depois, ainda a vence.
fn set_in_settings(state: &State) -> bool {
    state.conflicts.iter().any(|c| c.key == OPTIONS && from_settings(c))
}

/// Uma escolha dentro do `xkb_options`. Uma opção que não está na lista deixa a escolha em branco.
fn option(app: &Rc<Tweaker>, page: &gtk4::Box, group: Group, title: &str, options: Vec<(&'static str, String)>) {
    let labels: Vec<&str> = options.iter().map(|(_, l)| l.as_str()).collect();
    let dropdown = gtk4::DropDown::from_strings(&labels);
    let values: Vec<&'static str> = options.iter().map(|(v, _)| *v).collect();
    row_with(app, page, title, &dropdown, Row {
        restore: Box::new(move |app| app.edit(move |tweaks, state| {
            let before = state.without_ours(OPTIONS);
            let list = keyboard::restored(tweaks.get(OPTIONS).unwrap_or(""), before.as_deref().unwrap_or(""), group);
            put_options(tweaks, list, before.as_deref())
        })),
        changed: Box::new(move |state| {
            let before = state.without_ours(OPTIONS).unwrap_or_default();
            !set_in_settings(state) && state.tweaks.get(OPTIONS).is_some_and(|ours| keyboard::option(ours, group) != keyboard::option(&before, group))
        }),
        warning: Box::new(|state| match state.conflict(OPTIONS) {
            Some(c) if from_settings(c) => Some(tr("Set in Swaydesk's Settings, under Keyboard")),
            conflict => conflict.map(conflict_text),
        }),
    });
    let weak = Rc::downgrade(app);
    let values_ = values.clone();
    dropdown.connect_selected_notify(move |d| {
        let (Some(app), Some(value)) = (weak.upgrade(), values_.get(d.selected() as usize).copied()) else { return };
        if !app.updating.get() {
            app.edit(move |tweaks, state| {
                let before = state.without_ours(OPTIONS);
                let list = keyboard::with_option(&in_use(state, OPTIONS), group, value);
                put_options(tweaks, keyboard::to_write(&list, before.as_deref().unwrap_or("")), before.as_deref())
            });
        }
    });
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        let list = in_use(state, OPTIONS);
        let now = keyboard::option(&list, group);
        dropdown.set_selected(values.iter().position(|v| *v == now).map_or(gtk4::INVALID_LIST_POSITION, |i| i as u32));
        dropdown.set_sensitive(!set_in_settings(state));
    }));
}

/// Grava a lista, ou tira a linha do app (`None`) e volta à do config.
fn put_options(tweaks: &mut Tweaks, list: Option<String>, before: Option<&str>) -> Result<apply::Apply, String> {
    let Some(list) = list else {
        tweaks.unset(OPTIONS);
        return Ok(apply::restore(OPTIONS, before));
    };
    tweaks.set(OPTIONS, &list).map_err(|e| e.value)?;
    Ok(apply::change(OPTIONS, &list))
}

/// Os layouts em uso; sem nenhum no config, o que o Sway usa (a variável do xkb, ou `us`).
fn layouts_in_use(state: &State) -> Vec<Layout> {
    let list = keyboard::layouts(&in_use(state, LAYOUT), &in_use(state, VARIANT));
    if !list.is_empty() {
        return list;
    }
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    let system = keyboard::layouts(&var("XKB_DEFAULT_LAYOUT"), &var("XKB_DEFAULT_VARIANT"));
    if system.is_empty() { keyboard::layouts("us", "") } else { system }
}

/// O layout da posição `index`: o segundo pode ser nenhum. Os outros ficam como estão.
fn layout(app: &Rc<Tweaker>, page: &gtk4::Box, index: usize, title: &str, catalog: &Rc<Vec<Named>>) {
    let first = usize::from(index > 0);
    let none = (index > 0).then(|| tr("None"));
    let names: Vec<&str> = none.as_deref().into_iter().chain(catalog.iter().map(|n| n.name.as_str())).collect();
    let dropdown = gtk4::DropDown::from_strings(&names);
    dropdown.set_expression(Some(gtk4::PropertyExpression::new(
        gtk4::StringObject::static_type(), None::<&gtk4::Expression>, "string",
    )));
    dropdown.set_enable_search(true);
    // "Brazil" acha "Portuguese (Brazil)"
    dropdown.set_search_match_mode(gtk4::StringFilterMatchMode::Substring);
    // Uma linha só no arquivo para os dois: o restaurar e o aviso ficam no primeiro
    row_with(app, page, title, &dropdown, Row {
        restore: Box::new(|app| app.edit(|tweaks, state| {
            tweaks.unset(LAYOUT);
            tweaks.unset(VARIANT);
            let variant = state.without_ours(VARIANT).unwrap_or_default();
            Ok(keyboard::restore_layouts(state.without_ours(LAYOUT).as_deref(), &variant))
        })),
        changed: Box::new(move |state| index == 0 && state.tweaks.get(LAYOUT).is_some()),
        warning: Box::new(move |state| state.conflict(LAYOUT).or(state.conflict(VARIANT)).filter(|_| index == 0).map(conflict_text)),
    });
    let weak = Rc::downgrade(app);
    let list = catalog.clone();
    dropdown.connect_selected_notify(move |d| {
        let Some(app) = weak.upgrade().filter(|app| !app.updating.get()) else { return };
        let selected = d.selected() as usize;
        let chosen = selected.checked_sub(first).and_then(|i| list.get(i)).map(|n| n.layout.clone());
        // Sem nada escolhido (o GTK, ao filtrar a busca) não é "Nenhum"
        if chosen.is_none() && (first == 0 || selected != 0) {
            return;
        }
        app.edit(move |tweaks, state| {
            let mut all = layouts_in_use(state);
            match chosen {
                Some(new) if index < all.len() => all[index] = new,
                Some(new) => all.push(new),
                None if index < all.len() => drop(all.remove(index)),
                None => {}
            }
            let (layout, variant) = keyboard::layout_values(&all);
            tweaks.set(LAYOUT, &layout).map_err(|e| e.value)?;
            tweaks.set(VARIANT, &variant).map_err(|e| e.value)?;
            Ok(keyboard::change_layouts(&layout, &variant))
        });
    });
    let catalog = catalog.clone();
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        let position = match layouts_in_use(state).get(index) {
            Some(now) => catalog.iter().position(|n| n.layout == *now).map(|i| i + first),
            None => Some(0),
        };
        dropdown.set_selected(position.map_or(gtk4::INVALID_LIST_POSITION, |i| i as u32));
    }));
}

/// Os layouts instalados, com o nome na língua da sessão.
fn catalog() -> Vec<Named> {
    let text = ["/usr/share/xkeyboard-config-2/rules/evdev.lst", "/usr/share/X11/xkb/rules/evdev.lst"]
        .iter()
        .find_map(|path| std::fs::read(path).ok())
        .unwrap_or_default();
    let mut list = keyboard::catalog(&String::from_utf8_lossy(&text));
    for item in &mut list {
        item.name = crate::i18n::layout_name(&item.name);
    }
    list.sort_by_key(|item| item.name.to_lowercase());
    list
}
