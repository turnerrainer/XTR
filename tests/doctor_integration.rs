//! End-to-end tests for `xtr-on-rust doctor`.
//!
//! Spawn the real binary against a tempdir-authored `xtr.yaml`
//! and assert:
//!   - stdout contains the expected finding codes
//!   - process exit code matches the spec
//!   - `--format json` produces parseable JSON
//!   - `--strict` promotes WEAK to a non-zero exit
//!
//! These tests are the doctor's own regression pins — if the
//! CLI dispatch (`main.rs::Cli::parse`) or the output format
//! ever changes, they flip red. LLMs and CI pipelines that
//! parse doctor output rely on this contract holding.

use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

/// Cargo sets CARGO_BIN_EXE_<binary_name> for integration
/// tests; use that so we don't guess at the target/ layout.
const BIN: &str = env!("CARGO_BIN_EXE_xtr-on-rust");

/// Author a `xtr.yaml` under a fresh tempdir and return the
/// dir. The dir is kept alive by the caller (TempDir dropped =
/// files gone).
fn tmp_with_config(contents: &str) -> TempDir {
    let tmp = TempDir::new().unwrap();
    std::fs::write(tmp.path().join("xtr.yaml"), contents).unwrap();
    tmp
}

/// 32-byte token that satisfies the pentest-prep 4-5 doctor gate
/// (`XTR_INTER_SERVICE_TOKEN` unset / empty = FATAL on the shipped
/// 0.0.0.0 listener). Every happy-path integration test preloads
/// this token into the child env so the exit-code assertions
/// cover the subject-under-test instead of the token gate.
const HAPPY_PATH_TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// Run `xtr-on-rust doctor` in `cwd` with the given extra args
/// and return `(exit_code, stdout, stderr)`.
///
/// Injects `XTR_INTER_SERVICE_TOKEN=<32 random bytes>` so the
/// pentest-prep 4-5 gate does not synthesise a FATAL on every
/// subprocess invocation. Tests that need to observe that gate
/// (see `pentest_prep_4_5_*`) should call `run_doctor_with_env`
/// and pass their own token value or `""`.
fn run_doctor(cwd: &Path, extra_args: &[&str]) -> (i32, String, String) {
    run_doctor_with_env(
        cwd,
        extra_args,
        &[("XTR_INTER_SERVICE_TOKEN", HAPPY_PATH_TOKEN)],
    )
}

