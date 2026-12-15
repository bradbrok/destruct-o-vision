//! Shared colors and sizing for the rack, menus, and floating tools.

use egui::{Color32, FontId, RichText, Stroke, TextStyle, Ui, vec2};

pub const BG: Color32 = Color32::from_rgb(17, 19, 23);
pub const SURFACE: Color32 = Color32::from_rgb(27, 30, 36);
pub const RAISED: Color32 = Color32::from_rgb(42, 46, 54);
pub const LINE: Color32 = Color32::from_rgb(60, 65, 75);
pub const TEXT: Color32 = Color32::from_rgb(240, 242, 246);
pub const MUTED: Color32 = Color32::from_rgb(170, 178, 191);
pub const ACCENT: Color32 = Color32::from_rgb(255, 139, 71);
pub const GREEN: Color32 = Color32::from_rgb(116, 225, 176);
pub const RED: Color32 = Color32::from_rgb(255, 101, 100);

pub fn install(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        for (style, size) in [
            (TextStyle::Body, 14.0),
            (TextStyle::Button, 14.0),
            (TextStyle::Small, 12.0),
        ] {
            s.text_styles.insert(style, FontId::proportional(size));
        }
        s.spacing.button_padding = vec2(8.0, 4.0);
        s.spacing.interact_size.y = 24.0;
        s.spacing.item_spacing = vec2(7.0, 5.0);
        s.spacing.menu_margin = egui::Margin::same(7);
        s.spacing.window_margin = egui::Margin::same(12);
        let v = &mut s.visuals;
        v.panel_fill = SURFACE;
        v.window_fill = SURFACE;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = 8.into();
        v.menu_corner_radius = 6.into();
        v.extreme_bg_color = BG;
        v.weak_text_color = Some(MUTED);
        v.faint_bg_color = Color32::from_white_alpha(6);
        v.selection.bg_fill = Color32::from_rgb(109, 64, 39);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.hyperlink_color = ACCENT;
        v.error_fg_color = RED;
        let w = &mut v.widgets;
        let hover = Color32::from_rgb(57, 63, 75);
        for (widget, fill, line, text) in [
            (&mut w.noninteractive, SURFACE, LINE, TEXT),
            (&mut w.inactive, RAISED, LINE, TEXT),
            (&mut w.hovered, hover, MUTED, Color32::WHITE),
            (&mut w.active, BG, ACCENT, ACCENT),
            (&mut w.open, RAISED, ACCENT, TEXT),
        ] {
            widget.corner_radius = 4.into();
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0, line);
            widget.fg_stroke = Stroke::new(1.0, text);
            widget.expansion = 0.0;
        }
    });
}

pub fn caption(text: &str) -> RichText {
    RichText::new(text)
        .monospace()
        .size(12.0)
        .extra_letter_spacing(1.2)
        .color(MUTED)
}

pub fn primary(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(BG).size(14.0))
            .fill(ACCENT)
            .min_size(vec2(98.0, 28.0)),
    )
}
