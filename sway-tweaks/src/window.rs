//! A janela: oito páginas de ajustes (uma por arquivo, em `window/`), cada controle ligado a uma chave do `model`.
//!
//! Cada mudança grava o `40-sway-tweaks.conf` (conferido pelo Sway antes) e aplica na hora pelo `swaymsg`;
//! o que só vale depois de recarregar o Sway mostra uma faixa com o botão de recarregar. Tudo o que espera
//! outro programa (o `sway -C`, o `swaymsg`, o `/proc`, o `sway-desktop-config`) roda numa thread, com a
//! janela insensível até a volta, para nunca travar o laço do GTK.

use std::cell::{Cell, RefCell};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};
use sway_tweaks_logic::autotiling::{self, Choice};
use sway_tweaks_logic::file::Tweaks;
use sway_tweaks_logic::input::Input;
use sway_tweaks_logic::model::{valid_app_id, valid_name, ClientClass, Key};
use sway_tweaks_logic::opacity::RANGE;
use sway_tweaks_logic::reader::{self, Conflict, Directive};
use sway_tweaks_logic::{apply, bar, save, session};

use crate::i18n::tr;
use crate::sway;

mod borders;
mod focus;
mod gaps;
mod include;
mod input;
mod keyboard;
mod keys;
mod opacity;
mod swaybar;
mod widgets;
mod workspaces;

use borders::{colours, page_borders};
use focus::page_focus;
use gaps::page_gaps;
use include::include_bar;
use input::page_input;
use keyboard::page_keyboard;
use keys::page_keys;
use swaybar::page_bar;
use widgets::*;
use workspaces::page_workspaces;

/// O valor de cada ajuste quando nada no config o define (sway(5), Sway 1.10).
fn sway_default(key: Key) -> &'static str {
    match key {
        Key::DefaultBorder | Key::DefaultFloatingBorder => "normal 2",
        Key::HideEdgeBorders => "none",
        Key::SmartBorders => "off",
        Key::GapsInner | Key::GapsOuter => "0",
        Key::SmartGaps => "off",
        Key::FocusFollowsMouse => "yes",
        Key::MouseWarping => "output",
        Key::FocusOnWindowActivation => "urgent",
        Key::FloatingModifier => "none",
        Key::WorkspaceLayout => "default",
        Key::WorkspaceAutoBackAndForth => "no",
        Key::ClientColor(ClientClass::Focused) => "#4c7899 #285577 #ffffff #2e9ef4 #285577",
        Key::ClientColor(ClientClass::FocusedInactive) => "#333333 #5f676a #ffffff #484e50 #5f676a",
        Key::ClientColor(ClientClass::Unfocused) => "#333333 #222222 #888888 #292d2e #222222",
        Key::ClientColor(ClientClass::Urgent) => "#2f343a #900000 #ffffff #900000 #900000",
        Key::WindowOpacity => "100",
        Key::FloatRule | Key::OpaqueRule => "",
        Key::Input(Input::MouseScrollFactor | Input::TouchpadScrollFactor) => "1",
        Key::Input(Input::MouseSpeed | Input::TouchpadSpeed | Input::HideCursor) => "0",
        Key::Input(Input::HideCursorTyping) => "disable",
        Key::Input(Input::RepeatDelay) => "600",
        Key::Input(Input::RepeatRate) => "25",
        // O padrão do dispositivo: não há um valor para mostrar nem para voltar sem recarregar
        Key::Input(_) => "",
        Key::Bar(bar) => bar.default_value(),
    }
}

/// As pastas da sessão, lidas uma vez.
#[derive(Clone)]
struct Paths {
    home: PathBuf,
    config_home: PathBuf,
    ours: PathBuf,
}

impl Paths {
    fn from_env() -> Paths {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"));
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        let ours = session::our_file(&config_home);
        Paths { home, config_home, ours }
    }
}

/// A organização automática como está agora.
struct Auto {
    state: autotiling::State,
    current: Choice,
    error: Option<String>,
    /// A lista de áreas de trabalho pode ser gravada (um Swaydesk de antes da chave não a conhece).
    workspaces_supported: bool,
}

/// O que o app sabe do config em uso: lido numa thread ([`snapshot`]) e trocado inteiro na volta.
pub struct State {
    paths: Paths,
    main: Option<PathBuf>,
    /// O `main` veio do `sway -c`: só esse arquivo vale para esta sessão.
    given_with_c: bool,
    directives: Vec<Directive>,
    tweaks: Tweaks,
    read: bool,
    follows_theme: bool,
    conflicts: Vec<Conflict>,
    auto: Auto,
    bar: bar::Which,
}

