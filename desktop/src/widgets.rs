//! Small custom-painted controls used by the redesigned desktop UI.
//! They share the prototype's rounded cards, compact pills, and line icons.
use crate::theme::Palette;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Layout, Margin, Pos2, Rect, Response, RichText,
    Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};

pub const ROW_HEIGHT: f32 = 34.0;
const RADIUS: u8 = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Folder,
    File,
    Swap,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    ArrowRight,
    Search,
    Moon,
    Sun,
    Help,
    Refresh,
    Close,
    Dot,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonTone {
    Outline,
    Soft,
    Danger,
}

pub fn alpha(color: Color32, alpha: u8) -> Color32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

fn measure(ui: &Ui, text: &str, font: FontId, color: Color32) -> Vec2 {
    ui.painter().layout_no_wrap(text.to_owned(), font, color).size()
}

fn cursor(ui: &Ui, response: &Response, enabled: bool) {
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
}

pub fn rounded_rect(painter: &egui::Painter, rect: Rect, radius: u8, fill: Color32, stroke: Option<Stroke>) {
    let cr = CornerRadius::same(radius);
    painter.rect_filled(rect, cr, fill);
    if let Some(stroke) = stroke {
        painter.rect_stroke(rect, cr, stroke, StrokeKind::Inside);
    }
}

pub fn ambient_glow(painter: &egui::Painter, p: &Palette, center: Pos2) {
    let primary = alpha(p.primary, if p.dark { 3 } else { 11 });
    painter.add(
        egui::Shadow { offset: [0, 0], blur: 110, spread: 0, color: primary }
            .as_shape(Rect::from_center_size(center, egui::vec2(360.0, 120.0)), 120),
    );
    let violet = alpha(p.primary2, if p.dark { 2 } else { 8 });
    painter.add(
        egui::Shadow { offset: [0, 0], blur: 72, spread: 0, color: violet }
            .as_shape(Rect::from_center_size(center + egui::vec2(110.0, -12.0), egui::vec2(220.0, 120.0)), 110),
    );
}

pub fn hline(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0_f32, color));
}

/// A compact pill badge; returns the painted size so rows can right-align it.
pub fn paint_pill(
    painter: &egui::Painter,
    rect: Rect,
    text: &str,
    fg: Color32,
    bg: Color32,
    border: Color32,
    font_size: f32,
) {
    rounded_rect(painter, rect, 10, bg, Some(Stroke::new(1.0_f32, border)));
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(font_size),
        fg,
    );
}

pub fn pill_width(ui: &Ui, text: &str, font_size: f32) -> f32 {
    measure(ui, text, FontId::proportional(font_size), ui.visuals().text_color()).x + 16.0
}

pub fn status_style(status: crate::model::Status, p: &Palette) -> (&'static str, Color32, Color32, Color32) {
    use crate::model::Status;
    match status {
        Status::Added => ("Added", p.green, p.green_bg, p.green_border),
        Status::Removed => ("Removed", p.red, p.red_bg, p.red_border),
        Status::Modified => ("Edited", p.amber, p.amber_bg, p.amber_border),
        Status::TypeChanged => ("Type changed", p.purple, p.purple_bg, p.purple_border),
    }
}

pub fn paint_spinner_at(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32, time: f64) {
    let phase = (time * 2.4) as f32;
    for i in 0..10 {
        let a = phase + i as f32 * std::f32::consts::TAU / 10.0;
        let fade = (i as f32 / 10.0).clamp(0.12, 1.0);
        let from = center + egui::vec2(a.cos(), a.sin()) * radius * 0.45;
        let to = center + egui::vec2(a.cos(), a.sin()) * radius;
        painter.line_segment([from, to], Stroke::new((radius * 0.32).max(1.4), alpha(color, (fade * 255.0) as u8)));
    }
}

pub fn spinner(ui: &mut Ui, size: f32, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), Sense::hover());
    let time = ui.input(|i| i.time);
    paint_spinner_at(ui.painter(), rect.center(), size * 0.5, color, time);
    response
}

