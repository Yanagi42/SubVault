# SubVault Modularization Architecture Contract (`REFACTOR_MODULARIZATION`)

> **Scope:** Pure engineering architecture refactoring of 5 monolithic files (`src/workbench.rs`, `src/real_extract.rs`, `src/redact.rs`, `app/app.js`, `app/styles.css`) into domain-aligned modules.
> **Hard Red Line:** **100% zero behavior regression, zero security degradation, zero contract breakage.** No CLI subcommands/flags/exit codes (`0`–`22`), HTTP `/api/*` paths/JSON schemas, Vault Format 1–6 crypto/storage invariants, loopback/CSP/token/`Zeroizing` security guards, or `desktop/` WebView2 single-binary embedding contracts may change.

---

## 1. Locked Baseline (Pre-Refactor All-Green Snapshot)

Verified at commit `d5f9c62` on Windows (`rustc 1.100.0`, `node v24.12.0`, `Python 3.14.2`):

| Gate | Command | Result |
|---|---|---|
| Synthetic T0 corpus | `python synthetic/generate_corpus.py --check` | PASS |
| Workbench JS syntax | `node --check app/app.js` | PASS |
| Web Demo & CLI↔Web interop | `node scripts/test-web.mjs` | PASS |
| Windows Rust unit & integration suite (12 suites) | `cargo test --locked --lib --test windows_native --test format6_crypto --test mail_sync_e2e --test import_benchmark --test redact --test real_bills --test workbench_e2e --test pdf_bill --test verify_package --test review_sheet --test review_snapshot -- --test-threads=1` | PASS (**171 passed, 0 failed**: 131 lib + 40 integration) |
| Windows WebView2 desktop shell | `cargo check --manifest-path desktop/Cargo.toml --target-dir target --locked` | PASS (0 warnings) |

### Target Monolith Sizes (UTF-8 Line Counts)

| File | Current Lines | Target Structure | Target Max File Size |
|---|---:|---|---:|
| `src/workbench.rs` | 8,199 | `src/workbench/` (18 files) | ~1,060 prod lines (`snapshot.rs`) |
| `src/real_extract.rs` | 8,018 | `src/real_extract/` (15 files) | ~1,005 prod lines (`csv_legacy.rs`) |
| `src/redact.rs` | 4,732 | `src/redact/` (9 files) | ~750 prod lines (`identifiers.rs`) |
| `app/app.js` | 10,510 | `app/js/` (19 files) + thin `app/app.js` (~10 lines) | ~1,052 lines (`65-mail-ops.js`) |
| `app/styles.css` | 4,844 | `app/css/` (14 files) | ~685 lines (`13-enhancements-redact.css`) |

---

## 2. Security & Zero-Regression Red Lines (Non-Negotiable Invariants)

1. **Loopback & Auth Guards (`src/workbench/`)**:
   - Bind strictly to `127.0.0.1` (`WorkbenchServer::start`).
   - 256-bit CSPRNG token via `platform::fill_random`, delivered ONLY via launch URL fragment `/#token=...` and verified in constant time (`constant_time_eq`) strictly from `X-SubVault-Token` header (query string `?token=` MUST stay rejected with `401`).
   - Strict `Host` allowlist (`127.0.0.1:<port>` / `localhost:<port>`), strict `Origin` allowlist when present, `Sec-Fetch-Site` allowlist (`same-origin` / `none`) on `/api/*`, duplicate `Host`/`Origin`/`Content-Length` rejected `400`, `Transfer-Encoding` rejected `501`.
   - DoS bounds unchanged: 64 headers / 32 KiB headers, 8 KiB request line, 16 MiB HTTP body, 8 MiB decoded file, 50 ZIP entries + decompression cap, 500 batch delete cap, 32 max concurrent connections (`503` overflow), 30s request deadline.
2. **Response Hardening & CSP (`src/workbench/`)**:
   - CR/LF/NUL stripping in `sanitize_header_value`.
   - `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: SAMEORIGIN`.
   - Default CSP verbatim: `default-src 'self'; img-src 'self' data: blob:; frame-src 'self' blob:; object-src 'self' blob:; style-src 'self' 'unsafe-inline'`.
   - `/api/sources/<id>/raw` sandboxed CSP verbatim: HTML / email-HTML `sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:`; download/text/images/fallback `sandbox; default-src 'none'`; SVG/XHTML/XML/JS forced `attachment` + `application/octet-stream`; PDF keeps default CSP; RFC 5987 `Content-Disposition` with `filename*=UTF-8''`.
3. **Memory Zeroization & Zero-Plaintext-Disk (`src/workbench/`, `src/redact/`)**:
   - `req.body.zeroize()` MUST run on **all** early exit paths in `handle_connection` (403 Host, 403 Origin, 403 Sec-Fetch-Site) AND post-dispatch.
   - `Zeroizing<String>` preserved on all passphrases, recovery keys, and IMAP secrets; `VaultCipher` (holding `Zeroizing` DEK) cleared via `clear_active_vault` on lock, shutdown, and `WorkbenchServer::drop`.
   - `api_rotate_passphrase` requires current credential (never RAM DEK).
   - `redact_vault_source_in_memory` and `api_export_zip` MUST NOT write plaintext temp files; `AuthInput`/`VaultCipher` drop immediately after object decryption in `load_vault_source`.
   - `redaction_report_body` NEVER echoes matched PII or raw `--redact-term` values.
   - `license_key` omitted from Excel CSV export; `csv_escape_excel` neutralizes formula prefixes (`=`, `+`, `-`, `@`, `\t`, `\r`).
   - Output path guards (`reject_if_network_filesystem`, `lexical_normalize` + `path_is_inside_vault` via OS file ID BEFORE `create_dir_all`, `open_new_nofollow` + `exclusive_create_refused` in `write_new`) preserved verbatim.
   - Redact visual preview CSP verbatim: `default-src 'none'; style-src 'unsafe-inline'; img-src 'none'; form-action 'none'; base-uri 'none'`, plus all stripped tags (`script`, `iframe`, `object`, `title`, `noscript`, `svg`, etc.), stripped `on*` / URL attrs, and CSS `@import`/`url(...)`/`expression(...)` sanitization.
