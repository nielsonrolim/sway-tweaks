//! Os atalhos da pessoa: uma combinação e o comando que ela roda (`bindsym --no-warn Mod4+x exec foot`).
//!
//! O que o Sway faz com o texto de um atalho (1.10, conferido no código) e por que nem todo comando serve:
//! - ao rodar, separa em `;` e `,` fora de aspas: o resto viraria um comando do Sway;
//! - troca `$nome` pelas variáveis do config ao ler: um `$` do shell vai como `$$`;
//! - uma linha que termina em `\` ou `{` continua na seguinte;
//! - pelo `swaymsg`, tira as aspas dos argumentos; no arquivo, não. Um comando com aspas só se aplica recarregando.

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::apply::Apply;
use crate::reader::Directive;
use crate::session::{includes, Ours};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Modifier {
    Super,
    Ctrl,
    Alt,
    Shift,
}

/// Uma combinação na forma que o app grava: os modificadores numa ordem fixa e uma tecla.
#[derive(Clone, Debug)]
pub struct Combo {
    modifiers: BTreeSet<Modifier>,
    key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadCommand {
    Empty,
    /// Quebra de linha ou outro caractere de controle, `$$`, ou `\` ou `{` no fim.
    Unsupported,
    /// `;` ou `,` fora de aspas.
    Separator,
    OpenQuote,
}

/// Um atalho do config, fora do nosso arquivo, com a mesma combinação.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Used {
    pub command: String,
    pub file: PathBuf,
    pub line: usize,
    /// O nosso não o troca: lido depois, ou com uma opção que o Sway guarda à parte (`--to-code`, `--release`…).
    pub wins: bool,
}

impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for modifier in &self.modifiers {
            let name = match modifier {
                Modifier::Super => "Mod4",
                Modifier::Ctrl => "Ctrl",
                Modifier::Alt => "Mod1",
                Modifier::Shift => "Shift",
            };
            write!(f, "{name}+")?;
        }
        f.write_str(&self.key)
    }
}

// O Sway acha a tecla pelo nome sem distinguir maiúsculas
impl Ord for Combo {
    fn cmp(&self, other: &Combo) -> std::cmp::Ordering {
        let of = |c: &Combo| c.key.to_ascii_lowercase();
        self.modifiers.cmp(&other.modifiers).then_with(|| of(self).cmp(&of(other)))
    }
}

impl PartialOrd for Combo {
    fn partial_cmp(&self, other: &Combo) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Combo {
    fn eq(&self, other: &Combo) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Combo {}

impl Combo {
    /// `Super+shift+x`, em qualquer ordem e com os apelidos do Sway. `None` com outro modificador, sem tecla ou com
    /// duas.
    pub fn parse(text: &str) -> Option<Combo> {
        let mut modifiers = BTreeSet::new();
        let mut key = None;
        for part in text.split('+') {
            let modifier = match part.to_ascii_lowercase().as_str() {
                "mod4" | "super" => Modifier::Super,
                "ctrl" | "control" => Modifier::Ctrl,
                "mod1" | "alt" => Modifier::Alt,
                "shift" => Modifier::Shift,
                "mod2" | "mod3" | "mod5" | "lock" | "caps" | "group1" | "group2" | "group3" | "group4" | "mode_switch" => return None,
                _ => {
                    let name = !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                    if !name || key.is_some() {
                        return None;
                    }
                    key = Some(if part.len() == 1 { part.to_ascii_lowercase() } else { part.to_string() });
                    continue;
                }
            };
            modifiers.insert(modifier);
        }
        Some(Combo { modifiers, key: key? })
    }

    /// Serve para um atalho novo: com Super, Ctrl ou Alt, ou uma tecla que não escreve nada (F1, Print, as de mídia).
    pub fn usable(&self) -> bool {
        let key = self.key.to_ascii_lowercase();
        let function = key.strip_prefix('f').is_some_and(|n| n.parse::<u8>().is_ok());
        self.modifiers.iter().any(|m| *m != Modifier::Shift)
            || function
            || key.starts_with("xf86")
            || ["print", "pause", "scroll_lock", "menu"].contains(&key.as_str())
    }
}

pub fn check_command(command: &str) -> Result<(), BadCommand> {
    let command = command.trim_matches(' ');
    if command.is_empty() {
        return Err(BadCommand::Empty);
    }
    if command.chars().any(char::is_control) || command.contains("$$") || command.ends_with(['\\', '{']) {
        return Err(BadCommand::Unsupported);
    }
    // Aspas e escapes como o argsep do Sway os lê
    let mut quote = None;
    let mut escaped = false;
    for c in command.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' | '\'' if quote.is_none() => quote = Some(c),
            c if quote == Some(c) => quote = None,
            ';' | ',' if quote.is_none() => return Err(BadCommand::Separator),
            _ => {}
        }
    }
    if quote.is_some() { Err(BadCommand::OpenQuote) } else { Ok(()) }
}

