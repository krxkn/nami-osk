use crate::layout::{KeyAction, KeyKind, KeyRect, ModState, StickyMods, BAR_HEIGHT};
use crate::theme::{Rgb, Theme};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use std::fs;
use tiny_skia::{Color, FillRule, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

pub struct Renderer {
    font_regular: FontArc,
    font_medium: FontArc,
}

impl Renderer {
    pub fn new() -> Result<Self, String> {
        let reg_candidates = [
            "/run/current-system/sw/share/fonts/opentype/Geist-Regular.otf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
        ];
        let med_candidates = [
            "/run/current-system/sw/share/fonts/opentype/Geist-Medium.otf",
            "/run/current-system/sw/share/fonts/opentype/Geist-SemiBold.otf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        ];
        let load_first = |list: &[&str]| -> Option<FontArc> {
            for p in list {
                if let Ok(bytes) = fs::read(p) {
                    if let Ok(font) = FontArc::try_from_vec(bytes) {
                        return Some(font);
                    }
                }
            }
            None
        };
        let regular = load_first(&reg_candidates)
            .ok_or_else(|| "could not find Geist or DejaVuSans font".to_string())?;
        let medium = load_first(&med_candidates).unwrap_or_else(|| regular.clone());
        Ok(Self {
            font_regular: regular,
            font_medium: medium,
        })
    }

    pub fn render(
        &self,
        logical_w: u32,
        logical_h: u32,
        scale: f32,
        theme: &Theme,
        keys: &[KeyRect],
        mods_state: &StickyMods,
        pressed_id: Option<u32>,
        sensitive: bool,
        has_suggestions: bool,
    ) -> Pixmap {
        let scale = scale.max(0.5);
        let phys_w = ((logical_w as f32) * scale).round().max(1.0) as u32;
        let phys_h = ((logical_h as f32) * scale).round().max(1.0) as u32;
        let mut pixmap = Pixmap::new(phys_w, phys_h).expect("pixmap");
        let w = logical_w as f32;
        let h = logical_h as f32;
        let xf = Transform::from_scale(scale, scale);

        // Outer translucent panel matching namiOS design surface (rounded top corners).
        let outer_r = (16.0 * theme.corners).clamp(4.0, 24.0);
        if let Some(bg_path) = top_rounded_rect(0.0, 0.0, w, h, outer_r) {
            let mut paint = Paint::default();
            paint.set_color(rgba(theme.ground, theme.surface_alpha));
            paint.anti_alias = true;
            pixmap.fill_path(&bg_path, &paint, FillRule::Winding, xf, None);

            // Crisp top & side hairline border.
            let mut stroke = Stroke::default();
            stroke.width = 1.0;
            let mut bpaint = Paint::default();
            bpaint.set_color(rgba(theme.line, if theme.dark { 170 } else { 190 }));
            bpaint.anti_alias = true;
            pixmap.stroke_path(&bg_path, &bpaint, &stroke, xf, None);
        }

        // Subtle status hint in top bar when no suggestion chips are shown.
        if sensitive || (!has_suggestions && mods_state.active_chord_label().is_some()) {
            let msg = if let Some(chord) = mods_state.active_chord_label() {
                format!("Chord armed: {chord}")
            } else {
                "Password field — suggestions hidden".to_string()
            };
            let color = if mods_state.active_chord_label().is_some() {
                theme.accent
            } else {
                theme.muted
            };
            let pad_x = ((w - 1080.0).max(24.0)) * 0.5;
            draw_text_left(
                &mut pixmap,
                &self.font_regular,
                &msg,
                (pad_x + 4.0) * scale,
                (8.0 + (BAR_HEIGHT - 8.0) * 0.5) * scale,
                13.0 * scale,
                color,
                230,
            );
        }

        let key_r = (9.0 * theme.corners).clamp(2.0, 14.0);
        let pill_r = (BAR_HEIGHT - 8.0) * 0.5;

        for k in keys {
            let is_pressed = pressed_id == Some(k.id);
            let mod_state = match k.action {
                KeyAction::Mod(m) => Some(mods_state.get(m)),
                KeyAction::CapsLock if mods_state.caps_lock => Some(ModState::Locked),
                _ => None,
            };

            let (fill_rgb, fill_a, border_rgb, border_a, text_rgb, use_medium) =
                match (mod_state, k.kind) {
                    (Some(ModState::Locked), _) => {
                        (theme.accent, 245, theme.accent, 255, theme.on_accent, true)
                    }
                    (Some(ModState::Armed), _) => (
                        theme.panel.mix(theme.accent, 0.28),
                        245,
                        theme.accent,
                        240,
                        theme.text,
                        true,
                    ),
                    (_, KeyKind::Primary) => (
                        if is_pressed {
                            theme.accent.mix(Rgb::new(0, 0, 0), 0.14)
                        } else {
                            theme.accent
                        },
                        245,
                        theme.accent,
                        255,
                        theme.on_accent,
                        true,
                    ),
                    (_, KeyKind::Suggestion) => (
                        if is_pressed {
                            theme.accent.mix(theme.soft, 0.4)
                        } else {
                            theme.panel
                        },
                        230,
                        theme.line,
                        190,
                        theme.text,
                        true,
                    ),
                    (_, KeyKind::TopAction) => (
                        if is_pressed { theme.accent } else { theme.soft },
                        215,
                        theme.line,
                        170,
                        if is_pressed {
                            theme.on_accent
                        } else {
                            theme.muted
                        },
                        true,
                    ),
                    (_, KeyKind::Special) => (
                        if is_pressed {
                            theme.panel.mix(theme.accent, 0.35)
                        } else {
                            theme.soft
                        },
                        238,
                        theme.line,
                        185,
                        theme.text,
                        true,
                    ),
                    (_, KeyKind::Normal) => (
                        if is_pressed {
                            theme.panel.mix(theme.accent, 0.35)
                        } else {
                            theme.panel
                        },
                        244,
                        theme.line,
                        165,
                        theme.text,
                        false,
                    ),
                };

            let r = match k.kind {
                KeyKind::Suggestion | KeyKind::TopAction => pill_r,
                _ => key_r,
            };

            if let Some(path) = rounded_rect(k.x, k.y, k.w, k.h, r) {
                let mut paint = Paint::default();
                paint.set_color(rgba(fill_rgb, fill_a));
                paint.anti_alias = true;
                pixmap.fill_path(&path, &paint, FillRule::Winding, xf, None);

                let mut stroke = Stroke::default();
                stroke.width = if matches!(mod_state, Some(ModState::Armed | ModState::Locked)) {
                    1.5
                } else {
                    1.0
                };
                let mut bpaint = Paint::default();
                bpaint.set_color(rgba(border_rgb, border_a));
                bpaint.anti_alias = true;
                pixmap.stroke_path(&path, &bpaint, &stroke, xf, None);
            }

            // Tiny lock dot for Locked modifiers / Caps Lock.
            if matches!(mod_state, Some(ModState::Locked)) {
                let mut pb = PathBuilder::new();
                pb.push_circle(k.x + k.w - 9.0, k.y + 9.0, 2.5);
                if let Some(dot) = pb.finish() {
                    let mut p = Paint::default();
                    p.set_color(rgba(text_rgb, 230));
                    p.anti_alias = true;
                    pixmap.fill_path(&dot, &p, FillRule::Winding, xf, None);
                }
            }

            let font_size = match k.kind {
                KeyKind::Suggestion | KeyKind::TopAction => 13.5,
                KeyKind::Special | KeyKind::Primary => {
                    if k.label.len() >= 4 { 13.5 } else { 16.5 }
                }
                KeyKind::Normal => {
                    if k.label == "Space" { 13.0 } else { 18.0 }
                }
            };
            let font = if use_medium {
                &self.font_medium
            } else {
                &self.font_regular
            };
            let display = if k.label == "Space" { "" } else { k.label.as_str() };
            if !display.is_empty() {
                draw_text_centered(
                    &mut pixmap,
                    font,
                    display,
                    (k.x + k.w * 0.5) * scale,
                    (k.y + k.h * 0.5) * scale,
                    font_size * scale,
                    text_rgb,
                    255,
                );
            }
        }

        pixmap
    }

    pub fn write_argb8888(pixmap: &Pixmap, dst: &mut [u8]) {
        // tiny-skia stores premultiplied RGBA; Wayland wl_shm::Argb8888 (little-endian) expects BGRA.
        let src = pixmap.data();
        for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
            d[0] = s[2]; // B
            d[1] = s[1]; // G
            d[2] = s[0]; // R
            d[3] = s[3]; // A
        }
    }

    pub fn save_png(pixmap: &Pixmap, path: &str) -> Result<(), String> {
        let file = fs::File::create(path).map_err(|e| format!("create {path}: {e}"))?;
        let w = std::io::BufWriter::new(file);
        let mut encoder = png::Encoder::new(w, pixmap.width(), pixmap.height());
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        // Convert premultiplied RGBA back to straight RGBA for clean PNG viewers.
        let src = pixmap.data();
        let mut out = vec![0u8; src.len()];
        for (s, d) in src.chunks_exact(4).zip(out.chunks_exact_mut(4)) {
            let a = s[3];
            if a == 0 {
                continue;
            }
            let inv = 255.0 / (a as f32);
            d[0] = ((s[0] as f32) * inv).round().min(255.0) as u8;
            d[1] = ((s[1] as f32) * inv).round().min(255.0) as u8;
            d[2] = ((s[2] as f32) * inv).round().min(255.0) as u8;
            d[3] = a;
        }
        writer.write_image_data(&out).map_err(|e| e.to_string())
    }
}

fn rgba(c: Rgb, a: u8) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, a)
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let k = 0.55228475 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn top_rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w * 0.5).min(h).max(0.0);
    let k = 0.55228475 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x, y + h);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h);
    pb.close();
    pb.finish()
}