/// O config do Sway desta sessão: o do `sway -c`, quando o Sway dono do `SWAYSOCK` (do mesmo usuário) foi
/// aberto com um; senão, o primeiro da ordem de busca do Sway.
fn config_in_use(paths: &Paths) -> (Option<PathBuf>, bool) {
    let from_command_line = || {
        let pid = session::sway_pid(&std::env::var("SWAYSOCK").ok()?)?;
        let proc = PathBuf::from(format!("/proc/{pid}"));
        let me = std::fs::metadata("/proc/self").ok()?.uid();
        (std::fs::metadata(&proc).ok()?.uid() == me).then_some(())?;
        let cmdline = std::fs::read(proc.join("cmdline")).ok()?;
        let args: Vec<String> =
            cmdline.split(|b| *b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
        let cwd = std::fs::read_link(proc.join("cwd")).ok();
        let path = session::resolve_config(&session::config_arg(&args)?, cwd.as_deref())?;
        path.is_file().then_some(path)
    };
    match from_command_line() {
        Some(path) => (Some(path), true),
        None => (session::main_config(&paths.home, &paths.config_home, |p| p.is_file()), false),
    }
}

/// Os autotiling desta sessão em execução agora.
fn running_now() -> Vec<u32> {
    autotiling::running(Path::new("/proc"), &std::env::var("SWAYSOCK").unwrap_or_default())
}

/// Lê tudo de novo; roda fora do laço do GTK.
fn snapshot(paths: &Paths) -> State {
    let (main, given_with_c) = config_in_use(paths);
    let directives = main.as_deref().and_then(|m| reader::read(m).ok()).unwrap_or_default();
    let tweaks = Tweaks::parse(&std::fs::read_to_string(&paths.ours).unwrap_or_default());
    let mut auto_state = autotiling::State {
        setup: autotiling::setup(&directives),
        user_runs_own: autotiling::user_runs_own(&directives, &paths.ours),
        ours_has_exec: autotiling::ours_has_exec(&directives, &paths.ours),
        running: running_now(),
        workspaces: autotiling::exec_workspaces(&directives, &paths.ours),
    };
    let mut workspaces_supported = true;
    let (current, error) = match &auto_state.setup {
        autotiling::Setup::Swaydesk { script } => {
            let program = script.with_file_name("sway-desktop-config");
            // A lista do Swaydesk é a do config.toml, não a de um exec nosso de antes dele
            let listed = std::process::Command::new(&program).args(["get", "auto_tiling_workspaces"]).output();
            workspaces_supported = listed.as_ref().is_ok_and(|o| o.status.success());
            auto_state.workspaces = listed
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().filter_map(|n| n.parse().ok()).collect())
                .unwrap_or_default();
            match std::process::Command::new(&program).args(["get", "auto_tiling"]).output() {
                Ok(o) if o.status.success() => (Choice::from_config_value(&String::from_utf8_lossy(&o.stdout)), None),
                Ok(o) => (Choice::None, Some(format!("{}: {}", program.display(), String::from_utf8_lossy(&o.stderr).trim()))),
                Err(e) => (Choice::None, Some(format!("{}: {e}", program.display()))),
            }
        }
        autotiling::Setup::Own if auto_state.ours_has_exec => (Choice::Spiral, None),
        autotiling::Setup::Own => (Choice::None, None),
    };
    State {
        read: session::is_read(&directives, &paths.ours),
        follows_theme: session::follows_theme(&directives),
        conflicts: reader::conflicts(&directives, &paths.ours),
        bar: bar::which(&directives, &paths.ours, tweaks.bar_id()),
        paths: paths.clone(),
        main,
        given_with_c,
        directives,
        tweaks,
        auto: Auto { state: auto_state, current, error, workspaces_supported },
    }
}

impl State {
    /// Antes da primeira leitura.
    fn empty(paths: Paths) -> State {
        State {
            paths,
            main: None,
            given_with_c: false,
            directives: Vec::new(),
            tweaks: Tweaks::default(),
            // Sem a faixa do include até a leitura dizer
            read: true,
            follows_theme: false,
            conflicts: Vec::new(),
            auto: Auto {
                state: autotiling::State { setup: autotiling::Setup::Own, user_runs_own: false, ours_has_exec: false, running: Vec::new(), workspaces: Vec::new() },
                current: Choice::None,
                error: None,
                workspaces_supported: false,
            },
            bar: bar::Which::None,
        }
    }