/// A variável do config que o Sway trocaria no comando: o `$$nome` vira `$nome` ao ler, e ao rodar ele troca as
/// variáveis de novo. Basta o começo do nome: `$term` também está em `$terminal`.
pub fn config_variable(directives: &[Directive], command: &str) -> Option<String> {
    let names = directives.iter().filter_map(|d| match d.words.as_slice() {
        [set, name, ..] if set.eq_ignore_ascii_case("set") && name.len() > 1 && name.starts_with('$') => Some(name),
        _ => None,
    });
    names.max_by_key(|name| (command.contains(name.as_str()), name.len())).filter(|name| command.contains(name.as_str())).cloned()
}

/// O comando de um `.desktop` (a chave `Exec`), sem os campos `%u`, `%F`…
pub fn app_command(exec: &str) -> Option<String> {
    let words = exec.split(' ').filter(|word| {
        let field = word.trim_matches('"').strip_prefix('%');
        !word.is_empty() && !field.is_some_and(|f| f.len() == 1 && f != "%")
    });
    let command = words.collect::<Vec<_>>().join(" ").replace("%%", "%");
    check_command(&command).is_ok().then_some(command)
}

/// A linha do arquivo. A combinação e o comando já foram conferidos.
pub fn line(combo: &Combo, command: &str) -> String {
    // O `\$` já chega inteiro ao shell; um `$` sozinho precisa do segundo
    let mut text = String::new();
    let mut escaped = false;
    for c in command.chars() {
        if c == '$' && !escaped {
            text.push('$');
        }
        escaped = c == '\\' && !escaped;
        text.push(c);
    }
    format!("bindsym --no-warn {combo} exec {text}")
}

/// Lê de volta uma linha que o app gravou.
pub fn parse_line(line: &str) -> Option<(Combo, String)> {
    let (combo, text) = line.strip_prefix("bindsym --no-warn ")?.split_once(" exec ")?;
    let combo = Combo::parse(combo).filter(Combo::usable)?;
    let command = text.trim().replace("$$", "$");
    check_command(&command).ok()?;
    Some((combo, command))
}

/// A combinação de um `bindsym` ou `unbindsym`, se ele fica ao lado do nosso em vez de ser trocado por ele, e o resto da
/// diretiva. As opções que não mudam qual atalho é (o `binding_key_compare` do Sway) são só estas duas.
fn binding(words: &[String]) -> Option<(Combo, bool, &[String])> {
    let options = words.iter().skip(1).take_while(|w| w.starts_with("--")).count();
    let combo = Combo::parse(words.get(1 + options)?)?;
    let apart = words[1..=options].iter().any(|w| !["--no-warn", "--no-repeat"].contains(&w.as_str()));
    Some((combo, apart, &words[2 + options..]))
}

/// Quem mais usa a combinação, no modo normal. Dos que valem sobre o nosso, o último; senão, o último de todos.
pub fn used_by(directives: &[Directive], ours: &Path, combo: &Combo) -> Option<Used> {
    let ours = Ours::new(ours);
    let mut after = false;
    let mut found: Vec<Used> = Vec::new();
    for d in directives {
        if ours.is(&d.file) || includes(d).is_some_and(|p| ours.is_included_as(p)) {
            after = true;
            continue;
        }
        let Some(name) = d.words.first() else { continue };
        let unbind = name.eq_ignore_ascii_case("unbindsym");
        if !unbind && !name.eq_ignore_ascii_case("bindsym") {
            continue;
        }
        let Some((_, apart, command)) = binding(&d.words).filter(|(c, ..)| c == combo) else { continue };
        if unbind {
            found.clear();
        } else {
            found.push(Used { command: command.join(" "), file: d.file.clone(), line: d.line, wins: after || apart });
        }
    }
    found.iter().rev().find(|u| u.wins).or(found.last()).cloned()
}

pub fn add(combo: &Combo, command: &str) -> Apply {
    if command.contains(['"', '\'', '\\']) {
        return Apply { commands: vec![], reload: true };
    }
    Apply { commands: vec![line(combo, command)], reload: false }
}

