use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::os::unix::io::OwnedFd;

/// Linux evdev keycodes (passed directly to `zwp_virtual_keyboard_v1.key`).
/// Each corresponds to `xkb_keycode = evdev + 8` inside `KEYMAP`.
#[allow(dead_code)]
pub mod key {
    pub const ESC: u32 = 1;
    pub const N1: u32 = 2;
    pub const N2: u32 = 3;
    pub const N3: u32 = 4;
    pub const N4: u32 = 5;
    pub const N5: u32 = 6;
    pub const N6: u32 = 7;
    pub const N7: u32 = 8;
    pub const N8: u32 = 9;
    pub const N9: u32 = 10;
    pub const N0: u32 = 11;
    pub const MINUS: u32 = 12;
    pub const EQUAL: u32 = 13;
    pub const BKSP: u32 = 14;
    pub const TAB: u32 = 15;
    pub const Q: u32 = 16;
    pub const W: u32 = 17;
    pub const E: u32 = 18;
    pub const R: u32 = 19;
    pub const T: u32 = 20;
    pub const Y: u32 = 21;
    pub const U: u32 = 22;
    pub const I: u32 = 23;
    pub const O: u32 = 24;
    pub const P: u32 = 25;
    pub const LBRACE: u32 = 26;
    pub const RBRACE: u32 = 27;
    pub const ENTER: u32 = 28;
    pub const LCTRL: u32 = 29;
    pub const A: u32 = 30;
    pub const S: u32 = 31;
    pub const D: u32 = 32;
    pub const F: u32 = 33;
    pub const G: u32 = 34;
    pub const H: u32 = 35;
    pub const J: u32 = 36;
    pub const K: u32 = 37;
    pub const L: u32 = 38;
    pub const SEMI: u32 = 39;
    pub const APOST: u32 = 40;
    pub const GRAVE: u32 = 41;
    pub const LSHIFT: u32 = 42;
    pub const BSLASH: u32 = 43;
    pub const Z: u32 = 44;
    pub const X: u32 = 45;
    pub const C: u32 = 46;
    pub const V: u32 = 47;
    pub const B: u32 = 48;
    pub const N: u32 = 49;
    pub const M: u32 = 50;
    pub const COMMA: u32 = 51;
    pub const DOT: u32 = 52;
    pub const SLASH: u32 = 53;
    pub const LALT: u32 = 56;
    pub const SPACE: u32 = 57;
    pub const CAPS: u32 = 58;
    pub const F1: u32 = 59;
    pub const F2: u32 = 60;
    pub const F3: u32 = 61;
    pub const F4: u32 = 62;
    pub const F5: u32 = 63;
    pub const F6: u32 = 64;
    pub const F7: u32 = 65;
    pub const F8: u32 = 66;
    pub const F9: u32 = 67;
    pub const F10: u32 = 68;
    pub const F11: u32 = 87;
    pub const F12: u32 = 88;
    pub const SYSRQ: u32 = 99;
    pub const HOME: u32 = 102;
    pub const UP: u32 = 103;
    pub const PGUP: u32 = 104;
    pub const LEFT: u32 = 105;
    pub const RIGHT: u32 = 106;
    pub const END: u32 = 107;
    pub const DOWN: u32 = 108;
    pub const PGDN: u32 = 109;
    pub const INS: u32 = 110;
    pub const DEL: u32 = 111;
    pub const LMETA: u32 = 125;
}

/// XKB modifier bitmasks matching the `xkb_types` / `modifier_map` in `KEYMAP`.
pub mod mods {
    pub const SHIFT: u32 = 1 << 0;
    pub const LOCK: u32 = 1 << 1;
    pub const CTRL: u32 = 1 << 2;
    pub const ALT: u32 = 1 << 3;
    pub const SUPER: u32 = 1 << 6;
}