    fn earlier(&self, key: Key) -> Option<String> {
        session::earlier(&self.directives, &self.paths.ours, key)
    }

    /// O valor que vale: o do app, o do config antes dele, ou o padrão do Sway.
    fn effective(&self, key: Key) -> String {
        self.tweaks
            .get(key)
            .map(String::from)
            .or_else(|| self.earlier(key))
            .unwrap_or_else(|| sway_default(key).to_string())
    }

    /// O valor que vale sem a linha do app: o último fora dele (um conflito lido depois também), ou o padrão.
    fn without_ours(&self, key: Key) -> Option<String> {
        session::without_ours(&self.directives, &self.paths.ours, key)
            .or_else(|| Some(sway_default(key).to_string()).filter(|d| !d.is_empty()))
    }

    fn conflict(&self, key: Key) -> Option<&Conflict> {
        self.conflicts.iter().rev().find(|c| c.key == key)
    }

    /// O app só mostra a linha, sem gravar: no config do i3 (que o i3 também lê), e quando o Sway foi aberto
    /// com `-c` num arquivo do sistema (a linha iria para um arquivo que este Sway não lê).
    fn only_show_include(&self) -> bool {
        self.shared_with_i3() || (self.given_with_c && self.main.as_deref().is_some_and(|m| m.starts_with("/etc")))
    }

    /// O config é o do i3, que o i3 também lê: o app não acrescenta nada nele.
    fn shared_with_i3(&self) -> bool {
        self.main.as_deref().is_some_and(|m| session::is_i3_config(m, &self.paths.home, &self.paths.config_home))
    }
}

fn save_message(ours: &Path, error: save::SaveError) -> String {
    match error {
        save::SaveError::Io(e) => format!("{}: {e}", ours.display()),
        save::SaveError::Invalid(text) => format!("{}\n{text}", tr("Sway refused the new settings; nothing was saved.")),
    }
}

/// Grava `tweaks` e roda `commands`; o que der errado volta como texto. Roda na thread.
fn save_and_apply(ours: &Path, tweaks: &Tweaks, commands: &[String]) -> Vec<String> {
    match save::save(ours, tweaks, save::sway_validate) {
        Ok(()) => sway::commands(commands),
        Err(e) => vec![save_message(ours, e)],
    }
}

pub struct Tweaker {
    window: gtk4::ApplicationWindow,
    state: RefCell<State>,
    /// Enquanto os controles são atualizados pelo app, as mudanças deles não gravam nada.
    updating: Cell<bool>,
    refreshers: RefCell<Vec<Box<dyn Fn(&State)>>>,
    error: gtk4::Label,
    reload_bar: gtk4::Revealer,
    /// Um trabalho na thread por vez: o seguinte espera na fila e começa do estado que o anterior deixou.
    busy: Cell<bool>,
    /// Os números mudados há pouco que o `debounced` ainda não mandou gravar.
    pending: Cell<usize>,
    /// A janela foi fechada com algo por gravar: some já, e termina depois da última gravação.
    closing: Cell<bool>,
    /// O que chegou durante um trabalho; de um mesmo ajuste, só o último valor.
    queue: RefCell<Vec<(Option<Key>, Box<dyn FnOnce(&Rc<Tweaker>)>)>>,
}

impl Tweaker {
    /// Roda `f` agora, ou depois do trabalho em curso (no lugar de um pedido anterior do mesmo `key`).
    fn when_free(self: &Rc<Self>, key: Option<Key>, f: impl FnOnce(&Rc<Self>) + 'static) {
        if !self.busy.get() {
            f(self);
            return;
        }
        let mut queue = self.queue.borrow_mut();
        if let Some(k) = key {
            queue.retain(|(other, _)| *other != Some(k));
        }
        queue.push((key, Box::new(f)));
    }

    fn show_errors(&self, errors: &[String]) {
        self.error.set_text(&errors.join("\n"));
        self.error.set_visible(!errors.is_empty());
    }

    /// Nada em curso nem por gravar.
    fn idle(&self) -> bool {
        !self.busy.get() && self.pending.get() == 0
    }

    /// Redesenha quando não há nada em curso nem por gravar: antes disso, um controle que a pessoa ainda está mudando
    /// voltaria ao valor já gravado, e o clique seguinte contaria a partir dele.
    fn settle(&self) {
        if !self.idle() {
            return;
        }
        // Aberta de novo enquanto gravava (o present do activate), ela fica
        if self.closing.replace(false) && !self.window.is_visible() {
            self.window.destroy();
            return;
        }
        self.redraw();
    }

