//! A barra do Sway (a swaybar): `bar <id> { position top … }` no arquivo do app, com o id da barra que já existe.
//!
//! Como o Sway 1.10 lê a barra (conferido no código):
//! - um bloco com o id de uma barra que já existe muda essa barra; com outro id, cria mais uma;
//! - um bloco sem id cria a `bar-N`, onde N é o número de barras até ali. Um bloco vazio não cria nada.
//!
//! Por isso o app só mexe quando há uma barra só, definida antes do arquivo dele: senão, a linha dele abriria outra.

use std::path::Path;

use crate::apply::Apply;
use crate::reader::Directive;
use crate::session::{includes, Ours};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Bar {
    Position,
    Mode,
    Font,
    WorkspaceButtons,
    StripNumbers,
    TrayOutput,
    StatusCommand,
    Background,
    Statusline,
    Separator,
    FocusedWorkspace,
    ActiveWorkspace,
    InactiveWorkspace,
    UrgentWorkspace,
}

pub const ALL: [Bar; 14] = [
    Bar::Position,
    Bar::Mode,
    Bar::Font,
    Bar::WorkspaceButtons,
    Bar::StripNumbers,
    Bar::TrayOutput,
    Bar::StatusCommand,
    Bar::Background,
    Bar::Statusline,
    Bar::Separator,
    Bar::FocusedWorkspace,
    Bar::ActiveWorkspace,
    Bar::InactiveWorkspace,
    Bar::UrgentWorkspace,
];

/// Os programas de status que a página oferece, quando instalados.
pub const STATUS: [&str; 2] = ["i3status", "i3blocks"];

/// O que a página da barra pode fazer com este config.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Which {
    /// Uma barra só, antes do arquivo do app: o id dela.
    One(String),
    /// O config não tem uma barra do Sway.
    None,
    /// Mais de uma, ou uma com um id que o app não escreveria.
    Several,
    /// Outro programa no lugar da swaybar (`swaybar_command waybar`).
    Program(String),
    /// A barra vem depois do arquivo do app.
    AfterOurs,
    /// O arquivo do app tem ajustes de uma barra que o config não tem mais: eles abrem uma barra a mais.
    Orphan,
}

/// O que o Sway aceita depois do id (sway/commands/bar.c): é assim que ele sabe se a primeira palavra é um id.
const SUBCOMMANDS: [&str; 31] = [
    "bindcode", "binding_mode_indicator", "bindsym", "colors", "font", "gaps", "height", "hidden_state", "icon_theme", "id", "mode",
    "modifier", "output", "pango_markup", "position", "separator_symbol", "status_command", "status_edge_padding", "status_padding",
    "strip_workspace_name", "strip_workspace_numbers", "swaybar_command", "tray_bindcode", "tray_bindsym", "tray_output",
    "tray_padding", "unbindcode", "unbindsym", "workspace_buttons", "workspace_min_width", "wrap_scroll",
];

impl Bar {
    /// O nome dentro do bloco `bar`.
    pub fn name(self) -> &'static str {
        match self {
            Bar::Position => "position",
            Bar::Mode => "mode",
            Bar::Font => "font",
            Bar::WorkspaceButtons => "workspace_buttons",
            Bar::StripNumbers => "strip_workspace_numbers",
            Bar::TrayOutput => "tray_output",
            Bar::StatusCommand => "status_command",
            Bar::Background => "colors background",
            Bar::Statusline => "colors statusline",
            Bar::Separator => "colors separator",
            Bar::FocusedWorkspace => "colors focused_workspace",
            Bar::ActiveWorkspace => "colors active_workspace",
            Bar::InactiveWorkspace => "colors inactive_workspace",
            Bar::UrgentWorkspace => "colors urgent_workspace",
        }
    }

    /// O valor do Sway quando o config não diz nada.
    pub fn default_value(self) -> &'static str {
        match self {
            Bar::Position => "bottom",
            Bar::Mode => "dock",
            Bar::Font => "monospace 10",
            Bar::WorkspaceButtons => "yes",
            Bar::StripNumbers => "no",
            Bar::TrayOutput => "*",
            Bar::StatusCommand => "-",
            Bar::Background => "#000000",
            Bar::Statusline => "#ffffff",
            Bar::Separator => "#666666",
            Bar::FocusedWorkspace => "#4c7899 #285577 #ffffff",
            Bar::ActiveWorkspace => "#333333 #5f676a #ffffff",
            Bar::InactiveWorkspace => "#333333 #222222 #888888",
            Bar::UrgentWorkspace => "#2f343a #900000 #ffffff",
        }
    }
}

