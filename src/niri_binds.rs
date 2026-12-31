use crate::keymap::{key, mods};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindAction {
    /// `niri msg action <args...>`
    NiriAction(Vec<String>),
    /// Spawn a command directly (e.g. `nami-desktop launcher`)
    Spawn(Vec<String>),
}

#[derive(Default, Debug)]
pub struct NiriBinds {
    map: HashMap<(u32, String), BindAction>,
}

impl NiriBinds {
    pub fn load_default() -> Self {
        let mut binds = Self::default();
        let mut visited = Vec::new();
        let roots = [
            PathBuf::from("/etc/niri/config.kdl"),
            home_dir().join(".config/niri/config.kdl"),
        ];
        for root in roots {
            if root.is_file() {
                binds.load_file(&root, &mut visited);
            }
        }
        binds
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    fn load_file(&mut self, path: &Path, visited: &mut Vec<PathBuf>) {
        let expanded = expand_tilde(path);
        let Ok(canon) = fs::canonicalize(&expanded) else {
            return;
        };
        if visited.contains(&canon) {
            return;
        }
        visited.push(canon.clone());
        let Ok(text) = fs::read_to_string(&canon) else {
            return;
        };
        self.parse_kdl(&text, canon.parent(), visited);
    }

    fn parse_kdl(&mut self, text: &str, base_dir: Option<&Path>, visited: &mut Vec<PathBuf>) {
        let mut depth = 0i32;
        let mut binds_depth = -1i32;

        for raw in text.lines() {
            let line = strip_kdl_comment(raw).trim();
            if line.is_empty() {
                continue;
            }

            if binds_depth < 0 {
                if let Some(inc) = parse_include(line) {
                    let p = PathBuf::from(&inc);
                    let resolved = if p.is_absolute() || inc.starts_with('~') {
                        p
                    } else if let Some(dir) = base_dir {
                        dir.join(p)
                    } else {
                        p
                    };
                    self.load_file(&resolved, visited);
                } else if line.starts_with("binds") && line.contains('{') {
                    binds_depth = depth;
                }
            } else if depth == binds_depth + 1 {
                if let Some((chord, action)) = parse_bind_line(line) {
                    self.map.insert(chord, action);
                }
            }

            let opens = line.chars().filter(|c| *c == '{').count() as i32;
            let closes = line.chars().filter(|c| *c == '}').count() as i32;
            depth += opens - closes;
            if binds_depth >= 0 && depth <= binds_depth {
                binds_depth = -1;
            }
        }
    }

    pub fn lookup(&self, mod_mask: u32, keycode: u32) -> Option<&BindAction> {
        let name = keycode_to_niri_name(keycode)?;
        // Only intercept global compositor shortcuts when Super is held or for Print.
        let is_super = (mod_mask & mods::SUPER) != 0;
        let is_print = keycode == key::SYSRQ;
        if !is_super && !is_print {
            return None;
        }
        let norm_mask = mod_mask & (mods::SUPER | mods::SHIFT | mods::CTRL | mods::ALT);
        self.map.get(&(norm_mask, name.to_string()))
    }

    pub fn execute(action: &BindAction) -> bool {
        let result = match action {
            BindAction::NiriAction(args) => Command::new("niri")
                .arg("msg")
                .arg("action")
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn(),
            BindAction::Spawn(args) => {
                let Some((prog, rest)) = args.split_first() else {
                    return false;
                };
                Command::new(prog)
                    .args(rest)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
            }
        };
        result.is_ok()
    }
}

fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

fn expand_tilde(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix("~/") {
        home_dir().join(rest)
    } else {
        path.to_path_buf()
    }
}

fn strip_kdl_comment(line: &str) -> &str {
    let mut in_quote = false;
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
            in_quote = !in_quote;
        } else if !in_quote && bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn tokenize_kdl(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() || c == ';' {
            chars.next();
            continue;
        }
        if c == '"' {
            chars.next();
            let mut tok = String::new();
            while let Some(ch) = chars.next() {
                if ch == '\\' {
                    if let Some(esc) = chars.next() {
                        tok.push(esc);
                    }
                } else if ch == '"' {
                    break;
                } else {
                    tok.push(ch);
                }
            }
            out.push(tok);
        } else {
            let mut tok = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_whitespace() || ch == ';' || ch == '{' || ch == '}' {
                    break;
                }
                tok.push(ch);
                chars.next();
            }
            if !tok.is_empty() {
                out.push(tok);
            }
        }
    }
    out
}

fn parse_include(line: &str) -> Option<String> {
    if !line.starts_with("include ") {
        return None;
    }
    let toks = tokenize_kdl(line);
    toks.into_iter().skip(1).find(|t| !t.contains('='))
}

fn parse_bind_line(line: &str) -> Option<((u32, String), BindAction)> {
    let brace_open = line.find('{')?;
    let brace_close = line.rfind('}')?;
    if brace_close <= brace_open {
        return None;
    }
    let header = line[..brace_open].trim();
    let body = line[brace_open + 1..brace_close].trim();
    let chord_tok = header.split_whitespace().next()?;
    let chord = parse_chord(chord_tok)?;

    let body_toks = tokenize_kdl(body);
    let (cmd, rest) = body_toks.split_first()?;
    if cmd == "spawn" {
        if rest.is_empty() {
            return None;
        }
        return Some((chord, BindAction::Spawn(rest.to_vec())));
    }
    if cmd == "spawn-sh" {
        let script = rest.first()?;
        return Some((
            chord,
            BindAction::Spawn(vec!["sh".to_string(), "-c".to_string(), script.clone()]),
        ));
    }

    // Standard niri IPC action; drop key=val KDL properties that differ from CLI flags.
    let mut args = vec![cmd.clone()];
    for tok in rest {
        if !tok.contains('=') {
            args.push(tok.clone());
        }
    }
    Some((chord, BindAction::NiriAction(args)))
}