    /// Os controles mostram o estado atual.
    fn redraw(&self) {
        self.updating.set(true);
        let state = self.state.borrow();
        for refresh in self.refreshers.borrow().iter() {
            refresh(&state);
        }
        self.updating.set(false);
    }

    /// Roda `work` numa thread, e depois `done` com o resultado e o config lido de novo. O que o usuário mexer no
    /// meio espera na fila (`when_free`). A janela continua sensível, menos na primeira leitura (no `open`): um
    /// controle que fica insensível sai de baixo do ponteiro para o GTK até o próximo movimento, e o clique seguinte
    /// com o mouse parado se perderia.
    fn in_background<T: Send + 'static>(
        self: &Rc<Self>,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&Rc<Self>, T) + 'static,
    ) {
        self.busy.set(true);
        let paths = self.state.borrow().paths.clone();
        let handle = gio::spawn_blocking(move || {
            let result = work();
            (result, snapshot(&paths))
        });
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let outcome = handle.await;
            let Some(app) = weak.upgrade() else { return };
            app.busy.set(false);
            match outcome {
                Ok((result, state)) => {
                    *app.state.borrow_mut() = state;
                    done(&app, result);
                }
                Err(_) => app.show_errors(&[tr("Internal error")]),
            }
            // Os próximos da fila leem o estado novo. Um pedido pode terminar sem trabalho na thread (um valor
            // recusado, nada mudou): segue para o seguinte até um começar um trabalho ou a fila acabar
            while !app.busy.get() {
                let next = {
                    let mut queue = app.queue.borrow_mut();
                    (!queue.is_empty()).then(|| queue.remove(0))
                };
                let Some((_, f)) = next else { break };
                f(&app);
            }
            app.settle();
        });
    }

    /// Grava um valor (ou o apaga, com `None`) e aplica.
    fn change(self: &Rc<Self>, key: Key, value: Option<String>) {
        if self.updating.get() {
            return;
        }
        if self.busy.get() {
            self.when_free(Some(key), move |app| app.change(key, value));
            return;
        }
        let (tweaks, plan, ours) = {
            let state = self.state.borrow();
            let mut tweaks = state.tweaks.clone();
            // Os ajustes da barra são da barra do config; sem uma só, a página não tem controles
            let bar_id = match &state.bar {
                bar::Which::One(id) => id.clone(),
                _ => String::new(),
            };
            let plan = match &value {
                Some(v) => {
                    if matches!(key, Key::Bar(_)) {
                        let _ = tweaks.set_bar_id(&bar_id);
                    }
                    if let Err(e) = tweaks.set(key, v) {
                        drop(state);
                        self.show_errors(&[format!("{}: {}", tr("Invalid value"), e.value)]);
                        return;
                    }
                    match key {
                        Key::Bar(bar) => bar::change(&bar_id, bar, v),
                        _ => apply::change(key, v),
                    }
                }
                None => {
                    tweaks.unset(key);
                    let before = state.without_ours(key);
                    match key {
                        Key::Bar(bar) => bar::restore(&bar_id, bar, before.as_deref()),
                        _ => apply::restore(key, before.as_deref()),
                    }
                }
            };
            let plan = if key == Key::WindowOpacity { opacity::plan(&state, &tweaks) } else { plan };
            (tweaks, plan, state.paths.ours.clone())
        };
        let commands = plan.commands.clone();
        self.in_background(
            move || save_and_apply(&ours, &tweaks, &commands),
            move |app, errors| {
                if plan.reload && errors.is_empty() {
                    app.reload_bar.set_reveal_child(true);
                }
                app.show_errors(&errors);
            },
        );
    }

    /// Uma mudança que não cabe numa chave só. Parte do estado de quando começa: um trabalho em curso termina antes.
    fn edit(self: &Rc<Self>, edit: impl FnOnce(&mut Tweaks, &State) -> Result<apply::Apply, String> + 'static) {
        if self.busy.get() {
            self.when_free(None, move |app| app.edit(edit));
            return;
        }
        let (tweaks, plan, ours) = {
            let state = self.state.borrow();
            let mut tweaks = state.tweaks.clone();
            let plan = edit(&mut tweaks, &state);
            (tweaks, plan, state.paths.ours.clone())
        };
        let plan = match plan {
            Ok(plan) => plan,
            Err(value) => {
                self.show_errors(&[format!("{}: {value}", tr("Invalid value"))]);
                return;
            }
        };
        self.in_background(
            move || save_and_apply(&ours, &tweaks, &plan.commands),
            move |app, errors| {
                if plan.reload && errors.is_empty() {
                    app.reload_bar.set_reveal_child(true);
                }
                app.show_errors(&errors);
            },
        );
    }

    fn reload(self: &Rc<Self>) {
        if self.busy.get() {
            self.when_free(None, |app| app.reload());
            return;
        }
        self.in_background(
            || sway::command("reload"),
            |app, errors| {
                app.reload_bar.set_reveal_child(false);
                app.show_errors(&errors);
            },
        );
    }
}

