//! Os ajustes: chave, valor padrão do Sway e a diretiva que os grava.

/// Um ajuste da primeira versão. `for_window` de flutuar é uma lista, à parte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    DefaultBorder,
    DefaultFloatingBorder,
    HideEdgeBorders,
    SmartBorders,
    GapsInner,
    GapsOuter,
    SmartGaps,
    FocusFollowsMouse,
    MouseWarping,
    FocusOnWindowActivation,
    FloatingModifier,
    WorkspaceLayout,
    WorkspaceAutoBackAndForth,
    /// client.focused, client.unfocused…: só no Sway puro (com o Swaydesk, o tema grava as cores).
    ClientColor(ClientClass),
    /// `for_window [app_id=…] floating enable`; o valor é o app_id.
    FloatRule,
    /// `for_window [all] opacity …`; o valor é a porcentagem.
    WindowOpacity,
    /// Um app que fica opaco: a mesma regra só para ele, com 1; o valor é o app_id ou a classe.
    OpaqueRule,
    /// Mouse, touchpad e cursor: em [`crate::input`].
    Input(crate::input::Input),
    /// A swaybar: em [`crate::bar`].
    Bar(crate::bar::Bar),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ClientClass {
    Focused,
    FocusedInactive,
    Unfocused,
    Urgent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Floating {
    On,
    Off,
    Toggle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FloatRule {
    pub app_id: String,
    pub floating: Floating,
}

/// Uma regra `for_window [app_id=…] floating …` com um só critério e um só comando, de qualquer arquivo.
/// O app_id volta sem a forma que o app grava ([`app_id_criterion`]); um critério escrito à mão volta como
/// está. O estado segue o `parse_boolean` do Sway: o que não é sim nem `toggle` é não.
pub fn float_rule(words: &[String]) -> Option<FloatRule> {
    let [command, criteria, floating, state] = words else { return None };
    if !command.eq_ignore_ascii_case("for_window") || !floating.eq_ignore_ascii_case("floating") {
        return None;
    }
    let app_id = single_criterion(criteria, "app_id")?;
    let state = state.to_ascii_lowercase();
    let floating = match state.as_str() {
        "yes" | "true" | "on" | "enable" | "enabled" | "active" => Floating::On,
        "toggle" => Floating::Toggle,
        _ => Floating::Off,
    };
    Some(FloatRule { app_id, floating })
}

/// As janelas de uma regra de opacidade.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Windows {
    All,
    /// `[class=".+"]`: todas as do XWayland, que são as que têm classe.
    XWayland,
    /// O app_id, ou a classe de uma janela do XWayland.
    App(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpacityRule {
    pub windows: Windows,
    pub percent: u8,
}

/// Os comandos de um `for_window` que valem para o critério dele. Depois de um `;`, um comando pode trazer o seu
/// (`border none; [app_id=x] floating enable, opacity 0.5`), que vale até o `;` seguinte: esses ficam de fora.
pub(crate) fn own_commands(rest: &[String]) -> impl DoubleEndedIterator<Item = &[String]> {
    rest.split(|w| w == ";")
        .filter(|list| !list.first().is_some_and(|w| w.starts_with('[')))
        .flat_map(|list| list.split(|w| w == ","))
}

/// Uma regra `for_window [app_id=…] opacity …` (ou `[class=…]`) com um só critério, de qualquer arquivo, sozinha ou com
/// outros comandos (`border none, opacity 0.8`): a última opacidade vale. `plus` e `minus` dependem do valor de antes, e
/// ficam de fora.
pub fn opacity_rule(words: &[String]) -> Option<OpacityRule> {
    let [command, criteria, rest @ ..] = words else { return None };
    if !command.eq_ignore_ascii_case("for_window") {
        return None;
    }
    let value = own_commands(rest)
        .rfind(|words| words.first().is_some_and(|w| w.eq_ignore_ascii_case("opacity")))
        .and_then(|words| match words {
            [_, value] => Some(value),
            [_, set, value] if set.eq_ignore_ascii_case("set") => Some(value),
            _ => None,
        })?;
    let value: f64 = value.parse().ok().filter(|v| (0.0..=1.0).contains(v))?;
    let any = |name: &str| matches!(name, ".*" | "^.*$" | "^.*" | ".*$");
    // Estas pedem ao menos uma letra: por `class`, só as janelas do XWayland a têm
    let some = |name: &str| matches!(name, ".+" | "." | "^.+$");
    let windows = if criteria == "[all]" {
        Windows::All
    } else {
        let app_id = single_criterion(criteria, "app_id");
        let native = app_id.is_some();
        let name = app_id.or_else(|| single_criterion(criteria, "class"))?;
        match some(&name) {
            _ if any(&name) => Windows::All,
            true if native => Windows::All,
            true => Windows::XWayland,
            false => Windows::App(name),
        }
    };
    Some(OpacityRule { windows, percent: (value * 100.0).round() as u8 })
}

/// O app de uma regra que vale para um app só: a de flutuar ou a de opacidade.
pub fn rule_app(words: &[String]) -> Option<String> {
    float_rule(words).map(|rule| rule.app_id).or_else(|| match opacity_rule(words)?.windows {
        Windows::App(name) => Some(name),
        Windows::All | Windows::XWayland => None,
    })
}

/// O valor de um critério sozinho (`[app_id="…"]`). Um nome inteiro entre âncoras volta como o nome, na forma do
/// app ([`app_id_criterion`]) ou escrito à mão (`^org\.x\.Y$`, `^VirtualBox Manager$`); outra regex, como está.
fn single_criterion(criteria: &str, name: &str) -> Option<String> {
    let value = criteria.strip_prefix('[')?.strip_prefix(name)?.strip_prefix('=')?.strip_suffix(']')?;
    let quoted = value.strip_prefix('"').and_then(|v| v.strip_suffix('"'));
    let value = quoted.unwrap_or(value);
    let whole = value.strip_prefix('^').and_then(|v| v.strip_suffix('$'))
        .map(plain_name)
        // `^.$` é uma regex (qualquer nome de uma letra), não um nome
        .filter(|n| valid_name(n) && n.contains(|c: char| c.is_ascii_alphanumeric()));
    if whole.is_some() && (quoted.is_some() || !value.contains(' ')) {
        return whole;
    }
    // Sem aspas, um espaço separa outro critério (`[app_id=foo title=bar]`)
    let plain = !value.is_empty() && !value.contains(['"', '[', ']']) && (quoted.is_some() || !value.contains(' '));
    plain.then(|| value.to_string())
}

/// O nome que uma regex sem âncoras casa, com o ponto e o espaço das formas usadas para eles.
fn plain_name(inner: &str) -> String {
    inner.replace("[[:space:]]", " ").replace("[.]", ".").replace(r"\\.", ".").replace(r"\.", ".")
}

/// O critério que o app grava: uma regex ancorada (o `app_id` do Sway é uma regex sem âncoras) com o ponto
/// como `[.]`, para não precisar de barra invertida, e o espaço (só numa classe) como `[[:space:]]`, para o
/// critério ser uma palavra só. Só para um nome que passou no [`valid_name`].
pub fn app_id_criterion(app_id: &str) -> String {
    format!("^{}$", app_id.replace('.', "[.]").replace(' ', "[[:space:]]"))
}

/// Letras, números, `.`, `-` e `_`: nada que vire outra diretiva, outro critério ou um metacaractere.
pub fn valid_app_id(app_id: &str) -> bool {
    !app_id.is_empty() && app_id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Um app_id ou a classe de uma janela do XWayland, que pode ter espaços no meio (`VirtualBox Manager`).
pub fn valid_name(name: &str) -> bool {
    name.trim() == name && valid_app_id(&name.replace(' ', "_"))
}

/// A que ajuste pertence uma diretiva já separada em palavras (sem comentário, variáveis já trocadas).
/// `None` quando o app não cuida dela.
pub fn key_of(words: &[String]) -> Option<Key> {
    let command = words.first()?.to_ascii_lowercase();
    let key = match command.as_str() {
        "default_border" => Key::DefaultBorder,
        "default_floating_border" => Key::DefaultFloatingBorder,
        "hide_edge_borders" => Key::HideEdgeBorders,
        "smart_borders" => Key::SmartBorders,
        "smart_gaps" => Key::SmartGaps,
        "focus_follows_mouse" => Key::FocusFollowsMouse,
        "mouse_warping" => Key::MouseWarping,
        "focus_on_window_activation" => Key::FocusOnWindowActivation,
        "floating_modifier" => Key::FloatingModifier,
        "workspace_layout" => Key::WorkspaceLayout,
        "workspace_auto_back_and_forth" => Key::WorkspaceAutoBackAndForth,
        "gaps" => match words.get(1)?.to_ascii_lowercase().as_str() {
            "inner" => Key::GapsInner,
            "outer" | "horizontal" | "vertical" | "top" | "right" | "bottom" | "left" => Key::GapsOuter,
            _ => return None,
        },
        "client.focused" => Key::ClientColor(ClientClass::Focused),
        "client.focused_inactive" => Key::ClientColor(ClientClass::FocusedInactive),
        "client.unfocused" => Key::ClientColor(ClientClass::Unfocused),
        "client.urgent" => Key::ClientColor(ClientClass::Urgent),
        "for_window" if float_rule(words).is_some() => Key::FloatRule,
        "for_window" => match opacity_rule(words)?.windows {
            Windows::All => Key::WindowOpacity,
            Windows::App(_) | Windows::XWayland => Key::OpaqueRule,
        },
        "bar" => Key::Bar(crate::bar::key(words)?),
        "input" | "seat" => {
            // Só a linha do próprio alvo: um `input *` muda mais de um ajuste ([`keys_of`])
            let input = crate::input::keys(words).into_iter().find(|k| {
                k.directive().split(' ').zip(words).all(|(ours, word)| word.eq_ignore_ascii_case(ours))
            })?;
            Key::Input(input)
        }
        _ => return None,
    };
    Some(key)
}

/// Todos os ajustes que uma diretiva muda: um só, menos um `input *`, que vale para o mouse e o touchpad.
pub fn keys_of(words: &[String]) -> Vec<Key> {
    match crate::input::keys(words) {
        inputs if inputs.is_empty() => key_of(words).into_iter().collect(),
        inputs => inputs.into_iter().map(Key::Input).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(line: &str) -> Option<Key> {
        let words: Vec<String> = line.split_whitespace().map(String::from).collect();
        key_of(&words)
    }

    #[test]
    fn each_setting_directive_has_its_key() {
        assert_eq!(key("default_border pixel 2"), Some(Key::DefaultBorder));
        assert_eq!(key("default_floating_border normal 1"), Some(Key::DefaultFloatingBorder));
        assert_eq!(key("hide_edge_borders --i3 smart"), Some(Key::HideEdgeBorders));
        assert_eq!(key("smart_borders on"), Some(Key::SmartBorders));
        assert_eq!(key("smart_gaps inverse_outer"), Some(Key::SmartGaps));
        assert_eq!(key("focus_follows_mouse always"), Some(Key::FocusFollowsMouse));
        assert_eq!(key("mouse_warping container"), Some(Key::MouseWarping));
        assert_eq!(key("focus_on_window_activation focus"), Some(Key::FocusOnWindowActivation));
        assert_eq!(key("floating_modifier $mod normal"), Some(Key::FloatingModifier));
        assert_eq!(key("workspace_layout tabbed"), Some(Key::WorkspaceLayout));
        assert_eq!(key("workspace_auto_back_and_forth yes"), Some(Key::WorkspaceAutoBackAndForth));
    }

    #[test]
    fn the_sway_command_name_is_case_insensitive() {
        assert_eq!(key("Default_Border pixel 2"), Some(Key::DefaultBorder));
    }

    #[test]
    fn gaps_inner_is_one_key_and_every_outer_side_is_the_other() {
        assert_eq!(key("gaps inner 8"), Some(Key::GapsInner));
        for side in ["outer", "horizontal", "vertical", "top", "right", "bottom", "left"] {
            assert_eq!(key(&format!("gaps {side} 4")), Some(Key::GapsOuter), "{side}");
        }
        assert_eq!(key("gaps"), None);
        assert_eq!(key("gaps sideways 4"), None);
    }

    #[test]
    fn the_four_border_colour_classes_and_nothing_else() {
        assert_eq!(key("client.focused #a #b #c"), Some(Key::ClientColor(ClientClass::Focused)));
        assert_eq!(key("client.focused_inactive #a #b #c"), Some(Key::ClientColor(ClientClass::FocusedInactive)));
        assert_eq!(key("client.unfocused #a #b #c"), Some(Key::ClientColor(ClientClass::Unfocused)));
        assert_eq!(key("client.urgent #a #b #c"), Some(Key::ClientColor(ClientClass::Urgent)));
        assert_eq!(key("client.placeholder #a #b #c"), None);
        assert_eq!(key("client.focused_tab_title #a #b #c"), None);
    }

    #[test]
    fn any_floating_rule_on_a_single_app_id_is_a_float_rule() {
        assert_eq!(key(r#"for_window [app_id="pavucontrol"] floating enable"#), Some(Key::FloatRule));
        assert_eq!(key("for_window [app_id=pavucontrol] floating enable"), Some(Key::FloatRule));
        assert_eq!(key(r#"for_window [app_id="x"] floating disable"#), Some(Key::FloatRule));
        assert_eq!(key(r#"for_window [app_id="x"] floating toggle"#), Some(Key::FloatRule));
        assert_eq!(key(r#"for_window [class="x"] floating enable"#), None);
        assert_eq!(key(r#"for_window [app_id="x"] floating enable , border none"#), None);
        assert_eq!(key(r#"for_window [app_id="x"] border none"#), None);
    }

    #[test]
    fn other_directives_are_not_ours() {
        assert_eq!(key("bindsym $mod+Return exec foot"), None);
        assert_eq!(key("output * bg x fill"), None);
        assert_eq!(key(""), None);
    }

    fn rule(line: &str) -> Option<FloatRule> {
        let words: Vec<String> = line.split_whitespace().map(String::from).collect();
        float_rule(&words)
    }

    #[test]
    fn the_app_id_and_the_state_of_a_float_rule() {
        let r = |app_id: &str, floating| Some(FloatRule { app_id: app_id.into(), floating });
        assert_eq!(rule(r#"for_window [app_id="^org[.]x[.]Y$"] floating enable"#), r("org.x.Y", Floating::On));
        assert_eq!(rule("for_window [app_id=foo] floating enable"), r("foo", Floating::On));
        for on in ["yes", "true", "on", "enable", "enabled", "active", "Enable"] {
            assert_eq!(rule(&format!("for_window [app_id=a] floating {on}")), r("a", Floating::On), "{on}");
        }
        for off in ["no", "false", "off", "disable", "disabled", "inactive", "whatever"] {
            assert_eq!(rule(&format!("for_window [app_id=a] floating {off}")), r("a", Floating::Off), "{off}");
        }
        assert_eq!(rule("for_window [app_id=a] floating toggle"), r("a", Floating::Toggle));
        assert_eq!(rule("for_window [app_id=foo title=bar] floating enable"), None);
        assert_eq!(rule("for_window [app_id=a] floating"), None);
    }

    #[test]
    fn the_windows_and_the_value_of_an_opacity_rule() {
        let rule = |line: &str| opacity_rule(&line.split_whitespace().map(String::from).collect::<Vec<_>>());
        let all = |percent| Some(OpacityRule { windows: Windows::All, percent });
        let app = |name: &str, percent| Some(OpacityRule { windows: Windows::App(name.into()), percent });
        assert_eq!(rule(r#"for_window [app_id=".*"] opacity 0.85"#), all(85));
        assert_eq!(rule("for_window [all] opacity 0.9"), all(90));
        assert_eq!(rule(r#"for_window [class=".*"] opacity set 0.29"#), all(29));
        assert_eq!(rule(r#"for_window [app_id="^org[.]x[.]Y$"] opacity 1.00"#), app("org.x.Y", 100));
        assert_eq!(rule("for_window [class=Gimp] opacity 1"), app("Gimp", 100));
        assert_eq!(rule(r#"for_window [class="^.$"] opacity 0.8"#), app("^.$", 80));
        for other in [
            "for_window [app_id=a] opacity plus 0.1",
            "for_window [app_id=a] opacity 1.5",
            "for_window [app_id=a] opacity NaN",
            "for_window [app_id=a title=b] opacity 0.9",
            "for_window [title=a] opacity 0.9",
            "for_window [app_id=a] opacity 0.9 , opacity plus 0.1",
            "for_window [app_id=a] border none",
            "for_window [app_id=a] floating enable",
        ] {
            assert_eq!(rule(other), None, "{other}");
        }
        // Junto com outros comandos, a última opacidade vale
        assert_eq!(rule("for_window [all] border none , opacity 0.8"), all(80));
        assert_eq!(rule("for_window [app_id=mpv] opacity 0.5 ; border none"), app("mpv", 50));
        assert_eq!(rule("for_window [app_id=mpv] opacity 0.5 , opacity 1"), app("mpv", 100));
        // Uma letra ou mais: só o app_id vale para as janelas do Wayland
        let xwayland = Some(OpacityRule { windows: Windows::XWayland, percent: 90 });
        assert_eq!((rule("for_window [app_id=.+] opacity 0.9"), rule("for_window [class=.+] opacity 0.9")), (all(90), xwayland));
        // Um comando com o critério dele, depois do ponto e vírgula, não é da regra
        assert_eq!(rule("for_window [all] border none ; [app_id=x] floating enable , opacity 0.5"), None);
        assert_eq!(rule("for_window [all] opacity 0.9 ; [app_id=x] opacity 0.5 ; border none"), all(90));
        assert_eq!(rule("for_window [all] [app_id=x] border none ; opacity 0.8"), all(80));
        assert_eq!(key(r#"for_window [app_id=".*"] opacity 0.85"#), Some(Key::WindowOpacity));
        assert_eq!(key("for_window [app_id=mpv] opacity 1"), Some(Key::OpaqueRule));
    }

    #[test]
    fn the_criterion_is_an_anchored_regex_with_literal_dots() {
        assert_eq!(app_id_criterion("org.gnome.Calculator"), "^org[.]gnome[.]Calculator$");
        assert_eq!(app_id_criterion("foo-bar_1"), "^foo-bar_1$");
    }

    #[test]
    fn a_criterion_is_read_back_as_the_app_id_it_matches() {
        assert_eq!(rule(&format!("for_window [app_id=\"{}\"] floating enable", app_id_criterion("a.b-c_d"))).unwrap().app_id, "a.b-c_d");
    }

    #[test]
    fn only_plain_app_ids_are_accepted() {
        for ok in ["pavucontrol", "org.gnome.Calculator", "foo-bar_1", "A9"] {
            assert!(valid_app_id(ok), "{ok}");
        }
        for bad in ["", "a b", "a\"b", "a]", "a\nb", "a,b", "a;b", "a*", "a$", "^a", "a|b", "a\\b"] {
            assert!(!valid_app_id(bad), "{bad:?}");
        }
    }
}
