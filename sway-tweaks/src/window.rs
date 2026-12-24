//! A janela: quatro páginas de ajustes, cada controle ligado a uma chave do `model`.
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
use sway_tweaks_logic::model::{valid_app_id, ClientClass, Key};
use sway_tweaks_logic::reader::{self, Conflict, Directive};
use sway_tweaks_logic::{apply, save, session};

use crate::i18n::tr;
use crate::sway;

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
        Key::FloatRule => "",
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
    let auto_state = autotiling::State {
        setup: autotiling::setup(&directives),
        user_runs_own: autotiling::user_runs_own(&directives, &paths.ours),
        ours_has_exec: autotiling::ours_has_exec(&directives, &paths.ours),
        running: running_now(),
    };
    let (current, error) = match &auto_state.setup {
        autotiling::Setup::Swaydesk { script } => {
            let program = script.with_file_name("sway-desktop-config");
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
        paths: paths.clone(),
        main,
        given_with_c,
        directives,
        tweaks,
        auto: Auto { state: auto_state, current, error },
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
                state: autotiling::State { setup: autotiling::Setup::Own, user_runs_own: false, ours_has_exec: false, running: Vec::new() },
                current: Choice::None,
                error: None,
            },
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
            let plan = match &value {
                Some(v) => {
                    if let Err(e) = tweaks.set(key, v) {
                        drop(state);
                        self.show_errors(&[format!("{}: {}", tr("Invalid value"), e.value)]);
                        return;
                    }
                    apply::change(key, v)
                }
                None => {
                    tweaks.unset(key);
                    apply::restore(key, state.without_ours(key).as_deref())
                }
            };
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

/// Espera o controle parar (um + segurado, digitar um número) antes de gravar: só o último valor chega, o
/// que o controle tinha no sinal. Até lá, a mudança conta em `pending`, e nada é redesenhado por cima dela.
fn debounced<T: 'static>(app: &Rc<Tweaker>, f: impl Fn(&Rc<Tweaker>, T) + 'static) -> impl Fn(T) {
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

fn label(text: &str) -> gtk4::Label {
    let label = gtk4::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    label
}

fn page() -> gtk4::Box {
    let page = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    page.set_margin_top(18);
    page.set_margin_bottom(18);
    page.set_margin_start(18);
    page.set_margin_end(18);
    page
}

/// Uma linha: o nome, o botão de restaurar, o controle e o aviso de conflito. O restaurar aparece com a primeira
/// mudança: antes do controle, para este não sair de baixo do ponteiro e o clique seguinte não a desfazer.
fn row(app: &Rc<Tweaker>, page: &gtk4::Box, key: Key, title: &str, control: &impl IsA<gtk4::Widget>) {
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
    restore.connect_clicked(move |_| {
        if let Some(app) = weak.upgrade() {
            app.change(key, None);
        }
    });
    let restore_ = restore.clone();
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        restore_.set_visible(state.tweaks.get(key).is_some());
        match state.conflict(key) {
            Some(c) => {
                let file = c.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                warning.set_text(&tr("Set again in {file}, line {line}, which wins over this setting")
                    .replace("{file}", &file)
                    .replace("{line}", &c.line.to_string()));
                warning.set_visible(true);
            }
            None => warning.set_visible(false),
        }
    }));
}

/// Uma lista de escolhas: (valor do Sway, rótulo).
fn choice(app: &Rc<Tweaker>, page: &gtk4::Box, key: Key, title: &str, options: Vec<(&'static str, String)>) {
    let labels: Vec<&str> = options.iter().map(|(_, l)| l.as_str()).collect();
    let dropdown = gtk4::DropDown::from_strings(&labels);
    row(app, page, key, title, &dropdown);
    let values: Vec<&'static str> = options.iter().map(|(v, _)| *v).collect();
    let weak = Rc::downgrade(app);
    let values_ = values.clone();
    dropdown.connect_selected_notify(move |d| {
        if let (Some(app), Some(value)) = (weak.upgrade(), values_.get(d.selected() as usize)) {
            app.change(key, Some(value.to_string()));
        }
    });
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        let value = state.effective(key);
        let words: Vec<&str> = value.split_whitespace().collect();
        let value = words.last().copied().unwrap_or("");
        if let Some(i) = values.iter().position(|v| *v == value) {
            dropdown.set_selected(i as u32);
        }
    }));
}

/// O mesmo valor não é posto de novo: isso apagaria um número digitado e ainda sem o Enter.
fn show_number(spin: &gtk4::SpinButton, value: f64) {
    if spin.value() != value {
        spin.set_value(value);
    }
}

fn number(app: &Rc<Tweaker>, page: &gtk4::Box, key: Key, title: &str, min: f64, max: f64) {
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

fn switch(app: &Rc<Tweaker>, page: &gtk4::Box, key: Key, title: &str) {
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
    format!("#{:02x}{:02x}{:02x}", c(rgba.red()), c(rgba.green()), c(rgba.blue()))
}

/// As cinco cores de uma classe (borda, fundo, texto, indicador, borda do filho).
fn colours(app: &Rc<Tweaker>, page: &gtk4::Box, class: ClientClass, title: &str) {
    let key = Key::ClientColor(class);
    let buttons: Vec<gtk4::ColorDialogButton> =
        (0..5).map(|_| gtk4::ColorDialogButton::new(Some(gtk4::ColorDialog::new()))).collect();
    let names = [tr("Border"), tr("Background"), tr("Text"), tr("Indicator"), tr("Window border")];
    let all = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
    for (button, name) in buttons.iter().zip(&names) {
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
            if let Ok(rgba) = gdk::RGBA::parse(&word[..word.len().min(7)]) {
                button.set_rgba(&rgba);
            }
        }
    }));
}