fn measure_text(font: &FontArc, text: &str, scale: PxScale) -> f32 {
    let sf = font.as_scaled(scale);
    let mut width = 0.0;
    let mut prev = None;
    for ch in text.chars() {
        let gid = sf.glyph_id(ch);
        if let Some(p) = prev {
            width += sf.kern(p, gid);
        }
        width += sf.h_advance(gid);
        prev = Some(gid);
    }
    width
}

fn draw_text_centered(
    pixmap: &mut Pixmap,
    font: &FontArc,
    text: &str,
    cx: f32,
    cy: f32,
    size: f32,
    color: Rgb,
    alpha: u8,
) {
    let scale = PxScale::from(size);
    let w = measure_text(font, text, scale);
    let sf = font.as_scaled(scale);
    let baseline = cy + (sf.ascent() + sf.descent()) * 0.48;
    draw_text_at(pixmap, font, text, cx - w * 0.5, baseline, scale, color, alpha);
}

fn draw_text_left(
    pixmap: &mut Pixmap,
    font: &FontArc,
    text: &str,
    x: f32,
    cy: f32,
    size: f32,
    color: Rgb,
    alpha: u8,
) {
    let scale = PxScale::from(size);
    let sf = font.as_scaled(scale);
    let baseline = cy + (sf.ascent() + sf.descent()) * 0.48;
    draw_text_at(pixmap, font, text, x, baseline, scale, color, alpha);
}

