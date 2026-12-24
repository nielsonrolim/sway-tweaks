//! A escolha da organização automática, com e sem o Swaydesk.
//!
//! Um dono só em cada caso:
//! - **com o Swaydesk** (o config em uso chama o `sway-autotiling`): o app grava a chave pelo
//!   `swaydesk-desktop-config set auto_tiling VALOR` e recarrega o Sway; quem inicia ou para a ferramenta é o
//!   `sway-autotiling`. O app nunca grava o `exec` no próprio arquivo;
//! - **sem o Swaydesk**: o app grava `exec autotiling` no próprio arquivo (o `exec`, não o `exec_always`, para não
//!   duplicar a cada `reload`), inicia a ferramenta na hora e para a que ele iniciou. Um `autotiling` que a pessoa já
//!   inicia no config dela não é duplicado nem parado: aparece um aviso.
//!
//! Este módulo só decide: devolve os passos e a linha do arquivo, e quem chama os executa.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::reader::Directive;

/// A organização escolhida: uma variante por ferramenta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    None,
    Spiral,
    MainStack,
}

impl Choice {
    /// O valor do `auto_tiling` do `config.toml` do Swaydesk.
    pub fn config_value(self) -> &'static str {
        match self {
            Choice::None => "none",
            Choice::Spiral => "spiral",
            Choice::MainStack => "main-stack",
        }
    }

    pub fn from_config_value(value: &str) -> Choice {
        match value.trim() {
            "spiral" => Choice::Spiral,
            "main-stack" => Choice::MainStack,
            _ => Choice::None,
        }
    }
}

/// Uma ferramenta de organização: o programa, o pacote que o traz e a escolha que ela dá.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tool {
    pub choice: Choice,
    pub binary: &'static str,
    pub package: &'static str,
}

pub const TOOLS: &[Tool] = &[
    Tool { choice: Choice::Spiral, binary: "autotiling", package: "autotiling" },
    Tool { choice: Choice::MainStack, binary: "swaydesk-main-stack", package: "swaydesk-main-stack" },
];

/// A ferramenta que o programa `word` (com ou sem caminho) é: as de `TOOLS` e o `autotiling-rs`.
fn tool_of(word: &str) -> Option<Choice> {
    match base_name(word) {
        "autotiling-rs" => Some(Choice::Spiral),
        name => TOOLS.iter().find(|tool| tool.binary == name).map(|tool| tool.choice),
    }
}

/// As ferramentas instaladas: as que têm o programa em alguma pasta do `path` (a lista do `PATH`).
pub fn installed(path: &str) -> Vec<Tool> {
    let found = |binary: &str| {
        path.split(':').filter(|dir| !dir.is_empty()).any(|dir| {
            std::fs::metadata(Path::new(dir).join(binary)).is_ok_and(|meta| meta.is_file() && meta.mode() & 0o111 != 0)
        })
    };
    TOOLS.iter().copied().filter(|tool| found(tool.binary)).collect()
}

/// O comando de um `exec`/`exec_always` (sem as opções como `--no-startup-id`); `None` se a diretiva é outra.
fn exec_command(words: &[String]) -> Option<&[String]> {
    let first = words.first()?;
    if !first.eq_ignore_ascii_case("exec") && !first.eq_ignore_ascii_case("exec_always") {
        return None;
    }
    let rest = &words[1..];
    let skip = rest.iter().take_while(|w| w.starts_with("--")).count();
    Some(&rest[skip..])
}

fn base_name(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || std::fs::canonicalize(a).ok().zip(std::fs::canonicalize(b).ok()).is_some_and(|(a, b)| a == b)
}

/// A ferramenta por que o comando começa.
fn starts_tool(command: &[String]) -> Option<Choice> {
    command.first().and_then(|word| tool_of(word))
}

