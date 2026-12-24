//! A página "Atalhos": as combinações da pessoa, com um app da lista ou um comando digitado.

use sway_tweaks_logic::shortcuts::{self, BadCommand, Combo, Used};

use super::*;

/// Um app instalado: o nome e o comando dele.
struct App {
    name: String,
    command: String,
}

pub(super) fn page_keys(app: &Rc<Tweaker>) -> gtk4::Box {
    let page = page();
    let list = gtk4::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk4::SelectionMode::None);
    page.append(&list);
    new_shortcut(app, &page);
    let weak = Rc::downgrade(app);
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        for (combo, command) in state.tweaks.shortcuts() {
            list.append(&line(&weak, combo, command, state));
        }
        list.set_visible(state.tweaks.shortcuts().next().is_some());
    }));
    page
}

fn line(app: &std::rc::Weak<Tweaker>, combo: &Combo, command: &str, state: &State) -> gtk4::Box {
    let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    line.set_margin_start(6);
    let keys = label(&shown(combo));
    keys.set_width_chars(20);
    line.append(&keys);
    let texts = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    texts.set_hexpand(true);
    texts.set_valign(gtk4::Align::Center);
    texts.append(&label(command));
    let used = used_by(state, combo);
    if let Some(used) = used.as_ref().filter(|u| u.wins) {
        let warning = label(&place(&tr("Set again in {file}, line {line}, which wins over this setting"), used));
        warning.add_css_class("warning");
        warning.add_css_class("caption");
        texts.append(&warning);
    }
    line.append(&texts);
    let remove = gtk4::Button::from_icon_name("list-remove-symbolic");
    remove.set_tooltip_text(Some(&tr("Remove")));
    remove.add_css_class("flat");
    remove.set_valign(gtk4::Align::Center);
    line.append(&remove);
    let (app, combo) = (app.clone(), combo.clone());
    remove.connect_clicked(move |_| {
        if let Some(app) = app.upgrade() {
            remove_shortcut(&app, combo.clone());
        }
    });
    line
}

/// `Super+Shift+x`: o Super e o Alt com o nome da tecla, não o do Sway.
fn shown(combo: &Combo) -> String {
    combo.to_string().replace("Mod4+", "Super+").replace("Mod1+", "Alt+")
}

fn place(text: &str, used: &Used) -> String {
    let file = used.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    text.replace("{file}", &file).replace("{line}", &used.line.to_string()).replace("{command}", &used.command)
}

fn used_by(state: &State, combo: &Combo) -> Option<Used> {
    shortcuts::used_by(&state.directives, &state.paths.ours, combo)
}

/// As três peças de um atalho novo: a combinação, apertada; o app, ou "um comando" com o campo ao lado; e Adicionar.
fn new_shortcut(app: &Rc<Tweaker>, page: &gtk4::Box) {
    let title = label(&tr("New shortcut"));
    title.add_css_class("heading");
    page.append(&title);
    let chosen: Rc<RefCell<Option<Combo>>> = Rc::default();
    let apps = Rc::new(installed_apps());
    let grid = gtk4::Grid::new();
    grid.set_row_spacing(12);
    grid.set_column_spacing(12);
    let keys = gtk4::ToggleButton::with_label(&tr("Choose the keys"));
    keys.set_hexpand(true);
    let field = |row: i32, name: String, control: &gtk4::Widget| {
        grid.attach(&label(&name), 0, row, 1, 1);
        grid.attach(control, 1, row, 1, 1);
    };
    field(0, tr("Keys"), keys.upcast_ref());

    let names: Vec<String> = std::iter::once(tr("A command")).chain(apps.iter().map(|a| a.name.clone())).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let what = gtk4::DropDown::from_strings(&names);
    what.set_expression(Some(gtk4::PropertyExpression::new(
        gtk4::StringObject::static_type(), None::<&gtk4::Expression>, "string",
    )));
    what.set_enable_search(true);
    field(1, tr("Opens"), what.upcast_ref());
    let command = gtk4::Entry::new();
    command.set_placeholder_text(Some("foot -e htop"));
    field(2, tr("Command"), command.upcast_ref());
    let c = command.clone();
    let list = apps.clone();
    what.connect_selected_notify(move |d| {
        // O comando do app fica à vista, e dá para mudar
        let app = (d.selected() as usize).checked_sub(1).and_then(|i| list.get(i));
        c.set_text(app.map_or("", |a| &a.command));
    });
    page.append(&grid);
    let add = gtk4::Button::with_label(&tr("Add"));
    add.set_halign(gtk4::Align::End);
    page.append(&add);

    capture(app, &keys, &chosen);
    let weak = Rc::downgrade(app);
    let reading = Rc::new(Cell::new(false));
    let adder = Rc::new(move || {
        let Some(app) = weak.upgrade() else { return };
        let Some(combo) = chosen.borrow().clone() else {
            app.show_errors(&[tr("Choose the keys first.")]);
            return;
        };
        let text = command.text().trim().to_string();
        if let Err(why) = shortcuts::check_command(&text) {
            app.show_errors(&[explain(why)]);
            return;
        }
        // Um segundo clique durante a leitura pediria o mesmo atalho de novo
        if reading.replace(true) {
            return;
        }
        let (keys, chosen, what, command, reading) = (keys.clone(), chosen.clone(), what.clone(), command.clone(), reading.clone());
        with_fresh_config(&app, move |app| {
            reading.set(false);
            let variable = shortcuts::config_variable(&app.state.borrow().directives, &text);
            if let Some(name) = variable {
                let why = tr("Sway would put its own {name} in this command. Use another name, or a script.");
                app.show_errors(&[why.replace("{name}", &name)]);
                return;
            }
            ask_and_add(app, combo, text, move || {
                chosen.replace(None);
                keys.set_label(&tr("Choose the keys"));
                what.set_selected(0);
                command.set_text("");
            });
        });
    });
    add.connect_clicked(move |_| adder());
}