4. **Lock Ordering & Concurrency (`src/workbench/`)**:
   - **NEVER** hold `ServerState.active` mutex while locking `ActiveVault.op_lock` (always clone `Arc<ActiveVault>` and release `ServerState.active` first).
   - In `api_mail_test`, `api_mail_preview`, and `api_mail_sync`, `ActiveVault.op_lock` MUST be released **before** performing any IMAP network I/O (do NOT wrap those handlers in `with_active`).
5. **Frontend Security & WebView2 Contract (`app/`, `src/workbench/assets.rs`)**:
   - `SESSION_TOKEN`, `state` (containing `annotation.license_key`, `pendingRecoveryKey`, `mail.tempSecrets`), and `api()` MUST remain strictly closure-private inside a single IIFE — **zero** properties exposed on `window` or `globalThis`.
   - `desktop/src/main.rs` `DESKTOP_INIT_SCRIPT` relies on `html[data-theme]`, `#toast`, and `#toast-msg`; `app/index.html` and DOM IDs stay untouched.
   - Zero build toolchain (no npm/Vite/Webpack); single-binary `include_str!` self-contained; zero external URLs; strict CSP unchanged.
6. **Cross-Platform, MSRV 1.88, & Zero Warnings**:
   - Preserve all `#[cfg(unix)]`, `#[cfg(not(unix))]`, `#[cfg(target_os = "windows" | "linux" | "macos")]`, and `#[allow(clippy::type_complexity)]` gates.
   - Use `pub(super)` (not `pub`) for internal cross-submodule helpers so `cargo clippy --lib --bins --locked -- -D warnings` and `RUSTFLAGS="-D warnings" cargo check --lib --bins --locked` pass with zero warnings on both Linux and Windows, and Rust 1.88 MSRV compiles cleanly.
   - Preserve verbatim `rustfmt` formatting from original files (4-space indentation, import grouping, line wrapping, trailing commas) so Linux CI `cargo fmt --check` passes cleanly even when local Windows host lacks `cargo-fmt`.

---

## 3. Domain A — `src/workbench/` Modularization Plan

### 3.1 Public API Contract (`crate::workbench::*` — 100% Preserved)
`src/lib.rs:30` (`pub mod workbench;`) stays untouched. `src/workbench/mod.rs` re-exports the exact public surface:
- `pub use state::{DEFAULT_WORKBENCH_PORT, WorkbenchOptions};`
- `pub struct WorkbenchServer` with `pub fn`: `start`, `addr`, `token`, `url`, `wait`, `is_shutdown`, `request_shutdown`, `stop`, plus `impl Drop`.
- `pub fn run_standalone(opts: WorkbenchOptions) -> io::Result<()>`
- `pub fn run_cli_app(opts: WorkbenchOptions) -> Report`

All external callers (`src/cli.rs`, `src/bin/subvault_app.rs`, `desktop/src/main.rs`, `tests/workbench_e2e.rs`, `tests/format6_crypto.rs`, `tests/import_benchmark.rs`, `tests/mail_sync_e2e.rs`) require **zero** edits.

### 3.2 Acyclic Submodule Map (`src/workbench/`, 18 files)

