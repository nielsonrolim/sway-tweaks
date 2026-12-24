//! As traduções: o `sway-tweaks.mo` da língua da sessão, lido pelo crate `gettext` (sem a libc).

use std::sync::OnceLock;

pub const DOMAIN: &str = "sway-tweaks";

/// Do programa todo: as mensagens de erro de gravar são montadas na thread que grava.
static CATALOG: OnceLock<Vec<gettext::Catalog>> = OnceLock::new();
/// O do xkeyboard-config, com os nomes dos layouts do teclado.
static LAYOUTS: OnceLock<Vec<gettext::Catalog>> = OnceLock::new();

fn translated(catalog: &OnceLock<Vec<gettext::Catalog>>, text: &str) -> String {
    catalog.get().map_or_else(|| text.to_string(), |list| first_of(list, text))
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

/// A tradução do primeiro catálogo que a tem.
fn first_of(list: &[gettext::Catalog], text: &str) -> String {
    list.iter().map(|c| c.gettext(text)).find(|t| *t != text).unwrap_or(text).to_string()
}

/// Os catálogos da primeira língua que tem algum, em qualquer das pastas: o de `pt_BR` e, para o que falta nele, o de `pt`.
fn catalogs(dirs: &[&str], domain: &str, languages: &[String]) -> Vec<gettext::Catalog> {
    let short = |lang: &str| lang.split('_').next().unwrap_or("").to_string();
    let mut found: Vec<(String, gettext::Catalog)> = Vec::new();
    for lang in languages {
        for dir in dirs {
            let file = std::fs::File::open(format!("{dir}/{lang}/LC_MESSAGES/{domain}.mo"));
            let Some(catalog) = file.ok().and_then(|f| gettext::Catalog::parse(f).ok()) else { continue };
            if found.first().is_none_or(|(first, _)| *first == short(lang)) {
                found.push((short(lang), catalog));
            }
        }
    }
    found.into_iter().map(|(_, catalog)| catalog).collect()
}

/// O nome de um layout na língua da sessão.
pub fn layout_name(name: &str) -> String {
    translated(&LAYOUTS, name)
}

pub fn init() {
    let dir = std::env::var("SWAY_TWEAKS_LOCALEDIR").unwrap_or_else(|_| "/usr/share/locale".into());
    // O Ubuntu traz os catálogos dos pacotes dele na segunda pasta
    let languages = languages(|name| std::env::var(name).ok());
    keep(catalogs(&[&dir], DOMAIN, &languages), catalogs(&["/usr/share/locale", "/usr/share/locale-langpack"], "xkeyboard-config", &languages));
}

fn keep(texts: Vec<gettext::Catalog>, layouts: Vec<gettext::Catalog>) {
    for (place, catalog) in [(&CATALOG, texts), (&LAYOUTS, layouts)] {
        let _ = place.set(catalog);
    }
}

pub fn tr(msgid: &str) -> String {
    translated(&CATALOG, msgid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn langs(vars: &[(&str, &str)]) -> Vec<String> {
        languages(|name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string()))
    }

    /// Um .mo com um texto só.
    fn mo(id: &str, text: &str) -> Vec<u8> {
        let (ids, texts) = (44, 44 + id.len() + 1);
        let words = [0x950412de, 0, 1, 28, 36, 0, 44, id.len(), ids, text.len(), texts];
        let mut bytes: Vec<u8> = words.iter().flat_map(|w| (*w as u32).to_le_bytes()).collect();
        bytes.extend(id.bytes().chain([0]).chain(text.bytes()).chain([0]));
        bytes
    }

    #[test]
    fn a_text_comes_from_any_folder_and_from_the_short_form_of_the_language() {
        let root = std::env::temp_dir().join(format!("sway-tweaks-i18n-{}", std::process::id()));
        let put = |file: &str, id: &str, text: &str| {
            let path = root.join(file).join("LC_MESSAGES/x.mo");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, mo(id, text)).unwrap();
        };
        // O Ubuntu tira os catálogos da pasta de sempre e os traz no pacote da língua
        put("langpack/pt_BR", "Brazil", "Brasil");
        put("langpack/pt", "ThinkPad", "Portátil");
        put("locale/es", "Dvorak", "Dvorak (es)");
        let dirs = [root.join("locale"), root.join("langpack")].map(|d| d.display().to_string());
        let languages = ["pt_BR", "pt", "es"].map(String::from);
        let list = catalogs(&[&dirs[0], &dirs[1]], "x", &languages);
        let texts = ["Brazil", "ThinkPad", "Dvorak"].map(|t| first_of(&list, t));
        std::fs::remove_dir_all(&root).unwrap();
        // A outra língua da lista não completa a primeira: um nome igual nas duas línguas viria na errada
        assert_eq!(texts, ["Brasil", "Portátil", "Dvorak"]);
    }

    #[test]
    fn the_messages_made_in_a_thread_are_translated_too() {
        keep(vec![gettext::Catalog::parse(&mo("only in this test", "só neste teste")[..]).unwrap()], vec![]);
        assert_eq!(tr("only in this test"), "só neste teste");
        assert_eq!(std::thread::spawn(|| tr("only in this test")).join().unwrap(), "só neste teste");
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

