//! O que o app precisa saber do config em uso: qual arquivo o Sway lê, se ele lê o arquivo do app, se as
//! cores seguem o tema do Swaydesk, o valor que vale sem o app e a linha de `include` do Sway puro.

use std::path::{Path, PathBuf};

use crate::model::Key;
use crate::reader::Directive;

pub const FILE_NAME: &str = "40-sway-tweaks.conf";

/// O config que o Sway lê sem `-c`, na ordem dele (sway/main.c, `get_config_path`).
pub fn main_config(home: &Path, config_home: &Path, exists: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    [
        home.join(".sway/config"),
        config_home.join("sway/config"),
        home.join(".i3/config"),
        config_home.join("i3/config"),
        PathBuf::from("/etc/sway/config"),
        PathBuf::from("/etc/i3/config"),
    ]
    .into_iter()
    .find(|path| exists(path))
}

pub fn our_file(config_home: &Path) -> PathBuf {
    config_home.join("sway/config.d").join(FILE_NAME)
}

pub(crate) fn includes(directive: &Directive) -> Option<&Path> {
    match directive.words.as_slice() {
        [include, path] if include == "include" => Some(Path::new(path)),
        _ => None,
    }
}

/// Algum `include` achou o arquivo do app.
pub fn is_read(directives: &[Directive], ours: &Path) -> bool {
    let ours = Ours::new(ours);
    directives.iter().filter_map(includes).any(|path| ours.is_included_as(path))
}

/// O tema do Swaydesk grava as cores das bordas no `sway/config.d/00-accent.conf`; com ele lido, o app não
/// mexe nas cores.
pub fn follows_theme(directives: &[Directive]) -> bool {
    directives
        .iter()
        .filter_map(includes)
        .any(|path| path.file_name().is_some_and(|n| n == "00-accent.conf") && path.parent().is_some_and(|p| p.ends_with("sway/config.d")))
}

/// O valor (as palavras depois da diretiva, como o [`crate::file::Tweaks::set`] recebe) da última diretiva
/// do ajuste lida antes do arquivo do app; sem o arquivo do app na leitura, a última de todas.
pub fn earlier(directives: &[Directive], ours: &Path, key: Key) -> Option<String> {
    let ours = Ours::new(ours);
    let end = directives
        .iter()
        .position(|d| ours.is(&d.file) || includes(d).is_some_and(|p| ours.is_included_as(p)))
        .unwrap_or(directives.len());
    directives[..end].iter().rev().find_map(|d| value_of(&d.words, key))
}

fn value_of(words: &[String], key: Key) -> Option<String> {
    if let Key::Input(input) = key {
        return crate::input::value(words, input);
    }
    if let Key::Bar(bar) = key {
        return crate::bar::value(words, bar);
    }
    if crate::model::key_of(words)? != key {
        return None;
    }
    if key == Key::WindowOpacity {
        return crate::model::opacity_rule(words).map(|rule| rule.percent.to_string());
    }
    let skip = match key {
        Key::GapsInner => 2,
        Key::GapsOuter if words[1].eq_ignore_ascii_case("outer") => 2,
        Key::GapsOuter => return None,
        _ => 1,
    };
    Some(words[skip..].join(" "))
}

/// A linha que faz o Sway ler a pasta do app: com `~` quando a pasta é a de sempre.
pub fn include_line(dir: &Path, home: &Path) -> String {
    match dir.strip_prefix(home) {
        Ok(rest) => format!("include ~/{}/*", rest.display()),
        Err(_) => format!("include {}/*", dir.display()),
    }
}

/// O config do usuário com a linha no fim (o que vem depois vence), ou uma cópia do config do sistema com
/// ela, quando o usuário não tem um.
pub fn with_include(user_config: Option<&str>, system_config: &str, line: &str) -> String {
    let mut text = user_config.unwrap_or(system_config).to_string();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format!("\n# Added by Sway Tweaks, to read its settings\n{line}\n"));
    text
}

/// O texto já tem a linha (como diretiva, não num comentário).
pub fn has_include(text: &str, line: &str) -> bool {
    let wanted: Vec<&str> = line.split_whitespace().collect();
    text.lines().any(|l| {
        let l = l.split('#').next().unwrap_or("");
        l.split_whitespace().collect::<Vec<_>>() == wanted
    })
}

