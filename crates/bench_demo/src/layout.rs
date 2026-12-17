//! The shape of the demo tree: which directories and files exist, derived from the stock list and operation list.
use crate::{ops, stocks};

/// Tool diameters (mm) offered as the first folder level.
pub const DIAMETERS: [u32; 4] = [1, 3, 5, 10];
/// Start positions offered as the second level: where the work zero sits on the stock.
pub const STARTS: [&str; 2] = ["center", "corner"];

/// What a path below the demo root names.
#[derive(Clone, Debug)]
pub enum Target {
    /// The demo root itself.
    Root,
    /// `gcode`.
    Gcode,
    /// `gcode/<diameter>`.
    Diameter(u32),
    /// `gcode/<diameter>/<start>`.
    Start(u32, bool),
    /// `gcode/<diameter>/<start>/<operation>`; the flag is true for a corner start.
    Operation(u32, bool, &'static ops::Operation),
    /// A G-code file.
    File(u32, bool, &'static ops::Operation, &'static stocks::Stock),
}

/// One entry of a directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Child {
    /// Entry name.
    pub name: String,
    /// True for a directory.
    pub dir: bool,
}

/// Parses a path relative to the demo root (no leading slash needed); `None` when it names nothing in the tree.
#[must_use]
pub fn parse(rel: &str) -> Option<Target> {
    let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [] => Some(Target::Root),
        ["gcode", rest @ ..] => parse_gcode(rest),
        _ => None,
    }
}

fn parse_gcode(rest: &[&str]) -> Option<Target> {
    let Some(first) = rest.first() else { return Some(Target::Gcode) };
    let diameter = DIAMETERS.iter().copied().find(|d| d.to_string() == *first)?;
    let Some(second) = rest.get(1) else { return Some(Target::Diameter(diameter)) };
    let corner = match *second {
        "center" => false,
        "corner" => true,
        _ => return None,
    };
    let Some(third) = rest.get(2) else { return Some(Target::Start(diameter, corner)) };
    let op = ops::by_name(third)?;
    let Some(last) = rest.get(3) else { return Some(Target::Operation(diameter, corner, op)) };
    if rest.len() > 4 {
        return None;
    }
    let stock = stocks::by_slug(last.strip_suffix(".nc")?)?;
    Some(Target::File(diameter, corner, op, stock))
}

/// The entries of a directory target; empty for files.
#[must_use]
pub fn children(target: &Target) -> Vec<Child> {
    let dir = |name: String| Child { name, dir: true };
    match target {
        Target::Root => vec![dir("gcode".into())],
        Target::Gcode => DIAMETERS.iter().map(|d| dir(d.to_string())).collect(),
        Target::Diameter(_) => STARTS.iter().map(|s| dir((*s).into())).collect(),
        Target::Start(..) => ops::OPERATIONS.iter().map(|o| dir(o.name.into())).collect(),
        Target::Operation(..) => stocks::all()
            .iter()
            .map(|s| Child { name: format!("{}.nc", s.slug), dir: false })
            .collect(),
        Target::File(..) => Vec::new(),
    }
}

/// The relative path of a target, with `/` separators.
#[must_use]
pub fn path_of(target: &Target) -> String {
    let start = |c: bool| if c { "corner" } else { "center" };
    match target {
        Target::Root => String::new(),
        Target::Gcode => "gcode".into(),
        Target::Diameter(d) => format!("gcode/{d}"),
        Target::Start(d, c) => format!("gcode/{d}/{}", start(*c)),
        Target::Operation(d, c, o) => format!("gcode/{d}/{}/{}", start(*c), o.name),
        Target::File(d, c, o, s) => format!("gcode/{d}/{}/{}/{}.nc", start(*c), o.name, s.slug),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_child_parses_back() {
        let mut stack = vec![Target::Root];
        let mut files = 0;
        while let Some(t) = stack.pop() {
            for c in children(&t) {
                let rel = format!("{}/{}", path_of(&t), c.name);
                let parsed = parse(&rel).unwrap_or_else(|| panic!("{rel} does not parse"));
                assert_eq!(path_of(&parsed), rel.trim_start_matches('/'));
                if c.dir {
                    stack.push(parsed);
                } else {
                    files += 1;
                }
            }
        }
        assert_eq!(files, 4 * 2 * ops::OPERATIONS.len() * stocks::all().len());
    }

    #[test]
    fn junk_paths_name_nothing() {
        for rel in ["x", "gcode/2", "gcode/3/middle", "gcode/3/center/nothing", "gcode/3/center/contour/x.nc",
            "gcode/3/center/contour/../x", "gcode/3/center/contour/a/b.nc"] {
            assert!(parse(rel).is_none(), "{rel}");
        }
    }
}