pub fn busy_inline(ui: &mut Ui, label: &str, p: &Palette) {
    spinner(ui, 13.0, p.muted);
    ui.label(RichText::new(label).size(11.5).color(p.muted));
}

fn paint_icon_poly(painter: &egui::Painter, points: &[Pos2], stroke: Stroke) {
    if points.len() >= 2 {
        painter.add(Shape::line(points.to_vec(), stroke));
    }
}

pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32, stroke_px: f32) {
    let s = rect.width().min(rect.height()) / 24.0;
    let offset = rect.center() - egui::vec2(12.0 * s, 12.0 * s);
    let g = |x: f32, y: f32| offset + egui::vec2(x * s, y * s);
    let stroke = Stroke::new(stroke_px.max(1.0), color);
    match icon {
        Icon::Folder => {
            let pts = [
                g(2.8, 7.2), g(2.8, 18.4), g(4.4, 20.2), g(19.8, 20.2), g(21.4, 18.6),
                g(21.4, 9.6), g(19.8, 8.0), g(12.2, 8.0), g(10.4, 5.6), g(4.8, 5.6),
            ];
            painter.add(Shape::closed_line(pts.to_vec(), stroke));
        }
        Icon::File => {
            let pts = [
                g(14.0, 3.2), g(6.2, 3.2), g(4.6, 4.8), g(4.6, 19.2),
                g(6.2, 20.8), g(17.8, 20.8), g(19.4, 19.2), g(19.4, 8.4),
            ];
            painter.add(Shape::closed_line(pts.to_vec(), stroke));
            paint_icon_poly(painter, &[g(14.0, 3.2), g(14.0, 8.4), g(19.4, 8.4)], stroke);
        }
        Icon::Swap => {
            paint_icon_poly(painter, &[g(7.0, 9.0), g(12.0, 4.5), g(17.0, 9.0)], stroke);
            paint_icon_poly(painter, &[g(7.0, 15.0), g(12.0, 19.5), g(17.0, 15.0)], stroke);
        }
        Icon::ChevronLeft => paint_icon_poly(painter, &[g(14.8, 6.0), g(8.8, 12.0), g(14.8, 18.0)], stroke),
        Icon::ChevronRight => paint_icon_poly(painter, &[g(9.2, 6.0), g(15.2, 12.0), g(9.2, 18.0)], stroke),
        Icon::ChevronDown => paint_icon_poly(painter, &[g(6.0, 9.0), g(12.0, 15.0), g(18.0, 9.0)], stroke),
        Icon::ArrowRight => {
            paint_icon_poly(painter, &[g(4.0, 12.0), g(20.0, 12.0)], stroke);
            paint_icon_poly(painter, &[g(13.0, 5.0), g(20.0, 12.0), g(13.0, 19.0)], stroke);
        }
        Icon::Search => {
            painter.circle_stroke(g(11.0, 11.0), 6.8 * s, stroke);
            paint_icon_poly(painter, &[g(16.2, 16.2), g(20.8, 20.8)], stroke);
        }
        Icon::Moon => {
            let point = |cx: f32, cy: f32, r: f32, deg: f32| {
                let a = deg.to_radians();
                g(cx + r * a.cos(), cy + r * a.sin())
            };
            let mut pts = Vec::new();
            let mut angle = -94.2_f32;
            while angle > -350.4 {
                pts.push(point(12.0, 12.0, 8.6, angle));
                angle -= 18.0;
            }
            pts.push(point(12.0, 12.0, 8.6, -350.4));
            let mut angle = 53.1_f32;
            while angle < 222.3 {
                pts.push(point(16.4, 8.0, 6.8, angle));
                angle += 14.0;
            }
            pts.push(point(16.4, 8.0, 6.8, 222.3));
            paint_icon_poly(painter, &pts, stroke);
        }
        Icon::Sun => {
            painter.circle_stroke(g(12.0, 12.0), 3.6 * s, stroke);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let dir = egui::vec2(a.cos(), a.sin());
                painter.line_segment([g(12.0, 12.0) + dir * 6.2 * s, g(12.0, 12.0) + dir * 8.8 * s], stroke);
            }
        }
        Icon::Help => {
            painter.circle_stroke(g(12.0, 12.0), 9.2 * s, stroke);
            painter.text(g(12.0, 12.7), Align2::CENTER_CENTER, "?", FontId::proportional(14.0 * s), color);
        }
        Icon::Refresh => {
            let mut pts = Vec::new();
            let mut angle = -50.0_f32;
            while angle <= 232.0 {
                let a = angle.to_radians();
                pts.push(g(12.0 + 8.0 * a.cos(), 12.0 + 8.0 * a.sin()));
                angle += 14.0;
            }
            paint_icon_poly(painter, &pts, stroke);
            let start = g(12.0 + 8.0 * (-50.0_f32).to_radians().cos(), 12.0 + 8.0 * (-50.0_f32).to_radians().sin());
            painter.line_segment([start, start + egui::vec2(-3.4, 0.8) * s], stroke);
            painter.line_segment([start, start + egui::vec2(-0.4, 3.6) * s], stroke);
        }
        Icon::Close => {
            paint_icon_poly(painter, &[g(6.0, 6.0), g(18.0, 18.0)], stroke);
            paint_icon_poly(painter, &[g(18.0, 6.0), g(6.0, 18.0)], stroke);
        }
        Icon::Dot => {
            painter.circle_filled(g(12.0, 12.0), 4.2 * s, color);
        }
    }
}

