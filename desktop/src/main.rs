#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod model;
mod picker;
mod preview;
mod theme;
mod widgets;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Layout, Margin, Rect, Response, RichText,
    Sense, Stroke, UiBuilder,
};
use model::{Action, FolderRow, Mode, Snapshot, Status};
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
use theme::Palette;
use widgets::{ButtonTone, Icon};

enum Reply {
    Compare(Result<Snapshot, String>),
    Session(String, Action, Result<Value, String>),
    Inspect(usize, preview::Inspection),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Compare,
    Live,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CompareView {
    Setup,
    Results,
}

#[derive(Clone, Copy)]
enum FolderTone {
    Original,
    Updated,
}

struct App {
    brand: egui::TextureHandle,
    page: Page,
    compare_view: CompareView,
    dark: bool,
    advanced: bool,
    help: bool,
    focus_search: bool,
    folder_picker: Option<picker::FolderPicker>,
    inspection: Option<(usize, preview::Inspection)>,
    pending_inspect: Option<usize>,
    engine: PathBuf,
    left: String,
    right: String,
    threads: u16,
    exclusions: String,
    setup_mode: Mode,
    snapshot: Option<Snapshot>,
    filter: Option<Status>,
    search: String,
    visible: Vec<usize>,
    selected: Option<usize>,
    folder_mode: bool,
    folder: PathBuf,
    rows: Vec<FolderRow>,
    #[allow(dead_code)]
    view_ms: u128,
    session_dir: String,
    list_dir: String,
    checkpoint: bool,
    auto_poll: bool,
    next_poll: Instant,
    live_details: bool,
    status: Option<Value>,
    sessions: Vec<Value>,
    error: Option<String>,
    job: Option<Receiver<Reply>>,
    job_name: String,
}

impl App {
    fn new(engine: PathBuf, ctx: &egui::Context) -> Self {
        let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
        let parent = PathBuf::from(&home).join(".cache/diffzero");
        Self {
            brand: theme::brand_texture(ctx),
            page: Page::Compare,
            compare_view: CompareView::Setup,
            dark: false,
            advanced: false,
            help: false,
            focus_search: false,
            folder_picker: None,
            inspection: None,
            pending_inspect: None,
            engine,
            left: PathBuf::from(&home).join("Documents").to_string_lossy().into(),
            right: PathBuf::from(&home).join("Downloads").to_string_lossy().into(),
            threads: 4,
            exclusions: String::new(),
            setup_mode: Mode::Files,
            snapshot: None,
            filter: None,
            search: String::new(),
            visible: vec![],
            selected: None,
            folder_mode: true,
            folder: PathBuf::new(),
            rows: vec![],
            view_ms: 0,
            session_dir: parent.join("desktop-1").to_string_lossy().into(),
            list_dir: parent.to_string_lossy().into(),
            checkpoint: false,
            auto_poll: false,
            next_poll: Instant::now(),
            live_details: false,
            status: None,
            sessions: vec![],
            error: None,
            job: None,
            job_name: String::new(),
        }
    }

    fn refilter(&mut self) {
        let start = Instant::now();
        self.visible = self
            .snapshot
            .as_ref()
            .map(|s| model::matching(&s.report, &self.search, self.filter))
            .unwrap_or_default();
        self.rebuild_rows();
        self.view_ms = start.elapsed().as_millis();
    }

    fn rebuild_rows(&mut self) {
        let start = Instant::now();
        self.rows = if self.folder_mode {
            self.snapshot
                .as_ref()
                .map(|s| model::folder_rows(&s.report, &self.visible, &self.folder))
                .unwrap_or_default()
        } else {
            vec![]
        };
        self.selected = None;
        self.inspection = None;
        self.pending_inspect = None;
        self.view_ms = start.elapsed().as_millis();
    }

    fn compare(&mut self, ctx: &egui::Context, mode: Mode) {
        if self.job.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let (engine, l, r, n) = (self.engine.clone(), self.left.clone(), self.right.clone(), self.threads);
        let exclusions = model::parse_exclusions(&self.exclusions);
        self.error = None;
        self.inspection = None;
        self.pending_inspect = None;
        self.job_name = mode.label().into();
        self.job = Some(rx);
        let c = ctx.clone();
        std::thread::spawn(move || {
            let result = model::compare(&engine, &l, &r, n, mode, &exclusions);
            let _ = tx.send(Reply::Compare(result));
            c.request_repaint();
        });
    }

    fn inspect(&mut self, ctx: &egui::Context, idx: usize) {
        if self.job.is_some() || self.folder_picker.is_some() {
            return;
        }
        let Some(s) = self.snapshot.as_ref() else { return };
        let Some(item) = s.report.changes.get(idx) else { return };
        let (left, right, path) = (s.left.clone(), s.right.clone(), item.path.clone());
        let (tx, rx) = mpsc::channel();
        let c = ctx.clone();
        self.inspection = None;
        self.job_name = "Reading selected file".into();
        self.job = Some(rx);
        std::thread::spawn(move || {
            let result = preview::inspect(&left, &right, &path);
            let _ = tx.send(Reply::Inspect(idx, result));
            c.request_repaint();
        });
    }

    fn session(&mut self, ctx: &egui::Context, action: Action) {
        if self.job.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let engine = self.engine.clone();
        let dir = if matches!(action, Action::List) { self.list_dir.clone() } else { self.session_dir.clone() };
        let c = ctx.clone();
        self.error = None;
        self.job_name = format!("Session {}", action.title());
        self.job = Some(rx);
        if !matches!(action, Action::List) {
            self.status = None;
        }
        std::thread::spawn(move || {
            let result = model::session(&engine, &dir, &action);
            let _ = tx.send(Reply::Session(dir, action, result));
            c.request_repaint();
        });
    }

