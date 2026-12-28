// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! `zerosize-ui` IGFX neural preset generator controls on `HOME` (replaces `RANDOM`).
//!
//! Layout inside the `HOME` right-column hero block:
//!   `[ AmountSlider ]  [ Dice IGFX ]  [ < CATEGORY > v ]  [ UNDO ]`
//!   `SCOPE: ALL | OPS | FILTER | FX`
//!
//! Uses `zerosize_ui::Stepper::list` (backed by `zerosize_ui::PopupList`) for the native
//! UI-kit 17-category dropdown with chevron stepping, wheel, Alt-click reset to `RANDOM`,
//! double-click typed search, and foreground multi-column popup selection.

use nih_plug_egui::egui::{Rect, Ui, pos2, vec2};
use zerosize_ui::{AmountSlider, Button, Icon, Segment, Stepper, entry, metrics};

use crate::igfx::{IgfxCategory, IgfxDeck, IgfxModel, IgfxRng, NUM_CATEGORIES};
use crate::value_entry;

/// `id_salt` for the IGFX category `zerosize_ui::Stepper::list` dropdown.
pub const CAT_STEPPER_SALT: &str = "igfx-category-dropdown";

/// UI state held inside `EditorUi` for the IGFX preset generator.
pub struct IgfxUiState {
    pub model: IgfxModel,
    pub category: IgfxCategory,
    pub amount: f32,
    pub scope: usize,
    pub rng: IgfxRng,
    pub deck: IgfxDeck,
}

impl IgfxUiState {
    /// Creates UI state from embedded `igfx-eight.igfx` bytes.
    #[must_use]
    pub fn from_bytes(bytes: &'static [u8], expected_schema_hash: Option<u64>) -> Self {
        let model = IgfxModel::from_bytes(bytes).expect("embedded IGFX model must be valid");
        if let Some(h) = expected_schema_hash {
            model
                .verify_schema(h)
                .expect("embedded IGFX model schema_hash mismatch");
        }
        let mut rng = IgfxRng::from_clock();
        let deck = IgfxDeck::new(&mut rng);
        Self {
            model,
            category: IgfxCategory::Random,
            amount: 1.0,
            scope: 0,
            rng,
            deck,
        }
    }
}

/// Actions returned by [`draw_igfx_controls`] for `EditorUi` to apply.
#[derive(Debug, Default, Clone, Copy)]
pub struct IgfxActions {
    pub generate: bool,
    pub undo: bool,
}

/// Draws the IGFX randomizer row + `SCOPE` segment inside the `HOME` hero block.
pub fn draw_igfx_controls(
    ui: &mut Ui,
    state: &mut IgfxUiState,
    scopes: &[&str],
    can_undo: bool,
) -> IgfxActions {
    let mut actions = IgfxActions::default();

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;

        // 1. AmountSlider (0..100% morph/blend from current patch toward IGFX target)
        let prev_pct = (state.amount * 100.0).round() as i32;
        let alt_held = ui.input(|i| i.modifiers.alt);
        let resp = ui.add(AmountSlider::new(&mut state.amount).track(146.0));
        let pre = value_entry::before_press(ui, &resp, prev_pct);
        if alt_held && resp.clicked() {
            state.amount = 1.0;
        }
        let key = resp.id.with("igfx-amount-typed");
        if resp.double_clicked() && !alt_held {
            let restored = pre.unwrap_or(prev_pct);
            state.amount = (restored as f32 / 100.0).clamp(0.0, 1.0);
            entry::open(ui.ctx(), key, format!("{restored}%"));
        }
        let val_rect = Rect::from_min_size(
            pos2(resp.rect.right() - 10.0, resp.rect.center().y - 14.0),
            vec2(78.0, 28.0),
        );
        if let Some(pct) = entry::show(ui, key, val_rect, &|t| {
            value_entry::read_with_units(t, 0, 100, &|v| format!("{v}%"))
        }) {
            state.amount = (pct as f32 / 100.0).clamp(0.0, 1.0);
        }

        // 2. IGFX Generate Button (neural preset generator)
        if ui
            .add(
                Button::new("IGFX")
                    .strong(true)
                    .icon(Icon::Dice)
                    .width(98.0),
            )
            .clicked()
        {
            actions.generate = true;
        }

        // 3. Native zerosize-ui Dropdown (`Stepper::list` -> `PopupList`) for all 17 categories
        let was_open = Stepper::list_open(ui.ctx(), CAT_STEPPER_SALT);
        let mut cat_i = state.category.index() as i32;
        let fmt_cat = |v: i32| {
            IgfxCategory::from_index(v.clamp(0, (NUM_CATEGORIES - 1) as i32) as usize)
                .unwrap_or(IgfxCategory::Random)
                .label()
                .to_owned()
        };
        let cat_resp = ui.add(
            Stepper::new(&mut cat_i, 0..=((NUM_CATEGORIES - 1) as i32))
                .wrap(true)
                .default(IgfxCategory::Random.index() as i32)
                .accent(state.category != IgfxCategory::Random)
                .format(&fmt_cat)
                .id_salt(CAT_STEPPER_SALT)
                .height(metrics::BUTTON_H)
                .list(9),
        );
        if cat_resp.changed() {
            if let Some(cat) = IgfxCategory::from_index(cat_i as usize) {
                state.category = cat;
            }
            // Picking directly from the open PopupList immediately generates that category;
            // stepping with chevrons/wheel updates selection cleanly without spamming undo.
            if was_open {
                actions.generate = true;
            }
        }
        if cat_resp.secondary_clicked() {
            state.category = IgfxCategory::Random;
            Stepper::set_list_open(ui.ctx(), CAT_STEPPER_SALT, false);
        }

        // 4. UNDO Button (restores full pre-IGFX patch state)
        if ui
            .add_enabled(can_undo, Button::new("UNDO").width(72.0))
            .clicked()
        {
            actions.undo = true;
        }
    });

    if !scopes.is_empty() {
        ui.add(Segment::new(&mut state.scope, scopes).caption("SCOPE"));
    }

    actions
}
