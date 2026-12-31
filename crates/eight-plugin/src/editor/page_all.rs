// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! `ALL PARAMS` tab: every parameter of the FS1R in one list, from the table in
//! [`eight_core::fs1r_params`]. The other pages have the most used ones as knobs and graphs.

use eight_core::fs1r_params::{PARAMS, Page, Param, Target, View};
use nih_plug_egui::egui::{
    Align2, CornerRadius, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use zerosize_ui::text::{center_for_baseline, row_baseline, tracked_width};
use zerosize_ui::{Field, Label, Segment, Skin, Type, entry, metrics, note, paint_tracked, rule};

use super::{EditorUi, at};
use crate::value_entry;

const PAGES: [Page; 8] = [
    Page::System,
    Page::Performance,
    Page::Controllers,
    Page::Effects,
    Page::Part,
    Page::Voice,
    Page::Voiced,
    Page::Unvoiced,
];
const PAGE_TABS: [&str; 8] = [
    "SYSTEM", "PERF", "CTRL", "FX", "PART", "VOICE", "VOICED", "UNVOICED",
];
const PART_TABS: [&str; 4] = ["1", "2", "3", "4"];
const OP_TABS: [&str; 8] = ["1", "2", "3", "4", "5", "6", "7", "8"];

const COLUMNS: usize = 4;
const GAP: f32 = 24.0;
const ROW: f32 = 24.0;
const HEADING: f32 = 30.0;

/// What the page shows.
pub struct AllParams {
    /// The place in the page selector.
    pub page: usize,
    pub search: String,
}

impl Default for AllParams {
    fn default() -> Self {
        Self {
            page: 4,
            search: String::new(),
        }
    }
}

/// The parameters to list, in sections. A search goes through all pages.
fn sections(ed: &EditorUi) -> Vec<(String, Vec<(&'static Param, View)>)> {
    let words = ed.all_params.search.to_ascii_uppercase();
    let words: Vec<_> = words.split_whitespace().collect();
    let page = PAGES[ed.all_params.page.min(PAGES.len() - 1)];
    let mut out: Vec<(String, Vec<_>)> = Vec::new();
    for param in &PARAMS {
        let Some(view) = param.view(&ed.patch) else {
            continue;
        };
        let title = if words.is_empty() {
            if param.page != page {
                continue;
            }
            param.section.to_owned()
        } else {
            let place = PAGES.iter().position(|&p| p == param.page).unwrap_or(0);
            let title = format!("{} · {}", PAGE_TABS[place], param.section);
            let text = format!("{title} {}", view.name.to_ascii_uppercase());
            if !words.iter().all(|word| text.contains(word)) {
                continue;
            }
            title
        };
        match out.last_mut() {
            Some((last, rows)) if *last == title => rows.push((param, view)),
            _ => out.push((title, vec![(param, view)])),
        }
    }
    out
}

/// Change a parameter, and what the FS1R changes along with it.
fn change(ed: &mut EditorUi, param: &Param, target: Target, value: u16) {
    // The engine loads a voice, a formant sequence or an effect type's defaults for these.
    let loads = matches!(
        param.id,
        "part.bank"
            | "part.program"
            | "fseq.bank"
            | "fseq.number"
            | "fx.rev.type"
            | "fx.var.type"
            | "fx.ins.type"
    );
    let message = if loads {
        ed.change_and_load(param, target, value)
    } else {
        ed.patch.set_param(param, target, value)
    };
    ed.send_sysex_and_persist(&message);
}

/// One parameter: its name, its value, and a line for where in its range it is.
fn cell(ed: &mut EditorUi, ui: &mut Ui, rect: Rect, param: &Param, view: &View) {
    let target = Target {
        part: ed.active_part,
        op: if param.page == Page::Unvoiced {
            ed.active_unv
        } else {
            ed.active_op
        },
    };
    let last = view.count() - 1;
    let now = view.index(ed.patch.param(param, target));
    let stored = view.index(ed.reference.param(param, target));
    let id = ui
        .scope_id()
        .with(("param", param.id, target.part, target.op));
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let mut next = now;

    if resp.drag_started() {
        ui.data_mut(|d| d.insert_temp(id, now as f32));
    }
    if resp.dragged() {
        // The whole range is about 250 points, but a step is never more than 12
        let (moved, fine) = ui.input(|i| (i.pointer.delta(), i.modifiers.shift));
        let speed = (last as f32 / 250.0).max(1.0 / 12.0) * if fine { 0.1 } else { 1.0 };
        let place = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(now as f32);
        let place = (moved.x - moved.y).mul_add(speed, place);
        let place = place.clamp(0.0, last as f32);
        ui.data_mut(|d| d.insert_temp(id, place));
        next = place.round() as usize;
    }
    let format = |i: i32| view.text(i.max(0) as usize).into_owned();
    if resp.clicked() && ui.input(|i| i.modifiers.alt) {
        next = stored;
    } else if resp.clicked() && last == 1 {
        next = 1 - now;
    } else if resp.double_clicked() {
        entry::open(ui.ctx(), id, view.text(now).into_owned());
    }
    if let Some(typed) = entry::show(ui, id, rect, &|text| {
        value_entry::read_with_units(text, 0, last as i32, &format)
    }) {
        next = typed.max(0) as usize;
    }

    let skin = Skin::current(ui.ctx());
    let painter = ui.painter();
    if resp.hovered() || resp.dragged() {
        painter.rect_filled(rect, CornerRadius::same(2), skin.field());
        painter.rect_stroke(
            rect,
            CornerRadius::same(2),
            Stroke::new(1.0_f32, skin.line_hi()),
            StrokeKind::Inside,
        );
    }
    let y = rect.center().y - 1.0;
    paint_tracked(
        painter,
        pos2(rect.left() + 4.0, y),
        Align2::LEFT_CENTER,
        &view.name.to_uppercase(),
        Type::CAPTION,
        skin.ink_2(),
    );
    let ink = if now == stored { skin.ink } else { skin.accent };
    paint_tracked(
        painter,
        pos2(rect.right() - 4.0, y),
        Align2::RIGHT_CENTER,
        &view.text(now).to_uppercase(),
        Type::CAPTION,
        ink,
    );
    let line = rect.bottom() - 1.5;
    let x = |i: usize| rect.left() + rect.width() * i as f32 / last.max(1) as f32;
    painter.hline(rect.x_range(), line, Stroke::new(1.0_f32, skin.line()));
    let from = x(view.zero());
    let (a, b) = (from.min(x(now)), from.max(x(now)));
    painter.hline(a..=b, line, Stroke::new(1.5_f32, ink));

    if next != now {
        change(ed, param, target, view.value(next));
    }
}

const HINT: &str =
    "DRAG TO CHANGE, SHIFT FOR FINE STEPS. DOUBLE-CLICK TO TYPE. ALT-CLICK TO RESET.";

/// The parameters that the current type of an effect block has, in two columns.
pub fn fx_values(ed: &mut EditorUi, ui: &mut Ui, rect: Rect, section: &str) {
    let width = (rect.width() - 16.0) / 2.0;
    let used: Vec<_> = PARAMS
        .iter()
        .filter(|p| p.page == Page::Effects && p.section == section && p.name.starts_with("Param "))
        .filter_map(|p| p.view(&ed.patch).map(|view| (p, view)))
        .collect();
    let rows = used.len().div_ceil(2);
    for (i, (param, view)) in used.iter().enumerate() {
        let (column, row) = (i / rows, i % rows);
        let corner = rect.min + vec2(column as f32 * (width + 16.0), row as f32 * ROW);
        let place = Rect::from_min_size(corner, vec2(width, ROW - 2.0));
        cell(ed, ui, place, param, view);
    }
}

pub fn show(ed: &mut EditorUi, ui: &mut Ui, content: Rect) {
    at(ui, content, |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        // A row centres its widgets in this height, so it has to be the tallest one's.
        ui.spacing_mut().interact_size.y = metrics::FIELD_H;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            ui.add(Segment::new(&mut ed.all_params.page, &PAGE_TABS).caption("PARAMETERS OF"));
            ui.add(
                Field::editable(&mut ed.all_params.search)
                    .width(200.0)
                    .hint("FIND..."),
            );
        });
        let searching = !ed.all_params.search.trim().is_empty();
        let page = PAGES[ed.all_params.page.min(PAGES.len() - 1)];
        ui.spacing_mut().interact_size.y = 28.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            if searching
                || matches!(
                    page,
                    Page::Part | Page::Voice | Page::Voiced | Page::Unvoiced
                )
            {
                ui.add(Segment::new(&mut ed.active_part, &PART_TABS).caption("PART"));
            }
            if searching || page == Page::Voiced {
                ui.add(Segment::new(&mut ed.active_op, &OP_TABS).caption("VOICED"));
            }
            if searching || page == Page::Unvoiced {
                ui.add(Segment::new(&mut ed.active_unv, &OP_TABS).caption("UNVOICED"));
            }
            if tracked_width(ui.painter(), Type::CAPTION, HINT) <= ui.available_width() {
                // On the baseline of the choices beside it
                let baseline = row_baseline(ui.max_rect().center().y);
                paint_tracked(
                    ui.painter(),
                    pos2(
                        ui.cursor().left(),
                        center_for_baseline(baseline, Type::CAPTION),
                    ),
                    Align2::LEFT_CENTER,
                    HINT,
                    Type::CAPTION,
                    Skin::current(ui.ctx()).ink_3(),
                );
            }
        });
        rule(ui);

        let sections = sections(ed);
        ScrollArea::vertical()
            .id_salt(("all-params", ed.all_params.page, searching))
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                let origin = ui.max_rect().min;
                let width = (ui.available_width() - GAP * COLUMNS as f32) / COLUMNS as f32;
                let mut heights = [0.0_f32; COLUMNS];
                for (title, rows) in &sections {
                    let shortest = (0..COLUMNS)
                        .min_by(|&a, &b| heights[a].total_cmp(&heights[b]))
                        .unwrap_or(0);
                    let top = heights[shortest];
                    let corner = origin + vec2(shortest as f32 * (width + GAP), top);
                    at(
                        ui,
                        Rect::from_min_size(corner, vec2(width, HEADING)),
                        |ui| {
                            ui.add(Label::section(title));
                        },
                    );
                    for (i, (param, view)) in rows.iter().enumerate() {
                        let y = (i as f32).mul_add(ROW, corner.y + HEADING);
                        let row =
                            Rect::from_min_size(Pos2::new(corner.x, y), vec2(width, ROW - 2.0));
                        if ui.is_rect_visible(row) {
                            cell(ed, ui, row, param, view);
                        }
                    }
                    heights[shortest] = top + HEADING + ROW * rows.len() as f32 + 18.0;
                }
                let height = heights.into_iter().fold(0.0, f32::max);
                ui.allocate_space(vec2(1.0, height));
                if sections.is_empty() {
                    note(ui, "NO PARAMETER HAS THIS IN ITS NAME.");
                }
            });
    });
}