/// Same as [`run_doctor`] but injects additional env vars into
/// the child process. The child's env starts from `env_clear()`
/// plus `PATH`, so a HTTP_PROXY set in the test runner's own env
/// doesn't bleed through and confuse the assertions.
fn run_doctor_with_env(
    cwd: &Path,
    extra_args: &[&str],
    extra_env: &[(&str, &str)],
) -> (i32, String, String) {
    let mut cmd = Command::new(BIN);
    cmd.arg("doctor").args(extra_args).current_dir(cwd);
    // Scrub proxy env from the test runner's environment so this
    // helper gives deterministic results regardless of where the
    // test suite is invoked.
    cmd.env_remove("HTTP_PROXY")
        .env_remove("HTTPS_PROXY")
        .env_remove("ALL_PROXY")
        .env_remove("http_proxy")
        .env_remove("https_proxy")
        .env_remove("all_proxy")
        // Pentest-prep 4-5: scrub the inherited token so the caller
        // controls the gate explicitly via `extra_env`.
        .env_remove("XTR_INTER_SERVICE_TOKEN");
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("doctor binary must be runnable");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

// ---------- happy-path posture ----------

#[test]
fn hardened_config_exits_zero_and_reports_no_fatal_or_weak() {
    // Every knob dialed to the recommended posture.
    //
    // Note: wsdl_watch_dir is deliberately OMITTED here. The RUNTIME
    // v1 FN4 finding surfaces `weak-writable-rootfs-wsdl-folder-drop`
    // whenever folder-drop is enabled, because folder-drop needs a
    // writable DSL dir which conflicts with the fleet-baseline
    // `read_only: true` container posture. Recommended prod flow is
    // to pre-generate DSLs on the host and mount them read-only.
    let cfg = r#"
xroad_instance: ee-test
xroad_protocol_version: "4.0"
client_data:
  member_class: GOV
  member_code: "70000000"
  subsystem_code: "myservice"
dsl_path: ./DSL
wsdl:
  allow_http_upstream: false
  upstream_host_allowlist:
    - ariregxmlv6.rik.ee
    - jvis.envir.ee
expose_soap_fault_detail: false
limits:
  max_request_bytes: 1048576
  max_response_bytes: 16777216
  request_timeout_secs: 30
"#;
    let tmp = tmp_with_config(cfg);
    // Materialise the paths named by the config so the
    // paths-exist check doesn't emit a WEAK finding just
    // because a fresh tempdir has neither.
    std::fs::create_dir_all(tmp.path().join("DSL")).unwrap();
    let (code, stdout, _stderr) = run_doctor(tmp.path(), &[]);
    assert_eq!(code, 0, "hardened config should exit 0; stdout:\n{stdout}");
    assert!(
        stdout.contains("Summary: 0 FATAL, 0 BREAK, 0 WEAK"),
        "{stdout}"
    );
}

// ---------- FATAL findings ----------

#[test]
fn placeholder_member_code_flagged_fatal_exit_1() {
    let cfg = r#"
xroad_protocol_version: "4.0"
client_data:
  member_class: GOV
  member_code: "<your-registry-code>"
  subsystem_code: "myservice"
"#;
    let tmp = tmp_with_config(cfg);
    let (code, stdout, _) = run_doctor(tmp.path(), &[]);
    assert_eq!(code, 1);
    assert!(
        stdout.contains("fatal-client-data-placeholder-member_code"),
        "{stdout}"
    );
}

#[test]
fn bad_protocol_version_exits_1_when_parsed_via_serde() {
    // xroad_protocol_version has serde-level enum validation too
    // (AppConfig::validate), which fires at load. Doctor still
    // has its own check for the same value in case load bypasses
    // validation. Confirm the load-time refusal AND the doctor's
    // stdout both surface a useful message.
    let cfg = r#"
xroad_protocol_version: "9.9"
"#;
    let tmp = tmp_with_config(cfg);
    let (code, stdout, stderr) = run_doctor(tmp.path(), &[]);
    // Two possible paths:
    //   - AppConfig::load_or_default errors out at validate() → doctor
    //     prints the error to stderr and exits non-zero via anyhow.
    //   - Load succeeds (validate is lenient in some future refactor)
    //     → doctor's own check emits fatal-config-xroad-protocol-invalid.
    // Either way exit is non-zero and the bad value shows up.
    assert_ne!(code, 0);
    let combined = format!("{stdout}\n{stderr}");
    assert!(
        combined.contains("9.9"),
        "expected '9.9' in output: {combined}"
    );
}

// ---------- WEAK findings ----------

#[test]
fn weak_findings_are_not_fatal_but_strict_flips_exit_code() {
    // allow_http + empty allowlist = two weak findings, still boots.
    let cfg = r#"
xroad_protocol_version: "4.0"
client_data:
  member_class: GOV
  member_code: "70000000"
  subsystem_code: "myservice"
wsdl_watch_dir: ./wsdl
wsdl:
  allow_http_upstream: true
  upstream_host_allowlist: []
expose_soap_fault_detail: true
"#;
    let tmp = tmp_with_config(cfg);
    // Create the wsdl_watch_dir so its own weak-paths-missing
    // finding doesn't skew the count.
    std::fs::create_dir_all(tmp.path().join("wsdl")).unwrap();

    let (code, stdout, _) = run_doctor(tmp.path(), &[]);
    assert_eq!(code, 0, "weak findings alone must not exit 1");
    for want in [
        "weak-wsdl-allow-http",
        "weak-wsdl-allowlist-empty",
        "weak-error-expose-soap-fault-detail",
    ] {
        assert!(stdout.contains(want), "missing {want} in:\n{stdout}");
    }

    // --strict promotes to exit 1.
    let (code_strict, _, _) = run_doctor(tmp.path(), &["--strict"]);
    assert_eq!(
        code_strict, 1,
        "--strict must exit 1 when WEAK findings exist"
    );
}

// ---------- JSON output ----------

#[test]
fn json_format_is_parseable_and_has_expected_shape() {
    let cfg = r#"
xroad_protocol_version: "4.0"
client_data:
  member_code: "<placeholder>"
"#;
    let tmp = tmp_with_config(cfg);
    let (_, stdout, _) = run_doctor(tmp.path(), &["--format", "json"]);
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout).expect("--format json must produce parseable JSON");
    let arr = parsed.as_array().expect("top-level must be array");
    assert!(!arr.is_empty());
    // First finding must have the doctor's contract fields.
    let first = &arr[0];
    for field in [
        "severity",
        "code",
        "field",
        "headline",
        "rationale",
        "recovery",
    ] {
        assert!(
            first.get(field).is_some(),
            "JSON finding missing field '{field}': {first}"
        );
    }
    // At least one FATAL for the placeholder.
    assert!(
        arr.iter().any(|f| f["severity"] == "FATAL"),
        "expected at least one FATAL: {parsed}"
    );
}