/// Self-contained US-QWERTY XKB keymap so taps emit exact characters regardless
/// of the physical keyboard layout (e.g. Colemak-DH).
pub const KEYMAP: &str = r#"xkb_keymap {
xkb_keycodes "evdev_osk" {
	minimum = 8;
	maximum = 255;
	<ESC> = 9;
	<AE01> = 10; <AE02> = 11; <AE03> = 12; <AE04> = 13; <AE05> = 14;
	<AE06> = 15; <AE07> = 16; <AE08> = 17; <AE09> = 18; <AE10> = 19;
	<AE11> = 20; <AE12> = 21; <BKSP> = 22;
	<TAB> = 23;
	<AD01> = 24; <AD02> = 25; <AD03> = 26; <AD04> = 27; <AD05> = 28;
	<AD06> = 29; <AD07> = 30; <AD08> = 31; <AD09> = 32; <AD10> = 33;
	<AD11> = 34; <AD12> = 35; <RTRN> = 36;
	<LCTL> = 37;
	<AC01> = 38; <AC02> = 39; <AC03> = 40; <AC04> = 41; <AC05> = 42;
	<AC06> = 43; <AC07> = 44; <AC08> = 45; <AC09> = 46; <AC10> = 47;
	<AC11> = 48; <TLDE> = 49;
	<LFSH> = 50; <BKSL> = 51;
	<AB01> = 52; <AB02> = 53; <AB03> = 54; <AB04> = 55; <AB05> = 56;
	<AB06> = 57; <AB07> = 58; <AB08> = 59; <AB09> = 60; <AB10> = 61;
	<LALT> = 64; <SPCE> = 65; <CAPS> = 66;
	<FK01> = 67; <FK02> = 68; <FK03> = 69; <FK04> = 70; <FK05> = 71;
	<FK06> = 72; <FK07> = 73; <FK08> = 74; <FK09> = 75; <FK10> = 76;
	<FK11> = 95; <FK12> = 96;
	<PRSC> = 107;
	<HOME> = 110; <UP> = 111; <PGUP> = 112; <LEFT> = 113; <RGHT> = 114;
	<END> = 115; <DOWN> = 116; <PGDN> = 117; <INS> = 118; <DELE> = 119;
	<LWIN> = 133;
};
xkb_types "minimal" {
	virtual_modifiers NumLock,Alt,Super;
	type "ONE_LEVEL" { modifiers = none; level_name[Level1] = "Any"; };
	type "ALPHABETIC" {
		modifiers = Shift+Lock;
		map[Shift] = Level2;
		map[Lock] = Level2;
		level_name[Level1] = "Base";
		level_name[Level2] = "Caps";
	};
	type "TWO_LEVEL" {
		modifiers = Shift;
		map[Shift] = Level2;
		level_name[Level1] = "Base";
		level_name[Level2] = "Shift";
	};
};
xkb_compatibility "minimal" {
	interpret Shift_L { action = SetMods(modifiers=Shift); };
	interpret Caps_Lock { action = LockMods(modifiers=Lock); };
	interpret Control_L { action = SetMods(modifiers=Control); };
	interpret Alt_L { action = SetMods(modifiers=Mod1); };
	interpret Super_L { action = SetMods(modifiers=Mod4); };
};
xkb_symbols "us_osk" {
	name[Group1] = "English (US)";
	key <ESC> { [ Escape ] };
	key <AE01> { [ 1, exclam ] };
	key <AE02> { [ 2, at ] };
	key <AE03> { [ 3, numbersign ] };
	key <AE04> { [ 4, dollar ] };
	key <AE05> { [ 5, percent ] };
	key <AE06> { [ 6, asciicircum ] };
	key <AE07> { [ 7, ampersand ] };
	key <AE08> { [ 8, asterisk ] };
	key <AE09> { [ 9, parenleft ] };
	key <AE10> { [ 0, parenright ] };
	key <AE11> { [ minus, underscore ] };
	key <AE12> { [ equal, plus ] };
	key <BKSP> { [ BackSpace ] };
	key <TAB> { [ Tab, ISO_Left_Tab ] };
	key <AD01> { type="ALPHABETIC", [ q, Q ] };
	key <AD02> { type="ALPHABETIC", [ w, W ] };
	key <AD03> { type="ALPHABETIC", [ e, E ] };
	key <AD04> { type="ALPHABETIC", [ r, R ] };
	key <AD05> { type="ALPHABETIC", [ t, T ] };
	key <AD06> { type="ALPHABETIC", [ y, Y ] };
	key <AD07> { type="ALPHABETIC", [ u, U ] };
	key <AD08> { type="ALPHABETIC", [ i, I ] };
	key <AD09> { type="ALPHABETIC", [ o, O ] };
	key <AD10> { type="ALPHABETIC", [ p, P ] };
	key <AD11> { [ bracketleft, braceleft ] };
	key <AD12> { [ bracketright, braceright ] };
	key <RTRN> { [ Return ] };
	key <LCTL> { [ Control_L ] };
	key <AC01> { type="ALPHABETIC", [ a, A ] };
	key <AC02> { type="ALPHABETIC", [ s, S ] };
	key <AC03> { type="ALPHABETIC", [ d, D ] };
	key <AC04> { type="ALPHABETIC", [ f, F ] };
	key <AC05> { type="ALPHABETIC", [ g, G ] };
	key <AC06> { type="ALPHABETIC", [ h, H ] };
	key <AC07> { type="ALPHABETIC", [ j, J ] };
	key <AC08> { type="ALPHABETIC", [ k, K ] };
	key <AC09> { type="ALPHABETIC", [ l, L ] };
	key <AC10> { [ semicolon, colon ] };
	key <AC11> { [ apostrophe, quotedbl ] };
	key <TLDE> { [ grave, asciitilde ] };
	key <LFSH> { [ Shift_L ] };
	key <BKSL> { [ backslash, bar ] };
	key <AB01> { type="ALPHABETIC", [ z, Z ] };
	key <AB02> { type="ALPHABETIC", [ x, X ] };
	key <AB03> { type="ALPHABETIC", [ c, C ] };
	key <AB04> { type="ALPHABETIC", [ v, V ] };
	key <AB05> { type="ALPHABETIC", [ b, B ] };
	key <AB06> { type="ALPHABETIC", [ n, N ] };
	key <AB07> { type="ALPHABETIC", [ m, M ] };
	key <AB08> { [ comma, less ] };
	key <AB09> { [ period, greater ] };
	key <AB10> { [ slash, question ] };
	key <LALT> { [ Alt_L ] };
	key <SPCE> { [ space ] };
	key <CAPS> { [ Caps_Lock ] };
	key <FK01> { [ F1 ] }; key <FK02> { [ F2 ] }; key <FK03> { [ F3 ] }; key <FK04> { [ F4 ] };
	key <FK05> { [ F5 ] }; key <FK06> { [ F6 ] }; key <FK07> { [ F7 ] }; key <FK08> { [ F8 ] };
	key <FK09> { [ F9 ] }; key <FK10> { [ F10 ] }; key <FK11> { [ F11 ] }; key <FK12> { [ F12 ] };
	key <PRSC> { [ Print ] };
	key <HOME> { [ Home ] }; key <UP> { [ Up ] }; key <PGUP> { [ Prior ] };
	key <LEFT> { [ Left ] }; key <RGHT> { [ Right ] };
	key <END> { [ End ] }; key <DOWN> { [ Down ] }; key <PGDN> { [ Next ] };
	key <INS> { [ Insert ] }; key <DELE> { [ Delete ] };
	key <LWIN> { [ Super_L ] };
	modifier_map Shift { <LFSH> };
	modifier_map Lock { <CAPS> };
	modifier_map Control { <LCTL> };
	modifier_map Mod1 { <LALT> };
	modifier_map Mod4 { <LWIN> };
};
};
"#;

