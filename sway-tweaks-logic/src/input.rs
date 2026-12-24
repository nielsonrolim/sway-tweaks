//! Os ajustes de entrada: mouse, touchpad e o cursor parado (`input type:… <chave>` e `seat * hide_cursor`).
//!
//! A Central do Swaydesk grava algumas chaves (layout, aceleração, rolagem natural…) no `80-input.conf`: o app só mostra
//! os controles delas quando ela não está instalada. No Sway, a última linha lida vence: um `input *` depois do nosso arquivo troca também o que está
//! em `type:pointer` e `type:touchpad`. Um bloco de um dispositivo só (`input 1:2:Nome`) fica de fora: o config não
//! diz de que tipo ele é.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Input {
    MouseScrollFactor,
    MouseAccelProfile,
    MouseMiddleEmulation,
    TouchpadScrollFactor,
    TouchpadScrollMethod,
    TouchpadClickMethod,
    TouchpadTapButtonMap,
    TouchpadDrag,
    TouchpadDragLock,
    TouchpadEvents,
    /// Esconder o cursor parado, em milissegundos (0: nunca).
    HideCursor,
    HideCursorTyping,
    /// Os três do teclado são listas; o layout e a variante andam juntos ([`crate::keyboard`]).
    KeyboardLayout,
    KeyboardVariant,
    KeyboardOptions,
    RepeatDelay,
    RepeatRate,
    MouseSpeed,
    MouseNaturalScroll,
    MouseLeftHanded,
    TouchpadSpeed,
    TouchpadNaturalScroll,
    TouchpadTap,
    TouchpadWhileTyping,
}

pub const ALL: [Input; 24] = [
    Input::MouseScrollFactor,
    Input::MouseAccelProfile,
    Input::MouseMiddleEmulation,
    Input::TouchpadScrollFactor,
    Input::TouchpadScrollMethod,
    Input::TouchpadClickMethod,
    Input::TouchpadTapButtonMap,
    Input::TouchpadDrag,
    Input::TouchpadDragLock,
    Input::TouchpadEvents,
    Input::HideCursor,
    Input::HideCursorTyping,
    Input::KeyboardLayout,
    Input::KeyboardVariant,
    Input::KeyboardOptions,
    Input::RepeatDelay,
    Input::RepeatRate,
    Input::MouseSpeed,
    Input::MouseNaturalScroll,
    Input::MouseLeftHanded,
    Input::TouchpadSpeed,
    Input::TouchpadNaturalScroll,
    Input::TouchpadTap,
    Input::TouchpadWhileTyping,
];

impl Input {
    /// O começo da linha que o app grava.
    pub fn directive(self) -> &'static str {
        match self {
            Input::MouseScrollFactor => "input type:pointer scroll_factor",
            Input::MouseAccelProfile => "input type:pointer accel_profile",
            Input::MouseMiddleEmulation => "input type:pointer middle_emulation",
            Input::TouchpadScrollFactor => "input type:touchpad scroll_factor",
            Input::TouchpadScrollMethod => "input type:touchpad scroll_method",
            Input::TouchpadClickMethod => "input type:touchpad click_method",
            Input::TouchpadTapButtonMap => "input type:touchpad tap_button_map",
            Input::TouchpadDrag => "input type:touchpad drag",
            Input::TouchpadDragLock => "input type:touchpad drag_lock",
            Input::TouchpadEvents => "input type:touchpad events",
            Input::HideCursor => "seat * hide_cursor",
            Input::HideCursorTyping => "seat * hide_cursor when-typing",
            Input::KeyboardLayout => "input type:keyboard xkb_layout",
            Input::KeyboardVariant => "input type:keyboard xkb_variant",
            Input::KeyboardOptions => "input type:keyboard xkb_options",
            Input::RepeatDelay => "input type:keyboard repeat_delay",
            Input::RepeatRate => "input type:keyboard repeat_rate",
            Input::MouseSpeed => "input type:pointer pointer_accel",
            Input::MouseNaturalScroll => "input type:pointer natural_scroll",
            Input::MouseLeftHanded => "input type:pointer left_handed",
            Input::TouchpadSpeed => "input type:touchpad pointer_accel",
            Input::TouchpadNaturalScroll => "input type:touchpad natural_scroll",
            Input::TouchpadTap => "input type:touchpad tap",
            Input::TouchpadWhileTyping => "input type:touchpad dwt",
        }
    }

    /// Uma lista do xkb: vai entre aspas, porque no `swaymsg` a vírgula separa comandos.
    pub fn is_list(self) -> bool {
        matches!(self, Input::KeyboardLayout | Input::KeyboardVariant | Input::KeyboardOptions)
    }

    /// O valor escrito na diretiva, se ela mudar este ajuste.
    fn written(self, words: &[String]) -> Option<&str> {
        let ours: Vec<&str> = self.directive().split(' ').collect();
        let value = words.get(ours.len())?;
        // O alvo: o `*` vale para todos, e o seat0 é o de sempre
        let target = &words[1];
        let reaches = target == ours[1] || target == "*" || (ours[0] == "seat" && target == "seat0");
        let same = |i: usize| words[i].eq_ignore_ascii_case(ours[i]);
        let typing = value.eq_ignore_ascii_case("when-typing");
        (reaches && same(0) && (2..ours.len()).all(same) && !typing).then_some(value.as_str())
    }
}