fn page_borders(app: &Rc<Tweaker>) -> gtk4::Box {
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
    colours(app, &own, ClientClass::Focused, &tr("Focused window"));
    colours(app, &own, ClientClass::FocusedInactive, &tr("Focused window of another group"));
    colours(app, &own, ClientClass::Unfocused, &tr("Other windows"));
    colours(app, &own, ClientClass::Urgent, &tr("Urgent window"));
    page.append(&own);
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        themed.set_visible(state.follows_theme);
        own.set_visible(!state.follows_theme);
    }));
    page
}

fn page_gaps(app: &Rc<Tweaker>) -> gtk4::Box {
    let page = page();
    number(app, &page, Key::GapsInner, &tr("Gaps between windows"), 0.0, 100.0);
    number(app, &page, Key::GapsOuter, &tr("Gaps at the screen edges"), -100.0, 100.0);
    choice(app, &page, Key::SmartGaps, &tr("Gaps with a single window"), vec![
        ("off", tr("Keep the gaps")),
        ("on", tr("No gaps")),
        ("inverse_outer", tr("Only the outer gaps")),
    ]);
    page
}

fn page_focus(app: &Rc<Tweaker>) -> gtk4::Box {
    let page = page();
    choice(app, &page, Key::FocusFollowsMouse, &tr("Focus follows the mouse"), vec![
        ("yes", tr("Yes")),
        ("no", tr("No")),
        ("always", tr("Always, even across screens")),
    ]);
    choice(app, &page, Key::MouseWarping, &tr("Move the mouse with the focus"), vec![
        ("output", tr("To another screen")),
        ("container", tr("To the focused window")),
        ("none", tr("Never")),
    ]);
    choice(app, &page, Key::FocusOnWindowActivation, &tr("When a window asks for attention"), vec![
        ("urgent", tr("Mark it as urgent")),
        ("focus", tr("Focus it")),
        ("smart", tr("Focus it if it is visible")),
        ("none", tr("Do nothing")),
    ]);
    floating_modifier(app, &page);
    page
}

/// A tecla para arrastar (botão esquerdo) e redimensionar (botão direito) janelas, e o sentido dos botões.
fn floating_modifier(app: &Rc<Tweaker>, page: &gtk4::Box) {
    let key = Key::FloatingModifier;
    let mods = ["none", "Mod4", "Mod1", "Ctrl", "Shift"];
    let modifier = gtk4::DropDown::from_strings(&[&tr("None"), "Super", "Alt", "Ctrl", "Shift"]);
    let modes = ["normal", "inverse"];
    let mode = gtk4::DropDown::from_strings(&[&tr("Left button moves"), &tr("Right button moves")]);
    let both = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    both.append(&modifier);
    both.append(&mode);
    row(app, page, key, &tr("Key to move and resize windows with the mouse"), &both);
    let send = {
        let weak = Rc::downgrade(app);
        let (modifier, mode) = (modifier.clone(), mode.clone());
        move || {
            let Some(app) = weak.upgrade() else { return };
            let m = mods[modifier.selected() as usize % mods.len()];
            mode.set_sensitive(m != "none");
            let value = if m == "none" { "none".to_string() } else { format!("{m} {}", modes[mode.selected() as usize % 2]) };
            app.change(key, Some(value));
        }
    };
    let send = Rc::new(send);
    let s = send.clone();
    modifier.connect_selected_notify(move |_| s());
    mode.connect_selected_notify(move |_| send());
    app.refreshers.borrow_mut().push(Box::new(move |state: &State| {
        let value = state.effective(key);
        let words: Vec<&str> = value.split_whitespace().collect();
        let m = match words.first().copied() {
            Some("Alt") => "Mod1",
            Some("Super") => "Mod4",
            Some("Control") => "Ctrl",
            other => other.unwrap_or("none"),
        };
        // Um modificador que a lista não tem (um $mod, Mod3) fica como está no config, sem seleção certa
        if let Some(i) = mods.iter().position(|x| *x == m) {
            modifier.set_selected(i as u32);
        }
        mode.set_selected(u32::from(words.get(1) == Some(&"inverse")));
        mode.set_sensitive(m != "none");
    }));
}

fn page_workspaces(app: &Rc<Tweaker>) -> gtk4::Box {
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
fn include_bar(app: &Rc<Tweaker>) -> gtk4::Box {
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
    let pages: [(&str, String, gtk4::Box); 4] = [
        ("borders", tr("Windows and borders"), page_borders(&app)),
        ("gaps", tr("Gaps"), page_gaps(&app)),
        ("focus", tr("Focus and mouse"), page_focus(&app)),
        ("workspaces", tr("Workspaces and layout"), page_workspaces(&app)),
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