| File | ~Lines | Responsibilities | Internal Deps |
|---|---:|---|---|
| `assets.rs` | ~55 (Wave 1) / ~150 (Wave 2) | Pinned Wave-1/Wave-2 leaf interface: `pub(super) fn lookup_static(path: &str) -> Option<(&'static str, &'static [u8])>` (content-type, body bytes) covering `/`, `/index.html`, `/styles.css`, `/app.js`, `/icon.svg`. Wave 1 uses `include_str!("../../app/{index.html,styles.css,app.js}")` & `include_str!("../../web/assets/icon.svg")`; Wave 2 switches `/styles.css` & `/app.js` internally to `OnceLock<String>` assembly with **zero** changes to `mod.rs`. | leaf |
| `http.rs` | ~385 | `MAX_HTTP_BODY`, `MAX_REQUEST_LINE`, `MAX_HEADERS_BYTES`, `pub(super) const REQUEST_DEADLINE: Duration`, `HttpRequest`, `HttpResponse`, `is_allowed_host`, `is_allowed_origin`, `read_line_limited`, `read_http_request`, `sanitize_header_value`, `write_http_response`, `split_path_query`, `url_decode`, `hex_val`, `constant_time_eq`, `check_token`, `parse_json_body`, RFC 5987 `content_disposition`. | leaf |
| `helpers.rs` | ~760 | `WORKBENCH_ACTOR_ID`, `DEMO_PACK_FILENAMES`, `is_demo_source`, `PrivateTempDir` (`#[cfg(unix)]` 0o700 + Drop cleanup), `resolve_today_days`, `parse_phases_json`, `reject_if_network_filesystem`, `lexical_normalize`, `path_is_inside_vault`, `crc32_slices`, `crc32`, `build_store_zip`, `map_engine_error`, `normalize_user_amount`, `parse_csv_provenance`, `truncate_utf8_bytes`, `sanitize_filename`, `guess_media_type`, `amount_to_cents`, `cents_to_text`, `csv_escape_excel`, civil/ISO date helpers. | `http` |
| `state.rs` | ~260 | `DEFAULT_WORKBENCH_PORT`, `WorkbenchOptions`, `ActiveVault` (`VaultCipher`, `op_lock`, `auth()`), `ServerState`, `clear_active_vault`, `set_active_vault`, `get_active_vault`, `with_active`, recent-vaults config path/read/write/probe helpers (`#[cfg(target_os = "windows")]`). | `http` |
| `snapshot.rs` | ~1,060 | `api_workspace`, `build_workspace_snapshot`, `build_workspace_snapshot_for_today` (preserving `#[allow(clippy::type_complexity)]`). | `http`, `state`, `helpers` |
| `routes_vault.rs` | ~420 | `api_bootstrap`, `api_pick_folder` (`#[cfg(target_os = "windows")]` vs Unix), `api_vault_init`, `api_vault_unlock`, `api_vault_lock`, `api_rotate_passphrase`, `api_preferences_get`, `api_preferences_save`. | `http`, `state`, `helpers`, `snapshot` |
| `routes_demo.rs` | ~750 | `api_import_demo_pack`, `api_clear_demo_pack`, visual PDF/PNG builders (`utf16be_pdf_hex`, `pub(super) pdf_ascii_escape`, `build_visual_demo_fapiao_pdf`, `glyph_5x7`, `png_chunk`, `build_demo_receipt_png`, `format_zh_epoch_days`). | `http`, `state`, `helpers`, `snapshot` |
| `routes_import.rs` | ~520 | `MAX_ZIP_IMPORT_ENTRIES`, `import_single_bytes`, `api_import_file`, `api_csv_promote`. | `http`, `state`, `helpers` |
| `routes_manual.rs` | ~490 | `api_manual_entry`. | `http`, `state`, `helpers`, `snapshot` |
| `routes_subscriptions.rs` | ~220 | `api_subscription_save`, `api_subscription_status`. | `http`, `state`, `helpers`, `snapshot` |
| `routes_facts.rs` | ~425 | `api_source_save`, `api_source_reextract`, `api_source_reimburse`, `api_source_delete`, `api_fact_undo`. | `http`, `state`, `helpers`, `snapshot` |
| `routes_evidence.rs` | ~385 | `api_source_raw`, `pub(super) extract_source_text_tuple`, `api_source_text`. | `http`, `state`, `helpers` |
| `routes_redact.rs` | ~55 | `api_source_redact`. | `http`, `state`, `helpers` |
| `routes_ai.rs` | ~170 | `api_ai_config_get`, `merge_ai_config_from_body`, `api_ai_config_save`, `api_ai_test`, `api_source_ai_extract`. | `http`, `state`, `helpers`, `routes_evidence` |
| `routes_export.rs` | ~240 | `api_export_csv`, `build_excel_csv_bytes`, `api_export_package`, `api_export_zip`, `api_verify_package`. | `http`, `state`, `helpers`, `snapshot` |
| `routes_mail.rs` | ~610 | Mail request parsers, IMAP error mapper, `api_mail_accounts`, `api_mail_account_save`, `api_mail_account_delete`, `api_mail_test`, `api_mail_preview`, `api_mail_sync` (preserving lock-release-before-IMAP-I/O). | `http`, `state`, `helpers`, `snapshot` |
| `mod.rs` | ~360 | `pub use state::{DEFAULT_WORKBENCH_PORT, WorkbenchOptions};`, `WorkbenchServer` + `Drop`, `run_standalone`, `run_cli_app`, `open_in_browser`, `ConnSlot`, `serve_loop` (imports `http::REQUEST_DEADLINE`), `handle_connection` (with `req.body.zeroize()` on all 4 exit paths), `dispatch` (routes `GET` static paths strictly via `assets::lookup_static(&req.path)`), `#[cfg(test)] #[path = "tests.rs"] mod wave2b_workbench_tests;`. | all submodules |
| `tests.rs` | ~1,170 | Verbatim 5 inline test bodies (`wave2b_workbench_tests`, preserving exact test filter path `workbench::wave2b_workbench_tests::*`), with explicit test-module imports for std/crate types (`fs`, `BufRead`, `BufReader`, `Read`, `Write`, `BTreeSet`, `PathBuf`, `Instant`, `B64`, `base64::Engine`, `Value`, `crate::engine`, etc.) and the 4 `pub(super)` helpers (`super::helpers::{guess_media_type, normalize_user_amount, parse_csv_provenance}`, `super::routes_demo::pdf_ascii_escape`). | `super::*` |

**Important Path Shift:** Moving `include_str!` from `src/workbench.rs` to `src/workbench/assets.rs` shifts relative paths by one directory: `../app/...` → `../../app/...`, `../web/assets/icon.svg` → `../../web/assets/icon.svg`. Delete `src/workbench.rs` upon creating `src/workbench/mod.rs` (prevents `E0761`).

---

## 4. Domain B — `src/real_extract/` Modularization Plan

