//! O leitor do config do Sway: includes, globs, `~`, variáveis `$` e a ordem de leitura.
//!
//! O que o leitor devolve, uma [`Directive`] por comando, na ordem em que o Sway os lê:
//! - comentários (`#` no começo da linha) e linhas em branco ficam de fora; uma linha que termina em `\` junta-se à
//!   seguinte, e a diretiva leva o número da primeira;
//! - as variáveis `set $nome valor` já estão trocadas, as mais longas primeiro, como o Sway faz;
//! - as palavras separam-se por espaço. Aspas agrupam e saem (`"a b"` vira `a b`); um `[critério]` é uma palavra só,
//!   com as aspas de dentro (`[app_id="x y"]`); `,` e `;` fora de aspas e colchetes são palavras à parte, para
//!   `floating enable, move scratchpad` não grudar a vírgula em `enable`;
//! - o conteúdo de um bloco (`input * { ... }`) leva as palavras do cabeçalho na frente, como o Sway o entende;
//! - o começo de um bloco `bar` dá também uma diretiva, com o `{` no fim, para o [`crate::bar`] contar as barras;
//! - cada arquivo que um `include` encontra dá uma diretiva `include <caminho>` (o arquivo é o que tem o `include`),
//!   para o [`conflicts`] achar a posição de um arquivo que não tem nenhuma diretiva. Um include sem arquivo é
//!   ignorado, como no Sway.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::model::Key;

/// Uma diretiva como o Sway a lê: o arquivo, a linha (1 em diante) e as palavras, já sem comentário e com
/// as variáveis trocadas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Directive {
    pub file: PathBuf,
    pub line: usize,
    pub words: Vec<String>,
}

/// Um ajuste definido depois do nosso arquivo, que por isso vale mais que ele.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub key: Key,
    pub file: PathBuf,
    pub line: usize,
}

/// O ambiente que o leitor consulta (`~` e as variáveis de ambiente de um `include`), à parte para os testes.
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub home: PathBuf,
    pub vars: HashMap<String, String>,
}

impl Env {
    pub fn from_process() -> Env {
        Env { home: std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default(), vars: std::env::vars().collect() }
    }
}

/// Todas as diretivas do config `main`, na ordem de leitura, seguindo os `include`.
pub fn read(main: &Path) -> std::io::Result<Vec<Directive>> {
    read_with(main, &Env::from_process())
}

/// O mesmo, com o ambiente dado.
pub fn read_with(main: &Path, env: &Env) -> std::io::Result<Vec<Directive>> {
    let bytes = std::fs::read(main)?;
    let mut reader = Reader { env, vars: Vec::new(), out: Vec::new(), seen: HashSet::from([canonical(main)]) };
    reader.file(main, &String::from_utf8_lossy(&bytes));
    Ok(reader.out)
}

struct Reader<'a> {
    env: &'a Env,
    /// As variáveis `set`, na ordem em que foram definidas.
    vars: Vec<(String, String)>,
    out: Vec<Directive>,
    /// Os arquivos já lidos (canônicos): o Sway lê cada um uma vez só por config, o que também corta os ciclos.
    seen: HashSet<PathBuf>,
}

