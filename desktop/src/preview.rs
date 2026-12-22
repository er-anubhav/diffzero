//! Bounded, read-only current-content preview. Never treats preview as snapshot evidence.
use crate::theme::Palette;
use eframe::egui::{self, Align2, FontId, Rect, Sense, Stroke};
use std::{fs, io::Read, path::{Component, Path}};
const MAX_BYTES: usize = 128 * 1024;
const MAX_LINES: usize = 250;
const ROW_HEIGHT: f32 = 24.0;
const GUTTER_WIDTH: f32 = 40.0;

pub enum Side { Text { lines: Vec<String>, truncated: bool }, Message(String) }
pub struct Inspection { pub left: Side, pub right: Side, rows: Vec<Row> }
#[derive(Debug, PartialEq, Eq)]
struct Row { left: Option<usize>, right: Option<usize>, equal: bool }

fn read_side(root: &Path, rel: &Path) -> Result<Side, String> {
    if fs::canonicalize(root).map_err(|e| e.to_string())?.as_path() != root { return Err("Comparison root has changed; compare again".into()); }
    let mut path = root.to_path_buf();
    let mut components = rel.components().peekable();
    if components.peek().is_none() { return Err("Empty relative path".into()); }
    while let Some(c) = components.next() {
        match c { Component::Normal(n) => path.push(n), _ => return Err("Unsafe relative path".into()) }
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Side::Message("Not present at preview time".into())),
            Err(e) => return Err(e.to_string()),
        };
        if meta.file_type().is_symlink() { return Ok(Side::Message("Symbolic links are not followed".into())); }
        #[cfg(windows)] { use std::os::windows::fs::MetadataExt; if meta.file_attributes() & 0x400 != 0 {return Ok(Side::Message("Reparse points are not followed".into()));} }
        if components.peek().is_some() && !meta.is_dir() { return Ok(Side::Message("Parent is not a directory".into())); }
        if components.peek().is_none() && !meta.is_file() {return Ok(Side::Message("Not a regular file".into()));}
    }
    let canonical = fs::canonicalize(&path).map_err(|e| e.to_string())?;
    if !canonical.starts_with(root) { return Err("Path resolves outside the comparison root".into()); }
    let mut options=fs::OpenOptions::new();options.read(true);
    #[cfg(target_os="linux")] { use std::os::unix::fs::OpenOptionsExt; options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK); }
    let file=options.open(&path).map_err(|e|e.to_string())?;
    if !file.metadata().map_err(|e|e.to_string())?.is_file(){return Err("Not a regular file".into());}
    let mut data=Vec::new();file.take((MAX_BYTES+1) as u64).read_to_end(&mut data).map_err(|e|e.to_string())?;
    let mut truncated=data.len()>MAX_BYTES;data.truncate(MAX_BYTES);
    if data.contains(&0) {return Ok(Side::Message("Binary file — no text preview".into()));}
    // A UTF-8 codepoint may straddle the preview byte limit.
    let text=match std::str::from_utf8(&data){Ok(s)=>s,Err(e) if truncated && e.error_len().is_none()=>std::str::from_utf8(&data[..e.valid_up_to()]).map_err(|e|e.to_string())?,Err(_)=>return Ok(Side::Message("Not UTF-8 text — preview unavailable".into()))};
    let mut lines:Vec<String>=text.split_inclusive('\n').take(MAX_LINES+1).map(str::to_owned).collect();
    truncated|=lines.len()>MAX_LINES;lines.truncate(MAX_LINES);
    Ok(Side::Text {lines,truncated})
}
fn align(a: &[String],b: &[String])->Vec<Row>{
    let width=b.len()+1;let mut dp=vec![0u16;(a.len()+1)*width];
    for i in (0..a.len()).rev(){for j in (0..b.len()).rev(){dp[i*width+j]=if a[i]==b[j]{1+dp[(i+1)*width+j+1]}else{dp[(i+1)*width+j].max(dp[i*width+j+1])};}}
    let (mut i,mut j)=(0,0);let mut rows=Vec::new();
    while i<a.len() || j<b.len(){
        if i<a.len() && j<b.len() && a[i]==b[j]{rows.push(Row{left:Some(i),right:Some(j),equal:true});i+=1;j+=1;}
        else if i<a.len() && (j==b.len() || dp[(i+1)*width+j]>=dp[i*width+j+1]){rows.push(Row{left:Some(i),right:None,equal:false});i+=1;}
        else {rows.push(Row{left:None,right:Some(j),equal:false});j+=1;}
    }rows
}
pub fn inspect(left:&Path,right:&Path,rel:&str)->Inspection{
    let load=|root:&Path|read_side(root,Path::new(rel)).unwrap_or_else(Side::Message);
    let left=load(left);let right=load(right);
    let rows=match (&left,&right){(Side::Text{lines:a,..},Side::Text{lines:b,..})=>align(a,b),_=>vec![]};
    Inspection{left,right,rows}
}

