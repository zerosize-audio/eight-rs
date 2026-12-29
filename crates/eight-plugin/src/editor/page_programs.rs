// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! `PROGRAMS` tab: Searchable bank browser (Built-in Algorithmic Init / BYO EPROM Performances,
//! Voices, Fseqs), inline patch rename, revert, and `.syx` import/export.

use std::fmt::Write as _;
use std::sync::atomic::Ordering;

use eight_core::Fs1rState;
use eight_core::patch_file::FileEntry;
use eight_core::sysex::CATEGORIES;
use nih_plug_egui::egui::{Pos2, Rect, ScrollArea, Ui, vec2};
use zerosize_ui::{Button, Columns, Field, Label, Segment, TableRow, note, rule, table_header};

use super::{EditorUi, at};
use crate::os_files;

const SOURCES: [&str; 5] = [
    "INIT",
    "EPROM PERF",
    "EPROM VOICE",
    "EPROM FSEQ",
    ".SYX FILE",
];
/// The place of the imported `.syx` file in [`SOURCES`].
pub const FILE_SOURCE: usize = 4;

fn pick_syx(ed: &EditorUi) {
    os_files::pick_file_async("Import FS1R / DX7 SysEx", &["syx"], ed.syx_in_tx.clone());
}

/// The patches of the imported `.syx` file that match the filter `q`.
fn file_rows(ed: &mut EditorUi, ui: &mut Ui, cols: Columns<'_>, q: &str) {
    let Some(file) = &ed.file else { return };
    let part_lbl = format!("PART {}", ed.active_part + 1);
    let mut clicked = None;
    for (i, &entry) in file.patches.entries.iter().enumerate() {
        let item = file.patches.item(entry);
        let (kind, target) = match entry {
            FileEntry::Performance(_) => ("PERFORMANCE", "ALL 4 PARTS + FX"),
            FileEntry::Voice(_) if item.address == 0 => ("DX VOICE", part_lbl.as_str()),
            FileEntry::Voice(_) => ("VOICE", part_lbl.as_str()),
            FileEntry::Fseq(_) => ("FSEQ", "PERFORMANCE FSEQ"),
        };
        let mut about = kind.to_owned();
        if let Some(number) = item.number {
            let _ = write!(about, " {:03}", number + 1);
        }
        if !matches!(entry, FileEntry::Fseq(_))
            && let Some(category) = item.category.and_then(|c| CATEGORIES.get(c))
        {
            let _ = write!(about, " · {category}");
        }
        let name = item.name.to_ascii_uppercase();
        if !q.is_empty() && !name.contains(q) && !about.contains(q) {
            continue;
        }
        let idx_s = format!("{:03}", i + 1);
        let cells = [item.name.as_str(), about.as_str(), target];
        let ev = TableRow::new(&idx_s, &cells, cols)
            .selected(file.loaded == Some(i))
            .marked(file.loaded == Some(i))
            .show(ui);
        if ev.clicked {
            clicked = Some(i);
        }
    }
    if let Some(i) = clicked {
        ed.load_file_entry(i);
    }
}