### 4.1 Internal Crate API Contract (`crate::real_extract::*` — 100% Preserved)
`src/lib.rs:22` (`mod real_extract;`) stays untouched. `src/real_extract/mod.rs` re-exports all 28 `pub` items:
- **19 externally called items** (clean `pub use`): `REAL_RULES_VERSION`, `REAL_HTML_RULES_VERSION`, `REAL_OCR_RULES_VERSION`, `MAX_REAL_HTML_BYTES`, `MAX_CSV_BYTES`, `SUPPORTED_CURRENCIES`, `ExtractedPromoSchedule`, `ExtractedHints`, `RealCandidate`, `RealBillExtraction`, `normalize_currency`, `normalize_amount_text`, `extract_real_pdf_from_pages`, `extract_real_html`, `extract_real_email_bytes`, `extract_real_text_bytes`, `extract_real_ocr_lines`, `find_money_in_str`, `parse_date_token`.
- **9 test-only / legacy-API `pub` items** (grouped under `#[allow(unused_imports)] pub use ...;` in `mod.rs` so `cargo clippy --lib --bins --locked -- -D warnings` produces zero warnings while keeping 100% API compatibility and `tests.rs` `use super::*;` intact): `RealLine`, `extract_from_lines`, `match_period_line`, `REAL_CSV_RULES_VERSION`, `MAX_CSV_CANDIDATES`, `CsvTransaction`, `CsvExtraction`, `decode_csv_bytes`, `parse_csv_statement`.

### 4.2 Verified 7-Layer Acyclic DAG (`src/real_extract/`, 15 files)

| Layer | File | ~Lines | Contents | Internal Deps |
|---|---|---:|---|---|
| Root | `mod.rs` | ~70 | Submodule declarations + `pub use` re-exports + `#[cfg(test)] mod tests;` | all |
| L0 | `types.rs` | ~150 | Version/limit constants, `SUPPORTED_CURRENCIES`, `ExtractedPromoSchedule`, `ExtractedHints`, `RealCandidate`, `RealBillExtraction`, `RealLine`, `pub(super) DocContext<'a>` | none |
| L0 | `text.rs` | ~170 | `is_cjk_or_fullwidth`, `collapse_cjk_spaces`, `contains_ascii_word`, `strip_label_{ascii,ascii_kv,zh,zh_delimited,zh_strict_colon}`, `strip_prefix_ignore_ascii_case`, `is_implicit_footer_marker`, `clean_hint_value` | none |
| L1 | `money.rs` | ~670 | `normalize_currency`, `normalize_amount_text`, `strip_grouping_sep`, `trim_leading_zeros`, `CURRENCY_SYMBOLS`, `try_parse_money_at`, `find_money_in_str*`, `find_all_money_tokens_in_str`, `infer_yen_currency`, `count_distinct_money_tokens`, `split_prefix_before_money`, `is_pure_money_or_qty`, ISO/suffix/number scanners | `types`, `text` |
| L1 | `dates.rs` | ~430 | `parse_date_token`, `match_period_line`, `strip_period_prefix`, `strip_leading_weekday`, `parse_month_day_with_year`, `parse_english_month`, `format_ymd`, `extract_date_from_title_or_subject`, `find_date_in_str`, `is_future_or_renewal_date_line`, `approx_days_between`, `ymd_to_days` | `text` |
| L2 | `amounts.rs` | ~440 | `document_has_nonzero_amount_due`, `is_empty_or_tax_note`, `match_inline_money_paid_on`, `match_explicit_paid_amount`, `match_total_amount`, `parse_cross_line_amount_value` | `types`, `text`, `money`, `dates` |
| L2 | `promo.rs` | ~470 | Phased promo/trial extraction (`extract_promo_schedule` + 9 helpers) | `types`, `text`, `money`, `dates` |
| L2 | `plan_table.rs` | ~790 | 2D HTML table extraction, flat/pipe tables, Chinese `*类别*商品`, amount-row plan extraction, `should_prefer_plan_candidate`, table/non-item/order-id/header predicates | `types`, `text`, `money`, `dates` |
| L2 | `cycle.rs` | ~205 | `contains_slash_cycle_token`, `detect_cycles_in_text`, `is_promo_or_non_billing_cycle_line`, `infer_billing_cycle` | `types`, `text`, `dates` |
| L2 | `csv_legacy.rs` | ~1,005 | Legacy v1 CSV parser (`CsvTransaction`, `CsvExtraction`, `decode_csv_bytes`, `parse_csv_statement`, helpers; preserves `#[allow(dead_code)]` where needed for `--lib --bins`) | `types`, `money`, `dates` |
| L3 | `account.rs` | ~415 | Email matching, free-webmail & non-customer email filters, `extract_sender_domain`, recipient sentence extractor, `match_account_label_at`, `is_valid_account_label` | `types`, `text`, `money`, `dates`, `plan_table` |
| L4 | `vendor.rs` | ~545 | Sender display/domain brand, title/heading vendor, before-bill-to vendor, postal/boilerplate/processor filters | `types`, `text`, `money`, `dates`, `plan_table`, `account` |
| L5 | `hints.rs` | ~660 | `extract_hints_with_ctx` (retaining local `KNOWN_VENDORS` table verbatim), `collect_non_footer_text` | `types`, `text`, `dates`, `amounts`, `plan_table`, `account`, `vendor`, `cycle`, `promo` |
| L6 | `pipeline.rs` | ~760 | `extract_real_{pdf_from_pages,html,email_bytes,text_bytes,ocr_lines}`, `extract_from_{plain_text,parsed_html_doc,lines,lines_with_ctx}` | `types`, `text`, `money`, `dates`, `amounts`, `account`, `hints` |
| Test | `tests.rs` | ~1,341 | Verbatim 19 unit tests (`use super::*;`, preserving `real_extract::tests::*`) | `super::*` |

Delete `src/real_extract.rs` upon creating `src/real_extract/mod.rs`.

---

## 5. Domain C — `src/redact/` Modularization Plan

