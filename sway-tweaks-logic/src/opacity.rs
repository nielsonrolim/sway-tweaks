//! A opacidade das janelas dos apps e os apps que ficam opacos.
//!
//! O Sway aplica a uma janela nova todas as regras `for_window` que casam, na ordem em que as leu, e a última
//! vence. Uma mudança na hora manda de novo todas as regras de opacidade do config, na ordem da leitura, com
//! as do app no lugar do arquivo dele: o resultado é o de um config relido, sem o `reload` (que reinicia a
//! barra, e não muda as janelas já abertas).

use std::path::Path;

use crate::apply::Apply;
use crate::file::Tweaks;
use crate::model::{app_id_criterion, opacity_rule, own_commands, Key, Windows};
use crate::reader::{our_position, Directive};

/// Em %. Com menos de 80, o texto claro de um app escuro sobre um papel de parede branco fica abaixo de 4,5:1.
pub const RANGE: std::ops::RangeInclusive<u8> = 80..=100;

/// Uma regra: as janelas (o critério, com os colchetes) e o comando.
struct Rule {
    criteria: String,
    command: String,
}

fn rule(criteria: String, percent: u8) -> Rule {
    Rule { criteria, command: format!("opacity {}.{:02}", percent / 100, percent % 100) }
}

/// As regras do app: a de todas as janelas e, depois dela, as dos apps opacos, por `app_id` e por `class`
/// (XWayland).
fn ours(tweaks: &Tweaks) -> Vec<Rule> {
    let everyone = tweaks.get(Key::WindowOpacity).and_then(|v| v.parse().ok());
    let mut rules: Vec<Rule> = everyone.map(|percent| rule("[all]".into(), percent)).into_iter().collect();
    for name in tweaks.opaque_apps() {
        rules.extend(["app_id", "class"].map(|by| rule(format!("[{by}=\"{}\"]", app_id_criterion(name)), 100)));
    }
    rules
}

/// As linhas do arquivo do app.
pub(crate) fn lines(tweaks: &Tweaks) -> Vec<String> {
    ours(tweaks).into_iter().map(|r| format!("for_window {} {}", r.criteria, r.command)).collect()
}

/// Uma linha do arquivo do app que é de opacidade.
pub(crate) fn read_line(tweaks: &mut Tweaks, words: &[String]) {
    let Some(rule) = opacity_rule(words) else { return };
    let _ = match rule.windows {
        Windows::All => tweaks.set(Key::WindowOpacity, &rule.percent.to_string()),
        Windows::App(name) if rule.percent == 100 => tweaks.add_opaque_app(&name),
        Windows::App(_) | Windows::XWayland => Ok(()),
    };
}

/// Os comandos de opacidade de um `for_window` de qualquer arquivo, com qualquer critério, no meio de outros
/// comandos ou não. Só palavras simples: o comando volta ao Sway entre aspas.
fn rules_of(directive: &Directive) -> Vec<Rule> {
    let [command, criteria, rest @ ..] = directive.words.as_slice() else { return Vec::new() };
    if !command.eq_ignore_ascii_case("for_window") || !criteria.starts_with('[') {
        return Vec::new();
    }
    let plain = |w: &String| w.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-'));
    own_commands(rest)
        .filter(|words| words.first().is_some_and(|w| w.eq_ignore_ascii_case("opacity")) && words.iter().all(plain))
        // O Sway troca `\\\\` por `\\` ao ler um arquivo, e não num comando do swaymsg
        .map(|words| Rule { criteria: criteria.replace("\\\\", "\\"), command: words.join(" ") })
        .collect()
}