    fn select_file(&mut self, ctx: &egui::Context, idx: usize) {
        let same_preview = self.selected == Some(idx)
            && self.inspection.as_ref().is_some_and(|(index, _)| *index == idx);
        if same_preview {
            return;
        }
        self.selected = Some(idx);
        self.inspection = None;
        self.pending_inspect = Some(idx);
        if self.job.is_none() && self.folder_picker.is_none() {
            self.pending_inspect = None;
            self.inspect(ctx, idx);
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let received = self.job.as_ref().map(|r| r.try_recv());
        match received {
            Some(Ok(reply)) => {
                self.job = None;
                self.next_poll = Instant::now() + Duration::from_secs(1);
                match reply {
                    Reply::Inspect(i, result) => {
                        if self.selected == Some(i) {
                            self.inspection = Some((i, result));
                        }
                    }
                    Reply::Compare(Ok(s)) => {
                        self.snapshot = Some(s);
                        self.folder.clear();
                        self.compare_view = CompareView::Results;
                        self.page = Page::Compare;
                        self.refilter();
                    }
                    Reply::Compare(Err(e)) => {
                        self.error = Some(e);
                    }
                    Reply::Session(dir, action, res) => {
                        if matches!(action, Action::List) {
                            match res {
                                Ok(v) => {
                                    self.sessions = v["sessions"].as_array().cloned().unwrap_or_default();
                                    if let Some(e) = v.get("error").and_then(Value::as_str) {
                                        self.error = Some(e.to_owned());
                                    }
                                }
                                Err(e) => {
                                    self.sessions.clear();
                                    self.error = Some(e);
                                }
                            }
                        } else if dir == self.session_dir {
                            match res {
                                Ok(v) => {
                                    match action {
                                        Action::Stop => {
                                            self.auto_poll = false;
                                            self.status = None;
                                        }
                                        _ => {
                                            self.status = Some(v);
                                            self.auto_poll = true;
                                        }
                                    }
                                }
                                Err(e) => {
                                    self.status = None;
                                    self.auto_poll = false;
                                    self.error = Some(e);
                                }
                            }
                        }
                    }
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.job = None;
                self.error = Some("Worker disconnected".into());
            }
            _ => {}
        }
        if self.job.is_none() && self.folder_picker.is_none() {
            if let Some(index) = self.pending_inspect.take() {
                if self.page == Page::Compare
                    && self.compare_view == CompareView::Results
                    && self.selected == Some(index)
                {
                    self.inspect(ctx, index);
                }
            }
        }
    }

    fn show_setup(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        let area = ui.available_rect_before_wrap();
        let split = area.width() >= 840.0;
        let gap = 42.0_f32;
        let total_w = if split {
            1020.0_f32.min((area.width() - 48.0).max(760.0))
        } else {
            560.0_f32.min((area.width() - 32.0).max(280.0))
        };
        let left_w = if split { ((total_w - gap) * 0.42).round() } else { total_w };
        let right_w = if split { total_w - gap - left_w } else { total_w };
        let top = area.top() + 36.0;
        let container_rect = Rect::from_min_max(
            egui::pos2(area.center().x - total_w * 0.5, top),
            egui::pos2(area.center().x + total_w * 0.5, area.bottom() - 12.0),
        );

        let brand = self.brand.clone();
        let mut picker_side: Option<picker::Side> = None;
        let mut swap = false;
        let mut run_files = false;
        let mut run_options = false;
        let mut open_live = false;
        let mut view_previous = false;
        let mut dismiss_error = false;
        let busy = self.job.is_some();
        let has_previous = self.snapshot.is_some();

        ui.scope_builder(UiBuilder::new().max_rect(container_rect).layout(Layout::top_down(Align::Min)), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("setup_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(total_w);

                    let draw_left = |ui: &mut egui::Ui, width: f32| {
                        ui.allocate_ui_with_layout(egui::vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                            ui.set_width(width);
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                let (mark_rect, _) = ui.allocate_exact_size(egui::vec2(50.0, 50.0), Sense::hover());
                                ui.painter().image(
                                    brand.id(),
                                    mark_rect,
                                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                                ui.add_space(10.0);
                                ui.label(RichText::new("DiffZero").size(28.0).color(p.text));
                            });
                            ui.add_space(14.0);
                            ui.label(RichText::new("Compare two folders").size(29.0).color(p.text));
                            ui.add_space(6.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new("Fast, read-only directory comparison. Nothing on disk is ever modified.")
                                        .size(14.0)
                                        .color(p.muted),
                                )
                                .wrap(),
                            );
                            ui.add_space(18.0);
                            widgets::hline(ui, p.border);
                            ui.add_space(14.0);
                            ui.label(RichText::new("ABOUT DIFFZERO").size(10.5).color(p.dim));
                            ui.add_space(10.0);

                            for (accent, title, desc) in [
                                (
                                    p.primary,
                                    "Exact & fast",
                                    "Byte-accurate comparison of paths, entry types, and symlinks built in Rust.",
                                ),
                                (
                                    p.green,
                                    "Strictly read-only",
                                    "Never modifies, moves, syncs, or deletes files in either directory.",
                                ),
                                (
                                    p.primary2,
                                    "Browse, diff & watch",
                                    "Explore trees by folder, preview UTF-8 diffs side by side, or watch live changes.",
                                ),
                            ] {
                                ui.horizontal_top(|ui| {
                                    let (dot_rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 18.0), Sense::hover());
                                    ui.painter().circle_filled(dot_rect.center(), 3.5, accent);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.label(RichText::new(title).size(13.0).color(p.text));
                                        ui.add(egui::Label::new(RichText::new(desc).size(12.0).color(p.muted)).wrap());
                                    });
                                });
                                ui.add_space(10.0);
                            }

                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Local read-only · Ctrl+Enter to compare · F1 help")
                                    .size(11.0)
                                    .color(p.dim),
                            );
                        });
                    };

                    let mut draw_right = |ui: &mut egui::Ui, width: f32| {
                        ui.allocate_ui_with_layout(egui::vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                            ui.set_width(width);
                            egui::Frame::new()
                                .fill(p.surface)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .corner_radius(16)
                                .shadow(p.card_shadow)
                                .inner_margin(Margin::same(18))
                                .show(ui, |ui| {
                                    ui.set_width(width - 36.0);
                                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 7.0);

                                    let dual = egui::Frame::new()
                                        .fill(p.surface2)
                                        .stroke(Stroke::new(1.0_f32, p.border))
                                        .corner_radius(12)
                                        .inner_margin(Margin::same(0))
                                        .show(ui, |ui| {
                                            if folder_row(ui, "Original folder", &mut self.left, FolderTone::Original, p, !busy, "setup_left_path") {
                                                picker_side = Some(picker::Side::Left);
                                            }
                                            widgets::hline(ui, p.border);
                                            if folder_row(ui, "Updated folder", &mut self.right, FolderTone::Updated, p, !busy, "setup_right_path") {
                                                picker_side = Some(picker::Side::Right);
                                            }
                                        });
                                    let swap_rect = Rect::from_center_size(
                                        egui::pos2(dual.response.rect.right() - 70.0, dual.response.rect.center().y),
                                        egui::vec2(28.0, 28.0),
                                    );
                                    if !busy
                                        && widgets::round_icon_button_at(ui, swap_rect, egui::Id::new("setup_swap"), Icon::Swap, p, "Swap folders")
                                            .clicked()
                                    {
                                        swap = true;
                                    }

                                    ui.add_space(4.0);
                                    if widgets::primary_button(ui, "Compare Folders", Some(Icon::ArrowRight), ui.available_width(), 42.0, p, !busy, busy)
                                        .clicked()
                                    {
                                        run_files = true;
                                    }

                                    ui.add_space(2.0);
                                    ui.vertical_centered(|ui| {
                                        let chevron = if self.advanced { Icon::ChevronDown } else { Icon::ChevronRight };
                                        let response = widgets::link_button(
                                            ui,
                                            "Advanced options (skip folders, summary-only mode, live watch)",
                                            Some(chevron),
                                            None,
                                            p,
                                            false,
                                        );
                                        if response.clicked() {
                                            self.advanced = !self.advanced;
                                        }
                                    });

                                    if self.advanced {
                                        ui.add_space(4.0);
                                        widgets::hline(ui, p.border);
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Comparison mode").size(11.5).color(p.muted));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.add_enabled(!busy, egui::DragValue::new(&mut self.threads).range(1..=64).speed(0.2));
                                                ui.label(RichText::new("Workers").size(11.0).color(p.dim));
                                            });
                                        });
                                        let mut mode_index = match self.setup_mode {
                                            Mode::Files => 0,
                                            Mode::Summary => 1,
                                            Mode::Streaming => 2,
                                        };
                                        if widgets::segmented(
                                            ui,
                                            "setup_mode",
                                            &["Full comparison", "Quick summary", "Low-memory"],
                                            &mut mode_index,
                                            ui.available_width(),
                                            34.0,
                                            p,
                                            !busy,
                                        ) {
                                            self.setup_mode = match mode_index {
                                                0 => Mode::Files,
                                                1 => Mode::Summary,
                                                _ => Mode::Streaming,
                                            };
                                        }
                                        let caption = match self.setup_mode {
                                            Mode::Files => "Browse files and inspect text previews side by side.",
                                            Mode::Summary => "Exact counts only; individual paths are not retained.",
                                            Mode::Streaming => "Streaming counts only; optimized for memory on huge trees.",
                                        };
                                        ui.label(RichText::new(caption).size(11.0).color(p.dim));
                                        ui.add_space(2.0);

                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Ignore exact folder/file names").size(11.5).color(p.muted));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if widgets::link_button(ui, "Use dev preset", None, None, p, true).clicked() {
                                                    self.exclusions = ".git, node_modules, .venv, target, __pycache__".into();
                                                }
                                            });
                                        });
                                        widgets::text_input(
                                            ui,
                                            "setup_exclusions",
                                            &mut self.exclusions,
                                            "e.g. .git, node_modules, target",
                                            ui.available_width(),
                                            36.0,
                                            p,
                                            !busy,
                                            true,
                                            None,
                                        );
                                        ui.add_space(2.0);
                                        widgets::hline(ui, p.border);
                                        ui.horizontal(|ui| {
                                            if widgets::outline_button_sized(
                                                ui,
                                                "Open Live Watch",
                                                Some(Icon::Dot),
                                                None,
                                                142.0,
                                                32.0,
                                                p,
                                                !busy,
                                                ButtonTone::Outline,
                                            )
                                            .clicked()
                                            {
                                                open_live = true;
                                            }
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if widgets::outline_button_sized(
                                                    ui,
                                                    "Run with options",
                                                    None,
                                                    None,
                                                    134.0,
                                                    32.0,
                                                    p,
                                                    !busy,
                                                    ButtonTone::Soft,
                                                )
                                                .clicked()
                                                {
                                                    run_options = true;
                                                }
                                            });
                                        });
                                    }
                                });

                            if let Some(err) = self.error.clone() {
                                ui.add_space(12.0);
                                let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 40.0), Sense::hover());
                                let (dismiss, previous) = paint_error_banner(ui, rect, p, &err, has_previous);
                                dismiss_error |= dismiss;
                                view_previous |= previous;
                            }
                        });
                    };

                    if split {
                        ui.horizontal_top(|ui| {
                            draw_left(ui, left_w);
                            ui.add_space(gap);
                            draw_right(ui, right_w);
                        });
                    } else {
                        draw_left(ui, left_w);
                        ui.add_space(18.0);
                        draw_right(ui, right_w);
                    }
                });
        });

        if swap {
            std::mem::swap(&mut self.left, &mut self.right);
        }
        if let Some(side) = picker_side {
            let initial = if side == picker::Side::Left { &self.left } else { &self.right };
            self.folder_picker = Some(picker::FolderPicker::new(side, initial));
        }
        if dismiss_error {
            self.error = None;
        }
        if view_previous {
            self.compare_view = CompareView::Results;
        }
        if run_files {
            self.compare(ctx, Mode::Files);
        } else if run_options {
            self.compare(ctx, self.setup_mode);
        } else if open_live {
            self.page = Page::Live;
        }
    }

    fn show_results(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        let Some((wall_ms, elapsed_ms, bytes_read, mode, added, removed, modified, type_changed, unchanged, summary_only, excluded, left_full, right_full)) = self
            .snapshot
            .as_ref()
            .map(|s| {
                (
                    s.wall_ms,
                    s.report.elapsed_ms,
                    s.report.bytes_read,
                    s.mode,
                    s.report.counts.added,
                    s.report.counts.removed,
                    s.report.counts.modified,
                    s.report.counts.type_changed,
                    s.report.counts.unchanged,
                    s.report.summary_only,
                    s.report.excluded_names.clone(),
                    s.left.display().to_string(),
                    s.right.display().to_string(),
                )
            })
        else {
            self.compare_view = CompareView::Setup;
            return;
        };
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0.0, p.bg);
        let busy = self.job.is_some();
        let compact_bar = area.width() < 1020.0;

        let bar_h = 52.0;
        let bar_rect = Rect::from_min_size(area.min, egui::vec2(area.width(), bar_h));
        ui.painter().rect_filled(bar_rect, 0.0, p.surface);
        ui.painter().hline(bar_rect.x_range(), bar_rect.bottom(), Stroke::new(1.0_f32, p.border));

        let mut go_setup = false;
        let mut rerun = false;
        let mut new_filter: Option<Option<Status>> = None;
        let bar_inner = bar_rect.shrink2(egui::vec2(20.0, 0.0));
        let mut bar_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(bar_inner)
                .layout(Layout::left_to_right(Align::Center)),
        );
        {
            let ui = &mut bar_ui;
            if widgets::outline_button_sized(
                ui,
                "Folders",
                Some(Icon::ChevronLeft),
                None,
                86.0,
                30.0,
                p,
                true,
                ButtonTone::Outline,
            )
            .clicked()
            {
                go_setup = true;
            }
            ui.add_space(2.0);
            context_chip(ui, &left_full, &right_full, p, if compact_bar { 110.0 } else { 180.0 });
            ui.add_space(2.0);
            if busy {
                widgets::busy_inline(ui, &self.job_name, p);
            } else {
                let tooltip = format!(
                    "{} • Engine {} ms · Request {} ms · {} bytes read{}\nSnapshot scope: {}",
                    mode.label(),
                    elapsed_ms,
                    wall_ms,
                    bytes_read,
                    if summary_only { " · not live" } else { " · not live" },
                    if excluded.is_empty() { "all entries (no exclusions)".to_owned() } else { format!("excluded names: {}", excluded.join(", ")) }
                );
                ui.label(RichText::new(format!("{} ms", wall_ms)).font(FontId::monospace(11.5)).color(p.dim))
                    .on_hover_text(tooltip);
            }
            if !excluded.is_empty() {
                ui.label(
                    RichText::new(format!("{} excluded", excluded.len()))
                        .size(11.0)
                        .color(p.amber),
                )
                .on_hover_text(format!("Excluded names in this snapshot: {}", excluded.join(", ")));
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let refresh = widgets::icon_button(ui, Icon::Refresh, p, "Re-run comparison");
                if !busy && refresh.clicked() {
                    rerun = true;
                }
                if !summary_only {
                    if !compact_bar {
                        ui.label(
                            RichText::new(format!("{} unchanged", grouped(unchanged)))
                                .size(11.0)
                                .color(p.dim),
                        )
                        .on_hover_text("Unchanged entries are counted but not listed");
                        ui.add_space(2.0);
                    }
                    let mut specs = vec![
                        (None, "All", added + removed + modified + type_changed, p.text, p.surface3, p.border_strong),
                        (Some(Status::Added), "Added", added, p.green, p.green_bg, p.green_border),
                        (Some(Status::Removed), "Removed", removed, p.red, p.red_bg, p.red_border),
                        (Some(Status::Modified), "Edited", modified, p.amber, p.amber_bg, p.amber_border),
                    ];
                    if type_changed > 0 {
                        specs.push((
                            Some(Status::TypeChanged),
                            if compact_bar { "Type" } else { "Type changed" },
                            type_changed,
                            p.purple,
                            p.purple_bg,
                            p.purple_border,
                        ));
                    }
                    for (key, label, count, color, bg, border) in specs.into_iter().rev() {
                        let active = self.filter == key;
                        let response = widgets::pill_toggle(
                            ui,
                            label,
                            &count.to_string(),
                            active,
                            color,
                            bg,
                            border,
                            p,
                            key.is_some(),
                        );
                        if response.clicked() {
                            new_filter = Some(if key.is_some() && active { None } else { key });
                        }
                    }
                }
            });
        }

        if let Some(filter) = new_filter {
            self.filter = filter;
            self.folder.clear();
            self.refilter();
        }

        let mut content_top = bar_rect.bottom();
        if let Some(err) = self.error.clone() {
            let banner_rect = Rect::from_min_size(
                egui::pos2(area.left() + 20.0, content_top + 10.0),
                egui::vec2(area.width() - 40.0, 38.0),
            );
            let (dismiss, _) = paint_error_banner(ui, banner_rect, p, &err, false);
            if dismiss {
                self.error = None;
            }
            content_top += 58.0;
        }
        let workspace = Rect::from_min_max(egui::pos2(area.left(), content_top), area.max);
        let mut show_all_files = false;
        if summary_only {
            show_all_files = self.show_summary(ui, workspace, p, mode, added, removed, modified, type_changed, unchanged, elapsed_ms, wall_ms, bytes_read, &excluded, busy);
        } else {
            self.show_files_explorer(ui, ctx, workspace, p, wall_ms, left_full, right_full);
        }
        if go_setup {
            self.compare_view = CompareView::Setup;
        } else if rerun && !busy {
            let mode = self.snapshot.as_ref().map(|s| s.mode).unwrap_or(Mode::Files);
            let mode = if summary_only { mode } else { Mode::Files };
            self.compare(ctx, mode);
        } else if show_all_files && !busy {
            self.compare(ctx, Mode::Files);
        }
    }

    fn show_summary(
        &self,
        ui: &mut egui::Ui,
        workspace: Rect,
        p: &Palette,
        mode: Mode,
        added: usize,
        removed: usize,
        modified: usize,
        type_changed: usize,
        unchanged: usize,
        elapsed_ms: u64,
        wall_ms: u128,
        bytes_read: u64,
        excluded: &[String],
        busy: bool,
    ) -> bool {
        ui.painter().rect_filled(workspace, 0.0, p.bg);
        let card_w = 620.0_f32.min((workspace.width() - 40.0).max(320.0));
        let card_h = 350.0_f32;
        let top = workspace.top() + ((workspace.height() - card_h) * 0.42).max(18.0);
        let col_rect = Rect::from_min_max(
            egui::pos2(workspace.center().x - card_w * 0.5, top),
            egui::pos2(workspace.center().x + card_w * 0.5, workspace.bottom() - 10.0),
        );
        let mut show_all = false;
        ui.scope_builder(UiBuilder::new().max_rect(col_rect).layout(Layout::top_down(Align::Center)), |ui| {
            ui.vertical_centered(|ui| {
                let title = match mode {
                    Mode::Streaming => "Low-memory summary",
                    _ => "Quick Summary",
                };
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(16)
                    .shadow(p.card_shadow)
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_width(card_w - 48.0);
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.label(RichText::new(title).size(19.0).color(p.text));
                        ui.label(
                            RichText::new("Counts only — individual file paths were not retained.")
                                .size(12.0)
                                .color(p.muted),
                        );
                        ui.add_space(8.0);
                        let gap = 10.0;
                        let card_w = (ui.available_width() - gap * 4.0) / 5.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            metric_card(ui, card_w, 66.0, "Added", added, p.green, p);
                            metric_card(ui, card_w, 66.0, "Removed", removed, p.red, p);
                            metric_card(ui, card_w, 66.0, "Edited", modified, p.amber, p);
                            metric_card(ui, card_w, 66.0, "Type changed", type_changed, p.purple, p);
                            metric_card(ui, card_w, 66.0, "Unchanged", unchanged, p.muted, p);
                        });
                        ui.add_space(8.0);
                        if widgets::primary_button(
                            ui,
                            "Show all changed files",
                            None,
                            ui.available_width(),
                            40.0,
                            p,
                            !busy,
                            busy,
                        )
                        .clicked()
                        {
                            show_all = true;
                        }
                        if !excluded.is_empty() {
                            ui.label(
                                RichText::new(format!("Excluded: {}", excluded.join(", ")))
                                    .size(11.0)
                                    .color(p.amber),
                            );
                        }
                        ui.label(
                            RichText::new(format!(
                                "{}  •  Engine {} ms · Request {} ms · {} bytes read · Not live",
                                mode.label(),
                                elapsed_ms,
                                wall_ms,
                                bytes_read
                            ))
                            .size(11.0)
                            .color(p.dim),
                        );
                    });
            });
        });
        show_all
    }

    fn show_files_explorer(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        workspace: Rect,
        p: &Palette,
        wall_ms: u128,
        left_full: String,
        right_full: String,
    ) {
        let _ = (wall_ms, left_full, right_full);
        let split_x = workspace.left() + (workspace.width() * 0.34).clamp(300.0, 460.0);
        let left_rect = Rect::from_min_max(workspace.min, egui::pos2(split_x, workspace.bottom()));
        let right_rect = Rect::from_min_max(egui::pos2(split_x, workspace.top()), workspace.max);
        ui.painter().rect_filled(left_rect, 0.0, p.surface);
        ui.painter().rect_filled(right_rect, 0.0, p.bg);
        ui.painter().vline(split_x, workspace.y_range(), Stroke::new(1.0_f32, p.border));

        let breadcrumb_parts: Vec<String> = self.folder.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        let header_h = 88.0;
        let header_rect = Rect::from_min_size(left_rect.min, egui::vec2(left_rect.width(), header_h));
        ui.painter().hline(left_rect.x_range(), header_rect.bottom(), Stroke::new(1.0_f32, p.border));
        let header_inner = Rect::from_min_max(
            egui::pos2(header_rect.left() + 12.0, header_rect.top() + 10.0),
            egui::pos2(header_rect.right() - 12.0, header_rect.bottom() - 4.0),
        );
        let mut open_folder: Option<PathBuf> = None;
        let mut ui_header = ui.new_child(
            UiBuilder::new()
                .max_rect(header_inner)
                .layout(Layout::top_down(Align::Min)),
        );
        {
            let ui = &mut ui_header;
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
            let avail = ui.available_width();
            let seg_w = 104.0;
            let input_w = (avail - seg_w - 8.0).max(80.0);
            ui.horizontal(|ui| {
                let search = widgets::text_input(
                    ui,
                    "search_paths",
                    &mut self.search,
                    "Filter files…",
                    input_w,
                    34.0,
                    p,
                    true,
                    false,
                    Some(Icon::Search),
                );
                if self.focus_search {
                    search.request_focus();
                    self.focus_search = false;
                }
                if search.changed() {
                    self.folder.clear();
                    self.refilter();
                }
                let mut index = if self.folder_mode { 0 } else { 1 };
                if widgets::segmented(ui, "view_mode", &["Tree", "Flat"], &mut index, seg_w, 34.0, p, true) {
                    self.folder_mode = index == 0;
                    self.folder.clear();
                    self.rebuild_rows();
                }
            });
            if self.folder_mode {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if widgets::link_button(ui, "Root", None, None, p, !breadcrumb_parts.is_empty()).clicked() {
                        open_folder = Some(PathBuf::new());
                    }
                    let mut acc = PathBuf::new();
                    for (index, part) in breadcrumb_parts.iter().enumerate() {
                        acc.push(part);
                        let last = index + 1 == breadcrumb_parts.len();
                        ui.label(RichText::new("/").size(11.5).color(p.dim));
                        if widgets::link_button(ui, part, None, None, p, !last).clicked() {
                            open_folder = Some(acc.clone());
                        }
                    }
                });
            } else {
                ui.label(
                    RichText::new(format!("All paths · {} matching entries", grouped(self.visible.len())))
                        .size(11.0)
                        .color(p.dim),
                );
            }
        }
        if let Some(folder) = open_folder.take() {
            self.folder = folder;
            self.rebuild_rows();
        }

        let list_rect = Rect::from_min_max(
            egui::pos2(left_rect.left() + 8.0, header_rect.bottom() + 2.0),
            egui::pos2(left_rect.right() - 8.0, left_rect.bottom() - 6.0),
        );
        let row_count = if self.folder_mode { self.rows.len() } else { self.visible.len() };
        let mut clicked_entry: Option<usize> = None;
        if row_count == 0 {
            let report_empty = self.snapshot.as_ref().is_some_and(|s| s.report.changes.is_empty());
            let (title, subtitle) = if report_empty {
                ("No differences found.", "The folders contain identical entries.")
            } else {
                ("No matching files.", "Try a different filter or search.")
            };
            ui.painter().text(
                egui::pos2(list_rect.center().x, list_rect.center().y - 10.0),
                Align2::CENTER_CENTER,
                title,
                FontId::proportional(13.0),
                p.muted,
            );
            ui.painter().text(
                egui::pos2(list_rect.center().x, list_rect.center().y + 10.0),
                Align2::CENTER_CENTER,
                subtitle,
                FontId::proportional(11.5),
                p.dim,
            );
        } else {
            let mut list_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(list_rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            {
                let ui = &mut list_ui;
                ui.spacing_mut().item_spacing.y = 2.0;
                let folder_mode = self.folder_mode;
                let folder = self.folder.clone();
                let rows = &self.rows;
                let visible = &self.visible;
                let selected = self.selected;
                let report = &self.snapshot.as_ref().unwrap().report;
                let list_id = ("file_list", folder_mode, folder.clone());
                egui::ScrollArea::vertical()
                    .id_salt(list_id)
                    .auto_shrink([false, false])
                    .show_rows(ui, widgets::ROW_HEIGHT, row_count, |ui, range| {
                        for row_index in range {
                            let entry = if folder_mode {
                                match &rows[row_index] {
                                    FolderRow::Entry(index) => Some(*index),
                                    FolderRow::Group { path, count } => {
                                        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                                        let tooltip = path.display().to_string();
                                        let (rect, response) = ui.allocate_exact_size(
                                            egui::vec2(ui.available_width(), widgets::ROW_HEIGHT),
                                            Sense::click(),
                                        );
                                        let hovered = response.hovered();
                                        let bg = if hovered { p.hover } else { Color32::TRANSPARENT };
                                        widgets::rounded_rect(ui.painter(), rect, 8, bg, None);
                                        let icon_rect = Rect::from_center_size(
                                            egui::pos2(rect.left() + 19.0, rect.center().y),
                                            egui::vec2(15.0, 15.0),
                                        );
                                        widgets::paint_icon(ui.painter(), icon_rect, Icon::Folder, p.primary, 1.6);
                                        let count_text = count.to_string();
                                        let badge_w = ui
                                            .painter()
                                            .layout_no_wrap(count_text.clone(), FontId::proportional(10.5), p.muted)
                                            .size()
                                            .x
                                            + 14.0;
                                        let badge_rect = Rect::from_center_size(
                                            egui::pos2(rect.right() - 10.0 - badge_w * 0.5, rect.center().y),
                                            egui::vec2(badge_w, 20.0),
                                        );
                                        widgets::rounded_rect(ui.painter(), badge_rect, 10, p.surface3, None);
                                        ui.painter().text(
                                            badge_rect.center(),
                                            Align2::CENTER_CENTER,
                                            &count_text,
                                            FontId::proportional(10.5),
                                            p.muted,
                                        );
                                        let text_clip = Rect::from_min_max(
                                            egui::pos2(rect.left() + 34.0, rect.top()),
                                            egui::pos2(badge_rect.left() - 8.0, rect.bottom()),
                                        );
                                        ui.painter()
                                            .with_clip_rect(text_clip.intersect(ui.clip_rect()))
                                            .text(
                                                egui::pos2(text_clip.left(), rect.center().y),
                                                Align2::LEFT_CENTER,
                                                &name,
                                                FontId::monospace(12.5),
                                                p.text,
                                            );
                                        if hovered {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        if response.clicked() {
                                            open_folder = Some(path.clone());
                                        }
                                        response.on_hover_text(format!("{}\n{} matching entries below", tooltip, grouped(*count)));
                                        continue;
                                    }
                                }
                            } else {
                                Some(visible[row_index])
                            };
                            let Some(index) = entry else { continue };
                            let item = &report.changes[index];
                            let is_selected = selected == Some(index);
                            let (rect, response) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), widgets::ROW_HEIGHT),
                                Sense::click(),
                            );
                            let hovered = response.hovered();
                            let bg = if is_selected {
                                p.selected
                            } else if hovered {
                                p.hover
                            } else {
                                Color32::TRANSPARENT
                            };
                            widgets::rounded_rect(
                                ui.painter(),
                                rect,
                                8,
                                bg,
                                if is_selected { Some(Stroke::new(1.0_f32, p.selected_border)) } else { None },
                            );
                            let icon_rect = Rect::from_center_size(
                                egui::pos2(rect.left() + 19.0, rect.center().y),
                                egui::vec2(14.0, 14.0),
                            );
                            widgets::paint_icon(ui.painter(), icon_rect, Icon::File, p.dim, 1.5);
                            let (label, fg, bg_pill, border_pill) = widgets::status_style(item.status, p);
                            let pill_w = widgets::pill_width(ui, label, 10.5);
                            let pill_rect = Rect::from_center_size(
                                egui::pos2(rect.right() - 10.0 - pill_w * 0.5, rect.center().y),
                                egui::vec2(pill_w, 20.0),
                            );
                            widgets::paint_pill(ui.painter(), pill_rect, label, fg, bg_pill, border_pill, 10.5);
                            let display = if folder_mode {
                                std::path::Path::new(&item.path)
                                    .strip_prefix(&folder)
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_else(|_| item.path.clone())
                            } else {
                                item.path.clone()
                            };
                            let text_clip = Rect::from_min_max(
                                egui::pos2(rect.left() + 34.0, rect.top()),
                                egui::pos2(pill_rect.left() - 8.0, rect.bottom()),
                            );
                            ui.painter()
                                .with_clip_rect(text_clip.intersect(ui.clip_rect()))
                                .text(
                                    egui::pos2(text_clip.left(), rect.center().y),
                                    Align2::LEFT_CENTER,
                                    &display,
                                    FontId::monospace(12.5),
                                    p.text,
                                );
                            if hovered {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            if response.clicked() {
                                clicked_entry = Some(index);
                            }
                            response.on_hover_text(&item.path);
                        }
                    });
            }
        }
        if let Some(folder) = open_folder {
            self.folder = folder;
            self.rebuild_rows();
        } else if let Some(index) = clicked_entry {
            self.select_file(ctx, index);
        }

        // Right pane: header + side-by-side preview placeholder/content.
        let right_header_h = 44.0;
        let right_header = Rect::from_min_size(right_rect.min, egui::vec2(right_rect.width(), right_header_h));
        let selected_item = self
            .selected
            .and_then(|index| self.snapshot.as_ref().and_then(|s| s.report.changes.get(index).map(|item| (index, item.path.clone(), item.status))));
        if let Some((index, path, status)) = selected_item {
            ui.painter().rect_filled(right_header, 0.0, p.surface);
            ui.painter().hline(right_header.x_range(), right_header.bottom(), Stroke::new(1.0_f32, p.border));
            let content_rect = Rect::from_min_max(egui::pos2(right_rect.left(), right_header.bottom()), right_rect.max);
            let (label, fg, bg_pill, border_pill) = widgets::status_style(status, p);
            let pill_w = widgets::pill_width(ui, label, 10.5);
            let pill_rect = Rect::from_center_size(
                egui::pos2(right_header.right() - 16.0 - pill_w * 0.5, right_header.center().y),
                egui::vec2(pill_w, 20.0),
            );
            widgets::paint_pill(ui.painter(), pill_rect, label, fg, bg_pill, border_pill, 10.5);
            let note = "current contents · bounded preview";
            let note_size = ui.painter().layout_no_wrap(note.to_owned(), FontId::proportional(10.5), p.dim).size();
            let note_x = pill_rect.left() - 14.0;
            if note_x - note_size.x > right_header.left() + 100.0 {
                ui.painter().text(
                    egui::pos2(note_x, right_header.center().y),
                    Align2::RIGHT_CENTER,
                    note,
                    FontId::proportional(10.5),
                    p.dim,
                );
            }
            let path_clip = Rect::from_min_max(
                egui::pos2(right_header.left() + 16.0, right_header.top()),
                egui::pos2((note_x - note_size.x - 10.0).max(right_header.left() + 80.0), right_header.bottom()),
            );
            ui.painter()
                .with_clip_rect(path_clip.intersect(ui.clip_rect()))
                .text(
                    egui::pos2(path_clip.left(), right_header.center().y),
                    Align2::LEFT_CENTER,
                    &path,
                    FontId::monospace(12.5),
                    p.text,
                );
            let header_hover = ui.interact(right_header, ui.id().with("diff_header"), Sense::hover());
            header_hover.on_hover_text(&path);

            let mut content_ui = ui.new_child(UiBuilder::new().max_rect(content_rect).layout(Layout::top_down(Align::Min)));
            if let Some((inspected_index, inspection)) = self.inspection.as_ref() {
                if *inspected_index == index {
                    preview::show(&mut content_ui, inspection);
                } else {
                    paint_preview_status(ui, content_rect, "Reading current file…", p, true);
                }
            } else if self.job.is_some() {
                let label = if self.job_name == "Reading selected file" {
                    "Reading current file…".to_owned()
                } else {
                    format!("{}…", self.job_name)
                };
                paint_preview_status(ui, content_rect, &label, p, true);
            } else {
                paint_preview_status(ui, content_rect, "Preview unavailable. Select the file again to retry.", p, false);
            }
        } else {
            paint_empty_preview(ui, right_rect, p);
        }
    }

    fn show_live(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0.0, p.bg);
        let col_w = 768.0_f32.min((area.width() - 40.0).max(300.0));
        let col_rect = Rect::from_min_max(
            egui::pos2(area.center().x - col_w * 0.5, area.top() + 14.0),
            egui::pos2(area.center().x + col_w * 0.5, area.bottom() - 8.0),
        );
        let status_snapshot = self.status.clone();
        let sessions_snapshot = self.sessions.clone();
        let busy = self.job.is_some();
        let linux = cfg!(target_os = "linux");
        let roots_short = format!("{} ↔ {}", name_of(&self.left), name_of(&self.right));
        let roots_full = format!("{}  ↔  {}", self.left, self.right);

        let mut back = false;
        let mut start = false;
        let mut stop = false;
        let mut refresh = false;
        let mut restart = false;
        let mut list = false;
        let mut dir_changed = false;
        let mut chosen_session: Option<String> = None;
        let mut dismiss_error = false;

        ui.scope_builder(UiBuilder::new().max_rect(col_rect).layout(Layout::top_down(Align::Min)), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("live_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(col_w);
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            if widgets::link_button(ui, "Back to Compare", Some(Icon::ChevronLeft), None, p, true).clicked() {
                                back = true;
                            }
                            ui.add_space(3.0);
                            ui.label(RichText::new("Live Watch").size(22.0).color(p.text));
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("Background Linux folder monitor for real-time change counts.")
                                        .size(12.0)
                                        .color(p.muted),
                                );
                                if busy {
                                    ui.add_space(4.0);
                                    widgets::busy_inline(ui, &self.job_name, p);
                                }
                            });
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::outline_button_sized(
                                ui,
                                "Stop",
                                None,
                                None,
                                68.0,
                                34.0,
                                p,
                                linux && !busy,
                                ButtonTone::Danger,
                            )
                            .clicked()
                            {
                                stop = true;
                            }
                            ui.add_space(4.0);
                            if widgets::primary_button(ui, "Start Watching", None, 136.0, 34.0, p, linux && !busy, busy).clicked() {
                                start = true;
                            }
                        });
                    });

                    if let Some(err) = self.error.clone() {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), Sense::hover());
                        let (dismiss, _) = paint_error_banner(ui, rect, p, &err, false);
                        dismiss_error |= dismiss;
                    }

                    if !linux {
                        ui.add_space(6.0);
                        egui::Frame::new()
                            .fill(p.amber_bg)
                            .stroke(Stroke::new(1.0_f32, p.amber_border))
                            .corner_radius(12)
                            .inner_margin(Margin::symmetric(14, 12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new("Live sessions currently require Linux.").size(12.5).color(p.amber));
                            });
                        return;
                    }

                    ui.add_space(8.0);
                    egui::Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(16)
                        .shadow(p.card_shadow)
                        .inner_margin(Margin::same(20))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 11.0;
                            let freshness = status_snapshot.as_ref().and_then(|v| v["freshness"].as_str()).unwrap_or("");
                            let (pill_label, pill_fg, pill_bg, pill_border) = if let Some(_) = status_snapshot.as_ref() {
                                if freshness == "ready" {
                                    ("Watching & up to date".to_owned(), p.green, p.green_bg, p.green_border)
                                } else {
                                    let name = if freshness.is_empty() { "unknown" } else { freshness };
                                    let mut chars = name.chars();
                                    let label = chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default();
                                    (format!("Watching · {}", label), p.amber, p.amber_bg, p.amber_border)
                                }
                            } else if busy || self.auto_poll {
                                ("Connecting…".to_owned(), p.amber, p.amber_bg, p.amber_border)
                            } else {
                                ("Stopped".to_owned(), p.red, p.red_bg, p.red_border)
                            };
                            ui.horizontal(|ui| {
                                status_pill(ui, &pill_label, pill_fg, pill_bg, pill_border);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(&roots_short).font(FontId::monospace(11.5)).color(p.muted))
                                        .on_hover_text(&roots_full);
                                });
                            });

                            if let Some(v) = status_snapshot.as_ref() {
                                if freshness == "ready" {
                                    let mut meta = vec!["No known pending changes at last query.".to_owned()];
                                    if let Some(pid) = v["server_pid"].as_u64() {
                                        meta.push(format!("PID {pid}"));
                                    }
                                    if let Some(age) = v["report_age_ms"].as_u64() {
                                        meta.push(format!("Report age {age} ms"));
                                    }
                                    ui.label(RichText::new(meta.join("  •  ")).size(11.0).color(p.dim));
                                } else {
                                    ui.label(
                                        RichText::new("Not ready — the last report, if present, is historical.")
                                            .size(11.5)
                                            .color(p.amber),
                                    );
                                    let mut meta = Vec::new();
                                    if let Some(pid) = v["server_pid"].as_u64() {
                                        meta.push(format!("PID {pid}"));
                                    }
                                    if let Some(age) = v["report_age_ms"].as_u64() {
                                        meta.push(format!("Report age {age} ms"));
                                    }
                                    if !meta.is_empty() {
                                        ui.label(RichText::new(meta.join("  •  ")).size(11.0).color(p.dim));
                                    }
                                }
                            } else if busy {
                                widgets::busy_inline(ui, &self.job_name, p);
                            } else {
                                ui.label(
                                    RichText::new("No live status loaded. Start watching or refresh status.")
                                        .size(11.0)
                                        .color(p.dim),
                                );
                            }

                            let report = status_snapshot.as_ref().and_then(|v| v["last_report"].as_object());
                            let count = |key: &str| report.and_then(|r| r.get(key)).and_then(Value::as_u64).unwrap_or(0) as usize;
                            let gap = 10.0;
                            let card_w = (ui.available_width() - gap * 4.0) / 5.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                metric_card(ui, card_w, 66.0, "Added", count("added"), p.green, p);
                                metric_card(ui, card_w, 66.0, "Removed", count("removed"), p.red, p);
                                metric_card(ui, card_w, 66.0, "Edited", count("modified"), p.amber, p);
                                metric_card(ui, card_w, 66.0, "Type changed", count("type_changed"), p.purple, p);
                                metric_card(ui, card_w, 66.0, "Unchanged", count("unchanged"), p.muted, p);
                            });

                            widgets::hline(ui, p.border);
                            let chevron = if self.live_details { Icon::ChevronDown } else { Icon::ChevronRight };
                            if widgets::link_button(ui, "Session details & saved workers", Some(chevron), None, p, false).clicked() {
                                self.live_details = !self.live_details;
                            }

                            if self.live_details {
                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Session path").size(11.5).color(p.muted));
                                    let restart_w = 76.0;
                                    let input_w = (ui.available_width() - restart_w - 8.0).max(120.0);
                                    let input = widgets::text_input(
                                        ui,
                                        "live_session_dir",
                                        &mut self.session_dir,
                                        "Session directory",
                                        input_w,
                                        34.0,
                                        p,
                                        !busy,
                                        true,
                                        None,
                                    );
                                    if input.changed() {
                                        dir_changed = true;
                                    }
                                    if widgets::outline_button_sized(
                                        ui,
                                        "Restart",
                                        None,
                                        None,
                                        restart_w,
                                        34.0,
                                        p,
                                        !busy,
                                        ButtonTone::Outline,
                                    )
                                    .clicked()
                                    {
                                        restart = true;
                                    }
                                });

                                egui::Frame::new()
                                    .fill(p.surface2)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .corner_radius(10)
                                    .inner_margin(Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.label(
                                            RichText::new("Start uses the current Compare folders (edit them in Compare).")
                                                .size(11.0)
                                                .color(p.dim),
                                        );
                                        ui.label(RichText::new(format!("{}  →  {}", self.left, self.right)).font(FontId::monospace(11.0)).color(p.muted))
                                            .on_hover_text(&roots_full);
                                    });

                                ui.horizontal_wrapped(|ui| {
                                    ui.checkbox(
                                        &mut self.checkpoint,
                                        RichText::new("Metadata-assisted startup (opt-in)").size(12.0).color(p.muted),
                                    );
                                    ui.add_space(8.0);
                                    ui.checkbox(
                                        &mut self.auto_poll,
                                        RichText::new("Poll every second while on this page").size(12.0).color(p.muted),
                                    );
                                });
                                ui.horizontal_wrapped(|ui| {
                                    if widgets::outline_button(ui, "Refresh status", Some(Icon::Refresh), 30.0, p, !busy).clicked() {
                                        refresh = true;
                                    }
                                    ui.label(
                                        RichText::new("Live sessions always include all entries; snapshot exclusions do not apply here.")
                                            .size(11.0)
                                            .color(p.dim),
                                    );
                                });

                                ui.add_space(2.0);
                                widgets::hline(ui, p.border);
                                ui.add_space(2.0);
                                ui.label(RichText::new("Recent filesystem event").size(13.0).color(p.text));
                                ui.label(
                                    RichText::new("Statuses observed at the event generation. Not a complete change history or a live file list.")
                                        .size(11.0)
                                        .color(p.dim),
                                );
                                if let Some(v) = status_snapshot.as_ref() {
                                    if let Some(event) = v["recent_event"].as_object() {
                                        let generation = event.get("generation").and_then(Value::as_u64).unwrap_or(0);
                                        let notified = event.get("notified_paths").and_then(Value::as_u64).unwrap_or(0);
                                        ui.label(
                                            RichText::new(format!("Generation {generation} • {notified} notified paths"))
                                                .size(12.0)
                                                .color(p.muted),
                                        );
                                        if event.get("truncated").and_then(Value::as_bool) == Some(true) {
                                            ui.label(RichText::new("Preview limited; some paths omitted.").size(11.0).color(p.amber));
                                        }
                                        if let Some(paths) = event.get("paths").and_then(Value::as_array) {
                                            if !paths.is_empty() {
                                                let list_h = (paths.len() as f32 * 26.0 + 8.0).min(150.0);
                                                egui::Frame::new()
                                                    .fill(p.surface2)
                                                    .stroke(Stroke::new(1.0_f32, p.border))
                                                    .corner_radius(10)
                                                    .inner_margin(Margin::same(4))
                                                    .show(ui, |ui| {
                                                        ui.set_width(ui.available_width());
                                                        egui::ScrollArea::vertical()
                                                            .id_salt("recent_event_paths")
                                                            .max_height(list_h - 8.0)
                                                            .auto_shrink([false, false])
                                                            .show(ui, |ui| {
                                                                ui.spacing_mut().item_spacing.y = 0.0;
                                                                for row in paths {
                                                                    let path = row["path"].as_str().unwrap_or("(unknown path)");
                                                                    let (label, fg, bg, border) = match row["status"].as_str() {
                                                                        Some("added") => ("Added", p.green, p.green_bg, p.green_border),
                                                                        Some("removed") => ("Removed", p.red, p.red_bg, p.red_border),
                                                                        Some("modified") => ("Edited", p.amber, p.amber_bg, p.amber_border),
                                                                        Some("type_changed") => ("Type changed", p.purple, p.purple_bg, p.purple_border),
                                                                        Some("unchanged") => ("Unchanged", p.muted, p.surface3, p.border),
                                                                        _ => ("Not indexed", p.muted, p.surface3, p.border),
                                                                    };
                                                                    let (rect, response) = ui.allocate_exact_size(
                                                                        egui::vec2(ui.available_width(), 26.0),
                                                                        Sense::hover(),
                                                                    );
                                                                    let pill_w = widgets::pill_width(ui, label, 10.0);
                                                                    let pill_rect = Rect::from_center_size(
                                                                        egui::pos2(rect.left() + 4.0 + pill_w * 0.5, rect.center().y),
                                                                        egui::vec2(pill_w, 19.0),
                                                                    );
                                                                    widgets::paint_pill(ui.painter(), pill_rect, label, fg, bg, border, 10.0);
                                                                    let text_clip = Rect::from_min_max(
                                                                        egui::pos2(pill_rect.right() + 10.0, rect.top()),
                                                                        egui::pos2(rect.right() - 4.0, rect.bottom()),
                                                                    );
                                                                    ui.painter()
                                                                        .with_clip_rect(text_clip.intersect(ui.clip_rect()))
                                                                        .text(
                                                                            egui::pos2(text_clip.left(), rect.center().y),
                                                                            Align2::LEFT_CENTER,
                                                                            path,
                                                                            FontId::monospace(11.5),
                                                                            p.text,
                                                                        );
                                                                    response.on_hover_text(path);
                                                                }
                                                            });
                                                    });
                                            }
                                        }
                                    } else {
                                        ui.label(
                                            RichText::new("No recent event preview. Start or restart a path-index session with v0.9.5 or later to enable it.")
                                                .size(11.0)
                                                .color(p.dim),
                                        );
                                    }
                                } else {
                                    ui.label(RichText::new("No live status loaded.").size(11.0).color(p.dim));
                                }

                                ui.add_space(2.0);
                                widgets::hline(ui, p.border);
                                ui.add_space(2.0);
                                ui.label(RichText::new("Saved sessions").size(13.0).color(p.text));
                                ui.label(RichText::new("Parent directory (must exist)").size(11.0).color(p.dim));
                                ui.horizontal(|ui| {
                                    let button_w = 112.0;
                                    let input_w = (ui.available_width() - button_w - 8.0).max(120.0);
                                    widgets::text_input(
                                        ui,
                                        "live_list_dir",
                                        &mut self.list_dir,
                                        "Parent directory",
                                        input_w,
                                        34.0,
                                        p,
                                        !busy,
                                        true,
                                        None,
                                    );
                                    if widgets::outline_button_sized(
                                        ui,
                                        "List sessions",
                                        None,
                                        None,
                                        button_w,
                                        34.0,
                                        p,
                                        !busy,
                                        ButtonTone::Outline,
                                    )
                                    .clicked()
                                    {
                                        list = true;
                                    }
                                });
                                if !sessions_snapshot.is_empty() {
                                    egui::Frame::new()
                                        .fill(p.surface2)
                                        .stroke(Stroke::new(1.0_f32, p.border))
                                        .corner_radius(10)
                                        .inner_margin(Margin::same(4))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            egui::ScrollArea::vertical()
                                                .id_salt("saved_sessions")
                                                .max_height(150.0)
                                                .auto_shrink([false, false])
                                                .show(ui, |ui| {
                                                    ui.spacing_mut().item_spacing.y = 2.0;
                                                    for row in &sessions_snapshot {
                                                        let Some(path) = row["session"].as_str() else { continue };
                                                        let name = name_of(path);
                                                        let fresh = row["freshness"].as_str().unwrap_or("unknown");
                                                        let (rect, response) = ui.allocate_exact_size(
                                                            egui::vec2(ui.available_width(), 32.0),
                                                            if busy { Sense::hover() } else { Sense::click() },
                                                        );
                                                        if response.hovered() {
                                                            ui.painter().rect_filled(rect, CornerRadius::same(8), p.hover);
                                                            if !busy {
                                                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                                            }
                                                        }
                                                        let (fg, bg, border) = if fresh == "ready" {
                                                            (p.green, p.green_bg, p.green_border)
                                                        } else {
                                                            (p.amber, p.amber_bg, p.amber_border)
                                                        };
                                                        let pill_w = widgets::pill_width(ui, fresh, 10.0);
                                                        let pill_rect = Rect::from_center_size(
                                                            egui::pos2(rect.right() - 8.0 - pill_w * 0.5, rect.center().y),
                                                            egui::vec2(pill_w, 19.0),
                                                        );
                                                        widgets::paint_pill(ui.painter(), pill_rect, fresh, fg, bg, border, 10.0);
                                                        let text_clip = Rect::from_min_max(
                                                            egui::pos2(rect.left() + 10.0, rect.top()),
                                                            egui::pos2(pill_rect.left() - 8.0, rect.bottom()),
                                                        );
                                                        ui.painter()
                                                            .with_clip_rect(text_clip.intersect(ui.clip_rect()))
                                                            .text(
                                                                egui::pos2(text_clip.left(), rect.center().y),
                                                                Align2::LEFT_CENTER,
                                                                &name,
                                                                FontId::monospace(12.0),
                                                                p.text,
                                                            );
                                                        if response.clicked() && !busy {
                                                            chosen_session = Some(path.to_owned());
                                                        }
                                                        response.on_hover_text(path);
                                                    }
                                                });
                                        });
                                }
                                ui.label(
                                    RichText::new("Closing this window does not stop background workers. Stop sessions explicitly.")
                                        .size(11.0)
                                        .color(p.dim),
                                );
                            }
                        });
                });
        });

        if dismiss_error {
            self.error = None;
        }
        if dir_changed {
            self.status = None;
            self.auto_poll = false;
        }
        if let Some(path) = chosen_session {
            self.session_dir = path;
            self.status = None;
            self.auto_poll = false;
            if self.job.is_none() {
                self.session(ctx, Action::Status);
            }
        } else if back {
            self.page = Page::Compare;
        } else if start && self.job.is_none() {
            self.session(
                ctx,
                Action::Start {
                    left: self.left.clone(),
                    right: self.right.clone(),
                    threads: self.threads,
                    checkpoint: self.checkpoint,
                },
            );
        } else if stop && self.job.is_none() {
            self.session(ctx, Action::Stop);
        } else if restart && self.job.is_none() {
            self.session(ctx, Action::Restart { checkpoint: self.checkpoint });
        } else if refresh && self.job.is_none() {
            self.session(ctx, Action::Status);
        } else if list && self.job.is_none() {
            self.session(ctx, Action::List);
        }
    }
}

