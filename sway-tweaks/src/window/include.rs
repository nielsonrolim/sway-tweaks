//! A faixa do Sway puro que não lê a pasta do app: perguntar uma vez e acrescentar a linha de include.

use super::*;

/// Acrescenta a linha e recarrega. Um segundo clique, que esperou o primeiro terminar, já a encontra.
fn include_now(app: &Rc<Tweaker>) {
    let (main, paths) = {
        let state = app.state.borrow();
        if state.read {
            return;
        }
        (state.main.clone(), state.paths.clone())
    };
    app.in_background(
        move || match add_include(main.as_deref(), &paths) {
            Ok(()) => sway::command("reload"),
            Err(e) => vec![e],
        },
        |app, errors| app.show_errors(&errors),
    );
}

/// No Sway puro, o config em uso não lê a pasta do app: perguntar uma vez e acrescentar a linha.
pub(super) fn include_bar(app: &Rc<Tweaker>) -> gtk4::Box {
    let bar = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    bar.add_css_class("card");
    bar.set_margin_top(12);
    bar.set_margin_start(12);
    bar.set_margin_end(12);
    let text = label("");
    let line = label("");
    line.set_selectable(true);
    line.add_css_class("monospace");
    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let yes = gtk4::Button::with_label(&tr("Add the line and reload Sway"));
    yes.add_css_class("suggested-action");
    let no = gtk4::Button::with_label(&tr("Not now"));
    buttons.append(&yes);
    buttons.append(&no);
    for w in [text.upcast_ref::<gtk4::Widget>(), line.upcast_ref(), buttons.upcast_ref()] {
        w.set_margin_start(12);
        w.set_margin_end(12);
    }
    bar.append(&text);
    bar.append(&line);
    bar.append(&buttons);
    let declined = Rc::new(Cell::new(false));
    let weak = Rc::downgrade(app);
    yes.connect_clicked(move |_| {
        if let Some(app) = weak.upgrade() {
            app.when_free(None, include_now);
        }
    });
    let d = declined.clone();
    let weak = Rc::downgrade(app);
    no.connect_clicked(move |_| {
        d.set(true);
        if let Some(app) = weak.upgrade() {
            app.settle();
        }
    });
    let bar_ = bar.clone();
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        bar_.set_visible(!state.read);
        if state.read {
            return;
        }
        let dir = state.paths.ours.parent().unwrap_or(Path::new("/"));
        let include = session::include_line(dir, &state.paths.home);
        line.set_text(&include);
        let target = user_config(state.main.as_deref(), &state.paths);
        if state.shared_with_i3() {
            text.set_text(&tr("Sway reads {config}, which i3 also reads and which cannot take Sway-only settings. To use them, add this line to a config that only Sway reads:")
                .replace("{config}", &target.display().to_string()));
            buttons.set_visible(false);
        } else if state.only_show_include() {
            let main = state.main.as_deref().unwrap_or(Path::new("")).display().to_string();
            text.set_text(&tr("Sway was started with {config}. To use these settings, add this line at the end of it:")
                .replace("{config}", &main));
            buttons.set_visible(false);
        } else if declined.get() {
            text.set_text(&tr("Sway does not read these settings yet. To use them, add this line at the end of {config}:")
                .replace("{config}", &target.display().to_string()));
            buttons.set_visible(false);
        } else {
            text.set_text(&tr("Sway does not read these settings yet. Sway Tweaks can add this line at the end of {config}:")
                .replace("{config}", &target.display().to_string()));
            buttons.set_visible(true);
        }
    }));
    bar
}

/// O config que recebe a linha: o que o Sway lê, ou o novo `~/.config/sway/config` quando ele lê o do sistema.
fn user_config(main: Option<&Path>, paths: &Paths) -> PathBuf {
    match main {
        Some(main) if !main.starts_with("/etc") => main.to_path_buf(),
        _ => paths.config_home.join("sway/config"),
    }
}

/// Acrescenta a linha de include (uma vez só); roda na thread.
fn add_include(main: Option<&Path>, paths: &Paths) -> Result<(), String> {
    use std::io::Write;
    let dir = paths.ours.parent().unwrap_or(Path::new("/"));
    let line = session::include_line(dir, &paths.home);
    let target = user_config(main, paths);
    let err = |e: std::io::Error| format!("{}: {e}", target.display());
    if main == Some(target.as_path()) {
        // Acrescenta no fim do arquivo (ou do destino do link): nada do que já está nele muda
        let current = std::fs::read_to_string(&target).map_err(err)?;
        if session::has_include(&current, &line) {
            return Ok(());
        }
        let text = session::with_include(Some(&current), "", &line);
        let mut file = std::fs::OpenOptions::new().append(true).open(&target).map_err(err)?;
        file.write_all(text[current.len()..].as_bytes()).map_err(err)?;
        file.sync_all().map_err(err)
    } else {
        let system = main.map(std::fs::read_to_string).transpose().map_err(err)?.unwrap_or_default();
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(err)?;
        }
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&target).map_err(err)?;
        file.write_all(session::with_include(None, &system, &line).as_bytes()).map_err(err)?;
        file.sync_all().map_err(err)
    }
}