/// Leva a opacidade de `tweaks` às janelas abertas e às futuras. `directives` é o config como foi lido, com ou
/// sem o arquivo do app (`file`).
///
/// O Sway ignora um `for_window` igual a um que já tem, e a regra ficaria no lugar antigo: o `nop <stamp>`, um
/// comando que não faz nada, deixa cada regra diferente das outras deste envio e dos anteriores. `stamp` só tem
/// letras e números.
pub fn apply(directives: &[Directive], file: &Path, tweaks: &Tweaks, stamp: &str) -> Apply {
    let split = our_position(directives, file).unwrap_or(directives.len());
    let same = |d: &&Directive| crate::reader::same_file(&d.file, file);
    let others = |part: &[Directive]| part.iter().filter(|d| !same(d)).flat_map(rules_of).collect::<Vec<_>>();
    let mut rules = vec![rule("[all]".into(), 100)];
    rules.extend(others(&directives[..split]));
    rules.extend(ours(tweaks));
    rules.extend(others(&directives[split..]));
    // As das janelas abertas ficam juntas, no fim: vão numa mensagem só, e nenhuma janela pisca com um valor do meio
    let future = rules.iter().enumerate().map(|(i, r)| format!("for_window {} \"{}, nop {stamp}-{i}\"", r.criteria, r.command));
    let open = rules.iter().map(|r| format!("{} {}", r.criteria, r.command));
    let commands = future.chain(open).collect();
    Apply { commands, reload: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::HEADER;
    use std::path::PathBuf;

    const OURS: &str = "/c/40-sway-tweaks.conf";

    fn directive(file: &str, words: &[&str]) -> Directive {
        Directive { file: PathBuf::from(file), line: 1, words: words.iter().map(|w| w.to_string()).collect() }
    }

    fn tweaks(percent: Option<&str>, opaque: &[&str]) -> Tweaks {
        let mut t = Tweaks::default();
        if let Some(p) = percent {
            t.set(Key::WindowOpacity, p).unwrap();
        }
        for name in opaque {
            t.add_opaque_app(name).unwrap();
        }
        t
    }

    /// Só os comandos das janelas abertas; os das futuras têm de ser os mesmos, na mesma ordem.
    fn live(apply: Apply) -> Vec<String> {
        let order: Vec<bool> = apply.commands.iter().map(|c| c.starts_with("for_window ")).collect();
        let (rules, now): (Vec<_>, Vec<_>) = apply.commands.into_iter().partition(|c| c.starts_with("for_window "));
        let same: Vec<String> = rules
            .iter()
            .map(|r| r["for_window ".len()..].split(", nop s1-").next().unwrap().replacen("] \"", "] ", 1))
            .collect();
        assert_eq!(same, now);
        // Juntas no fim, para irem numa mensagem só
        assert!(rules.len() == now.len() && order.windows(2).all(|w| w[0] >= w[1]), "{order:?}");
        assert!(!apply.reload);
        now
    }

    #[test]
    fn the_lines_come_in_order_and_read_back() {
        let mut t = tweaks(Some("85"), &["org.x.Y"]);
        assert_eq!(
            t.render().strip_prefix(HEADER).unwrap(),
            "for_window [all] opacity 0.85\n\
             for_window [app_id=\"^org[.]x[.]Y$\"] opacity 1.00\n\
             for_window [class=\"^org[.]x[.]Y$\"] opacity 1.00\n"
        );
        assert_eq!(Tweaks::parse(&t.render()), t);
        t.unset(Key::WindowOpacity);
        assert_eq!(Tweaks::parse(&t.render()), t);
        assert!(t.remove_opaque_app("org.x.Y"));
        assert_eq!(t.render(), HEADER);
    }

    #[test]
    fn it_goes_from_80_to_100() {
        for ok in RANGE {
            let t = tweaks(Some(&ok.to_string()), &[]);
            assert_eq!(Tweaks::parse(&t.render()), t, "{ok}");
        }
        for bad in ["79", "101", "0.9", "", "90 , exec x", "-1"] {
            assert!(Tweaks::default().set(Key::WindowOpacity, bad).is_err(), "{bad:?}");
        }
        assert!(Tweaks::default().add_opaque_app("x\"] exec y").is_err());
    }

    #[test]
    fn a_change_replays_the_config_with_our_rules_in_their_place() {
        let config = [
            directive("/c/config", &["for_window", "[app_id=\"kitty\"]", "opacity", "0.8"]),
            directive("/c/config", &["include", OURS]),
            directive(OURS, &["for_window", "[all]", "opacity", "0.95"]),
            directive("/c/99-local.conf", &["for_window", "[title=\"a b\"]", "floating", "enable", ",", "opacity", "set", "0.5"]),
            directive("/c/99-local.conf", &["for_window", "[app_id=\"x\"]", "border", "none"]),
            directive("/c/99-local.conf", &["for_window", "[all]", "border", "none", ";", "[app_id=\"y\"]", "opacity", "0.5"]),
        ];
        assert_eq!(
            live(apply(&config, Path::new(OURS), &tweaks(Some("85"), &["mpv"]), "s1")),
            [
                "[all] opacity 1.00",
                "[app_id=\"kitty\"] opacity 0.8",
                "[all] opacity 0.85",
                "[app_id=\"^mpv$\"] opacity 1.00",
                "[class=\"^mpv$\"] opacity 1.00",
                "[title=\"a b\"] opacity set 0.5",
            ]
        );
    }

    #[test]
    fn restoring_gives_each_window_what_the_config_says() {
        let config = [
            directive("/c/config", &["for_window", "[app_id=\"kitty\"]", "opacity", "0.8"]),
            directive(OURS, &["for_window", "[all]", "opacity", "0.95"]),
        ];
        assert_eq!(
            live(apply(&config, Path::new(OURS), &Tweaks::default(), "s1")),
            ["[all] opacity 1.00", "[app_id=\"kitty\"] opacity 0.8"]
        );
    }

    #[test]
    fn the_same_value_sent_twice_is_not_the_same_rule() {
        let send = |stamp| apply(&[], Path::new(OURS), &tweaks(Some("90"), &[]), stamp).commands;
        assert!(send("1").contains(&"for_window [all] \"opacity 0.90, nop 1-1\"".to_string()));
        assert!(!send("2").contains(&"for_window [all] \"opacity 0.90, nop 1-1\"".to_string()));
    }

    #[test]
    fn a_rule_repeated_in_one_send_is_not_the_same_rule() {
        // 100% depois de uma regra do config: igual à primeira do envio, que o Sway já teria
        let config = [directive("/c/config", &["for_window", "[app_id=\".*\"]", "opacity", "0.85"])];
        let sent = apply(&config, Path::new(OURS), &tweaks(Some("100"), &[]), "s1").commands;
        let mut rules: Vec<_> = sent.iter().filter(|c| c.starts_with("for_window ")).collect();
        let total = rules.len();
        rules.sort();
        rules.dedup();
        assert_eq!((rules.len(), total), (3, 3), "{sent:?}");
    }

    #[test]
    fn a_doubled_backslash_of_the_file_is_one_in_a_command() {
        let config = [directive("/c/config", &["for_window", r#"[app_id="^w\\.x\.y$"]"#, "opacity", "0.8"])];
        assert_eq!(
            live(apply(&config, Path::new(OURS), &Tweaks::default(), "s1"))[1],
            r#"[app_id="^w\.x\.y$"] opacity 0.8"#
        );
    }

    #[test]
    fn a_window_class_can_have_spaces() {
        let t = tweaks(None, &["VirtualBox Manager"]);
        assert!(t.render().contains("[class=\"^VirtualBox[[:space:]]Manager$\"]"), "{}", t.render());
        assert_eq!(Tweaks::parse(&t.render()), t);
    }

    #[test]
    fn a_command_with_quotes_is_left_out() {
        let config = [directive("/c/config", &["for_window", "[app_id=a]", "opacity", "0.9\" exec y"])];
        assert_eq!(live(apply(&config, Path::new(OURS), &Tweaks::default(), "s1")), ["[all] opacity 1.00"]);
    }
}