/// Os ajustes que uma diretiva muda: um `input *` pode mudar o do mouse e o do touchpad.
pub fn keys(words: &[String]) -> Vec<Input> {
    ALL.into_iter().filter(|key| key.written(words).is_some()).collect()
}

/// O valor que a diretiva dá ao ajuste, na forma que o app grava (`on` vira `enabled`).
pub fn value(words: &[String], key: Input) -> Option<String> {
    if key.is_list() {
        // Sem aspas no config, o leitor separa a vírgula. As variantes têm maiúsculas
        key.written(words)?;
        return Some(words[key.directive().split(' ').count()..].concat());
    }
    let value = key.written(words)?.to_ascii_lowercase();
    let on = matches!(value.as_str(), "1" | "yes" | "on" | "true" | "enable" | "enabled" | "active");
    Some(match key {
        Input::TouchpadDragLock if value == "enabled_sticky" => value,
        Input::MouseMiddleEmulation | Input::TouchpadDrag | Input::TouchpadDragLock | Input::MouseNaturalScroll
        | Input::MouseLeftHanded | Input::TouchpadNaturalScroll | Input::TouchpadTap | Input::TouchpadWhileTyping => {
            if on { "enabled" } else { "disabled" }.into()
        }
        Input::HideCursorTyping => if on { "enable" } else { "disable" }.into(),
        _ => value,
    })
}

pub fn valid(key: Input, words: &[&str]) -> bool {
    if key.is_list() {
        // `"us exec"` são duas palavras; nenhuma é a lista vazia
        return words.len() < 2 && crate::keyboard::valid_list(words.first().unwrap_or(&""), key != Input::KeyboardLayout);
    }
    let [word] = words else { return false };
    match key {
        Input::KeyboardLayout | Input::KeyboardVariant | Input::KeyboardOptions => false,
        Input::RepeatDelay => word.parse::<u32>().is_ok_and(|n| (100..=2000).contains(&n)),
        // Zero desligaria a repetição
        Input::RepeatRate => word.parse::<u32>().is_ok_and(|n| (1..=100).contains(&n)),
        Input::MouseSpeed | Input::TouchpadSpeed => {
            word.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-'))
                && word.parse::<f32>().is_ok_and(|n| (-1.0..=1.0).contains(&n))
        }
        // Zero deixaria a rolagem parada
        Input::MouseScrollFactor | Input::TouchpadScrollFactor => {
            word.chars().all(|c| c.is_ascii_digit() || c == '.')
                && word.parse::<f32>().is_ok_and(|n| (0.1..=10.0).contains(&n))
        }
        Input::MouseAccelProfile => ["flat", "adaptive"].contains(word),
        Input::MouseMiddleEmulation | Input::TouchpadDrag | Input::TouchpadDragLock | Input::MouseNaturalScroll
        | Input::MouseLeftHanded | Input::TouchpadNaturalScroll | Input::TouchpadTap | Input::TouchpadWhileTyping => {
            ["enabled", "disabled"].contains(word)
        }
        Input::TouchpadScrollMethod => ["two_finger", "edge", "none"].contains(word),
        Input::TouchpadClickMethod => ["button_areas", "clickfinger", "none"].contains(word),
        Input::TouchpadTapButtonMap => ["lrm", "lmr"].contains(word),
        // `disabled` deixaria um notebook sem ponteiro: fora do app
        Input::TouchpadEvents => ["enabled", "disabled_on_external_mouse"].contains(word),
        // O Sway sobe para 100 o que for menor
        Input::HideCursor => word.parse::<u32>().is_ok_and(|n| n == 0 || (100..=600_000).contains(&n)),
        Input::HideCursorTyping => ["enable", "disable"].contains(word),
    }
}

