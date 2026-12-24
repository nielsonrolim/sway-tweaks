//! Gerar e ler o `40-sway-tweaks.conf`.
//!
//! O arquivo tem uma linha por ajuste que a pessoa escolheu no app, mesmo quando o valor é o padrão do Sway:
//! o config principal (o do Swaydesk, por exemplo) pode ter outro valor lido antes, e só a linha do app o
//! vence. "Restaurar" apaga a linha. Todo valor é conferido antes de virar linha, para nada de fora (um
//! app_id, uma cor) injetar outra diretiva.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{app_id_criterion, float_rule, key_of, valid_app_id, valid_name, ClientClass, Floating, Key};
use crate::opacity;
use crate::shortcuts::{self, Combo};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tweaks {
    values: BTreeMap<Key, String>,
    float_rules: BTreeSet<String>,
    opaque_apps: BTreeSet<String>,
    exec: Option<String>,
    shortcuts: BTreeMap<Combo, String>,
    /// A barra dos ajustes `Key::Bar`.
    bar_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid {
    pub key: Key,
    pub value: String,
}

pub const HEADER: &str = "# Written by Sway Tweaks: changes made here by hand are lost.\n\
# Put your own lines in a file read after this one.\n";

impl Tweaks {
    pub fn get(&self, key: Key) -> Option<&str> {
        self.values.get(&key).map(String::as_str)
    }

    /// Guarda o valor (o que vem depois do nome da diretiva, `pixel 2`, `8`, `#rrggbb …`) se ele for válido.
    pub fn set(&mut self, key: Key, value: &str) -> Result<(), Invalid> {
        if !valid(key, value) || (matches!(key, Key::Bar(_)) && self.bar_id.is_none()) {
            return Err(Invalid { key, value: value.into() });
        }
        self.values.insert(key, value.split_whitespace().collect::<Vec<_>>().join(" "));
        Ok(())
    }

    pub fn unset(&mut self, key: Key) {
        self.values.remove(&key);
    }

    /// A barra que os ajustes `Key::Bar` mudam: antes do primeiro deles.
    pub fn set_bar_id(&mut self, id: &str) -> Result<(), String> {
        if !crate::bar::valid_id(id) {
            return Err(id.into());
        }
        self.bar_id = Some(id.into());
        Ok(())
    }

    /// O id que está no arquivo: só com algum ajuste da barra.
    pub fn bar_id(&self) -> Option<&str> {
        self.bar_id.as_deref().filter(|_| self.bar_values().next().is_some())
    }

    pub fn clear_bar(&mut self) {
        self.values.retain(|key, _| !matches!(key, Key::Bar(_)));
        self.bar_id = None;
    }

    fn bar_values(&self) -> impl Iterator<Item = (crate::bar::Bar, &str)> {
        self.values.iter().filter_map(|(key, value)| match key {
            Key::Bar(bar) => Some((*bar, value.as_str())),
            _ => None,
        })
    }

    pub fn add_float_rule(&mut self, app_id: &str) -> Result<(), Invalid> {
        if !valid_app_id(app_id) {
            return Err(Invalid { key: Key::FloatRule, value: app_id.into() });
        }
        self.float_rules.insert(app_id.into());
        Ok(())
    }

    pub fn remove_float_rule(&mut self, app_id: &str) -> bool {
        self.float_rules.remove(app_id)
    }

    pub fn float_rules(&self) -> impl Iterator<Item = &str> {
        self.float_rules.iter().map(String::as_str)
    }

    /// O app_id ou a classe de um app que fica opaco.
    pub fn add_opaque_app(&mut self, name: &str) -> Result<(), Invalid> {
        if !valid_name(name) {
            return Err(Invalid { key: Key::OpaqueRule, value: name.into() });
        }
        self.opaque_apps.insert(name.into());
        Ok(())
    }

    pub fn remove_opaque_app(&mut self, name: &str) -> bool {
        self.opaque_apps.remove(name)
    }

    pub fn opaque_apps(&self) -> impl Iterator<Item = &str> {
        self.opaque_apps.iter().map(String::as_str)
    }

    /// A linha que inicia a organização automática no Sway puro (o `exec_line` do plano de
    /// [`crate::autotiling::plan`]).
    pub fn exec(&self) -> Option<&str> {
        self.exec.as_deref()
    }

    /// Só `exec <ferramenta>` de uma ferramenta de [`crate::autotiling::TOOLS`], sem argumentos.
    pub fn set_exec(&mut self, line: Option<&str>) -> Result<(), String> {
        match line {
            None => self.exec = None,
            Some(line) if known_exec(line) => self.exec = Some(line.split_whitespace().collect::<Vec<_>>().join(" ")),
            Some(line) => return Err(line.into()),
        }
        Ok(())
    }

    /// Um atalho novo, ou outro comando para a combinação que o app já tem.
    pub fn add_shortcut(&mut self, combo: Combo, command: &str) -> Result<(), String> {
        let command = command.trim();
        if !combo.usable() {
            return Err(combo.to_string());
        }
        shortcuts::check_command(command).map_err(|_| command.to_string())?;
        self.shortcuts.insert(combo, command.into());
        Ok(())
    }

    pub fn remove_shortcut(&mut self, combo: &Combo) -> bool {
        self.shortcuts.remove(combo).is_some()
    }

    pub fn shortcuts(&self) -> impl Iterator<Item = (&Combo, &str)> {
        self.shortcuts.iter().map(|(combo, command)| (combo, command.as_str()))
    }

    pub fn render(&self) -> String {
        let mut text = String::from(HEADER);
        for (key, value) in self.values.iter().filter(|(key, _)| !matches!(key, Key::WindowOpacity | Key::Bar(_))) {
            text.push_str(&line(*key, value));
            text.push('\n');
        }
        for app_id in &self.float_rules {
            text.push_str(&format!("for_window [app_id=\"{}\"] floating enable\n", app_id_criterion(app_id)));
        }
        for line in opacity::lines(self) {
            text.push_str(&line);
            text.push('\n');
        }
        for (combo, command) in &self.shortcuts {
            text.push_str(&shortcuts::line(combo, command));
            text.push('\n');
        }
        if let Some(id) = self.bar_id() {
            text.push_str(&format!("bar {id} {{\n"));
            for line in self.bar_values().flat_map(|(bar, value)| crate::bar::lines(bar, value)) {
                text.push_str(&format!("    {line}\n"));
            }
            text.push_str("}\n");
        }
        if let Some(line) = &self.exec {
            text.push_str(line);
            text.push('\n');
        }
        text
    }

    /// Lê o arquivo do app. Linha que o app não gravaria (comentário, outra diretiva, valor inválido) fica de
    /// fora.
    pub fn parse(text: &str) -> Tweaks {
        let mut tweaks = Tweaks::default();
        let mut in_bar = false;
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let mut words: Vec<String> = line.split_whitespace().map(String::from).collect();
            if let [bar, id, open] = words.as_slice() {
                if bar == "bar" && open == "{" {
                    in_bar = tweaks.set_bar_id(id).is_ok();
                    continue;
                }
            }
            if in_bar {
                in_bar = line != "}";
                words.insert(0, "bar".into());
                if let Some(key) = crate::bar::key(&words) {
                    let _ = tweaks.set(Key::Bar(key), &crate::bar::value(&words, key).unwrap_or_default());
                }
                continue;
            }
            if known_exec(line) {
                tweaks.exec = Some(words.join(" "));
                continue;
            }
            if let Some((combo, command)) = shortcuts::parse_line(line) {
                let _ = tweaks.add_shortcut(combo, &command);
                continue;
            }
            match key_of(&words) {
                Some(Key::FloatRule) => {
                    if let Some(rule) = float_rule(&words).filter(|r| r.floating == Floating::On) {
                        let _ = tweaks.add_float_rule(&rule.app_id);
                    }
                }
                Some(Key::WindowOpacity | Key::OpaqueRule) => opacity::read_line(&mut tweaks, &words),
                Some(Key::Bar(_)) => {}
                Some(key) => {
                    let skip = directive(key).split(' ').count();
                    if key == Key::GapsOuter && !words[1].eq_ignore_ascii_case("outer") {
                        continue;
                    }
                    let value = words[skip..].join(" ");
                    let list = matches!(key, Key::Input(input) if input.is_list());
                    let _ = tweaks.set(key, if list { value.trim_matches('"') } else { &value });
                }
                None => {}
            }
        }
        tweaks
    }
}

