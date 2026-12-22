//! Theme tokens shared across the desktop views; no image or font dependencies.
use eframe::egui::{self, Color32, CornerRadius, Shadow};

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub surface: Color32,
    pub surface2: Color32,
    pub surface3: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub dim: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub selected_border: Color32,
    pub primary: Color32,
    pub primary2: Color32,
    pub green: Color32,
    pub green_bg: Color32,
    pub green_border: Color32,
    pub red: Color32,
    pub red_bg: Color32,
    pub red_border: Color32,
    pub amber: Color32,
    pub amber_bg: Color32,
    pub amber_border: Color32,
    pub purple: Color32,
    pub purple_bg: Color32,
    pub purple_border: Color32,
    pub diff_add: Color32,
    pub diff_del: Color32,
    pub gutter: Color32,
    pub card_shadow: Shadow,
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        let c = Color32::from_rgb;
        if dark {
            Self {
                dark,
                bg: c(11, 17, 29),
                surface: c(17, 24, 39),
                surface2: c(15, 22, 35),
                surface3: c(26, 35, 54),
                text: c(248, 250, 252),
                muted: c(148, 163, 184),
                dim: c(100, 116, 139),
                // egui blends translucent fills in linear light, which turns the
                // prototype's 12% dark tints neon. Store the sRGB-composited result.
                border: c(36, 42, 56),
                border_strong: c(53, 59, 71),
                hover: c(27, 34, 48),
                selected: c(23, 40, 70),
                selected_border: c(36, 72, 132),
                primary: c(59, 130, 246),
                primary2: c(99, 102, 241),
                green: c(74, 222, 128),
                green_bg: c(19, 45, 46),
                green_border: c(33, 89, 67),
                red: c(248, 113, 113),
                red_bg: c(44, 29, 42),
                red_border: c(95, 50, 60),
                amber: c(251, 191, 36),
                amber_bg: c(44, 40, 36),
                amber_border: c(96, 78, 36),
                purple: c(167, 139, 250),
                purple_bg: c(32, 32, 64),
                purple_border: c(66, 59, 111),
                diff_add: c(14, 39, 37),
                diff_del: c(38, 23, 34),
                gutter: c(13, 20, 32),
                card_shadow: Shadow { offset: [0, 6], blur: 24, spread: 0, color: rgba(0, 0, 0, 92) },
            }
        } else {
            Self {
                dark,
                bg: c(245, 247, 250),
                surface: c(255, 255, 255),
                surface2: c(248, 250, 252),
                surface3: c(241, 245, 249),
                text: c(15, 23, 42),
                muted: c(82, 96, 119),
                dim: c(132, 146, 166),
                border: rgba(15, 23, 42, 20),
                border_strong: rgba(15, 23, 42, 38),
                hover: rgba(15, 23, 42, 9),
                selected: rgba(37, 99, 235, 20),
                selected_border: rgba(37, 99, 235, 77),
                primary: c(37, 99, 235),
                primary2: c(79, 70, 229),
                green: c(22, 163, 74),
                green_bg: c(236, 253, 245),
                green_border: c(187, 247, 208),
                red: c(220, 38, 38),
                red_bg: c(254, 242, 242),
                red_border: c(254, 202, 202),
                amber: c(217, 119, 6),
                amber_bg: c(255, 251, 235),
                amber_border: c(253, 230, 138),
                purple: c(124, 58, 237),
                purple_bg: c(245, 243, 255),
                purple_border: c(221, 214, 254),
                diff_add: c(236, 253, 245),
                diff_del: c(254, 242, 242),
                gutter: c(248, 250, 252),
                card_shadow: Shadow { offset: [0, 8], blur: 24, spread: 0, color: rgba(15, 23, 42, 18) },
            }
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, dark: bool) {
    let p = Palette::new(dark);
    let mut style = (*ctx.style()).clone();
    style.visuals = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };

    let v = &mut style.visuals;
    v.override_text_color = Some(p.text);
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.window_stroke = egui::Stroke::new(1.0_f32, p.border_strong);
    v.window_corner_radius = CornerRadius::same(16);
    v.window_shadow = p.card_shadow;
    v.popup_shadow = Shadow { offset: [0, 8], blur: 28, spread: 0, color: rgba(0, 0, 0, if dark { 110 } else { 34 }) };
    v.menu_corner_radius = CornerRadius::same(10);
    v.extreme_bg_color = p.surface2;
    v.faint_bg_color = p.surface2;
    v.code_bg_color = p.surface2;
    v.hyperlink_color = p.primary;
    v.selection.bg_fill = p.selected;
    v.selection.stroke = egui::Stroke::new(1.0_f32, p.primary);

    let widgets = &mut v.widgets;
    widgets.noninteractive.fg_stroke.color = p.text;
    widgets.noninteractive.bg_stroke.color = p.border;
    widgets.noninteractive.bg_fill = p.surface;
    widgets.noninteractive.weak_bg_fill = p.surface;
    widgets.noninteractive.corner_radius = CornerRadius::same(10);

    widgets.inactive.fg_stroke.color = p.text;
    widgets.inactive.bg_stroke.color = p.border_strong;
    widgets.inactive.bg_fill = p.surface2;
    widgets.inactive.weak_bg_fill = p.surface2;
    widgets.inactive.corner_radius = CornerRadius::same(10);
    widgets.inactive.expansion = 0.0;

    widgets.hovered.fg_stroke.color = p.text;
    widgets.hovered.bg_stroke.color = p.border_strong;
    widgets.hovered.bg_fill = p.surface3;
    widgets.hovered.weak_bg_fill = p.surface3;
    widgets.hovered.corner_radius = CornerRadius::same(10);
    widgets.hovered.expansion = 0.0;

    widgets.active.fg_stroke.color = p.text;
    widgets.active.bg_stroke.color = p.primary;
    widgets.active.bg_fill = p.selected;
    widgets.active.weak_bg_fill = p.selected;
    widgets.active.corner_radius = CornerRadius::same(10);
    widgets.active.expansion = 0.0;

    widgets.open.fg_stroke.color = p.text;
    widgets.open.bg_stroke.color = p.border_strong;
    widgets.open.bg_fill = p.surface3;
    widgets.open.weak_bg_fill = p.surface3;
    widgets.open.corner_radius = CornerRadius::same(10);

    let mut scroll = egui::style::ScrollStyle::thin();
    scroll.floating = true;
    scroll.bar_inner_margin = 2.0;
    scroll.bar_outer_margin = 2.0;
    scroll.floating_width = 5.0;
    style.spacing.scroll = scroll;
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.interact_size = egui::vec2(36.0, 30.0);
    style.spacing.menu_margin = egui::Margin::same(6);
    style.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(13.5));
    style.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));
    style.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(11.5));
    style.text_styles.insert(egui::TextStyle::Heading, egui::FontId::proportional(20.0));
    style.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(12.5));
    ctx.set_style(style);
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "google-sans".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/fonts/GoogleSans-Regular.ttf")).into(),
    );
    fonts.font_data.insert(
        "google-sans-code".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/fonts/GoogleSansCode-Regular.ttf")).into(),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "google-sans".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .insert(0, "google-sans-code".to_owned());
    ctx.set_fonts(fonts);
}

