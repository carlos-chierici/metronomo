//! Atalhos de teclado tratados antes do passe do egui (`raw_input_hook`).
//!
//! A tecla consumida sai de `raw_input.events` — a pressão, as repetições e a liberação,
//! mesmo quando chegam em quadros seguintes —, então não chega aos widgets (Espaço não
//! aciona o botão focado; ↑/↓ não movem o foco). Os atalhos ficam suspensos com um campo
//! de texto focado, um diálogo modal aberto ou uma lista suspensa aberta.

use application::AppAction;
use domain::PlaybackMode;
use egui::{Event, Key, Modifiers, RawInput};

#[derive(Clone, Debug, PartialEq)]
pub enum Shortcut {
    Action(AppAction),
    ToggleCompact,
}

/// Os atalhos valem neste quadro?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Active,
    /// Campo de texto focado, diálogo aberto ou lista suspensa/popup aberto (Timbre…): as
    /// teclas seguem para os widgets.
    Suspended,
}

impl Gate {
    /// Regra única (RF-28): suspensos com texto focado, diálogo modal ou popup aberto.
    pub fn of(text_focused: bool, modal_open: bool, popup_open: bool) -> Self {
        if text_focused || modal_open || popup_open {
            Self::Suspended
        } else {
            Self::Active
        }
    }
}

/// Uma linha da lista de atalhos de Configurações (fonte única).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortcutHelp {
    pub keys: &'static str,
    /// Descrição (lista de Configurações).
    pub action: &'static str,
}

/// Atalhos na ordem em que aparecem (o mapeamento fica em [`ShortcutMap::bind`]).
pub const HELP: [ShortcutHelp; 7] = [
    ShortcutHelp {
        keys: "Espaço",
        action: "Iniciar / parar",
    },
    ShortcutHelp {
        keys: "T",
        action: "Tap tempo",
    },
    ShortcutHelp {
        keys: "↑ / ↓",
        action: "±1 BPM",
    },
    ShortcutHelp {
        keys: "Shift + ↑ / ↓",
        action: "±5 BPM",
    },
    ShortcutHelp {
        keys: "1 – 9",
        action: "Numerador do compasso",
    },
    ShortcutHelp {
        keys: "PgUp / PgDn",
        action: "Item anterior / próximo do setlist",
    },
    ShortcutHelp {
        keys: "Ctrl + M",
        action: "Modo compacto",
    },
];

/// Quando os atalhos não valem (texto da tela Configurações).
pub const SUSPENDED_NOTE: &str = "Os atalhos ficam inativos enquanto um campo de texto tem foco, \
                                  um diálogo está aberto ou uma lista suspensa está aberta.";

/// Atalho reconhecido e se a repetição automática do teclado repete a ação.
struct Binding {
    shortcut: Shortcut,
    repeats: bool,
}

impl Binding {
    fn once(action: AppAction) -> Self {
        Self {
            shortcut: Shortcut::Action(action),
            repeats: false,
        }
    }
}

fn digit(key: Key) -> Option<u8> {
    let n = match key {
        Key::Num1 => 1,
        Key::Num2 => 2,
        Key::Num3 => 3,
        Key::Num4 => 4,
        Key::Num5 => 5,
        Key::Num6 => 6,
        Key::Num7 => 7,
        Key::Num8 => 8,
        Key::Num9 => 9,
        _ => return None,
    };
    Some(n)
}

/// Mapa de atalhos com o estado das teclas consumidas e ainda seguradas.
#[derive(Debug, Default)]
pub struct ShortcutMap {
    held: Vec<Key>,
}

impl ShortcutMap {
    fn bind(key: Key, modifiers: Modifiers, mode_hint: Option<PlaybackMode>) -> Option<Binding> {
        let command = modifiers.ctrl || modifiers.command;
        if key == Key::M && command && !modifiers.alt {
            return Some(Binding {
                shortcut: Shortcut::ToggleCompact,
                repeats: false,
            });
        }
        if command || modifiers.alt {
            return None;
        }
        let nudge = if modifiers.shift { 5 } else { 1 };
        let binding = match key {
            Key::Space => Binding::once(AppAction::TogglePlay(mode_hint)),
            Key::T => Binding::once(AppAction::Tap),
            Key::ArrowUp | Key::ArrowDown => Binding {
                shortcut: Shortcut::Action(AppAction::NudgeBpm(if key == Key::ArrowUp {
                    nudge
                } else {
                    -nudge
                })),
                repeats: true,
            },
            Key::PageUp => Binding::once(AppAction::StepItem(-1)),
            Key::PageDown => Binding::once(AppAction::StepItem(1)),
            k => Binding::once(AppAction::SetNumerator(digit(k)?)),
        };
        Some(binding)
    }

    fn release(&mut self, key: Key) -> bool {
        match self.held.iter().position(|k| *k == key) {
            Some(i) => {
                self.held.swap_remove(i);
                true
            }
            None => false,
        }
    }

    /// Trata uma pressão: devolve (consumida, atalho a executar).
    fn press(
        &mut self,
        key: Key,
        repeat: bool,
        modifiers: Modifiers,
        gate: Gate,
        mode_hint: Option<PlaybackMode>,
    ) -> (bool, Option<Shortcut>) {
        let held = self.held.contains(&key);
        let binding = (gate == Gate::Active)
            .then(|| Self::bind(key, modifiers, mode_hint))
            .flatten();
        match binding {
            Some(b) => {
                if !held {
                    self.held.push(key);
                }
                let fire = !repeat || b.repeats;
                (true, fire.then_some(b.shortcut))
            }
            // Repetição de uma tecla já consumida (mesmo com o atalho suspenso depois).
            None => (held, None),
        }
    }

