//! Os comandos `swaymsg` que aplicam uma mudança na hora (conferidos no Sway 1.10 headless).
//!
//! O valor já passou pelo [`crate::file::Tweaks::set`]. O que o Sway só aceita no config (`workspace_layout`)
//! e o que não se desfaz por comando (tirar um `for_window`) pedem `reload`.

use crate::file::line;
use crate::model::{app_id_criterion, Key};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Apply {
    pub commands: Vec<String>,
    pub reload: bool,
}

fn now(commands: Vec<String>) -> Apply {
    Apply { commands, reload: false }
}

fn reload() -> Apply {
    Apply { commands: Vec::new(), reload: true }
}

/// Aplica um valor novo. As bordas e os gaps também valem para as janelas e áreas já abertas.
pub fn change(key: Key, value: &str) -> Apply {
    let line = line(key, value);
    match key {
        // A opacidade depende das outras regras do config: quem a aplica é o [`crate::opacity::apply`]. A barra pede o id
        // dela: [`crate::bar::change`]
        Key::WorkspaceLayout | Key::FloatRule | Key::WindowOpacity | Key::OpaqueRule | Key::Bar(_) => reload(),
        Key::DefaultBorder => now(vec![line, format!("[tiling] border {value}")]),
        Key::DefaultFloatingBorder => now(vec![line, format!("[floating] border {value}")]),
        Key::GapsInner => now(vec![line, format!("gaps inner all set {value}")]),
        Key::GapsOuter => now(vec![line, format!("gaps outer all set {value}")]),
        _ => now(vec![line]),
    }
}

/// Volta ao valor que o config tem antes do arquivo do app. `earlier` é o valor depois da diretiva, na forma
/// que o [`crate::file::Tweaks::set`] recebe (`5` para `gaps inner 5`), como o `session::earlier` o dá. Sem
/// ele, ou com uma lista do xkb que o app não escreveria, o valor certo só vem de um `reload`.
pub fn restore(key: Key, earlier: Option<&str>) -> Apply {
    let list = matches!(key, Key::Input(input) if input.is_list());
    earlier.filter(|value| !list || crate::keyboard::valid_list(value, true)).map_or_else(reload, |value| change(key, value))
}

/// O app_id já passou pelo [`crate::model::valid_app_id`].
pub fn add_float_rule(app_id: &str) -> Apply {
    let criterion = app_id_criterion(app_id);
    now(vec![
        format!("for_window [app_id=\"{criterion}\"] floating enable"),
        format!("[app_id=\"{criterion}\"] floating enable"),
    ])
}

/// O Sway não tem comando que apague um `for_window`.
pub fn remove_float_rule() -> Apply {
    reload()
}

/// Um comando com critério sem janela nenhuma aberta falha com o primeiro, e não é erro. O segundo é de um Sway
/// compilado sem o XWayland, que não tem janelas com `class`.
pub fn harmless(error: &str) -> bool {
    matches!(error, "No matching node." | "Token 'class' is not recognized")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ClientClass;

    fn now(commands: &[&str]) -> Apply {
        Apply { commands: commands.iter().map(|c| c.to_string()).collect(), reload: false }
    }

    #[test]
    fn borders_change_the_default_and_the_windows_already_open() {
        assert_eq!(change(Key::DefaultBorder, "pixel 2"), now(&["default_border pixel 2", "[tiling] border pixel 2"]));
        assert_eq!(
            change(Key::DefaultFloatingBorder, "none"),
            now(&["default_floating_border none", "[floating] border none"])
        );
    }

    #[test]
    fn gaps_change_the_default_and_every_workspace() {
        assert_eq!(change(Key::GapsInner, "8"), now(&["gaps inner 8", "gaps inner all set 8"]));
        assert_eq!(change(Key::GapsOuter, "-2"), now(&["gaps outer -2", "gaps outer all set -2"]));
    }

    #[test]
    fn the_other_settings_are_their_own_directive() {
        assert_eq!(change(Key::SmartGaps, "on"), now(&["smart_gaps on"]));
        assert_eq!(change(Key::HideEdgeBorders, "--i3 smart"), now(&["hide_edge_borders --i3 smart"]));
        assert_eq!(change(Key::FloatingModifier, "Mod4 normal"), now(&["floating_modifier Mod4 normal"]));
        assert_eq!(
            change(Key::ClientColor(ClientClass::Urgent), "#100000 #200000 #300000"),
            now(&["client.urgent #100000 #200000 #300000"])
        );
    }

    #[test]
    fn the_workspace_layout_needs_a_reload() {
        assert_eq!(change(Key::WorkspaceLayout, "tabbed"), Apply { commands: vec![], reload: true });
    }

    #[test]
    fn restoring_applies_the_earlier_value_or_reloads() {
        assert_eq!(restore(Key::SmartGaps, Some("off")), now(&["smart_gaps off"]));
        assert_eq!(restore(Key::SmartGaps, None), Apply { commands: vec![], reload: true });
    }

    #[test]
    fn a_float_rule_is_added_and_applied_to_open_windows() {
        assert_eq!(
            add_float_rule("org.x.Y"),
            now(&[r#"for_window [app_id="^org[.]x[.]Y$"] floating enable"#, r#"[app_id="^org[.]x[.]Y$"] floating enable"#])
        );
        assert_eq!(remove_float_rule(), Apply { commands: vec![], reload: true });
    }

    #[test]
    fn no_matching_window_is_not_a_failure() {
        assert!(harmless("No matching node."));
        assert!(harmless("Token 'class' is not recognized"));
        assert!(!harmless("Token 'bogus' is not recognized"));
        assert!(!harmless("Unknown/invalid command 'workspace_layout'"));
    }
}
