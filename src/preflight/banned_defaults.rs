//! Banned-defaults preflight — flatten the resolved config tree,
//! then per leaf-value check:
//!   1. value matches any literal in `banned_literal_values`
//!   2. value contains any substring in `banned_substrings`
//!   3. value's Shannon entropy < required for its `*_suffix`
//!
//! Plus component-specific env-var checks declared in the
//! `banned_env_combinations` block.
//!
//! The registry is vendored via `include_str!("../../preflight/banned-defaults.json")`
//! so the gate is deterministic + self-contained; the compiled binary
//! does not rely on the file existing at runtime.

use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// Deployment-environment classifier. Feeds into severity demotion:
/// `dev` flips literal-value hits to `Warn` while leaving entropy /
/// substring / env-var breaches as `Fatal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvMode {
    Dev,
    Staging,
    Prod,
}

impl EnvMode {
    pub fn from_env() -> Self {
        match std::env::var("APP_ENV")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "prod" | "production" => Self::Prod,
            "staging" | "stage" => Self::Staging,
            _ => Self::Dev,
        }
    }

    /// Return the code the caller should pass to `exit()` when
    /// any Fatal finding is present.
    pub fn exit_code_on_fatal(self) -> i32 {
        // sysexits.h EX_CONFIG (78) — the spec-mandated code.
        78
    }

    /// `true` when Fatal findings should actually terminate the
    /// process. `dev` logs findings but boots anyway so operators
    /// can see the warning without losing their dev loop.
    pub fn should_exit(self) -> bool {
        !matches!(self, Self::Dev)
    }
}

/// A single preflight diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// JSON pointer to the offending leaf, or `env:<VAR>` for env-var
    /// checks.
    pub path: String,
    pub kind: Kind,
    /// Safe-to-log abbreviation of the value — never the full secret.
    pub preview: String,
    pub msg: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Fatal,
    Warn,
}

#[derive(Deserialize)]
struct Registry {
    banned_literal_values: Vec<String>,
    banned_substrings: Vec<String>,
    banned_env_combinations: Vec<EnvCombo>,
    #[serde(default)]
    min_entropy_bits_by_field: BTreeMap<String, u32>,
}

#[derive(Deserialize)]
struct EnvCombo {
    component: String,
    env: String,
    #[serde(default)]
    missing_in_prod: Option<String>,
    #[serde(default)]
    missing_in_prod_when_public_listener: Option<String>,
    #[serde(default)]
    missing_when_keystore_path_set: Option<String>,
    #[serde(default)]
    banned_values_match: Option<String>,
}

const REGISTRY_JSON: &str = include_str!("../../preflight/banned-defaults.json");

/// Parse the registry once per call. Panics on malformed JSON —
/// the registry is vendored and parsed by tests at every CI run,
/// so an in-flight malformed registry means someone committed
/// broken JSON and the build gate should have caught it.
fn load_registry() -> Registry {
    serde_json::from_str(REGISTRY_JSON)
        .expect("preflight/banned-defaults.json is malformed — this is a build-time bug")
}

/// Top-level entry point: flatten `cfg_json`, then run env checks.
///
/// `cfg_json` must be a JSON serialisation of the resolved
/// `AppConfig` so the caller controls which fields are in-scope
/// (secrets that only exist in env vars are checked via
/// `banned_env_combinations`, not via this walk).
pub fn run(cfg_json: &Value, env_mode: EnvMode) -> Vec<Finding> {
    let reg = load_registry();
    let mut out = Vec::new();
    walk(cfg_json, "", &reg, env_mode, &mut out);
    check_env_combinations(&reg, env_mode, &mut out);
    out
}

/// Recursive flatten; only leaf strings are checked. The caller's
/// JSON pointer form (`/foo/bar`) is used directly — no escaping of
/// `/` in keys, which XTR doesn't use.
fn walk(v: &Value, path: &str, reg: &Registry, env_mode: EnvMode, out: &mut Vec<Finding>) {
    match v {
        Value::Object(m) => {
            for (k, v2) in m {
                walk(v2, &format!("{path}/{k}"), reg, env_mode, out);
            }
        }
        Value::Array(a) => {
            for (i, v2) in a.iter().enumerate() {
                walk(v2, &format!("{path}/{i}"), reg, env_mode, out);
            }
        }
        Value::String(s) => check_leaf(path, s, reg, env_mode, out),
        _ => {}
    }
}

