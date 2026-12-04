# SubVault Roadmap — Path to `v0.1.0`

SubVault avoids premature version bumps during pre-release development. The six milestones below complete the **`v0.1.0`** local-first release while preserving the frozen Format 1–4 preservation contract in [`docs/SPEC-zh.md`](./SPEC-zh.md).

---

## Completed `v0.1.0` Milestones

### Milestone 1: Local Preservation Core (Formats 1–4) & Pure-Static Web Demo
- [x] Linux `ext4` single-writer preservation (`flock`, SQLite 3.46 WAL `synchronous=FULL`, `renameat2(RENAME_NOREPLACE)` + parent fd `fsync`, 15 honest exit codes `0`–`21`).
- [x] Isolated Formats 1–4 (`fragment`, constrained static `html`, append-only `correct`/`undo`, `export`, `review`, standalone `verify-package`).
- [x] Pure-static Web Demo (`web/`) with preloaded synthetic corpus, SHA-256 deduplication audit, masked account attribution, `.zip` offline exit, and `Open Native Export` verifier.
- [x] GitHub Actions CI (`ci.yml`), GitHub Pages (`pages.yml`), tag release (`release.yml`), and Linux portable packager (`scripts/package-release.sh`).

### Milestone 2: Format 5 Native Text-PDF Preservation & Extraction (`subvault pdf`)
- [x] Pure-Rust bounded-memory PDF content-stream parser (`src/pdf_parse.rs`, `/FlateDecode` decompression-bomb caps, 1-based `pdf_page` locators).
- [x] Isolated Format 5 vault accepting both `subvault pdf` and `subvault html` while keeping Formats 1–4 unmigrated, verified across synthetic PDFs, encrypted PDFs, and fake renamed files.
- [x] Real binary `.pdf` hashing/dedup in Web Demo (`web/pdf.js`) and bidirectional Format 5 Rust CLI ↔ Web interop checks.

### Milestone 3: Native Windows Platform Wiring & CI Matrix
- [x] Native Windows locking (`CreateFileW` + `LockFileEx`), 128-bit `FileIdInfo` path identity (case-insensitive aliases, `..`, NTFS junctions), atomic no-replace directory publishing (`FileRenameInfo`), `BCryptGenRandom`, UNC/network-share refusal, and Windows SQLite URI normalization.
- [x] Added `windows-latest` CI/release jobs and Windows portable packager (`scripts/package-release-windows.ps1`).

### Milestone 4: At-Rest Encryption, Real-Data Format 6 & PII Redaction
- [x] Dedicated non-synthetic Format 6 (`subvault init --format 6 --protection passphrase|os-disk`, `SUBVAULT_VAULT` banner) isolated from disposable Formats 1–5.
- [x] Pure-Rust envelope encryption (`src/crypto.rs`: `Argon2id` + `HKDF-SHA256` + `XChaCha20-Poly1305`) for objects, staging, journals, and sensitive SQLite columns, plus keyed `HMAC-SHA256` dedup, offline `SVRK-...` recovery keys, `subvault rotate-passphrase`, `EXIT_AUTH = 22`, raw-secret CLI refusal, and mandatory `--acknowledge-plaintext yes` on encrypted `export`.
- [x] Local-only `subvault redact` (`src/redact.rs`) for external files and vault sources with zero-plaintext disk scans and AEAD tamper/swap proofs (`tests/format6_crypto.rs`, `tests/redact.rs`).

### Milestone 5: Multi-Format Static Extraction, Local Workbench & Desktop Shell
- [x] Bilingual Format 6 static extraction (`src/pdf_parse.rs`, `src/html_dom.rs`, `src/mime.rs`, `src/xlsx.rs`, `src/statement.rs`, `src/real_extract.rs`): `/ObjStm` + PNG predictors + `/ToUnicode` CMaps + Form XObjects + row-clustered PDFs, Chinese e-fapiao `.xml`, HTML5-resilient static email receipts (`UTF-8`/`GB18030`/`UTF-16`), `.eml`/`.mhtml` packages, and schema-driven `.csv` / `.xlsx` statements (Alipay, WeChat Pay, global bank/card, PayPal, Stripe) across 13 currencies.
- [x] Encrypted user annotations (`subvault annotate`), `subvault reextract`, and auditable manual entry (`subvault record-fact`, multi-currency `correct`/`undo`, `clear_period`).
- [x] Single-binary local workbench (`subvault-app` / `subvault app`, `src/workbench.rs`, embedded `app/`) and standalone Windows WebView2 desktop shell (`desktop/`, `scripts/package-desktop-windows.ps1`) with loopback `127.0.0.1` + 256-bit `X-SubVault-Token` + Host/Origin/CSP guards + in-memory `Zeroizing` DEK & `.zip` export.

### Milestone 6: Subscription Plans, Phased Pricing, Unified Currency Analytics & Multi-Mailbox IMAP (`v0.1.0` Ready)
- [x] First-class `subscriptions` & `subscription_price_phases` tables (`src/subscriptions.rs`, AEAD-encrypted in Format 6 passphrase mode): custom cadences, auto-renew vs. prepaid passes, trial/promo/regular/scheduled phases, Day-0 & inclusive month-end renewal math, 12-month forward cashflow projection, personal share splits, one-click lifecycle actions, and proactive 7/14-day Radar alerts (`integrity_error`, `trial_expiring`, `promo_stepup`, `upcoming_renewal`).
- [x] Vault-persisted offline FX & analytics preferences (`GET`/`POST /api/preferences`): normalized primary-currency headlines across Overview, Calendar, subscription-scoped Insights (`排除已报销` filter), and 12-month phased Cancellation Simulator, while preserving exact original currencies in raw evidence and exports.
- [x] Protocol-level read-only multi-mailbox IMAP sync (`src/mail_imap.rs`, `EXAMINE` + `BODY.PEEK[...]`, `rustls` TLS, HTTP/SOCKS5 proxy, 10 provider presets including honest Outlook/M365 OAuth2 notice, batch sync across mailboxes, 409 duplicate guard, PDF attachment extraction, CLI `mail-accounts` & `sync-mail --all`).
- [x] Offline Windows WinRT OCR (`src/ocr.rs`, `Windows.Media.Ocr` + `Windows.Data.Pdf`, clean no-op fallback on non-Windows), deterministic pure-Rust non-bill email classifier & triage batch cleanup (`src/classifier.rs`), optional source-grounded AI assist (`src/ai_assist.rs`, off by default, loopback or explicitly authorized HTTPS), auto-extracted phased promo pricing, and interactive visual HTML redaction preview.
- [x] Verified natively on Windows (171 unit & integration tests passing across 12 suites including `mail_sync_e2e` and `import_benchmark`, plus `desktop/` check in CI), Linux (`x86_64-unknown-linux-gnu`, 28 integration suites in CI), and bidirectional CLI↔Web interop (`scripts/test-web.mjs`).
