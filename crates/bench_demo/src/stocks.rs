//! The stock the laptop's shop sells, as the demo tree names it.
use bench_workshop::catalogue::{self, EntryKind, ShopShape, Support};
use std::sync::OnceLock;

/// Footprint of a stock seen from above.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outline {
    /// Rectangle: width (X) and depth (Y) in millimetres.
    Rect {
        /// Width (X).
        w: f64,
        /// Depth (Y).
        h: f64,
    },
    /// Disc of this diameter in millimetres.
    Disc {
        /// Diameter.
        d: f64,
    },
}

/// One shop stock item (one size of one material).
#[derive(Clone, Debug)]
pub struct Stock {
    /// File name without extension, kebab case, e.g. `aluminum-6061-block-100-x-100-x-20`.
    pub slug: String,
    /// Shop display name.
    pub name: String,
    /// Workpiece-library material id.
    pub material: String,
    /// Footprint.
    pub outline: Outline,
    /// Thickness (Z) in millimetres.
    pub thickness: f64,
    /// Bore of a tube in millimetres (informational: demo paths ignore the void).
    pub bore: Option<f64>,
    /// Shop shape word, for the file header.
    pub shape: &'static str,
}

fn shape_word(shape: ShopShape) -> &'static str {
    match shape {
        ShopShape::Box => "box",
        ShopShape::Cylinder => "cylinder",
        ShopShape::Tube => "tube",
        ShopShape::Rod => "rod",
        ShopShape::Sheet => "sheet",
        ShopShape::Cone => "cone",
        ShopShape::Sphere => "sphere",
        _ => "other",
    }
}

fn build(entry: &catalogue::ShopEntry) -> Stock {
    let [x, y, z] = entry.size_mm;
    let shape = entry.visual.shape;
    let (outline, thickness) = match shape {
        ShopShape::Cylinder | ShopShape::Tube | ShopShape::Cone | ShopShape::Sphere => {
            (Outline::Disc { d: x.min(y) }, z)
        }
        _ => (Outline::Rect { w: x, h: y }, z),
    };
    Stock {
        slug: entry.id.strip_prefix("stock_").unwrap_or(&entry.id).replace('_', "-"),
        name: entry.name.clone(),
        material: entry.material.clone().unwrap_or_else(|| "unknown".into()),
        outline,
        thickness,
        bore: entry.bore_mm,
        shape: shape_word(shape),
    }
}

/// Every orderable stock item, in catalogue order. Items the shop only lists as planned have no simulated material.
#[must_use]
pub fn all() -> &'static [Stock] {
    static STOCKS: OnceLock<Vec<Stock>> = OnceLock::new();
    STOCKS.get_or_init(|| {
        catalogue::entries()
            .iter()
            .filter(|e| e.kind == EntryKind::Stock && e.support != Support::Planned)
            .map(build)
            .collect()
    })
}

/// The stock with this slug.
#[must_use]
pub fn by_slug(slug: &str) -> Option<&'static Stock> {
    all().iter().find(|s| s.slug == slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_unique_kebab_case_and_many() {
        let stocks = all();
        assert!(stocks.len() > 60, "{} stocks", stocks.len());
        let mut seen = std::collections::HashSet::new();
        for s in stocks {
            assert!(seen.insert(s.slug.clone()), "duplicate slug {}", s.slug);
            assert!(
                s.slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                "bad slug {}",
                s.slug
            );
            assert!(s.thickness > 0.0, "{}", s.slug);
        }
    }
}