/// O número da tela, com `digits` casas, como o Sway o guarda: vezes `scale`. O passo quebrado acumula erro, então o valor
/// vai para a casa que a tela mostra
pub fn config_number(shown: f64, digits: u32, scale: f64) -> String {
    let step = 10f64.powi(digits as i32);
    // Multiplica antes de dividir: 161 / 10 * 1000 daria 16100.000000000002
    ((shown * step).round() * scale / step).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::{change, restore, Apply};
    use crate::file::{Tweaks, HEADER};
    use crate::model::Key;
    use crate::reader::{conflicts, Directive};
    use crate::session::earlier;
    use std::path::{Path, PathBuf};

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(String::from).collect()
    }

    fn read(line: &str, key: Input) -> Option<String> {
        value(&words(line), key)
    }

    fn at(file: &str, line: usize, text: &str) -> Directive {
        Directive { file: PathBuf::from(file), line, words: words(text) }
    }

    /// Um valor bom de cada ajuste.
    fn good(key: Input) -> &'static str {
        match key {
            Input::MouseScrollFactor | Input::TouchpadScrollFactor => "1.5",
            Input::MouseAccelProfile => "flat",
            Input::TouchpadScrollMethod => "two_finger",
            Input::TouchpadClickMethod => "clickfinger",
            Input::TouchpadTapButtonMap => "lmr",
            Input::TouchpadEvents => "disabled_on_external_mouse",
            Input::HideCursor => "3000",
            Input::KeyboardLayout => "br,us",
            Input::KeyboardVariant => ",intl",
            Input::KeyboardOptions => "caps:escape,compose:ralt",
            Input::RepeatDelay => "300",
            Input::RepeatRate => "40",
            Input::MouseSpeed | Input::TouchpadSpeed => "-0.5",
            Input::MouseMiddleEmulation | Input::TouchpadDrag | Input::TouchpadDragLock | Input::MouseNaturalScroll
            | Input::MouseLeftHanded | Input::TouchpadNaturalScroll | Input::TouchpadTap | Input::TouchpadWhileTyping => "enabled",
            Input::HideCursorTyping => "enable",
        }
    }

    #[test]
    fn each_setting_is_written_applied_and_read_back() {
        let mut all = Tweaks::default();
        for key in ALL {
            let mut t = Tweaks::default();
            t.set(Key::Input(key), good(key)).unwrap();
            let line = crate::file::line(Key::Input(key), good(key));
            assert_eq!(t.render(), format!("{HEADER}{line}\n"));
            assert_eq!(Tweaks::parse(&t.render()), t, "{line}");
            assert_eq!(keys(&words(&line)), [key], "{line}");
            assert_eq!(change(Key::Input(key), good(key)), Apply { commands: vec![line], reload: false });
            all.set(Key::Input(key), good(key)).unwrap();
        }
        assert_eq!(Tweaks::parse(&all.render()), all);
    }

    #[test]
    fn the_lines_are_the_ones_sway_reads() {
        assert_eq!(Input::MouseScrollFactor.directive(), "input type:pointer scroll_factor");
        assert_eq!(Input::TouchpadScrollFactor.directive(), "input type:touchpad scroll_factor");
        assert_eq!(Input::TouchpadDragLock.directive(), "input type:touchpad drag_lock");
        assert_eq!(Input::HideCursor.directive(), "seat * hide_cursor");
        assert_eq!(Input::HideCursorTyping.directive(), "seat * hide_cursor when-typing");
    }

    #[test]
    fn a_wildcard_changes_both_kinds_and_a_single_device_none() {
        assert_eq!(keys(&words("input * scroll_factor 2")), [Input::MouseScrollFactor, Input::TouchpadScrollFactor]);
        assert_eq!(keys(&words("INPUT * Accel_Profile flat")), [Input::MouseAccelProfile]);
        for line in ["input 1:2:Mouse scroll_factor 2", "input type:keyboard scroll_factor 2", "input type:keyboard pointer_accel 1", "input type:pointer tap on", "input type:pointer", "seat * cursor hide", "seat *", "output * scale 2"] {
            assert_eq!(keys(&words(line)), [], "{line}");
        }
    }

    #[test]
    fn the_idle_cursor_and_the_typing_cursor_are_two_settings() {
        assert_eq!(keys(&words("seat seat0 hide_cursor 500")), [Input::HideCursor]);
        assert_eq!(keys(&words("seat * hide_cursor when-typing enable")), [Input::HideCursorTyping]);
        assert_eq!(read("seat * hide_cursor when-typing yes", Input::HideCursorTyping).as_deref(), Some("enable"));
        assert_eq!(read("seat * hide_cursor when-typing yes", Input::HideCursor), None);
    }

    #[test]
    fn values_come_in_the_form_the_app_writes() {
        for (text, want) in [("on", "enabled"), ("Yes", "enabled"), ("1", "enabled"), ("disable", "disabled"), ("whatever", "disabled")] {
            assert_eq!(read(&format!("input * drag {text}"), Input::TouchpadDrag).as_deref(), Some(want), "{text}");
        }
        // O do Sway 1.11 volta inteiro ao restaurar
        assert_eq!(read("input * drag_lock enabled_sticky", Input::TouchpadDragLock).as_deref(), Some("enabled_sticky"));
        assert_eq!(read("input type:touchpad click_method ClickFinger", Input::TouchpadClickMethod).as_deref(), Some("clickfinger"));
        assert_eq!(read("input type:touchpad scroll_factor 0.5", Input::MouseScrollFactor), None);
        assert_eq!(read("input type:pointer scroll_factor", Input::MouseScrollFactor), None);
    }

    #[test]
    fn wrong_values_never_become_a_line() {
        let mut t = Tweaks::default();
        for (key, value) in [
            (Input::MouseScrollFactor, "-1"), (Input::MouseScrollFactor, "0"), (Input::MouseScrollFactor, "11"),
            (Input::MouseScrollFactor, "nan"), (Input::MouseScrollFactor, "inf"), (Input::MouseScrollFactor, "1e0"),
            (Input::MouseScrollFactor, "1,5"), (Input::MouseScrollFactor, "."), (Input::MouseAccelProfile, "custom"),
            (Input::MouseMiddleEmulation, "toggle"), (Input::TouchpadEvents, "toggle"), (Input::TouchpadEvents, "disabled"),
            (Input::TouchpadScrollMethod, "on_button_down"), (Input::HideCursor, "50"), (Input::HideCursor, "-1"),
            (Input::HideCursor, "99999999"), (Input::HideCursorTyping, "enabled"), (Input::TouchpadDrag, "enabled; exec foo"),
            (Input::TouchpadDrag, "enabled\nexec foo"), (Input::TouchpadDrag, ""), (Input::MouseSpeed, "1.5"), (Input::MouseSpeed, "nan"),
            (Input::TouchpadSpeed, "-"), (Input::RepeatDelay, "50"), (Input::RepeatRate, "0"), (Input::TouchpadTap, "toggle"),
        ] {
            assert!(t.set(Key::Input(key), value).is_err(), "{key:?} {value:?}");
        }
        assert_eq!(t.render(), HEADER);
        assert!(t.set(Key::Input(Input::HideCursor), "0").is_ok());
    }

    #[test]
    fn a_later_wildcard_wins_over_our_line_and_an_earlier_one_is_the_value_to_restore() {
        let ours = Path::new("/c/40-sway-tweaks.conf");
        let dirs = [
            at("/c/config", 1, "input * scroll_factor 0.5"),
            at("/c/config", 2, "include /c/40-sway-tweaks.conf"),
            at("/c/40-sway-tweaks.conf", 3, "input type:pointer scroll_factor 2"),
            at("/c/config", 3, "input * scroll_factor 3"),
        ];
        let found: Vec<(Key, usize)> = conflicts(&dirs, ours).iter().map(|c| (c.key, c.line)).collect();
        assert_eq!(found, [(Key::Input(Input::MouseScrollFactor), 3), (Key::Input(Input::TouchpadScrollFactor), 3)]);
        let before = earlier(&dirs, ours, Key::Input(Input::TouchpadScrollFactor));
        assert_eq!(before.as_deref(), Some("0.5"));
        assert_eq!(
            restore(Key::Input(Input::TouchpadScrollFactor), before.as_deref()),
            Apply { commands: vec!["input type:touchpad scroll_factor 0.5".into()], reload: false }
        );
    }

    #[test]
    fn our_file_never_takes_a_wildcard_line() {
        assert_eq!(Tweaks::parse("input * scroll_factor 2\ninput type:pointer { \nseat seat0 hide_cursor 500\n"), Tweaks::default());
    }

    #[test]
    fn every_number_of_the_screen_is_a_value_the_file_takes() {
        assert_eq!(config_number(16.1, 1, 1000.0), "16100");
        assert_eq!(config_number(1.1000000000000001, 2, 1.0), "1.1");
        for (key, digits, scale, range) in [(Input::HideCursor, 1, 1000.0, 1..=6000), (Input::MouseScrollFactor, 2, 1.0, 10..=1000)] {
            for n in range {
                let text = config_number(f64::from(n) / 10f64.powi(digits as i32), digits, scale);
                assert!(Tweaks::default().set(Key::Input(key), &text).is_ok(), "{key:?} {text}");
            }
        }
    }
}