    /// Extrai os atalhos e remove do `raw_input` as teclas consumidas.
    pub fn extract(
        &mut self,
        raw: &mut RawInput,
        gate: Gate,
        mode_hint: Option<PlaybackMode>,
    ) -> Vec<Shortcut> {
        let mut found = Vec::new();
        raw.events.retain(|event| match event {
            Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } => {
                let (consumed, shortcut) = self.press(*key, *repeat, *modifiers, gate, mode_hint);
                found.extend(shortcut);
                !consumed
            }
            Event::Key {
                key,
                pressed: false,
                ..
            } => !self.release(*key),
            Event::WindowFocused(false) => {
                // Sem foco, as liberações não chegam: esquece as teclas seguradas.
                self.held.clear();
                true
            }
            _ => true,
        });
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_event(key: Key, pressed: bool, repeat: bool, shift: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat,
            modifiers: Modifiers {
                shift,
                ..Default::default()
            },
        }
    }

    fn press(key: Key) -> Event {
        key_event(key, true, false, false)
    }

    fn raw(events: Vec<Event>) -> RawInput {
        RawInput {
            events,
            ..Default::default()
        }
    }

    #[test]
    fn consumes_shortcuts_and_keeps_others() {
        let mut map = ShortcutMap::default();
        let mut input = raw(vec![
            press(Key::Space),
            key_event(Key::ArrowUp, true, false, true),
            press(Key::Enter),
            press(Key::Num7),
        ]);
        let found = map.extract(&mut input, Gate::Active, Some(PlaybackMode::Poly));
        assert_eq!(
            found,
            vec![
                Shortcut::Action(AppAction::TogglePlay(Some(PlaybackMode::Poly))),
                Shortcut::Action(AppAction::NudgeBpm(5)),
                Shortcut::Action(AppAction::SetNumerator(7)),
            ]
        );
        assert_eq!(
            input.events,
            vec![press(Key::Enter)],
            "Enter segue para o widget focado"
        );
    }

    #[test]
    fn suspended_while_typing_or_modal() {
        let mut map = ShortcutMap::default();
        let mut input = raw(vec![press(Key::Space)]);
        assert!(map.extract(&mut input, Gate::Suspended, None).is_empty());
        assert_eq!(input.events.len(), 1, "a tecla segue para o campo/diálogo");
    }

    #[test]
    fn repeated_space_is_swallowed_without_toggling() {
        let mut map = ShortcutMap::default();
        let mut first = raw(vec![press(Key::Space)]);
        assert_eq!(map.extract(&mut first, Gate::Active, None).len(), 1);
        let mut repeats = raw(vec![
            key_event(Key::Space, true, true, false),
            key_event(Key::Space, true, true, false),
        ]);
        assert!(map.extract(&mut repeats, Gate::Active, None).is_empty());
        assert!(
            repeats.events.is_empty(),
            "a repetição não chega ao widget focado"
        );
        // Repetição sem a pressão vista (tecla já segurada antes): também consumida.
        let mut map = ShortcutMap::default();
        let mut stray = raw(vec![key_event(Key::Space, true, true, false)]);
        assert!(map.extract(&mut stray, Gate::Active, None).is_empty());
        assert!(stray.events.is_empty());
    }

    #[test]
    fn arrows_repeat_while_held() {
        let mut map = ShortcutMap::default();
        let mut input = raw(vec![
            press(Key::ArrowDown),
            key_event(Key::ArrowDown, true, true, false),
        ]);
        let found = map.extract(&mut input, Gate::Active, None);
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn release_in_a_later_frame_is_consumed() {
        let mut map = ShortcutMap::default();
        let mut down = raw(vec![press(Key::Space)]);
        map.extract(&mut down, Gate::Active, None);
        // A liberação chega dois quadros depois, já com um diálogo aberto.
        let mut idle = raw(vec![]);
        map.extract(&mut idle, Gate::Active, None);
        let mut up = raw(vec![key_event(Key::Space, false, false, false)]);
        map.extract(&mut up, Gate::Suspended, None);
        assert!(
            up.events.is_empty(),
            "liberação de tecla consumida não vaza"
        );
        // Liberação de uma tecla que não foi consumida segue normalmente.
        let mut other = raw(vec![key_event(Key::Enter, false, false, false)]);
        map.extract(&mut other, Gate::Active, None);
        assert_eq!(other.events.len(), 1);
    }

    #[test]
    fn losing_window_focus_forgets_held_keys() {
        let mut map = ShortcutMap::default();
        let mut down = raw(vec![press(Key::T), Event::WindowFocused(false)]);
        map.extract(&mut down, Gate::Active, None);
        let mut up = raw(vec![key_event(Key::T, false, false, false)]);
        map.extract(&mut up, Gate::Active, None);
        assert_eq!(up.events.len(), 1);
    }

    #[test]
    fn ctrl_m_toggles_compact() {
        let mut map = ShortcutMap::default();
        let mut input = raw(vec![Event::Key {
            key: Key::M,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        }]);
        assert_eq!(
            map.extract(&mut input, Gate::Active, None),
            vec![Shortcut::ToggleCompact]
        );
    }
}
