# Changelog

All notable changes to XTR-on-Rust will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed

- `cargo update -p serde`: serde, serde_core, serde_derive 1.0.229 → 1.0.230.
  1.0.229 was yanked, which made the daily scheduled `security` workflow
  (`cargo audit --deny warnings`) fail since 2026-12-09. Added
  `tests/lockfile_serde_not_yanked.rs` as an offline regression guard.

### Added

- `preflight/banned-defaults.json` + `src/preflight/` module:
  startup guard that refuses to boot in `APP_ENV=prod` or `staging`
  when the resolved config contains a banned-default credential
  (`changeme`, `password`, `demo`, etc.), when a credential leaf's
  Shannon entropy is below the per-suffix minimum, or when a fleet
  env-var (`XTR_INTER_SERVICE_TOKEN`, `XTR_KEYSTORE_PASSWORD`) is
  missing. Vendored via `include_str!` so the gate is deterministic
  + self-contained. Exits with code 78 (`EX_CONFIG`) on fatal; logs
  and continues in `APP_ENV=dev`. (Pentest-prep Tier-1 preflight
  wire-up; fleet SPEC at
  `h2ck.me/projects/_pentest-prep/startup-guard/SPEC.md`.)

### Changed

- `examples/soap-lanes/xtr.yaml`: replace `subsystem_code: demo` with
  the placeholder `<SET-ME-example-only>` and prepend a prominent
  "EXAMPLE ONLY — not for production use." header. The doctor's
  existing `fatal-client-data-placeholder-subsystem_code` rule now
  triggers on an un-edited copy of the example, failing boot before
  it can reach a real network. (Pentest-prep Tier-1 1-2.)

### Security

- Regression tests: SOAP fault with an embedded Oracle SQL error
  (`ORA-00942: table or view does not exist` + CRLF/ANSI poisoning)
  does not leak upstream SQL text into the default REST response,
  and the control-char sanitiser scrubs log-injection payloads from
  the `string` field. Pins the current posture ahead of the pentest.
  (Pentest-prep Tier-1 2-7.)
- `doctor`: FATAL when `security_server` is configured and any identity
  field (`client_data.member_class`, `client_data.member_code`,
  `client_data.subsystem_code`, `xroad_instance`) is empty. Previously
  only an all-empty `client_data` produced a WEAK; a half-configured
  security-server deployment would boot and fire empty-tagged X-Road
  envelopes rejected at the Security Server. (Pentest-prep Tier-1 1-1.)
  Finding codes: `fatal-security-server-identity-empty-{slug}`.
- `doctor`: FATAL when `XTR_INTER_SERVICE_TOKEN` is unset or empty.
  XTR binds its main listener on `0.0.0.0` by design, so an unset
  bearer gate exposes `/:group/:service` to anything able to route
  to the host. Previously INFO only. (Pentest-prep Tier-1 4-5.)
  Finding code: `fatal-inter-service-token-missing` (replaces
  `info-inter-service-token-off`).

## [0.6.1-rc] - 2026-11-22

Patch release. Dependency security fix only, no source change.

### Security

