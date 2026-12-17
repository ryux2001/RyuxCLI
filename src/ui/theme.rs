//! Paleta AMOLED negro puro estilo Warp, tipografia monoespaciada, bordes finos y estilos.

use std::path::Path;

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Rounding, Stroke, Style,
    TextStyle, Visuals,
};

// --- Paleta base AMOLED ---
pub const BG_APP: Color32 = Color32::BLACK;
pub const BG_SIDEBAR: Color32 = Color32::BLACK;
pub const BG_CARD: Color32 = Color32::from_rgb(9, 9, 11);
pub const BG_CARD_HOVER: Color32 = Color32::from_rgb(17, 17, 21);
pub const BG_CARD_ACTIVE: Color32 = Color32::from_rgb(24, 24, 30);
pub const BG_PANE_HEADER_ACTIVE: Color32 = Color32::from_rgb(12, 12, 15);
pub const BG_INPUT: Color32 = Color32::BLACK;
pub const BG_BADGE: Color32 = Color32::from_rgb(14, 14, 18);

// --- Bordes ---
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(30, 30, 36);
pub const BORDER_ACTIVE: Color32 = Color32::from_rgb(68, 70, 80);

// --- Texto y acentos ---
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(242, 244, 248);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(154, 158, 168);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(126, 131, 142);
pub const TEXT_BOLD_BRIGHT: Color32 = Color32::from_rgb(248, 250, 255);
pub const CURSOR_TEXT_DARK: Color32 = Color32::from_rgb(10, 12, 16);

pub const ACCENT_BLUE: Color32 = Color32::from_rgb(88, 166, 255);
pub const ACCENT_GREEN: Color32 = Color32::from_rgb(63, 185, 80);
pub const ACCENT_GREEN_DIM: Color32 = Color32::from_rgb(46, 138, 64);
#[allow(dead_code)]
pub const ACCENT_AMBER: Color32 = Color32::from_rgb(210, 153, 34);
pub const ACCENT_RED: Color32 = Color32::from_rgb(248, 81, 73);

/// Tamano de fuente monoespaciada usada en la salida y el input de terminal.
pub const TERMINAL_FONT_SIZE: f32 = 13.5;

/// Aplica el tema AMOLED minimalista y registra fuentes de respaldo de Windows.
pub fn apply_theme(ctx: &egui::Context) {
    install_windows_font_fallbacks(ctx);
    ctx.set_theme(egui::Theme::Dark);

    let mut visuals = Visuals::dark();
    visuals.dark_mode = true;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.panel_fill = BG_APP;
    visuals.window_fill = BG_CARD;
    visuals.extreme_bg_color = BG_INPUT;
    visuals.faint_bg_color = BG_CARD;
    visuals.code_bg_color = BG_CARD;

    visuals.window_rounding = Rounding::same(10.0);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.menu_rounding = Rounding::same(8.0);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(88, 166, 255, 65);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_BLUE);

    visuals.widgets.noninteractive.bg_fill = BG_SIDEBAR;
    visuals.widgets.noninteractive.weak_bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.rounding = Rounding::same(6.0);

    visuals.widgets.inactive.bg_fill = BG_CARD;
    visuals.widgets.inactive.weak_bg_fill = BG_CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = Rounding::same(6.0);

    visuals.widgets.hovered.bg_fill = BG_CARD_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_CARD_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_ACTIVE);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.rounding = Rounding::same(6.0);

    visuals.widgets.active.bg_fill = BG_CARD_ACTIVE;
    visuals.widgets.active.weak_bg_fill = BG_CARD_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.active.rounding = Rounding::same(6.0);

    let mut style = Style {
        visuals,
        ..Style::default()
    };

    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.scroll.bar_width = 7.0;

    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(TERMINAL_FONT_SIZE, FontFamily::Monospace),
    );
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(13.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(16.0, FontFamily::Proportional),
    );

    ctx.set_style(style);
}

