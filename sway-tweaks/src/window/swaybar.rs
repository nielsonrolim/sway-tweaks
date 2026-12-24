//! A página "Barra": a barra do próprio Sway (a swaybar), quando o config tem uma só.

use sway_tweaks_logic::bar::{Bar, Which, STATUS};

use super::*;

pub(super) fn page_bar(app: &Rc<Tweaker>) -> gtk4::Box {
    let page = page();
    let notice = label("");
    page.append(&notice);
    let remove = gtk4::Button::with_label(&tr("Remove these settings"));
    remove.set_halign(gtk4::Align::Start);
    page.append(&remove);
    let weak = Rc::downgrade(app);
    remove.connect_clicked(move |_| {
        if let Some(app) = weak.upgrade() {
            remove_all(&app);
        }
    });
    let controls = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    page.append(&controls);
    choice(app, &controls, Key::Bar(Bar::Position), &tr("Position"), vec![("top", tr("Top")), ("bottom", tr("Bottom"))]);
    choice(app, &controls, Key::Bar(Bar::Mode), &tr("Show the bar"), vec![
        ("dock", tr("Always")),
        ("hide", tr("While the modifier key is held")),
        ("invisible", tr("Never")),
    ]);
    font(app, &controls);
    switch(app, &controls, Key::Bar(Bar::WorkspaceButtons), &tr("Workspace buttons"));
    switch(app, &controls, Key::Bar(Bar::StripNumbers), &tr("Hide the number in workspace names such as “1: web”"));
    tray(app, &controls);
    status(app, &controls);

    let title = label(&tr("Colours"));
    title.add_css_class("heading");
    controls.append(&title);
    for (bar, title) in [
        (Bar::Background, tr("Background")),
        (Bar::Statusline, tr("Text")),
        (Bar::Separator, tr("Separator")),
    ] {
        colours(app, &controls, Key::Bar(bar), &[title.clone()], &title);
    }
    let names = [tr("Border"), tr("Background"), tr("Text")];
    controls.append(&label(&tr("Workspace buttons: border, background and text")));
    for (bar, title) in [
        (Bar::FocusedWorkspace, tr("Focused workspace")),
        (Bar::ActiveWorkspace, tr("Workspace on another screen")),
        (Bar::InactiveWorkspace, tr("Other workspaces")),
        (Bar::UrgentWorkspace, tr("Urgent workspace")),
    ] {
        colours(app, &controls, Key::Bar(bar), &names, &title);
    }
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        let text = explain(state);
        controls.set_visible(text.is_none());
        notice.set_visible(text.is_some());
        notice.set_text(&text.unwrap_or_default());
        // Também com a barra depois do nosso arquivo: os ajustes já gravados não valem para ela
        remove.set_visible(state.bar == Which::Orphan || (state.bar == Which::AfterOurs && state.tweaks.bar_id().is_some()));
    }));
    page
}

/// Por que a página não tem controles, ou `None` quando tem.
fn explain(state: &State) -> Option<String> {
    Some(match &state.bar {
        Which::One(_) => return None,
        Which::None if matches!(state.auto.state.setup, autotiling::Setup::Swaydesk { .. }) => {
            tr("Swaydesk has its own bar: change it in Settings, under Desktop.")
        }
        Which::None => tr("Your Sway config has no bar of Sway's own."),
        Which::Several => tr("Your Sway config has more than one bar, or one with an unusual name: change them there."),
        Which::Program(program) => tr("{program} draws the bar of your Sway config: change it there.").replace("{program}", program),
        Which::AfterOurs => tr("Your Sway config has its bar after the line that includes Sway Tweaks. Move that line to the end to change the bar here."),
        Which::Orphan => tr("Your Sway config no longer has the bar these settings are for, so they open another one."),
    })
}

fn font(app: &Rc<Tweaker>, page: &gtk4::Box) {
    let key = Key::Bar(Bar::Font);
    let button = gtk4::FontDialogButton::new(Some(gtk4::FontDialog::new()));
    row(app, page, key, &tr("Font"), &button);
    let weak = Rc::downgrade(app);
    button.connect_font_desc_notify(move |b| {
        if let (Some(app), Some(font)) = (weak.upgrade(), b.font_desc()) {
            // O Pango põe uma vírgula depois de uma família que termina como um estilo; ela separaria os comandos
            app.change(key, Some(font.to_str().replace(',', "")));
        }
    });
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        button.set_font_desc(&gtk4::pango::FontDescription::from_string(&state.effective(key)));
    }));
}