/// Se o comando inicia uma ferramenta, escrito como for: entre aspas, depois de `env`, `setsid` ou de atribuições, ou
/// no script de um `sh -c` (como o trecho do pacote do principal e pilha).
fn runs_tool(command: &[String]) -> bool {
    let prefix = |word: &str| {
        let name = base_name(word);
        matches!(name, "exec" | "env" | "setsid" | "nohup" | "sh" | "bash" | "timeout") || name.starts_with("python")
            || word.starts_with(['-', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9']) // e o tempo do `timeout`
            || (word.contains('=') && !word.starts_with('/'))
    };
    command
        .join(" ")
        .replace(['"', '\''], " ")
        .split([';', '&', '|', '(', ')'])
        .any(|part| part.split_whitespace().find(|word| !prefix(word)).is_some_and(|word| tool_of(word).is_some()))
}

/// Quem inicia a ferramenta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setup {
    /// O config em uso chama este `sway-autotiling` do Swaydesk (o caminho como está no config: o do pacote ou o
    /// dos dotfiles). O `sway-desktop-config` que ele lê fica na mesma pasta.
    Swaydesk { script: PathBuf },
    /// Sway puro: o app cuida do `exec`.
    Own,
}

/// O Swaydesk faz a partida quando alguma diretiva `exec`/`exec_always` chama o `sway-autotiling`.
pub fn setup(directives: &[Directive]) -> Setup {
    let script = directives
        .iter()
        .filter_map(|d| exec_command(&d.words))
        .find_map(|command| command.iter().find(|word| base_name(word) == "sway-autotiling"));
    match script {
        Some(script) => Setup::Swaydesk { script: PathBuf::from(script) },
        None => Setup::Own,
    }
}

/// Se a pessoa já inicia um autotiling no config dela, em qualquer arquivo que não seja o nosso.
pub fn user_runs_own(directives: &[Directive], ours: &Path) -> bool {
    // Na sessão do Swaydesk, o trecho com a guarda do SWAYDESK_SESSION sai sem iniciar nada
    let swaydesk = matches!(setup(directives), Setup::Swaydesk { .. });
    directives
        .iter()
        .filter(|d| !same_file(&d.file, ours))
        .filter_map(|d| exec_command(&d.words))
        .any(|command| runs_tool(command) && !(swaydesk && command.iter().any(|w| w.contains("SWAYDESK_SESSION"))))
}

/// A ferramenta do `exec` que o nosso arquivo tem (a escolha que o app gravou antes).
pub fn our_exec(directives: &[Directive], ours: &Path) -> Option<Choice> {
    directives.iter().filter(|d| same_file(&d.file, ours)).filter_map(|d| exec_command(&d.words)).find_map(starts_tool)
}

/// As áreas de trabalho do `-w` (ou `--workspaces`) do `exec` que o nosso arquivo tem; vazio: todas.
pub fn exec_workspaces(directives: &[Directive], ours: &Path) -> Vec<u32> {
    let command = directives
        .iter()
        .filter(|d| same_file(&d.file, ours))
        .filter_map(|d| exec_command(&d.words))
        .find(|command| starts_tool(command).is_some());
    let Some(command) = command else { return Vec::new() };
    let mut numbers: Vec<u32> = command
        .iter()
        .skip_while(|w| *w != "-w" && *w != "--workspaces")
        .skip(1)
        .map_while(|w| w.parse().ok())
        .collect();
    numbers.sort_unstable();
    numbers.dedup();
    numbers
}

/// Os processos de uma ferramenta desta sessão, cada um com a sua: do mesmo usuário e com o mesmo `SWAYSOCK`, lidos de `proc`
/// (o `/proc`, à parte para os testes).
pub fn running(proc: &Path, swaysock: &str) -> Vec<(u32, Choice)> {
    let Ok(entries) = std::fs::read_dir(proc) else { return Vec::new() };
    if swaysock.is_empty() {
        return Vec::new();
    }
    let me = std::fs::metadata("/proc/self").map(|m| m.uid()).ok();
    let wanted = format!("SWAYSOCK={swaysock}");
    let mut pids: Vec<(u32, Choice)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok().map(|pid| (pid, entry.path())))
        .filter(|(_, dir)| std::fs::metadata(dir).is_ok_and(|m| Some(m.uid()) == me))
        .filter_map(|(pid, dir)| {
            let cmdline = std::fs::read(dir.join("cmdline")).ok()?;
            let args: Vec<String> = cmdline.split(|&b| b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
            // O autotiling do Python roda como `python3 /usr/bin/autotiling`
            let command = match args.first() {
                Some(first) if base_name(first).starts_with("python") => {
                    let options = args[1..].iter().take_while(|a| a.starts_with('-')).count();
                    &args[1 + options..]
                }
                _ => &args[..],
            };
            starts_tool(command).map(|tool| (pid, tool, dir.clone()))
        })
        .filter(|(_, _, dir)| {
            std::fs::read(dir.join("environ")).is_ok_and(|environ| environ.split(|&b| b == 0).any(|var| var == wanted.as_bytes()))
        })
        .map(|(pid, tool, _)| (pid, tool))
        .collect();
    pids.sort_unstable_by_key(|&(pid, _)| pid);
    pids
}

/// Espera o processo `pid` sumir de `proc` (o `/proc`), por até `timeout`; diz se sumiu.
pub fn wait_gone(proc: &Path, pid: u32, timeout: std::time::Duration) -> bool {
    let end = std::time::Instant::now() + timeout;
    loop {
        if !proc.join(pid.to_string()).exists() {
            return true;
        }
        if std::time::Instant::now() >= end {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// O que o app sabe antes de mudar a escolha.
#[derive(Clone, Debug)]
pub struct State {
    pub setup: Setup,
    /// A pessoa inicia o próprio autotiling no config dela.
    pub user_runs_own: bool,
    /// A ferramenta do `exec` do nosso arquivo.
    pub ours: Option<Choice>,
    /// As ferramentas desta sessão em execução agora: o PID e qual é.
    pub running: Vec<(u32, Choice)>,
    /// As áreas de trabalho em que a organização vale agora (a chave do Swaydesk, ou o `-w` do nosso `exec`);
    /// vazio: todas.
    pub workspaces: Vec<u32>,
}

/// Um passo que quem chama executa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Roda um programa (`swaydesk-desktop-config set auto_tiling spiral`).
    Run { program: String, args: Vec<String> },
    /// Um comando do `swaymsg` (`reload`, `exec autotiling`).
    Swaymsg(String),
    /// Encerra um processo (SIGTERM). O sinal é assíncrono, e o `sway-autotiling` não inicia outro enquanto um
    /// autotiling da sessão ainda existe: quem executa espera cada PID sumir ([`wait_gone`]) antes do passo seguinte.
    Kill(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    /// A pessoa já inicia um autotiling no config dela: o app não mexe nele.
    UserRunsOwn,
    /// Outra organização, aberta à mão, está rodando: subir a escolhida faria as duas brigarem.
    OtherRunning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
    /// A linha que o nosso arquivo deve ter para esta escolha (`None`: nenhuma).
    pub exec_line: Option<String>,
    pub warning: Option<Warning>,
}

/// O que fazer para a escolha `choice`, nas áreas `workspaces` (vazio: todas), no estado `state`.
pub fn plan(state: &State, choice: Choice, workspaces: &[u32]) -> Plan {
    let mut wanted = workspaces.to_vec();
    wanted.sort_unstable();
    wanted.dedup();
    let list = |separator: &str| wanted.iter().map(u32::to_string).collect::<Vec<_>>().join(separator);
    let none = |steps| Plan { steps, exec_line: None, warning: None };
    match &state.setup {
        Setup::Swaydesk { script } => {
            // O sway-autotiling só para o que ele iniciou: o autotiling do nosso exec antigo (de antes do Swaydesk)
            // sairia só no próximo login, então para aqui
            // Com um da pessoa rodando, não há como saber qual processo é o nosso: nenhum para
            let mut steps = if state.user_runs_own { vec![] } else { kill_ours(state) };
            // O irmão do script: o `sway-desktop-config` da mesma pasta, o que o próprio script lê
            let program = script.with_file_name("sway-desktop-config").display().to_string();
            steps.push(Step::Run { program: program.clone(), args: vec!["set".into(), "auto_tiling".into(), choice.config_value().into()] });
            // Só quando a lista muda: um Swaydesk sem a chave recusa o `set` dela
            if wanted != state.workspaces {
                let value = if wanted.is_empty() { "all".into() } else { list(",") };
                steps.push(Step::Run { program, args: vec!["set".into(), "auto_tiling_workspaces".into(), value] });
            }
            // Roda o script de novo, sem recarregar o config inteiro. Sem o `sway-after-env` que o config põe na frente:
            // no meio da sessão o ambiente já chegou ao systemd, e não deve voltar para o comando
            // (o `swaymsg exec` já roda com o SWAYSOCK)
            let path = script.display().to_string();
            let path = if path.contains(char::is_whitespace) { format!("\"{path}\"") } else { path };
            steps.push(Step::Swaymsg(format!("exec {path} apply")));
            none(steps)
        }
        Setup::Own if state.user_runs_own => Plan { warning: Some(Warning::UserRunsOwn), ..none(vec![]) },
        Setup::Own => {
            let Some(tool) = TOOLS.iter().find(|tool| tool.choice == choice) else { return none(kill_ours(state)) };
            let mine = |running: Choice| state.ours == Some(running);
            if state.running.iter().any(|&(_, other)| !mine(other) && other != choice) {
                return Plan { warning: Some(Warning::OtherRunning), ..none(vec![]) };
            }
            let line = if wanted.is_empty() { format!("exec {}", tool.binary) } else { format!("exec {} -w {}", tool.binary, list(" ")) };
            // O que o nosso exec iniciou com outra ferramenta ou lista sai, e entra o novo
            let restart = state.ours.is_some_and(|ours| ours != choice || wanted != state.workspaces);
            let mut steps: Vec<Step> = if restart { kill_ours(state) } else { vec![] };
            // Só se não sobrar um dela rodando (o nosso que fica, ou um aberto à mão)
            if !state.running.iter().any(|&(_, running)| running == choice && !(restart && mine(running))) {
                steps.push(Step::Swaymsg(line.clone()));
            }
            Plan { exec_line: Some(line), ..none(steps) }
        }
    }
}

/// Encerra os processos da ferramenta do nosso `exec` (um aberto à mão, de outra, fica).
fn kill_ours(state: &State) -> Vec<Step> {
    state.running.iter().filter(|&&(_, tool)| state.ours == Some(tool)).map(|&(pid, _)| Step::Kill(pid)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct Tmp(PathBuf);
    impl Tmp {
        fn new() -> Tmp {
            let dir = std::env::temp_dir().join(format!("sway-tweaks-autotiling-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::SeqCst)));
            fs::create_dir_all(&dir).unwrap();
            Tmp(dir)
        }
        fn file(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn directive(file: &str, line: usize, text: &str) -> Directive {
        Directive { file: PathBuf::from(file), line, words: text.split_whitespace().map(String::from).collect() }
    }

    fn state(setup: Setup, user_runs_own: bool, ours_has_exec: bool, running: Vec<u32>) -> State {
        let running = running.into_iter().map(|pid| (pid, Choice::Spiral)).collect();
        State { setup, user_runs_own, ours: ours_has_exec.then_some(Choice::Spiral), running, workspaces: vec![] }
    }

    fn swaydesk(script: &str) -> Setup {
        Setup::Swaydesk { script: PathBuf::from(script) }
    }
    const PACKAGE: &str = "/usr/libexec/swaydesk/sway-autotiling";

    #[test]
    fn config_values_round_trip_and_an_unknown_one_is_none() {
        assert_eq!(Choice::from_config_value("spiral\n"), Choice::Spiral);
        assert_eq!(Choice::from_config_value("none"), Choice::None);
        assert_eq!(Choice::from_config_value("master"), Choice::None);
        assert_eq!(Choice::Spiral.config_value(), "spiral");
        assert_eq!(Choice::None.config_value(), "none");
    }

    #[test]
    fn installed_tools_are_the_ones_found_in_the_path() {
        let tmp = Tmp::new();
        let bin = tmp.file("bin/autotiling", "#!/bin/sh\n");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        let _plain = tmp.file("plain/autotiling", "not executable\n");
        let other = tmp.file("other/ls", "");
        let path = format!("{}:{}", other.parent().unwrap().display(), bin.parent().unwrap().display());
        assert_eq!(installed(&path), vec![TOOLS[0]]);
        assert_eq!(installed(&other.parent().unwrap().display().to_string()), vec![]);
        // Um arquivo sem a permissão de executar não conta
        assert_eq!(installed(&tmp.0.join("plain").display().to_string()), vec![]);
        assert_eq!(installed(""), vec![]);
    }

    #[test]
    fn the_swaydesk_setup_is_the_config_calling_sway_autotiling() {
        let in_package = [
            directive("/home/u/.config/sway/config", 3, "exec dbus-update-activation-environment --systemd"),
            directive("/home/u/.config/sway/config", 90, "exec_always /usr/libexec/swaydesk/sway-after-env /usr/libexec/swaydesk/sway-autotiling apply"),
        ];
        assert_eq!(setup(&in_package), swaydesk(PACKAGE));
        let dotfiles = [directive("c", 1, "exec_always /home/u/.local/bin/sway-autotiling apply")];
        assert_eq!(setup(&dotfiles), swaydesk("/home/u/.local/bin/sway-autotiling"));
        let plain = [directive("c", 1, "exec_always notify-send sway-autotiling-docs"), directive("c", 2, "bindsym $mod+a exec autotiling")];
        assert_eq!(setup(&plain), Setup::Own);
        assert_eq!(setup(&[]), Setup::Own);
    }

    #[test]
    fn the_users_own_autotiling_is_any_exec_of_it_outside_our_file() {
        let ours = Path::new("/c/40-sway-tweaks.conf");
        let dirs = |text: &str| [directive("/c/40-sway-tweaks.conf", 5, "exec autotiling"), directive("/home/u/.config/sway/config", 7, text)];
        for own in ["exec autotiling", "exec_always autotiling --limit 2", "exec --no-startup-id /usr/bin/autotiling", "exec autotiling-rs", "EXEC autotiling"] {
            assert!(user_runs_own(&dirs(own), ours), "{own}");
        }
        for other in ["exec foot", "bindsym $mod+a exec autotiling", "exec sway-autotiling apply", "set $x autotiling"] {
            assert!(!user_runs_own(&dirs(other), ours), "{other}");
        }
        // O nosso próprio exec não conta como da pessoa
        assert!(!user_runs_own(&[directive("/c/40-sway-tweaks.conf", 5, "exec autotiling")], ours));
    }

    #[test]
    fn our_exec_is_in_our_file_only() {
        let ours = Path::new("/c/40-sway-tweaks.conf");
        let of = |file: &str, line: &str| our_exec(&[directive(file, 5, line)], ours);
        assert_eq!(of("/c/40-sway-tweaks.conf", "exec autotiling"), Some(Choice::Spiral));
        assert_eq!(of("/c/40-sway-tweaks.conf", "exec swaydesk-main-stack -w 2"), Some(Choice::MainStack));
        assert_eq!(of("/home/u/config", "exec autotiling"), None);
        assert_eq!(of("/c/40-sway-tweaks.conf", "gaps inner 4"), None);
    }

    /// Um /proc de mentira: cada processo é uma pasta com `cmdline` e `environ` (separados por NUL).
    fn fake_process(proc: &Path, pid: u32, cmdline: &str, environ: &str) {
        let dir = proc.join(pid.to_string());
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("cmdline"), cmdline.replace(' ', "\0")).unwrap();
        fs::write(dir.join("environ"), environ.replace(' ', "\0")).unwrap();
    }

    #[test]
    fn running_finds_the_autotiling_of_this_session_only() {
        let tmp = Tmp::new();
        let proc = tmp.0.join("proc");
        fake_process(&proc, 10, "/usr/bin/python3 /usr/bin/autotiling", "HOME=/h SWAYSOCK=/run/a.sock");
        fake_process(&proc, 11, "autotiling --limit 2", "SWAYSOCK=/run/a.sock");
        fake_process(&proc, 16, "/usr/bin/python3 -s /usr/bin/autotiling", "SWAYSOCK=/run/a.sock"); // o shebang com opção
        fake_process(&proc, 12, "/usr/bin/autotiling-rs", "SWAYSOCK=/run/a.sock");
        fake_process(&proc, 13, "autotiling", "SWAYSOCK=/run/other.sock"); // outra sessão
        fake_process(&proc, 14, "vim autotiling.conf", "SWAYSOCK=/run/a.sock"); // outro programa
        fake_process(&proc, 15, "sway-autotiling apply", "SWAYSOCK=/run/a.sock"); // o do Swaydesk não é este
        fs::create_dir_all(proc.join("self")).unwrap();
        fs::write(proc.join("stat"), "x").unwrap();
        fake_process(&proc, 17, "/usr/bin/swaydesk-main-stack -w 1", "SWAYSOCK=/run/a.sock");
        let spiral = Choice::Spiral;
        assert_eq!(running(&proc, "/run/a.sock"), vec![(10, spiral), (11, spiral), (12, spiral), (16, spiral), (17, Choice::MainStack)]);
        assert_eq!(running(&proc, ""), vec![]);
        assert_eq!(running(&tmp.0.join("nope"), "/run/a.sock"), vec![]);
    }

    #[test]
    fn wait_gone_returns_when_the_process_directory_disappears() {
        let tmp = Tmp::new();
        let proc = tmp.0.join("proc");
        fake_process(&proc, 7, "autotiling", "SWAYSOCK=/s");
        let dir = proc.join("7");
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            fs::remove_dir_all(dir).unwrap();
        });
        assert!(wait_gone(&proc, 7, std::time::Duration::from_secs(5)));
        // Um que não some esgota o tempo
        fake_process(&proc, 8, "autotiling", "SWAYSOCK=/s");
        assert!(!wait_gone(&proc, 8, std::time::Duration::from_millis(60)));
        assert!(wait_gone(&proc, 99, std::time::Duration::ZERO));
    }

    #[test]
    fn with_swaydesk_the_app_sets_the_key_and_reruns_its_script_and_never_writes_an_exec() {
        for (script, config) in [
            (PACKAGE, "/usr/libexec/swaydesk/sway-desktop-config"),
            ("/home/u/.local/bin/sway-autotiling", "/home/u/.local/bin/sway-desktop-config"),
        ] {
            for choice in [Choice::Spiral, Choice::None] {
                let plan = plan(&state(swaydesk(script), false, false, vec![]), choice, &[]);
                assert_eq!(
                    plan.steps,
                    vec![
                        Step::Run { program: config.into(), args: vec!["set".into(), "auto_tiling".into(), choice.config_value().into()] },
                        Step::Swaymsg(format!("exec {script} apply")),
                    ]
                );
                assert_eq!((plan.exec_line, plan.warning), (None, None));
            }
        }
    }

    #[test]
    fn a_script_path_with_spaces_is_quoted_for_swaymsg() {
        let plan = plan(&state(swaydesk("/home/a b/bin/sway-autotiling"), false, false, vec![]), Choice::Spiral, &[]);
        assert_eq!(plan.steps[1], Step::Swaymsg("exec \"/home/a b/bin/sway-autotiling\" apply".into()));
    }

    #[test]
    fn with_swaydesk_an_autotiling_our_old_exec_started_is_stopped_first() {
        // Sway puro com o nosso exec, e o Swaydesk instalado depois: o sway-autotiling não para o que não é dele
        let plan = plan(&state(swaydesk(PACKAGE), false, true, vec![42]), Choice::None, &[]);
        assert_eq!(plan.steps[0], Step::Kill(42));
        assert_eq!(plan.steps.len(), 3);
        // Sem o exec nosso, o que está rodando fica com quem o iniciou
        let other = super::plan(&state(swaydesk(PACKAGE), false, false, vec![42]), Choice::None, &[]);
        assert!(!other.steps.contains(&Step::Kill(42)));
    }

    #[test]
    fn without_swaydesk_spiral_writes_the_exec_and_starts_it_once() {
        let plan_of = |running| plan(&state(Setup::Own, false, false, running), Choice::Spiral, &[]);
        let started = plan_of(vec![]);
        assert_eq!(started.exec_line.as_deref(), Some("exec autotiling"));
        assert_eq!(started.steps, vec![Step::Swaymsg("exec autotiling".into())]);
        // Já rodando: só a linha, sem um segundo
        let running = plan_of(vec![42]);
        assert_eq!(running.exec_line.as_deref(), Some("exec autotiling"));
        assert_eq!(running.steps, vec![]);
    }

    #[test]
    fn without_swaydesk_none_stops_only_what_we_started() {
        // O nosso arquivo tinha o exec: o processo é nosso e para
        let ours = plan(&state(Setup::Own, false, true, vec![42, 43]), Choice::None, &[]);
        assert_eq!((ours.exec_line, ours.steps), (None, vec![Step::Kill(42), Step::Kill(43)]));
        // Sem o exec nosso, um autotiling aberto à mão num terminal fica como está
        let by_hand = plan(&state(Setup::Own, false, false, vec![42]), Choice::None, &[]);
        assert_eq!((by_hand.exec_line, by_hand.steps), (None, vec![]));
    }

    #[test]
    fn the_users_own_autotiling_is_never_started_stopped_or_duplicated() {
        for choice in [Choice::Spiral, Choice::None] {
            let plan = plan(&state(Setup::Own, true, false, vec![42]), choice, &[]);
            assert_eq!((plan.steps, plan.exec_line, plan.warning), (vec![], None, Some(Warning::UserRunsOwn)));
        }
    }

    #[test]
    fn the_workspaces_of_our_exec_are_read_back() {
        let ours = Path::new("/c/40-sway-tweaks.conf");
        let of = |line: &str| exec_workspaces(&[directive("/c/40-sway-tweaks.conf", 5, line)], ours);
        assert_eq!(of("exec autotiling -w 1 3"), vec![1, 3]);
        assert_eq!(of("exec autotiling --workspaces 2 --limit 2"), vec![2]);
        assert_eq!(of("exec autotiling"), Vec::<u32>::new());
        assert_eq!(exec_workspaces(&[directive("/home/u/config", 5, "exec autotiling -w 4")], ours), Vec::<u32>::new());
    }

    fn set(program: &str, key: &str, value: &str) -> Step {
        Step::Run { program: program.into(), args: vec!["set".into(), key.into(), value.into()] }
    }

    #[test]
    fn with_swaydesk_a_changed_list_is_written_before_the_script_runs() {
        let config = "/usr/libexec/swaydesk/sway-desktop-config";
        let chosen = plan(&state(swaydesk(PACKAGE), false, false, vec![]), Choice::Spiral, &[3, 1]);
        assert_eq!(
            chosen.steps,
            vec![
                set(config, "auto_tiling", "spiral"),
                set(config, "auto_tiling_workspaces", "1,3"),
                Step::Swaymsg(format!("exec {PACKAGE} apply")),
            ]
        );
        let mut had = state(swaydesk(PACKAGE), false, false, vec![]);
        had.workspaces = vec![2];
        assert_eq!(plan(&had, Choice::Spiral, &[]).steps[1], set(config, "auto_tiling_workspaces", "all"));
        // A mesma lista (e um Swaydesk sem a chave, com todas): o `set` dela não é chamado
        assert_eq!(plan(&had, Choice::Spiral, &[2]).steps.len(), 2);
    }

    #[test]
    fn without_swaydesk_the_list_goes_in_the_exec_and_a_change_restarts_ours() {
        let new = plan(&state(Setup::Own, false, false, vec![]), Choice::Spiral, &[3, 1, 3]);
        assert_eq!(new.exec_line.as_deref(), Some("exec autotiling -w 1 3"));
        assert_eq!(new.steps, vec![Step::Swaymsg("exec autotiling -w 1 3".into())]);

        let mut running = state(Setup::Own, false, true, vec![42]);
        running.workspaces = vec![1, 3];
        assert_eq!(plan(&running, Choice::Spiral, &[1, 3]).steps, vec![]);
        let changed = plan(&running, Choice::Spiral, &[]);
        assert_eq!(changed.exec_line.as_deref(), Some("exec autotiling"));
        assert_eq!(changed.steps, vec![Step::Kill(42), Step::Swaymsg("exec autotiling".into())]);
        // O que não é nosso (sem o exec) não é reiniciado
        let other = plan(&state(Setup::Own, false, false, vec![42]), Choice::Spiral, &[2]);
        assert_eq!(other.steps, vec![]);
    }

    #[test]
    fn main_and_stack_is_a_choice_with_its_own_program() {
        assert_eq!(Choice::from_config_value("main-stack\n"), Choice::MainStack);
        assert_eq!(Choice::MainStack.config_value(), "main-stack");
        let tmp = Tmp::new();
        let bin = tmp.file("bin/swaydesk-main-stack", "#!/bin/sh\n");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        let found: Vec<Choice> = installed(&bin.parent().unwrap().display().to_string()).iter().map(|t| t.choice).collect();
        assert_eq!(found, vec![Choice::MainStack]);
    }

    #[test]
    fn the_users_own_main_stack_counts_also_through_our_packages_snippet() {
        let ours = Path::new("/c/40-sway-tweaks.conf");
        let own = |words: &[&str]| {
            let words = words.iter().map(|w| w.to_string()).collect();
            user_runs_own(&[Directive { file: PathBuf::from("/c/snippet.conf"), line: 1, words }], ours)
        };
        assert!(own(&["exec", "swaydesk-main-stack"]));
        assert!(own(&["exec", "sh", "-c", "[ -n \"${SWAYDESK_SESSION:-}\" ] && exit 0; exec /usr/bin/swaydesk-main-stack"]));
        assert!(!own(&["exec", "sh", "-c", "man swaydesk-main-stack.1"]));
        assert!(!own(&["exec", "man", "swaydesk-main-stack"]));
    }

    #[test]
    fn without_swaydesk_main_and_stack_replaces_our_spiral() {
        let plan = plan(&state(Setup::Own, false, true, vec![42]), Choice::MainStack, &[2]);
        assert_eq!(plan.exec_line.as_deref(), Some("exec swaydesk-main-stack -w 2"));
        assert_eq!(plan.steps, vec![Step::Kill(42), Step::Swaymsg("exec swaydesk-main-stack -w 2".into())]);
    }

    #[test]
    fn a_tool_started_by_hand_is_not_joined_by_the_other_one() {
        // Sem o exec nosso, o autiling aberto à mão fica: subir o outro faria os dois brigarem
        let plan = plan(&state(Setup::Own, false, false, vec![42]), Choice::MainStack, &[]);
        assert_eq!((plan.steps, plan.exec_line, plan.warning), (vec![], None, Some(Warning::OtherRunning)));
    }

    fn mixed(setup: Setup, ours: Choice, running: &[(u32, Choice)]) -> State {
        State { setup, user_runs_own: false, ours: Some(ours), running: running.to_vec(), workspaces: vec![] }
    }

    #[test]
    fn only_the_processes_of_our_tool_are_stopped() {
        use Choice::{MainStack, Spiral};
        let both = [(42, Spiral), (50, MainStack)];
        assert_eq!(plan(&mixed(Setup::Own, Spiral, &both), Choice::None, &[]).steps, vec![Step::Kill(42)]);
        // Trocar para a que alguém abriu à mão: a nossa sai, e não entra uma segunda
        let switched = plan(&mixed(Setup::Own, Spiral, &both), MainStack, &[]);
        assert_eq!(switched.steps, vec![Step::Kill(42)]);
        assert_eq!(switched.exec_line.as_deref(), Some("exec swaydesk-main-stack"));
        let swaydesk_plan = plan(&mixed(swaydesk(PACKAGE), Spiral, &both), Choice::None, &[]);
        assert_eq!(swaydesk_plan.steps[0], Step::Kill(42));
        assert!(!swaydesk_plan.steps.contains(&Step::Kill(50)));
    }

    #[test]
    fn a_hand_started_tool_is_reported_even_when_we_have_an_exec() {
        let state = mixed(Setup::Own, Choice::MainStack, &[(42, Choice::Spiral)]);
        let plan = plan(&state, Choice::MainStack, &[2]);
        assert_eq!((plan.steps, plan.exec_line, plan.warning), (vec![], None, Some(Warning::OtherRunning)));
    }

    #[test]
    fn the_users_own_tool_is_found_however_the_exec_is_written() {
        let tmp = Tmp::new();
        let ours = tmp.file("40-sway-tweaks.conf", "");
        let of = |line: &str| {
            let config = tmp.file("config", &format!("{line}\n"));
            user_runs_own(&crate::reader::read(&config).unwrap(), &ours)
        };
        for own in [
            r#"exec "swaydesk-main-stack -w 1""#,
            "exec env FOO=1 swaydesk-main-stack",
            "exec setsid autotiling",
            "exec python3 /usr/bin/autotiling",
            "exec timeout 5s autotiling",
            "exec sh -lc 'swaydesk-main-stack'",
            "exec sh -c 'sleep 2 && FOO=1 /usr/bin/autotiling'",
            r#"exec sh -c '[ -n "${SWAYDESK_SESSION:-}" ] && exit 0; exec /usr/bin/swaydesk-main-stack'"#,
        ] {
            assert!(of(own), "{own}");
        }
        for other in ["exec man swaydesk-main-stack", "exec sh -c 'man autotiling'", "exec env FOO=1 foot"] {
            assert!(!of(other), "{other}");
        }
    }

    #[test]
    fn in_the_swaydesk_session_a_guarded_snippet_does_not_count() {
        let words = |text: &[&str]| Directive { file: PathBuf::from("/c/config"), line: 1, words: text.iter().map(|w| w.to_string()).collect() };
        let guarded = words(&["exec", "sh", "-c", "[ -n \"${SWAYDESK_SESSION:-}\" ] && exit 0; exec /usr/bin/swaydesk-main-stack"]);
        let swaydesk = words(&["exec_always", PACKAGE, "apply"]);
        assert!(!user_runs_own(&[swaydesk, guarded], Path::new("/c/40-sway-tweaks.conf")));
    }

    #[test]
    fn with_swaydesk_a_user_who_runs_their_own_keeps_it_running() {
        let mut state = mixed(swaydesk(PACKAGE), Choice::Spiral, &[(42, Choice::Spiral)]);
        state.user_runs_own = true;
        assert!(!plan(&state, Choice::None, &[]).steps.contains(&Step::Kill(42)));
    }
}