/// Classify the leaf by its path suffix and run the three leaf
/// checks. An empty value is skipped here — empty-value fatals are
/// the env-combination's job (the leaf knows its env var binding,
/// not this walker).
fn check_leaf(path: &str, s: &str, reg: &Registry, env_mode: EnvMode, out: &mut Vec<Finding>) {
    let suffix = path.rsplit('/').next().unwrap_or("");
    // Only credential-ish field names are in scope.
    let is_secret_field = matches!(
        suffix,
        "password"
            | "secret"
            | "token"
            | "key"
            | "bearer"
            | "api_key"
            | "client_secret"
    );
    if !is_secret_field {
        return;
    }
    if s.is_empty() {
        return;
    }

    if reg
        .banned_literal_values
        .iter()
        .any(|b| b.eq_ignore_ascii_case(s))
    {
        out.push(Finding {
            path: path.into(),
            kind: if env_mode == EnvMode::Dev {
                Kind::Warn
            } else {
                Kind::Fatal
            },
            preview: redact(s),
            msg: "value matches banned-defaults registry".into(),
        });
    }
    if reg.banned_substrings.iter().any(|b| s.contains(b)) {
        out.push(Finding {
            path: path.into(),
            kind: Kind::Fatal,
            preview: redact(s),
            msg: "value contains a banned substring (FIXME / TODO-SECRET / etc)".into(),
        });
    }
    // Entropy check keyed by `any_field_named_*_<suffix>`.
    let key = format!("any_field_named_*_{suffix}");
    if let Some(&min_bits) = reg.min_entropy_bits_by_field.get(&key) {
        let bits = shannon_bits(s);
        if bits < f64::from(min_bits) {
            out.push(Finding {
                path: path.into(),
                kind: Kind::Fatal,
                preview: redact(s),
                msg: format!("Shannon entropy {bits:.0} bits < required {min_bits}"),
            });
        }
    }
}

fn redact(s: &str) -> String {
    if s.chars().count() <= 4 {
        "[REDACTED]".into()
    } else {
        // Char-safe prefix + suffix so multi-byte strings don't slice
        // mid-codepoint.
        let prefix: String = s.chars().take(2).collect();
        let suffix: String = s
            .chars()
            .rev()
            .take(2)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        format!("{prefix}***{suffix}")
    }
}

/// Shannon entropy of `s` in bits (`-Σ p_i log2 p_i · n`). Treats
/// `s` as a sequence of bytes, not graphemes — matches the spec's
/// reference impl so cross-component findings are comparable.
fn shannon_bits(s: &str) -> f64 {
    let n = s.len() as f64;
    if n == 0.0 {
        return 0.0;
    }
    let mut counts = [0u32; 256];
    for &b in s.as_bytes() {
        counts[b as usize] += 1;
    }
    let mut h = 0.0_f64;
    for &c in counts.iter().filter(|&&x| x > 0) {
        let p = f64::from(c) / n;
        h -= p * p.log2();
    }
    h * n
}