fn name_of(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.to_owned())
}

fn grouped(value: usize) -> String {
    let raw = value.to_string();
    let mut out = String::with_capacity(raw.len() + raw.len() / 3);
    for (i, ch) in raw.chars().enumerate() {
        if i > 0 && (raw.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn folder_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    tone: FolderTone,
    p: &Palette,
    enabled: bool,
    id: &'static str,
) -> bool {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 62.0), Sense::hover());
    let mut row = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
    row.add_space(14.0);
    let (icon_rect, _) = row.allocate_exact_size(egui::vec2(30.0, 30.0), Sense::hover());
    let (tile_bg, tile_fg) = match tone {
        FolderTone::Original => (p.red_bg, p.red),
        FolderTone::Updated => (p.green_bg, p.green),
    };
    widgets::rounded_rect(row.painter(), icon_rect, 8, tile_bg, None);
    widgets::paint_icon(row.painter(), icon_rect.shrink(7.5), Icon::Folder, tile_fg, 1.7);
    row.add_space(11.0);
    let browse_w = 78.0;
    let text_w = (row.available_width() - 12.0 - browse_w - 14.0).max(40.0);
    row.allocate_ui_with_layout(egui::vec2(text_w, 46.0), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.add_space(1.0);
        ui.label(RichText::new(label).size(11.0).color(p.dim));
        widgets::plain_input(ui, id, value, text_w, 22.0, p, enabled, true);
    });
    row.add_space(12.0);
    let browse = widgets::outline_button_sized(&mut row, "Browse…", None, None, browse_w, 28.0, p, enabled, ButtonTone::Outline);
    browse.clicked()
}