### 5.1 Mounting & Engine Compatibility (`src/engine.rs` 1-Line Change)
`src/redact.rs` is mounted inside `src/engine.rs:52-53` (NOT `src/lib.rs`):
```rust
#[path = "redact/mod.rs"]
mod redact;
```
Lines `68–69` of `src/engine.rs` (`pub(crate) use redact::redact_vault_source_in_memory;` and `pub use redact::{redact_template, RedactRequest};`) remain **untouched**. Zero visibility edits are needed for the 4 private `crate::engine` items (`place_output`, `Place`, `open_readonly_unlocked`, `hosted_facts_ok`): child modules under `crate::engine::redact::*` are descendants of `crate::engine` and access them cleanly via explicit `crate::engine::...` paths.

**Shadowing Hazard Avoided:** Because `src/redact/html.rs` defines `redact::html`, child files (`io.rs`, `formats.rs`, `preview.rs`) MUST import sibling engine modules via explicit `crate::engine::html::*` and `crate::engine::csv_ingest::*` (never `super::html::*`).

### 5.2 Acyclic Submodule Map (`src/redact/`, 9 files)

| File | ~Lines | Contents | Internal Deps |
|---|---:|---|---|
| `mod.rs` | ~260 | `pub struct RedactRequest`, `pub fn redact_template`, `pub(crate) fn redact_vault_source_in_memory`, `RedactedPayload`, `redact_loaded`, `redaction_report_body`, `redact_vault_source_in_memory_inner`, `redact_inner`, `format_header`, `#[cfg(test)] mod tests;` | all submodules |
| `core.rs` | ~540 | `REDACTION_RULES_VERSION`, `MAX_REDACT_BYTES`, `InputKind`, `LoadedInput`, `RedactionCounts`, `Redactor` + all methods (preserving exact inline redaction pass order: URL/IP → email → date → currency → 14 identifier matchers), `reject` | `patterns`, `identifiers` |
| `patterns.rs` | ~745 | Placeholder helpers, `replace_case_insensitive`, `skip_inline_spaces`, `ASCII_SENSITIVE_LABELS` (38), `CJK_SENSITIVE_LABELS` (52), `is_sensitive_label*`, `match_url`, `match_ipv4`, `match_email`, `match_date`, `match_currency_amount`, `scan_money_number` | leaf |
| `identifiers.rs` | ~750 | All 14 identifier/card/phone/tax matchers (`match_uuid` through `match_long_number_or_phone`, preserving `#333333` CSS hex guard) + private helpers | `patterns` |
| `io.rs` | ~240 | `check_vault_output`, `check_external_output`, `load_external_source` (stat + `take(MAX + 1)`), `load_vault_source` (in-RAM decryption, immediate `AuthInput`/`VaultCipher` drop), `looks_like_binary_non_text`, `detect_kind`, `write_new` (`open_new_nofollow` + `sync_all` + unlink on error) | `core`, `crate::engine::*` |
| `formats.rs` | ~370 | `redact_email`, `redact_xlsx` (+ 3 helpers), `redact_xml`, `redact_pdf`, `redact_plain_text` | `core`, `patterns`, `html`, `crate::engine::csv_ingest::xlsx::*` |
| `html.rs` | ~460 | `HtmlTableState`, `HtmlCellMode`, `redact_sensitive_html_text`, `is_standalone_inline_sensitive_label`, `redact_html`, `update_html_table_state`, HTML escaping/tag helpers, `sanitize_html_tag` | `core`, `patterns` |
| `preview.rs` | ~610 | `PREVIEW_CSP`, `PREVIEW_CHROME_CSS`, `build_redacted_preview_html`, `wrap_redacted_preview_doc`, `redact_html_visual`, CSS sanitizers, `render_redacted_img_placeholder`, `sanitize_visual_html_tag`, `highlight_placeholders_html` | `core`, `patterns`, `html`, `crate::engine::html::decode_html_bytes` |
| `tests.rs` | ~775 | Verbatim 9 unit tests (`use super::*;`, preserving `engine::redact::tests::*` and `super::super::*` paths; `mod.rs` imports `InputKind`, `LoadedInput`, `Redactor`, `redact_plain_text`, `redact_html`, `build_redacted_preview_html` which it already uses directly — or `tests.rs` imports any extra submodule items explicitly with zero unused warnings) | `super::*` |

Delete `src/redact.rs` upon creating `src/redact/mod.rs`.

---

## 6. Domain D — `app/` Zero-Build Frontend Modularization Plan

### 6.1 Loading Strategy Decision: Compile-Time `include_str!` + `OnceLock<String>` Assembly

We evaluated three zero-build options against SubVault's hard constraints (no npm/bundler, single-binary `include_str!`, WebView2, strict CSP, `Cache-Control: no-store` + `Connection: close` + `MAX_CONCURRENT_CONNS = 32`, Node 20 `node --check` without `package.json`, zero `SESSION_TOKEN`/state global leakage):