impl Reader<'_> {
    fn file(&mut self, path: &Path, text: &str) {
        let mut blocks: Vec<Vec<String>> = Vec::new();
        for (line, raw) in logical_lines(text) {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if trimmed == "}" {
                blocks.pop();
                continue;
            }
            let prefix: Vec<String> = blocks.iter().flatten().cloned().collect();
            // `set $nome valor`: o nome fica como está, só o valor troca as variáveis de antes
            let mut words = if prefix.is_empty() && is_command(trimmed, "set") {
                let rest = trimmed[3..].trim_start();
                let name_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                let value = self.replace_vars(rest[name_end..].trim());
                let words = split_words(&format!("set {} {value}", &rest[..name_end]));
                if let Some(name) = words.get(1) {
                    self.define(name, &value);
                }
                words
            } else {
                split_words(&self.replace_vars(trimmed))
            };
            if words.last().map(String::as_str) == Some("{") {
                // Sem o começo do bloco, duas barras sem id seriam uma só nas diretivas
                if prefix.is_empty() && words.first().is_some_and(|w| w.eq_ignore_ascii_case("bar")) {
                    self.out.push(Directive { file: path.to_path_buf(), line, words: words.clone() });
                }
                words.pop();
                blocks.push(words);
                continue;
            }
            if !prefix.is_empty() {
                words.splice(0..0, prefix);
            }
            if words.len() == 2 && words[0].eq_ignore_ascii_case("include") && blocks.is_empty() {
                self.include(path, line, &words[1]);
                continue;
            }
            self.out.push(Directive { file: path.to_path_buf(), line, words });
        }
    }

    fn define(&mut self, name: &str, value: &str) {
        self.vars.retain(|(n, _)| n != name);
        self.vars.push((name.to_string(), value.to_string()));
    }

    /// As variáveis definidas até aqui, as de nome mais longo primeiro (`$gap` antes de `$g`).
    fn replace_vars(&self, text: &str) -> String {
        let mut vars: Vec<&(String, String)> = self.vars.iter().collect();
        vars.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        let mut text = text.to_string();
        for (name, value) in vars {
            text = text.replace(name.as_str(), value);
        }
        text
    }

    fn include(&mut self, from: &Path, line: usize, target: &str) {
        let expanded = expand(target, self.env);
        let path = if Path::new(&expanded).is_absolute() {
            PathBuf::from(&expanded)
        } else {
            from.parent().unwrap_or(Path::new(".")).join(&expanded)
        };
        for found in glob(&path) {
            let canon = canonical(&found);
            if self.seen.contains(&canon) {
                continue;
            }
            let Ok(bytes) = std::fs::read(&found) else { continue };
            self.seen.insert(canon);
            self.out.push(Directive {
                file: from.to_path_buf(),
                line,
                words: vec!["include".to_string(), found.display().to_string()],
            });
            self.file(&found, &String::from_utf8_lossy(&bytes));
        }
    }
}