fn context_chip(ui: &mut egui::Ui, left_full: &str, right_full: &str, p: &Palette, max_name_w: f32) -> Response {
    let left = name_of(left_full);
    let right = name_of(right_full);
    let font = FontId::monospace(11.5);
    let left_w = ui.painter().layout_no_wrap(left.clone(), font.clone(), p.text).size().x.min(max_name_w);
    let right_w = ui.painter().layout_no_wrap(right.clone(), font.clone(), p.text).size().x.min(max_name_w);
    let width = 10.0 + left_w + 7.0 + 14.0 + 7.0 + right_w + 10.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), Sense::hover());
    widgets::rounded_rect(ui.painter(), rect, 9, p.surface2, Some(Stroke::new(1.0_f32, p.border)));
    let mut x = rect.left() + 10.0;
    let left_clip = Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(x + left_w, rect.bottom()));
    ui.painter()
        .with_clip_rect(left_clip)
        .text(egui::pos2(x, rect.center().y), Align2::LEFT_CENTER, &left, font.clone(), p.text);
    x += left_w + 7.0;
    let arrow_rect = Rect::from_center_size(egui::pos2(x + 7.0, rect.center().y), egui::vec2(14.0, 14.0));
    widgets::paint_icon(ui.painter(), arrow_rect, Icon::ArrowRight, p.dim, 1.6);
    x += 14.0 + 7.0;
    let right_clip = Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(x + right_w, rect.bottom()));
    ui.painter()
        .with_clip_rect(right_clip)
        .text(egui::pos2(x, rect.center().y), Align2::LEFT_CENTER, &right, font, p.text);
    response.on_hover_text(format!("{}\n→\n{}", left_full, right_full))
}