pub fn icon_button(ui: &mut Ui, icon: Icon, p: &Palette, tooltip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.painter().rect_filled(rect, CornerRadius::same(8), p.hover);
    }
    paint_icon(ui.painter(), rect.shrink(8.0), icon, if hovered { p.text } else { p.muted }, 1.6);
    cursor(ui, &response, true);
    response.on_hover_text(tooltip)
}

pub fn round_icon_button_at(ui: &mut Ui, rect: Rect, id: egui::Id, icon: Icon, p: &Palette, tooltip: &str) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    let painter = ui.painter();
    painter.add(
        egui::Shadow { offset: [0, 2], blur: 8, spread: 0, color: alpha(Color32::BLACK, if p.dark { 90 } else { 28 }) }
            .as_shape(rect, CornerRadius::same(14)),
    );
    rounded_rect(
        painter,
        rect,
        14,
        if response.hovered() { p.surface3 } else { p.surface },
        Some(Stroke::new(1.0_f32, p.border_strong)),
    );
    paint_icon(painter, rect.shrink(7.5), icon, if response.hovered() { p.text } else { p.muted }, 1.6);
    cursor(ui, &response, true);
    response.on_hover_text(tooltip)
}

/// Primary gradient-style action with a soft colored shadow and optional spinner.
pub fn primary_button(
    ui: &mut Ui,
    label: &str,
    icon: Option<Icon>,
    width: f32,
    height: f32,
    p: &Palette,
    enabled: bool,
    busy: bool,
) -> Response {
    let sense = if enabled && !busy { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), sense);
    let painter = ui.painter();
    if enabled || busy {
        painter.add(
            egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: alpha(p.primary, if p.dark { 90 } else { 70 }) }
                .as_shape(rect, CornerRadius::same(12)),
        );
        rounded_rect(painter, rect, 12, p.primary, None);
        if response.hovered() {
            painter.rect_filled(rect, CornerRadius::same(12), alpha(Color32::WHITE, 18));
        }
        if response.is_pointer_button_down_on() {
            painter.rect_filled(rect, CornerRadius::same(12), alpha(Color32::BLACK, 20));
        }
    } else {
        rounded_rect(painter, rect, 12, p.surface3, Some(Stroke::new(1.0_f32, p.border)));
    }
    let fg = if enabled || busy { Color32::WHITE } else { p.dim };
    let font = FontId::proportional(13.5);
    let text_size = measure(ui, label, font.clone(), fg);
    let icon_size = 15.0;
    let gap = 7.0;
    let spinner_w = if busy { 15.0 + 6.0 } else { 0.0 };
    let icon_w = if icon.is_some() && !busy { icon_size + gap } else { 0.0 };
    let total = text_size.x + spinner_w + icon_w;
    let start_x = rect.center().x - total * 0.5;
    if busy {
        let time = ui.input(|i| i.time);
        paint_spinner_at(painter, egui::pos2(start_x + 7.5, rect.center().y), 7.5, fg, time);
    }
    let text_x = start_x + spinner_w;
    painter.text(
        egui::pos2(text_x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    if let Some(icon) = icon {
        if !busy {
            let icon_rect = Rect::from_center_size(
                egui::pos2(text_x + text_size.x + gap + icon_size * 0.5, rect.center().y),
                egui::vec2(icon_size, icon_size),
            );
            paint_icon(painter, icon_rect, icon, fg, 2.0);
        }
    }
    cursor(ui, &response, enabled && !busy);
    response
}

fn button_paint(
    ui: &mut Ui,
    label: &str,
    icon: Option<Icon>,
    icon_right: Option<Icon>,
    width: f32,
    height: f32,
    p: &Palette,
    enabled: bool,
    tone: ButtonTone,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, height),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    let (fg, bg, border) = match tone {
        ButtonTone::Outline => (if enabled { p.text } else { p.dim }, p.surface, p.border_strong),
        ButtonTone::Soft => (if enabled { p.text } else { p.dim }, p.surface3, p.border_strong),
        ButtonTone::Danger => (if enabled { p.red } else { p.dim }, p.surface, p.border_strong),
    };
    let hovered = enabled && response.hovered();
    let painter = ui.painter();
    rounded_rect(
        painter,
        rect,
        9,
        if hovered { p.surface3 } else { bg },
        Some(Stroke::new(1.0_f32, if hovered { p.border_strong } else { border })),
    );
    let font = FontId::proportional(12.0);
    let text_size = measure(ui, label, font.clone(), fg);
    let icon_a = icon.map_or(0.0, |_| 14.0 + 6.0);
    let icon_b = icon_right.map_or(0.0, |_| 14.0 + 6.0);
    let total = icon_a + text_size.x + icon_b;
    let start = rect.center().x - total * 0.5;
    if let Some(icon) = icon {
        let r = Rect::from_center_size(egui::pos2(start + 7.0, rect.center().y), egui::vec2(14.0, 14.0));
        let icon_color = if icon == Icon::Dot {
            p.green
        } else if matches!(tone, ButtonTone::Danger) {
            fg
        } else {
            p.muted
        };
        paint_icon(painter, r, icon, icon_color, 1.6);
    }
    painter.text(
        egui::pos2(start + icon_a, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    if let Some(icon) = icon_right {
        let center_x = start + icon_a + text_size.x + 6.0 + 7.0;
        let r = Rect::from_center_size(egui::pos2(center_x, rect.center().y), egui::vec2(14.0, 14.0));
        paint_icon(painter, r, icon, p.muted, 1.6);
    }
    cursor(ui, &response, enabled);
    response
}

pub fn outline_button(ui: &mut Ui, label: &str, icon: Option<Icon>, height: f32, p: &Palette, enabled: bool) -> Response {
    let font = FontId::proportional(12.0);
    let text_w = measure(ui, label, font, p.text).x;
    let width = text_w + 24.0 + if icon.is_some() { 20.0 } else { 0.0 };
    button_paint(ui, label, icon, None, width, height, p, enabled, ButtonTone::Outline)
}

pub fn outline_button_sized(
    ui: &mut Ui,
    label: &str,
    icon: Option<Icon>,
    icon_right: Option<Icon>,
    width: f32,
    height: f32,
    p: &Palette,
    enabled: bool,
    tone: ButtonTone,
) -> Response {
    button_paint(ui, label, icon, icon_right, width, height, p, enabled, tone)
}

/// Text-link style button with optional 14px icon.
pub fn link_button(
    ui: &mut Ui,
    label: &str,
    icon: Option<Icon>,
    icon_right: Option<Icon>,
    p: &Palette,
    accent: bool,
) -> Response {
    let font = FontId::proportional(12.0);
    let color = if accent { p.primary } else { p.muted };
    let text_w = measure(ui, label, font.clone(), color).x;
    let icon_w = if icon.is_some() || icon_right.is_some() { 14.0 + 4.0 } else { 0.0 };
    let width = text_w + icon_w + 12.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 26.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(7), p.hover);
    }
    let start = rect.center().x - (text_w + icon_w) * 0.5;
    if let Some(icon) = icon {
        let r = Rect::from_center_size(egui::pos2(start + 7.0, rect.center().y), egui::vec2(14.0, 14.0));
        paint_icon(ui.painter(), r, icon, color, 1.6);
    }
    let text_x = start + if icon.is_some() { 18.0 } else { 0.0 };
    ui.painter().text(
        egui::pos2(text_x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        color,
    );
    if let Some(icon) = icon_right {
        let r = Rect::from_center_size(
            egui::pos2(text_x + text_w + 4.0 + 7.0, rect.center().y),
            egui::vec2(14.0, 14.0),
        );
        paint_icon(ui.painter(), r, icon, color, 1.6);
    }
    cursor(ui, &response, true);
    response
}

/// Custom single-line text field with the redesign's rounded surface, icon slot and focus ring.
pub fn text_input(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    value: &mut String,
    hint: &str,
    width: f32,
    height: f32,
    p: &Palette,
    enabled: bool,
    mono: bool,
    leading: Option<Icon>,
) -> Response {
    ui.push_id(id_salt, |ui| {
        let (outer, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
        let bg_idx = ui.painter().add(Shape::Noop);
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(outer.shrink2(egui::vec2(1.0, 0.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.add_space(10.0);
        if let Some(icon) = leading {
            let (r, _) = child.allocate_exact_size(egui::vec2(15.0, 15.0), Sense::hover());
            paint_icon(child.painter(), r, icon, p.dim, 1.6);
            child.add_space(5.0);
        }
        let font = if mono { FontId::monospace(12.5) } else { FontId::proportional(13.0) };
        let hint_color = p.dim;
        let text_color = if enabled { p.text } else { p.dim };
        let remaining = (child.available_width() - 10.0).max(12.0);
        let response = child.add(
            egui::TextEdit::singleline(value)
                .frame(false)
                .margin(Margin::ZERO)
                .font(font.clone())
                .text_color(text_color)
                .hint_text(RichText::new(hint).font(font).color(hint_color))
                .desired_width(remaining)
                .interactive(enabled),
        );
        let border = if response.has_focus() && enabled { p.selected_border } else { p.border };
        let shape = egui::epaint::RectShape::new(
            outer,
            CornerRadius::same(RADIUS),
            if enabled { p.surface2 } else { p.surface3 },
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
        ui.painter().set(bg_idx, shape);
        response
    })
    .inner
}

/// Borderless transparent input used inside the already-framed folder rows.
pub fn plain_input(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    value: &mut String,
    width: f32,
    height: f32,
    p: &Palette,
    enabled: bool,
    mono: bool,
) -> Response {
    ui.push_id(id_salt, |ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let font = if mono { FontId::monospace(12.5) } else { FontId::proportional(13.0) };
        child.add(
            egui::TextEdit::singleline(value)
                .frame(false)
                .margin(Margin::ZERO)
                .font(font.clone())
                .text_color(if enabled { p.text } else { p.dim })
                .hint_text(RichText::new("Folder path").font(font).color(p.dim))
                .desired_width(width.max(20.0))
                .interactive(enabled),
        )
    })
    .inner
}

/// Controlled segmented selector. Returns true when the selection changes.
pub fn segmented(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    options: &[&str],
    selected: &mut usize,
    width: f32,
    height: f32,
    p: &Palette,
    enabled: bool,
) -> bool {
    ui.push_id(id_salt, |ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
        rounded_rect(
            ui.painter(),
            rect,
            9,
            p.surface2,
            Some(Stroke::new(1.0_f32, p.border)),
        );
        let inner = rect.shrink(3.0);
        let seg_w = inner.width() / options.len() as f32;
        let mut changed = false;
        for (i, label) in options.iter().enumerate() {
            let seg_rect = Rect::from_min_size(
                egui::pos2(inner.left() + seg_w * i as f32, inner.top()),
                egui::vec2(seg_w, inner.height()),
            );
            let response = ui.interact(
                seg_rect,
                ui.id().with(("seg", i)),
                if enabled { Sense::click() } else { Sense::hover() },
            );
            let active = *selected == i;
            if active {
                ui.painter().rect_filled(seg_rect.shrink(1.0), CornerRadius::same(7), p.surface);
                ui.painter().rect_stroke(
                    seg_rect.shrink(1.0),
                    CornerRadius::same(7),
                    Stroke::new(1.0_f32, p.border),
                    StrokeKind::Inside,
                );
            } else if response.hovered() && enabled {
                ui.painter().rect_filled(seg_rect.shrink(1.0), CornerRadius::same(7), p.hover);
            }
            ui.painter().text(
                seg_rect.center(),
                Align2::CENTER_CENTER,
                *label,
                FontId::proportional(11.5),
                if active { p.text } else { p.muted },
            );
            if enabled && response.clicked() && !active {
                *selected = i;
                changed = true;
            }
            cursor(ui, &response, enabled);
        }
        changed
    })
    .inner
}

/// Rounded filter pill with optional leading status dot and trailing count.
pub fn pill_toggle(
    ui: &mut Ui,
    label: &str,
    count: &str,
    active: bool,
    color: Color32,
    bg: Color32,
    border: Color32,
    p: &Palette,
    dot: bool,
) -> Response {
    let font = FontId::proportional(11.5);
    let label_w = measure(ui, label, font.clone(), p.muted).x;
    let count_w = measure(ui, count, font.clone(), p.muted).x;
    let dot_w = if dot { 5.0 + 6.0 } else { 0.0 };
    let width = 10.0 + dot_w + label_w + 6.0 + count_w + 10.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 26.0), Sense::click());
    let fill = if active { bg } else if response.hovered() { p.surface3 } else { p.surface2 };
    rounded_rect(
        ui.painter(),
        rect,
        13,
        fill,
        Some(Stroke::new(1.0_f32, if active { border } else { p.border })),
    );
    let mut x = rect.left() + 10.0;
    let fg = if active { color } else { p.muted };
    if dot {
        ui.painter().circle_filled(egui::pos2(x + 2.5, rect.center().y), 2.5, color);
        x += 11.0;
    }
    ui.painter().text(egui::pos2(x, rect.center().y), Align2::LEFT_CENTER, label, font.clone(), fg);
    ui.painter().text(
        egui::pos2(x + label_w + 6.0, rect.center().y),
        Align2::LEFT_CENTER,
        count,
        font,
        alpha(fg, if active { 210 } else { 180 }),
    );
    cursor(ui, &response, true);
    response
}

pub fn brand_button(ui: &mut Ui, texture: &egui::TextureHandle, p: &Palette) -> Response {
    let font = FontId::proportional(15.0);
    let text_w = measure(ui, "DiffZero", font.clone(), p.text).x;
    let width = 24.0 + 9.0 + text_w + 8.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 34.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect.shrink2(egui::vec2(4.0, 3.0)), CornerRadius::same(8), p.hover);
    }
    let icon_rect = Rect::from_min_size(egui::pos2(rect.left() + 4.0, rect.center().y - 12.0), egui::vec2(24.0, 24.0));
    ui.painter().image(
        texture.id(),
        icon_rect,
        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    ui.painter().text(
        egui::pos2(icon_rect.right() + 9.0, rect.center().y),
        Align2::LEFT_CENTER,
        "DiffZero",
        font,
        p.text,
    );
    cursor(ui, &response, true);
    response
}