/// O config dado ao Sway na linha de comando (`-c X`, `-cX`, `-dc X`, `--config X`, `--config=X`), como o
/// `getopt_long` do Sway lê (`hCdD:vVc:`: o `-D` também leva valor).
pub fn config_arg(args: &[String]) -> Option<String> {
    let mut it = args.iter().skip(1);
    while let Some(arg) = it.next() {
        if arg == "--" {
            return None;
        }
        if let Some(long) = arg.strip_prefix("--") {
            match long.split_once('=') {
                Some(("config", value)) => return Some(value.to_string()),
                None if long == "config" => return it.next().cloned(),
                _ => {}
            }
            continue;
        }
        let Some(letters) = arg.strip_prefix('-').filter(|l| !l.is_empty()) else { continue };
        for (i, letter) in letters.char_indices() {
            let rest = &letters[i + letter.len_utf8()..];
            match letter {
                'c' => return if rest.is_empty() { it.next().cloned() } else { Some(rest.to_string()) },
                'D' => {
                    if rest.is_empty() {
                        it.next();
                    }
                    break;
                }
                _ => {}
            }
        }
    }
    None
}

/// Um `-c` relativo vale a partir da pasta em que o Sway foi aberto (o `cwd` dele).
pub fn resolve_config(arg: &str, cwd: Option<&Path>) -> Option<PathBuf> {
    let path = Path::new(arg);
    if path.is_absolute() {
        Some(path.to_path_buf())
    } else {
        cwd.map(|c| c.join(path))
    }
}

/// O PID do Sway, pelo nome do socket (`sway-ipc.<uid>.<pid>.sock`).
pub fn sway_pid(swaysock: &str) -> Option<u32> {
    let name = Path::new(swaysock).file_name()?.to_str()?;
    let mut parts = name.strip_prefix("sway-ipc.")?.strip_suffix(".sock")?.split('.');
    let (_uid, pid) = (parts.next()?, parts.next()?);
    pid.parse().ok()
}

/// O config em uso é o do i3, que o i3 também lê e que não aceita as linhas só do Sway.
pub fn is_i3_config(path: &Path, home: &Path, config_home: &Path) -> bool {
    [home.join(".i3/config"), config_home.join("i3/config"), PathBuf::from("/etc/i3/config")].iter().any(|p| p == path)
}

/// O valor que vale sem o arquivo do app: a última diretiva do ajuste fora dele, em todo o config (uma lida
/// depois dele também, a de um conflito).
pub fn without_ours(directives: &[Directive], ours: &Path, key: Key) -> Option<String> {
    let ours = Ours::new(ours);
    directives.iter().rev().filter(|d| !ours.is(&d.file)).find_map(|d| value_of(&d.words, key))
}

/// O arquivo do app, com e sem os links resolvidos: os arquivos das diretivas já vêm do leitor sem links, e
/// só os caminhos dos `include` (poucos) são resolvidos um a um.
pub(crate) struct Ours {
    given: PathBuf,
    real: Option<PathBuf>,
}

impl Ours {
    pub(crate) fn new(path: &Path) -> Ours {
        Ours { given: path.to_path_buf(), real: std::fs::canonicalize(path).ok() }
    }

    pub(crate) fn is(&self, path: &Path) -> bool {
        path == self.given || self.real.as_deref() == Some(path)
    }