/// Agrega fuentes estandar de Windows como respaldo para evitar glifos `□` en flechas y simbolos Unicode.
fn install_windows_font_fallbacks(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let candidates = [
        ("win_segoeui", r"C:\Windows\Fonts\segoeui.ttf", FontFamily::Proportional),
        ("win_seguisym", r"C:\Windows\Fonts\seguisym.ttf", FontFamily::Proportional),
        ("win_consola", r"C:\Windows\Fonts\consola.ttf", FontFamily::Monospace),
        ("win_seguisym_mono", r"C:\Windows\Fonts\seguisym.ttf", FontFamily::Monospace),
    ];

    let mut loaded_any = false;
    for (id, path_str, family) in candidates {
        let path = Path::new(path_str);
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .entry(id.to_string())
                .or_insert_with(|| FontData::from_owned(bytes));
            if let Some(list) = fonts.families.get_mut(&family) {
                list.push(id.to_string());
            }
            loaded_any = true;
        }
    }

    if loaded_any {
        ctx.set_fonts(fonts);
    }
}

/// Convierte un color ANSI de `vt100` a un `Color32` armonizado con la paleta oscura.
pub fn ansi_to_color32(color: vt100::Color, is_fg: bool) -> Color32 {
    match color {
        vt100::Color::Default => {
            if is_fg {
                TEXT_PRIMARY
            } else {
                Color32::TRANSPARENT
            }
        }
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        vt100::Color::Idx(idx) => xterm_256_color(idx),
    }
}

fn xterm_256_color(idx: u8) -> Color32 {
    const ANSI_16: [Color32; 16] = [
        Color32::from_rgb(33, 38, 45),    // 0: Black
        Color32::from_rgb(248, 81, 73),   // 1: Red
        Color32::from_rgb(63, 185, 80),   // 2: Green
        Color32::from_rgb(210, 153, 34),  // 3: Yellow
        Color32::from_rgb(88, 166, 255),  // 4: Blue
        Color32::from_rgb(188, 140, 255), // 5: Magenta
        Color32::from_rgb(57, 197, 207),  // 6: Cyan
        Color32::from_rgb(201, 209, 217), // 7: White
        Color32::from_rgb(110, 118, 129), // 8: Bright Black
        Color32::from_rgb(255, 123, 114), // 9: Bright Red
        Color32::from_rgb(86, 211, 100),  // 10: Bright Green
        Color32::from_rgb(227, 179, 65),  // 11: Bright Yellow
        Color32::from_rgb(121, 192, 255), // 12: Bright Blue
        Color32::from_rgb(210, 168, 255), // 13: Bright Magenta
        Color32::from_rgb(86, 212, 221),  // 14: Bright Cyan
        Color32::from_rgb(240, 246, 252), // 15: Bright White
    ];

    match idx {
        0..=15 => ANSI_16[idx as usize],
        16..=231 => {
            let n = idx - 16;
            let r = n / 36;
            let g = (n % 36) / 6;
            let b = n % 6;
            let to_channel = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Color32::from_rgb(to_channel(r), to_channel(g), to_channel(b))
        }
        232..=255 => {
            let level = 8 + (idx - 232) * 10;
            Color32::from_rgb(level, level, level)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_colors_map_correctly() {
        assert_eq!(ansi_to_color32(vt100::Color::Default, true), TEXT_PRIMARY);
        assert_eq!(
            ansi_to_color32(vt100::Color::Default, false),
            Color32::TRANSPARENT
        );
        assert_eq!(
            ansi_to_color32(vt100::Color::Rgb(10, 20, 30), true),
            Color32::from_rgb(10, 20, 30)
        );
        // xterm 196 = pure bright red (r=5, g=0, b=0 -> 255, 0, 0)
        assert_eq!(
            ansi_to_color32(vt100::Color::Idx(196), true),
            Color32::from_rgb(255, 0, 0)
        );
    }
}
