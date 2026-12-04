# SubVault v0.1.0 Release Notes

First public local-first release of SubVault: an encrypted Format 6 vault core, bilingual static bill & statement extractors, first-class subscription plans with phased promo/trial pricing, optional read-only multi-mailbox IMAP sync, the single-binary `subvault-app` local workbench, and a native Windows WebView2 desktop shell.

## Highlights

1. **Local Graphical Workbench (`subvault-app` / `subvault app`) & Windows Desktop App (`desktop/`)**
   - Runs strictly on loopback (`127.0.0.1`) with a 256-bit `X-SubVault-Token`, `Host`/`Origin`/`Sec-Fetch-Site` and CSP guards, sandboxed HTML preview, and in-memory `Zeroizing` keys. *(The graphical UI is Simplified Chinese; the `subvault` CLI and static Web Demo are English.)*
   - **Evidence vs. Plan Separation:** Raw files stay untouched under SHA-256 custody while user-declared subscription plans track custom cadences (`weekly` through `biennial` and `custom`), auto-renew vs. prepaid passes, manual or auto-extracted multi-phase promo/trial schedules, personal share splits, and one-click pause/cancel lifecycle controls.
   - **Unified Currency View:** Vault-persisted offline reference FX rates (default `CNY`, editable across 13 currencies) normalize Overview, Calendar, subscription-scoped Insights, and the 12-month phased Cancellation Simulator, while Drawer raw evidence and exports always keep exact original currencies.
   - **Proactive Radar & Integrity Honesty:** Surfaces 7-day trial expirations, 14-day promo price step-ups, 7-day upcoming renewals, unexpected price hikes, hardware warranties, pending reimbursements, and real SHA-256 `object_intact` failures.
   - **Native Windows Wrapper:** Build a single-file WebView2 `SubVault.exe` via `scripts/package-desktop-windows.ps1` with synced light/dark titlebars and built-in `--self-test`.

2. **Multi-Format Static Extraction & Optional Local Multi-Mailbox IMAP Sync**
   - **Pure-Rust Local Extractors & Offline Windows OCR:** Parse bilingual PDF invoices (`/ObjStm`, PNG predictors, `/ToUnicode` Chinese CMaps, Form XObjects, UTF-16BE), Chinese e-fapiao `.xml`, HTML5-resilient static email receipts (`UTF-8`/`GB18030`/`UTF-16`), `.eml`/`.mhtml` packages, and Alipay, WeChat Pay, PayPal, Stripe, or bank `.csv` / `.xlsx` statements across 13 currencies. On Windows, built-in offline WinRT OCR (`Windows.Media.Ocr` + `Windows.Data.Pdf`) extracts text from receipt images and scanned PDFs using installed Windows OCR language packs (clean no-op fallback on non-Windows).
   - **Local Non-Bill Classifier & Optional Grounded AI Assist:** A deterministic pure-Rust bilingual classifier flags likely non-bill emails (OTP/security, newsletters, shipping) in IMAP preview and Quick Triage batch cleanup while keeping ambiguous items `uncertain`. Optional AI assist (disabled by default) connects to local loopback OpenAI-compatible servers or explicitly opted-in HTTPS endpoints, verifying suggestions against source/OCR text before pre-filling workbench forms.
   - **Multi-Mailbox Read-Only IMAP:** Pull bills directly from your machine using app passwords (`EXAMINE` and `BODY.PEEK[...]` only, `rustls` TLS, HTTP/SOCKS5 proxy support, 8 MiB message cap). Ships with 10 provider presets (Gmail, QQ Mail, 163, 126, iCloud, Tencent Exmail, Ali Exmail, Fastmail, Custom IMAP, plus OAuth2 guidance for Outlook/M365), sequential batch sync across enabled mailboxes, automatic PDF attachment extraction, and CLI `subvault mail-accounts` / `subvault sync-mail --all`.

3. **Format 6 Encrypted Vault & Verifiable Offline Exit (`subvault` CLI)**
   - **At-Rest Encryption:** Format 6 (`subvault init --format 6 --protection passphrase|os-disk`) stays isolated from synthetic Formats 1–5. `passphrase` mode encrypts objects, staging, journals, and sensitive SQLite columns (including plans, preferences, and mailbox credentials) with `Argon2id` + `HKDF-SHA256` + `XChaCha20-Poly1305` (`PRAGMA secure_delete = ON`), offline `SVRK-...` recovery keys, and `subvault rotate-passphrase`.
   - **Verifiable Exit & Redaction:** Export formula-safe Excel `.csv` ledgers, 100% in-memory `.zip` exit packs, or standalone directories verified via `subvault verify-package`, and strip PII before sharing broken bill layouts via the workbench's interactive visual HTML redaction preview or CLI `subvault redact`.

4. **Pure-Static Web Demo (`web/`) & Cross-Platform Verification**
   - Explore the 12-file synthetic corpus in any browser with real binary `.pdf` hashing (`web/pdf.js`), in-browser `.zip` exit packs (`web/zip.js`), and `Open Native Export` verification against native CLI exports.
   - Verified across Linux and Windows (171 passing unit & integration tests across 12 Windows-compatible suites including `mail_sync_e2e` and `import_benchmark`, plus `desktop/` verification and 28 total integration suites in CI).

---

## Portable Bundle Assets

| Asset | Contents |
| --- | --- |
| `subvault-v0.1.0-linux-x86_64.zip` | Portable Linux x86_64 `subvault-app` workbench + `bin/subvault` CLI, static Web Demo (`web/`), T0 synthetic corpus, `run-demo.sh`, docs & licenses |
| `subvault-v0.1.0-linux-x86_64.tar.gz` | Same Linux portable bundle in `.tar.gz` format |
| `subvault-v0.1.0-windows-x86_64.zip` | Portable Windows x86_64 `subvault-app.exe` workbench + `bin/subvault.exe` CLI, static Web Demo (`web/`), T0 synthetic corpus, `run-demo.ps1`, docs & licenses |
| `subvault-v0.1.0-web-demo.zip` | Pure-static Web Demo files ready for any static host or offline folder |
| `SHA256SUMS.txt` | SHA-256 checksums for all release archives |

### Verify & Launch

**Linux:**
```bash
sha256sum --ignore-missing -c SHA256SUMS.txt
unzip subvault-v0.1.0-linux-x86_64.zip
cd subvault-v0.1.0-linux-x86_64
./subvault-app         # Launch local graphical workbench
./run-demo.sh cli      # End-to-end Format 5 PDF/HTML/export/verify CLI walkthrough
./run-demo.sh web      # Serve pure-static Web Demo at http://127.0.0.1:4173
```

**Windows:**
- Verify checksum against `SHA256SUMS.txt`, unzip `subvault-v0.1.0-windows-x86_64.zip`, and double-click `subvault-app.exe` (or run `.\run-demo.ps1 -Mode cli` / `.\run-demo.ps1 -Mode web`). To build the standalone single-file WebView2 desktop app from source, run `pwsh -File scripts/package-desktop-windows.ps1`.
