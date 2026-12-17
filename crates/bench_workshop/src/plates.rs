//! Name plates. A plate is an ordinary shop item (`name_plate`) hung on a bench's pegboard: it can be moved, sent to
//! the trash, ordered from the shop and renamed like any other item. Every new workbench comes with one for free.
//! The text is the item's name; the look (panel, stencil, pen) lives in the item's parameters.
use crate::catalogue;
use crate::model::{HangerKind, Item, ItemId, ItemState, Location, ParamValue, SlotId, SlotKind, Workshop};
use crate::refusal::{Refusal, RefusalCode};
use crate::rules::check_placement;
use std::collections::BTreeMap;

/// The catalogue id of the plate.
pub const PLATE_ID: &str = "name_plate";
/// The parameter keys of a plate's look.
pub const LOOK_KEYS: [&str; 3] = ["plate_panel", "plate_stencil", "plate_pen"];

/// Whether a stored look word is acceptable (short, lowercase, no surprises).
#[must_use]
pub fn is_look_word(word: &str) -> bool {
    !word.is_empty() && word.len() <= 24 && word.chars().all(|c| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit())
}

/// Hangs a new plate named `text` on the pegboard of `slot`, as near the top middle as a free place allows.
/// Returns its id, or `None` when the bench has no pegboard room left.
pub fn give_plate(shop: &mut Workshop, slot: &SlotId, text: &str) -> Option<ItemId> {
    let entry = catalogue::entry(PLATE_ID)?;
    let SlotKind::Workbench(spec) = &shop.slot(slot)?.kind else { return None };
    let (cells_w, cells_h) = entry.wall_cells();
    let (columns, rows) = (spec.wall_columns, spec.wall_rows);
    if cells_w > columns || cells_h > rows {
        return None;
    }
    let middle = (columns - cells_w) / 2;
    let item_id = shop.new_item_id();
    let mut item = Item {
        item_id: item_id.clone(),
        catalogue_id: PLATE_ID.into(),
        kind: entry.item_kind(),
        name: text.chars().take(28).collect(),
        location: Location::Trash,
        trashed_from: None,
        state: ItemState::default(),
        size_mm: None,
        params: BTreeMap::new(),
        home: None,
    };
    // Rows from the top; in each row the columns nearest the middle first.
    let mut columns_by_distance: Vec<u16> = (0..=columns - cells_w).collect();
    columns_by_distance.sort_by_key(|c| c.abs_diff(middle));
    for row in 0..=rows - cells_h {
        for &column in &columns_by_distance {
            let place = Location::Wall { slot: slot.clone(), column, row, hanger: HangerKind::default() };
            if check_placement(shop, &item, &place).is_ok() {
                item.location = place;
                shop.items.insert(item_id.clone(), item);
                return Some(item_id);
            }
        }
    }
    None
}

/// Gives every workbench of a workshop saved before plates were items one, named after the bench, once.
pub fn give_missing(shop: &mut Workshop) {
    if shop.plates_given {
        return;
    }
    let benches: Vec<(SlotId, String)> = shop
        .slots
        .iter()
        .filter(|s| matches!(s.kind, SlotKind::Workbench(_)))
        .map(|s| (s.slot_id.clone(), s.label.clone()))
        .collect();
    for (slot, label) in benches {
        give_plate(shop, &slot, &label);
    }
    shop.plates_given = true;
}

/// Whether this item is a name plate.
#[must_use]
pub fn is_plate(item: &Item) -> bool {
    item.catalogue_id == PLATE_ID
}

/// Stores a plate's look (panel, stencil, pen) in its parameters.
///
/// # Errors
/// `InvalidCommand` when the item is not a plate or a word is not a short lowercase word.
pub fn apply_look(item: &mut Item, panel: &str, stencil: &str, pen: &str) -> Result<(), Refusal> {
    let words = [panel, stencil, pen];
    if !is_plate(item) || !words.iter().all(|w| is_look_word(w)) {
        return Err(Refusal::new(RefusalCode::InvalidCommand, "That is not a name plate look.")
            .with_items([item.item_id.clone()]));
    }
    for (key, word) in LOOK_KEYS.iter().zip(words) {
        item.params.insert((*key).into(), ParamValue::Text(word.into()));
    }
    Ok(())
}