- `url` 2.5.8 → 2.5.9 (and `form_urlencoded` 1.2.2 → 1.2.3) for
  RUSTSEC-2026-0592: stack overflow in `Url::origin()` on nested
  `blob:` URLs (PR #54).

## [0.6.0-rc] - 2026-11-16

Sixth minor release. Opens XTR beyond X-Road to adjacent
government integration lanes (ERRU MOVEHUB first, eDelivery
next). Two security fixes land alongside the feature arc.

**Headline features (all opt-in — nothing changes without a
sidecar):**

- Raw-XML lanes (`.xml.yaml` sidecar next to XSD files, no WSDL,
  no SOAP envelope) for peers that exchange bare XML over HTTPS
  (e.g. the EU ERRU MOVEHUB). Both directions, loop guard,
  per-message timeout, optional own client certificate.
- XSD validation for raw-XML lanes in pure Rust (declared XSD 1.0
  subset covering ERRU 3.5). Four modes: `off` (default) /
  `report` / `enforce` / `annotate`. Opt-in per deployment —
  rollout is `off → report → enforce` after the Xerces oracle
  differential test shows zero differences on the operator's
  own XSD corpus.
- Xerces oracle (`xsd-oracle` GitHub workflow) — manual-run
  differential test against Apache Xerces for operators who want
  to turn on `enforce` or `annotate`.

**Security fixes:**

- `.no_proxy()` on every reqwest client (`HTTP_PROXY` /
  `HTTPS_PROXY` / `ALL_PROXY` env vars can no longer divert
  outbound mTLS — closes #44).
- Symlink-safe WSDL + sidecar discovery walker (50 000-entry cap,
  out-of-root symlink rejection — closes #43).

### Security
- **Every reqwest client now calls `.no_proxy()`** (closes #44).
  reqwest's default was to honour `HTTP_PROXY` / `HTTPS_PROXY` /
  `ALL_PROXY` from the process env on every `Client::build()`, so a
  proxy env var set by a parent shell, systemd unit, Docker compose
  context, or Kubernetes ConfigMap could silently redirect XTR's
  outbound — including the mTLS call to the X-Road Security Server
  that carries the operator's identity — through an attacker-
  controlled host. All four current ClientBuilder sites are patched
  uniformly: `src/executor/plain.rs` (plain-HTTPS SOAP executor),
  `src/executor/mod.rs::build_mtls_client` (shared by the SOAP
  Security Server and REST passthrough lanes), `src/inbound/outbound.rs`
  (SOAP-lane `/soap-out/` without SS identity), and
  `src/inbound/handler.rs` (SOAP-lane backend client). The gap was
  pre-existing, not introduced by any audit; the two prior audits
  (v1 M2 gzip-vs-cap, v2 FN-LOG-* and FN2-5) did not cover the
  proxy env surface. Regression tests in
  `tests/no_proxy_env_ignored.rs`: a behavioural test that spins up
  a local axum mock, sets `HTTP_PROXY=http://127.0.0.1:1` before
  `PlainExecutor::new`, asserts the executor reaches the mock in
  under 2s (would ECONNREFUSE on the dead proxy if the env were
  honoured); plus a static grep pin that asserts every ClientBuilder
  site in `src/` still calls `.no_proxy()` so a future refactor can't
  silently re-open the surface.
- **New doctor rule `info-proxy-env-ignored`** — fires when any of
  `HTTP_PROXY` / `HTTPS_PROXY` / `ALL_PROXY` (either case) is set at
  boot. INFO (not WEAK) because the env alone is not a defect — XTR
  already ignores it; the finding short-circuits the "why doesn't my
  proxy work?" operator question before it becomes a ticket.
  `--strict` is unaffected. The `field:` surface names the detected
  variable(s). Three new tests in `tests/doctor_integration.rs`
  cover fires-when-set, silent-when-absent, and no-flip-under-strict.
- **`SECURITY.md`** gains an "Operator recipe — proxy env vars are
  ignored by design" section with the threat model and the note
  that a legitimate proxy need will go through an explicit config
  field, never process-level env.
- **`book/src/configuration.md`** env var table and
  **`book/src/doctor.md`** rule catalogue updated.
- **Symlink-safe WSDL / sidecar discovery walk** (closes #43).
  The two pre-existing walks in `src/inbound/mod.rs::sidecar_files`
  and `src/doctor.rs::count_dsl_generating_wsdls` used
  `std::fs::read_dir` without guarding against symlink cycles or
  out-of-root escapes. A single `loop -> .` under a group directory
  yielded ~33 phantom lanes before the OS broke the walk with
  `ELOOP`; two cycles stalled boot at ~2^32 paths. A symlink to the
  filesystem root (or any operator-sensitive dir outside the WSDL
  mount) was happily followed. Low real-world blast radius —
  `/wsdl` ships inside the image for most deployments — but a
  hostile WSDL mount could stall boot or trick the schema loader
  into reading files it shouldn't touch. Fixed via a new
  `src/fswalk.rs` module with four guarantees:
  1. Directories tracked by canonical path — a cycle adds nothing.
  2. A symlink (dir or file) is followed only when its target is
     inside the root. `x -> /`, `x -> ../../etc` are ignored.
  3. The walk fails after `MAX_ENTRIES = 50 000` directories +
     files — fail-closed so lanes are never silently dropped.
  4. Dotfile directories (`..data`, `..<ts>`) are skipped, so
     Kubernetes ConfigMap mounts don't double-count.
  Both callers now propagate the walk error: `check_all` surfaces
  it as a fatal `Problem` keyed on the root path (boot refuses);
  the doctor emits a new `fatal-wsdl-watch-dir-walk-cap` finding
  with the mount name and the operator remedy (`find -type l`).
  Regression coverage: 9 inline unit tests in `fswalk.rs` (one
  cycle, many cycles, two-dir cycles, out-of-root escape, file
  symlink leaks, root-symlink, entry cap, symlinked files that are
  legitimate, Kubernetes ConfigMap layout) + 3 seam tests in
  `tests/discovery_symlink_cycle.rs` that drive `inbound::check_all`
  end-to-end with a symlink cycle and an out-of-root escape.

### Attribution
- The symlink-safe walker design is ported verbatim from @sviljus's
  PR #41 (raw-XML lanes arc), stripped of its feature-level changes
  and split into this standalone PR so the security fix is not
  blocked on the raw-XML lane review. All credit for the walker
  design and its test set to @sviljus.

### Added
- Raw-XML lanes: `validate.inbound: annotate`. XTR always calls the backend and adds `schemaValid` and `violations`. Input that XTR cannot read as a message (not UTF-8, bad prolog, DOCTYPE, unknown root) goes to `<backend>/_invalid`. Invalid input is sent as `rawBase64` only. `xtr doctor` reports an `annotate` lane as INFO.
- Raw-XML lanes: `inbound.backend_headers_env` adds headers (value from an environment variable named `XTR_BACKEND_HEADER_*`) to the calls to `inbound.backend`. The headers do not go to `forward` targets, to messages with their own `backend`, or to peers. `xtr doctor` warns about a value shorter than 32 bytes.
- XSD validation of raw-XML lanes, in Rust, for inbound messages and outbound requests. The sidecar
  key `validate:` sets `off`, `report`, `enforce` or `annotate` per direction. **A missing key
  means `off`** — validation is opt-in per deployment, because the differential test against Apache
  Xerces (see below) runs against the operator's own XSD corpus in a manual workflow. "Zero
  differences" is a per-deployment claim rather than a repo-level invariant, so an XTR upgrade does
  not silently flip an existing lane into `enforce` against a validator that has not been
  Xerces-gated on the operator's schemas. Rollout path is **off → report → enforce** (or
  `annotate`), per direction, with the Xerces workflow run against the operator's own
  schemas and samples before the final flip. An invalid message under `enforce` gets HTTP 422
  `schema_invalid` (the answer lists the element path, the rule code and the line, never a value),
  and XTR does not call the backend, forward the message or send the request. An XSD construct
  outside the supported subset stops the boot with the file and the line, but only when some lane
  direction has `validate` on (`report`, `enforce` or `annotate`); a lane that stays at the `off`
  default is unaffected. `xtr doctor` reports a served direction with `off` or `report` as WEAK —
  the WEAK on `off` is the "validator available, not in use" signal for the operator. Boot logs the
  validation mode of each lane. The warn log of violations is rate capped per lane (10 entries per
  minute, with a `suppressed` count).
- Raw-XML inbound refuses an XML declaration whose `encoding` is not UTF-8 or utf8
  (HTTP 400 `unsupported_encoding`), also before `forward`, and a prolog that is not well-formed
  (`malformed_xml`). The checks are in the parser (`dom::parse_message`). Docs: the `sha256`
  digest is for integrity and audit, not for duplicate detection.
- **Raw-XML lanes** (`<name>.xml.yaml` sidecar next to XSD files, no WSDL,
  no SOAP envelope) for peers that exchange bare XML over HTTP(S), e.g.
  the EU ERRU MOVEHUB. Inbound `POST /xml-in/<group>/<name>` (optional
  `inbound.path` alias): raw XML → XSD-guided JSON → backend, handing
  the backend the received bytes (`rawXml`) and their SHA-256; the
  backend's status decides the peer's answer. Outbound
  `POST /xml-out/<group>/<name>/<message>` (token-gated): JSON → raw XML
  → peer, with per-message timeout, optional own client certificate and
  the upstream status returned as data. `messages.X.forward` relays
  received bytes unchanged to another receiver for staged migrations.
  Reuses the SOAP lanes' codec and SSRF guard; stateless by design. No
  XSD validation. Backend 4xx codes reach the peer only when listed in
  `inbound.relay_statuses` (default 400/409/422), `messages.X.direction`
  (`in`/`out`/`both`) scopes a message to one side. A `forward` loop
  guard (`x-xtr-forwarded` request header) makes XTR answer 508
  `loop_detected` when a message that arrives with this header must be
  forwarded again. A forwarded message that goes to a backend is
  accepted. `/xml-in` and `/xml-out` are reserved paths, also without a
  trailing path. The alias clash check with DSL endpoints runs only on a
  shared listener. See `book/src/xml-lanes.md`.

## [0.5.1-rc] - 2026-10-22

Patch release — one upstream-parsing bug fix contributed by
@sviljus (PR #37). Unblocks e-Toimik SOAP responses in LJVIS that
contain `&quot;`, `&amp;`, `&lt;`, `&gt;`, or `&apos;`.

### Fixed
- **Predefined XML entities decoded in upstream SOAP responses and
  faults.** `quick-xml 0.41` emits `Event::GeneralRef` for the five
  XML-predefined entities too, not only for custom ones. The existing
  `GeneralRef` handler only decoded numeric character references, so
  valid upstream SOAP containing `&quot;` was rejected with
  `upstream_xml_parse_error`. The handler now resolves the five
  predefined entities in both `translate_soap` and
  `try_extract_soap_fault`; custom entities (anything requiring a
  DTD) are still rejected explicitly as an XXE guard, and the
  `audit_c2_billion_laughs_rejected_no_expansion` regression pin
  remains green. Event-level `trim_text` turned off so inner spaces
  around entity references survive — single `.trim()` still runs on
  the full leaf text at the `End` event. Covered by 3 new tests
  (all five predefined entities round-trip, escaped `&amp;quot;`
  decodes exactly once, SOAP fault preserves spaces around
  entities through both parsing entry points). Fixes real-world
  blockage of e-Toimik SOAP responses in LJVIS.

Full test suite: **324 passed** (was 321 on `0.5.0-rc`).

### Attribution
- PR #37 contributed by @sviljus. Maintainer-side hardening added a
  `[Unreleased]` reference link in CHANGELOG.md (unblocks
  mdbook-linkcheck) and merged in #38's `rustls-webpki 0.103.16`
  lockfile bump (RUSTSEC-2026-0382, Certificate verification may
  accept distrusted intermediates) so CI goes green on the branch.

### Security
- **`rustls-webpki` bumped 0.103.15 → 0.103.16** (PR #38). Closes
  RUSTSEC-2026-0382: affected versions may accept certificate paths
  containing distrusted emSign intermediate public keys when
  configured trust anchors allow such paths. Private keys for the
  affected intermediates are now well-known. Semver-compatible
  `Cargo.lock`-only bump.

## [0.5.0-rc] - 2026-10-05

Fifth minor release. Adds schema-aware SOAP lanes — a `.soap.yaml`
sidecar next to a WSDL turns XTR into a SOAP 1.1 provider
(`/soap-in/`) and/or a schema-aware JSON → SOAP client
(`/soap-out/`), sharing one WSDL contract model and one XML ⇄ JSON
codec. Opt-in and additive: without a sidecar, nothing changes
except a `# source: <wsdl>` provenance line in generated DSLs.
Test count: **321** (was 262 at `0.4.3-rc`; +59 across the inbound
module, outbound-mTLS seam, and X-Road provider end-to-end).

### Added
- **Schema-aware SOAP lanes — XTR in both directions from one WSDL.**
  A `<name>.soap.yaml` sidecar next to a WSDL enables an **inbound**
  SOAP 1.1 provider endpoint (`POST /soap-in/<group>/<name>`: SOAP →
  JSON backend → SOAP, `?wsdl`, local XSDs) and/or a schema-aware
  **outbound** client (`POST /soap-out/<group>/<name>/<operation>`:
  JSON → SOAP → JSON, own PKCS#12 client certificate or the Security
  Server identity, optional X-Road header). Shared XML ⇄ JSON codec
  understands attributes (`@name`), repeated elements, `xs:choice`,
  `extension`, per-element namespaces. Inbound passes the X-Road SOAP
  header to the backend as `X-Road-Client` / `X-Road-Service` /
  `X-Road-Id` / `X-Road-UserId`; `request_pointer` / `response_pointer`
  / `response_wrap` adapt X-Road v4 `<request>`/`<response>` shapes to
  existing REST/JSON flows. Backend 5xx messages stay out of SOAP
  faults unless `expose_soap_fault_detail`; XML-forbidden characters
  from the backend become U+FFFD; `@xml*` attribute keys are dropped.
  New config: `inbound.wsdl_dir`,
  `inbound.public_base_url`, `inbound.port` (separate peer-facing
  listener). Opt-in; nothing changes without a `.soap.yaml`. See
  `book/src/soap-lanes.md`.
- **Loud failure for SOAP-lane configuration.** A WSDL with a
  `.soap.yaml` is validated strictly at boot (sidecar schema, backend
  URLs, JSON Pointers, WSDL usability, outbound target / keystore /
  password env / CA file, Security Server target without
  `xroad_service` or with sidecar `keystore_path` / `trust_ca_path`
  that route would ignore, endpoint-name and XSD-URL collisions, missing
  or unparsable local includes, unresolved types used by operations):
  any problem stops boot with the full list. `dsl: false` retires DSLs
  previously generated from that WSDL, identified by a new
  `# source: <wsdl>` header line in generated DSLs; two WSDLs of a group
  generating the same DSL file now log a WARN (later one still wins). WSDLs
  without a sidecar keep the lenient folder-drop behaviour. The same
  static check backs five new doctor rules:
  `fatal-soap-sidecar-invalid`, `fatal-soap-outbound-invalid`,
  `fatal-soap-lanes-shared-listener-no-token` (inbound lane on the main
  listener next to `/soap-out/` lanes or DSL endpoints without a token —
  boot is also refused), `weak-soap-inbound-shared-listener`,
  `weak-soap-inbound-op-without-backend`. The doctor never opens a
  keystore.
- `examples/soap-lanes/` — runnable demo (synthetic X-Road v4
  `PersonCheck` contract, stand-in REST backend) behind every
  sample in `book/src/soap-lanes.md`. Dockerfile `EXPOSE 8081` and
  commented `inbound.port` examples in `docker-compose.yml` / `xtr.yaml`.

### Not included
- XSD validation of SOAP payloads; `/soap-*` routes in `GET /api`;
  peer-specific message profiles on top of SOAP (async callbacks,
  business-level correlation).

## [0.4.3-rc] - 2026-09-18

Closes the four "genuinely open" residuals from
[h2ck.me NEXT-TASKS v1](https://github.com/h2ckme/XTR/blob/main/v1/NEXT-TASKS.md)
that survived the audit-v2 landing: T-8 (public-launch bearer
gate), T-13 (docs polish on `unsafe` blocks), T-19 (slow-body
regression pin), T-20 (graceful shutdown). Every open item on
the backlog is now closed; the remaining backlog items are all
verified as previously closed by audit-v2 or by earlier
releases.

### Added
- **`XTR_INTER_SERVICE_TOKEN` — bearer-token gate on
  `/:group/:service`.** New env var; when set at boot, every
  request to the SOAP/REST route MUST carry
  `Authorization: Bearer <TOKEN>` or receive HTTP **401**
  `{"error": "unauthorized", ...}`. `/health` and `/api` are
  unconditionally exempt. Constant-time equality via
  `subtle::ConstantTimeEq`; length mismatch bails early
  (leakable regardless). Default off — backward-compatible with
  0.4.x behind Ruuter (the intended auth boundary in Buerostack
  deployments). Recommended for standalone / hostile-network
  posture. Three new doctor rules surface the posture:
  `info-inter-service-token-active` (≥ 32 bytes),
  `weak-inter-service-token-short` (< 32 bytes),
  `info-inter-service-token-off` (env unset — cross-references
  `info-no-caller-auth`). Doctor NEVER reads the token value into
  a finding, only its length, so `--format json` output is safe
  to ship to CI logs. Operator recipe added to `SECURITY.md`
  under "Operator recipe — bearer-gate `/:group/:service` on
  standalone deployments." Env var documented in
  `book/src/configuration.md`. Covered by 12 tests: 5 unit
  (constant-time equality edge cases, env loader empty/whitespace
  handling) + 7 integration (gate off, missing bearer, wrong
  bearer, correct bearer, `/health` exempt, `/api` exempt, bare
  token without `Bearer ` prefix rejected). Closes #29 (h2ck.me
  T-8) — public-launch prereq per h2ck.me.
- **Graceful shutdown on SIGTERM / SIGINT.** `main::serve_inner` now
  wires `axum::serve(...).with_graceful_shutdown(shutdown_signal())`.
  On SIGTERM (Kubernetes rolling deploy, `docker stop`, systemd
  `ExecStop`) or SIGINT (Ctrl-C on interactive runs), axum stops
  accepting new connections and awaits every in-flight future before
  exiting. Emits an INFO tracing line when either signal fires so
  the drain window is visible in SIEM / operator logs. The handler-
  level `TimeoutLayer` (`request_timeout_secs + 5`) bounds the drain
  ceiling; Kubernetes' default `terminationGracePeriodSeconds` (30s)
  comfortably covers it. Regression pin
  `shutdown_signal_resolves_on_sigterm` raises a real SIGTERM to
  the current process and asserts `shutdown_signal()` resolves
  within 2s. Closes #28 (h2ck.me T-20).

### Security
- **Regression test — slow-body attack must be cut off by the handler
  `TimeoutLayer`.** New `tests/slow_body_timeout_regression.rs` boots
  XTR with `request_timeout_secs = 1` (handler_timeout = 6s), sends
  an HTTP request advertising `Content-Length: 1000` but delivering
  only 5 body bytes over a raw TCP connection, and asserts the
  response is HTTP 504 GATEWAY_TIMEOUT within the safety window. The
  behavior itself was already correct — the fleet-stronghold §6.2
  layer wired in `router::build` bounds every route's total handler
  time. This test guards against a future refactor silently dropping
  or reordering the layer. Closes #27 (h2ck.me T-19).
- **SAFETY comments on 2 remaining `unsafe` env-mutation blocks in
  `src/doctor.rs`** (test-only; the third block already carried one).
  Rust 2024 made `std::env::{set_var, remove_var}` `unsafe` because
  env mutation is not thread-safe with concurrent readers. All three
  XTR blocks are `#[test]`-scoped and touch a test-only env-var name
  unique to a single test — no cross-test contention. Documenting the
  invariant inline so a pentest reviewer greps for `unsafe`, reads the
  comment, and moves on. Closes #26 (h2ck.me T-13).

## [0.4.2-rc] - 2026-09-17

### Added
- **End-to-end `SOAPAction` support for `service:`-routed (plain HTTPS) SOAP DSLs.**
  SOAP 1.1 ([§6.1.1](https://www.w3.org/TR/2000/NOTE-SOAP-20000508/#_Toc478383528))
  requires a `SOAPAction` HTTP header on every request, carrying the quoted
  `soapAction` value that the WSDL binding declares for the operation; strict
  servers reject calls that omit it, and some use it for operation dispatch.
  XTR never sent the header, so `service:`-routed DSLs could not talk to such
  a provider. Three coordinated changes land the fix without any operator
  action on WSDL-generated DSLs:
  - **Executor** — new optional `soap_action:` field on SOAP DSLs. When set,
    `PlainExecutor` sends the value quoted (`SOAPAction: "DoStuff_Request"`);
    when absent, no header is sent (byte-identical to prior behaviour). The
    Security Server executor ignores the field — X-Road dispatches on its
    own headers. (Contributed by @Aljoxa88 / @AlexeyFilippov88 in PR #25.)
  - **WSDL parser** — walks the first `<wsdl:binding>` in the document and
    records the `<soap:operation soapAction="…"/>` value per op. Multi-binding
    WSDLs: first binding wins, matching the parser's existing "first port"
    heuristic. Empty-string `soapAction` (spec-legal per §6.1.1: "intent
    provided by other means") is preserved distinctly from absence.
  - **DSL generator** — emits `soap_action:` into the generated DSL when the
    binding declared a non-empty value and the DSL routes plain-HTTPS
    (`service:` present). Skipped on Security-Server-routed DSLs and on
    empty-string values (adds nothing on the wire). Result: WSDL folder-drop
    users get correct SOAP 1.1 behaviour on every generated endpoint with no
    hand-edit.
  - **DSL-load validation** — `soap_action:` values containing CR/LF/NUL or a
    bare `"` are rejected at DSL deserialise time (would either crash
    `reqwest`'s header codec or collide with the §6.1.1 quoting). Boot fails
    loud with a clear error, not the first live request.
  - **Doctor rule `info-soap-action-missing`** — INFO-severity finding per
    plain-HTTPS SOAP DSL where `soap_action:` is absent or empty. Not
    WEAK/FATAL because tolerant upstreams exist; INFO surfaces the coverage
    gap so operators can spot which endpoints will fail against a strict
    server. Never contributes to `--strict` exit code.
  - **Docs** — `book/src/getting-started.md`, `book/src/doctor.md`,
    `MIGRATION.md` doctor rule catalogue.
  - **Tests** — 23 new tests over the 0.4.1-rc baseline: parser (5),
    generator (5), DSL validator (4), doctor (4), pipeline (1), executor
    integration (3, incl. empty-string), plus the 2 executor pins from the
    contributor's base commit (`soap_action_header_sent_when_declared`,
    `soap_action_header_absent_when_not_declared` — the latter guards
    backward-compatibility: every existing DSL file is unaffected).
    Total test count: 248 (was 225).
- **Attribution.** The executor plumbing this release builds on was
  contributed in PR #25 by @Aljoxa88 / @AlexeyFilippov88. The
  maintainer-side widening (parser + generator + doctor + validator)
  layered the ingest-side coverage on top so the fix works out-of-the-box
  for every folder-drop endpoint, not only for hand-authored DSLs.

### Security
- **`rustls` 0.23.44 → 0.23.45** — closes
  [RUSTSEC-2026-0285](https://rustsec.org/advisories/RUSTSEC-2026-0285) /
  [CVE-2025-61730](https://pkg.go.dev/vuln/GO-2026-4340) (TLS 1.3 handshake
  messages incorrectly accepted across encryption level boundaries; medium
  5.3). Transitive via `reqwest → hyper-rustls → tokio-rustls`. Cargo.lock
  bump only; no manifest change.

## [0.4.1-rc] - 2026-09-13

Same-day hotfix on `0.4.0-rc`. Only change is the Dockerfile
runtime base — the `v0.4.0-rc` publish pipeline failed at the
Trivy HIGH/CRITICAL gate because the Snyk-pinned
`debian:13.6-slim` (from PR #1) is an immutable tag and did
not carry the Debian security patches that landed since it
was published:

- `perl-base` 5.40.1-6 → 5.40.1-6+deb13u1 (CVE-2026-13221
  CRITICAL, plus CVE-2026-42496 / 42497 / 8376 / 48962 /
  57432 / 57433 HIGH)
- `libpcre2-8-0` 10.46-1~deb13u1 → 10.46-1~deb13u2
  (CVE-2026-86145 / 89161 HIGH)
- `libsqlite3-0` 3.46.1-7+deb13u1 → 3.46.1-7+deb13u2
  (CVE-2026-11822 / 11824 HIGH)
- `gzip` 1.13-1 → 1.13-1+deb13u1 (CVE-2026-41992 HIGH)

Trivy blocked signing, smoke-test, and GitHub Release
creation — but the multi-arch build+push had already
completed, so `:0.4.0-rc` and `:rc` on both registries are
pointing at the unsigned pre-Trivy image. This `0.4.0-rc.1`
hotfix moves both tags forward to a re-scanned, signed image.

### Changed

- **`Dockerfile` runtime base**: `debian:13.6-slim` →
  `debian:trixie-slim`. Rolling on the codename tag means
  point-release patches (13.6 → 13.7 → …) land automatically
  on rebuild — CI's Trivy step still gates every publish, so
  we don't lose visibility.
- **Runtime `apt-get upgrade`**: added `apt-get upgrade -y`
  between `update` and `install` so per-package patches that
  landed after the base image's last Docker Hub rebuild are
  applied at our build time. Adds a few seconds and 0–30MB
  per build.

### Fixed

- Publish pipeline should now succeed end-to-end
  (build → Trivy → smoke test → cosign sign → GitHub Release).

## [0.4.0-rc] - 2026-09-13

Fourth minor release. Closes the h2ck.me audit-v2 residuals
(RUNTIME / LOG / PUBLIC-EXPOSURE break-tests) and adopts six
`FLEET-STRONGHOLDS.md` patterns. Test count: **225** (was 156
at 0.2.0-rc, 197 at 0.3.0-rc). Ten security / hardening PRs
(#10–#19) plus two documentation PRs (#20, #21) land on this
version.

### Breaking changes vs `0.3.0-rc`

Small surface, all in the audit-v2 fix branch. Full recovery
recipes in `MIGRATION.md` §"0.3.0-rc → 0.4.0-rc".

1. **Malformed JSON body → HTTP 400** (was: silently downgraded
   to empty params). Callers sending `null` / `[]` / `42` /
   truncated JSON to zero-param SOAP DSLs and getting 200 now
   receive `{"error":"invalid_json_body","message":"..."}`.
   Legitimate zero-param calls (empty body, explicit `{}`) are
   unaffected.
2. **SOAP fault fields sanitised**. Control chars (C0 range
   except tab, plus DEL) in the JSON body's `code` / `string`
   fields render as `U+FFFD` — even when
   `expose_soap_fault_detail: true`. A caller parsing a
   stack-trace-in-`string` still gets the text, escaped.
3. **`doctor --strict` exit code flips 0 → 1 on the shipping
   posture.** The new `weak-writable-rootfs-wsdl-folder-drop`
   rule fires whenever `wsdl_watch_dir` is set — which is the
   default in the shipped `xtr.yaml`. CI gates running
   `doctor --strict` will need to either (a) drop `--strict` or
   (b) adopt the hardened posture (pre-generate DSLs on host,
   set `wsdl_watch_dir: null`, enable `read_only: true`).
   Neither path is wrong; the WEAK exists so the trade-off is
   visible.

Additive-but-observable (no config change needed; a strict
caller could notice):

- Every response now carries five default security headers
  (`content-security-policy`, `strict-transport-security`,
  `x-frame-options`, `x-content-type-options`, `referrer-policy`)
  plus `traceparent` + `x-trace-id`.
- Handler-level timeout at `limits.request_timeout_secs + 5s` —
  previously slow handler-side steps (handlebars, XML translate)
  could hang; now cap at HTTP 504.
- One INFO access-log line per request (`http_request_completed`
  with method / route / status / duration / trace_id).

### Added

- **`observability.expose_openapi`** config field (default `true`).
  When `false`, `GET /api` returns a structured 404 whose body
  does NOT enumerate any DSL group. Recommended `false` in
  untrusted-network deployments. Addresses h2ck.me audit-v2
  F-XTR-1 (MED) and FN5 (LOW). (PR
  [#13](https://github.com/turnerrainer/XTR/pull/13))
- **`XTR_OFFLINE` env var** (truthy: `1` / `true` / `yes` / `on`,
  case-insensitive). When set, every outbound SOAP + REST
  dispatch short-circuits before any `reqwest` call and returns
  HTTP `599` with `{"error":"xtr_offline"}`. Intended for
  pentest / break-test runs. Doctor emits `weak-offline-mode-active`
  when the flag is on so an operator who accidentally leaves it
  enabled sees it. Addresses h2ck.me audit-v2 FN-LOG-3 (CRIT
  operational, test-safety). (PR
  [#15](https://github.com/turnerrainer/XTR/pull/15))
- **Security headers middleware** — five default headers on every
  response (CSP `default-src 'none'; frame-ancestors 'none'`,
  2-year HSTS with preload, `X-Frame-Options: DENY`,
  `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`).
  Middleware never overwrites a header set by an upstream REST
  passthrough. Adopts FLEET-STRONGHOLDS §5.1. (PR
  [#16](https://github.com/turnerrainer/XTR/pull/16))
- **Access log + W3C `traceparent` propagation** — one INFO line
  per request with method / matched-route / status / duration
  in microseconds / trace_id. Trace-id is honoured from an
  inbound valid `traceparent` header (cross-service correlation)
  or minted as a fresh v4 UUID. Response carries both
  `traceparent` and `x-trace-id`. Route pattern (not raw URI)
  is what's logged — log cardinality stays bounded. Adopts
  FLEET-STRONGHOLDS §1.2 + §1.6. (PR
  [#17](https://github.com/turnerrainer/XTR/pull/17))
- **Handler-level `TimeoutLayer`** — caps the entire handler
  pipeline (body parse + handlebars expand + upstream + XML
  translate) at `limits.request_timeout_secs + 5s`, surfacing
  as HTTP 504. Adopts FLEET-STRONGHOLDS §6.2. (PR
  [#19](https://github.com/turnerrainer/XTR/pull/19))
- **`XtrError::InvalidJsonBody`** (400) — new variant for
  malformed-JSON rejection. (PR
  [#14](https://github.com/turnerrainer/XTR/pull/14))
- **`XtrError::OfflineMode`** (599) — new variant for
  `XTR_OFFLINE` short-circuit. (PR
  [#15](https://github.com/turnerrainer/XTR/pull/15))
- **`Executor::is_offline()`** + **`with_offline_for_tests(bool)`**
  — public accessor for the doctor tool, and a test helper that
  avoids poking a process-global env var. (PR
  [#15](https://github.com/turnerrainer/XTR/pull/15))
- **Three new doctor rules**:
  - `weak-writable-rootfs-wsdl-folder-drop` (RUNTIME v1 FN4) —
    fires when `wsdl_watch_dir` is set; the writable-DSL-dir
    requirement conflicts with `read_only: true` container rootfs.
  - `info-no-caller-auth` (PUBLIC-EXPOSURE v1 F-XTR-2) — always
    emitted; reminder that XTR ships zero built-in caller
    authentication on `/:group/:service`.
  - `weak-offline-mode-active` (LOG v1 FN-LOG-3) — surfaces the
    `XTR_OFFLINE` env-var state.
  (PRs [#15](https://github.com/turnerrainer/XTR/pull/15),
  [#18](https://github.com/turnerrainer/XTR/pull/18))
- **New book page** `book/src/http-contract.md` — the full
  response-shape contract: middleware stack diagram, default
  headers, status-code table, JSON error-body shape, SOAP fault
  sanitiser semantics, handler timeout, XTR_OFFLINE mode.
  (PRs [#20](https://github.com/turnerrainer/XTR/pull/20),
  [#21](https://github.com/turnerrainer/XTR/pull/21))

### Security

- **FN-LOG-1 (HIGH) — CRLF log injection via URL path.**
  `TemplateNotFound { group, service }` and adjacent error
  variants used to `Display`-format user-controlled path
  segments into `tracing::warn!` lines. `POST /x/y%0d%0aFAKE`
  decoded the CRLF and split one log entry into two, enabling
  attacker-forged audit records. Now uses Debug-formatted
  structured fields so control chars render as escape
  sequences. Three regression tests in
  `tests/security_log_url_path_no_crlf_leak.rs`. (PR
  [#10](https://github.com/turnerrainer/XTR/pull/10))
- **FN-LOG-2 (MED) — ANSI escapes shipped under Docker /
  systemd.** `tracing_subscriber` now enables colour only when
  stderr is a TTY (`std::io::stderr().is_terminal()`); plain
  text is shipped to log-shippers, SIEM systems, and
  `docker logs` files. (PR
  [#10](https://github.com/turnerrainer/XTR/pull/10))
- **FN2 (MED/LOW) — SOAP fault control-char sanitiser.** A
  malicious upstream could pack CRLF / NUL / ANSI ESC into the
  JSON `code` / `string` fields of a fault response, poisoning
  downstream terminal renderers or log-shippers that display it.
  New `sanitize_fault_field()` in `src/error.rs` replaces every
  C0/DEL control char (except tab) with `U+FFFD` before it
  lands in the response body — on both the default-strip path
  and the opt-in `expose_soap_fault_detail: true` path. (PR
  [#11](https://github.com/turnerrainer/XTR/pull/11))
- **F-XTR-3 (LOW) — echoed-path clip.** `TemplateNotFound` and
  `MethodNotAllowed` variants now clip attacker-controlled
  `group` / `service` / `method` fields at 256 chars each in
  the JSON body. Bounds the response amplification factor a
  single unauth request can force. (PR
  [#12](https://github.com/turnerrainer/XTR/pull/12))
- **FN3 (MED) — malformed JSON rejected before upstream call.**
  Previously, malformed or non-object JSON bodies silently
  degraded to empty-params upstream calls. An attacker could
  use XTR as an amplifier — garbage on the XTR wire triggered
  real mTLS-authenticated outbound calls against real X-Road
  services. Now returns HTTP 400 `invalid_json_body` before
  any outbound is issued. (PR
  [#14](https://github.com/turnerrainer/XTR/pull/14))
- **FN-LOG-5 (LOW) — SOAP fault fields log-side hardening.**
  `fault_code` / `fault_string` fields switched from Display
  (`%`) to Debug (`?`) format in the `tracing::warn!` line, so
  control chars in an upstream fault can't split the log line.
  (PR [#11](https://github.com/turnerrainer/XTR/pull/11))

### Changed

- **Test count**: 225 (was 197 at 0.3.0-rc).
- **`hardened_config_exits_zero_and_reports_no_fatal_or_weak`
  integration fixture** now omits `wsdl_watch_dir` — the new
  writable-rootfs WEAK fires on folder-drop by design, so the
  "hardened baseline" test asserts the fleet §7 posture (DSLs
  pre-generated on host).
- **Middleware layering**: `TimeoutLayer` (innermost) →
  `security_headers` → `access_log` (outermost). Attaches
  `traceparent` before the response reaches the wire; the
  trace-id lands even on short-circuited handlers.

### Fleet-strongholds adoption checklist

Applied at `0.4.0-rc`:

- ✅ §1.1 ANSI off outside TTY
- ✅ §1.2 structured access log with trace-id
- ✅ §1.5 `{:?}` on user-controlled input (never `{}`)
- ✅ §1.6 W3C `traceparent` + `x-trace-id`
- ✅ §5.1 five default security headers
- ✅ §6.2 handler-level `TimeoutLayer`
- ✅ §9.1 `XTR_OFFLINE=true` test-safety mode

## [0.3.0-rc] - 2026-09-10

Third minor release. Ships the X-Road REST passthrough lane
(issue [#5](https://github.com/turnerrainer/XTR/issues/5)) — XTR
now fronts both X-Road SOAP and X-Road REST services from the
same DSL directory, over the same mTLS identity. Spec-compliant
per [X-Road Message Protocol for REST v1.0.4](https://github.com/nordic-institute/X-Road/blob/develop/doc/Protocols/pr-rest_x-road_message_protocol_for_rest.md).

Fully backwards-compatible with existing `0.2.x` SOAP DSLs. See
the migration reference in this book for the (small) surface of
externally-visible changes and their recovery flags.

### Added

- **REST passthrough lane** (issue
  [#5](https://github.com/turnerrainer/XTR/issues/5)). Spec-compliant
  implementation of the
  [X-Road Message Protocol for REST v1.0.4](https://github.com/nordic-institute/X-Road/blob/develop/doc/Protocols/pr-rest_x-road_message_protocol_for_rest.md).
  DSL files declare `kind: rest` with a `target:` block; XTR
  constructs the `/r1/{instance}/{class}/{code}/{subsystem}/{service_code}[{path}]`
  URL (§4.1) with percent-encoded identifier segments (§4.2), sets
  `X-Road-Client` (§4.3) and `X-Road-Id`, and forwards all inbound
  headers (Accept, Content-Type, Cache-Control, X-Road-UserId,
  user-defined) unmodified (§4.3). Query params pass unmodified by
  default (§4.5), with an optional DSL-level allow-list.
  Response returns as-is with all upstream X-Road response headers
  (`X-Road-Service`, `X-Road-Request-Hash`, `X-Road-Error`, etc.)
  passed to the caller. Redirects pinned to `Policy::none()` per
  §4.4. See the "REST passthrough" chapter of the mdBook for the
  operator-facing setup guide.
- **`security_server.trust_ca_path`** config field. Real X-Road
  Security Server TLS certs are typically issued by an
  operator-managed private CA that isn't in the system trust store;
  this field points at a PEM bundle so the mTLS handshake can
  verify the server cert. Applies to both SOAP and REST lanes.
- **`XtrError::MethodNotAllowed`** (`405`) — emitted when the
  DSL-declared method doesn't match the inbound HTTP method.
  Applies to both SOAP (POST-only) and REST DSLs. Previously
  axum routed non-POST to a bare 405; the new `any` route needs
  an explicit variant so the wire shape (`{error, message}`)
  stays consistent.
- **Doctor rules for the REST lane**: `fatal-rest-no-security-server`,
  `fatal-rest-ss-not-https`, `fatal-rest-target-fields-missing`,
  `weak-rest-identifier-charset` (per spec §4.8),
  `info-rest-lane-ready`, `info-rest-trust-ca-system`.
- **Full-mTLS integration test** (`tests/it_rest_mtls.rs`) —
  `rcgen` + `openssl` (PKCS12) + `tokio-rustls` (client-cert
  verifying server) drive the production `RestLaneExecutor::new`
  code path end-to-end with a real handshake. Complements the
  plain-HTTP router tests in `tests/it_rest_passthrough.rs`.

### Changed

- `XRoadTemplate` is now `{ method, kind: TemplateKind }` where
  `TemplateKind` is `Soap` or `Rest`. Existing DSL files without a
  `kind:` field deserialise as `Soap` — full backward compatibility.
- `POST /:group/:service` route widened to `any /:group/:service`.
  DSL `method:` is now enforced at the handler; mismatches return
  `405 method_not_allowed` for both SOAP and REST kinds.
- `Executor` gained `dispatch_rest()`; existing `dispatch()` renamed
  to `dispatch_soap()`. External callers were only via the router.
- The mTLS client builder is now a shared `build_mtls_client()`
  helper used by both `SecurityServerExecutor` (SOAP) and
  `RestLaneExecutor` (REST). Applies redirect policy, TLS floor,
  decompression posture, and CA bundle from one place.

## [0.2.0-rc.1] - 2026-09-06

Hotfix — Dockerfile ENTRYPOINT / CMD interaction broke the
subcommand shape documented in `MIGRATION.md` and
`book/src/doctor.md`. The recipe
`docker run --rm turnerrainer/xtr:0.2.0-rc doctor` was
supposed to invoke the doctor subcommand but instead tini
tried to exec a non-existent `doctor` binary — the tini
error surfaced was
`FATAL tini (7) exec doctor failed: No such file or directory`.
Discovered when local-testing the just-published
`0.2.0-rc` image against the operator flow.

### Fixed

- `Dockerfile`: `ENTRYPOINT ["/usr/bin/tini", "--", "/app/xtr-on-rust"]`
  + `CMD []`. Extra args to `docker run` now APPEND as argv to
  the binary instead of REPLACING CMD. Bare `docker run <image>`
  still boots the server (no argv → server path in main.rs).
- `tests/dockerfile_entrypoint.rs` (new): contract test parses
  the Dockerfile and refuses any shape where ENTRYPOINT doesn't
  pin the binary. Guards against this class of regression before
  publish.

Everything else about `0.2.0-rc` still applies — see below.

## [0.2.0-rc] - 2026-09-06

Third release candidate. Closes the h2ck.me pre-publication
audit (v1) — two Critical, four High, five Medium findings on
the WSDL trust boundary. Because several fixes changed
externally-visible behaviour (SOAP fault response shape most
notably), this ships as a minor bump, not a patch.

Snyk-driven base-image bump `debian:bookworm-slim` →
`debian:13.6-slim` (PR #1) is included; runtime-verified with
end-to-end TLS calls to real Ariregister.

### Migration from 0.1.0-rc.2

Read [`MIGRATION.md`](./MIGRATION.md) and run
`xtr-on-rust doctor` (new subcommand — see below) against
your `xtr.yaml`. The doctor prints a per-finding table
(FATAL / BREAK / WEAK / INFO) with exact recovery flags.

### Breaking changes vs 0.1.0-rc.2

Four externally-visible changes. All have recovery flags for
strict behaviour equivalence; the defaults were changed
because the safer posture is a better fit for a public
release.

1. **SOAP fault response shape** (H3). The JSON body for a
   `502 upstream_soap_fault` no longer includes the `detail`
   field; `string` (faultstring) is capped at 200 characters;
   `message` is shortened from
   `"upstream returned SOAP Fault (X): Y"` to
   `"upstream returned SOAP Fault (X)"`.
   - Server logs still carry the full fault detail at `warn!`
     level via structured `tracing` fields.
   - **Recover exact-equivalence** by setting
     `expose_soap_fault_detail: true` in `xtr.yaml`.

2. **`xroad_protocol_version` enum validation at boot** (M1).
   Values other than `"4.0"` or `"4.1"` now hard-fail startup
   with an error naming the bad value and the accepted set.
   - Default remains `"4.0"`; vast majority of configs
     unaffected. Empty string, typos, or a value set by an
     operator experimenting with a newer protocol will now
     refuse to boot.
   - **Recover** by setting `xroad_protocol_version` to one
     of the accepted values.

3. **X-Road sidecar identity validation** (H2). If a
   `<wsdl>.meta.yaml` sidecar declares `member_class`,
   `member_code`, or `subsystem_code`, they must equal the
   corresponding `client_data` field in `xtr.yaml`. Mismatch
   → whole WSDL is skipped with a WARN. Empty `client_data`
   fields (default state) skip the check per-field so
   pre-onboarding operators still get all endpoints.
   - The shipped `xtr.yaml` uses placeholder
     `member_code: "<your-registry-code>"`. Any real sidecar
     with a real member code will now be rejected against
     the placeholder — set `client_data` before deploying
     with sidecars.
   - **Recover** by either aligning sidecar values with
     config OR removing the identity fields from the sidecar
     (sidecar can still override `service_code` /
     `service_url`).

4. **URL guard on WSDL upstreams** (C1). Every URL discovered
   in a WSDL `<soap:address location=…>` or metadata sidecar
   `service_url:` override is validated at ingest. Private,
   loopback, link-local, CGNAT, ULA, IPv4-mapped-IPv6, and
   non-http(s) schemes are rejected; the offending URL is
   dropped from the DSL (WSDL operations then fall back to
   Security Server routing). Also, `http://` upstreams are
   rejected by default.
   - **Recover** by setting `wsdl.allow_http_upstream: true`
     for plaintext HTTP upstreams, or by adding legitimate
     internal hostnames to `wsdl.upstream_host_allowlist`.
     Private-IP upstreams cannot be recovered — that is by
     design.

### Behaviour changes worth calling out

Not breaking in the SemVer sense (unlikely to affect real
deployments) but observable if you're at an edge:

- **HTTP client no longer decompresses response bodies**
  (M2). Both executors now build the reqwest client with
  `.no_gzip()`, `.no_brotli()`, `.no_deflate()`. reqwest's
  default WAS to decompress transparently, which would let a
  16 MiB wire-body cap silently protect a much larger
  in-memory payload. If any upstream sends
  `Content-Encoding: gzip` unconditionally, XTR now
  surfaces the compressed bytes to the XML parser and it
  will error. No recovery flag; if you hit this, open an
  issue and we'll add one.
- **XML depth cap 512 → 128**. Real X-Road envelopes are
  single-digit-deep; 128 leaves ~10x headroom while keeping
  the debug-build test-thread stack safe.
- **Schema-include filenames restricted** to
  `[A-Za-z0-9._-]+`. Symlinks under the WSDL dir are also
  rejected. Any WSDL corpus that ships XSDs with non-ASCII
  filenames or symlink-organized includes now silently
  drops those includes.

### Added

- **`xtr-on-rust doctor` subcommand** — new. Validates the
  operator's `xtr.yaml` against the audit-v1 ruleset and the
  known breaking-change recovery matrix. Emits FATAL /
  BREAK / WEAK / INFO findings; exit code 1 on any FATAL
  (or on WEAK under `--strict`). See
  [`MIGRATION.md`](./MIGRATION.md) for the recipe.
- **`MIGRATION.md`** — machine-readable + human-readable
  guide for both operators and LLMs walking through the
  0.1 → 0.2 upgrade.

### Security — h2ck.me audit-v1 fixes (2026-09-05)

Pre-publication audit findings from `h2ck.me/projects/XTR/v1`.
Two Critical, four High, five Medium — all closed on this branch.

- **C1 (SSRF via WSDL upstream URL)** — new
  `src/wsdl/url_guard.rs` validates every URL discovered in a
  `<soap:address location=…/>` or metadata-sidecar
  `service_url:` override. Rejects `http` by default, private /
  loopback / link-local / CGNAT / ULA / v4-mapped-v6 ranges,
  and non-http(s) schemes. New config: `wsdl.allow_http_upstream`,
  `wsdl.upstream_host_allowlist`.
- **C2 (XML bomb safety net)** — added `MAX_XML_EVENTS = 100_000`
  per-document event budget in `src/translate/xml_to_json.rs`.
  Complements the existing depth cap (lowered from 512 → 128
  for debug-stack safety) and the pre-existing custom-entity
  rejection. Regression test bombs → error, no expansion.
- **H1 (path traversal in WSDL schema-include loader)** —
  `resolve_local_schema` now applies filename charset restriction,
  symlink rejection via `symlink_metadata`, and canonicalisation
  with `starts_with(wsdl_dir)` containment check.
- **H2 (X-Road client impersonation via sidecar)** — sidecar
  `member_class` / `member_code` / `subsystem_code` are now
  validated against `client_data` at load time. Mismatch →
  refuse to load the sidecar (WSDL is skipped with a WARN).
- **H3 (SOAP fault detail leak)** — `IntoResponse` for
  `UpstreamSoapFault` now strips `detail` and caps `faultstring`
  at 200 chars by default. Full detail always logged at
  `warn!` level for operators. Config
  `expose_soap_fault_detail: bool` re-enables the raw response
  for internal debugging.
- **H4 (TLS defaults not tested)** — both executors now pin
  `min_tls_version(TLS_1_2)` explicitly on the reqwest builder.
  Added `tests/tls_defaults_enforced.rs` integration test
  (post-h2ck.me-v1 nit): spins a self-signed TLS server via
  `rcgen` + `tokio-native-tls` on a random port, asserts a
  default-trust-store reqwest client refuses the handshake AND
  a bypass-flagged client succeeds against the same server
  (counter-test guards against false-positive greens from a
  broken server setup).
- **M1 (xroad_protocol_version typos)** — `AppConfig::validate()`
  called at boot; rejects any value not in `{"4.0", "4.1"}`
  with an error naming both the bad value and the accepted set.
- **M2 (gzip invariant)** — both executors set `.no_gzip()`,
  `.no_brotli()`, `.no_deflate()` so the 16 MiB wire-body cap
  in `read_bounded` stays meaningful regardless of upstream
  content-encoding.
- **M3 (attribute-safe Handlebars helper)** — registered
  `{{xml_attr foo}}` helper that emits `&quot; &apos; &lt; &gt; &amp;`
  for interpolation into XML attribute values. Default `{{foo}}`
  is still safe in element text.

New crate dependency: `url = "2"` (already a transitive of
`reqwest` — promoted to a direct dep for `url_guard.rs`).

## [0.1.0-rc.2] - 2026-07-29

Second release candidate. Adds runtime WSDL folder-drop
(task 013), ships real Ariregister WSDL + 34 companion XSDs
under `wsdl/ar/` as the canonical source of truth (yields 33
auto-generated `/ar/*` endpoints on every boot), and renames
all "SS" abbreviations to "Security Server" throughout code,
config, DSLs, docs, and task files.

### Added — Task 013 WSDL folder-drop

- `wsdl_watch_dir` config field. At boot, XTR scans
  `<dir>/<group>/*.wsdl`, parses each, and generates
  `DSL/<group>/<operation>.yml` per `wsdl:operation`.
- SOAP-1.1 document/literal parser in `src/wsdl/` — supports
  inline anonymous complexTypes, named top-level complexTypes
  (with lazy resolution + cycle guard), `xsd:include` via a
  local-filesystem loader (offline discipline preserved),
  `xsd:import` skipped as framework, `xsd:annotation` skipped
  as documentation. Bail-out-on-unsupported for `xsd:choice`,
  WSDL 2.0, RPC/encoded, MIME attachments.
- Per-op lenient: unresolvable input elements log WARN and
  skip that operation; sibling operations still generate.
- Deterministic YAML output — same WSDL always produces
  byte-equal bytes.
- Generated DSLs carry a marker header. Hand-written DSLs
  (no marker) always win on collision with a WARN log.
- Optional `<wsdl>.meta.yaml` sidecar opts into X-Road
  envelope wrapping (member_class/member_code/subsystem_code
  → auto-generated `<xroad:*>` header block).
- Generator recognises the X-Road `TURVASERVER` placeholder
  in `<soap:address location=…/>` and omits `service:` so
  the executor routes via `security_server:` instead.

### Added — WSDL as source of truth

- `wsdl/ar/` — real Ariregister WSDL + 34 companion XSDs
  (~180 KB) vendored into the repo.
- `xtr.yaml` (new) — default config that ships with the
  repo. `docker compose up` / `cargo run` now boots with
  33 Ariregister endpoints live via WSDL ingestion.
- `.gitignore` — `/DSL/ar/*.yml` ignored (regenerated per
  boot from the WSDL). Hand-written DSLs (like `DSL/xroad/*`)
  stay tracked.
- Removed the 4 previously hand-written Ariregister sample
  DSLs (`lihtandmed_v3`, `detailandmed_v2`,
  `ettevottegaSeotudIsikud_v1`, `tegelikudKasusaajad_v2`) —
  now auto-generated with WSDL-native param names (Estonian
  `ariregistri_kood` instead of English `reg_code`).

### Changed — SS → Security Server

Renamed every "SS" abbreviation to "Security Server" across
code, configs, DSLs, book chapters, task files, comments,
and CHANGELOG entries. Rationale: the "SS" abbreviation
carries a well-known historical reputation that reads
unprofessional in a European government-infrastructure
context. See `feedback_never_abbreviate_security_server.md`.

- `SsExecutor` → `SecurityServerExecutor`
- `src/executor/ss.rs` → `src/executor/security_server.rs`
- `Executor.ss` field → `Executor.security_server`
- All prose in `book/`, `docs/`, `tasks/`, comments — same.
- SOAP protocol literals unchanged (`SOAP-ENV:Server`,
  `env:Server` etc are external error codes and must
  stay as-is).

### Docs

- `book/src/ops/wsdl-ingestion.md` — folder layout, marker
  semantics, override rules, X-Road sidecar convention,
  "no admin HTTP endpoint" rationale.
- `book/src/dsl/adding-a-service.md` — reframed as override
  fallback path; WSDL-drop is primary now.

Verified: 82/0/0 tests, fmt clean, clippy -D warnings
clean, mdbook + linkcheck build clean, live smoke boots
with 35 endpoints (33 auto-generated Ariregister + 2
hand-written X-Road samples).

## [0.1.0-rc.1] - 2026-07-28

First publishable release candidate. Working REST → SOAP →
X-Road proxy in Rust, live-verified against public Ariregister
endpoints. Everything below in this section is what ships in
this tag.

### Added — Post-MVP hardening sweep (2026-07-28)

Landed tasks 003, 005, 010, 011, 012, and a follow-up security
sweep in a single day. Test count 29 → 51 (0 fail, 0 ignored).

**Task 010 — SOAP Fault detection**. HTTP 200 + `<soap:Fault>`
now maps to a structured 502 `upstream_soap_fault` with
`code` / `string` / `detail` top-level fields, instead of silently
being translated as a successful response. Handles SOAP 1.1 and
1.2 including namespace-prefixed variants and `xml:lang`-tagged
Reason elements.

**Task 011 — Request/response size caps + timeout config**. New
`limits:` config section (`max_request_bytes` 1 MiB,
`max_response_bytes` 16 MiB, `request_timeout_secs` 30). Inbound
overflow → 413 `request_too_large`; upstream overflow → 502
`upstream_body_too_large` with the connection torn down
immediately. Outbound responses read chunk-by-chunk via a new
`read_bounded` helper — bounded memory per request.

**Task 012 — JSON type coercion**. Bare integer leaves become
`Value::Number`; `true`/`false` become `Value::Bool`. Deliberate
non-goals with enforcing tests: no float coercion (precision loss
on `"3.10"`), no leading-zero coercion (`"007"` stays string —
those are opaque IDs), no case-insensitive booleans, `i64`
overflow keeps raw string, attributed-leaf `#text` stays string.

**Task 005 — Explicit X-Road protocol version in config**. New
`xroad_protocol_version: "4.0"` config field exposed as
`{{generate.protocol_version}}` in the Handlebars auto-context.
The two shipped X-Road DSL samples (`listMethods`,
`allowedMethods`) migrated to the auto-context variable —
protocol-version changes now require a single config line update
instead of touching every DSL.

**Task 003 — Content-Type + charset on outbound calls**. Closed
as landed with task 002 Phase D — both executors already set
`text/xml; charset=utf-8`; existing integration test already
captured + asserted it. Marker added to `done/`.

### Security sweep

**quick-xml 0.36 → 0.41**. `cargo audit` flagged two
high-severity DoS advisories (RUSTSEC-2026-0194 quadratic on
duplicate attribute names, RUSTSEC-2026-0195 unbounded
namespace-declaration allocation) — both fixed in 0.41. Both
directly relevant since XTR parses untrusted upstream XML on
every request; size caps alone don't help against the quadratic
runtime.

**XXE guard**. quick-xml 0.41 introduced `Event::GeneralRef`
for entity references outside the XML-predefined set. Character
references (`&#nnn;`, `&#xhh;`) resolve to Unicode codepoints
via a new `decode_char_ref` helper. Custom entities
(`&nbsp;`, `&copy;`) are rejected with an explicit
`XmlParseError` mentioning XXE risk — accepting them would
require a DOCTYPE, which is the XXE attack surface.

**Nesting-depth cap (MAX_NESTING_DEPTH = 512)** on
`parse_children`. Prior state: unbounded recursion — a document
with hundreds of thousands of `<a><a><a>…` levels blew the
stack. Real envelopes rarely exceed 10 levels; cap gives ~50x
headroom.

**Regression coverage** added: Handlebars single-pass re-render
safety, malformed-body handling (7 shapes), percent-encoded-slash
path traversal, XML nesting cap, hex character ref, custom
entity XXE guard.

Final audit posture: `cargo audit` 0 advisories, `cargo deny
check` green on advisories/bans/licenses/sources.

### Added — Task 002 MVP (v0.1.0-rc.2 candidate)

Working REST → SOAP → X-Road proxy per DESIGN.md §8. Implements
the module tree, HTTP surface, DSL loader, Handlebars expansion,
executor (plain + mTLS), XML → JSON translation, auto-generated
OpenAPI, and integration tests. 12 of the 17 JVM XTR bugs from
DESIGN.md §7 fixed:

  #1  subsystem_code (correctly spelled)
  #2  no @Value on statics — instance-field config
  #3  Handlebars: single-pass render with merged context
  #5  <xroad:client> element built correctly (no literal %s)
  #6  system trust store (no trust-all X509TrustManager)
  #7  response exposes both {body, headers}
  #8  route pattern is /:group/:service (not wildcard)
  #9  structured error responses ({error, message} + proper status)
  #10 /health endpoint
  #13 port 8080 everywhere (no 9010/9020/8080 confusion)
  #14 OpenAPI param type "string" (not "String")
  #15 no `Towarsd` typo
  #16 keystore password from env var, never a default

Modules added (src/*)
  * config/        — AppConfig with load_or_default (--config /
                     XTR_CONFIG / ./xtr.yaml search path)
  * dsl/           — XRoadTemplate, ServiceMap, loader::load_all,
                     handlebars::expand (unified single-pass render)
  * executor/      — PlainExecutor (system trust), SecurityServerExecutor
                     (mTLS via PKCS12 identity), Executor::dispatch
  * translate/     — xml_to_json::translate_soap emits
                     {body, headers} with namespaces preserved,
                     attributes as @-keys, repeats as arrays
  * router/        — axum routes + AppState wiring
  * openapi.rs     — build_spec walks ServiceMap, emits stable
                     OpenAPI 3.1 output
  * error.rs       — XtrError with IntoResponse
  * main.rs        — tokio + config load + assemble + serve

Tests (29 pass, 0 fail, 0 ignored)
  * 5 loader (walk, missing path, extensions, non-YAML skip,
    parse error)
  * 6 handlebars (allow-list filter, drop non-allowlist, auto
    context, generate.client shape, generate.uuid validity,
    single-pass regression guard)
  * 8 xml_to_json (body/headers extraction with namespace
    prefixes, UTF-8 Estonian chars, XML entity refs, repeat
    → array, attributes → @-keys, empty → null, malformed
    error, namespaced element names)
  * 5 openapi (empty map, one service, "string" type regression,
    requestBody.required toggle, response schema shape)
  * 5 integration (health, /api lists loaded services,
    end-to-end with mock upstream capturing outbound
    Content-Type + body, unknown-service 404, params filter)

DSL samples
  * DSL/samples/ar/{lihtandmed_v3, detailandmed_v2,
    ettevottegaSeotudIsikud_v1, tegelikudKasusaajad_v2}.yml
  * DSL/samples/xroad/{listMethods, allowedMethods}.yml

  Imported verbatim from buerokratt/XTR. Live smoke test loads
  all six into GET /api as OpenAPI operations.

Docs
  * book/src/dsl/format.md — new. DSL format, params allow-list,
    service field semantics, Handlebars auto-context, response
    shape, end-to-end example.
  * book/src/getting-started/run-locally.md — refreshed with
    real /health + /api output; shipped-sample invocation
    recipe.
  * book/src/getting-started/automated-tests.md — baseline
    updated to 29/0/0.
  * book/src/SUMMARY.md — new DSL section.

### Added — task epic system + follow-ups (earlier this cycle)

- **`docs/DESIGN.md`** — the domain design derived from a direct
  read of the original [buerokratt/XTR](https://github.com/buerokratt/XTR).
  Documents the JVM XTR's public surface, DSL format, config,
  request lifecycle, and 17 known bugs. Defines the XTR-on-Rust
  MVP scope (`v0.1.0-rc.2`), correctness fixes applied, non-goals,
  crate layout, roadmap to v1.0. Now includes **§2.7 X-Road
  protocol context** — the domain gotchas beyond mechanical
  translation, each cross-linked to a follow-up task.
- **`tasks/backlog/002-implement-mvp-v0.1.0-rc.2.md`** — next
  task on the roadmap: implement DESIGN.md §8 (the MVP slice).
- **Task epic system** in `tasks/backlog/epic-*/`. Three epics
  filed after the task 001 review, each with its own README:
  - `epic-xroad-protocol-compliance/` — 3 open tasks (003, 004,
    005: Content-Type, response requestHash verification,
    explicit protocol version in config).
  - `epic-operator-onboarding/` — 1 open task (006: X-Road cert
    acquisition + keystore setup docs).
  - `epic-testing-infrastructure/` — 2 open tasks (007, 008:
    mock X-Road Security Server for CI, UTF-8 / Estonian
    charset round-trip test).
- **Empty `main` branch** — orphan commit with a README
  redirecting to `dev`. Reserved for the future `v1.0.0`.

### Changed

- `HANDOFF.md` — roadmap section rewritten. Task 001 marked
  done; task 002 up next. New "Open backlog" table listing
  top-level tasks + epics.
- `README.md` Status section now surfaces the domain design.
- `book/src/introduction.md` first paragraph points at
  `docs/DESIGN.md`.
- **`STANDARDS.md` §13 extended** — task tracking now allows
  optional epic subdirectories (`tasks/backlog/epic-<slug>/`
  mirrored to `done/` on completion). New "Linking rule"
  clause: every commit must reference at least one task file.

### Task tracking

- Task 001 (deep-dive) moved from `backlog/` to `done/` with a
  Landed note.

## [0.1.0] - 2026-07-28

Initial scaffold. Standards-compliant repo skeleton — no shipped
domain functionality yet. Every rule from Ruuter-on-Rust's
`STANDARDS.md` applied from day one.

### Added

- Rust binary crate (`xtr-on-rust`) — placeholder `main.rs` that
  prints a scaffold notice and exits. MSRV pinned to 1.88.
- **CI workflows** (`.github/workflows/`):
  - `tests.yml` — matrix on `ubuntu-latest` + `ubuntu-24.04-arm`,
    `cargo fmt --check` + `cargo clippy --all-targets -- -D
    warnings` + `cargo test --release --no-fail-fast`.
  - `security.yml` — `cargo audit --deny warnings` + `cargo deny
    check all` on push/PR/daily cron.
  - `publish.yml` — multi-arch (`linux/amd64` + `linux/arm64`)
    Docker Hub + GHCR publish on release tag or
    `workflow_dispatch`. Cosign keyless signing, SPDX SBOM,
    in-toto provenance, Trivy vulnerability scan gates signing,
    smoke test both platforms. Supports SemVer pre-release tags
    with maturity-scoped moving tag (`:rc`, `:beta`, `:alpha`).
  - `docs.yml` — mdBook build + GitHub Pages deploy on push to
    `main`.
- **Supply-chain configs**:
  - `deny.toml` — Apache-2.0-compatible license allow-list, banned
    wildcards, crates.io-only sources.
  - `.cargo/audit.toml` — empty exceptions stub (mirror any
    entries here into `deny.toml`'s `[advisories].ignore`).
- **Hardened container**:
  - `Dockerfile` — multi-stage `rust:1.88-slim` →
    `debian:bookworm-slim`, non-root uid 1000, `tini` as PID 1.
  - `docker-compose.yml` — `read_only: true`, `cap_drop: [ALL]`,
    `no-new-privileges: true`, CPU + memory limits, `HEALTHCHECK`.
- **Documentation scaffold** (mdBook at `book/`):
  - Getting Started chapters: Prerequisites → Run it locally →
    Watch the automated tests pass → What to read next.
  - Ops chapter: Docker (with placeholder cosign verify recipe).
  - Light-on-white theme (`book/theme/custom.css`).
- **STANDARDS.md** — the reference document capturing every rule
  this project inherits. Reusable by any `<Product>-on-Rust`
  sibling.
- **SECURITY.md** — private disclosure recipe, response SLA,
  supported versions, CI supply-chain posture inventory.
- **HANDOFF.md** — entry point for the next contributor.
- **`tasks/backlog/001-domain-deep-dive-original-xtr.md`** —
  first task on the roadmap: analyse the original
  `buerokratt/XTR` and define XTR-on-Rust's domain surface.

[Unreleased]: https://github.com/turnerrainer/XTR/compare/v0.6.1-rc...HEAD
[0.6.1-rc]: https://github.com/turnerrainer/XTR/compare/v0.6.0-rc...v0.6.1-rc
[0.6.0-rc]: https://github.com/turnerrainer/XTR/compare/v0.5.1-rc...v0.6.0-rc
[0.5.1-rc]: https://github.com/turnerrainer/XTR/compare/v0.5.0-rc...v0.5.1-rc
[0.5.0-rc]: https://github.com/turnerrainer/XTR/compare/v0.4.3-rc...v0.5.0-rc
[0.4.3-rc]: https://github.com/turnerrainer/XTR/compare/v0.4.2-rc...v0.4.3-rc
[0.4.2-rc]: https://github.com/turnerrainer/XTR/compare/v0.4.1-rc...v0.4.2-rc
[0.4.1-rc]: https://github.com/turnerrainer/XTR/compare/v0.4.0-rc...v0.4.1-rc
[0.4.0-rc]: https://github.com/turnerrainer/XTR/compare/v0.3.0-rc...v0.4.0-rc
[0.3.0-rc]: https://github.com/turnerrainer/XTR/compare/v0.2.0-rc.1...v0.3.0-rc
[0.2.0-rc.1]: https://github.com/turnerrainer/XTR/compare/v0.2.0-rc...v0.2.0-rc.1
[0.2.0-rc]: https://github.com/turnerrainer/XTR/compare/v0.1.0-rc.2...v0.2.0-rc
[0.1.0-rc.2]: https://github.com/turnerrainer/XTR/compare/v0.1.0-rc.1...v0.1.0-rc.2
[0.1.0-rc.1]: https://github.com/turnerrainer/XTR/compare/v0.1.0...v0.1.0-rc.1
[0.1.0]: https://github.com/turnerrainer/XTR/releases/tag/v0.1.0
