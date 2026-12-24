//! A página "Áreas de trabalho e layout": o layout, a organização automática e as regras de flutuar.

use super::*;

pub(super) fn page_workspaces(app: &Rc<Tweaker>) -> gtk4::Box {
    let page = page();
    choice(app, &page, Key::WorkspaceLayout, &tr("Layout of new workspaces"), vec![
        ("default", tr("Side by side")),
        ("stacking", tr("Stacked")),
        ("tabbed", tr("Tabbed")),
    ]);
    switch(app, &page, Key::WorkspaceAutoBackAndForth, &tr("Switching to the current workspace goes back to the previous one"));
    auto_tiling(app, &page);
    float_rules(app, &page);
    page
}

fn auto_tiling(app: &Rc<Tweaker>, page: &gtk4::Box) {
    let path = std::env::var("PATH").unwrap_or_default();
    let tools = autotiling::installed(&path);
    let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    let name = label(&tr("Automatic tiling"));
    name.set_hexpand(true);
    line.append(&name);
    let warning = label("");
    warning.add_css_class("caption");
    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    outer.append(&line);
    outer.append(&warning);
    page.append(&outer);
    if tools.is_empty() {
        let names: Vec<&str> = autotiling::TOOLS.iter().map(|t| t.package).collect();
        line.append(&label(&tr("None (install the {package} package)").replace("{package}", &names.join(", "))));
        return;
    }
    let mut choices = vec![(Choice::None, tr("None"))];
    choices.extend(tools.iter().map(|t| (t.choice, match t.choice {
        Choice::Spiral => tr("Spiral"),
        Choice::None => tr("None"),
    })));
    let labels: Vec<&str> = choices.iter().map(|(_, l)| l.as_str()).collect();
    let dropdown = gtk4::DropDown::from_strings(&labels);
    line.append(&dropdown);
    let values: Vec<Choice> = choices.iter().map(|(c, _)| *c).collect();
    let weak = Rc::downgrade(app);
    let values_ = values.clone();
    dropdown.connect_selected_notify(move |d| {
        let Some(app) = weak.upgrade() else { return };
        if app.updating.get() {
            return;
        }
        let Some(&choice) = values_.get(d.selected() as usize) else { return };
        choose_auto(&app, choice);
    });
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        if let Some(i) = values.iter().position(|c| *c == state.auto.current) {
            dropdown.set_selected(i as u32);
        }
        let mut notes = Vec::new();
        if state.auto.state.user_runs_own {
            notes.push(tr("Your own Sway config already starts autotiling; Sway Tweaks leaves it alone."));
        }
        notes.extend(state.auto.error.clone());
        warning.set_text(&notes.join("\n"));
        warning.set_visible(!notes.is_empty());
    }));
}