fn metric_card(ui: &mut egui::Ui, width: f32, height: f32, label: &str, value: usize, color: Color32, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    widgets::rounded_rect(ui.painter(), rect, 12, p.surface2, Some(Stroke::new(1.0_f32, p.border)));
    let clipped = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    clipped.text(
        egui::pos2(rect.left() + 12.0, rect.top() + 17.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.0),
        color,
    );
    clipped.text(
        egui::pos2(rect.left() + 12.0, rect.top() + 42.0),
        Align2::LEFT_CENTER,
        grouped(value),
        FontId::proportional(20.0),
        p.text,
    );
}

fn status_pill(ui: &mut egui::Ui, label: &str, fg: Color32, bg: Color32, border: Color32) -> Rect {
    let font = FontId::proportional(11.5);
    let text_w = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), fg).size().x;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(text_w + 34.0, 26.0), Sense::hover());
    widgets::rounded_rect(ui.painter(), rect, 13, bg, Some(Stroke::new(1.0_f32, border)));
    ui.painter().circle_filled(egui::pos2(rect.left() + 12.0, rect.center().y), 3.0, fg);
    ui.painter().text(
        egui::pos2(rect.left() + 21.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    rect
}

/// Returns (dismiss clicked, view-previous clicked).
fn paint_error_banner(ui: &mut egui::Ui, rect: Rect, p: &Palette, message: &str, allow_previous: bool) -> (bool, bool) {
    widgets::rounded_rect(ui.painter(), rect, 10, p.red_bg, Some(Stroke::new(1.0_f32, p.red_border)));
    let close_rect = Rect::from_center_size(egui::pos2(rect.right() - 20.0, rect.center().y), egui::vec2(24.0, 24.0));
    let close_response = ui.interact(close_rect, ui.id().with("error_banner_close"), Sense::click());
    if close_response.hovered() {
        ui.painter().rect_filled(close_rect, CornerRadius::same(6), p.hover);
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    widgets::paint_icon(ui.painter(), close_rect.shrink(6.5), Icon::Close, p.red, 1.6);
    let mut text_right = close_rect.left() - 8.0;
    let mut previous_clicked = false;
    if allow_previous {
        let label = "View previous results";
        let font = FontId::proportional(11.5);
        let width = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), p.primary).size().x + 12.0;
        let prev_rect = Rect::from_min_size(
            egui::pos2(text_right - width, rect.center().y - 13.0),
            egui::vec2(width, 26.0),
        );
        let prev_response = ui.interact(prev_rect, ui.id().with("error_banner_prev"), Sense::click());
        if prev_response.hovered() {
            ui.painter().rect_filled(prev_rect, CornerRadius::same(6), p.hover);
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        ui.painter().text(prev_rect.center(), Align2::CENTER_CENTER, label, font, p.primary);
        previous_clicked = prev_response.clicked();
        text_right = prev_rect.left() - 10.0;
    }
    let text_clip = Rect::from_min_max(egui::pos2(rect.left() + 14.0, rect.top()), egui::pos2(text_right, rect.bottom()));
    let clipped = ui.painter().with_clip_rect(text_clip.intersect(ui.clip_rect()));
    clipped.text(
        egui::pos2(text_clip.left(), rect.center().y),
        Align2::LEFT_CENTER,
        message,
        FontId::proportional(12.0),
        p.red,
    );
    let hover = ui.interact(rect, ui.id().with("error_banner_hover"), Sense::hover());
    hover.on_hover_text(message);
    (close_response.clicked(), previous_clicked)
}

fn paint_preview_status(ui: &egui::Ui, rect: Rect, label: &str, p: &Palette, spinning: bool) {
    let center = rect.center();
    if spinning {
        let time = ui.input(|i| i.time);
        widgets::paint_spinner_at(ui.painter(), egui::pos2(center.x, center.y - 16.0), 9.0, p.muted, time);
    }
    ui.painter().text(
        egui::pos2(center.x, center.y + 10.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        p.muted,
    );
}

fn paint_empty_preview(ui: &mut egui::Ui, rect: Rect, p: &Palette) {
    let center = rect.center();
    let tile = Rect::from_center_size(egui::pos2(center.x, center.y - 48.0), egui::vec2(46.0, 46.0));
    widgets::rounded_rect(ui.painter(), tile, 12, p.surface2, Some(Stroke::new(1.0_f32, p.border)));
    widgets::paint_icon(ui.painter(), tile.shrink(14.0), Icon::File, p.dim, 1.6);
    ui.painter().text(
        egui::pos2(center.x, center.y + 2.0),
        Align2::CENTER_CENTER,
        "Select a file to inspect",
        FontId::proportional(14.0),
        p.text,
    );
    ui.painter().text(
        egui::pos2(center.x, center.y + 22.0),
        Align2::CENTER_CENTER,
        "Click any file on the left to view changes side by side.",
        FontId::proportional(12.0),
        p.muted,
    );
    ui.painter().text(
        egui::pos2(center.x, center.y + 42.0),
        Align2::CENTER_CENTER,
        "Preview reads current file contents and is bounded to 128 KiB / 250 lines per side.",
        FontId::proportional(10.5),
        p.dim,
    );
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        if self.page == Page::Live && cfg!(target_os = "linux") && self.auto_poll && self.job.is_none() && Instant::now() >= self.next_poll {
            self.session(ctx, Action::Status);
        }
        if self.job.is_some() || (self.page == Page::Live && self.auto_poll) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        let help_was_open = self.help;
        if self.folder_picker.is_none() && self.help {
            let (escape, f1) = ctx.input(|i| (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::F1)));
            if escape || f1 {
                self.help = false;
            }
        }
        if self.folder_picker.is_none() && !help_was_open && !ctx.wants_keyboard_input() {
            let (compare, search, one, two, help) = ctx.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::CTRL, egui::Key::Enter),
                    i.consume_key(egui::Modifiers::CTRL, egui::Key::F),
                    i.consume_key(egui::Modifiers::CTRL, egui::Key::Num1),
                    i.consume_key(egui::Modifiers::CTRL, egui::Key::Num2),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::F1),
                )
            });
            if one {
                self.page = Page::Compare;
            }
            if two {
                self.page = Page::Live;
            }
            if compare && self.page == Page::Compare && self.job.is_none() {
                let mode = if self.compare_view == CompareView::Setup {
                    self.setup_mode
                } else {
                    self.snapshot.as_ref().map(|s| s.mode).unwrap_or(self.setup_mode)
                };
                self.compare(ctx, mode);
            }
            if search {
                if self.snapshot.as_ref().is_some_and(|s| !s.report.summary_only) {
                    self.page = Page::Compare;
                    self.compare_view = CompareView::Results;
                    self.focus_search = true;
                } else if self.page == Page::Compare {
                    self.compare_view = CompareView::Setup;
                }
            }
            if help {
                self.help = true;
            }
        }

        let p = Palette::new(self.dark);
        let setup_bg = self.page == Page::Compare && self.compare_view == CompareView::Setup;
        let show_brand = !setup_bg;
        if setup_bg {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::background());
            painter.rect_filled(screen, 0.0, p.bg);
            widgets::ambient_glow(&painter, &p, egui::pos2(screen.left() + screen.width() * 0.28, screen.top() + 56.0));
        }
        let mut brand_clicked = false;
        let mut toggle_theme = false;
        let mut toggle_help = false;
        egui::TopBottomPanel::top("header")
            .exact_height(48.0)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(if setup_bg { Color32::TRANSPARENT } else { p.bg }).inner_margin(Margin::symmetric(20, 0)))
            .show(ctx, |ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 48.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        if show_brand && widgets::brand_button(ui, &self.brand, &p).clicked() {
                            brand_clicked = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::icon_button(ui, Icon::Help, &p, "Help & Shortcuts (F1)").clicked() {
                                toggle_help = true;
                            }
                            if widgets::icon_button(ui, if self.dark { Icon::Sun } else { Icon::Moon }, &p, "Switch theme").clicked() {
                                toggle_theme = true;
                            }
                        });
                    },
                );
            });
        if brand_clicked {
            self.page = Page::Compare;
            self.compare_view = CompareView::Setup;
        }
        if toggle_help {
            self.help = !self.help;
        }
        if toggle_theme {
            self.dark = !self.dark;
            theme::apply_theme(ctx, self.dark);
            ctx.request_repaint();
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(if setup_bg { Color32::TRANSPARENT } else { p.bg }).inner_margin(Margin::same(0)))
            .show(ctx, |ui| match self.page {
                Page::Compare => match self.compare_view {
                    CompareView::Setup => self.show_setup(ui, ctx, &p),
                    CompareView::Results => self.show_results(ui, ctx, &p),
                },
                Page::Live => self.show_live(ui, ctx, &p),
            });

        if let Some(mut picker) = self.folder_picker.take() {
            match picker.show(ctx) {
                picker::Outcome::Open => self.folder_picker = Some(picker),
                picker::Outcome::Chosen(side, path) => {
                    if side == picker::Side::Left {
                        self.left = path;
                    } else {
                        self.right = path;
                    }
                }
                picker::Outcome::Closed => {}
            }
        }

        if self.help {
            let modal = egui::Modal::new(egui::Id::new("diffzero_help"))
                .backdrop_color(Color32::from_black_alpha(105))
                .frame(
                    egui::Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0_f32, p.border_strong))
                        .corner_radius(16)
                        .shadow(p.card_shadow)
                        .inner_margin(Margin::same(0)),
                )
                .show(ctx, |ui| {
                    ui.set_width(430.0);
                    egui::Frame::new().inner_margin(Margin::symmetric(20, 14)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("DiffZero Shortcuts & Safety").size(14.0).color(p.text));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::icon_button(ui, Icon::Close, &p, "Close").clicked() {
                                    self.help = false;
                                }
                            });
                        });
                    });
                    let (line, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
                    ui.painter().hline(line.x_range(), line.center().y, Stroke::new(1.0_f32, p.border));
                    egui::Frame::new().inner_margin(Margin::symmetric(20, 16)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 10.0;
                        ui.horizontal(|ui| {
                            let (mark_rect, _) = ui.allocate_exact_size(egui::vec2(38.0, 38.0), Sense::hover());
                            ui.painter().image(
                                self.brand.id(),
                                mark_rect,
                                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(RichText::new(format!("DiffZero {}", env!("CARGO_PKG_VERSION"))).size(13.5).color(p.text));
                                ui.label(RichText::new("Fast · Incremental · Real-time").size(11.5).color(p.dim));
                            });
                        });
                        ui.label(
                            RichText::new("DiffZero is strictly read-only. It never modifies, moves, or deletes files.")
                                .size(12.0)
                                .color(p.muted),
                        );
                        egui::Frame::new()
                            .fill(p.surface2)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(12)
                            .inner_margin(Margin::symmetric(12, 3))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 0.0;
                                let rows = [
                                    ("Ctrl + Enter", "Run comparison"),
                                    ("Ctrl + F", "Filter files"),
                                    ("Ctrl + 1 / 2", "Compare / Live Watch"),
                                    ("F1", "Help"),
                                ];
                                for (index, (key, description)) in rows.iter().enumerate() {
                                    if index > 0 {
                                        widgets::hline(ui, p.border);
                                    }
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(ui.available_width(), 30.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.label(RichText::new(*key).font(FontId::monospace(11.5)).color(p.text));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(RichText::new(*description).size(12.0).color(p.muted));
                                            });
                                        },
                                    );
                                }
                            });
                        ui.label(
                            RichText::new("Shortcuts are active when no text field is being edited and the folder chooser is closed.")
                                .size(11.0)
                                .color(p.dim),
                        );
                        ui.label(
                            RichText::new("Snapshots are not live. Live event previews are bounded and historical; closing the window leaves workers running.")
                                .size(11.0)
                                .color(p.dim),
                        );
                        ui.label(
                            RichText::new("Text preview reads current file contents, not stored snapshot bytes, and is limited to 128 KiB / 250 lines per side.")
                                .size(11.0)
                                .color(p.dim),
                        );
                    });
                });
            if modal.should_close() {
                self.help = false;
            }
        }
    }
}