- **Rejected — Multiple classic `<script src="/js/...">` tags:** Forces sharing `state` (with plaintext `license_key`, `pendingRecoveryKey`, `mail.tempSecrets`) and `api()` on `window` (security regression), requires error-prone call-site rewrites across circular UI views, and adds ~30 uncached `Connection: close` TCP requests per load against the 32-connection cap.
- **Rejected — Native ES Modules (`<script type="module">`):** Fails `node --check *.js` on Node 20 without `package.json` `"type": "module"`, creates a 20+ request non-keepalive waterfall on every load, introduces `DOMContentLoaded` deferral timing differences, and creates runtime `ReferenceError` risk on circular view imports.
- **Selected — Deterministic Compile-Time Assembly in `src/workbench/assets.rs` (`std::sync::OnceLock<String>`, MSRV 1.70 << 1.88):**
  - Source files live cleanly decomposed in `app/js/*.js` (19 files) + `app/app.js` (~10-line bootstrap tail) = 20 JS entries, and `app/css/*.css` (14 files).
  - `src/workbench/assets.rs` declares explicit ordered tables `JS_MODULES: &[(&str, &str)]` (19 `"js/*.js"` entries followed by `"app.js"` as the final 20th entry) and `CSS_MODULES: &[(&str, &str)]` (14 `"css/*.css"` entries) populated with `include_str!("../../app/...")`, while keeping the pinned `pub(super) fn lookup_static(path: &str) -> Option<(&'static str, &'static [u8])>` interface unchanged.
  - `assets::app_js()` lazily assembles `/app.js` once into `OnceLock<String>`, wrapping `JS_MODULES` inside a single `(() => {\n  "use strict";\n ... })();\n` closure with `/* === app/<name> === */` section banners.
  - `assets::styles_css()` lazily assembles `/styles.css` once into `OnceLock<String>`, concatenating `CSS_MODULES` in **100% exact original cascade order**.
  - **Properties guaranteed:**
    1. **Zero token/secret leakage:** `SESSION_TOKEN`, `state`, and `api()` remain strictly closure-private inside the single IIFE (identical security boundary to pre-refactor `app/app.js`).
    2. **Zero load-order race / zero FOUC / zero extra TCP connections:** `app/index.html` stays 100% untouched (`<link rel="stylesheet" href="/styles.css">`, `<script src="/app.js"></script>`), `/app.js` and `/styles.css` routes stay 100% identical, WebView2 loads identically.
    3. **Backwards-compatible `node --check`:** Keeping `app/app.js` as the thin final `document.addEventListener("DOMContentLoaded", boot);` entry (included last in `JS_MODULES`) means existing `node --check app/app.js` invocations pass, EVERY `app/js/*.js` passes `node --check` individually (zero top-level `return`/`await`), AND CI/verification checks every `.js` under `app/` one by one plus the assembled IIFE (which also catches cross-file duplicate `const`/`let`).
    4. **Zero drift via unit tests in `src/workbench/assets.rs`:** `#[cfg(test)]` tests scan `CARGO_MANIFEST_DIR/app/js` and `CARGO_MANIFEST_DIR/app/css` on disk and assert exact 1:1 membership between `app/js/*.js` on disk and the 19 `js/*` entries of `JS_MODULES`, assert `"app.js"` is the final entry of `JS_MODULES`, assert exact 1:1 membership between `app/css/*.css` on disk and `CSS_MODULES` (zero forgotten orphan files!), assert non-empty assembled payloads and valid IIFE wrapper, and verify exact MIME routing via `lookup_static`.

### 6.2 Exact `app/js/` Module Table (`JS_MODULES` Order — 20 Entries: 19 in `app/js/` + `app/app.js`)

All top-level `const`/`let` bindings stay in strict original evaluation order (lines `996–1077` contain only hoisted `function` declarations with zero `const`/`let` initializers, verified by AST/line scan).

| # | Path | Source Lines (`app/app.js`) | ~Lines | Responsibility |
|---:|---|---|---:|---|
| 1 | `app/js/00-auth-constants.js` | `L3–279` | 277 | `SESSION_TOKEN` init, SVG icons/art, themes, chart palettes, brand presets, currency/FX tables, MIME/ext sets, label maps, `formatCycleLabel` |
| 2 | `app/js/05-state-format.js` | `L280–426` | 147 | `state` object, `$`, `esc`, `brandStyleFor`, money/cents formatters |
| 3 | `app/js/10-fx-prefs.js` | `L427–649` + `L996–1077` | 305 | Offline FX prefs, conversions, vault prefs persistence, FX settings modal |
| 4 | `app/js/15-api-media.js` | `L650–995` + `L1078–1099` | 368 | Item/conflict helpers, toast, `api()`, blob URL lifecycle, authed fetch/download, sandboxed HTML preview loader, image lightbox, base64/text download |
| 5 | `app/js/20-theme-motion.js` | `L1100–1785` | 686 | Theme/View-Transition cycle, privacy blur & sweep, particle/confetti canvas, scramble/countups/stagger, 3D tilt, dock glider, vault door, password tumblers, date/metric/gauge & quick actions |
| 6 | `app/js/25-lobby-workspace.js` | `L1786–2088` | 303 | `boot`, lobby tabs/recent vaults/unlock mode, `resetVaultUiState`, screen switches, `refreshWorkspace`, `navigateTo`, badges, `renderWorkspace`, account dropdown |
| 7 | `app/js/30-subscriptions-model.js` | `L2089–2648` | 560 | 1B cadence & phased-pricing math, `subscriptionOfItem`, `buildAssetGroups`, recurring totals, reimbursement kanban, `filteredItems` |
| 8 | `app/js/35-view-assets.js` | `L2649–3668` | 1,020 | View A Assets pane, context strip, editorial hero, asset cards, filing strips, object gallery |
| 9 | `app/js/36-view-csv-table.js` | `L3669–4061` | 393 | Shared CSV row helpers, CSV workspace, table view, `bindStageActions` |
| 10 | `app/js/40-view-calendar.js` | `L4062–4444` | 383 | View B Calendar & Agenda |
| 11 | `app/js/45-view-insights.js` | `L4445–4944` | 500 | View C Insights, sparkline, scoped vendor folio & cancellation simulator |
| 12 | `app/js/50-view-triage.js` | `L4945–5615` | 671 | View D Quick Triage queue, batch delete, grounded AI assist prefill |
| 13 | `app/js/55-view-security.js` | `L5616–5741` | 126 | View E Security attention & AI assist config UI |
| 14 | `app/js/60-drawer-redact.js` | `L5742–6215` | 474 | Focus trap, drawer open/close/tab switching, interactive redaction reviewer & swipe-to-redact popover, `reextractSource` |
| 15 | `app/js/61-drawer-tabs.js` | `L6216–6931` | 716 | Drawer summary, lifecycle controls, edit form & phased pricing editor, evidence preview, CSV rows, history timeline |
| 16 | `app/js/65-mail-ops.js` | `L6932–7983` | 1,052 | View M Mail presets/state/helpers, mailbox CRUD, test/preview/sync/batch orchestration |
| 17 | `app/js/66-mail-ui.js` | `L7984–8986` | 1,003 | Mail checklist/sync-bar/result renderers, `renderMailPane`, `bindMailPaneEvents` |
| 18 | `app/js/70-modals-import.js` | `L8987–9704` | 718 | Command palette (`Ctrl+K`), manual entry modal, drag-drop hygiene & batch import queue, recovery key modal |
| 19 | `app/js/90-events.js` | `L9705–10508` | 804 | `bindEvents()` global/DOM event wiring |
| 20 | `app/app.js` | `L10509` | ~10 | Thin bootstrap trigger (`document.addEventListener("DOMContentLoaded", boot);`) — keeps legacy `node --check app/app.js` intact |