#[test]
fn json_equals_flag_is_accepted() {
    // Both `--format json` and `--format=json` must work.
    let cfg = r#"xroad_protocol_version: "4.0""#;
    let tmp = tmp_with_config(cfg);
    let (_, stdout, _) = run_doctor(tmp.path(), &["--format=json"]);
    let _: serde_json::Value = serde_json::from_str(&stdout).expect("must be JSON");
}

// ---------- exit-code contract ----------

#[test]
fn exit_code_matches_documented_contract() {
    // The MIGRATION.md doctor recipe promises a specific
    // (exit code, severity) mapping. This test locks it in.
    // 1. All-clean config → 0
    let clean = r#"
xroad_protocol_version: "4.0"
client_data:
  member_class: GOV
  member_code: "70000000"
  subsystem_code: "myservice"
wsdl:
  upstream_host_allowlist: [ariregxmlv6.rik.ee]
"#;
    let tmp1 = tmp_with_config(clean);
    assert_eq!(run_doctor(tmp1.path(), &[]).0, 0);

    // 2. Only WEAK → 0 default, 1 under --strict.
    let weak = r#"
xroad_protocol_version: "4.0"
client_data:
  member_class: GOV
  member_code: "70000000"
  subsystem_code: "myservice"
expose_soap_fault_detail: true
"#;
    let tmp2 = tmp_with_config(weak);
    assert_eq!(run_doctor(tmp2.path(), &[]).0, 0);
    assert_eq!(run_doctor(tmp2.path(), &["--strict"]).0, 1);

    // 3. FATAL → 1 always.
    let fatal = r#"
xroad_protocol_version: "4.0"
client_data:
  member_code: "<placeholder>"
"#;
    let tmp3 = tmp_with_config(fatal);
    assert_eq!(run_doctor(tmp3.path(), &[]).0, 1);
    assert_eq!(run_doctor(tmp3.path(), &["--strict"]).0, 1);
}

// ---------- audit follow-up #44 — proxy env surface ----------