pub fn show(ed: &mut EditorUi, ui: &mut Ui, content: Rect) {
    let x0 = content.left();
    let y0 = content.top();
    let rom_ok = ed.shared.rom_loaded.load(Ordering::Relaxed);
    let needs_rom = !rom_ok && (1..FILE_SOURCE).contains(&ed.prog_source);

    // ---- Top Toolbar: Source Selector + Search + Rename + SysEx I/O ----
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0), vec2(content.width(), 44.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                ui.add(Segment::new(&mut ed.prog_source, &SOURCES).caption("BANK"));
                ui.add_space(16.0);
                if ui.add(Button::new("IMPORT .SYX")).clicked() {
                    pick_syx(ed);
                }
                if ui.add(Button::new("EXPORT .SYX")).clicked() {
                    let default_name =
                        format!("{}.syx", ed.patch.perf_name().trim().replace(' ', "_"));
                    os_files::save_file_async(
                        "Export FS1R SysEx",
                        default_name,
                        &["syx"],
                        ed.syx_out_tx.clone(),
                    );
                }
                if ui.add(Button::new("REVERT")).clicked() {
                    ed.push_undo();
                    ed.patch = ed.reference.clone();
                    ed.rename_buf = ed.patch.perf_name();
                    ed.persist_and_push_full();
                }
            });
        },
    );

    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 54.0), vec2(content.width(), 48.0)),
        |ui| {
            // The row centres its widgets in this height, so it has to be the tallest one's.
            ui.spacing_mut().interact_size.y = zerosize_ui::metrics::FIELD_H;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.add(Label::caption("FILTER"));
                ui.add(
                    Field::editable(&mut ed.prog_search)
                        .width(280.0)
                        .hint("SEARCH PATCH..."),
                );
                ui.add_space(24.0);
                ui.add(Label::caption("NAME"));
                let r = ui.add(Field::editable(&mut ed.rename_buf).width(220.0));
                if r.changed() {
                    ed.rename();
                }
                if needs_rom {
                    ui.add_space(16.0);
                    if ui.add(Button::new("LOAD BYO EPROM").strong(true)).clicked() {
                        os_files::pick_file_async(
                            "Select FS1R v1.20 EPROM",
                            &["bin", "rom", "zip"],
                            ed.eprom_tx.clone(),
                        );
                    }
                }
            });
        },
    );

    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 110.0), vec2(content.width(), 12.0)),
        |ui| {
            rule(ui);
        },
    );

    // ---- Main Table Area ----
    let list_rect = Rect::from_min_max(
        Pos2::new(x0, y0 + 128.0),
        Pos2::new(content.right(), content.bottom() - 36.0),
    );
    let cols: Columns<'_> = &[
        ("#", 0.0),
        ("NAME", 110.0),
        ("BANK / CATEGORY", 490.0),
        ("TARGET", 830.0),
    ];

    at(ui, list_rect, |ui| {
        if needs_rom {
            ui.add_space(48.0);
            ui.add(Label::title("Bring-Your-Own FS1R v1.20 EPROM Required"));
            ui.add_space(12.0);
            zerosize_ui::body(
                ui,
                "eight-rs doesn't include Yamaha's factory presets. Load a 2 MB v1.20 EPROM dump from your own FS1R (or a .zip of it) in SETUP to unlock all 384 Performances (PrA-PrC), 1,408 Voices (Native + DX7), and 90 Formant Sequences — or import any .syx bank.",
            );
            ui.add_space(20.0);
            if ui
                .add(Button::new("CHOOSE EPROM / .ZIP").strong(true))
                .clicked()
            {
                os_files::pick_file_async(
                    "Select FS1R v1.20 EPROM",
                    &["bin", "rom", "zip"],
                    ed.eprom_tx.clone(),
                );
            }
            return;
        }

        if ed.prog_source == FILE_SOURCE && ed.file.is_none() {
            ui.add_space(48.0);
            ui.add(Label::title("No .syx File Open"));
            ui.add_space(12.0);
            zerosize_ui::body(
                ui,
                "Import a .syx file with FS1R performances, voices or formant sequences, or a DX7, DX7II or TX802 bank. Its patches are listed here, and a click loads one.",
            );
            ui.add_space(20.0);
            if ui
                .add(Button::new("CHOOSE .SYX FILE").strong(true))
                .clicked()
            {
                pick_syx(ed);
            }
            return;
        }

        table_header(ui, cols);
        let q = ed.prog_search.trim().to_ascii_uppercase();

        ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                match ed.prog_source {
                    0 => {
                        for i in 0..Fs1rState::INIT_TEMPLATE_COUNT {
                            let name = Fs1rState::init_template_name(i);
                            if !q.is_empty() && !name.to_ascii_uppercase().contains(&q) {
                                continue;
                            }
                            let idx_s = format!("{:03}", i + 1);
                            let cells = [name, "ALGORITHMIC INIT", "FULL PERFORMANCE"];
                            let ev = TableRow::new(&idx_s, &cells, cols)
                                .selected(ed.selected_prog == i)
                                .marked(ed.selected_prog == i)
                                .show(ui);
                            if ev.clicked {
                                ed.load_template(i);
                            }
                        }
                    }
                    1 => {
                        // 384 EPROM Performances with real names & categories read from the EPROM
                        if let Some(cat) = ed.catalog.clone() {
                            for entry in &cat.perfs {
                                let bank_cat = format!("{} · {}", entry.slot, entry.category);
                                if !q.is_empty()
                                    && !entry.name.to_ascii_uppercase().contains(&q)
                                    && !bank_cat.to_ascii_uppercase().contains(&q)
                                {
                                    continue;
                                }
                                let idx_s = format!("{:03}", entry.index + 1);
                                let cells =
                                    [entry.name.as_str(), bank_cat.as_str(), "ALL 4 PARTS + FX"];
                                let ev = TableRow::new(&idx_s, &cells, cols)
                                    .selected(ed.selected_prog == entry.index)
                                    .marked(ed.selected_prog == entry.index)
                                    .show(ui);
                                if ev.clicked {
                                    ed.load_rom_performance(entry.index);
                                }
                            }
                        }
                    }
                    2 => {
                        // 1,408 EPROM Voices (256 Native + 1,152 DX7) with real names & categories
                        let part_lbl = format!("PART {}", ed.active_part + 1);
                        if let Some(cat) = ed.catalog.clone() {
                            for entry in &cat.voices {
                                let bank_cat = format!("{} · {}", entry.slot, entry.category);
                                if !q.is_empty()
                                    && !entry.name.to_ascii_uppercase().contains(&q)
                                    && !bank_cat.to_ascii_uppercase().contains(&q)
                                {
                                    continue;
                                }
                                let idx_s = format!("{:04}", entry.index + 1);
                                let cells =
                                    [entry.name.as_str(), bank_cat.as_str(), part_lbl.as_str()];
                                let ev = TableRow::new(&idx_s, &cells, cols).show(ui);
                                if ev.clicked && ed.load_rom_voice(entry.index) {
                                    ed.status_msg = Some(format!(
                                        "LOADED {} ({}) -> PART {}",
                                        entry.name,
                                        entry.slot,
                                        ed.active_part + 1
                                    ));
                                }
                            }
                        }
                    }
                    FILE_SOURCE => file_rows(ed, ui, cols, &q),
                    _ => {
                        // 90 EPROM Formant Sequences with real 8-char names & frame counts
                        if let Some(cat) = ed.catalog.clone() {
                            for entry in &cat.fseqs {
                                let bank_cat = format!("{} · {}", entry.slot, entry.category);
                                if !q.is_empty()
                                    && !entry.name.to_ascii_uppercase().contains(&q)
                                    && !bank_cat.to_ascii_uppercase().contains(&q)
                                {
                                    continue;
                                }
                                let idx_s = format!("{:02}", entry.index);
                                let cells =
                                    [entry.name.as_str(), bank_cat.as_str(), "PERFORMANCE FSEQ"];
                                let ev = TableRow::new(&idx_s, &cells, cols).show(ui);
                                if ev.clicked {
                                    ed.load_rom_fseq(entry.index);
                                }
                            }
                        }
                    }
                }
            });
    });

    // Footer hint
    at(
        ui,
        Rect::from_min_size(
            Pos2::new(x0, content.bottom() - 24.0),
            vec2(content.width(), 22.0),
        ),
        |ui| {
            let msg = ed
                .status_msg
                .as_deref()
                .unwrap_or("TIP: CLICK ANY ROW TO LOAD INTO FSVR · VOICE LOADS INTO ACTIVE PART");
            note(ui, msg);
        },
    );
}