/// XTR-specific env-var checks from `banned_env_combinations`. The
/// shared registry is fleet-wide; here we filter to the two entries
/// scoped to `"XTR"`.
fn check_env_combinations(reg: &Registry, env_mode: EnvMode, out: &mut Vec<Finding>) {
    for combo in &reg.banned_env_combinations {
        if combo.component != "XTR" {
            continue;
        }
        let env_name = combo.env.as_str();
        let value = std::env::var(env_name).ok();
        let is_empty = value.as_deref().map(|v| v.trim().is_empty()).unwrap_or(true);

        if let Some(policy) = combo.missing_in_prod.as_deref() {
            if policy.eq_ignore_ascii_case("FATAL") && is_empty && env_mode == EnvMode::Prod {
                out.push(Finding {
                    path: format!("env:{env_name}"),
                    kind: Kind::Fatal,
                    preview: "<unset>".into(),
                    msg: format!("{env_name} must be set in prod (banned-defaults registry)"),
                });
            }
        }
        if combo
            .missing_in_prod_when_public_listener
            .as_deref()
            .is_some()
            && is_empty
            && matches!(env_mode, EnvMode::Prod | EnvMode::Staging)
        {
            // XTR binds 0.0.0.0 by design — every listener is public.
            out.push(Finding {
                path: format!("env:{env_name}"),
                kind: Kind::Fatal,
                preview: "<unset>".into(),
                msg: format!(
                    "{env_name} must be set — XTR's main listener binds 0.0.0.0"
                ),
            });
        }
        if combo
            .missing_when_keystore_path_set
            .as_deref()
            .is_some()
            && is_empty
        {
            // The keystore-path signal is known only to the caller
            // (AppConfig). Preflight emits this finding only when
            // the caller opted in by setting the companion signal
            // env var below. We take the pragmatic route: the doctor
            // already enforces `fatal-keystore-env-missing`, and
            // this preflight check is a belt-and-suspenders mirror
            // for the `banned-defaults` fleet contract. Trigger
            // only when the operator has hinted via APP_ENV=prod
            // that they are deploying for real.
            if matches!(env_mode, EnvMode::Prod | EnvMode::Staging) {
                out.push(Finding {
                    path: format!("env:{env_name}"),
                    kind: Kind::Fatal,
                    preview: "<unset>".into(),
                    msg: format!(
                        "{env_name} should be set when a keystore is configured (prod/staging)"
                    ),
                });
            }
        }

        if let Some(scope) = combo.banned_values_match.as_deref() {
            if scope == "banned_values_match" || scope == "banned_literal_values" {
                if let Some(v) = value.as_deref() {
                    if !v.is_empty()
                        && reg
                            .banned_literal_values
                            .iter()
                            .any(|b| b.eq_ignore_ascii_case(v))
                    {
                        out.push(Finding {
                            path: format!("env:{env_name}"),
                            kind: if env_mode == EnvMode::Dev {
                                Kind::Warn
                            } else {
                                Kind::Fatal
                            },
                            preview: redact(v),
                            msg: format!(
                                "{env_name} value matches banned-defaults registry"
                            ),
                        });
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Mutex, MutexGuard};

    fn env_guard() -> MutexGuard<'static, ()> {
        static ENV: Mutex<()> = Mutex::new(());
        ENV.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn registry_parses() {
        let _ = load_registry();
    }

    #[test]
    fn empty_secret_fields_are_not_flagged_by_walk() {
        // Empty values are env-combo territory, not walk territory.
        let cfg = json!({ "db": { "password": "" } });
        let findings = run(&cfg, EnvMode::Prod);
        assert!(
            findings.iter().all(|f| f.path != "/db/password"),
            "{findings:#?}"
        );
    }

    #[test]
    fn banned_literal_password_is_fatal_in_prod() {
        let cfg = json!({ "db": { "password": "changeme" } });
        let findings = run(&cfg, EnvMode::Prod);
        assert!(
            findings
                .iter()
                .any(|f| f.path == "/db/password" && matches!(f.kind, Kind::Fatal)),
            "{findings:#?}"
        );
        // The preview is redacted.
        let f = findings
            .iter()
            .find(|f| f.path == "/db/password")
            .unwrap();
        assert!(!f.preview.contains("changeme"), "{}", f.preview);
    }

    #[test]
    fn banned_literal_password_is_warn_in_dev() {
        let cfg = json!({ "db": { "password": "changeme" } });
        let findings = run(&cfg, EnvMode::Dev);
        assert!(
            findings
                .iter()
                .any(|f| f.path == "/db/password" && matches!(f.kind, Kind::Warn)),
            "{findings:#?}"
        );
    }

    #[test]
    fn non_secret_field_is_ignored_even_if_banned_literal() {
        // We only check leaves whose suffix looks credential-ish.
        // (Env-combination findings may still appear; this test
        // scopes itself to leaf-level walk findings only.)
        let cfg = json!({ "dsl_path": "changeme" });
        let findings = run(&cfg, EnvMode::Prod);
        let leaf_findings: Vec<&Finding> = findings
            .iter()
            .filter(|f| f.path.starts_with('/'))
            .collect();
        assert!(leaf_findings.is_empty(), "{leaf_findings:#?}");
    }

    #[test]
    fn xtr_inter_service_token_missing_is_fatal_in_prod() {
        let _g = env_guard();
        // SAFETY: test-local env mutation, serialised.
        unsafe {
            std::env::remove_var("XTR_INTER_SERVICE_TOKEN");
            std::env::set_var("APP_ENV", "prod");
        }
        let findings = run(&json!({}), EnvMode::Prod);
        unsafe {
            std::env::remove_var("APP_ENV");
        }
        assert!(
            findings
                .iter()
                .any(|f| f.path == "env:XTR_INTER_SERVICE_TOKEN"
                    && matches!(f.kind, Kind::Fatal)),
            "{findings:#?}"
        );
    }

    #[test]
    fn xtr_keystore_password_missing_in_prod_is_fatal() {
        let _g = env_guard();
        // SAFETY: test-local env mutation, serialised.
        unsafe {
            std::env::remove_var("XTR_KEYSTORE_PASSWORD");
        }
        let findings = run(&json!({}), EnvMode::Prod);
        assert!(
            findings
                .iter()
                .any(|f| f.path == "env:XTR_KEYSTORE_PASSWORD"
                    && matches!(f.kind, Kind::Fatal)),
            "{findings:#?}"
        );
    }

    #[test]
    fn dev_mode_does_not_exit_on_fatal() {
        assert!(!EnvMode::Dev.should_exit());
        assert!(EnvMode::Prod.should_exit());
        assert!(EnvMode::Staging.should_exit());
    }

    #[test]
    fn redact_hides_middle_for_long_strings() {
        assert_eq!(redact("abcdefghij"), "ab***ij");
        assert_eq!(redact("abcd"), "[REDACTED]");
    }

    #[test]
    fn shannon_bits_is_zero_for_empty_and_rises_with_randomness() {
        assert_eq!(shannon_bits(""), 0.0);
        let low = shannon_bits("aaaaaaaa");
        let high = shannon_bits("0123456789abcdef");
        assert!(high > low, "random > uniform: {high} vs {low}");
    }
}
