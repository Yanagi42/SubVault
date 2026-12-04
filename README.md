# SubVault

**English** · [简体中文](./README.zh-CN.md)

**Keep every subscription plan, promo price jump, invoice PDF, warranty, and software license in one encrypted local vault.**

SubVault combines SHA-256 original file custody with first-class subscription tracking, phased promo/trial pricing, unified currency analytics, offline Windows WinRT OCR, and optional read-only multi-mailbox IMAP sync. Everything runs locally on your machine by default with no cloud server, bank login, or inbox OAuth token.

[![CI](https://github.com/Yanagi42/SubVault/actions/workflows/ci.yml/badge.svg)](https://github.com/Yanagi42/SubVault/actions/workflows/ci.yml)
[![Deploy Demo](https://github.com/Yanagi42/SubVault/actions/workflows/pages.yml/badge.svg)](https://github.com/Yanagi42/SubVault/actions/workflows/pages.yml)
![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange)
![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)
![Storage](https://img.shields.io/badge/storage-SQLite%20WAL%20%2B%20SHA--256%20%2B%20XChaCha20--Poly1305-047857)

**[Try the Static Web Demo](https://yanagi42.github.io/SubVault/)** · **[Releases](https://github.com/Yanagi42/SubVault/releases)** · **[Release Notes](./RELEASE_NOTES.md)** · **[Changelog](./CHANGELOG.md)** · **[Roadmap](./docs/ROADMAP.md)** · **[Preservation Spec (中文)](./docs/SPEC-zh.md)** · **[Security](./SECURITY.md)**

> **Language note:** The `subvault-app` graphical workbench UI is in **Simplified Chinese** and parses both **English and Chinese** receipts, e-fapiao, and bank/Alipay/WeChat statements. The `subvault` CLI and static `web/` demo are in English.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./docs/screenshots/workbench-night.png">
    <source media="(prefers-color-scheme: light)" srcset="./docs/screenshots/workbench-gallery.png">
    <img alt="SubVault local workbench overview" src="./docs/screenshots/workbench-gallery.png" width="100%">
  </picture>
  <sub>Local encrypted workbench (<code>subvault-app</code>) with unified base-currency burn, proactive renewal &amp; promo radar, and mixed asset cards · View full size: <a href="./docs/screenshots/workbench-gallery.png">Light</a> · <a href="./docs/screenshots/workbench-night.png">Dark</a></sub>
</p>

## What SubVault Does

Typical subscription apps either ask for bank/email OAuth credentials and discard your receipts, or leave you juggling spreadsheets that break on multi-currency bills and short-term discounts. SubVault keeps raw evidence immutable while letting you model how your plans actually renew.

### 1. Evidence Custody Separated from Subscription Plans
Raw PDFs, emails, statements, and screenshots live untouched in content-addressed storage (`objects/obj_<id>`), verified by SHA-256 and encrypted with `Argon2id` + `HKDF-SHA256` + `XChaCha20-Poly1305` in Format 6 passphrase vaults. Re-importing renamed duplicates reuses the existing object via keyed HMAC-SHA256 without doubling spend or overwriting edits.

Subscription plans sit in their own encrypted tables (`subscriptions` and `subscription_price_phases`), linked to their supporting receipts:
- **Real cadences & renewal control:** Weekly, monthly, quarterly, semi-annual, yearly, biennial, or custom (`every N days/weeks/months/years`), with explicit `auto_renew` vs. prepaid passes, personal share splits for shared plans, commitment dates, and one-click `pause` / `cancel` controls.
- **Phased promo & trial pricing:** Model introductory deals manually or let SubVault auto-extract promo-to-regular step-ups (such as 3 months at ¥15/mo stepping up to ¥45/mo, Apple Subscription Confirmed promos, and Google Play receipts) into subscription schedules on import or re-extract without overwriting human edits. SubVault projects exact future 12-month cashflow, flags step-up dates on the calendar, suppresses false price-hike alerts on planned transitions, and still catches unexpected hikes or undeclared `$0` trial conversions.
- **Proactive Radar:** Surfaces 7-day trial expirations, 14-day promo price step-ups, 7-day upcoming renewals, unexpected price hikes, hardware warranties, pending reimbursements, and real SHA-256 integrity failures.

### 2. Unified Currency Analytics Without Altering Original Receipts
Every vault stores its own encrypted base currency (default `CNY`) and editable offline reference rates across 13 currencies (`CNY`, `USD`, `EUR`, `GBP`, `JPY`, `HKD`, `CAD`, `AUD`, `SGD`, `TWD`, `KRW`, `CHF`, `TRY`). Overview totals, Calendar projections, subscription-scoped Insights (with an "exclude reimbursed" toggle so one-off hardware purchases do not distort recurring trends), and the 12-month Cancellation Simulator normalize into one readable headline with an expandable original-currency breakdown. Raw receipts in the Evidence Drawer and every exported file always stay in exact original currencies.

### 3. Local Multi-Format Parsing, Offline Windows OCR, Classifier & Read-Only IMAP
Pure-Rust static extractors run locally with bounded memory and no embedded browser or JavaScript engine:
- **Documents & emails:** Bilingual PDF invoices (`/ObjStm`, PNG/TIFF predictors, `/ToUnicode` Chinese CMaps, Form XObjects, UTF-16BE), Chinese electronic invoices (数电票 `.xml`), HTML5-resilient static email receipts (`UTF-8` / `GB18030` / `UTF-16`), and `.eml` / `.mhtml` packages (including Thunderbird headers and Apple/Google Play promo receipts).
- **Offline Windows OCR (`src/ocr.rs`):** On Windows, built-in WinRT APIs (`Windows.Media.Ocr` + `Windows.Data.Pdf`, zero bundled model weights, 8 MiB input cap, up to 8 PDF pages by default) recognize bilingual text in receipt screenshots/images (`.png`, `.jpg`, `.jpeg`, `.webp`, `.bmp`, `.gif`, `.tiff`) and scanned text-less PDFs using installed Windows OCR language packs, with CJK/numeric bounding-box line reconstruction. Non-Windows builds compile cleanly as a no-op fallback, preserving scanned files intact for Quick Triage manual entry.
- **Statements:** Structural `.csv` and `.xlsx` statement parser for Alipay, WeChat Pay, PayPal, Stripe, and global bank/card exports, promoting selected rows into ledger items without adopting refunds or closed orders as paid spend.
- **Optional multi-mailbox IMAP sync & local non-bill classifier:** Connect personal and work mailboxes directly from your machine using app passwords. The client is protocol-level read-only (`EXAMINE` and `BODY.PEEK[...]` only, `rustls` TLS, HTTP `CONNECT` and SOCKS5/SOCKS5h proxy support, 8 MiB per-message cap) and ships with 10 provider presets (Gmail, QQ Mail, 163, 126, iCloud, Tencent Exmail, Ali Exmail, Fastmail, Custom IMAP, plus OAuth2 guidance for Outlook/M365), sequential batch sync across mailboxes, automatic PDF attachment extraction, and CLI `subvault sync-mail --all`. A deterministic pure-Rust bilingual classifier (`src/classifier.rs`, `<1 ms`, biased toward high bill recall) flags likely non-bill emails (OTP/security alerts, newsletters, shipping/social notices) in IMAP preview and Quick Triage batch cleanup without silently dropping ambiguous bills.
- **Optional grounded AI assist (`src/ai_assist.rs`, off by default):** For tricky receipt layouts, you can opt in to an OpenAI-compatible `/v1/chat/completions` endpoint — local loopback servers (`127.0.0.1` / `localhost` / `[::1]`, e.g., Ollama, LM Studio, `llama.cpp`) work with zero external network traffic, while remote endpoints require both explicit opt-in (`allow_remote = true`) and verified HTTPS (`rustls`, with API keys AEAD-encrypted in vault preferences). AI suggestions are never silently committed as facts: extracted amounts, step-up prices, and dates are verified against the source/OCR text (`grounding`) before pre-filling the workbench form for human review.

### 4. Verifiable Offline Exit, Interactive PII Redaction & Native Windows App
Run the single-binary `subvault-app` browser workbench on `127.0.0.1`, or build the single-file native Windows WebView2 app (`desktop/`, `SubVault.exe`). Export formula-safe Excel `.csv` ledgers or self-contained `.zip`/directory exit packs (`records.json`, `facts.csv`, `manifest.json`, `originals/`) that anyone can verify offline via `subvault verify-package`. When a receipt layout fails to parse, strip personal identifiers locally via the workbench's interactive visual HTML redaction preview (with click/swipe-to-redact term hiding) or CLI `subvault redact` before sharing a template.

## Inside the Workbench

<table>
  <tr>
    <td width="50%">
      <a href="./docs/screenshots/workbench-calendar.png"><img src="./docs/screenshots/workbench-calendar.png" alt="Phased renewal calendar with price step-up marker" width="100%"></a>
      <br><strong>Phased Renewal Calendar</strong> — Monthly billing timeline projecting promo-to-regular step-ups (<code>↑ ¥45.00</code>) with a normalized base-currency footer.
    </td>
    <td width="50%">
      <a href="./docs/screenshots/workbench-insights.png"><img src="./docs/screenshots/workbench-insights.png" alt="Subscription-scoped unified currency insights" width="100%"></a>
      <br><strong>Scoped Insights &amp; Cancellation Simulator</strong> — Subscription-focused charts undistorted by hardware purchases, plus true 12-month phased savings estimates.
    </td>
  </tr>
  <tr>
    <td width="50%">
      <a href="./docs/screenshots/workbench-drawer.png"><img src="./docs/screenshots/workbench-drawer.png" alt="Evidence drawer with inline PDF preview and SHA-256 check" width="100%"></a>
      <br><strong>Evidence Drawer &amp; Original Custody</strong> — Inline PDF, HTML, and image verification with SHA-256 status, optional invoice coverage period, and append-only revision history.
    </td>
    <td width="50%">
      <a href="./docs/screenshots/workbench-mail.png"><img src="./docs/screenshots/workbench-mail.png" alt="Multi-mailbox read-only IMAP sync" width="100%"></a>
      <br><strong>Multi-Mailbox Read-Only IMAP</strong> — Configure personal and work mailboxes with default labels, preview matches, extract PDF attachments, and batch-sync in one pass.
    </td>
  </tr>
</table>

<details>
<summary>Pure-Static Browser Demo Screenshots (<code>web/</code>, synthetic T0 corpus)</summary>

<table>
  <tr>
    <td width="50%">
      <a href="./docs/screenshots/ledger-overview.png"><img src="./docs/screenshots/ledger-overview.png" alt="Static Web Demo ledger overview" width="100%"></a>
      <br><strong>In-Browser Ledger &amp; PDF Hashing</strong>
    </td>
    <td width="50%">
      <a href="./docs/screenshots/dedup-and-audit.png"><img src="./docs/screenshots/dedup-and-audit.png" alt="Static Web Demo dedup and conflict audit" width="100%"></a>
      <br><strong>SHA-256 Dedup &amp; Conflict Audit</strong>
    </td>
  </tr>
</table>

</details>

## Architecture

```mermaid
flowchart LR
    subgraph Inputs["Local Inputs"]
        I1["PDF & E-Fapiao XML"]
        I2["HTML, EML & MHTML Receipts"]
        I3["CSV & XLSX Statements"]
        I4["Read-Only IMAP (EXAMINE / PEEK)"]
        I5["Screenshots & Manual Plans"]
    end

    subgraph Core["Rust Vault Core (src/)"]
        L["Single-Writer Lock<br/>flock / LockFileEx + Journal"]
        C["Format 6 Envelope Crypto<br/>Argon2id + HKDF-SHA256 + XChaCha20-Poly1305"]
        O["Content-Addressed Store<br/>objects/obj_* (SHA-256 / HMAC Dedup)"]
        E["Pure-Rust Extractors & Classifier<br/>PDF / XML / HTML / MIME / CSV / XLSX · WinRT OCR (Win) · Opt-In Grounded AI"]
        D["SQLite 3.46 WAL Ledger<br/>sources · facts · decisions · subscriptions · prefs"]
    end

    subgraph Surfaces["Local Interfaces & Exit"]
        A["subvault-app + Windows WebView2 (desktop/)<br/>127.0.0.1 + 256-bit Token + Strict CSP"]
        X["CLI & Offline Exit<br/>export · verify-package · review · redact · sync-mail"]
        W["Static Web Demo (web/)<br/>Synthetic Corpus · In-Browser SHA-256 & ZIP"]
    end

    Inputs --> L --> C --> O
    C --> D
    O --> E --> D
    D --> A
    D --> X
    Inputs -. "Synthetic mirror" .-> W
```

## Quick Start

### 1. Run the Local Workbench (`subvault-app`)
Download a portable archive from **[Releases](https://github.com/Yanagi42/SubVault/releases)** or build from source (`cargo build --release --locked`), then launch:
- **Windows:** double-click `subvault-app.exe` (or run `.\target\release\subvault-app.exe`)
- **Linux:** `./subvault-app` (or `./target/release/subvault-app`)
- **Via CLI:** `subvault app`

Inside the workbench you can create an encrypted Format 6 vault (with an offline `SVRK-...` recovery key) or an OS-disk-encrypted vault, load the built-in **Demo Pack** to explore and clear it in one click, drop folders of receipts or statements, connect read-only IMAP mailboxes, and export verifiable backups.

### 2. Build the Native Windows Desktop App (`desktop/`)
To package the embedded workbench into a single standalone Windows WebView2 executable (`dist\SubVault.exe`) and run its headless self-test:
```powershell
pwsh -File scripts/package-desktop-windows.ps1
# Pass -InstallToDesktop to also copy SubVault.exe to your Desktop
```

### 3. Try the Static Web Demo (Zero Install)
Open **[https://yanagi42.github.io/SubVault/](https://yanagi42.github.io/SubVault/)** to test SHA-256 duplicate detection, inline `correct`/`undo`, native CLI export verification (`Open Native Export`), and browser `.zip` exit downloads against the 12-file synthetic corpus.

### 4. Build & Test from Source

**Prerequisites:** Rust `1.88+`, Python `3`, Node.js `20+` (for Web Demo & interop tests), and `sqlite3` + `gcc` on Linux.

**Linux:**
```bash
python3 synthetic/generate_corpus.py --check
SUBVAULT_GIT_SHA=$(git rev-parse HEAD) cargo build --release --locked
SUBVAULT_GIT_SHA=$(git rev-parse HEAD) cargo test --locked -- --test-threads=1
node --check app/app.js && node scripts/test-web.mjs
```

**Windows (`pwsh`):**
```powershell
python synthetic/generate_corpus.py --check
$env:SUBVAULT_GIT_SHA = (git rev-parse HEAD)
cargo build --release --locked
cargo test --locked --lib --test windows_native --test format6_crypto --test mail_sync_e2e --test import_benchmark --test redact --test real_bills --test workbench_e2e --test pdf_bill --test verify_package --test review_sheet --test review_snapshot -- --test-threads=1
cargo check --manifest-path desktop/Cargo.toml --locked
node --check app/app.js; node scripts/test-web.mjs
```

**Portable Release Bundles:**
```bash
# Linux x86_64
bash scripts/package-release.sh

# Windows x86_64 (pwsh)
pwsh -File scripts/package-release-windows.ps1
```

### 5. Native CLI Walkthrough

```bash
# 1. Initialize an encrypted Format 6 vault (secrets are accepted via file/stdin/env, never raw flags)
./target/release/subvault init \
  --vault /tmp/my-vault --format 6 --protection passphrase \
  --passphrase-file ./passphrase.txt --recovery-key-out /tmp/recovery-key.txt

# 2. Import receipts or statements (`pdf`, `html`, `csv`, `xlsx`, or `sync-mail --all`)
./target/release/subvault pdf \
  --vault /tmp/my-vault --command-id cmd-pdf-1 \
  --source ./synthetic/corpus/originals/v-2026-09-receipt.pdf \
  --passphrase-file ./passphrase.txt

# 3. Export a SHA-256 verifiable offline exit pack and verify it independently
./target/release/subvault export \
  --vault /tmp/my-vault --out /tmp/my-export-pack \
  --acknowledge-plaintext yes --passphrase-file ./passphrase.txt
./target/release/subvault verify-package --package /tmp/my-export-pack

# 4. Generate a lock-consistent review sheet or strip PII from a receipt template
./target/release/subvault review --vault /tmp/my-vault --out /tmp/review.txt \
  --package /tmp/my-export-pack --passphrase-file ./passphrase.txt
./target/release/subvault redact --vault /tmp/my-vault --source-id <src_id> \
  --out /tmp/redacted.txt --redact-term "MyName" --passphrase-file ./passphrase.txt
```

*(Prefer OS full-disk encryption? Use `--format 6 --protection os-disk`. Run `subvault mail-accounts` and `subvault sync-mail --all` to inspect or sync saved IMAP accounts from the CLI.)*

## Repository Layout

| Path | Purpose |
| --- | --- |
| `src/` | Rust vault core: SQLite WAL store, Format 6 AEAD crypto (`crypto.rs`), subscription & phased pricing engine (`subscriptions.rs`), pure-Rust PDF/HTML DOM/MIME/XML/CSV/XLSX extractors, offline Windows WinRT OCR (`ocr.rs`), local non-bill classifier (`classifier.rs`), optional source-grounded AI assist (`ai_assist.rs`), read-only IMAP4rev1 client (`mail_imap.rs`), append-only decision chain, offline exit/verify/review/redact, and loopback `subvault-app` server |
| `app/` | Embedded local workbench frontend (`index.html`, `styles.css`, `app.js`) served on `127.0.0.1` by `subvault-app` |
| `desktop/` | Native Windows WebView2 single-file desktop wrapper (`tao` + `wry`, synced titlebar theme, `--self-test`) |
| `tests/` | 28 integration suites (Format 1–6 isolation, AEAD encryption & tamper tests, multi-account IMAP sync, bilingual bills, workbench E2E, PII redaction, crash/fault hooks, Linux `renameat2`, Windows `LockFileEx`/`FileIdInfo`) |
| `web/` | Pure-static Web Demo (`index.html`, `app.js`, `engine.js`, `demo-data.js`, `pdf.js`, `zip.js`, `styles.css`) |
| `synthetic/` | Deterministic T0 corpus generator and verification fixtures |
| `scripts/` | Portable & desktop packagers (`package-release.sh`, `package-release-windows.ps1`, `package-desktop-windows.ps1`), Web/CLI interop tests (`test-web.mjs`), and screenshot automation |
| `docs/` | High-DPI screenshots (`docs/screenshots/`), release roadmap (`docs/ROADMAP.md`), and frozen Format 1–4 Linux preservation spec (`docs/SPEC-zh.md`) |

## Verified Guarantees & Boundaries (`v0.1.0`)

- **Encryption & Isolation:** Format 6 (`SUBVAULT_VAULT`, `real_data_import=available`) stays strictly isolated from synthetic test Formats 1–5. Passphrase vaults encrypt `objects/`, `staging/`, `journal/`, and sensitive SQLite columns (including plans, preferences, and IMAP credentials) with `Argon2id` + `HKDF-SHA256` + `XChaCha20-Poly1305`, enable `PRAGMA secure_delete = ON`, keep the DEK in `Zeroizing` memory, and build `.zip` exit packs in memory without writing temp plaintext.
- **Loopback Security:** `subvault-app` binds strictly to `127.0.0.1`, enforces a 256-bit `X-SubVault-Token`, checks `Host`/`Origin`/`Sec-Fetch-Site` and CSP headers, sandboxes HTML receipt previews, and neutralizes Excel CSV formula prefixes.
- **Cross-Platform Verification:** Tested natively on **Windows** (171 passing unit & integration tests across 12 suites including `mail_sync_e2e` and `import_benchmark`, `LockFileEx`, 128-bit `FileIdInfo`, atomic `FileRenameInfo`, UNC refusal, plus `desktop/` check in Windows CI) and **Linux (`x86_64-unknown-linux-gnu`)** (`flock`, `renameat2(RENAME_NOREPLACE)`, parent fd `fsync`, all 28 integration suites in CI).
- **Explicit Boundaries in `v0.1.0`:** No bank/card API integration, no OAuth2 inbox connectors (Outlook/M365 accounts that disable app passwords require manual `.eml`/PDF import for now), offline OCR relies on Windows WinRT APIs (Windows-only, requires installed Windows OCR language packs; Linux/non-Windows platforms preserve scanned images and text-less PDFs intact for Quick Triage manual entry), optional AI assist is disabled by default (loopback models stay local; remote HTTPS endpoints require explicit opt-in and never auto-commit ungrounded facts), and no cloud sync server.

See [`docs/SPEC-zh.md`](./docs/SPEC-zh.md) for the frozen Format 1–4 preservation contract (exit codes `0`–`21`) and [`docs/ROADMAP.md`](./docs/ROADMAP.md) for Formats 5–6 (`EXIT_AUTH = 22`), Windows support, and workbench milestones.

## License

Dual-licensed under either the **MIT License** ([`LICENSE-MIT`](./LICENSE-MIT)) or **Apache License, Version 2.0** ([`LICENSE-APACHE`](./LICENSE-APACHE)), at your option. Contributions intentionally submitted for inclusion in SubVault are dual-licensed under the same terms.