pub fn create_keymap_fd() -> io::Result<(OwnedFd, u32)> {
    let bytes = KEYMAP.as_bytes();
    let len = bytes.len() + 1;
    let mut file = create_anon_file("nami-osk-keymap", len)?;
    file.write_all(bytes)?;
    file.write_all(&[0])?;
    file.flush()?;
    file.seek(SeekFrom::Start(0))?;
    Ok((OwnedFd::from(file), len as u32))
}

pub fn create_anon_file(name: &str, size: usize) -> io::Result<File> {
    let c_name = std::ffi::CString::new(name).unwrap();
    let fd = unsafe {
        extern "C" {
            fn memfd_create(name: *const std::ffi::c_char, flags: std::ffi::c_uint) -> std::ffi::c_int;
        }
        memfd_create(c_name.as_ptr(), 1 /* MFD_CLOEXEC */)
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let file = unsafe {
        use std::os::unix::io::FromRawFd;
        File::from_raw_fd(fd)
    };
    file.set_len(size as u64)?;
    Ok(file)
}

/// Maps an ASCII character to `(evdev_keycode, needs_shift)` for typing suggestions.
pub fn char_to_key(ch: char) -> Option<(u32, bool)> {
    let pair = match ch {
        'a' => (key::A, false), 'A' => (key::A, true),
        'b' => (key::B, false), 'B' => (key::B, true),
        'c' => (key::C, false), 'C' => (key::C, true),
        'd' => (key::D, false), 'D' => (key::D, true),
        'e' => (key::E, false), 'E' => (key::E, true),
        'f' => (key::F, false), 'F' => (key::F, true),
        'g' => (key::G, false), 'G' => (key::G, true),
        'h' => (key::H, false), 'H' => (key::H, true),
        'i' => (key::I, false), 'I' => (key::I, true),
        'j' => (key::J, false), 'J' => (key::J, true),
        'k' => (key::K, false), 'K' => (key::K, true),
        'l' => (key::L, false), 'L' => (key::L, true),
        'm' => (key::M, false), 'M' => (key::M, true),
        'n' => (key::N, false), 'N' => (key::N, true),
        'o' => (key::O, false), 'O' => (key::O, true),
        'p' => (key::P, false), 'P' => (key::P, true),
        'q' => (key::Q, false), 'Q' => (key::Q, true),
        'r' => (key::R, false), 'R' => (key::R, true),
        's' => (key::S, false), 'S' => (key::S, true),
        't' => (key::T, false), 'T' => (key::T, true),
        'u' => (key::U, false), 'U' => (key::U, true),
        'v' => (key::V, false), 'V' => (key::V, true),
        'w' => (key::W, false), 'W' => (key::W, true),
        'x' => (key::X, false), 'X' => (key::X, true),
        'y' => (key::Y, false), 'Y' => (key::Y, true),
        'z' => (key::Z, false), 'Z' => (key::Z, true),
        '\'' => (key::APOST, false),
        '-' => (key::MINUS, false),
        ' ' => (key::SPACE, false),
        _ => return None,
    };
    Some(pair)
}