/// A organização automática: grava o `exec` (sem o Swaydesk) e inicia ou para a ferramenta.
fn choose_auto(app: &Rc<Tweaker>, choice: Choice) {
    if app.busy.get() {
        app.when_free(None, move |app| choose_auto(app, choice));
        return;
    }
    let (auto, tweaks, ours) = {
        let state = app.state.borrow();
        (state.auto.state.clone(), state.tweaks.clone(), state.paths.ours.clone())
    };
    app.in_background(
        move || {
            // Os autotiling de agora, não os do retrato: um iniciado há pouco (o Python ainda começando) não
            // estava nele, e o plano de parar sairia sem o Kill
            let mut auto = auto;
            auto.running = running_now();
            let plan = autotiling::plan(&auto, choice);
            let mut new = tweaks.clone();
            if let Err(line) = new.set_exec(plan.exec_line.as_deref()) {
                return vec![format!("{}: {line}", tr("Invalid value"))];
            }
            if new != tweaks {
                if let Err(e) = save::save(&ours, &new, save::sway_validate) {
                    return vec![save_message(&ours, e)];
                }
            }
            let errors = sway::run_steps(&plan.steps);
            // Depois de iniciar, espera o processo aparecer (até 3 s), para o retrato seguinte já o ver
            if errors.is_empty() && choice != Choice::None && matches!(auto.setup, autotiling::Setup::Own) {
                let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
                while running_now().is_empty() && std::time::Instant::now() < until {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
            errors
        },
        |app, errors| app.show_errors(&errors),
    );
}

fn float_rules(app: &Rc<Tweaker>, page: &gtk4::Box) {
    page.append(&label(&tr("Windows that open floating (by app ID)")));
    let list = gtk4::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk4::SelectionMode::None);
    page.append(&list);
    let add = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let entry = gtk4::Entry::new();
    entry.set_placeholder_text(Some("org.gnome.Calculator"));
    entry.set_hexpand(true);
    let button = gtk4::Button::with_label(&tr("Add"));
    add.append(&entry);
    add.append(&button);
    page.append(&add);
    let hint = label(&tr("The app ID of an open window: swaymsg -t get_tree, \"app_id\""));
    hint.add_css_class("caption");
    hint.add_css_class("dim-label");
    page.append(&hint);
    let adder = {
        let weak = Rc::downgrade(app);
        let entry = entry.clone();
        move || {
            let Some(app) = weak.upgrade() else { return };
            let app_id = entry.text().trim().to_string();
            if !valid_app_id(&app_id) {
                app.show_errors(&[tr("An app ID has only letters, digits, '.', '-' and '_'.")]);
                return;
            }
            entry.set_text("");
            add_float_rule(&app, app_id);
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
        for app_id in state.tweaks.float_rules() {
            let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
            line.set_margin_start(6);
            let name = label(app_id);
            name.set_hexpand(true);
            line.append(&name);
            let remove = gtk4::Button::from_icon_name("list-remove-symbolic");
            remove.set_tooltip_text(Some(&tr("Remove")));
            remove.add_css_class("flat");
            line.append(&remove);
            list.append(&line);
            let weak = weak.clone();
            let app_id = app_id.to_string();
            remove.connect_clicked(move |_| {
                if let Some(app) = weak.upgrade() {
                    confirm_remove(&app, app_id.clone());
                }
            });
        }
        list.set_visible(state.tweaks.float_rules().next().is_some());
    }));
}

/// Tirar uma regra pede recarregar o Sway (decisão do usuário: avisar antes).
fn confirm_remove(app: &Rc<Tweaker>, app_id: String) {
    let dialog = gtk4::AlertDialog::builder()
        .message(tr("Remove the rule for {app_id}?").replace("{app_id}", &app_id))
        .detail(tr("Sway can only forget a rule by reloading its config: the bar and the programs started with exec_always restart."))
        .buttons([tr("Cancel"), tr("Remove and reload")])
        .cancel_button(0)
        .default_button(1)
        .modal(true)
        .build();
    let weak = Rc::downgrade(app);
    dialog.choose(Some(&app.window), None::<&gio::Cancellable>, move |answer| {
        let Some(app) = weak.upgrade() else { return };
        if answer != Ok(1) {
            return;
        }
        remove_float_rule(&app, app_id.clone());
    });
}

/// Os dois partem do estado de quando começam: um trabalho em curso termina antes (e entra na lista).
fn add_float_rule(app: &Rc<Tweaker>, app_id: String) {
    if app.busy.get() {
        app.when_free(None, move |app| add_float_rule(app, app_id));
        return;
    }
    let (mut tweaks, ours) = {
        let state = app.state.borrow();
        (state.tweaks.clone(), state.paths.ours.clone())
    };
    if let Err(e) = tweaks.add_float_rule(&app_id) {
        app.show_errors(&[format!("{}: {}", tr("Invalid value"), e.value)]);
        return;
    }
    let commands = apply::add_float_rule(&app_id).commands;
    app.in_background(move || save_and_apply(&ours, &tweaks, &commands), |app, errors| app.show_errors(&errors));
}

fn remove_float_rule(app: &Rc<Tweaker>, app_id: String) {
    if app.busy.get() {
        app.when_free(None, move |app| remove_float_rule(app, app_id));
        return;
    }
    let (mut tweaks, ours) = {
        let state = app.state.borrow();
        (state.tweaks.clone(), state.paths.ours.clone())
    };
    tweaks.remove_float_rule(&app_id);
    app.in_background(
        move || save_and_apply(&ours, &tweaks, &["reload".to_string()]),
        |app, errors| app.show_errors(&errors),
    );
}