*(Total: 20 JS slices, max 1,052 lines, 100% verbatim logic.)*

### 6.3 Exact `app/css/` Module Table (`CSS_MODULES` Order — 14 Files, Exact Cascade Preservation)

> **Zero-Regression Cascade Guarantee:** Every CSS file is an **exact contiguous slice** of the original `app/styles.css` in identical source order, keeping all `@media` blocks in their exact original relative positions (`L2147–2182`, `L2748–2756`, `L3558–3567`, `L4148–4157`, `L4837–4844`). Consequently, the assembled `/styles.css` has mathematically identical selector cascade semantics to pre-refactor `app/styles.css`. *(Note for future UI polish outside this pure modularization: `@media (max-width: 1024px/640px)` at original `L2147–2182` currently precedes later base rules for `.kb-board`, `.kb-col`, `.ds-grid`, and `.grid-3`; intentionally left untouched here to preserve 100% zero behavior change.)*

| # | Path | Source Lines (`app/styles.css`) | ~Lines | Responsibility |
|---:|---|---|---:|---|
| 1 | `app/css/00-tokens.css` | `L1–245` | 245 | `:root`, `gallery` / `paper` / `night` theme tokens |
| 2 | `app/css/01-base-overlays.css` | `L246–424` | 179 | Resets, scrollbars, focus, privacy blur, confetti/toast, drop overlay |
| 3 | `app/css/02-primitives.css` | `L425–645` | 221 | Buttons, pills, segments, forms, inputs, chips, tinted-box, cards |
| 4 | `app/css/03-lobby.css` | `L646–817` | 172 | Lobby stage, folio, artifact stack, recent vaults, choice tiles |
| 5 | `app/css/04-shell-masthead.css` | `L818–1040` | 223 | App shell, masthead, vault popover, floating dock, demo banner |
| 6 | `app/css/05-hero-controls.css` | `L1041–1296` | 256 | Editorial hero, signals stack, context strip, collection bar, search/sort |
| 7 | `app/css/06-cards-csv-table.css` | `L1297–1711` | 415 | Asset cards, filing strips, CSV workspace, table view, empty state |
| 8 | `app/css/07-views-cal-ins-triage.css` | `L1712–2013` | 302 | Calendar, agenda, insights, cancellation simulator, triage/security base |
| 9 | `app/css/08-modals-drawer.css` | `L2014–2183` | 170 | Modals, command palette, floating drawer, preview frame, core `@media` |
| 10 | `app/css/09-delight-animations.css` | `L2184–2757` | 574 | Keyframes, view-transitions, privacy sweep, vault door, card tilt/hologram, `prefers-reduced-motion` |
| 11 | `app/css/10-kanban-fx.css` | `L2758–3277` | 520 | Multi-currency hero/FX panel, reimbursement kanban, drawer summary, FX settings modal |
| 12 | `app/css/11-import-triage-lightbox.css` | `L3278–3568` | 291 | Import summary banner, CSV enhancements, triage ergonomics, image lightbox + `@media` |
| 13 | `app/css/12-mail.css` | `L3569–4158` | 590 | View M multi-mailbox IMAP sync UI + `@media` |
| 14 | `app/css/13-enhancements-redact.css` | `L4159–4844` | 686 | Phased subscriptions/radar/lifecycle, scoped insights, mail batch, interactive redaction reviewer & swipe popover + `@media` |

Delete monolithic `app/styles.css` once `app/css/*.css` and `src/workbench/assets.rs` are active.

### 6.4 CI Workflow Alignment
> **Important Node CLI Detail:** `node --check file1.js file2.js` only parses `file1.js` and silently ignores `file2.js` as a script argument; likewise PowerShell `ForEach-Object { node --check ... }` ignores non-zero exit codes unless `$LASTEXITCODE` is explicitly checked.

Update the 4 `node --check app/app.js` steps in `.github/workflows/ci.yml` (`L64`, `L101`) and `.github/workflows/release.yml` (`L50`, `L97`) to iterate **one file per `node --check` invocation** with fail-fast exit handling:
- **Linux (`ci.yml:64`, `release.yml:50`)**:
  ```bash
  for f in app/app.js app/js/*.js; do node --check "$f" || exit 1; done
  ```