/// Shared brand rasters generated from branding/app-icon.svg and branding/symbol.svg.
const ICON_SIZE: usize = 128;
const ICON_RGBA: &[u8; ICON_SIZE * ICON_SIZE * 4] = include_bytes!("../assets/diffzero-icon.rgba");
const SYMBOL_RGBA: &[u8; ICON_SIZE * ICON_SIZE * 4] = include_bytes!("../assets/diffzero-symbol.rgba");

pub fn brand_texture(ctx: &egui::Context) -> egui::TextureHandle {
    ctx.load_texture(
        "diffzero-brand",
        egui::ColorImage::from_rgba_unmultiplied([ICON_SIZE, ICON_SIZE], SYMBOL_RGBA),
        egui::TextureOptions::LINEAR,
    )
}

pub fn icon() -> egui::IconData {
    egui::IconData { rgba: ICON_RGBA.to_vec(), width: ICON_SIZE as u32, height: ICON_SIZE as u32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icon_dimensions() {
        let i = icon();
        assert_eq!(i.rgba.len(), (i.width * i.height * 4) as usize);
        assert!(i.rgba.chunks_exact(4).any(|p| p[3] == 0));
        assert!(i.rgba.chunks_exact(4).any(|p| p == [255, 255, 255, 255]));
    }
    #[test]
    fn semantic_palette_tokens_are_distinct() {
        for dark in [false, true] {
            let p = Palette::new(dark);
            assert_ne!(p.text, p.bg);
            assert_ne!(p.green, p.red);
            assert_ne!(p.surface, p.bg);
        }
    }
}