pub fn open(application: &gtk4::Application) -> Rc<Tweaker> {
    let window = gtk4::ApplicationWindow::new(application);
    window.set_title(Some(&tr("Sway Tweaks")));
    window.set_default_size(760, 560);
    let error = label("");
    error.add_css_class("error");
    error.set_margin_start(12);
    error.set_margin_end(12);
    error.set_margin_bottom(6);
    error.set_selectable(true);
    error.set_visible(false);
    let reload_bar = gtk4::Revealer::new();
    let paths = Paths::from_env();
    // O arquivo do app existe desde a primeira vez (só o cabeçalho), para o leitor ver se algum include o acha
    let mut first_errors = Vec::new();
    if !paths.ours.exists() {
        if let Err(e) = save::save(&paths.ours, &Tweaks::default(), |_| Ok(())) {
            first_errors.push(save_message(&paths.ours, e));
        }
    }
    let body = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    let app = Rc::new(Tweaker {
        window: window.clone(),
        state: RefCell::new(State::empty(paths)),
        updating: Cell::new(false),
        refreshers: RefCell::new(Vec::new()),
        error: error.clone(),
        reload_bar: reload_bar.clone(),
        busy: Cell::new(false),
        pending: Cell::new(0),
        closing: Cell::new(false),
        queue: RefCell::new(Vec::new()),
    });
    let reload_line = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    reload_line.set_margin_start(12);
    reload_line.set_margin_end(12);
    reload_line.set_margin_top(6);
    let reload_text = label(&tr("Some changes apply after Sway reloads its config."));
    reload_text.set_hexpand(true);
    reload_line.append(&reload_text);
    let weak = Rc::downgrade(&app);
    window.connect_close_request(move |window| match weak.upgrade() {
        Some(app) if !app.idle() => {
            app.closing.set(true);
            window.set_visible(false);
            glib::Propagation::Stop
        }
        _ => glib::Propagation::Proceed,
    });
    let reload_button = gtk4::Button::with_label(&tr("Reload Sway"));
    let weak = Rc::downgrade(&app);
    reload_button.connect_clicked(move |_| {
        if let Some(app) = weak.upgrade() {
            app.reload();
        }
    });
    reload_line.append(&reload_button);
    reload_bar.set_child(Some(&reload_line));

    let stack = gtk4::Stack::new();
    stack.set_hexpand(true);
    let pages: [(&str, String, gtk4::Box); 8] = [
        ("borders", tr("Windows and borders"), page_borders(&app)),
        ("gaps", tr("Gaps"), page_gaps(&app)),
        ("focus", tr("Focus and mouse"), page_focus(&app)),
        ("workspaces", tr("Workspaces and layout"), page_workspaces(&app)),
        ("keyboard", tr("Keyboard"), page_keyboard(&app)),
        ("input", tr("Mouse and touchpad"), page_input(&app)),
        ("keys", tr("Shortcuts"), page_keys(&app)),
        ("bar", tr("Bar"), page_bar(&app)),
    ];
    for (name, title, page) in pages {
        let scroll = gtk4::ScrolledWindow::new();
        scroll.set_hscrollbar_policy(gtk4::PolicyType::Never);
        scroll.set_child(Some(&page));
        stack.add_titled(&scroll, Some(name), &title);
    }
    let sidebar = gtk4::StackSidebar::new();
    sidebar.set_stack(&stack);
    let panes = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    panes.append(&sidebar);
    panes.append(&stack);
    panes.set_vexpand(true);
    body.append(&include_bar(&app));
    body.append(&reload_bar);
    body.append(&panes);
    body.append(&error);
    window.set_child(Some(&body));
    window.present();
    // A primeira leitura também na thread: a janela aparece logo, insensível até lá, porque os controles ainda não
    // mostram o config, e um clique gravaria um valor calculado do que o GTK põe neles
    body.set_sensitive(false);
    app.in_background(|| (), move |app, ()| {
        body.set_sensitive(true);
        app.show_errors(&first_errors);
    });
    app
}
