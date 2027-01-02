# nami-osk

> [!NOTE]
> **Archived:** This repository is archived because the built-in on-screen keyboard ships out of the box in **namiOS 0.54.0** and later.

Native Rust Wayland on-screen keyboard (`tiny-skia` + `ab_glyph` + `symspell`, zero GTK/Qt/Python) that automatically follows your active **namiOS design** (dark/light mode, colors, corners, and **Geist** font) at exact native HiDPI fractional scaling.

<p align="center">
  <img src="assets/preview-dark.png" width="100%" alt="nami-osk dark preview (1920x413 HiDPI)">
  <img src="assets/preview-light.png" width="100%" alt="nami-osk light preview">
</p>

## Features
- **Zero focus stealing:** `zwlr_layer_shell_v1` (`Layer::Overlay`, `KeyboardInteractivity::None`) so tapping keys never steals focus from apps or terminals.
- **Crisp native HiDPI:** binds `wp_fractional_scale_manager_v1` + `wp_viewporter` so Geist text and hairline borders render 1:1 at fractional scales (e.g. `1.333×`, `1920×413` physical).
- **Automatic show/hide in tablet mode:** watches `SW_TABLET_MODE` (`Lenovo Yoga Tablet Mode Control switch`, auto-discovered) and Wayland `zwp_input_method_v2` (`activate`/`deactivate`) from `niri`.
- **Private US-QWERTY virtual keyboard keymap** via `zwp_virtual_keyboard_v1`, so tapping keys types exact characters even if your physical keyboard uses `us(colemak_dh_wide)`.
- **`Super` / `Mod` shortcut support on `niri`:** parses `/etc/niri/config.kdl` (+ includes such as `shell.kdl`, `windows.kdl`, `desktop.kdl`) and dispatches compositor shortcuts directly via `niri msg action` / `spawn` (since `niri` ignores `zwp_virtual_keyboard_v1` for compositor binds).
- **Word suggestions via `symspell`:** embedded 15k English frequency list (MIT, from [`reneklacan/symspell`](https://github.com/reneklacan/symspell)) with instant exact-prefix completions and typo fixes. Automatically hidden on password/PIN/sensitive fields (`ContentType`).
- **Desktop keys & sticky modifier chords:** `Esc`, `Tab`, `Del`, `Bksp`, `Enter`, `Caps`, arrows, `?123` symbols, `Fn` (`F1–F12`, `Home`, `End`, `PgUp`, `PgDn`, `Ins`, `PrtSc`), and one-shot sticky `Shift` / `Ctrl` / `Alt` / `Super` supporting multi-modifier chords (`Super+Shift`, `Super+Alt`, `Ctrl+Shift`, etc.) and lock on second tap.
- **Key repeat** on hold for `Bksp`, `Del`, and arrows (`400 ms` delay, `45 ms` repeat), multi-touch (`wl_touch`) + pointer (`wl_pointer`), and `pipe2` wake-pipe idle loop (~`0%` idle CPU).
- **Control socket (`$XDG_RUNTIME_DIR/nami-osk`):** `--show`, `--hide`, `--toggle`, `--reload-theme`, `--status`, plus `--dump-preview <file.png> [--light|--dark] [--scale <f>]`.

## Build & test
```sh
nami run build   # outputs target/release/nami-osk
nami run test
```

## Optional user.nami service block
Install the binary (e.g. `~/.local/bin/nami-osk`), then add inside `services { ... }` in `~/.config/nami/namios/<user>/user.nami`:

```nami
osk {
	run "/home/<user>/.local/bin/nami-osk"
	description "Native namiOS-styled on-screen keyboard"
	after {
		graphical-session.target
	}
	systemd {
		Unit {
			PartOf ["graphical-session.target"]
		}
		Install {
			WantedBy ["graphical-session.target"]
		}
	}
}
```

Pass `--always` if you also want it to auto-pop on text input focus outside tablet mode.

## Limitations (Wayland / namiOS 0.52.0)
- **Lock screen:** `ext_session_lock_v1` surfaces sit above `zwlr_layer_shell_v1` `Layer::Overlay`, so external OSKs cannot draw over the lock screen directly — lock-screen OSK requires upstream integration inside namiOS's lock screen.
- **Component sandbox:** `component/` passes `nami component check` and `nami component preview --both`. Live control from Settings/bar requires adding `nami-osk` to `reaches()` in `shiolabs/namios`'s `gui/shared/component_box.rs` (matching how `dictate` is wired up).
- **Input method exclusivity:** `niri` allows one `zwp_input_method_v2` client at a time (e.g. `nami-osk` or `ibus`/`fcitx` — if another holds it, `nami-osk` still works via `--toggle` / `--show`).

## License
MIT — see [`LICENSE`](LICENSE). (Embedded word frequency list from [`reneklacan/symspell`](https://github.com/reneklacan/symspell), MIT.)