/// Resolve the CLI engine when `--engine` was not passed.
///
/// Order: `$DIFFZERO_ENGINE`, an engine next to this executable (the
/// packaged layout puts `diffzero` beside `diffzero-desktop`/`diffzero-beta`,
/// and a repo build keeps it in the workspace-root `target/<profile>/`),
/// then PATH names `diffzero` and `diffzero-beta` (source builds vs. the
/// .deb). Falls back to plain `diffzero` so the error message names what
/// was looked for.
fn resolve_engine() -> PathBuf {
    if let Some(p) = std::env::var_os("DIFFZERO_ENGINE").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in ["diffzero", "diffzero-beta"] {
                candidates.push(dir.join(name));
            }
            // Repo layout: desktop/target/<profile>/diffzero-desktop with
            // the engine at <repo>/target/<profile>/diffzero (ancestors +
            // target/<profile>/), checking each level.
            if let Some(profile) = dir.file_name().and_then(|s| s.to_str()) {
                for ancestor in dir.ancestors().skip(1).take(4) {
                    for name in ["diffzero", "diffzero-beta"] {
                        candidates.push(ancestor.join("target").join(profile).join(name));
                    }
                }
            }
        }
    }
    for name in ["diffzero", "diffzero-beta"] {
        if let Some(dirs) = std::env::var_os("PATH") {
            for d in std::env::split_paths(&dirs) {
                candidates.push(d.join(name));
            }
        }
    }
    // Packaged .deb location, in case PATH is minimal when launched from a menu.
    candidates.push(PathBuf::from("/usr/bin/diffzero-beta"));
    candidates.push(PathBuf::from("/usr/bin/diffzero"));
    for c in candidates {
        if c.is_file() {
            return c;
        }
    }
    PathBuf::from("diffzero")
}

fn main() -> eframe::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let engine = match args.next() {
        Some(a) if a == "--version" => {
            println!("diffzero-desktop {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some(a) if a == "--engine" => args.next().map(PathBuf::from).expect("--engine requires a path"),
        Some(_) => panic!("Usage: diffzero-desktop [--engine /absolute/path/to/diffzero]"),
        None => resolve_engine(),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1220.0, 780.0])
            .with_min_inner_size([920.0, 600.0])
            .with_icon(theme::icon()),
        ..Default::default()
    };
    eframe::run_native(
        "DiffZero",
        options,
        Box::new(move |cc| {
            theme::install_fonts(&cc.egui_ctx);
            theme::apply_theme(&cc.egui_ctx, false);
            Ok(Box::new(App::new(engine, &cc.egui_ctx)))
        }),
    )
}