/// Com outro atalho na mesma combinação (`shared`), só recarregando: tirar o nosso não devolve o que ele cobria, e o
/// `unbindsym` tiraria um lido depois. Um com aspas pode nem estar no Sway ainda.
pub fn remove(combo: &Combo, command: &str, shared: bool) -> Apply {
    if shared || add(combo, command).reload {
        return Apply { commands: vec![], reload: true };
    }
    Apply { commands: vec![format!("unbindsym {combo}")], reload: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{Tweaks, HEADER};

    fn combo(text: &str) -> Combo {
        Combo::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    fn at(file: &str, line: usize, text: &str) -> Directive {
        Directive { file: PathBuf::from(file), line, words: text.split_whitespace().map(String::from).collect() }
    }

    #[test]
    fn a_combination_has_one_written_form() {
        for text in ["Mod4+Shift+x", "shift+Super+x", "SUPER+Shift+x"] {
            assert_eq!(combo(text).to_string(), "Mod4+Shift+x", "{text}");
        }
        assert_eq!(combo("Alt+Control+Delete").to_string(), "Ctrl+Mod1+Delete");
        assert_eq!(combo("XF86AudioPlay").to_string(), "XF86AudioPlay");
        // Os nomes das teclas não distinguem maiúsculas no Sway
        assert_eq!(combo("Mod4+return"), combo("Mod4+Return"));
        assert_eq!(combo("Mod4+X"), combo("Mod4+x"));
        for bad in ["", "Mod4", "Mod4+", "Mod4+a+b", "Mod3+x", "Group1+x", "$mod+x", "Mod4+x;", "Mod4+a b", "Mod4+é"] {
            assert_eq!(Combo::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_key_that_types_needs_a_modifier() {
        for ok in ["Mod4+x", "Ctrl+Shift+x", "Mod1+Tab", "F5", "Shift+F5", "Print", "XF86Calculator"] {
            assert!(combo(ok).usable(), "{ok}");
        }
        for bad in ["x", "Shift+x", "Return", "space", "Shift+Tab", "Fa"] {
            assert!(!combo(bad).usable(), "{bad}");
        }
    }

    #[test]
    fn only_commands_sway_runs_whole_are_accepted() {
        for ok in ["foot", "foot -e htop", "sh -c 'a; b, c'", "grim -g \"$(slurp)\" $HOME/x.png", "a && b | c", r"echo \; x", "x '{'", "it\\'s"] {
            assert_eq!(check_command(ok), Ok(()), "{ok}");
        }
        for (bad, why) in [
            ("", BadCommand::Empty), ("  ", BadCommand::Empty), ("a; b", BadCommand::Separator), ("a, b", BadCommand::Separator),
            ("sh -c 'a", BadCommand::OpenQuote), ("a \"b", BadCommand::OpenQuote), ("a\nexec b", BadCommand::Unsupported),
            ("a\tb", BadCommand::Unsupported), ("a \\", BadCommand::Unsupported), ("a {", BadCommand::Unsupported),
            ("kill $$", BadCommand::Unsupported),
        ] {
            assert_eq!(check_command(bad), Err(why), "{bad:?}");
        }
    }

    #[test]
    fn a_shortcut_is_written_and_read_back() {
        assert_eq!(line(&combo("Mod4+x"), "foot -e htop"), "bindsym --no-warn Mod4+x exec foot -e htop");
        for command in ["foot", "grim -g \"$(slurp)\" $HOME/x.png", r"echo \$HOME", "sh -c 'a;  b'"] {
            let mut t = Tweaks::default();
            t.add_shortcut(combo("Super+x"), command).unwrap();
            assert_eq!(Tweaks::parse(&t.render()), t, "{command}");
            assert_eq!(t.shortcuts().next(), Some((&combo("Mod4+x"), command)));
        }
        let mut t = Tweaks::default();
        t.add_shortcut(combo("Mod4+x"), "echo $HOME").unwrap();
        assert_eq!(t.render(), format!("{HEADER}bindsym --no-warn Mod4+x exec echo $$HOME\n"));
        assert_eq!(line(&combo("Mod4+x"), r"echo \$HOME"), r"bindsym --no-warn Mod4+x exec echo \$HOME");
        // A mesma combinação de novo troca o comando
        t.add_shortcut(combo("Mod4+X"), "foot").unwrap();
        assert_eq!(t.shortcuts().count(), 1);
        assert!(t.remove_shortcut(&combo("Mod4+x")));
        assert_eq!(t.render(), HEADER);
    }

    #[test]
    fn nothing_else_becomes_a_shortcut() {
        let mut t = Tweaks::default();
        assert!(t.add_shortcut(combo("Mod4+x"), "a; exec b").is_err());
        assert!(t.add_shortcut(combo("x"), "foot").is_err());
        for line in ["bindsym Mod4+x exec foot", "bindsym --no-warn Mod4+x kill", "bindsym --no-warn Mod4+x exec a; kill", "bindsym --no-warn x exec foot", "bindsym --no-warn Mod4+x"] {
            assert_eq!(parse_line(line), None, "{line}");
        }
        assert_eq!(t, Tweaks::default());
    }

    #[test]
    fn a_combination_in_use_says_by_whom_and_who_wins() {
        let ours = Path::new("/c/40-sway-tweaks.conf");
        let mut dirs = vec![
            at("/c/config", 1, "bindsym --no-repeat Super+x exec old"),
            at("/c/config", 2, "mode resize bindsym Mod4+y exec no"),
            at("/c/config", 3, "bindsym Mod4+z exec foot --title a"),
            at("/c/config", 4, "include /c/40-sway-tweaks.conf"),
            at("/c/40-sway-tweaks.conf", 3, "bindsym --no-warn Mod4+x exec mine"),
        ];
        let used = |dirs: &[Directive], c: &str| used_by(dirs, ours, &combo(c));
        let of = |command: &str, line, wins| Some(Used { command: command.into(), file: "/c/config".into(), line, wins });
        assert_eq!(used(&dirs, "Mod4+x"), of("exec old", 1, false));
        assert_eq!(used(&dirs, "Mod4+z"), of("exec foot --title a", 3, false));
        assert_eq!(used(&dirs, "Mod4+y"), None);
        dirs.push(at("/c/config", 5, "bindsym Mod4+x kill"));
        assert_eq!(used(&dirs, "Mod4+x"), of("kill", 5, true));
        // Um unbindsym depois tira os de antes
        dirs.push(at("/c/config", 6, "unbindsym Mod4+z"));
        assert_eq!(used(&dirs, "Mod4+z"), None);
        // O --to-code vale sobre o nosso mesmo lido antes
        dirs.insert(0, at("/c/config", 0, "bindsym --to-code Mod4+w exec code"));
        assert_eq!(used(&dirs, "Mod4+w"), of("exec code", 0, true));
    }

    #[test]
    fn a_shortcut_applies_at_once_unless_it_has_quotes() {
        let now = |c: &str| Apply { commands: vec![c.into()], reload: false };
        let reload = Apply { commands: vec![], reload: true };
        assert_eq!(add(&combo("Mod4+x"), "echo $HOME"), now("bindsym --no-warn Mod4+x exec echo $$HOME"));
        assert_eq!(add(&combo("Mod4+x"), "sh -c 'a; b'"), reload);
        assert_eq!(add(&combo("Mod4+x"), r"echo \; x"), reload);
        assert_eq!(remove(&combo("Mod4+x"), "foot", false), now("unbindsym Mod4+x"));
        assert_eq!(remove(&combo("Mod4+x"), "foot", true), reload);
        assert_eq!(remove(&combo("Mod4+x"), "sh -c 'a'", false), reload);
    }

    #[test]
    fn an_app_runs_without_the_field_codes() {
        assert_eq!(app_command("firefox %u").as_deref(), Some("firefox"));
        assert_eq!(app_command("env A=1 app --open \"%F\" --x").as_deref(), Some("env A=1 app --open --x"));
        assert_eq!(app_command("\"/opt/My App/run\" %U").as_deref(), Some("\"/opt/My App/run\""));
        assert_eq!(app_command("a --p=50%%").as_deref(), Some("a --p=50%"));
        assert_eq!(app_command("%u"), None);
        assert_eq!(app_command("a; b"), None);
    }

    #[test]
    fn a_variable_of_the_config_in_a_command_is_found() {
        let d = |text: &str| Directive { file: "/c".into(), line: 1, words: text.split(' ').map(String::from).collect() };
        let read = [d("set $term foot"), d("set $mod Mod4"), d("bindsym Mod4+x exec foot")];
        assert_eq!(config_variable(&read, "sh -c 'term=x; echo $term'").as_deref(), Some("$term"));
        assert_eq!(config_variable(&read, "echo $terminal").as_deref(), Some("$term"));
        for free in ["echo $HOME", "echo term", "echo ${term}", "foot"] {
            assert_eq!(config_variable(&read, free), None, "{free}");
        }
    }

    #[test]
    fn a_binding_ours_would_not_replace_is_refused() {
        // Com estas opções o Sway guarda as duas, e a tecla rodaria os dois comandos ou o de lá
        let combo = Combo::parse("Mod4+x").unwrap();
        for (option, wins) in [("--release", true), ("--locked", true), ("--inhibited", true), ("--input-device=1:2:k", true), ("--no-repeat", false), ("--no-warn", false)] {
            let d = Directive { file: "/c".into(), line: 1, words: ["bindsym", option, "Mod4+x", "exec", "foot"].map(String::from).to_vec() };
            assert_eq!(used_by(&[d], Path::new("/ours"), &combo).unwrap().wins, wins, "{option}");
        }
    }
}
