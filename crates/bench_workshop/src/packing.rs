//! Which parcel an order arrives in (plan 22.4): the smallest box that holds every line, a tube for long thin
//! things, a crate for long flat ones, a machine crate for desktop machines and a pallet for standalone ones.
//! Capacity is a game rule: every item fits the box's sorted dimensions and the items fill at most half its volume.
use crate::catalogue::{MachineClass, ShopEntry};

/// Boxes from smallest to largest, with their inner size in millimetres (the sizes of the catalogue entries).
const BOXES: [(&str, [f64; 3]); 4] = [
    ("parcel_envelope", [330.0, 240.0, 30.0]),
    ("parcel_small", [300.0, 250.0, 200.0]),
    ("parcel_medium", [400.0, 300.0, 300.0]),
    ("parcel_large", [600.0, 400.0, 400.0]),
];

fn sorted(size: [f64; 3]) -> [f64; 3] {
    let mut s = size;
    s.sort_by(|a, b| b.total_cmp(a));
    s
}

/// The catalogue id of the parcel for these items (each unit listed once).
#[must_use]
pub fn parcel_for(items: &[&ShopEntry]) -> &'static str {
    let machine_class = |e: &&ShopEntry| e.machine.as_ref().map(|m| m.class);
    if items.iter().any(|e| machine_class(e) == Some(MachineClass::Standalone)) {
        return "parcel_pallet";
    }
    if items.iter().any(|e| e.is_machine) {
        return "parcel_machine";
    }
    let longest = items.iter().map(|e| sorted(e.size_mm)[0]).fold(0.0, f64::max);
    if longest > 600.0 {
        let thin =
            items.iter().filter(|e| sorted(e.size_mm)[0] > 600.0).all(|e| sorted(e.size_mm)[1] <= 110.0);
        return if thin { "parcel_tube" } else { "parcel_crate" };
    }
    let volume: f64 = items.iter().map(|e| e.size_mm[0] * e.size_mm[1] * e.size_mm[2]).sum();
    for (id, inner) in BOXES {
        let fits_each = items.iter().all(|e| {
            let (item, boxed) = (sorted(e.size_mm), sorted(inner));
            item.iter().zip(boxed).all(|(a, b)| *a <= b)
        });
        if fits_each && volume * 2.0 <= inner[0] * inner[1] * inner[2] {
            return id;
        }
    }
    "parcel_large"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::entry;

    fn pick(ids: &[&str]) -> &'static str {
        let entries: Vec<&ShopEntry> = ids.iter().map(|id| entry(id).expect(id)).collect();
        parcel_for(&entries)
    }

    #[test]
    fn small_orders_get_small_boxes() {
        assert_eq!(pick(&["endmill_3mm"]), "parcel_envelope");
        assert_eq!(pick(&["caliper_150", "endmill_3mm"]), "parcel_envelope");
    }

    #[test]
    fn machines_get_machine_crates_and_pallets() {
        assert_eq!(pick(&["mill_desktop_3axis"]), "parcel_machine");
        assert_eq!(pick(&["router_1300"]), "parcel_pallet");
        assert_eq!(pick(&["router_1300", "endmill_3mm"]), "parcel_pallet");
    }

    #[test]
    fn many_items_get_bigger_boxes() {
        let many = ["endmill_3mm"; 4];
        let big = pick(&["laptop", "stock_wood_100", "caliper_150"]);
        assert!(["parcel_small", "parcel_medium", "parcel_large"].contains(&big), "{big}");
        assert_ne!(pick(&many), "parcel_pallet");
    }
}
