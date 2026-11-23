//! Names shared by every layer: how lift names compare, the muscle groups,
//! and the default muscle of each built-in exercise.

/// Lowercase, collapse non-alphanumerics to single spaces, trim.
pub fn norm_name(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut gap = false;
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out
}

/// Selectable muscle groups for per-muscle weekly volume.
pub const MUSCLES: &[&str] = &[
    "chest", "back", "shoulders", "side delts", "rear delts", "biceps", "triceps", "quads",
    "hamstrings", "glutes", "calves", "abs", "adductors", "other",
];

/// Default muscle per built-in exercise id (progress MUSCLE_BY_ID).
const MUSCLE_BY_ID: &[(&str, &str)] = &[
    ("mon-incline", "chest"), ("mon-pulldown", "back"), ("mon-lowrow", "back"), ("mon-tbar", "back"),
    ("mon-pecfly", "chest"), ("mon-rear", "rear delts"), ("mon-crunch", "abs"),
    ("tue-ohp", "shoulders"), ("tue-lat", "side delts"), ("tue-rear", "rear delts"),
    ("tue-preacher", "biceps"), ("tue-revcurl", "biceps"), ("tue-ohext", "triceps"), ("tue-pushdown", "triceps"),
    ("wed-hack", "quads"), ("wed-rdl", "hamstrings"), ("wed-legext", "quads"), ("wed-hamcurl", "hamstrings"),
    ("wed-adductor", "adductors"), ("wed-calf", "calves"), ("wed-legraise", "abs"), ("wed-woodchop", "abs"),
    ("thu-incline", "chest"), ("thu-pullup", "back"), ("thu-tbar", "back"), ("thu-lowrow", "back"),
    ("thu-pecfly", "chest"), ("thu-facepull", "rear delts"),
    ("fri-ohp", "shoulders"), ("fri-lat", "side delts"), ("fri-rear", "rear delts"),
    ("fri-ezcurl", "biceps"), ("fri-inccurl", "biceps"), ("fri-pushdown", "triceps"), ("fri-ohext", "triceps"),
    ("fri-legraise", "abs"),
    ("sat-legpress", "quads"), ("sat-rdl", "hamstrings"), ("sat-legext", "quads"), ("sat-hamcurl", "hamstrings"),
    ("sat-adductor", "adductors"), ("sat-calf", "calves"), ("sat-abwheel", "abs"),
];

pub fn muscle_by_id(id: &str) -> Option<&'static str> {
    MUSCLE_BY_ID.iter().find(|(k, _)| *k == id).map(|(_, m)| *m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_normalise() {
        assert_eq!(norm_name("Pull-ups / pulldown"), "pull ups pulldown");
        assert_eq!(norm_name("  RDL!! "), "rdl");
        assert_eq!(muscle_by_id("wed-rdl"), Some("hamstrings"));
        assert!(MUSCLES.contains(&"other"));
    }
}