fn is_subcommand(word: Option<&String>) -> bool {
    word.is_some_and(|w| SUBCOMMANDS.iter().any(|s| w.eq_ignore_ascii_case(s)))
}

/// O id, se a diretiva tem um, e o que vem depois dele.
fn split(words: &[String]) -> Option<(Option<&str>, &[String])> {
    if !words.first()?.eq_ignore_ascii_case("bar") {
        return None;
    }
    if words.get(1).is_some_and(|w| w != "id") && is_subcommand(words.get(2)) {
        return Some((Some(words[1].as_str()), &words[2..]));
    }
    Some((None, &words[1..]))
}

/// O ajuste e as palavras do valor dele.
fn written(words: &[String]) -> Option<(Bar, &[String])> {
    let (_, rest) = split(words)?;
    ALL.into_iter().find_map(|bar| {
        let name: Vec<&str> = bar.name().split(' ').collect();
        let same = rest.len() > name.len() && name.iter().zip(rest).all(|(ours, word)| word.eq_ignore_ascii_case(ours));
        same.then(|| (bar, &rest[name.len()..]))
    })
}

/// O ajuste que uma diretiva `bar …` muda, de qualquer barra.
pub fn key(words: &[String]) -> Option<Bar> {
    written(words).map(|(bar, _)| bar)
}

/// O valor que a diretiva dá ao ajuste, na forma que o app grava.
pub fn value(words: &[String], bar: Bar) -> Option<String> {
    let (_, value) = written(words).filter(|(found, _)| *found == bar)?;
    let value = value.join(" ");
    Some(match bar {
        Bar::Position | Bar::Mode => value.to_ascii_lowercase(),
        Bar::Font => value.strip_prefix("pango:").map(String::from).unwrap_or(value),
        Bar::WorkspaceButtons | Bar::StripNumbers => {
            let on = ["1", "yes", "on", "true", "enable", "enabled", "active"].contains(&value.to_ascii_lowercase().as_str());
            if on { "yes" } else { "no" }.into()
        }
        _ => value,
    })
}

pub fn valid(bar: Bar, words: &[&str]) -> bool {
    let one_of = |choices: &[&str]| matches!(words, [w] if choices.contains(w));
    match bar {
        Bar::Position => one_of(&["top", "bottom"]),
        Bar::Mode => one_of(&["dock", "hide", "invisible"]),
        Bar::Font => {
            let plain = |w: &&str| w.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'));
            words.iter().any(|w| !w.is_empty()) && words.iter().all(plain)
        }
        Bar::WorkspaceButtons | Bar::StripNumbers => one_of(&["yes", "no"]),
        Bar::TrayOutput => matches!(words, [w] if *w == "*" || plain_name(w)),
        // Só um da lista: o comando do config do usuário fica no config dele
        Bar::StatusCommand => matches!(words, [w] if *w == "-" || STATUS.contains(w)),
        Bar::Background | Bar::Statusline | Bar::Separator => matches!(words, [c] if crate::file::colour(c)),
        Bar::FocusedWorkspace | Bar::ActiveWorkspace | Bar::InactiveWorkspace | Bar::UrgentWorkspace => {
            words.len() == 3 && words.iter().all(|w| crate::file::colour(w))
        }
    }
}

