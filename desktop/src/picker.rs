//! Read-only in-app folder chooser, independent of external dialog services.
use crate::{theme::Palette, widgets::{self, ButtonTone, Icon}};
use eframe::egui::{self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Layout, Margin, Sense, Stroke, UiBuilder};
use std::{fs, path::{Path, PathBuf}};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side { Left, Right }
pub enum Outcome { Open, Chosen(Side, String), Closed }

pub struct FolderPicker {
    side: Side,
    current: Option<PathBuf>,
    input: String,
    entries: Vec<PathBuf>,
    error: Option<String>,
    hidden: bool,
}

impl FolderPicker {
    pub fn new(side: Side, initial: &str) -> Self {
        let mut out = Self { side, current: None, input: initial.into(), entries: Vec::new(), error: None, hidden: false };
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
        let start = if Path::new(initial).is_dir() {
            PathBuf::from(initial)
        } else {
            home.unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
        };
        out.navigate(&start);
        out
    }

    fn navigate(&mut self, path: &Path) {
        let result = (|| -> Result<(PathBuf, Vec<PathBuf>), String> {
            let root = fs::canonicalize(path).map_err(|e| format!("Cannot open folder: {e}"))?;
            if root.to_str().is_none() { return Err("Folder path is not UTF-8".into()); }
            let read = fs::read_dir(&root).map_err(|e| format!("Cannot list folder: {e}"))?;
            let mut items = Vec::new();
            for item in read {
                let item = item.map_err(|e| format!("Cannot read directory entry: {e}"))?;
                // Avoid resolving every symlink while listing; users may explicitly type an alias.
                if item.file_type().map_err(|e| format!("Cannot identify directory entry: {e}"))?.is_dir()
                    && item.path().to_str().is_some()
                {
                    items.push(item.path());
                }
            }
            items.sort_unstable();
            Ok((root, items))
        })();
        match result {
            Ok((root, items)) => {
                self.input = root.to_string_lossy().into_owned();
                self.current = Some(root);
                self.entries = items;
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Outcome {
        let p = Palette::new(ctx.style().visuals.dark_mode);
        let mut outcome = Outcome::Open;
        let mut destination: Option<PathBuf> = None;
        let title = if self.side == Side::Left { "Choose original folder" } else { "Choose updated folder" };

        let modal = egui::Modal::new(egui::Id::new("diffzero_folder_picker"))
            .backdrop_color(Color32::from_black_alpha(105))
            .frame(
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .corner_radius(16)
                    .inner_margin(Margin::same(0)),
            )
            .show(ctx, |ui| {
                ui.set_width(520.0);
                egui::Frame::new().inner_margin(Margin::symmetric(20, 14)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(title).size(14.0).color(p.text));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::icon_button(ui, Icon::Close, &p, "Close").clicked() {
                                outcome = Outcome::Closed;
                            }
                        });
                    });
                });
                let (line, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
                ui.painter().hline(line.x_range(), line.center().y, Stroke::new(1.0_f32, p.border));

                egui::Frame::new().inner_margin(Margin::symmetric(20, 16)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 10.0);
                    ui.vertical(|ui| {
                        let go_w = 46.0;
                        let input_w = (ui.available_width() - go_w - 8.0).max(120.0);
                        ui.horizontal(|ui| {
                            let response = widgets::text_input(
                                ui,
                                "picker_path",
                                &mut self.input,
                                "Folder path",
                                input_w,
                                36.0,
                                &p,
                                true,
                                true,
                                Some(Icon::Folder),
                            );
                            let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let go = widgets::outline_button_sized(ui, "Go", None, None, go_w, 36.0, &p, true, ButtonTone::Outline);
                            if go.clicked() || enter {
                                destination = Some(PathBuf::from(&self.input));
                            }
                        });

                        ui.horizontal(|ui| {
                            let parent = self.current.as_ref().and_then(|c| c.parent()).map(Path::to_path_buf);
                            if widgets::outline_button(ui, "Parent folder", Some(Icon::ChevronLeft), 28.0, &p, parent.is_some()).clicked() {
                                destination = parent;
                            }
                            if widgets::outline_button(ui, "Refresh", Some(Icon::Refresh), 28.0, &p, self.current.is_some()).clicked() {
                                destination = self.current.clone();
                            }
                            ui.checkbox(&mut self.hidden, egui::RichText::new("Show hidden").size(12.0).color(p.muted));
                        });

                        if let Some(error) = &self.error {
                            ui.label(egui::RichText::new(error).size(12.0).color(p.red));
                        }

                        let visible: Vec<PathBuf> = self.entries.iter()
                            .filter(|path| self.hidden || !path.file_name().unwrap_or_default().to_string_lossy().starts_with('.'))
                            .cloned()
                            .collect();

                        let list_h = 188.0;
                        let list_rect = ui.allocate_exact_size(egui::vec2(ui.available_width(), list_h), Sense::hover()).0;
                        widgets::rounded_rect(ui.painter(), list_rect, 12, p.surface2, Some(Stroke::new(1.0_f32, p.border)));
                        if visible.is_empty() {
                            ui.painter().text(
                                list_rect.center(),
                                Align2::CENTER_CENTER,
                                "No visible subfolders",
                                FontId::proportional(12.0),
                                p.dim,
                            );
                        } else {
                            let inner = list_rect.shrink(4.0);
                            let mut list_ui = ui.new_child(
                                UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)),
                            );
                            egui::ScrollArea::vertical()
                                .id_salt("picker_entries")
                                .auto_shrink([false, false])
                                .show_rows(&mut list_ui, 34.0, visible.len(), |ui, range| {
                                    for index in range {
                                        let path = &visible[index];
                                        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                                        let (row_rect, row) = ui.allocate_exact_size(
                                            egui::vec2(ui.available_width(), 34.0),
                                            Sense::click(),
                                        );
                                        if row.hovered() {
                                            ui.painter().rect_filled(row_rect, CornerRadius::same(8), p.hover);
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        let icon_rect = egui::Rect::from_center_size(
                                            egui::pos2(row_rect.left() + 18.0, row_rect.center().y),
                                            egui::vec2(16.0, 16.0),
                                        );
                                        widgets::paint_icon(ui.painter(), icon_rect, Icon::Folder, p.primary, 1.6);
                                        let clipped = ui.painter().with_clip_rect(row_rect.intersect(ui.clip_rect()));
                                        clipped.text(
                                            egui::pos2(row_rect.left() + 36.0, row_rect.center().y),
                                            Align2::LEFT_CENTER,
                                            &name,
                                            FontId::monospace(12.5),
                                            p.text,
                                        );
                                        let chevron_rect = egui::Rect::from_center_size(
                                            egui::pos2(row_rect.right() - 16.0, row_rect.center().y),
                                            egui::vec2(13.0, 13.0),
                                        );
                                        widgets::paint_icon(ui.painter(), chevron_rect, Icon::ChevronRight, p.dim, 1.5);
                                        if row.clicked() {
                                            destination = Some(path.clone());
                                        }
                                        row.on_hover_text(path.display().to_string());
                                    }
                                });
                        }

                        if let Some(current) = &self.current {
                            let label = format!("Selected: {}", current.display());
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&label)
                                        .font(FontId::monospace(11.0))
                                        .color(p.dim),
                                )
                                .truncate(),
                            )
                            .on_hover_text(label);
                        }
                        let can_choose = self.error.is_none()
                            && self.current.as_ref().is_some_and(|current| current.to_str() == Some(self.input.as_str()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::primary_button(ui, "Select Folder", None, 128.0, 34.0, &p, can_choose, false).clicked() {
                                if let Some(current) = &self.current {
                                    outcome = Outcome::Chosen(self.side, current.to_string_lossy().into_owned());
                                }
                            }
                            ui.add_space(8.0);
                            if widgets::outline_button_sized(ui, "Cancel", None, None, 76.0, 34.0, &p, true, ButtonTone::Outline).clicked() {
                                outcome = Outcome::Closed;
                            }
                        });
                    });
                });
            });

        if let Some(path) = destination {
            self.navigate(&path);
            ctx.request_repaint();
        }
        if matches!(outcome, Outcome::Open) && modal.should_close() {
            outcome = Outcome::Closed;
        }
        outcome
    }
}