fn explain(why: BadCommand) -> String {
    match why {
        BadCommand::Empty => tr("Type a command, or choose an app."),
        BadCommand::Separator => tr("Sway ends a command at ';' and ','. Put that part in quotes: sh -c 'first; second'."),
        BadCommand::OpenQuote => tr("A quote is not closed."),
        BadCommand::Unsupported => tr("Sway cannot run this from a shortcut. Put it in a script and use its name."),
    }
}

/// Com o botão apertado, a próxima combinação é a do atalho. Os atalhos do Sway ficam suspensos até lá: senão a
/// combinação em uso faria o que já faz.
fn capture(app: &Rc<Tweaker>, keys: &gtk4::ToggleButton, chosen: &Rc<RefCell<Option<Combo>>>) {
    let weak = Rc::downgrade(app);
    let show = chosen.clone();
    keys.connect_toggled(move |button| {
        let Some(app) = weak.upgrade() else { return };
        let surface = app.window.surface().and_downcast::<gdk::Toplevel>();
        if button.is_active() {
            button.set_label(&tr("Press the keys (Esc cancels)"));
            if let Some(surface) = surface {
                surface.inhibit_system_shortcuts(None::<&gdk::Event>);
            }
        } else {
            let text = show.borrow().as_ref().map_or_else(|| tr("Choose the keys"), shown);
            button.set_label(&text);
            if let Some(surface) = surface {
                surface.restore_system_shortcuts();
            }
        }
    });
    keys.connect_has_focus_notify(|button| {
        if !button.has_focus() {
            button.set_active(false);
        }
    });
    let controller = gtk4::EventControllerKey::new();
    // Antes do botão e da janela: o Espaço, o Tab e o Enter também podem ser a tecla
    controller.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let weak = Rc::downgrade(app);
    let (button, chosen) = (keys.clone(), chosen.clone());
    controller.connect_key_pressed(move |controller, key, code, state| {
        let Some(app) = weak.upgrade() else { return glib::Propagation::Proceed };
        if !button.is_active() {
            return glib::Propagation::Proceed;
        }
        let event_is_modifier = controller.current_event().and_then(|e| e.downcast::<gdk::KeyEvent>().ok()).is_some_and(|e| e.is_modifier());
        if event_is_modifier {
            return glib::Propagation::Stop;
        }
        let modifiers = [
            (gdk::ModifierType::SUPER_MASK, "Mod4"), (gdk::ModifierType::CONTROL_MASK, "Ctrl"),
            (gdk::ModifierType::ALT_MASK, "Mod1"), (gdk::ModifierType::SHIFT_MASK, "Shift"),
        ];
        let mut parts: Vec<String> = modifiers.iter().filter(|(m, _)| state.contains(*m)).map(|(_, n)| n.to_string()).collect();
        if key == gdk::Key::Escape && parts.is_empty() {
            button.set_active(false);
            return glib::Propagation::Stop;
        }
        // O Sway compara a tecla sem o Shift: Shift+1 é `Shift+1`, não `Shift+exclam`
        let group = controller.group() as i32;
        let plain = WidgetExt::display(&button)
            .map_keycode(code)
            .and_then(|keys| keys.into_iter().find(|(k, _)| k.group() == group && k.level() == 0).map(|(_, key)| key))
            .unwrap_or(key);
        parts.push(plain.name().map(|n| n.to_string()).unwrap_or_default());
        match Combo::parse(&parts.join("+")).filter(Combo::usable) {
            Some(combo) => {
                app.show_errors(&[]);
                chosen.replace(Some(combo));
                button.set_active(false);
            }
            None => app.show_errors(&[tr("Use Super, Ctrl or Alt with another key.")]),
        }
        glib::Propagation::Stop
    });
    keys.add_controller(controller);
}