/// Uma lista que muda com o estado: `options` dá os pares (valor, rótulo) e a posição do que vale.
fn list(app: &Rc<Tweaker>, page: &gtk4::Box, key: Key, title: &str, options: impl Fn(&State) -> (Vec<(String, String)>, usize) + 'static) {
    let dropdown = gtk4::DropDown::from_strings(&[]);
    row(app, page, key, title, &dropdown);
    let values: Rc<RefCell<Vec<String>>> = Rc::default();
    let weak = Rc::downgrade(app);
    let shown = values.clone();
    dropdown.connect_selected_notify(move |d| {
        let Some(app) = weak.upgrade().filter(|app| !app.updating.get()) else { return };
        let value = shown.borrow().get(d.selected() as usize).cloned();
        if let Some(value) = value {
            app.change(key, Some(value).filter(|v| !v.is_empty()));
        }
    });
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        let (options, selected) = options(state);
        let labels: Vec<&str> = options.iter().map(|(_, l)| l.as_str()).collect();
        dropdown.set_model(Some(&gtk4::StringList::new(&labels)));
        values.replace(options.iter().map(|(v, _)| v.clone()).collect());
        dropdown.set_selected(selected as u32);
    }));
}

/// A bandeja: em todas as telas, em nenhuma ou numa das ligadas agora.
fn tray(app: &Rc<Tweaker>, page: &gtk4::Box) {
    let key = Key::Bar(Bar::TrayOutput);
    let window = app.window.clone();
    list(app, page, key, &tr("System tray"), move |state| {
        let mut options = vec![("*".to_string(), tr("On every screen")), ("none".to_string(), tr("Nowhere"))];
        let screens = WidgetExt::display(&window).monitors();
        let names = screens.iter::<gdk::Monitor>().filter_map(Result::ok).filter_map(|m| m.connector());
        let current = state.effective(key);
        // A tela escolhida pode estar desligada agora
        for name in names.map(String::from).chain([current.clone()]) {
            if !options.iter().any(|(v, _)| *v == name) {
                options.push((name.clone(), tr("On {screen}").replace("{screen}", &name)));
            }
        }
        let selected = options.iter().position(|(v, _)| *v == current).unwrap_or(0);
        (options, selected)
    });
}

/// O programa de status: o do config, nenhum ou um dos conhecidos que estiver instalado.
fn status(app: &Rc<Tweaker>, page: &gtk4::Box) {
    let key = Key::Bar(Bar::StatusCommand);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let installed: Vec<&str> = STATUS.into_iter().filter(|name| std::env::split_paths(&path).any(|dir| dir.join(name).is_file())).collect();
    list(app, page, key, &tr("Status text"), move |state| {
        let ours = state.tweaks.get(key);
        let mut options = vec![(String::new(), tr("As in your Sway config")), ("-".to_string(), tr("None"))];
        for name in installed.iter().copied().chain(ours) {
            if !options.iter().any(|(v, _)| v == name) {
                options.push((name.to_string(), name.to_string()));
            }
        }
        let selected = ours.and_then(|v| options.iter().position(|(o, _)| o == v)).unwrap_or(0);
        (options, selected)
    });
}

/// Tira do arquivo todos os ajustes da barra. A que eles abriram só fecha quando o Sway recarrega.
fn remove_all(app: &Rc<Tweaker>) {
    if app.busy.get() {
        app.when_free(None, remove_all);
        return;
    }
    let (tweaks, ours) = {
        let state = app.state.borrow();
        let mut tweaks = state.tweaks.clone();
        tweaks.clear_bar();
        (tweaks, state.paths.ours.clone())
    };
    app.in_background(
        move || save_and_apply(&ours, &tweaks, &[]),
        |app, errors| {
            if errors.is_empty() {
                app.reload_bar.set_reveal_child(true);
            }
            app.show_errors(&errors);
        },
    );
}
