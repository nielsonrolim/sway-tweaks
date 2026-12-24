//! O teclado: os layouts (`xkb_layout` com `xkb_variant`) e as escolhas dentro do `xkb_options`, que é uma lista só.
//!
//! Cada escolha do app (o Caps Lock, a tecla Compose, a tecla que troca de layout) é uma opção dessa lista: mudar uma
//! mantém as outras, também as que o app não conhece.

use crate::apply::Apply;
use crate::file::line;
use crate::input::Input;
use crate::model::Key;

/// O arquivo do painel Teclado da Central do Swaydesk, lido depois do nosso.
pub const SETTINGS_FILE: &str = "80-input.conf";

/// Uma escolha dentro do `xkb_options`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    CapsLock,
    Compose,
    /// A tecla que troca de layout.
    Switch,
}

/// O Caps Lock que troca de layout não pode ser também o Esc ou o Ctrl.
const CAPS_SWITCHES: &str = "grp:caps_toggle";

impl Group {
    fn has(self, option: &str) -> bool {
        match self {
            Group::CapsLock => option.starts_with("caps:") || option == "ctrl:nocaps",
            Group::Compose => option.starts_with("compose:"),
            Group::Switch => option.starts_with("grp:"),
        }
    }
}

fn items(list: &str) -> impl Iterator<Item = &str> {
    list.split(',').map(str::trim).filter(|o| !o.is_empty())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub layout: String,
    pub variant: String,
}

/// Um layout que se pode escolher, com o nome em inglês do xkeyboard-config.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub layout: Layout,
    pub name: String,
}

/// A opção do grupo na lista, ou vazio: a tecla faz o de sempre.
pub fn option(options: &str, group: Group) -> &str {
    items(options).find(|o| group.has(o)).unwrap_or("")
}

/// As duas opções dão trabalhos diferentes à mesma tecla, o Caps Lock.
fn clash(a: &str, b: &str) -> bool {
    (a == CAPS_SWITCHES && Group::CapsLock.has(b)) || (b == CAPS_SWITCHES && Group::CapsLock.has(a))
}

/// A lista com a opção do grupo trocada (vazia: sem nenhuma), e as outras na ordem em que estavam. Sai também a que
/// disputaria a tecla com ela.
pub fn with_option(options: &str, group: Group, option: &str) -> String {
    let mut all: Vec<&str> = items(options).filter(|o| !group.has(o) && !clash(o, option)).collect();
    all.extend(Some(option).filter(|o| !o.is_empty()));
    all.join(",")
}

/// A lista do app sem a escolha do grupo, que volta à de `before` (o que vale sem o app). `None`: não sobra nada do app,
/// e a linha sai.
pub fn restored(ours: &str, before: &str, group: Group) -> Option<String> {
    let mut list = with_option(ours, group, option(before, group));
    // A do config que a escolha tinha tirado volta junto
    let removed = items(before).find(|o| clash(o, option(ours, group)));
    if let Some(removed) = removed.filter(|o| !items(&list).any(|l| l == *o)) {
        let other = if removed == CAPS_SWITCHES { Group::Switch } else { Group::CapsLock };
        list = with_option(&list, other, removed);
    }
    to_write(&list, before)
}

/// A lista que o app grava, ou `None` quando é a mesma que o config já tem sem ele: a linha sai.
pub fn to_write(list: &str, before: &str) -> Option<String> {
    let same = items(list).count() == items(before).count() && items(list).all(|o| items(before).any(|b| b == o));
    (!same).then(|| list.to_string())
}

/// Os layouts, cada um com a variante da mesma posição.
pub fn layouts(layout: &str, variant: &str) -> Vec<Layout> {
    let mut variants = variant.split(',').map(str::trim);
    items(layout)
        .map(|l| Layout { layout: l.into(), variant: variants.next().unwrap_or("").into() })
        .collect()
}

/// Os valores do `xkb_layout` e do `xkb_variant`, com as posições iguais.
pub fn layout_values(list: &[Layout]) -> (String, String) {
    let join = |part: fn(&Layout) -> &str| list.iter().map(part).collect::<Vec<_>>().join(",");
    (join(|l| &l.layout), join(|l| &l.variant))
}

/// Troca os layouts na hora. A variante sai antes: a do layout velho não existe no novo, e o Sway recusaria o par.
pub fn change_layouts(layout: &str, variant: &str) -> Apply {
    let none = ",".repeat(layout.matches(',').count());
    let mut commands = vec![
        line(Key::Input(Input::KeyboardVariant), &none),
        line(Key::Input(Input::KeyboardLayout), layout),
    ];
    if variant != none {
        commands.push(line(Key::Input(Input::KeyboardVariant), variant));
    }
    Apply { commands, reload: false }
}

/// Volta aos layouts do config sem o app. Sem eles, ou com um valor que o app não escreveria, só o `reload` os lê.
pub fn restore_layouts(layout: Option<&str>, variant: &str) -> Apply {
    match layout {
        Some(layout) if valid_list(layout, false) && valid_list(variant, true) => change_layouts(layout, variant),
        _ => Apply { commands: Vec::new(), reload: true },
    }
}

