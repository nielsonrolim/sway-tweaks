//! Sway Tweaks: bordas, espaçamentos, foco e áreas de trabalho do Sway, gravados no
//! `~/.config/sway/config.d/40-sway-tweaks.conf` e aplicados na hora.
//!
//! uso: sway-tweaks            a janela (abrir de novo traz a que já está aberta)
//!      sway-tweaks --check    só confere que o binário carrega

mod i18n;
mod sway;
mod window;

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gio, glib};

/// Igual ao nome do .desktop e do metainfo: é como o Sway e as docks acham o ícone
const APP_ID: &str = "io.github.nielsonrolim.SwayTweaks";

const USAGE: &str = "usage: sway-tweaks   opens Sway Tweaks: borders, gaps, focus and workspaces of Sway";

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("--check") => return ExitCode::SUCCESS,
        Some("--help" | "-h") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some("--version") => {
            println!("sway-tweaks {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some(other) => {
            eprintln!("sway-tweaks: unknown argument {other}\n{USAGE}");
            return ExitCode::from(2);
        }
        None => {}
    }
    glib::set_prgname(Some(APP_ID));
    i18n::init();
    let app = gtk4::Application::new(Some(APP_ID), gio::ApplicationFlags::default());
    let window: Rc<RefCell<Option<Rc<window::Tweaker>>>> = Rc::new(RefCell::new(None));
    app.connect_activate(move |app| {
        if let Some(w) = app.active_window() {
            w.present();
            return;
        }
        *window.borrow_mut() = Some(window::open(app));
    });
    let code = app.run_with_args(&std::env::args().take(1).collect::<Vec<_>>());
    ExitCode::from(code.value() as u8)
}
