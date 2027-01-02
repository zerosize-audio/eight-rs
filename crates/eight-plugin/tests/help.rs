// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The user guide says what the pages show: every knob with its range, and every name in a list.

mod common;

use std::sync::Arc;

use common::{Knob, Window};
use eight_core::sysex::{
    CTRL_DESTS, FILTER_TYPES, LFO_WAVES, SPECTRAL_FORMS, UNV_MODES, decode_algorithm,
};
use eight_plugin::editor::{GUIDE, Page, TAB_NAMES, guide};
use eight_plugin::engine::Shared;

const GUIDE_PAGE: &str = include_str!("../../../docs/index.html");

/// The part of the guide with this id.
fn section(id: &str) -> &'static str {
    let (_, rest) = GUIDE_PAGE
        .split_once(&format!("id=\"{id}\""))
        .unwrap_or_else(|| panic!("the guide has no section {id}"));
    rest.split_once("</section>").map_or(rest, |(own, _)| own)
}

/// What stands between `open` and `close`, each time.
fn between<'a>(text: &'a str, open: &'a str, close: &'a str) -> impl Iterator<Item = &'a str> {
    text.split(open)
        .skip(1)
        .filter_map(move |rest| rest.split_once(close).map(|(own, _)| own))
}

/// The names and ranges in the section's tables of knobs.
fn rows(id: &str) -> Vec<(String, String)> {
    between(section(id), "<table class=\"range\">", "</table>")
        .flat_map(|table| between(table, "<tr><th>", "</td>"))
        .map(|row| {
            let (name, range) = row.split_once("</th><td>").expect("a name and a range");
            (name.to_owned(), range.to_owned())
        })
        .collect()
}

/// The lowest and the highest value that the knob shows.
fn range(window: &mut Window, knob: &Knob) -> String {
    let [low, high] = [2000.0, -2000.0].map(|by| window.turn(knob, by));
    format!("{low} to {high}")
}

const PAGES: [(Page, &str); 6] = [
    (Page::Home, "home"),
    (Page::Parts, "parts"),
    (Page::Ops, "ops"),
    (Page::Formant, "formant"),
    (Page::Filter, "filter"),
    (Page::Fx, "fx"),
];

#[test]
fn the_guide_has_every_knob_with_its_range() {
    let mut gaps = Vec::new();
    for (page, id) in PAGES {
        let mut window = Window::new(Arc::new(Shared::new()), page);
        let rows = rows(id);
        let knobs = window.knobs();
        assert!(!knobs.is_empty(), "no knobs on {id}");
        for knob in &knobs {
            let named = rows
                .iter()
                .any(|(name, _)| name.replace(' ', "") == knob.label);
            // An effect's own knobs are others in every type.
            if !named && page == Page::Fx {
                continue;
            }
            let range = range(&mut window, knob);
            let found = rows
                .iter()
                .any(|(name, said)| name.replace(' ', "") == knob.label && *said == range);
            if !found {
                gaps.push(format!("{id}: {} {range}", knob.label));
            }
        }
        for (name, _) in &rows {
            if !knobs.iter().any(|knob| name.replace(' ', "") == knob.label) {
                gaps.push(format!("{id}: {name} is not on the page"));
            }
        }
    }
    assert!(
        gaps.is_empty(),
        "docs/index.html differs from the editor:\n{}",
        gaps.join("\n")
    );
}

#[test]
fn the_guide_has_every_name_in_the_lists() {
    let mut gaps = Vec::new();
    for (id, names) in [
        ("ops", &SPECTRAL_FORMS[..]),
        ("formant", &UNV_MODES),
        ("filter", &FILTER_TYPES),
        ("filter", &LFO_WAVES),
        ("parts", &CTRL_DESTS[17..]),
    ] {
        for name in names {
            let name = name.replace('&', "&amp;").replace('>', "&gt;");
            if !section(id).contains(&format!("<b>{name}</b>")) {
                gaps.push(format!("{id}: {name}"));
            }
        }
    }
    assert!(
        gaps.is_empty(),
        "docs/index.html lacks:\n{}",
        gaps.join("\n")
    );
}

#[test]
fn the_algorithms_are_drawn_as_they_are() {
    let drawn: Vec<_> = between(section("ops"), "<svg data-alg=\"", ">").collect();
    assert_ne!(drawn.len(), 0, "no algorithm is drawn");
    for tag in drawn {
        let mut values = tag.split('"').step_by(2);
        let number: usize = values.next().unwrap().parse().unwrap();
        let (carriers, edges) = (values.next().unwrap(), values.next().unwrap());
        let real = decode_algorithm(number - 1);
        let real_carriers: String = (0..8)
            .filter(|&op| real.carriers & 1 << op != 0)
            .map(|op| (op + 1).to_string())
            .collect();
        let real_edges: Vec<_> = real.edges[..real.edge_count]
            .iter()
            .map(|(from, to)| format!("{}{}", from + 1, to + 1))
            .collect();
        assert_eq!(carriers, real_carriers, "algorithm {number}");
        assert_eq!(edges, real_edges.join(" "), "algorithm {number}");
    }
}

#[test]
fn the_help_button_opens_the_guide_at_the_page() {
    for (tab, name) in TAB_NAMES.iter().enumerate() {
        let mut window = Window::new(Arc::new(Shared::new()), Page::from_index(tab));
        // The button stands before the tools, at the right end of the header.
        let place = window.place_of_first("?");
        assert!(place.x > 1180.0 && place.y < 60.0, "{name}: {place}");
        let opened = window.click_for_url(place);
        assert_eq!(opened.as_deref(), Some(guide(tab).as_str()), "{name}");
        let id = guide(tab).strip_prefix(GUIDE).unwrap().replace('#', "");
        section(&id);
    }
}