/// Se a linha é o comando `name` (os nomes de comando não diferenciam maiúsculas no Sway).
fn is_command(line: &str, name: &str) -> bool {
    line.get(..name.len()).is_some_and(|head| head.eq_ignore_ascii_case(name))
        && line[name.len()..].starts_with(char::is_whitespace)
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// As linhas do arquivo, com a barra invertida no fim juntando a seguinte; o número é o da primeira.
fn logical_lines(text: &str) -> Vec<(usize, String)> {
    let mut lines: Vec<(usize, String)> = Vec::new();
    let mut pending: Option<(usize, String)> = None;
    for (index, raw) in text.lines().enumerate() {
        // Um `{` sozinho na linha pertence à linha de antes, como no Sway (`input *` e `{`)
        if raw.trim() == "{" && pending.is_none() {
            let last = lines.iter_mut().rev().find(|(_, text)| !text.trim().is_empty() && !text.trim_start().starts_with('#'));
            if let Some((_, last)) = last {
                last.push_str(" {");
                continue;
            }
        }
        let (start, mut joined) = pending.take().unwrap_or((index + 1, String::new()));
        match raw.strip_suffix('\\') {
            Some(head) => {
                joined.push_str(head);
                pending = Some((start, joined));
            }
            None => {
                joined.push_str(raw);
                lines.push((start, joined));
            }
        }
    }
    if let Some(last) = pending {
        lines.push(last);
    }
    lines
}

/// As palavras de uma linha: espaço separa, aspas agrupam e saem, `[critério]` fica inteiro e `,` e `;` são palavras.
fn split_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let (mut word, mut started) = (String::new(), false);
    let (mut quote, mut in_bracket, mut bracket_quote) = (None::<char>, false, None::<char>);
    for c in line.chars() {
        if in_bracket {
            word.push(c);
            match (bracket_quote, c) {
                (Some(q), c) if c == q => bracket_quote = None,
                (None, '"' | '\'') => bracket_quote = Some(c),
                (None, ']') => in_bracket = false,
                _ => {}
            }
            continue;
        }
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else {
                word.push(c);
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                started = true;
            }
            '[' if !started && word.is_empty() => {
                in_bracket = true;
                started = true;
                word.push(c);
            }
            c if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            ',' | ';' => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
                words.push(c.to_string());
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// O `~` e as variáveis de ambiente (`$NOME`, `${NOME}`) de um caminho de include; uma que não existe some.
fn expand(path: &str, env: &Env) -> String {
    let mut text = path.to_string();
    if text == "~" || text.starts_with("~/") {
        text = format!("{}{}", env.home.display(), &text[1..]);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' && i + 1 < chars.len() {
            let braced = chars[i + 1] == '{';
            let start = i + 1 + usize::from(braced);
            let mut end = start;
            while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
                end += 1;
            }
            if end > start {
                let name: String = chars[start..end].iter().collect();
                out.push_str(env.vars.get(&name).map(String::as_str).unwrap_or(""));
                i = if braced && end < chars.len() && chars[end] == '}' { end + 1 } else { end };
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Os arquivos que o padrão acha, em ordem alfabética (`*`, `?` e `[a-z]` em qualquer parte do caminho).
fn glob(pattern: &Path) -> Vec<PathBuf> {
    use std::path::Component;
    let mut candidates = vec![PathBuf::new()];
    for component in pattern.components() {
        let name = match component {
            Component::Normal(name) => name.to_string_lossy().into_owned(),
            other => {
                for candidate in &mut candidates {
                    candidate.push(other.as_os_str());
                }
                continue;
            }
        };
        let magic = name.contains(['*', '?', '[']);
        let mut next = Vec::new();
        for candidate in &candidates {
            if !magic {
                next.push(candidate.join(&name));
                continue;
            }
            let dir = if candidate.as_os_str().is_empty() { Path::new(".") } else { candidate.as_path() };
            let Ok(entries) = std::fs::read_dir(dir) else { continue };
            let mut names: Vec<String> = entries
                .filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| (!n.starts_with('.') || name.starts_with('.')) && matches(&name.chars().collect::<Vec<_>>(), &n.chars().collect::<Vec<_>>()))
                .collect();
            names.sort();
            next.extend(names.into_iter().map(|n| candidate.join(n)));
        }
        candidates = next;
    }
    candidates.into_iter().filter(|p| p.is_file()).collect()
}

/// Um nome contra um padrão com `*`, `?` e `[abc]`/`[a-z]`/`[!a]`.
fn matches(pattern: &[char], name: &[char]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some(('*', rest)) => (0..=name.len()).any(|skip| matches(rest, &name[skip..])),
        Some(('?', rest)) => name.split_first().is_some_and(|(_, tail)| matches(rest, tail)),
        Some(('[', rest)) => {
            let Some(close) = rest.iter().skip(1).position(|&c| c == ']').map(|p| p + 1) else {
                return name.first() == Some(&'[') && matches(rest, &name[1..]);
            };
            let Some((&c, tail)) = name.split_first() else { return false };
            let mut set = &rest[..close];
            let negated = matches!(set.first(), Some('!' | '^'));
            if negated {
                set = &set[1..];
            }
            let mut hit = false;
            let mut i = 0;
            while i < set.len() {
                if i + 2 < set.len() && set[i + 1] == '-' {
                    hit |= (set[i]..=set[i + 2]).contains(&c);
                    i += 3;
                } else {
                    hit |= set[i] == c;
                    i += 1;
                }
            }
            hit != negated && matches(&rest[close + 1..], tail)
        }
        Some((&c, rest)) => name.first() == Some(&c) && matches(rest, &name[1..]),
    }
}

pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    a == b || canonical(a) == canonical(b)
}

/// A posição do arquivo do app: o include que o achou, ou a primeira diretiva dele. Sem ela, ele não é lido.
pub(crate) fn our_position(directives: &[Directive], ours: &Path) -> Option<usize> {
    directives.iter().position(|d| {
        same_file(&d.file, ours) || (d.words.len() == 2 && d.words[0] == "include" && same_file(Path::new(&d.words[1]), ours))
    })
}

/// Os ajustes que uma diretiva lida depois de `ours` redefine (usa `model::key_of`).
pub fn conflicts(directives: &[Directive], ours: &Path) -> Vec<Conflict> {
    use crate::model::{keys_of, opacity_rule, rule_app, Windows};
    // Todas as do XWayland: não é o valor de todas as janelas, mas vence o nosso nelas
    let xwayland = |words: &[String]| opacity_rule(words).is_some_and(|rule| rule.windows == Windows::XWayland);
    conflicts_with(directives, ours, |words| if xwayland(words) { vec![Key::WindowOpacity] } else { keys_of(words) }, rule_app)
}

/// O [`conflicts`] com a função que diz a que ajuste uma diretiva pertence.
pub fn conflicts_with<K: IntoIterator<Item = Key>>(
    directives: &[Directive],
    ours: &Path,
    keys_of: impl Fn(&[String]) -> K,
    app_id_of: impl Fn(&[String]) -> Option<String>,
) -> Vec<Conflict> {
    let same = |a: &Path| same_file(a, ours);
    let Some(position) = our_position(directives, ours) else { return Vec::new() };
    // Uma regra de um app (flutuar, opaco) só entra em conflito com outra do mesmo app: as de outros apps se
    // somam à nossa
    let per_app = |key: Key| matches!(key, Key::FloatRule | Key::OpaqueRule);
    let our_apps: HashSet<(Key, String)> = directives
        .iter()
        .filter(|d| same(&d.file))
        .flat_map(|d| keys_of(&d.words).into_iter().map(move |key| (d, key)))
        .filter_map(|(d, key)| Some((Some(key).filter(|k| per_app(*k))?, app_id_of(&d.words)?)))
        .collect();
    directives[position..]
        .iter()
        .filter(|d| !same(&d.file))
        .flat_map(|d| keys_of(&d.words).into_iter().map(move |key| (d, key)))
        .flat_map(|(d, key)| {
            let counts = !per_app(key) || app_id_of(&d.words).is_some_and(|app| our_apps.contains(&(key, app)));
            // A opacidade de todas as janelas, lida depois, também vence a dos nossos apps opacos
            let opaque = key == Key::WindowOpacity && our_apps.iter().any(|(k, _)| *k == Key::OpaqueRule);
            let conflict = |key| Conflict { key, file: d.file.clone(), line: d.line };
            counts.then(|| conflict(key)).into_iter().chain(opaque.then(|| conflict(Key::OpaqueRule))).collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ClientClass;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    /// Uma pasta só do teste, em /tmp, apagada no fim.
    struct Tmp(PathBuf);
    impl Tmp {
        fn new() -> Tmp {
            let dir = std::env::temp_dir().join(format!("sway-tweaks-reader-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::SeqCst)));
            fs::create_dir_all(&dir).unwrap();
            Tmp(dir)
        }
        fn write(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }
        fn env(&self) -> Env {
            Env { home: self.0.join("home"), vars: HashMap::from([("MYDIR".to_string(), self.0.join("env").display().to_string())]) }
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn words(d: &Directive) -> Vec<&str> {
        d.words.iter().map(String::as_str).collect()
    }

    fn all(main: &Path, env: &Env) -> Vec<(String, usize, Vec<String>)> {
        read_with(main, env)
            .unwrap()
            .into_iter()
            .map(|d| (d.file.file_name().unwrap().to_string_lossy().into_owned(), d.line, d.words))
            .collect()
    }

    #[test]
    fn comments_blanks_indentation_and_continuations() {
        let tmp = Tmp::new();
        let main = tmp.write("config", "# um comentário\n\n   gaps inner 5\n\tgaps outer \\\n 7\n  # outro\nfocus_follows_mouse no\n");
        let out = read_with(&main, &tmp.env()).unwrap();
        assert_eq!(out.len(), 3);
        assert_eq!((out[0].line, words(&out[0])), (3, vec!["gaps", "inner", "5"]));
        // A continuação junta as linhas e leva o número da primeira
        assert_eq!((out[1].line, words(&out[1])), (4, vec!["gaps", "outer", "7"]));
        assert_eq!((out[2].line, words(&out[2])), (7, vec!["focus_follows_mouse", "no"]));
        assert_eq!(out[0].file, main);
    }

    #[test]
    fn a_hash_inside_a_line_is_not_a_comment() {
        let tmp = Tmp::new();
        let main = tmp.write("config", "client.focused #5ebac2 #199ca8 #ffffff #29d0df #199ca8\n");
        let out = read_with(&main, &tmp.env()).unwrap();
        assert_eq!(words(&out[0]), vec!["client.focused", "#5ebac2", "#199ca8", "#ffffff", "#29d0df", "#199ca8"]);
    }

    #[test]
    fn variables_are_replaced_longest_first_and_only_after_their_set() {
        let tmp = Tmp::new();
        let main = tmp.write(
            "config",
            "gaps inner $g\nset $g 4\nset $gap 9\ngaps inner $g\ngaps outer $gap\nset $g2 $g\nfloating_modifier $g2\nset $g 8\ngaps inner $g\n",
        );
        let out = all(&main, &tmp.env());
        let line = |n: usize| out.iter().find(|(_, l, _)| *l == n).unwrap().2.clone();
        assert_eq!(line(1), ["gaps", "inner", "$g"]); // ainda sem o set
        assert_eq!(line(4), ["gaps", "inner", "4"]);
        assert_eq!(line(5), ["gaps", "outer", "9"]); // $gap não vira "4ap"
        assert_eq!(line(7), ["floating_modifier", "4"]); // o valor de um set também troca
        assert_eq!(line(9), ["gaps", "inner", "8"]); // o set de novo vale
    }

    #[test]
    fn quotes_brackets_and_chains() {
        let tmp = Tmp::new();
        let main = tmp.write(
            "config",
            "for_window [app_id=\"^(a|b c)$\" title=\"x y\"] floating enable, move scratchpad\nexec \"my prog\" --flag 'a b'\nbindsym $mod+q kill; nop\n",
        );
        let out = read_with(&main, &tmp.env()).unwrap();
        assert_eq!(
            words(&out[0]),
            vec!["for_window", "[app_id=\"^(a|b c)$\" title=\"x y\"]", "floating", "enable", ",", "move", "scratchpad"]
        );
        assert_eq!(words(&out[1]), vec!["exec", "my prog", "--flag", "a b"]);
        assert_eq!(words(&out[2]), vec!["bindsym", "$mod+q", "kill", ";", "nop"]);
    }

    #[test]
    fn a_block_puts_its_header_in_front_of_its_lines() {
        let tmp = Tmp::new();
        let main = tmp.write("config", "input type:touchpad {\n    tap enabled\n    # x\n    dwt enabled\n}\ngaps inner 3\n");
        let out = all(&main, &tmp.env());
        assert_eq!(out[0].2, ["input", "type:touchpad", "tap", "enabled"]);
        assert_eq!(out[0].1, 2);
        assert_eq!(out[1].2, ["input", "type:touchpad", "dwt", "enabled"]);
        assert_eq!(out[2].2, ["gaps", "inner", "3"]);
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn includes_follow_relative_absolute_home_and_env_paths_in_order() {
        let tmp = Tmp::new();
        tmp.write("a.conf", "gaps inner 1\n");
        let abs = tmp.write("abs.conf", "gaps inner 2\n");
        tmp.write("home/h.conf", "gaps inner 3\n");
        tmp.write("env/e.conf", "gaps inner 4\n");
        tmp.write("sub/rel.conf", "include ../a.conf\ngaps outer 9\n"); // o a.conf já foi lido: o Sway não o lê de novo
        let main = tmp.write(
            "config",
            &format!("include a.conf\ninclude {}\ninclude ~/h.conf\ninclude $MYDIR/e.conf\ninclude sub/rel.conf\ngaps outer 5\n", abs.display()),
        );
        let out = all(&main, &tmp.env());
        let seen: Vec<String> = out.iter().filter(|(_, _, w)| w[0] == "gaps").map(|(f, _, w)| format!("{f}:{}:{}", w[1], w[2])).collect();
        assert_eq!(
            seen,
            ["a.conf:inner:1", "abs.conf:inner:2", "h.conf:inner:3", "e.conf:inner:4", "rel.conf:outer:9", "config:outer:5"]
        );
    }

    #[test]
    fn an_include_directive_names_each_file_found() {
        let tmp = Tmp::new();
        let empty = tmp.write("conf.d/40-ours.conf", "# só o cabeçalho\n");
        let main = tmp.write("config", "include conf.d/*\ninclude missing.conf\n");
        let out = read_with(&main, &tmp.env()).unwrap();
        assert_eq!(out.len(), 1); // o arquivo sem diretivas e o include sem arquivo
        assert_eq!((out[0].file.clone(), out[0].line, out[0].words.clone()), (main, 1, vec!["include".to_string(), empty.display().to_string()]));
    }

    #[test]
    fn globs_are_sorted_and_match_like_the_shell() {
        let tmp = Tmp::new();
        tmp.write("d/20-b.conf", "gaps inner 2\n");
        tmp.write("d/10-a.conf", "gaps inner 1\n");
        tmp.write("d/99-local.conf", "gaps inner 9\n");
        tmp.write("d/readme.txt", "gaps inner 0\n");
        tmp.write("d/5x.conf", "gaps inner 5\n");
        let main = tmp.write("config", "include d/[0-9]?-*.conf\n");
        let out = all(&main, &tmp.env());
        let order: Vec<&str> = out.iter().filter(|(_, _, w)| w[0] == "gaps").map(|(_, _, w)| w[2].as_str()).collect();
        assert_eq!(order, ["1", "2", "9"]); // 5x.conf e readme.txt não casam
    }

    #[test]
    fn an_include_cycle_stops() {
        let tmp = Tmp::new();
        tmp.write("b.conf", "gaps inner 2\ninclude config\n");
        let main = tmp.write("config", "gaps inner 1\ninclude b.conf\n");
        let out = read_with(&main, &tmp.env()).unwrap();
        assert!(out.len() < 20, "{} diretivas", out.len());
        assert_eq!(out.iter().filter(|d| d.words == ["gaps", "inner", "1"]).count(), 1);
    }

    #[test]
    fn a_missing_main_is_an_error_but_an_unreadable_include_is_not() {
        let tmp = Tmp::new();
        assert!(read_with(&tmp.0.join("nope"), &tmp.env()).is_err());
        let main = tmp.write("config", "include /nonexistent/dir/*\ninclude /proc/1/mem-none\ngaps inner 1\n");
        assert_eq!(read_with(&main, &tmp.env()).unwrap().len(), 1);
    }

    /// Um key_of de mentira: o primeiro token diz a chave, como o `gaps inner`/`focus_follows_mouse` do modelo.
    fn fake_key(words: &[String]) -> Option<Key> {
        match words.first().map(String::as_str) {
            Some("gaps") => Some(Key::GapsInner),
            Some("focus_follows_mouse") => Some(Key::FocusFollowsMouse),
            Some("client.focused") => Some(Key::ClientColor(ClientClass::Focused)),
            Some("for_window") => Some(Key::FloatRule),
            _ => None,
        }
    }

    /// O app_id de uma regra `for_window [app_id="x"] ...`.
    fn fake_app_id(words: &[String]) -> Option<String> {
        let criteria = words.get(1)?;
        Some(criteria.strip_prefix("[app_id=\"")?.strip_suffix("\"]")?.to_string())
    }

    #[test]
    fn conflicts_are_what_is_read_after_our_file() {
        let tmp = Tmp::new();
        let ours = tmp.write("conf.d/40-ours.conf", "gaps inner 1\n");
        let late = tmp.write("conf.d/99-local.conf", "# x\nfocus_follows_mouse no\nexec foo\n");
        tmp.write("conf.d/00-accent.conf", "client.focused #1 #2 #3 #4 #5\n");
        let main = tmp.write("config", "gaps inner 5\ninclude conf.d/*\ngaps inner 9\n");
        let dirs = read_with(&main, &tmp.env()).unwrap();
        let found = conflicts_with(&dirs, &ours, fake_key, fake_app_id);
        assert_eq!(
            found,
            vec![
                Conflict { key: Key::FocusFollowsMouse, file: late, line: 2 },
                Conflict { key: Key::GapsInner, file: main, line: 3 },
            ]
        );
    }

    #[test]
    fn a_file_without_directives_still_has_a_position() {
        let tmp = Tmp::new();
        let ours = tmp.write("conf.d/40-ours.conf", "# só o cabeçalho\n");
        let late = tmp.write("conf.d/99-local.conf", "gaps inner 12\n");
        tmp.write("conf.d/10-before.conf", "gaps inner 1\n");
        let main = tmp.write("config", "include conf.d/*\n");
        let dirs = read_with(&main, &tmp.env()).unwrap();
        assert_eq!(conflicts_with(&dirs, &ours, fake_key, fake_app_id), vec![Conflict { key: Key::GapsInner, file: late, line: 1 }]);
    }

    #[test]
    fn a_float_rule_conflicts_only_for_an_app_id_we_also_set() {
        let tmp = Tmp::new();
        let ours = tmp.write("conf.d/40-ours.conf", "for_window [app_id=\"a\"] floating enable\n");
        let main = tmp.write(
            "config",
            "include conf.d/*\nfor_window [app_id=\"b\"] floating enable\nfor_window [app_id=\"a\"] floating enable\n",
        );
        let dirs = read_with(&main, &tmp.env()).unwrap();
        assert_eq!(conflicts_with(&dirs, &ours, fake_key, fake_app_id), vec![Conflict { key: Key::FloatRule, file: main, line: 3 }]);
    }

    #[test]
    fn a_name_with_multibyte_characters_does_not_panic() {
        let tmp = Tmp::new();
        let main = tmp.write("config", "set \"$é\" x\nset $ü ä\ngaps inner $ü\n");
        let out = all(&main, &tmp.env());
        assert_eq!(out.len(), 3);
        assert_eq!(out[2].2, ["gaps", "inner", "ä"]);
    }

    #[test]
    fn command_names_are_case_insensitive() {
        let tmp = Tmp::new();
        tmp.write("a.conf", "gaps inner 1\n");
        let main = tmp.write("config", "SET $g 4\nInclude a.conf\ngaps outer $g\n");
        let out = all(&main, &tmp.env());
        assert_eq!(out.iter().filter(|(f, _, _)| f == "a.conf").count(), 1);
        assert_eq!(out.last().unwrap().2, ["gaps", "outer", "4"]);
    }

    #[test]
    fn a_file_is_read_once_per_config_like_sway() {
        let tmp = Tmp::new();
        tmp.write("conf.d/10-a.conf", "gaps inner 1\n");
        tmp.write("conf.d/20-b.conf", "gaps inner 2\n");
        let main = tmp.write("config", "include conf.d/*\ninclude conf.d/10-a.conf\ninclude conf.d/../conf.d/20-b.conf\ngaps inner 3\n");
        let out = all(&main, &tmp.env());
        let gaps: Vec<&str> = out.iter().filter(|(_, _, w)| w[0] == "gaps").map(|(_, _, w)| w[2].as_str()).collect();
        assert_eq!(gaps, ["1", "2", "3"]);
        assert_eq!(out.iter().filter(|(_, _, w)| w[0] == "include").count(), 2);
    }

    #[test]
    fn an_opening_brace_on_its_own_line_joins_the_line_before() {
        let tmp = Tmp::new();
        let main = tmp.write("config", "input *\n{\n    xkb_layout br\n}\ninput type:touchpad\n  {\n tap enabled\n}\n");
        let out = all(&main, &tmp.env());
        assert_eq!(out[0].2, ["input", "*", "xkb_layout", "br"]);
        assert_eq!(out[1].2, ["input", "type:touchpad", "tap", "enabled"]);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn an_opening_brace_after_a_comment_or_blank_line_still_joins_the_directive() {
        let tmp = Tmp::new();
        let main = tmp.write("config", "input *\n# nota\n\n{\n xkb_layout br\n}\n");
        assert_eq!(all(&main, &tmp.env())[0].2, ["input", "*", "xkb_layout", "br"]);
    }

    #[test]
    fn a_later_opacity_conflicts_for_every_window_or_for_our_app() {
        let tmp = Tmp::new();
        let ours = tmp.write("conf.d/40-ours.conf", "for_window [app_id=\".*\"] opacity 0.90\nfor_window [app_id=\"^mpv$\"] opacity 1.00\n");
        let main = tmp.write(
            "config",
            "include conf.d/*\nfor_window [app_id=\"kitty\"] opacity 0.8\nfor_window [app_id=\"mpv\"] opacity 0.5\nfor_window [app_id=\".*\"] opacity 0.7\nfor_window [class=\".+\"] opacity 0.7\n",
        );
        let found: Vec<_> = conflicts(&read_with(&main, &tmp.env()).unwrap(), &ours).into_iter().map(|c| (c.key, c.line)).collect();
        assert_eq!(found, [(Key::OpaqueRule, 3), (Key::WindowOpacity, 4), (Key::OpaqueRule, 4), (Key::WindowOpacity, 5), (Key::OpaqueRule, 5)]);
    }

    #[test]
    fn a_later_rule_for_our_app_conflicts_however_it_is_written() {
        for (name, by_hand) in [
            ("VirtualBox Manager", r#"class="VirtualBox Manager""#),
            ("VirtualBox Manager", r#"class="^VirtualBox Manager$""#),
            ("org.x.Y", r#"app_id="^org\.x\.Y$""#),
            ("org.x.Y", r#"app_id="^org\\.x\\.Y$""#),
            ("org.x.Y", "app_id=org.x.Y"),
        ] {
            let tmp = Tmp::new();
            let mut tweaks = crate::file::Tweaks::default();
            tweaks.add_opaque_app(name).unwrap();
            let ours = tmp.write("conf.d/40-ours.conf", &tweaks.render());
            let main = tmp.write("config", &format!("include conf.d/*\nfor_window [{by_hand}] opacity 0.8\n"));
            let found: Vec<_> = conflicts(&read_with(&main, &tmp.env()).unwrap(), &ours).into_iter().map(|c| (c.key, c.line)).collect();
            assert_eq!(found, [(Key::OpaqueRule, 2)], "{by_hand}");
        }
    }

    #[test]
    fn a_later_floating_disable_for_our_app_id_is_a_conflict() {
        let tmp = Tmp::new();
        let ours = tmp.write("conf.d/40-ours.conf", "for_window [app_id=\"^a$\"] floating enable\n");
        let main = tmp.write("config", "include conf.d/*\nfor_window [app_id=\"a\"] floating disable\n");
        let dirs = read_with(&main, &tmp.env()).unwrap();
        assert_eq!(conflicts(&dirs, &ours), vec![Conflict { key: Key::FloatRule, file: main, line: 2 }]);
    }

    #[test]
    fn no_conflicts_when_our_file_is_not_read() {
        let tmp = Tmp::new();
        let main = tmp.write("config", "gaps inner 5\n");
        let dirs = read_with(&main, &tmp.env()).unwrap();
        assert_eq!(conflicts_with(&dirs, &tmp.0.join("conf.d/40-ours.conf"), fake_key, fake_app_id), vec![]);
    }
}