/// Os apps do menu, por nome. Os que pedem um terminal ficam de fora: o Sway não abre um.
fn installed_apps() -> Vec<App> {
    let mut apps: Vec<App> = gio::AppInfo::all()
        .into_iter()
        .filter(|a| a.should_show() && !needs_terminal(a.id().as_deref().unwrap_or("")))
        .filter_map(|a| {
            let command = shortcuts::app_command(a.commandline()?.to_str()?)?;
            Some(App { name: a.display_name().to_string(), command })
        })
        .collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

fn needs_terminal(id: &str) -> bool {
    std::iter::once(glib::user_data_dir())
        .chain(glib::system_data_dirs())
        .map(|dir| dir.join("applications").join(id))
        .find(|path| path.is_file())
        .is_some_and(|path| {
            let file = glib::KeyFile::new();
            file.load_from_file(path, glib::KeyFileFlags::NONE).is_ok() && file.boolean("Desktop Entry", "Terminal").unwrap_or(false)
        })
}

/// Lê o config de novo antes de `f`: a pessoa pode ter mudado um arquivo com a janela aberta.
fn with_fresh_config(app: &Rc<Tweaker>, f: impl FnOnce(&Rc<Tweaker>) + 'static) {
    app.when_free(None, move |app| app.in_background(|| (), move |app, ()| f(app)));
}

/// Uma combinação em uso: a que valeria sobre a nossa não se grava; a outra, só depois de perguntar.
fn ask_and_add(app: &Rc<Tweaker>, combo: Combo, command: String, done: impl Fn() + 'static) {
    let (used, ours) = {
        let state = app.state.borrow();
        let ours = state.tweaks.shortcuts().find(|(c, _)| **c == combo).map(|(_, command)| command.to_string());
        (used_by(&state, &combo), ours)
    };
    let current = match (&used, ours) {
        (Some(used), _) if used.wins => {
            app.show_errors(&[place(&tr("These keys are set in {file}, line {line}, and Sway Tweaks cannot replace that. Change them there."), used)]);
            return;
        }
        (_, Some(ours)) => ours,
        (Some(used), None) => used.command.clone(),
        (None, None) => {
            add_shortcut(app, combo, command);
            done();
            return;
        }
    };
    let dialog = gtk4::AlertDialog::builder()
        .message(tr("Replace what {keys} does?").replace("{keys}", &shown(&combo)))
        .detail(tr("Now: {command}").replace("{command}", &current))
        .buttons([tr("Cancel"), tr("Replace")])
        .cancel_button(0)
        .default_button(0)
        .modal(true)
        .build();
    let weak = Rc::downgrade(app);
    dialog.choose(Some(&app.window), None::<&gio::Cancellable>, move |answer| {
        let Some(app) = weak.upgrade() else { return };
        if answer == Ok(1) {
            add_shortcut(&app, combo.clone(), command.clone());
            done();
        }
    });
}

fn add_shortcut(app: &Rc<Tweaker>, combo: Combo, command: String) {
    change_shortcuts(app, move |tweaks, _| {
        let plan = shortcuts::add(&combo, &command);
        tweaks.add_shortcut(combo, &command).map(|()| plan)
    });
}

fn remove_shortcut(app: &Rc<Tweaker>, combo: Combo) {
    change_shortcuts(app, move |tweaks, state| {
        let command = tweaks.shortcuts().find(|(c, _)| **c == combo).map(|(_, c)| c.to_string()).unwrap_or_default();
        tweaks.remove_shortcut(&combo);
        Ok(shortcuts::remove(&combo, &command, used_by(state, &combo).is_some()))
    });
}

/// Parte do estado de quando começa: um trabalho em curso termina antes.
fn change_shortcuts(app: &Rc<Tweaker>, edit: impl FnOnce(&mut Tweaks, &State) -> Result<apply::Apply, String> + 'static) {
    if app.busy.get() {
        app.when_free(None, move |app| change_shortcuts(app, edit));
        return;
    }
    let (tweaks, plan, ours) = {
        let state = app.state.borrow();
        let mut tweaks = state.tweaks.clone();
        let plan = edit(&mut tweaks, &state);
        (tweaks, plan, state.paths.ours.clone())
    };
    let plan = match plan {
        Ok(plan) => plan,
        Err(value) => {
            app.show_errors(&[format!("{}: {value}", tr("Invalid value"))]);
            return;
        }
    };
    app.in_background(
        move || save_and_apply(&ours, &tweaks, &plan.commands),
        move |app, errors| {
            if plan.reload && errors.is_empty() {
                app.reload_bar.set_reveal_child(true);
            }
            app.show_errors(&errors);
        },
    );
}
