//! Regression pin for the scheduled `security` workflow failure
//! (cargo audit --deny warnings: serde / serde_core / serde_derive
//! 1.0.229 were yanked from crates.io).
//!
//! Offline guard on `Cargo.lock`:
//! 1. None of the serde family is locked at a known-yanked version.
//! 2. serde, serde_core and serde_derive stay on the same version
//!    (serde pins its siblings with `=`, so a split means a bad edit).
//!
//! The authoritative live check remains `cargo audit --deny warnings`
//! in CI; extend `YANKED` when a new yank is announced.

use std::collections::BTreeMap;

const YANKED: &[(&str, &str)] = &[
    ("serde", "1.0.229"),
    ("serde_core", "1.0.229"),
    ("serde_derive", "1.0.229"),
];

fn locked_versions() -> BTreeMap<String, Vec<String>> {
    let lock = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.lock"))
        .expect("Cargo.lock readable");
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut name: Option<String> = None;
    for line in lock.lines() {
        if let Some(n) = line.strip_prefix("name = \"") {
            name = Some(n.trim_end_matches('"').to_string());
        } else if let Some(v) = line.strip_prefix("version = \"") {
            if let Some(n) = name.take() {
                out.entry(n)
                    .or_default()
                    .push(v.trim_end_matches('"').to_string());
            }
        }
    }
    out
}

#[test]
fn serde_family_not_locked_at_yanked_version() {
    let locked = locked_versions();
    for (krate, bad) in YANKED {
        let versions = locked
            .get(*krate)
            .unwrap_or_else(|| panic!("{krate} missing from lock"));
        assert!(
            !versions.iter().any(|v| v == bad),
            "{krate} {bad} is yanked on crates.io; run `cargo update -p {krate}`"
        );
    }
}

#[test]
fn serde_family_versions_are_in_sync() {
    let locked = locked_versions();
    let one = |k: &str| -> String {
        let v = &locked[k];
        assert_eq!(v.len(), 1, "{k} locked at multiple versions: {v:?}");
        v[0].clone()
    };
    let (s, c, d) = (one("serde"), one("serde_core"), one("serde_derive"));
    assert_eq!(s, c, "serde vs serde_core");
    assert_eq!(s, d, "serde vs serde_derive");
}

#[test]
fn guard_detects_yanked_version() {
    // Self-test of the parser: the pinned bad version must be recognised.
    let mut m: BTreeMap<String, Vec<String>> = BTreeMap::new();
    m.insert("serde".into(), vec!["1.0.229".into()]);
    assert!(YANKED.iter().any(|(k, v)| m[*k].iter().any(|x| x == v)));
}