    pub(crate) fn is_included_as(&self, path: &Path) -> bool {
        self.is(path) || std::fs::canonicalize(path).is_ok_and(|p| self.is(&p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(file: &str, line: usize, text: &str) -> Directive {
        Directive { file: file.into(), line, words: text.split_whitespace().map(String::from).collect() }
    }

    const OURS: &str = "/h/.config/sway/config.d/40-sway-tweaks.conf";

    #[test]
    fn the_main_config_is_the_first_that_exists_in_sways_order() {
        let home = Path::new("/h");
        let xdg = Path::new("/x");
        let only = |p: &'static str| move |q: &Path| q == Path::new(p);
        assert_eq!(main_config(home, xdg, only("/h/.sway/config")), Some("/h/.sway/config".into()));
        assert_eq!(main_config(home, xdg, only("/x/sway/config")), Some("/x/sway/config".into()));
        assert_eq!(main_config(home, xdg, only("/h/.i3/config")), Some("/h/.i3/config".into()));
        assert_eq!(main_config(home, xdg, only("/x/i3/config")), Some("/x/i3/config".into()));
        assert_eq!(main_config(home, xdg, only("/etc/sway/config")), Some("/etc/sway/config".into()));
        assert_eq!(main_config(home, xdg, only("/etc/i3/config")), Some("/etc/i3/config".into()));
        assert_eq!(main_config(home, xdg, |p: &Path| p.starts_with("/x") || p.starts_with("/etc")), Some("/x/sway/config".into()));
        assert_eq!(main_config(home, xdg, |_: &Path| false), None);
    }

    #[test]
    fn our_file_is_in_the_users_config_d() {
        assert_eq!(our_file(Path::new("/h/.config")), Path::new(OURS));
    }

    #[test]
    fn our_file_is_read_when_an_include_found_it() {
        let read = [d("/h/.config/sway/config", 9, &format!("include {OURS}"))];
        assert!(is_read(&read, Path::new(OURS)));
        assert!(!is_read(&[d("/etc/sway/config", 1, "include /etc/sway/config.d/50-x.conf")], Path::new(OURS)));
    }

    #[test]
    fn colours_follow_the_theme_when_its_accent_file_is_read() {
        assert!(follows_theme(&[d("/h/.config/sway/config", 3, "include /h/.config/sway/config.d/00-accent.conf")]));
        assert!(!follows_theme(&[d("/h/.config/sway/config", 3, "include /h/.config/sway/00-accent.conf.bak")]));
        assert!(!follows_theme(&[]));
    }

    #[test]
    fn the_earlier_value_is_the_last_one_read_before_our_file() {
        let read = [
            d("/c", 1, "default_border pixel 1"),
            d("/c", 2, "gaps inner 4"),
            d("/c", 3, "gaps outer 2"),
            d("/c", 4, "default_border pixel 3"),
            d("/c", 5, &format!("include {OURS}")),
            d(OURS, 2, "default_border none"),
            d("/c", 6, "default_border normal 5"),
        ];
        let ours = Path::new(OURS);
        assert_eq!(earlier(&read, ours, Key::DefaultBorder).as_deref(), Some("pixel 3"));
        assert_eq!(earlier(&read, ours, Key::GapsInner).as_deref(), Some("4"));
        assert_eq!(earlier(&read, ours, Key::GapsOuter).as_deref(), Some("2"));
        assert_eq!(earlier(&read, ours, Key::SmartGaps), None);
    }

    #[test]
    fn a_side_of_the_outer_gaps_is_not_the_outer_value() {
        let read = [d("/c", 1, "gaps outer 2"), d("/c", 2, "gaps top 9")];
        assert_eq!(earlier(&read, Path::new(OURS), Key::GapsOuter).as_deref(), Some("2"));
    }

    #[test]
    fn without_our_file_every_directive_counts() {
        let read = [d("/c", 1, "smart_gaps on"), d("/c", 9, "smart_gaps off")];
        assert_eq!(earlier(&read, Path::new(OURS), Key::SmartGaps).as_deref(), Some("off"));
    }

    #[test]
    fn the_include_line_uses_the_tilde_for_the_usual_folder() {
        assert_eq!(include_line(Path::new("/h/.config/sway/config.d"), Path::new("/h")), "include ~/.config/sway/config.d/*");
        assert_eq!(include_line(Path::new("/x/sway/config.d"), Path::new("/h")), "include /x/sway/config.d/*");
    }

    #[test]
    fn the_include_goes_at_the_end_of_the_users_config_or_of_a_copy_of_the_systems() {
        let line = "include ~/.config/sway/config.d/*";
        let added = format!("\n# Added by Sway Tweaks, to read its settings\n{line}\n");
        assert_eq!(with_include(Some("set $mod Mod4\n"), "SYSTEM\n", line), format!("set $mod Mod4\n{added}"));
        assert_eq!(with_include(Some("set $mod Mod4"), "SYSTEM\n", line), format!("set $mod Mod4\n{added}"));
        assert_eq!(with_include(None, "SYSTEM\n", line), format!("SYSTEM\n{added}"));
    }

    /// Uma pasta temporária com links, apagada no fim.
    struct Tmp(PathBuf);

    impl Tmp {
        fn new(name: &str) -> Tmp {
            let dir = std::env::temp_dir().join(format!("sway-tweaks-session-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Tmp(dir)
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn our_file_reached_through_a_link_is_read_and_not_earlier() {
        let tmp = Tmp::new("link");
        let real = tmp.0.join("dotfiles/sway/config.d");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::write(real.join(FILE_NAME), "gaps inner 9\n").unwrap();
        std::fs::create_dir_all(tmp.0.join(".config")).unwrap();
        std::os::unix::fs::symlink(tmp.0.join("dotfiles/sway"), tmp.0.join(".config/sway")).unwrap();
        let ours = our_file(&tmp.0.join(".config"));
        let real_file = real.join(FILE_NAME).display().to_string();
        let read = [
            d("/c", 1, "gaps inner 2"),
            d("/c", 2, &format!("include {real_file}")),
            d(&real_file, 1, "gaps inner 9"),
        ];
        assert!(is_read(&read, &ours));
        assert_eq!(earlier(&read, &ours, Key::GapsInner).as_deref(), Some("2"));
    }

    #[test]
    fn the_include_is_not_added_twice() {
        let line = "include ~/.config/sway/config.d/*";
        let text = format!("set $mod Mod4\n{line}\n");
        assert!(has_include(&text, line));
        assert!(has_include("include   ~/.config/sway/config.d/*  # mine\n", line));
        assert!(!has_include("# include ~/.config/sway/config.d/*\n", line));
        assert!(!has_include("set $mod Mod4\n", line));
    }

    #[test]
    fn the_config_given_to_sway_with_c() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(config_arg(&args(&["sway", "-c", "/a/b"])).as_deref(), Some("/a/b"));
        assert_eq!(config_arg(&args(&["sway", "--config", "x.conf"])).as_deref(), Some("x.conf"));
        assert_eq!(config_arg(&args(&["sway", "--config=/y"])).as_deref(), Some("/y"));
        assert_eq!(config_arg(&args(&["sway", "-c/z"])).as_deref(), Some("/z"));
        assert_eq!(config_arg(&args(&["sway", "-d", "--unsupported-gpu"])), None);
        assert_eq!(config_arg(&args(&["sway", "-c"])), None);
        // Opções curtas juntas: o -D também leva valor, e o que vem depois dele não é opção
        assert_eq!(config_arg(&args(&["sway", "-dc", "/p"])).as_deref(), Some("/p"));
        assert_eq!(config_arg(&args(&["sway", "-dc/p"])).as_deref(), Some("/p"));
        assert_eq!(config_arg(&args(&["sway", "-Dnoatomic", "-c", "/q"])).as_deref(), Some("/q"));
        assert_eq!(config_arg(&args(&["sway", "-D", "c", "-d"])), None);
        assert_eq!(config_arg(&args(&["sway", "-Dc"])), None);
        assert_eq!(config_arg(&args(&["sway", "--", "-c", "/r"])), None);
    }

    #[test]
    fn the_pid_of_sway_is_in_its_socket_name() {
        assert_eq!(sway_pid("/run/user/1000/sway-ipc.1000.4242.sock"), Some(4242));
        assert_eq!(sway_pid("/tmp/other.sock"), None);
        assert_eq!(sway_pid(""), None);
    }

    #[test]
    fn an_i3_config_is_shared_with_i3() {
        let home = Path::new("/h");
        let xdg = Path::new("/x");
        assert!(is_i3_config(Path::new("/h/.i3/config"), home, xdg));
        assert!(is_i3_config(Path::new("/x/i3/config"), home, xdg));
        assert!(is_i3_config(Path::new("/etc/i3/config"), home, xdg));
        assert!(!is_i3_config(Path::new("/x/sway/config"), home, xdg));
    }

    #[test]
    fn the_value_that_wins_without_our_file_is_the_last_one_outside_it() {
        let read = [
            d("/c", 1, "gaps inner 2"),
            d("/c", 2, &format!("include {OURS}")),
            d(OURS, 1, "gaps inner 5"),
            d("/c", 3, "gaps inner 10"),
        ];
        assert_eq!(without_ours(&read, Path::new(OURS), Key::GapsInner).as_deref(), Some("10"));
        assert_eq!(without_ours(&read[..3], Path::new(OURS), Key::GapsInner).as_deref(), Some("2"));
    }

    #[test]
    fn a_relative_config_is_resolved_from_the_working_folder_of_sway() {
        assert_eq!(resolve_config("/abs/c", Some(Path::new("/w"))), Some(PathBuf::from("/abs/c")));
        assert_eq!(resolve_config("dots/c", Some(Path::new("/w"))), Some(PathBuf::from("/w/dots/c")));
        assert_eq!(resolve_config("dots/c", None), None);
    }
}