#[test]
fn info_proxy_env_ignored_fires_when_http_proxy_is_set() {
    // Minimal config — we just need the doctor to run its full
    // ruleset. `HTTP_PROXY` is set in the child's env only.
    let cfg = r#"xroad_protocol_version: "4.0""#;
    let tmp = tmp_with_config(cfg);
    let (_, stdout, _) = run_doctor_with_env(
        tmp.path(),
        &["--format", "json"],
        &[("HTTP_PROXY", "http://proxy.example:3128")],
    );
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout).expect("--format json must parse");
    let arr = parsed.as_array().expect("top-level must be array");
    let codes: Vec<&str> = arr.iter().filter_map(|f| f["code"].as_str()).collect();
    assert!(
        codes.contains(&"info-proxy-env-ignored"),
        "expected info-proxy-env-ignored in: {codes:?}"
    );
    // The field names the variable so the operator sees which one.
    let finding = arr
        .iter()
        .find(|f| f["code"] == "info-proxy-env-ignored")
        .unwrap();
    assert!(
        finding["field"]
            .as_str()
            .unwrap_or_default()
            .contains("HTTP_PROXY"),
        "field should name the detected env var, got: {}",
        finding["field"]
    );
    // INFO severity only — must never flip --strict to exit 1.
    assert_eq!(finding["severity"], "INFO");
}

#[test]
fn info_proxy_env_ignored_is_silent_without_proxy_env() {
    let cfg = r#"xroad_protocol_version: "4.0""#;
    let tmp = tmp_with_config(cfg);
    // run_doctor() scrubs any inherited proxy env.
    let (_, stdout, _) = run_doctor(tmp.path(), &["--format", "json"]);
    assert!(
        !stdout.contains("info-proxy-env-ignored"),
        "rule must not fire without proxy env: {stdout}"
    );
}

#[test]
fn info_proxy_env_ignored_does_not_flip_strict_exit_code() {
    let cfg = r#"
xroad_protocol_version: "4.0"
client_data:
  member_class: GOV
  member_code: "70000000"
  subsystem_code: "myservice"
wsdl:
  upstream_host_allowlist: [ariregxmlv6.rik.ee]
"#;
    let tmp = tmp_with_config(cfg);
    // `weak-paths-dsl-missing` fires on `./DSL` absent; make it so
    // that no unrelated WEAK pollutes the exit-code assertion.
    std::fs::create_dir_all(tmp.path().join("DSL")).unwrap();
    let (code, stdout, stderr) = run_doctor_with_env(
        tmp.path(),
        &["--strict"],
        &[
            ("HTTPS_PROXY", "http://proxy.example:3128"),
            // Pentest-prep 4-5 — satisfy the token gate so the
            // subject-under-test (INFO proxy finding) is what
            // drives the exit code.
            ("XTR_INTER_SERVICE_TOKEN", HAPPY_PATH_TOKEN),
        ],
    );
    // All-clean + one INFO finding → still exit 0 under --strict.
    assert_eq!(code, 0, "stdout:\n{stdout}\n---stderr---\n{stderr}");
}

// ---------- XSD validation of raw-XML lanes ----------

fn xml_lane_with(validate: &str) -> TempDir {
    let cfg = "xroad_protocol_version: \"4.0\"\nwsdl_watch_dir: ./wsdl\n";
    let tmp = tmp_with_config(cfg);
    let lane = tmp.path().join("wsdl/erru");
    std::fs::create_dir_all(&lane).unwrap();
    std::fs::write(
        lane.join("m.xml.yaml"),
        format!(
            "schemas: [M.xsd]\nmessages: {{Msg: {{}}}}\ninbound: {{backend: 'http://b'}}\n{validate}"
        ),
    )
    .unwrap();
    tmp
}

#[test]
fn doctor_warns_when_a_raw_xml_lane_does_not_enforce_xsd_validation() {
    // Default is now `off` (#47 review): a sidecar without a
    // `validate:` key is served but not validating, which is
    // exactly the posture the WEAK rule is meant to surface.
    for validate in [
        "",
        "validate: {inbound: report}\n",
        "validate: {inbound: off}\n",
    ] {
        let tmp = xml_lane_with(validate);
        let (code, stdout, _) = run_doctor(tmp.path(), &[]);
        assert_eq!(code, 0, "{stdout}");
        assert!(
            stdout.contains("weak-xml-lane-validation-not-enforced"),
            "{validate}: {stdout}"
        );
        assert!(stdout.contains("erru/m"), "names the lane: {stdout}");
    }
}