fn known_exec(line: &str) -> bool {
    matches!(line.split_whitespace().collect::<Vec<_>>().as_slice(),
             ["exec", tool, rest @ ..] if crate::autotiling::TOOLS.iter().any(|t| t.binary == *tool) && workspace_option(rest))
}

/// Nada, ou `-w` seguido só de números de áreas de trabalho.
fn workspace_option(rest: &[&str]) -> bool {
    match rest {
        [] => true,
        ["-w", numbers @ ..] => !numbers.is_empty() && numbers.iter().all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())),
        _ => false,
    }
}

/// A linha de um ajuste, no arquivo e no `swaymsg`.
pub(crate) fn line(key: Key, value: &str) -> String {
    match key {
        Key::Input(input) if input.is_list() => format!("{} \"{value}\"", input.directive()),
        _ => format!("{} {value}", directive(key)),
    }
}

/// O começo da linha de cada ajuste.
pub(crate) fn directive(key: Key) -> String {
    match key {
        Key::DefaultBorder => "default_border",
        Key::DefaultFloatingBorder => "default_floating_border",
        Key::HideEdgeBorders => "hide_edge_borders",
        Key::SmartBorders => "smart_borders",
        Key::GapsInner => "gaps inner",
        Key::GapsOuter => "gaps outer",
        Key::SmartGaps => "smart_gaps",
        Key::FocusFollowsMouse => "focus_follows_mouse",
        Key::MouseWarping => "mouse_warping",
        Key::FocusOnWindowActivation => "focus_on_window_activation",
        Key::FloatingModifier => "floating_modifier",
        Key::WorkspaceLayout => "workspace_layout",
        Key::WorkspaceAutoBackAndForth => "workspace_auto_back_and_forth",
        Key::ClientColor(ClientClass::Focused) => "client.focused",
        Key::ClientColor(ClientClass::FocusedInactive) => "client.focused_inactive",
        Key::ClientColor(ClientClass::Unfocused) => "client.unfocused",
        Key::ClientColor(ClientClass::Urgent) => "client.urgent",
        Key::FloatRule | Key::WindowOpacity | Key::OpaqueRule => "for_window",
        Key::Input(input) => input.directive(),
        Key::Bar(bar) => bar.name(),
    }
    .into()
}