fn parse_chord(chord: &str) -> Option<(u32, String)> {
    let mut mask = 0u32;
    let parts: Vec<&str> = chord.split('+').collect();
    let (key_part, mod_parts) = parts.split_last()?;
    for &m in mod_parts {
        match m.to_ascii_lowercase().as_str() {
            "mod" | "super" | "mod4" | "meta" | "logo" => mask |= mods::SUPER,
            "shift" => mask |= mods::SHIFT,
            "ctrl" | "control" => mask |= mods::CTRL,
            "alt" | "mod1" => mask |= mods::ALT,
            _ => return None,
        }
    }
    let k = normalize_key_name(key_part)?;
    Some((mask, k))
}

fn normalize_key_name(name: &str) -> Option<String> {
    let low = name.to_ascii_lowercase();
    if low.starts_with("wheel") || low.starts_with("xf86") {
        return None;
    }
    let norm = match low.as_str() {
        "return" => "enter",
        "prior" => "page_up",
        "next" => "page_down",
        "escape" => "esc",
        other => other,
    };
    Some(norm.to_string())
}

fn keycode_to_niri_name(code: u32) -> Option<&'static str> {
    let s = match code {
        key::ESC => "esc",
        key::N1 => "1", key::N2 => "2", key::N3 => "3", key::N4 => "4", key::N5 => "5",
        key::N6 => "6", key::N7 => "7", key::N8 => "8", key::N9 => "9", key::N0 => "0",
        key::MINUS => "minus",
        key::EQUAL => "equal",
        key::BKSP => "backspace",
        key::TAB => "tab",
        key::Q => "q", key::W => "w", key::E => "e", key::R => "r", key::T => "t",
        key::Y => "y", key::U => "u", key::I => "i", key::O => "o", key::P => "p",
        key::LBRACE => "bracketleft",
        key::RBRACE => "bracketright",
        key::ENTER => "enter",
        key::A => "a", key::S => "s", key::D => "d", key::F => "f", key::G => "g",
        key::H => "h", key::J => "j", key::K => "k", key::L => "l",
        key::SEMI => "semicolon",
        key::APOST => "apostrophe",
        key::GRAVE => "grave",
        key::BSLASH => "backslash",
        key::Z => "z", key::X => "x", key::C => "c", key::V => "v", key::B => "b",
        key::N => "n", key::M => "m",
        key::COMMA => "comma",
        key::DOT => "period",
        key::SLASH => "slash",
        key::SPACE => "space",
        key::F1 => "f1", key::F2 => "f2", key::F3 => "f3", key::F4 => "f4",
        key::F5 => "f5", key::F6 => "f6", key::F7 => "f7", key::F8 => "f8",
        key::F9 => "f9", key::F10 => "f10", key::F11 => "f11", key::F12 => "f12",
        key::SYSRQ => "print",
        key::HOME => "home",
        key::UP => "up",
        key::PGUP => "page_up",
        key::LEFT => "left",
        key::RIGHT => "right",
        key::END => "end",
        key::DOWN => "down",
        key::PGDN => "page_down",
        key::INS => "insert",
        key::DEL => "delete",
        _ => return None,
    };
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_niri_mod_and_spawn_binds() {
        let mut binds = NiriBinds::default();
        let sample = r#"
binds {
    Mod+O repeat=false hotkey-overlay-title="Overview" { toggle-overview; }
    Mod+Shift+T { spawn "/etc/namios/windows" "toggle"; }
    Mod+Space { spawn "/run/current-system/sw/bin/nami-desktop" "launcher"; }
    Mod+1 { focus-workspace 1; }
    Mod+Shift+4 { screenshot show-pointer=false; }
    Mod+WheelScrollDown { focus-workspace-down; }
}
"#;
        let mut visited = Vec::new();
        binds.parse_kdl(sample, None, &mut visited);
        assert_eq!(
            binds.lookup(mods::SUPER, key::O),
            Some(&BindAction::NiriAction(vec!["toggle-overview".into()]))
        );
        assert_eq!(
            binds.lookup(mods::SUPER | mods::SHIFT, key::T),
            Some(&BindAction::Spawn(vec!["/etc/namios/windows".into(), "toggle".into()]))
        );
        assert_eq!(
            binds.lookup(mods::SUPER, key::SPACE),
            Some(&BindAction::Spawn(vec![
                "/run/current-system/sw/bin/nami-desktop".into(),
                "launcher".into()
            ]))
        );
        assert_eq!(
            binds.lookup(mods::SUPER, key::N1),
            Some(&BindAction::NiriAction(vec!["focus-workspace".into(), "1".into()]))
        );
        assert_eq!(
            binds.lookup(mods::SUPER | mods::SHIFT, key::N4),
            Some(&BindAction::NiriAction(vec!["screenshot".into()]))
        );
        assert_eq!(binds.lookup(0, key::O), None);
    }
}