/// Um nome do xkeyboard-config (layout, variante ou opção): nada que feche as aspas ou separe comandos.
fn xkb_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '+' | '(' | ')'))
}

/// `empty`: uma posição pode ficar vazia (uma variante, ou nenhuma opção).
pub(crate) fn valid_list(value: &str, empty: bool) -> bool {
    value.split(',').all(|item| xkb_name(item) || (empty && item.is_empty()))
}

/// Os layouts e as variantes do `rules/evdev.lst`, por nome.
pub fn catalog(list: &str) -> Vec<Named> {
    let mut section = "";
    let mut out: Vec<Named> = Vec::new();
    for text in list.lines() {
        if let Some(name) = text.strip_prefix('!') {
            section = name.trim();
            continue;
        }
        let Some((code, rest)) = text.trim().split_once(char::is_whitespace) else { continue };
        let (layout, variant, name) = match section {
            "layout" => (code, "", rest),
            "variant" => match rest.split_once(':') {
                Some((layout, name)) => (layout.trim(), code, name),
                None => continue,
            },
            _ => continue,
        };
        if xkb_name(layout) && (variant.is_empty() || xkb_name(variant)) {
            out.push(Named { layout: Layout { layout: layout.into(), variant: variant.into() }, name: name.trim().into() });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{Tweaks, HEADER};
    use crate::reader::{conflicts, Directive};
    use crate::session::earlier;
    use std::path::{Path, PathBuf};

    fn layout(layout: &str, variant: &str) -> Layout {
        Layout { layout: layout.into(), variant: variant.into() }
    }

    #[test]
    fn a_choice_keeps_the_other_options() {
        let options = "grp:win_space_toggle,caps:escape,lv3:ralt_switch";
        assert_eq!(option(options, Group::CapsLock), "caps:escape");
        assert_eq!(option(options, Group::Compose), "");
        assert_eq!(option("ctrl:nocaps", Group::CapsLock), "ctrl:nocaps");
        assert_eq!(option("ctrl:swapcaps, grp_led:scroll", Group::CapsLock), "");
        assert_eq!(with_option(options, Group::CapsLock, "ctrl:nocaps"), "grp:win_space_toggle,lv3:ralt_switch,ctrl:nocaps");
        assert_eq!(with_option(options, Group::Compose, "compose:ralt"), format!("{options},compose:ralt"));
        assert_eq!(with_option("caps:none", Group::CapsLock, ""), "");
        assert_eq!(with_option("", Group::Switch, "grp:alt_shift_toggle"), "grp:alt_shift_toggle");
    }

    #[test]
    fn restoring_one_choice_keeps_the_other_of_the_app() {
        let before = "grp:win_space_toggle,caps:none";
        // Só o Caps Lock era do app: a linha sai
        assert_eq!(restored("grp:win_space_toggle,caps:escape", before, Group::CapsLock), None);
        assert_eq!(restored("caps:escape", "", Group::CapsLock), None);
        // Com a Compose também dele, ela fica, e o Caps Lock volta ao do config
        let ours = "grp:win_space_toggle,caps:escape,compose:ralt";
        assert_eq!(restored(ours, before, Group::CapsLock).as_deref(), Some("grp:win_space_toggle,compose:ralt,caps:none"));
        assert_eq!(restored("caps:escape,compose:menu", "", Group::CapsLock).as_deref(), Some("compose:menu"));
    }

    #[test]
    fn caps_lock_has_one_job_at_a_time() {
        // Trocar de layout com o Caps Lock e fazer dele um Esc não cabem na mesma tecla
        assert_eq!(with_option("grp:caps_toggle,compose:ralt", Group::CapsLock, "caps:escape"), "compose:ralt,caps:escape");
        assert_eq!(with_option("caps:escape,compose:ralt", Group::Switch, "grp:caps_toggle"), "compose:ralt,grp:caps_toggle");
        assert_eq!(with_option("caps:escape", Group::Switch, "grp:alt_shift_toggle"), "caps:escape,grp:alt_shift_toggle");
        assert_eq!(with_option("grp:caps_toggle", Group::CapsLock, ""), "grp:caps_toggle");
        // Restaurar a escolha que tirou a outra traz as duas de volta
        assert_eq!(restored("caps:escape", "grp:caps_toggle", Group::CapsLock), None);
        assert_eq!(restored("grp:caps_toggle", "caps:none", Group::Switch), None);
    }

    #[test]
    fn a_list_equal_to_the_config_s_needs_no_line() {
        assert_eq!(to_write("", ""), None);
        assert_eq!(to_write("caps:none,grp:alt_shift_toggle", "grp:alt_shift_toggle, caps:none"), None);
        assert_eq!(to_write("", "caps:none").as_deref(), Some(""));
        assert_eq!(to_write("caps:escape", "").as_deref(), Some("caps:escape"));
    }

    #[test]
    fn going_back_to_a_strange_value_of_the_config_reloads() {
        let reload = Apply { commands: vec![], reload: true };
        for value in ["us\"; exec foo", "us;exec", ""] {
            assert_eq!(restore_layouts(Some(value), ""), reload, "{value:?}");
        }
        assert_eq!(restore_layouts(Some("us"), "x\""), reload);
        assert_eq!(restore_layouts(None, ""), reload);
        assert_eq!(restore_layouts(Some("us"), "intl"), change_layouts("us", "intl"));
        assert_eq!(crate::apply::restore(Key::Input(Input::KeyboardOptions), Some("a\" ; exec foo")), reload);
        assert!(!crate::apply::restore(Key::Input(Input::KeyboardOptions), Some("caps:none")).reload);
    }

    #[test]
    fn layouts_and_variants_go_by_position() {
        assert_eq!(layouts("br, us", ",intl"), [layout("br", ""), layout("us", "intl")]);
        assert_eq!(layouts("us", ""), [layout("us", "")]);
        assert_eq!(layouts("us,de", "intl"), [layout("us", "intl"), layout("de", "")]);
        assert_eq!(layout_values(&[layout("br", ""), layout("us", "intl")]), ("br,us".into(), ",intl".into()));
    }

    #[test]
    fn a_new_layout_never_meets_the_old_variant() {
        assert_eq!(change_layouts("br,us", ",intl").commands, [
            "input type:keyboard xkb_variant \",\"", "input type:keyboard xkb_layout \"br,us\"", "input type:keyboard xkb_variant \",intl\"",
        ]);
        assert_eq!(change_layouts("de", "").commands, ["input type:keyboard xkb_variant \"\"", "input type:keyboard xkb_layout \"de\""]);
    }

    #[test]
    fn the_catalog_has_layouts_and_variants_by_name() {
        let list = "! model\n  pc101  Generic\n\n! layout\n  us              English (US)\n  br              Portuguese (Brazil)\n\n! variant\n  intl            us: English (US, intl., with dead keys)\n  broken\n\n! option\n  caps:none       Caps Lock is disabled\n";
        let found: Vec<(String, Layout)> = catalog(list).into_iter().map(|n| (n.name, n.layout)).collect();
        assert_eq!(found, [
            ("English (US)".to_string(), layout("us", "")),
            ("English (US, intl., with dead keys)".to_string(), layout("us", "intl")),
            ("Portuguese (Brazil)".to_string(), layout("br", "")),
        ]);
        assert!(catalog("").is_empty());
    }

    #[test]
    fn the_file_keeps_lists_quoted_and_empty_ones_too() {
        let mut t = Tweaks::default();
        t.set(Key::Input(Input::KeyboardLayout), "br,us").unwrap();
        t.set(Key::Input(Input::KeyboardVariant), "").unwrap();
        t.set(Key::Input(Input::KeyboardOptions), "grp:alt_shift_toggle,caps:escape").unwrap();
        assert_eq!(t.render(), format!("{HEADER}input type:keyboard xkb_layout \"br,us\"\ninput type:keyboard xkb_variant \"\"\ninput type:keyboard xkb_options \"grp:alt_shift_toggle,caps:escape\"\n"));
        assert_eq!(Tweaks::parse(&t.render()), t);
    }

    #[test]
    fn nothing_but_names_becomes_a_line() {
        let mut t = Tweaks::default();
        for (key, value) in [
            (Input::KeyboardLayout, ""), (Input::KeyboardLayout, "us,"), (Input::KeyboardLayout, "us\" ; exec foo"), (Input::KeyboardLayout, "us;exec"),
            (Input::KeyboardLayout, "$layout"), (Input::KeyboardVariant, "intl\""), (Input::KeyboardOptions, "caps:escape;exec"), (Input::KeyboardOptions, "caps:escape exec"),
        ] {
            assert!(t.set(Key::Input(key), value).is_err(), "{key:?} {value:?}");
        }
        assert_eq!(t.render(), HEADER);
    }

    #[test]
    fn the_users_own_lines_are_read_quoted_or_not() {
        let ours = Path::new("/c/40-sway-tweaks.conf");
        let at = |file: &str, line: usize, words: &[&str]| Directive { file: PathBuf::from(file), line, words: words.iter().map(|w| w.to_string()).collect() };
        let dirs = [
            // Sem aspas, o leitor separa a vírgula
            at("/c/config", 1, &["input", "*", "xkb_layout", "us", ",", "br"]),
            at("/c/config", 2, &["input", "type:keyboard", "xkb_variant", "Intl,"]),
            at("/c/config", 3, &["include", "/c/40-sway-tweaks.conf"]),
            at("/c/80-input.conf", 4, &["input", "type:keyboard", "xkb_options", "grp:caps_toggle"]),
        ];
        assert_eq!(earlier(&dirs, ours, Key::Input(Input::KeyboardLayout)).as_deref(), Some("us,br"));
        assert_eq!(earlier(&dirs, ours, Key::Input(Input::KeyboardVariant)).as_deref(), Some("Intl,"));
        let found = conflicts(&dirs, ours);
        assert_eq!(found.iter().map(|c| c.key).collect::<Vec<_>>(), [Key::Input(Input::KeyboardOptions)]);
        assert_eq!(found[0].file.file_name().unwrap(), SETTINGS_FILE);
    }
}
