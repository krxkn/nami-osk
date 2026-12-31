use crate::keymap::{key, mods};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Alpha,
    Sym,
    FnNav,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModKind {
    Shift,
    Ctrl,
    Alt,
    Super,
}

impl ModKind {
    pub fn keycode(self) -> u32 {
        match self {
            ModKind::Shift => key::LSHIFT,
            ModKind::Ctrl => key::LCTRL,
            ModKind::Alt => key::LALT,
            ModKind::Super => key::LMETA,
        }
    }

    pub fn mask(self) -> u32 {
        match self {
            ModKind::Shift => mods::SHIFT,
            ModKind::Ctrl => mods::CTRL,
            ModKind::Alt => mods::ALT,
            ModKind::Super => mods::SUPER,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ModKind::Shift => "Shift",
            ModKind::Ctrl => "Ctrl",
            ModKind::Alt => "Alt",
            ModKind::Super => "Super",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModState {
    Off,
    Armed,
    Locked,
}

#[derive(Clone, Debug)]
pub struct StickyMods {
    pub shift: ModState,
    pub ctrl: ModState,
    pub alt: ModState,
    pub super_key: ModState,
    pub caps_lock: bool,
    last_tap: Option<(ModKind, Instant)>,
}

impl Default for StickyMods {
    fn default() -> Self {
        Self {
            shift: ModState::Off,
            ctrl: ModState::Off,
            alt: ModState::Off,
            super_key: ModState::Off,
            caps_lock: false,
            last_tap: None,
        }
    }
}

impl StickyMods {
    pub fn get(&self, m: ModKind) -> ModState {
        match m {
            ModKind::Shift => self.shift,
            ModKind::Ctrl => self.ctrl,
            ModKind::Alt => self.alt,
            ModKind::Super => self.super_key,
        }
    }

    fn set(&mut self, m: ModKind, st: ModState) {
        match m {
            ModKind::Shift => self.shift = st,
            ModKind::Ctrl => self.ctrl = st,
            ModKind::Alt => self.alt = st,
            ModKind::Super => self.super_key = st,
        }
    }

    pub fn tap(&mut self, m: ModKind) {
        let now = Instant::now();
        let cur = self.get(m);
        let quick_double = matches!(self.last_tap, Some((prev, at)) if prev == m && now.duration_since(at).as_millis() < 450);
        let next = match cur {
            ModState::Off => ModState::Armed,
            ModState::Armed if quick_double => ModState::Locked,
            ModState::Armed => ModState::Locked,
            ModState::Locked => ModState::Off,
        };
        self.set(m, next);
        self.last_tap = Some((m, now));
    }

    pub fn active_mask(&self) -> u32 {
        let mut mask = 0;
        for m in [ModKind::Shift, ModKind::Ctrl, ModKind::Alt, ModKind::Super] {
            if self.get(m) != ModState::Off {
                mask |= m.mask();
            }
        }
        if self.caps_lock {
            mask |= mods::LOCK;
        }
        mask
    }

    pub fn active_keycodes(&self) -> Vec<u32> {
        let mut out = Vec::new();
        for m in [ModKind::Ctrl, ModKind::Super, ModKind::Alt, ModKind::Shift] {
            if self.get(m) != ModState::Off {
                out.push(m.keycode());
            }
        }
        out
    }

    pub fn alpha_upper(&self) -> bool {
        (self.shift != ModState::Off) ^ self.caps_lock
    }

    pub fn clear_armed(&mut self) {
        for m in [ModKind::Shift, ModKind::Ctrl, ModKind::Alt, ModKind::Super] {
            if self.get(m) == ModState::Armed {
                self.set(m, ModState::Off);
            }
        }
    }

    pub fn active_chord_label(&self) -> Option<String> {
        let mut names = Vec::new();
        for m in [ModKind::Super, ModKind::Ctrl, ModKind::Alt, ModKind::Shift] {
            let st = self.get(m);
            if st != ModState::Off {
                let s = if st == ModState::Locked {
                    format!("{}*", m.name())
                } else {
                    m.name().to_string()
                };
                names.push(s);
            }
        }
        (!names.is_empty()).then(|| names.join(" + "))
    }
}

#[derive(Clone, Debug)]
pub enum KeyAction {
    Key { code: u32, shift: bool, typed: Option<char> },
    Mod(ModKind),
    CapsLock,
    SwitchLayer(Layer),
    Hide,
    Suggestion(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    Normal,
    Special,
    Primary,
    TopAction,
    Suggestion,
}

#[derive(Clone, Debug)]
pub struct KeyRect {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub label: String,
    pub action: KeyAction,
    pub kind: KeyKind,
    pub repeatable: bool,
}

impl KeyRect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Clone, Debug)]
struct Spec {
    label: &'static str,
    shifted_label: Option<&'static str>,
    weight: f32,
    action: KeyAction,
    kind: KeyKind,
    repeatable: bool,
}

fn ch(label: &'static str, shifted: &'static str, code: u32, base: char, sh: char) -> Spec {
    Spec {
        label,
        shifted_label: Some(shifted),
        weight: 1.0,
        action: KeyAction::Key {
            code,
            shift: false,
            typed: Some(base),
        },
        kind: KeyKind::Normal,
        repeatable: false,
    }
    .with_shift_char(sh)
}

impl Spec {
    fn with_shift_char(self, _sh: char) -> Self {
        self
    }
}

fn sym(label: &'static str, code: u32, shift: bool, typed: Option<char>, weight: f32) -> Spec {
    Spec {
        label,
        shifted_label: None,
        weight,
        action: KeyAction::Key { code, shift, typed },
        kind: KeyKind::Normal,
        repeatable: false,
    }
}

fn sp(label: &'static str, code: u32, weight: f32, repeatable: bool) -> Spec {
    Spec {
        label,
        shifted_label: None,
        weight,
        action: KeyAction::Key {
            code,
            shift: false,
            typed: None,
        },
        kind: KeyKind::Special,
        repeatable,
    }
}

fn md(label: &'static str, m: ModKind, weight: f32) -> Spec {
    Spec {
        label,
        shifted_label: None,
        weight,
        action: KeyAction::Mod(m),
        kind: KeyKind::Special,
        repeatable: false,
    }
}

pub const BAR_HEIGHT: f32 = 42.0;
pub const OSK_HEIGHT: f32 = 310.0;

pub const ID_HIDE: u32 = 1;
pub const ID_FN: u32 = 2;
pub const ID_SUGG_BASE: u32 = 100;

fn grid_key_id(layer: Layer, row: usize, col: usize) -> u32 {
    let l = match layer {
        Layer::Alpha => 1u32,
        Layer::Sym => 2u32,
        Layer::FnNav => 3u32,
    };
    (l << 16) | ((row as u32) << 8) | (col as u32)
}

pub fn build_layout(
    width: f32,
    height: f32,
    layer: Layer,
    mods_state: &StickyMods,
    suggestions: &[String],
    sensitive: bool,
) -> Vec<KeyRect> {
    let pad_x = 12.0_f32;
    let pad_top = 8.0_f32;
    let pad_bottom = 10.0_f32;
    let gap = 6.0_f32;
    let inner_max = 1080.0_f32;
    let avail_w = (width - pad_x * 2.0).max(200.0);
    let board_w = avail_w.min(inner_max);
    let origin_x = (width - board_w) * 0.5;

    let mut out = Vec::with_capacity(72);

    // Top-right fixed controls first (stable IDs, never shifted by suggestions).
    let bar_y = pad_top;
    let bar_h = BAR_HEIGHT - 8.0;
    let hide_w = 60.0;
    let fn_w = 54.0;
    let right_x = origin_x + board_w;

    out.push(KeyRect {
        id: ID_HIDE,
        x: right_x - hide_w,
        y: bar_y,
        w: hide_w,
        h: bar_h,
        label: "Hide".to_string(),
        action: KeyAction::Hide,
        kind: KeyKind::TopAction,
        repeatable: false,
    });
    let fn_target = if layer == Layer::FnNav {
        Layer::Alpha
    } else {
        Layer::FnNav
    };
    out.push(KeyRect {
        id: ID_FN,
        x: right_x - hide_w - gap - fn_w,
        y: bar_y,
        w: fn_w,
        h: bar_h,
        label: if layer == Layer::FnNav { "ABC" } else { "Fn" }.to_string(),
        action: KeyAction::SwitchLayer(fn_target),
        kind: KeyKind::TopAction,
        repeatable: false,
    });

    let rows: Vec<Vec<Spec>> = match layer {
        Layer::Alpha => vec![
            vec![
                sp("Esc", key::ESC, 1.2, false),
                ch("1", "!", key::N1, '1', '!'),
                ch("2", "@", key::N2, '2', '@'),
                ch("3", "#", key::N3, '3', '#'),
                ch("4", "$", key::N4, '4', '$'),
                ch("5", "%", key::N5, '5', '%'),
                ch("6", "^", key::N6, '6', '^'),
                ch("7", "&", key::N7, '7', '&'),
                ch("8", "*", key::N8, '8', '*'),
                ch("9", "(", key::N9, '9', '('),
                ch("0", ")", key::N0, '0', ')'),
                sp("Del", key::DEL, 1.2, true),
                sp("Bksp", key::BKSP, 1.5, true),
            ],
            vec![
                sp("Tab", key::TAB, 1.35, false),
                ch("q", "Q", key::Q, 'q', 'Q'),
                ch("w", "W", key::W, 'w', 'W'),
                ch("e", "E", key::E, 'e', 'E'),
                ch("r", "R", key::R, 'r', 'R'),
                ch("t", "T", key::T, 't', 'T'),
                ch("y", "Y", key::Y, 'y', 'Y'),
                ch("u", "U", key::U, 'u', 'U'),
                ch("i", "I", key::I, 'i', 'I'),
                ch("o", "O", key::O, 'o', 'O'),
                ch("p", "P", key::P, 'p', 'P'),
                ch("-", "_", key::MINUS, '-', '_'),
                ch("=", "+", key::EQUAL, '=', '+'),
            ],
            vec![
                Spec {
                    label: "Caps",
                    shifted_label: None,
                    weight: 1.6,
                    action: KeyAction::CapsLock,
                    kind: KeyKind::Special,
                    repeatable: false,
                },
                ch("a", "A", key::A, 'a', 'A'),
                ch("s", "S", key::S, 's', 'S'),
                ch("d", "D", key::D, 'd', 'D'),
                ch("f", "F", key::F, 'f', 'F'),
                ch("g", "G", key::G, 'g', 'G'),
                ch("h", "H", key::H, 'h', 'H'),
                ch("j", "J", key::J, 'j', 'J'),
                ch("k", "K", key::K, 'k', 'K'),
                ch("l", "L", key::L, 'l', 'L'),
                ch(";", ":", key::SEMI, ';', ':'),
                ch("'", "\"", key::APOST, '\'', '"'),
                Spec {
                    label: "Enter",
                    shifted_label: None,
                    weight: 1.85,
                    action: KeyAction::Key {
                        code: key::ENTER,
                        shift: false,
                        typed: None,
                    },
                    kind: KeyKind::Primary,
                    repeatable: false,
                },
            ],
            vec![
                md("Shift", ModKind::Shift, 1.9),
                ch("z", "Z", key::Z, 'z', 'Z'),
                ch("x", "X", key::X, 'x', 'X'),
                ch("c", "C", key::C, 'c', 'C'),
                ch("v", "V", key::V, 'v', 'V'),
                ch("b", "B", key::B, 'b', 'B'),
                ch("n", "N", key::N, 'n', 'N'),
                ch("m", "M", key::M, 'm', 'M'),
                ch(",", "<", key::COMMA, ',', '<'),
                ch(".", ">", key::DOT, '.', '>'),
                ch("/", "?", key::SLASH, '/', '?'),
                sp("↑", key::UP, 1.0, true),
                md("Shift", ModKind::Shift, 1.5),
            ],
            vec![
                Spec {
                    label: "?123",
                    shifted_label: None,
                    weight: 1.35,
                    action: KeyAction::SwitchLayer(Layer::Sym),
                    kind: KeyKind::Special,
                    repeatable: false,
                },
                md("Ctrl", ModKind::Ctrl, 1.25),
                md("Super", ModKind::Super, 1.35),
                md("Alt", ModKind::Alt, 1.2),
                Spec {
                    label: "Space",
                    shifted_label: None,
                    weight: 5.0,
                    action: KeyAction::Key {
                        code: key::SPACE,
                        shift: false,
                        typed: Some(' '),
                    },
                    kind: KeyKind::Normal,
                    repeatable: false,
                },
                md("Alt", ModKind::Alt, 1.15),
                sp("←", key::LEFT, 1.0, true),
                sp("↓", key::DOWN, 1.0, true),
                sp("→", key::RIGHT, 1.0, true),
            ],
        ],
        Layer::Sym => vec![
            vec![
                sp("Esc", key::ESC, 1.2, false),
                sym("!", key::N1, true, Some('!'), 1.0),
                sym("@", key::N2, true, Some('@'), 1.0),
                sym("#", key::N3, true, Some('#'), 1.0),
                sym("$", key::N4, true, Some('$'), 1.0),
                sym("%", key::N5, true, Some('%'), 1.0),
                sym("^", key::N6, true, Some('^'), 1.0),
                sym("&", key::N7, true, Some('&'), 1.0),
                sym("*", key::N8, true, Some('*'), 1.0),
                sym("(", key::N9, true, Some('('), 1.0),
                sym(")", key::N0, true, Some(')'), 1.0),
                sp("Del", key::DEL, 1.2, true),
                sp("Bksp", key::BKSP, 1.5, true),
            ],
            vec![
                sp("Tab", key::TAB, 1.35, false),
                sym("[", key::LBRACE, false, Some('['), 1.0),
                sym("]", key::RBRACE, false, Some(']'), 1.0),
                sym("{", key::LBRACE, true, Some('{'), 1.0),
                sym("}", key::RBRACE, true, Some('}'), 1.0),
                sym("\\", key::BSLASH, false, Some('\\'), 1.0),
                sym("|", key::BSLASH, true, Some('|'), 1.0),
                sym("`", key::GRAVE, false, Some('`'), 1.0),
                sym("~", key::GRAVE, true, Some('~'), 1.0),
                sym("_", key::MINUS, true, Some('_'), 1.0),
                sym("+", key::EQUAL, true, Some('+'), 1.0),
                sym("<", key::COMMA, true, Some('<'), 1.0),
                sym(">", key::DOT, true, Some('>'), 1.0),
            ],
            vec![
                sp("Home", key::HOME, 1.4, false),
                sym("1", key::N1, false, Some('1'), 1.0),
                sym("2", key::N2, false, Some('2'), 1.0),
                sym("3", key::N3, false, Some('3'), 1.0),
                sym("4", key::N4, false, Some('4'), 1.0),
                sym("5", key::N5, false, Some('5'), 1.0),
                sym("6", key::N6, false, Some('6'), 1.0),
                sym("7", key::N7, false, Some('7'), 1.0),
                sym("8", key::N8, false, Some('8'), 1.0),
                sym("9", key::N9, false, Some('9'), 1.0),
                sym("0", key::N0, false, Some('0'), 1.0),
                sp("End", key::END, 1.3, false),
                Spec {
                    label: "Enter",
                    shifted_label: None,
                    weight: 1.75,
                    action: KeyAction::Key {
                        code: key::ENTER,
                        shift: false,
                        typed: None,
                    },
                    kind: KeyKind::Primary,
                    repeatable: false,
                },
            ],
            vec![
                md("Shift", ModKind::Shift, 1.6),
                sym(":", key::SEMI, true, Some(':'), 1.0),
                sym(";", key::SEMI, false, Some(';'), 1.0),
                sym("\"", key::APOST, true, Some('"'), 1.0),
                sym("'", key::APOST, false, Some('\''), 1.0),
                sym("-", key::MINUS, false, Some('-'), 1.0),
                sym("=", key::EQUAL, false, Some('='), 1.0),
                sym("/", key::SLASH, false, Some('/'), 1.0),
                sym("?", key::SLASH, true, Some('?'), 1.0),
                sp("PgUp", key::PGUP, 1.25, false),
                sp("PgDn", key::PGDN, 1.25, false),
                sp("↑", key::UP, 1.0, true),
            ],
            vec![
                Spec {
                    label: "ABC",
                    shifted_label: None,
                    weight: 1.35,
                    action: KeyAction::SwitchLayer(Layer::Alpha),
                    kind: KeyKind::Special,
                    repeatable: false,
                },
                md("Ctrl", ModKind::Ctrl, 1.25),
                md("Super", ModKind::Super, 1.35),
                md("Alt", ModKind::Alt, 1.2),
                Spec {
                    label: "Space",
                    shifted_label: None,
                    weight: 5.0,
                    action: KeyAction::Key {
                        code: key::SPACE,
                        shift: false,
                        typed: Some(' '),
                    },
                    kind: KeyKind::Normal,
                    repeatable: false,
                },
                md("Alt", ModKind::Alt, 1.15),
                sp("←", key::LEFT, 1.0, true),
                sp("↓", key::DOWN, 1.0, true),
                sp("→", key::RIGHT, 1.0, true),
            ],
        ],
        Layer::FnNav => vec![
            vec![
                sp("Esc", key::ESC, 1.2, false),
                sp("F1", key::F1, 1.0, false),
                sp("F2", key::F2, 1.0, false),
                sp("F3", key::F3, 1.0, false),
                sp("F4", key::F4, 1.0, false),
                sp("F5", key::F5, 1.0, false),
                sp("F6", key::F6, 1.0, false),
                sp("F7", key::F7, 1.0, false),
                sp("F8", key::F8, 1.0, false),
                sp("F9", key::F9, 1.0, false),
                sp("F10", key::F10, 1.0, false),
                sp("F11", key::F11, 1.0, false),
                sp("F12", key::F12, 1.0, false),
                sp("Bksp", key::BKSP, 1.4, true),
            ],
            vec![
                sp("Tab", key::TAB, 1.35, false),
                sp("Home", key::HOME, 1.4, false),
                sp("End", key::END, 1.4, false),
                sp("PgUp", key::PGUP, 1.4, false),
                sp("PgDn", key::PGDN, 1.4, false),
                sp("Ins", key::INS, 1.3, false),
                sp("Del", key::DEL, 1.3, true),
                sp("PrtSc", key::SYSRQ, 1.45, false),
            ],
            vec![
                Spec {
                    label: "Caps",
                    shifted_label: None,
                    weight: 1.5,
                    action: KeyAction::CapsLock,
                    kind: KeyKind::Special,
                    repeatable: false,
                },
                md("Shift", ModKind::Shift, 1.5),
                md("Ctrl", ModKind::Ctrl, 1.4),
                md("Super", ModKind::Super, 1.4),
                md("Alt", ModKind::Alt, 1.4),
                Spec {
                    label: "Enter",
                    shifted_label: None,
                    weight: 1.8,
                    action: KeyAction::Key {
                        code: key::ENTER,
                        shift: false,
                        typed: None,
                    },
                    kind: KeyKind::Primary,
                    repeatable: false,
                },
            ],
            vec![
                Spec {
                    label: "ABC",
                    shifted_label: None,
                    weight: 1.5,
                    action: KeyAction::SwitchLayer(Layer::Alpha),
                    kind: KeyKind::Special,
                    repeatable: false,
                },
                sp("←", key::LEFT, 1.6, true),
                sp("↓", key::DOWN, 1.6, true),
                sp("↑", key::UP, 1.6, true),
                sp("→", key::RIGHT, 1.6, true),
                Spec {
                    label: "Space",
                    shifted_label: None,
                    weight: 4.0,
                    action: KeyAction::Key {
                        code: key::SPACE,
                        shift: false,
                        typed: Some(' '),
                    },
                    kind: KeyKind::Normal,
                    repeatable: false,
                },
            ],
        ],
    };

    let body_y = pad_top + BAR_HEIGHT;
    let body_h = (height - body_y - pad_bottom).max(120.0);
    let n_rows = rows.len() as f32;
    let row_h = (body_h - gap * (n_rows - 1.0)) / n_rows;

    for (r_idx, row) in rows.iter().enumerate() {
        let total_w: f32 = row.iter().map(|s| s.weight).sum();
        let avail_row = board_w - gap * ((row.len() - 1) as f32);
        let y = body_y + (r_idx as f32) * (row_h + gap);
        let mut x = origin_x;
        for (c_idx, s) in row.iter().enumerate() {
            let w = avail_row * (s.weight / total_w);
            let label = match (&s.action, s.shifted_label) {
                (KeyAction::Key { typed: Some(c), .. }, Some(sh)) if c.is_ascii_alphabetic() => {
                    if mods_state.alpha_upper() {
                        sh
                    } else {
                        s.label
                    }
                }
                (_, Some(sh)) if mods_state.shift != ModState::Off => sh,
                _ => s.label,
            };
            out.push(KeyRect {
                id: grid_key_id(layer, r_idx, c_idx),
                x,
                y,
                w,
                h: row_h,
                label: label.to_string(),
                action: s.action.clone(),
                kind: s.kind,
                repeatable: s.repeatable,
            });
            x += w + gap;
        }
    }

    // Dynamic suggestion chips appended LAST with stable IDs so keyboard key IDs/indices never shift.
    if !sensitive && !suggestions.is_empty() {
        let left_avail = board_w - hide_w - fn_w - gap * 3.0;
        let count = suggestions.len().min(4);
        let chip_w = ((left_avail - gap * ((count - 1) as f32)) / (count as f32)).min(176.0);
        for (i, word) in suggestions.iter().take(count).enumerate() {
            out.push(KeyRect {
                id: ID_SUGG_BASE + i as u32,
                x: origin_x + (i as f32) * (chip_w + gap),
                y: bar_y,
                w: chip_w,
                h: bar_h,
                label: word.clone(),
                action: KeyAction::Suggestion(i),
                kind: KeyKind::Suggestion,
                repeatable: false,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticky_modifiers_combine_and_clear_armed_only() {
        let mut m = StickyMods::default();
        m.tap(ModKind::Super);
        m.tap(ModKind::Shift);
        assert_eq!(m.active_mask(), mods::SUPER | mods::SHIFT);
        assert_eq!(m.active_chord_label().as_deref(), Some("Super + Shift"));

        m.tap(ModKind::Shift); // locks Shift
        assert_eq!(m.get(ModKind::Shift), ModState::Locked);
        m.clear_armed();
        assert_eq!(m.get(ModKind::Super), ModState::Off);
        assert_eq!(m.get(ModKind::Shift), ModState::Locked);
        assert_eq!(m.active_mask(), mods::SHIFT);
    }

    #[test]
    fn alpha_layout_fits_within_bounds_and_keeps_stable_ids() {
        let without = build_layout(1440.0, OSK_HEIGHT, Layer::Alpha, &StickyMods::default(), &[], false);
        let with = build_layout(
            1440.0,
            OSK_HEIGHT,
            Layer::Alpha,
            &StickyMods::default(),
            &["hello".into(), "help".into(), "held".into(), "here".into()],
            false,
        );
        assert!(with.len() > 50);
        for k in &with {
            assert!(k.x >= 0.0 && k.y >= 0.0);
            assert!(k.x + k.w <= 1440.5 && k.y + k.h <= OSK_HEIGHT + 0.5);
        }
        let a_without = without.iter().find(|k| k.label == "a").unwrap().id;
        let a_with = with.iter().find(|k| k.label == "a").unwrap().id;
        assert_eq!(a_without, a_with);
        let idx_without = without.iter().position(|k| k.label == "a").unwrap();
        let idx_with = with.iter().position(|k| k.label == "a").unwrap();
        assert_eq!(idx_without, idx_with);
    }
}