fn display_line(raw: &str) -> String {
    let trimmed = raw.trim_end_matches('\n');
    let mut text: String = trimmed.chars().take(1024).collect();
    if trimmed.chars().count() > 1024 { text.push_str(" …"); }
    let mut text = text.replace('\r', "␍").replace('\t', "    ");
    if !raw.ends_with('\n') { text.push_str(" ⟨no LF⟩"); }
    text
}

fn paint_side(
    painter: &egui::Painter,
    rect: Rect,
    raw: Option<&str>,
    line_no: Option<usize>,
    equal: bool,
    right: bool,
    p: &Palette,
) {
    let changed = line_no.is_some() && !equal;
    let bg = if changed {
        if right { p.diff_add } else { p.diff_del }
    } else {
        p.surface
    };
    painter.rect_filled(rect, 0.0, bg);
    let gutter = Rect::from_min_max(rect.min, egui::pos2((rect.left() + GUTTER_WIDTH).min(rect.right()), rect.bottom()));
    if !changed {
        painter.rect_filled(gutter, 0.0, p.gutter);
    }
    painter.vline(gutter.right(), rect.y_range(), Stroke::new(1.0_f32, p.border));
    let clipped = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    if let (Some(number), Some(raw)) = (line_no, raw) {
        clipped.text(
            egui::pos2(gutter.right() - 7.0, rect.center().y),
            Align2::RIGHT_CENTER,
            format!("{}", number + 1),
            FontId::monospace(10.5),
            p.dim,
        );
        let color = if changed {
            if right { p.green } else { p.red }
        } else {
            p.text
        };
        clipped.text(
            egui::pos2(gutter.right() + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            display_line(raw),
            FontId::monospace(12.0),
            color,
        );
    }
}

fn paint_message(painter: &egui::Painter, rect: Rect, message: &str, p: &Palette) {
    painter.rect_filled(rect, 0.0, p.surface);
    let clipped = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    clipped.text(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        message,
        FontId::proportional(12.0),
        p.muted,
    );
}

fn paint_fallback_side(painter: &egui::Painter, rect: Rect, side: &Side, index: usize, p: &Palette) {
    match side {
        Side::Message(message) => {
            if index == 0 {
                paint_message(painter, rect, message, p);
            } else {
                painter.rect_filled(rect, 0.0, p.surface);
            }
        }
        Side::Text { lines, .. } => {
            if let Some(raw) = lines.get(index) {
                paint_side(painter, rect, Some(raw), Some(index), true, false, p);
            } else {
                painter.rect_filled(rect, 0.0, p.surface);
            }
        }
    }
}

pub fn show(ui: &mut egui::Ui, inspection: &Inspection) {
    let p = Palette::new(ui.visuals().dark_mode);
    let width = ui.available_width();
    let (header, _) = ui.allocate_exact_size(egui::vec2(width, 30.0), Sense::hover());
    let mid_x = header.center().x;
    ui.painter().rect_filled(header, 0.0, p.surface2);
    ui.painter().hline(header.x_range(), header.bottom(), Stroke::new(1.0_f32, p.border));
    ui.painter().vline(mid_x, header.y_range(), Stroke::new(1.0_f32, p.border));
    ui.painter().text(
        egui::pos2(header.left() + 12.0, header.center().y),
        Align2::LEFT_CENTER,
        "Original (Left)",
        FontId::proportional(11.0),
        p.muted,
    );
    ui.painter().text(
        egui::pos2(mid_x + 12.0, header.center().y),
        Align2::LEFT_CENTER,
        "Updated (Right)",
        FontId::proportional(11.0),
        p.muted,
    );
    if let Side::Text { truncated: true, .. } = &inspection.left {
        ui.painter().text(
            egui::pos2(mid_x - 12.0, header.center().y),
            Align2::RIGHT_CENTER,
            "truncated",
            FontId::proportional(10.5),
            p.dim,
        );
    }
    if let Side::Text { truncated: true, .. } = &inspection.right {
        ui.painter().text(
            egui::pos2(header.right() - 12.0, header.center().y),
            Align2::RIGHT_CENTER,
            "truncated",
            FontId::proportional(10.5),
            p.dim,
        );
    }

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        match (&inspection.left, &inspection.right) {
            (Side::Text { lines: left, .. }, Side::Text { lines: right, .. }) => {
                let row_count = inspection.rows.len();
                egui::ScrollArea::vertical()
                    .id_salt("preview_rows")
                    .auto_shrink([false, false])
                    .show_rows(ui, ROW_HEIGHT, row_count, |ui, range| {
                        for index in range {
                            let row = &inspection.rows[index];
                            let (rect, response) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), ROW_HEIGHT),
                                Sense::hover(),
                            );
                            let mid = rect.center().x;
                            let left_rect = Rect::from_min_max(rect.min, egui::pos2(mid, rect.bottom()));
                            let right_rect = Rect::from_min_max(egui::pos2(mid + 1.0, rect.top()), rect.max);
                            let painter = ui.painter_at(rect);
                            paint_side(
                                &painter,
                                left_rect,
                                row.left.and_then(|i| left.get(i)).map(String::as_str),
                                row.left,
                                row.equal,
                                false,
                                &p,
                            );
                            paint_side(
                                &painter,
                                right_rect,
                                row.right.and_then(|i| right.get(i)).map(String::as_str),
                                row.right,
                                row.equal,
                                true,
                                &p,
                            );
                            painter.vline(mid, rect.y_range(), Stroke::new(1.0_f32, p.border));
                            if response.hovered() {
                                let mut tip = String::new();
                                if let Some(i) = row.left {
                                    tip.push_str(&format!("L{}: {}", i + 1, display_line(&left[i])));
                                }
                                if let Some(i) = row.right {
                                    if !tip.is_empty() { tip.push('\n'); }
                                    tip.push_str(&format!("R{}: {}", i + 1, display_line(&right[i])));
                                }
                                if !tip.is_empty() {
                                    response.on_hover_text(tip);
                                }
                            }
                        }
                    });
            }
            (left_side, right_side) => {
                let count = |side: &Side| match side {
                    Side::Text { lines, .. } => lines.len().max(1),
                    Side::Message(_) => 1,
                };
                let row_count = count(left_side).max(count(right_side));
                egui::ScrollArea::vertical()
                    .id_salt("preview_plain_rows")
                    .auto_shrink([false, false])
                    .show_rows(ui, ROW_HEIGHT, row_count, |ui, range| {
                        for index in range {
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), ROW_HEIGHT),
                                Sense::hover(),
                            );
                            let mid = rect.center().x;
                            let left_rect = Rect::from_min_max(rect.min, egui::pos2(mid, rect.bottom()));
                            let right_rect = Rect::from_min_max(egui::pos2(mid + 1.0, rect.top()), rect.max);
                            let painter = ui.painter_at(rect);
                            paint_fallback_side(&painter, left_rect, left_side, index, &p);
                            paint_fallback_side(&painter, right_rect, right_side, index, &p);
                            painter.vline(mid, rect.y_range(), Stroke::new(1.0_f32, p.border));
                        }
                    });
            }
        }
    });
}

#[cfg(test)] mod tests{
    use super::*;
    #[test] fn aligns_inserted_line(){let a=vec!["a\n".into(),"b\n".into()];let b=vec!["a\n".into(),"new\n".into(),"b\n".into()];assert_eq!(align(&a,&b),vec![Row{left:Some(0),right:Some(0),equal:true},Row{left:None,right:Some(1),equal:false},Row{left:Some(1),right:Some(2),equal:true}]);}
    #[test] fn distinguishes_final_newline(){assert!(!align(&["a".into()],&["a\n".into()])[0].equal);}
    #[test] fn rejects_parent_escape(){let root=fs::canonicalize(std::env::temp_dir()).unwrap();assert!(read_side(&root,Path::new("../escape")).is_err());}
    #[test] fn line_display_marks_tabs_and_missing_newline(){assert_eq!(display_line("\ta"), "    a ⟨no LF⟩"); assert_eq!(display_line("a\r\n"), "a␍");}
}