fn plain_name(word: &str) -> bool {
    !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Um id que o Sway lê como id, e não como outro comando.
pub fn valid_id(id: &str) -> bool {
    plain_name(id) && !is_subcommand(Some(&id.to_string()))
}

/// As linhas do ajuste dentro do bloco.
pub fn lines(bar: Bar, value: &str) -> Vec<String> {
    let line = format!("{} {value}", bar.name());
    match (bar, value) {
        (Bar::TrayOutput, "*" | "none") => vec![line],
        // O tray_output soma telas: o `*` tira as de antes
        (Bar::TrayOutput, _) => vec![format!("{} *", bar.name()), line],
        _ => vec![line],
    }
}

/// Aplica um valor que já passou pelo [`valid`]: na hora, menos a posição, que a swaybar só lê ao abrir.
pub fn change(id: &str, bar: Bar, value: &str) -> Apply {
    if bar == Bar::Position {
        return Apply { commands: vec![], reload: true };
    }
    Apply { commands: lines(bar, value).into_iter().map(|line| format!("bar {id} {line}")).collect(), reload: false }
}

/// Volta ao valor de sem o app. Um que o app não gravaria (um comando com aspas, uma saída somada a outra) só volta
/// certo recarregando.
pub fn restore(id: &str, bar: Bar, earlier: Option<&str>) -> Apply {
    let ours = |v: &&str| valid(bar, &v.split_whitespace().collect::<Vec<_>>()) && (bar != Bar::TrayOutput || ["*", "none"].contains(v));
    match earlier.filter(ours) {
        Some(value) => change(id, bar, value),
        None => Apply { commands: vec![], reload: true },
    }
}

/// Uma barra do config, fora do arquivo do app.
struct Found {
    id: String,
    after: bool,
    program: Option<String>,
}

/// `in_file` é o id que o arquivo do app usa, se ele tem ajustes da barra.
pub fn which(directives: &[Directive], ours: &Path, in_file: Option<&str>) -> Which {
    let ours = Ours::new(ours);
    let mut bars: Vec<Found> = Vec::new();
    let mut current: Option<usize> = None;
    let mut after = false;
    for d in directives {
        if ours.is(&d.file) || includes(d).is_some_and(|p| ours.is_included_as(p)) {
            after = true;
            continue;
        }
        let Some((id, rest)) = split(&d.words) else { continue };
        if rest.last().is_some_and(|w| w == "{") {
            current = None;
            continue;
        }
        let known = match id {
            Some(id) => bars.iter().position(|b| b.id == id),
            None => current,
        };
        let index = known.unwrap_or_else(|| {
            let id = id.map_or_else(|| format!("bar-{}", bars.len()), String::from);
            bars.push(Found { id, after, program: None });
            bars.len() - 1
        });
        current = Some(index);
        match rest {
            [name, id] if name.eq_ignore_ascii_case("id") => bars[index].id = id.clone(),
            [name, program, ..] if name.eq_ignore_ascii_case("swaybar_command") => {
                let program = program.split_whitespace().next().unwrap_or("");
                let program = program.rsplit('/').next().unwrap_or("").to_string();
                bars[index].program = Some(program).filter(|p| p != "swaybar");
            }
            _ => {}
        }
    }
    if let Some(in_file) = in_file.filter(|id| !bars.iter().any(|b| b.id == *id && !b.after)) {
        // A barra continua no config, só que lida depois: dizer que ela sumiu mandaria o usuário procurar o que não falta
        return match bars.as_slice() {
            [Found { after: true, program: None, id }] if id == in_file => Which::AfterOurs,
            _ => Which::Orphan,
        };
    }
    match bars.as_slice() {
        [] => Which::None,
        [bar] => match &bar.program {
            Some(program) => Which::Program(program.clone()),
            None if bar.after => Which::AfterOurs,
            None if !valid_id(&bar.id) => Which::Several,
            None => Which::One(bar.id.clone()),
        },
        _ => Which::Several,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{Tweaks, HEADER};
    use crate::model::Key;
    use crate::reader::{conflicts, read_with, Env};
    use crate::session::{earlier, without_ours};

    const OURS: &str = "/c/40-sway-tweaks.conf";

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(String::from).collect()
    }

    /// As diretivas de um config de verdade, com o arquivo do app em `config.d`.
    fn config(name: &str, main: &str, ours: &str, later: &str) -> (Vec<Directive>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("sway-tweaks-bar-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("config.d")).unwrap();
        let file = dir.join("config.d/40-sway-tweaks.conf");
        std::fs::write(dir.join("config"), main).unwrap();
        std::fs::write(&file, ours).unwrap();
        std::fs::write(dir.join("config.d/99-local.conf"), later).unwrap();
        let read = read_with(&dir.join("config"), &Env::default()).unwrap();
        let file = std::fs::canonicalize(&file).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        (read, file)
    }

    fn which_of(name: &str, main: &str, ours: &str, later: &str) -> Which {
        let (read, file) = config(name, main, ours, later);
        which(&read, &file, Tweaks::parse(ours).bar_id())
    }

    fn good(bar: Bar) -> &'static str {
        match bar {
            Bar::Position => "top",
            Bar::Mode => "hide",
            Bar::Font => "Noto Sans 11",
            Bar::WorkspaceButtons => "no",
            Bar::StripNumbers => "yes",
            Bar::TrayOutput => "HDMI-A-1",
            Bar::StatusCommand => "i3status",
            Bar::Background | Bar::Statusline | Bar::Separator => "#10203040",
            _ => "#102030 #405060 #708090",
        }
    }

    fn now(commands: &[&str]) -> Apply {
        Apply { commands: commands.iter().map(|c| c.to_string()).collect(), reload: false }
    }

    fn reload() -> Apply {
        Apply { commands: vec![], reload: true }
    }

    #[test]
    fn every_setting_goes_into_one_block_and_is_read_back() {
        let mut all = Tweaks::default();
        all.set_bar_id("bar-0").unwrap();
        for bar in ALL {
            assert!(valid(bar, &good(bar).split(' ').collect::<Vec<_>>()), "{bar:?}");
            assert_eq!(key(&words(&format!("bar bar-0 {} {}", bar.name(), good(bar)))), Some(bar));
            all.set(Key::Bar(bar), good(bar)).unwrap();
        }
        let text = all.render();
        assert_eq!(text.matches("bar bar-0 {").count(), 1, "{text}");
        assert_eq!(Tweaks::parse(&text), all);
    }

    #[test]
    fn the_block_as_it_is_written() {
        let mut t = Tweaks::default();
        t.set_bar_id("main").unwrap();
        t.set(Key::Bar(Bar::Position), "top").unwrap();
        t.set(Key::Bar(Bar::TrayOutput), "DP-1").unwrap();
        t.set(Key::Bar(Bar::Background), "#112233").unwrap();
        // O tray_output soma: sem o `*` antes, a bandeja ficaria também na tela que o config já dá
        assert_eq!(
            t.render(),
            format!("{HEADER}bar main {{\n    position top\n    tray_output *\n    tray_output DP-1\n    colors background #112233\n}}\n")
        );
    }

    #[test]
    fn nothing_is_written_without_the_bars_id_or_without_a_setting() {
        let mut t = Tweaks::default();
        assert!(t.set(Key::Bar(Bar::Position), "top").is_err());
        t.set_bar_id("bar-0").unwrap();
        assert_eq!(t.render(), HEADER);
        for bad in ["", "a b", "a{", "a;b", "$x", "id", "position"] {
            assert!(t.set_bar_id(bad).is_err(), "{bad:?}");
        }
        t.set(Key::Bar(Bar::Position), "top").unwrap();
        t.clear_bar();
        assert_eq!(t, Tweaks::default());
    }

    #[test]
    fn the_id_in_the_file_is_known_only_while_it_has_a_setting() {
        let mut t = Tweaks::default();
        t.set_bar_id("bar-0").unwrap();
        assert_eq!(t.bar_id(), None);
        t.set(Key::Bar(Bar::Mode), "hide").unwrap();
        assert_eq!(t.bar_id(), Some("bar-0"));
        t.unset(Key::Bar(Bar::Mode));
        assert_eq!(t.bar_id(), None);
    }

    #[test]
    fn a_directive_is_known_with_and_without_the_id() {
        assert_eq!(key(&words("bar position top")), Some(Bar::Position));
        assert_eq!(key(&words("BAR bar-0 Position top")), Some(Bar::Position));
        assert_eq!(key(&words("bar bar-0 colors background #000000")), Some(Bar::Background));
        assert_eq!(key(&words("bar colors focused_workspace #1 #2 #3")), Some(Bar::FocusedWorkspace));
        for line in ["bar", "bar {", "bar bar-0 {", "bar bar-0 height 20", "bar height 20", "bar position", "bar colors background", "bar colors focused_background #000000", "mode x"] {
            assert_eq!(key(&words(line)), None, "{line}");
        }
    }

    #[test]
    fn values_come_in_the_form_the_app_writes() {
        let of = |line: &str, bar| value(&words(line), bar);
        assert_eq!(of("bar position TOP", Bar::Position).as_deref(), Some("top"));
        assert_eq!(of("bar workspace_buttons on", Bar::WorkspaceButtons).as_deref(), Some("yes"));
        assert_eq!(of("bar strip_workspace_numbers false", Bar::StripNumbers).as_deref(), Some("no"));
        assert_eq!(of("bar font pango:Noto Sans 11", Bar::Font).as_deref(), Some("Noto Sans 11"));
        assert_eq!(of("bar status_command i3status -c /x", Bar::StatusCommand).as_deref(), Some("i3status -c /x"));
        assert_eq!(of("bar position top", Bar::Mode), None);
    }

    #[test]
    fn wrong_values_never_become_a_line() {
        for (bar, text) in [
            (Bar::Position, "left"), (Bar::Position, "top bottom"), (Bar::Mode, "overlay"), (Bar::Mode, "toggle"),
            (Bar::Font, ""), (Bar::Font, "a; exec x"), (Bar::Font, "a, b"), (Bar::Font, "a {"), (Bar::Font, "$x"), (Bar::Font, "\"a\""),
            (Bar::WorkspaceButtons, "toggle"), (Bar::TrayOutput, "a b"), (Bar::TrayOutput, "a;b"), (Bar::TrayOutput, "}"),
            (Bar::StatusCommand, "touch /tmp/x"), (Bar::StatusCommand, "i3status -c x"),
            (Bar::Background, "#fff"), (Bar::Background, "red"), (Bar::FocusedWorkspace, "#112233"), (Bar::FocusedWorkspace, "#112233 #112233 #112233 #112233"),
        ] {
            assert!(!valid(bar, &text.split_whitespace().collect::<Vec<_>>()), "{bar:?} {text:?}");
        }
        assert!(valid(Bar::StatusCommand, &["-"]) && valid(Bar::TrayOutput, &["none"]) && valid(Bar::TrayOutput, &["*"]));
        assert!(valid(Bar::Font, &["Çedilha", "Sans", "10.5"]));
    }

    #[test]
    fn a_change_applies_to_that_bar_at_once() {
        assert_eq!(change("bar-0", Bar::Mode, "hide"), now(&["bar bar-0 mode hide"]));
        assert_eq!(change("m", Bar::Background, "#112233"), now(&["bar m colors background #112233"]));
        assert_eq!(change("m", Bar::TrayOutput, "DP-1"), now(&["bar m tray_output *", "bar m tray_output DP-1"]));
    }

    #[test]
    fn the_bar_only_moves_when_sway_reloads() {
        // O Sway aceita e o get_bar_config muda, mas a swaybar só usa a posição ao abrir (visto na tela, 1.10)
        assert_eq!(change("bar-0", Bar::Position, "top"), reload());
        assert_eq!(restore("bar-0", Bar::Position, Some("top")), reload());
    }

    #[test]
    fn restoring_reloads_when_the_users_own_value_is_not_one_the_app_writes() {
        assert_eq!(restore("b", Bar::Mode, Some("dock")), now(&["bar b mode dock"]));
        assert_eq!(restore("b", Bar::TrayOutput, Some("none")), now(&["bar b tray_output none"]));
        // Outras linhas do config podem somar mais telas a esta
        assert_eq!(restore("b", Bar::TrayOutput, Some("DP-1")), reload());
        assert_eq!(restore("b", Bar::StatusCommand, Some("while date; do sleep 1; done")), reload());
        assert_eq!(restore("b", Bar::Font, Some("Fira Code, 12")), reload());
        assert_eq!(restore("b", Bar::Font, None), reload());
    }

    #[test]
    fn the_defaults_are_valid() {
        for bar in ALL {
            assert!(valid(bar, &bar.default_value().split(' ').collect::<Vec<_>>()), "{bar:?}");
        }
    }

    const INCLUDE: &str = "include config.d/*\n";

    #[test]
    fn one_bar_before_our_file_is_the_one_to_change() {
        let bar0 = Which::One("bar-0".into());
        assert_eq!(which_of("one", &format!("bar {{\n position top\n}}\n{INCLUDE}"), "", ""), bar0);
        assert_eq!(which_of("one-ours", &format!("bar {{\n position top\n}}\n{INCLUDE}"), "bar bar-0 {\n    mode hide\n}\n", ""), bar0);
        assert_eq!(which_of("named", &format!("bar main {{\n position top\n}}\n{INCLUDE}"), "", ""), Which::One("main".into()));
        assert_eq!(which_of("id", &format!("bar {{\n id main\n position top\n}}\n{INCLUDE}"), "", ""), Which::One("main".into()));
        assert_eq!(which_of("swaybar", &format!("bar {{\n swaybar_command swaybar\n}}\n{INCLUDE}"), "", ""), bar0);
        // O 99-local muda a mesma barra: continua uma só
        assert_eq!(which_of("later", &format!("bar {{\n position top\n}}\n{INCLUDE}"), "", "bar bar-0 {\n mode hide\n}\n"), bar0);
        // Sem o include, a linha dele iria para o fim do config
        assert_eq!(which_of("no-include", "bar {\n position top\n}\n", "", ""), bar0);
    }

    #[test]
    fn the_other_cases_are_left_alone() {
        assert_eq!(which_of("none", INCLUDE, "", ""), Which::None);
        assert_eq!(which_of("empty", &format!("bar {{\n}}\n{INCLUDE}"), "", ""), Which::None);
        assert_eq!(which_of("two", &format!("bar {{\n position top\n}}\nbar {{\n position bottom\n}}\n{INCLUDE}"), "", ""), Which::Several);
        assert_eq!(which_of("two-later", &format!("bar {{\n position top\n}}\n{INCLUDE}"), "", "bar {\n mode hide\n}\n"), Which::Several);
        assert_eq!(which_of("odd-id", &format!("bar \"a b\" {{\n position top\n}}\n{INCLUDE}"), "", ""), Which::Several);
        assert_eq!(which_of("waybar", &format!("bar {{\n swaybar_command /usr/bin/waybar -c x\n}}\n{INCLUDE}"), "", ""), Which::Program("waybar".into()));
        assert_eq!(which_of("after", &format!("{INCLUDE}bar {{\n position top\n}}\n"), "", ""), Which::AfterOurs);
    }

    #[test]
    fn settings_of_a_bar_that_is_gone_or_renamed_are_orphans() {
        let ours = "bar bar-0 {\n    mode hide\n}\n";
        assert_eq!(which_of("gone", INCLUDE, ours, ""), Which::Orphan);
        assert_eq!(which_of("renamed", &format!("bar main {{\n position top\n}}\n{INCLUDE}"), ours, ""), Which::Orphan);
    }

    #[test]
    fn another_bar_after_our_file_is_not_the_one_our_settings_are_for() {
        // Mover a linha não resolveria: o bloco da bar-0 continuaria a abrir outra barra
        let ours = "bar bar-0 {\n    mode hide\n}\n";
        assert_eq!(which_of("other-after", &format!("{INCLUDE}bar main {{\n position top\n}}\n"), ours, ""), Which::Orphan);
    }

    #[test]
    fn a_bar_moved_after_our_file_is_not_said_to_be_gone() {
        let ours = "bar bar-0 {\n    mode hide\n}\n";
        assert_eq!(which_of("moved", &format!("{INCLUDE}bar {{\n position top\n}}\n"), ours, ""), Which::AfterOurs);
    }

    #[test]
    fn values_and_conflicts_come_from_the_same_reader_as_the_rest() {
        let (read, file) = config(
            "values",
            &format!("bar {{\n position top\n colors {{\n  background #111111\n }}\n}}\n{INCLUDE}"),
            "bar bar-0 {\n    position bottom\n}\n",
            "bar bar-0 {\n position top\n}\n",
        );
        assert_eq!(earlier(&read, &file, Key::Bar(Bar::Position)).as_deref(), Some("top"));
        assert_eq!(earlier(&read, &file, Key::Bar(Bar::Background)).as_deref(), Some("#111111"));
        assert_eq!(without_ours(&read, &file, Key::Bar(Bar::Mode)), None);
        let found = conflicts(&read, &file);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].key, found[0].line), (Key::Bar(Bar::Position), 2));
        assert_eq!(which(&read, Path::new(OURS), None), Which::One("bar-0".into()));
    }
}