fn draw_text_at(
    pixmap: &mut Pixmap,
    font: &FontArc,
    text: &str,
    start_x: f32,
    baseline_y: f32,
    scale: PxScale,
    color: Rgb,
    alpha: u8,
) {
    let sf = font.as_scaled(scale);
    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let data = pixmap.data_mut();
    let mut pen_x = start_x;
    let mut prev = None;
    let a_f = alpha as f32 / 255.0;

    for ch in text.chars() {
        let gid = sf.glyph_id(ch);
        if let Some(p) = prev {
            pen_x += sf.kern(p, gid);
        }
        let glyph = gid.with_scale_and_position(scale, ab_glyph::point(pen_x, baseline_y));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px < 0 || py < 0 || px >= pw || py >= ph {
                    return;
                }
                let src_a = (cov * a_f).clamp(0.0, 1.0);
                if src_a <= 0.002 {
                    return;
                }
                let idx = ((py * pw + px) * 4) as usize;
                let inv = 1.0 - src_a;
                // Premultiplied RGBA source-over blend.
                let sr = color.r as f32 * src_a;
                let sg = color.g as f32 * src_a;
                let sb = color.b as f32 * src_a;
                let sa = 255.0 * src_a;
                data[idx] = (sr + data[idx] as f32 * inv).round().min(255.0) as u8;
                data[idx + 1] = (sg + data[idx + 1] as f32 * inv).round().min(255.0) as u8;
                data[idx + 2] = (sb + data[idx + 2] as f32 * inv).round().min(255.0) as u8;
                data[idx + 3] = (sa + data[idx + 3] as f32 * inv).round().min(255.0) as u8;
            });
        }
        pen_x += sf.h_advance(gid);
        prev = Some(gid);
    }
}