#[test]
fn doctor_is_quiet_about_validation_when_the_lane_enforces_it() {
    for validate in [
        "validate: {inbound: enforce}\n",
        // Explicit `outbound: off` on an inbound-only lane: only
        // the inbound direction is served, so there's nothing to
        // warn about.
        "validate: {inbound: enforce, outbound: off}\n",
    ] {
        let tmp = xml_lane_with(validate);
        let (_, stdout, _) = run_doctor(tmp.path(), &[]);
        assert!(
            !stdout.contains("weak-xml-lane-validation-not-enforced"),
            "{validate}: {stdout}"
        );
    }
}

#[test]
fn doctor_gives_info_not_weak_for_an_annotate_lane() {
    let tmp = xml_lane_with("validate: {inbound: annotate}\n");
    let (code, stdout, _) = run_doctor(tmp.path(), &[]);
    assert_eq!(code, 0, "{stdout}");
    assert!(stdout.contains("info-xml-lane-annotate"), "{stdout}");
    assert!(stdout.contains("erru/m"), "names the lane: {stdout}");
    assert!(
        stdout.contains("restrict the inbound port to the peer"),
        "{stdout}"
    );
    assert!(
        !stdout.contains("weak-xml-lane-validation-not-enforced"),
        "{stdout}"
    );
}

fn run_doctor_env(cwd: &Path, env: &[(&str, &str)]) -> (i32, String, String) {
    let mut cmd = Command::new(BIN);
    cmd.arg("doctor").current_dir(cwd);
    // Pentest-prep 4-5: preload the inter-service token so the
    // doctor's new FATAL on a public listener + unset token does
    // not dominate the exit-code assertions in these tests.
    cmd.env("XTR_INTER_SERVICE_TOKEN", HAPPY_PATH_TOKEN);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("doctor binary must be runnable");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn doctor_warns_about_a_short_backend_header_value_and_never_prints_the_value() {
    let lane = "validate: {inbound: enforce}\n";
    let with_header = |tmp: &TempDir| {
        let f = tmp.path().join("wsdl/erru/m.xml.yaml");
        let t = std::fs::read_to_string(&f).unwrap();
        std::fs::write(
            &f,
            t.replace(
                "inbound: {backend: 'http://b'}",
                "inbound: {backend: 'http://b', backend_headers_env: {x-backend-token: XTR_BACKEND_HEADER_DOC}}",
            ),
        )
        .unwrap();
    };
    // Short value: WEAK, names the variable, hides the value.
    let tmp = xml_lane_with(lane);
    with_header(&tmp);
    let (code, stdout, _) = run_doctor_env(
        tmp.path(),
        &[("XTR_BACKEND_HEADER_DOC", "shortSECRETvalue")],
    );
    assert_eq!(code, 0, "{stdout}");
    assert!(
        stdout.contains("weak-xml-lane-backend-header-short"),
        "{stdout}"
    );
    assert!(stdout.contains("XTR_BACKEND_HEADER_DOC"), "{stdout}");
    assert!(!stdout.contains("shortSECRETvalue"), "{stdout}");
    // Long value: quiet, and the value is still hidden.
    let tmp = xml_lane_with(lane);
    with_header(&tmp);
    let long = "LONGSECRET0123456789abcdef0123456789abcdef";
    let (_, stdout, _) = run_doctor_env(tmp.path(), &[("XTR_BACKEND_HEADER_DOC", long)]);
    assert!(
        !stdout.contains("weak-xml-lane-backend-header-short"),
        "{stdout}"
    );
    assert!(!stdout.contains("LONGSECRET"), "{stdout}");
}