- **Windows (`ci.yml:101`, `release.yml:97`)**:
  ```powershell
  Get-ChildItem app/app.js, app/js/*.js | ForEach-Object { node --check $_.FullName; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE } }
  ```

---

## 7. Phase 1 Execution Waves & Mutually Exclusive File Ownership Matrix

To prevent merge conflicts and enable parallel isolated verification (`workspace: "share"`), Phase 1 executes in **two strictly disjoint waves**:

### Wave 1 — Rust Core Modularization (3 Parallel Workers in Isolated `share` Workspaces)

| Worker | Owned Files (Exclusive Write Set) | Forbidden Files | Per-Domain Gate Before Integration |
|---|---|---|---|
| `worker-extract` | Delete `src/real_extract.rs`; Create `src/real_extract/{mod,types,text,money,dates,amounts,promo,plan_table,cycle,csv_legacy,account,vendor,hints,pipeline,tests}.rs` | Everything else (`src/lib.rs` untouched) | `RUSTFLAGS="-D warnings" cargo check --lib --bins --locked` + `cargo test --locked --lib real_extract -- --test-threads=1` + `cargo test --locked --test real_bills --test pdf_bill -- --test-threads=1` |
| `worker-redact` | Delete `src/redact.rs`; Create `src/redact/{mod,core,patterns,identifiers,io,formats,html,preview,tests}.rs`; Edit `src/engine.rs:52` ONLY (`#[path = "redact/mod.rs"]`) | Everything else | `RUSTFLAGS="-D warnings" cargo check --lib --bins --locked` + `cargo test --locked --lib redact -- --test-threads=1` + `cargo test --locked --test redact -- --test-threads=1` |
| `worker-workbench` | Delete `src/workbench.rs`; Create `src/workbench/{mod,assets,http,state,helpers,snapshot,routes_vault,routes_demo,routes_import,routes_manual,routes_subscriptions,routes_facts,routes_evidence,routes_redact,routes_ai,routes_export,routes_mail,tests}.rs` (Wave 1 `assets.rs` exposes pinned `pub(super) fn lookup_static(path: &str) -> Option<(&'static str, &'static [u8])>` backed by `include_str!("../../app/{index.html,styles.css,app.js}")` and `../../web/assets/icon.svg`, and `mod.rs` calls `assets::lookup_static(&req.path)` exclusively) | Everything else (`app/`, `src/lib.rs`, `desktop/` untouched) | `RUSTFLAGS="-D warnings" cargo check --lib --bins --locked` + `cargo test --locked --lib workbench -- --test-threads=1` + `cargo test --locked --test workbench_e2e --test mail_sync_e2e -- --test-threads=1` + `cargo check --manifest-path desktop/Cargo.toml --target-dir target --locked` |

Coordinator integrates each Wave 1 domain sequentially into the main working copy and verifies tests pass after each integration step.

### Wave 2 — Frontend Zero-Build Modularization (Single Worker After Wave 1 Green)

| Worker | Owned Files (Exclusive Write Set) | Forbidden Files | Per-Domain Gate |
|---|---|---|---|
| `worker-frontend` | Replace `app/app.js` with thin bootstrap + Create `app/js/*.js` (19 files); Delete `app/styles.css` + Create `app/css/*.css` (14 files); Update `src/workbench/assets.rs` (assembly + drift-guard unit tests); Update `.github/workflows/{ci,release}.yml` JS syntax-check lines | `app/index.html`, `src/workbench/{http,state,mod,routes_*}.rs`, `web/`, `desktop/` | `node --check` on every `.js` under `app/` + Node check on assembled IIFE + `cargo test --locked --lib workbench --test workbench_e2e -- --test-threads=1` + `cargo check --manifest-path desktop/Cargo.toml --target-dir target --locked` |

---

## 8. Phase 2 Independent Verification & Logical Git Commit Plan

Before any `git commit`, an independent read-only Verifier audits the entire working tree against this contract and runs all mandatory acceptance gates:

1. `cargo test --locked --lib --test windows_native --test format6_crypto --test mail_sync_e2e --test import_benchmark --test redact --test real_bills --test workbench_e2e --test pdf_bill --test verify_package --test review_sheet --test review_snapshot -- --test-threads=1`
2. `cargo check --manifest-path desktop/Cargo.toml --target-dir target --locked`
3. `RUSTFLAGS="-D warnings" cargo check --lib --bins --locked` (zero compiler warnings)
4. `node scripts/test-web.mjs`
5. `python synthetic/generate_corpus.py --check`
6. `node --check` on **every** `.js` file under `app/` (plus assembled `/app.js` IIFE syntax verification)
7. Security & regression audit: loopback bind, 256-bit constant-time `X-SubVault-Token`, `Host`/`Origin`/`Sec-Fetch-Site`/CSP, `Zeroizing` + `req.body.zeroize()`, lock ordering, zero plaintext temp files, zero `window` token leakage, zero circular module coupling, exact public API parity.

### Planned Local `git commit` Splits (NO `git push`, NO `git tag`)
1. `docs(refactor): add modularization architecture contract` (`docs/REFACTOR_MODULARIZATION.md`)
2. `refactor(real_extract): split monolithic extractor into layered submodules` (`src/real_extract/`)
3. `refactor(redact): decompose PII redaction engine into domain submodules` (`src/redact/`, `src/engine.rs`)
4. `refactor(workbench): modularize loopback workbench server by domain` (`src/workbench/`)
5. `refactor(app): modularize zero-build workbench frontend assets` (`app/`, `src/workbench/assets.rs`, `.github/workflows/`)
