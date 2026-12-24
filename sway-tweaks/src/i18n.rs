//! As traduções: o `sway-tweaks.mo` da língua da sessão, lido pelo crate `gettext` (sem a libc).

use std::cell::RefCell;

pub const DOMAIN: &str = "sway-tweaks";

thread_local! {
    static CATALOG: RefCell<Option<gettext::Catalog>> = const { RefCell::new(None) };
    /// O do xkeyboard-config, com os nomes dos layouts do teclado.
    static LAYOUTS: RefCell<Option<gettext::Catalog>> = const { RefCell::new(None) };
}

/// As línguas pedidas, na ordem do gettext: LANGUAGE (lista), LC_ALL, LC_MESSAGES, LANG; `pt_BR.UTF-8` vira
/// `pt_BR` e depois `pt`.
pub fn languages(var: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let first = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|name| var(name).filter(|v| !v.is_empty()));
    let mut wanted: Vec<String> = Vec::new();
    let base = |v: &str| v.split(['.', '@']).next().unwrap_or("").to_string();
    if first.as_deref().map(base).is_some_and(|v| v != "C" && v != "POSIX") {
        if let Some(list) = var("LANGUAGE").filter(|v| !v.is_empty()) {
            wanted.extend(list.split(':').map(String::from));
        }
    }
    wanted.extend(first);
    let mut out = Vec::new();
    for lang in wanted {
        let lang = lang.split(['.', '@']).next().unwrap_or("").to_string();
        if lang.is_empty() || lang == "C" || lang == "POSIX" {
            continue;
        }
        let short = lang.split('_').next().unwrap_or("").to_string();
        for candidate in [lang, short] {
            if !candidate.is_empty() && !out.contains(&candidate) {
                out.push(candidate);
            }
        }
    }
    out
}

fn catalog(dir: &str, domain: &str) -> Option<gettext::Catalog> {
    languages(|name| std::env::var(name).ok()).into_iter().find_map(|lang| {
        let file = std::fs::File::open(format!("{dir}/{lang}/LC_MESSAGES/{domain}.mo")).ok()?;
        gettext::Catalog::parse(file).ok()
    })
}

/// O nome de um layout na língua da sessão.
pub fn layout_name(name: &str) -> String {
    LAYOUTS.with(|c| c.borrow().as_ref().map_or_else(|| name.to_string(), |cat| cat.gettext(name).to_string()))
}

pub fn init() {
    let dir = std::env::var("SWAY_TWEAKS_LOCALEDIR").unwrap_or_else(|_| "/usr/share/locale".into());
    CATALOG.with(|c| *c.borrow_mut() = catalog(&dir, DOMAIN));
    LAYOUTS.with(|c| *c.borrow_mut() = catalog("/usr/share/locale", "xkeyboard-config"));
}

pub fn tr(msgid: &str) -> String {
    CATALOG.with(|c| c.borrow().as_ref().map_or_else(|| msgid.to_string(), |cat| cat.gettext(msgid).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn langs(vars: &[(&str, &str)]) -> Vec<String> {
        languages(|name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string()))
    }

    #[test]
    fn the_session_language_and_its_short_form() {
        assert_eq!(langs(&[("LANG", "pt_BR.UTF-8")]), ["pt_BR", "pt"]);
        assert_eq!(langs(&[("LANG", "pt_BR.UTF-8"), ("LC_MESSAGES", "es_ES.UTF-8")]), ["es_ES", "es"]);
        assert_eq!(langs(&[("LANGUAGE", "es:pt_BR"), ("LANG", "en_US.UTF-8")]), ["es", "pt_BR", "pt", "en_US", "en"]);
    }

    #[test]
    fn the_c_locale_ignores_language() {
        assert!(langs(&[("LANGUAGE", "es"), ("LANG", "C.UTF-8")]).is_empty());
        assert!(langs(&[]).is_empty());
    }

    /// Os pares msgid/msgstr de um .po, com as continuações de linha que o msgmerge faz.
    fn catalog(text: &str) -> Vec<(String, String)> {
        let mut pairs = Vec::new();
        let (mut id, mut value, mut current) = (String::new(), String::new(), 0);
        let quoted = |l: &str| {
            let l = l.trim();
            l.strip_prefix('"').and_then(|l| l.strip_suffix('"')).unwrap_or(l).to_string()
        };
        for line in text.lines().chain(std::iter::once("")) {
            if let Some(rest) = line.strip_prefix("msgid ") {
                if current == 2 && !id.is_empty() {
                    pairs.push((id.clone(), value.clone()));
                }
                (id, value, current) = (quoted(rest), String::new(), 1);
            } else if let Some(rest) = line.strip_prefix("msgstr ") {
                (value, current) = (quoted(rest), 2);
            } else if line.starts_with('"') {
                match current {
                    1 => id.push_str(&quoted(line)),
                    2 => value.push_str(&quoted(line)),
                    _ => {}
                }
            } else if current == 2 {
                if !id.is_empty() {
                    pairs.push((id.clone(), value.clone()));
                }
                current = 0;
            }
        }
        pairs
    }

    fn placeholders(text: &str) -> Vec<&str> {
        let mut found: Vec<&str> = text.match_indices('{').filter_map(|(i, _)| text[i..].find('}').map(|j| &text[i..=i + j])).collect();
        found.sort();
        found
    }

    #[test]
    fn every_string_is_translated_with_its_placeholders() {
        // Todo .rs do app, menos este (os exemplos do teste)
        let mut folders = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
        let mut sources = String::new();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("src/i18n.rs") {
                    sources += &std::fs::read_to_string(path).unwrap();
                }
            }
        }
        let wanted: Vec<String> = sources
            .match_indices("tr(\"")
            .map(|(i, _)| {
                let rest = &sources[i + 4..];
                let mut end = 0;
                let bytes = rest.as_bytes();
                while bytes[end] != b'"' || (end > 0 && bytes[end - 1] == b'\\') {
                    end += 1;
                }
                rest[..end].to_string()
            })
            .collect();
        assert!(wanted.len() > 50);
        for (lang, po) in [("pt_BR", include_str!("../../po/pt_BR.po")), ("es", include_str!("../../po/es.po"))] {
            let catalog = catalog(po);
            for msgid in &wanted {
                let msgstr = catalog.iter().find(|(id, _)| id == msgid).map(|(_, s)| s.as_str());
                let msgstr = msgstr.unwrap_or_else(|| panic!("{lang}: sem tradução para {msgid:?}"));
                assert!(!msgstr.is_empty(), "{lang}: vazio {msgid:?}");
                assert_eq!(placeholders(msgid), placeholders(msgstr), "{lang}: {msgid:?}");
            }
        }
    }
}

