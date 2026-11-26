//! Pentest-prep startup guard: refuse to boot if a default / demo /
//! placeholder credential would be in effect.
//!
//! See `/home/rainer/Desktop/h2ck.me/projects/_pentest-prep/startup-guard/SPEC.md`
//! for the fleet-wide design. This module is XTR's binding of that
//! spec, vendoring the shared `BANNED-DEFAULTS.json` registry via
//! `include_str!` so the gate is self-contained (the JSON is baked
//! into the binary at compile time; no runtime file read).
//!
//! Called from `main::run_server` after config load and before
//! listener bind. On any `Kind::Fatal` the caller exits with
//! `78` (sysexits.h `EX_CONFIG`) in `APP_ENV=prod|staging`.
//!
//! Scope: config-tree flatten + `banned_env_combinations`. JWK /
//! fingerprint checks from the spec are not relevant to XTR
//! (no JWK material; no release-build flag gates).

pub mod banned_defaults;

pub use banned_defaults::{run, EnvMode, Finding, Kind};