fn number_in(word: &str, range: std::ops::RangeInclusive<i32>) -> bool {
    word.parse::<i32>().is_ok_and(|n| range.contains(&n))
}

pub(crate) fn colour(word: &str) -> bool {
    word.strip_prefix('#')
        .is_some_and(|hex| matches!(hex.len(), 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Cada valor só pode ter as palavras que a diretiva aceita: nada de `,`, `;`, quebra de linha ou outra
/// diretiva.
fn valid(key: Key, value: &str) -> bool {
    let words: Vec<&str> = value.split_whitespace().collect();
    if value.contains(['\n', '\r']) {
        return false;
    }
    let one_of = |choices: &[&str]| matches!(words.as_slice(), [w] if choices.contains(w));
    match key {
        Key::DefaultBorder | Key::DefaultFloatingBorder => match words.as_slice() {
            ["none"] | ["normal"] | ["pixel"] => true,
            ["normal" | "pixel", n] => number_in(n, 0..=100),
            _ => false,
        },
        Key::HideEdgeBorders => {
            let rest = words.strip_prefix(&["--i3"]).unwrap_or(&words);
            matches!(rest, [w] if ["none", "vertical", "horizontal", "both", "smart", "smart_no_gaps"].contains(w))
        }
        Key::SmartBorders => one_of(&["on", "off", "no_gaps"]),
        Key::SmartGaps => one_of(&["on", "off", "inverse_outer"]),
        Key::GapsInner => matches!(words.as_slice(), [n] if number_in(n, 0..=500)),
        Key::GapsOuter => matches!(words.as_slice(), [n] if number_in(n, -500..=500)),
        Key::FocusFollowsMouse => one_of(&["yes", "no", "always"]),
        Key::MouseWarping => one_of(&["output", "container", "none"]),
        Key::FocusOnWindowActivation => one_of(&["smart", "urgent", "focus", "none"]),
        Key::FloatingModifier => match words.as_slice() {
            ["none"] => true,
            [m] => ["Mod1", "Mod4", "Alt", "Super", "Ctrl", "Control", "Shift"].contains(m),
            [m, mode] => {
                ["Mod1", "Mod4", "Alt", "Super", "Ctrl", "Control", "Shift"].contains(m)
                    && ["normal", "inverse"].contains(mode)
            }
            _ => false,
        },
        Key::WorkspaceLayout => one_of(&["default", "stacking", "tabbed"]),
        Key::WorkspaceAutoBackAndForth => one_of(&["yes", "no"]),
        Key::ClientColor(_) => (3..=5).contains(&words.len()) && words.iter().all(|w| colour(w)),
        Key::WindowOpacity => matches!(words.as_slice(), [n] if n.parse().is_ok_and(|n: u8| opacity::RANGE.contains(&n))),
        Key::FloatRule | Key::OpaqueRule => false,
        Key::Input(input) => crate::input::valid(input, &words),
        Key::Bar(bar) => crate::bar::valid(bar, &words),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(t: &mut Tweaks, key: Key, value: &str) {
        t.set(key, value).unwrap_or_else(|e| panic!("{e:?}"));
    }

    #[test]
    fn an_empty_file_is_only_the_header() {
        assert_eq!(Tweaks::default().render(), HEADER);
    }

    #[test]
    fn each_setting_becomes_its_directive_in_a_fixed_order() {
        let mut t = Tweaks::default();
        set(&mut t, Key::WorkspaceLayout, "tabbed");
        set(&mut t, Key::GapsOuter, "4");
        set(&mut t, Key::GapsInner, "8");
        set(&mut t, Key::DefaultBorder, "pixel 2");
        set(&mut t, Key::ClientColor(ClientClass::Focused), "#112233 #445566 #ffffff #778899 #aabbccdd");
        t.add_float_rule("org.gnome.Calculator").unwrap();
        t.add_float_rule("pavucontrol").unwrap();
        assert_eq!(
            t.render(),
            format!(
                "{HEADER}default_border pixel 2\ngaps inner 8\ngaps outer 4\nworkspace_layout tabbed\n\
                 client.focused #112233 #445566 #ffffff #778899 #aabbccdd\n\
                 for_window [app_id=\"^org[.]gnome[.]Calculator$\"] floating enable\n\
                 for_window [app_id=\"^pavucontrol$\"] floating enable\n"
            )
        );
    }

    #[test]
    fn what_was_rendered_reads_back_the_same() {
        let mut t = Tweaks::default();
        set(&mut t, Key::DefaultFloatingBorder, "normal 3");
        set(&mut t, Key::HideEdgeBorders, "--i3 smart");
        set(&mut t, Key::SmartBorders, "no_gaps");
        set(&mut t, Key::SmartGaps, "inverse_outer");
        set(&mut t, Key::FocusFollowsMouse, "always");
        set(&mut t, Key::MouseWarping, "container");
        set(&mut t, Key::FocusOnWindowActivation, "focus");
        set(&mut t, Key::FloatingModifier, "Mod4 inverse");
        set(&mut t, Key::WorkspaceAutoBackAndForth, "yes");
        assert_eq!(t.clone().set(Key::FloatingModifier, "Mod1"), Ok(()));
        set(&mut t, Key::GapsOuter, "-2");
        set(&mut t, Key::ClientColor(ClientClass::Urgent), "#100000 #200000 #300000");
        t.add_float_rule("foo-bar_baz.1").unwrap();
        assert_eq!(Tweaks::parse(&t.render()), t);
    }

    #[test]
    fn parsing_skips_comments_and_lines_the_app_does_not_manage() {
        let text = "# comentário\n\n  default_border pixel 1  \nbindsym $mod+x kill\ngaps   inner   6\n";
        let mut want = Tweaks::default();
        set(&mut want, Key::DefaultBorder, "pixel 1");
        set(&mut want, Key::GapsInner, "6");
        assert_eq!(Tweaks::parse(text), want);
    }

    #[test]
    fn parsing_drops_a_line_with_an_invalid_value() {
        assert_eq!(Tweaks::parse("default_border pixel lots\nfocus_follows_mouse maybe\n"), Tweaks::default());
    }

    #[test]
    fn unset_removes_the_line() {
        let mut t = Tweaks::default();
        set(&mut t, Key::SmartGaps, "on");
        t.unset(Key::SmartGaps);
        assert_eq!(t.get(Key::SmartGaps), None);
        assert_eq!(t.render(), HEADER);
    }

    #[test]
    fn a_setting_equal_to_the_sway_default_is_still_written() {
        let mut t = Tweaks::default();
        set(&mut t, Key::DefaultBorder, "normal 2");
        assert_eq!(t.get(Key::DefaultBorder), Some("normal 2"));
    }

    #[test]
    fn values_that_would_inject_directives_or_are_out_of_range_are_refused() {
        let mut t = Tweaks::default();
        for (key, value) in [
            (Key::DefaultBorder, "pixel 2\nexec rm -rf ~"),
            (Key::DefaultBorder, "pixel 2; exec foo"),
            (Key::DefaultBorder, "pixel 2, exec foo"),
            (Key::DefaultBorder, "pixel -1"),
            (Key::DefaultBorder, "thick"),
            (Key::HideEdgeBorders, "--i3"),
            (Key::SmartBorders, "yes"),
            (Key::GapsInner, "-1"),
            (Key::GapsInner, "8 exec foo"),
            (Key::GapsOuter, "10000"),
            (Key::FocusFollowsMouse, ""),
            (Key::FloatingModifier, "$mod normal"),
            (Key::FloatingModifier, "Mod4 sideways"),
            (Key::WorkspaceLayout, "spiral"),
            (Key::ClientColor(ClientClass::Focused), "#112233 #445566"),
            (Key::ClientColor(ClientClass::Focused), "#112233 #445566 red"),
            (Key::ClientColor(ClientClass::Focused), "#112233 #445566 #778899 #aabbcc #ddeeff #000000"),
            (Key::FloatRule, "pavucontrol"),
        ] {
            assert_eq!(t.set(key, value), Err(Invalid { key, value: value.into() }), "{value:?}");
        }
        assert_eq!(t, Tweaks::default());
        for app_id in ["", "a\"] exec foo; [app_id=\"b", "a b", "a]", "a\nb", "a,b", "a;b"] {
            assert!(t.add_float_rule(app_id).is_err(), "{app_id:?}");
        }
        assert_eq!(t.render(), HEADER);
    }

    #[test]
    fn the_auto_tiling_line_comes_last_and_reads_back() {
        let mut t = Tweaks::default();
        t.add_float_rule("x").unwrap();
        t.set_exec(Some("exec  autotiling\n")).unwrap();
        assert_eq!(t.exec(), Some("exec autotiling"));
        assert!(t.render().ends_with("floating enable\nexec autotiling\n"), "{}", t.render());
        assert_eq!(Tweaks::parse(&t.render()), t);
        t.set_exec(None).unwrap();
        assert_eq!(t.exec(), None);
        t.set_exec(Some("exec autotiling -w 1 3")).unwrap();
        assert_eq!(Tweaks::parse(&t.render()), t);
        for bad in ["exec autotiling -w", "exec autotiling -w x", "exec autotiling -w 1; reboot", "exec autotiling --limit 2"] {
            assert!(t.set_exec(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_the_known_tools_can_be_an_exec_line() {
        let mut t = Tweaks::default();
        for line in ["exec foot", "exec autotiling; exec foot", "exec autotiling --x", "exec_always autotiling", "autotiling"] {
            assert!(t.set_exec(Some(line)).is_err(), "{line}");
        }
        assert_eq!(Tweaks::parse("exec foot\nexec_always autotiling\n"), Tweaks::default());
    }

    #[test]
    fn float_rules_are_a_set() {
        let mut t = Tweaks::default();
        t.add_float_rule("x").unwrap();
        t.add_float_rule("x").unwrap();
        assert_eq!(t.float_rules().collect::<Vec<_>>(), ["x"]);
        assert!(t.remove_float_rule("x"));
        assert!(!t.remove_float_rule("x"));
    }

    #[test]
    fn every_rendered_line_is_recognised_by_the_model() {
        let mut t = Tweaks::default();
        set(&mut t, Key::GapsOuter, "3");
        t.add_float_rule("x").unwrap();
        for line in t.render().lines().filter(|l| !l.starts_with('#')) {
            let words: Vec<String> = line.split_whitespace().map(String::from).collect();
            assert!(key_of(&words).is_some(), "{line}");
        }
    }
}
