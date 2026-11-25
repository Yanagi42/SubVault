//! End-to-End Verification & Security Audit for Read-Only Mail Sync (`tests/mail_sync_e2e.rs`).
//!
//! Covers:
//! 1. Strictly read-only IMAP4rev1 command audit (only CAPABILITY / ID / LOGIN / LIST /
//!    EXAMINE / UID SEARCH / UID FETCH ... BODY.PEEK[...] / LOGOUT).
//! 2. Gmail App Password whitespace normalization, Modified UTF-7 Chinese folder (`账单` <-> `&jSZTVQ-`),
//!    Gmail `X-GM-RAW` search, `BODYSTRUCTURE` PDF badge detection, HTTP CONNECT proxy (with Basic auth),
//!    SOCKS5 proxy (with RFC 1929 auth + ATYP 0x03 domain-name verification), and non-loopback plain-TCP refusal.
//! 3. Full Workbench HTTP API flow (`/api/mail/accounts/save`, `/api/mail/accounts`, `/api/mail/test`,
//!    `/api/mail/preview`, `/api/mail/sync`), `.eml` + embedded PDF attachment extraction, incremental
//!    `already_synced` dedup, human-edit preservation on re-sync, and `save_secret: false` + `temp_secret`.
//! 4. Encrypted Format 6 at-rest disk audit (0 plaintext leaks of email, host, App Password, proxy URL,
//!    mailbox name, or subject) + export / verify-package / Excel CSV zero-secret exclusion.
//! 5. CLI `subvault sync-mail --dry-run` and strict refusal of raw `--mail-secret` CLI arguments.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde_json::{json, Value};

use subvault::mail_imap::{
    fetch_messages, preview_messages, test_connection_and_list, MailConnectConfig,
    MailPreviewRequest,
};
use subvault::workbench::{WorkbenchOptions, WorkbenchServer};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

const EXPECTED_SECRET_RAW: &str = "abcd 1234 efgh 5678";
const EXPECTED_SECRET_NORM: &str = "abcd1234efgh5678";
const CHINESE_FOLDER_NAME: &str = "账单";
const CHINESE_FOLDER_MUTF7: &str = "&jSZTVQ-";

fn minimal_openai_pdf() -> Vec<u8> {
    let stream = b"\
BT /F1 14 Tf 1 0 0 1 50 740 Tm (Receipt) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 715 Tm (From: OpenAI, LLC) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 700 Tm (Date paid: October 5, 2026) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 685 Tm (Bill to: alice.mail.secret@example.test) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 655 Tm (Plan: ChatGPT Plus Monthly) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 635 Tm (Amount paid: $20.00) Tj ET\n";
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let o1 = pdf.len();
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    let o2 = pdf.len();
    pdf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
    let o3 = pdf.len();
    pdf.extend_from_slice(
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>\nendobj\n",
    );
    let o4 = pdf.len();
    pdf.extend_from_slice(format!("4 0 obj\n<< /Length {} >>\nstream\n", stream.len()).as_bytes());
    pdf.extend_from_slice(stream);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");
    let o5 = pdf.len();
    pdf.extend_from_slice(
        b"5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
    );
    let xref = pdf.len();
    pdf.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
    for off in [o1, o2, o3, o4, o5] {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    pdf
}

fn fixture_google_one_eml() -> Vec<u8> {
    let html = r#"<!doctype html><html><head><meta charset="utf-8"><title>您的 Google Play 订单收据 - Google One</title></head><body>
<p>发件人：Google Play &lt;googleplay-noreply@google.com&gt;</p>
<p>谢谢。您在 Google Play 上订阅的 Google One 已续订。</p>
<table>
  <tr><td><div>订单号：</div></td><td><div>GPA.3341-9900-1122-33445</div></td></tr>
  <tr><td><div>订单日期：</div></td><td><div>2026年10月15日</div></td></tr>
  <tr><td><div>你的账号：</div></td><td><div>alice.mail.secret@example.test</div></td></tr>
</table>
<table>
  <tr><th>商品</th><th>价格</th></tr>
  <tr><td><div>2 TB（Google One）(Google One)</div><div>Google LLC</div></td><td><div>US$9.99/月</div></td></tr>
  <tr><td><div>总计（内含相关税费）</div></td><td><div>US$9.99/月</div></td></tr>
</table>
</body></html>"#;
    format!(
        "From: Google Play <googleplay-noreply@google.com>\r\n\
         To: alice.mail.secret@example.test\r\n\
         Date: Thu, 15 Oct 2026 08:30:00 +0800\r\n\
         Subject: =?UTF-8?B?{}?=\r\n\
         Message-ID: <g1-receipt-20261015@google.example>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: text/html; charset=\"utf-8\"\r\n\r\n\
         {html}\r\n",
        B64.encode("您的 Google Play 订单收据".as_bytes())
    )
    .into_bytes()
}

fn fixture_openai_pdf_eml() -> Vec<u8> {
    let pdf_b64 = B64.encode(minimal_openai_pdf());
    format!(
        "From: OpenAI Billing <invoice@openai.example>\r\n\
         To: alice.mail.secret@example.test\r\n\
         Date: Mon, 05 Oct 2026 10:00:00 +0000\r\n\
         Subject: Your OpenAI receipt #2026-1005\r\n\
         Message-ID: <openai-receipt-20261005@openai.example>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"==MIXED_MAIL_102==\"\r\n\r\n\
         --==MIXED_MAIL_102==\r\n\
         Content-Type: text/html; charset=\"utf-8\"\r\n\r\n\
         <html><body><h1>Receipt from OpenAI, LLC</h1>\
         <p>Date paid: Oct 5, 2026</p>\
         <p>Your receipt PDF is attached.</p>\
         </body></html>\r\n\
         --==MIXED_MAIL_102==\r\n\
         Content-Type: application/pdf; name=\"openai-invoice-2026-10.pdf\"\r\n\
         Content-Disposition: attachment; filename=\"openai-invoice-2026-10.pdf\"\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n\
         {pdf_b64}\r\n\
         --==MIXED_MAIL_102==--\r\n"
    )
    .into_bytes()
}

// ============================================================================
// Loopback Mock IMAP4rev1 Server with Strict Read-Only Command Recording
// ============================================================================

#[derive(Default, Debug)]
struct MockImapAudit {
    commands: Vec<String>,
    examined_mailboxes: Vec<String>,
    saw_xgmraw: bool,
    login_secret_matched: bool,
}

impl MockImapAudit {
    fn assert_strictly_readonly(&self) {
        assert!(
            !self.commands.is_empty(),
            "expected at least one IMAP command"
        );
        for cmd in &self.commands {
            let up = cmd.to_ascii_uppercase();
            let allowed = up.starts_with("CAPABILITY")
                || up.starts_with("ID ")
                || up == "ID"
                || up.starts_with("LOGIN ")
                || up.starts_with("LIST ")
                || up.starts_with("EXAMINE ")
                || up.starts_with("UID SEARCH")
                || up.starts_with("UID FETCH")
                || up == "LOGOUT";
            assert!(
                allowed,
                "NON-ALLOWLISTED IMAP COMMAND SENT: {cmd:?} (all: {:?})",
                self.commands
            );
            for forbidden in [
                "SELECT ", "STORE ", "EXPUNGE", "DELETE ", "APPEND ", "COPY ", "MOVE ", "CREATE ",
                "RENAME ",
            ] {
                assert!(
                    !up.starts_with(forbidden),
                    "FORBIDDEN MUTATING IMAP COMMAND: {cmd:?}"
                );
            }
            if up.starts_with("UID FETCH") {
                let is_size_only = up.contains("RFC822.SIZE") && !up.contains("BODY");
                let is_peek = up.contains("BODY.PEEK[");
                assert!(
                    is_size_only || is_peek,
                    "UID FETCH MUST USE BODY.PEEK[...] OR SIZE-ONLY: {cmd:?}"
                );
                // Ensure no non-PEEK `BODY[` appears anywhere in the FETCH command
                let without_peek = up.replace("BODY.PEEK[", "");
                assert!(
                    !without_peek.contains("BODY["),
                    "NON-PEEK BODY[...] DETECTED IN FETCH: {cmd:?}"
                );
            }
        }
    }
}

struct MockImapServer {
    addr: SocketAddr,
    audit: Arc<Mutex<MockImapAudit>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockImapServer {
    fn start(expected_secret: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let audit = Arc::new(Mutex::new(MockImapAudit::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let eml_101 = Arc::new(fixture_google_one_eml());
        let eml_102 = Arc::new(fixture_openai_pdf_eml());

        let audit_bg = Arc::clone(&audit);
        let stop_bg = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let a = Arc::clone(&audit_bg);
                        let e101 = Arc::clone(&eml_101);
                        let e102 = Arc::clone(&eml_102);
                        thread::spawn(move || {
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                            handle_imap_conn(stream, expected_secret, a, &e101, &e102);
                        });
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            addr,
            audit,
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for MockImapServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(self.addr);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// Reads a single IMAP command including any RFC 3501 synchronizing literals `{N}\r\n`.
fn read_imap_command(
    reader: &mut BufReader<TcpStream>,
    writer: &mut TcpStream,
) -> Option<(String, String, Vec<Vec<u8>>)> {
    let mut line = String::new();
    let n = reader.read_line(&mut line).ok()?;
    if n == 0 {
        return None;
    }
    let trimmed = line.trim_end_matches(['\r', '\n']).to_string();
    let mut literals: Vec<Vec<u8>> = Vec::new();
    let mut full_text = trimmed.clone();

    let mut cur = trimmed;
    while let Some(lit_len) = parse_trailing_literal_len(&cur) {
        writer.write_all(b"+ go ahead\r\n").ok()?;
        writer.flush().ok()?;
        let mut buf = vec![0u8; lit_len];
        reader.read_exact(&mut buf).ok()?;
        literals.push(buf);

        let mut cont = String::new();
        let cn = reader.read_line(&mut cont).ok()?;
        if cn == 0 {
            break;
        }
        cur = cont.trim_end_matches(['\r', '\n']).to_string();
        if !cur.is_empty() {
            full_text.push(' ');
            full_text.push_str(&cur);
        }
    }

    let mut parts = full_text.splitn(2, ' ');
    let tag = parts.next().unwrap_or("").to_string();
    let rest = parts.next().unwrap_or("").to_string();
    Some((tag, rest, literals))
}

fn parse_trailing_literal_len(line: &str) -> Option<usize> {
    let rest = line.strip_suffix('}')?;
    let brace = rest.rfind('{')?;
    let digits = rest[brace + 1..].trim_end_matches('+');
    digits.parse::<usize>().ok()
}

fn handle_imap_conn(
    stream: TcpStream,
    expected_secret: &str,
    audit: Arc<Mutex<MockImapAudit>>,
    eml_101: &[u8],
    eml_102: &[u8],
) {
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    if writer
        .write_all(b"* OK [CAPABILITY IMAP4rev1 AUTH=PLAIN ID] Mock SubVault IMAP ready\r\n")
        .is_err()
    {
        return;
    }
    let _ = writer.flush();

    while let Some((tag, rest, literals)) = read_imap_command(&mut reader, &mut writer) {
        let up = rest.to_ascii_uppercase();
        // Record command verb/args without ever storing secret literal bytes
        {
            let mut guard = audit.lock().unwrap();
            let logged = if up.starts_with("LOGIN") {
                "LOGIN <redacted>".to_string()
            } else {
                rest.clone()
            };
            guard.commands.push(logged);
        }

        if up.starts_with("CAPABILITY") {
            let _ = writer.write_all(
                format!(
                    "* CAPABILITY IMAP4rev1 X-GM-EXT-1 ID\r\n{tag} OK CAPABILITY completed\r\n"
                )
                .as_bytes(),
            );
        } else if up.starts_with("LOGIN") {
            let secret_ok = literals
                .get(1)
                .map(|b| b.as_slice() == expected_secret.as_bytes())
                .unwrap_or(false)
                || rest.contains(expected_secret);
            if secret_ok {
                audit.lock().unwrap().login_secret_matched = true;
                let _ = writer.write_all(
                    format!("{tag} OK [CAPABILITY IMAP4rev1 X-GM-EXT-1 ID] Authenticated\r\n")
                        .as_bytes(),
                );
            } else {
                let _ = writer.write_all(
                    format!("{tag} NO [AUTHENTICATIONFAILED] Invalid credentials\r\n").as_bytes(),
                );
            }
        } else if up.starts_with("ID") {
            let _ = writer.write_all(format!("* ID NIL\r\n{tag} OK ID completed\r\n").as_bytes());
        } else if up.starts_with("LIST") {
            let resp = format!(
                "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n\
                 * LIST (\\HasNoChildren \\All) \"/\" \"[Gmail]/All Mail\"\r\n\
                 * LIST (\\HasNoChildren) \"/\" \"{CHINESE_FOLDER_MUTF7}\"\r\n\
                 {tag} OK LIST completed\r\n"
            );
            let _ = writer.write_all(resp.as_bytes());
        } else if up.starts_with("EXAMINE ") {
            let mb = rest["EXAMINE ".len()..]
                .trim()
                .trim_matches('"')
                .to_string();
            audit.lock().unwrap().examined_mailboxes.push(mb);
            let resp = format!(
                "* 2 EXISTS\r\n\
                 * OK [UIDVALIDITY 42001] UIDs valid\r\n\
                 {tag} OK [READ-ONLY] EXAMINE completed\r\n"
            );
            let _ = writer.write_all(resp.as_bytes());
        } else if up.starts_with("UID SEARCH") {
            if up.contains("X-GM-RAW") {
                audit.lock().unwrap().saw_xgmraw = true;
            }
            let _ = writer.write_all(
                format!("* SEARCH 101 102\r\n{tag} OK UID SEARCH completed\r\n").as_bytes(),
            );
        } else if up.starts_with("UID FETCH") {
            if up.contains("BODY.PEEK[HEADER.FIELDS") {
                let h101 = format!(
                    "From: Google Play <googleplay-noreply@google.com>\r\n\
                     Subject: =?UTF-8?B?{}?=\r\n\
                     Date: Thu, 15 Oct 2026 08:30:00 +0800\r\n\
                     Message-ID: <g1-receipt-20261015@google.example>\r\n\r\n",
                    B64.encode("您的 Google Play 订单收据".as_bytes())
                );
                let h102 = "\
From: OpenAI Billing <invoice@openai.example>\r\n\
Subject: Your OpenAI receipt #2026-1005\r\n\
Date: Mon, 05 Oct 2026 10:00:00 +0000\r\n\
Message-ID: <openai-receipt-20261005@openai.example>\r\n\r\n";
                let resp = format!(
                    "* 1 FETCH (UID 101 RFC822.SIZE {} INTERNALDATE \"15-Oct-2026 08:30:00 +0800\" \
                     BODYSTRUCTURE (\"TEXT\" \"HTML\" (\"CHARSET\" \"UTF-8\") NIL NIL \"8BIT\" {} 20) \
                     BODY[HEADER.FIELDS (FROM SUBJECT DATE MESSAGE-ID)] {{{}}}\r\n{h101})\r\n\
                     * 2 FETCH (UID 102 RFC822.SIZE {} INTERNALDATE \"05-Oct-2026 10:00:00 +0000\" \
                     BODYSTRUCTURE ((\"TEXT\" \"HTML\" (\"CHARSET\" \"UTF-8\") NIL NIL \"7BIT\" 200 5)\
                     (\"APPLICATION\" \"PDF\" (\"NAME\" \"openai-invoice-2026-10.pdf\") NIL NIL \"BASE64\" 1200) \"MIXED\") \
                     BODY[HEADER.FIELDS (FROM SUBJECT DATE MESSAGE-ID)] {{{}}}\r\n{h102})\r\n\
                     {tag} OK UID FETCH completed\r\n",
                    eml_101.len(),
                    eml_101.len(),
                    h101.len(),
                    eml_102.len(),
                    h102.len()
                );
                let _ = writer.write_all(resp.as_bytes());
            } else if up.contains("BODY.PEEK[]") {
                let want_101 =
                    rest.contains(" 101 ") || rest.contains("101,") || rest.contains(",101");
                let want_102 =
                    rest.contains(" 102 ") || rest.contains("102,") || rest.contains(",102");
                if want_101 {
                    let head = format!("* 1 FETCH (UID 101 BODY[] {{{}}}\r\n", eml_101.len());
                    let _ = writer.write_all(head.as_bytes());
                    let _ = writer.write_all(eml_101);
                    let _ = writer.write_all(b")\r\n");
                }
                if want_102 {
                    let head = format!("* 2 FETCH (UID 102 BODY[] {{{}}}\r\n", eml_102.len());
                    let _ = writer.write_all(head.as_bytes());
                    let _ = writer.write_all(eml_102);
                    let _ = writer.write_all(b")\r\n");
                }
                let _ = writer.write_all(format!("{tag} OK UID FETCH completed\r\n").as_bytes());
            } else {
                // Size pre-check: UID FETCH ... (UID RFC822.SIZE)
                let resp = format!(
                    "* 1 FETCH (UID 101 RFC822.SIZE {})\r\n\
                     * 2 FETCH (UID 102 RFC822.SIZE {})\r\n\
                     {tag} OK UID FETCH completed\r\n",
                    eml_101.len(),
                    eml_102.len()
                );
                let _ = writer.write_all(resp.as_bytes());
            }
        } else if up == "LOGOUT" {
            let _ = writer.write_all(
                format!("* BYE Mock IMAP logging out\r\n{tag} OK LOGOUT\r\n").as_bytes(),
            );
            let _ = writer.flush();
            break;
        } else {
            let _ = writer.write_all(format!("{tag} BAD Unsupported command\r\n").as_bytes());
        }
        let _ = writer.flush();
    }
}

// ============================================================================
// Loopback Mock HTTP CONNECT Proxy & Mock SOCKS5 Proxy (with ATYP 0x03 audit)
// ============================================================================

fn relay_bidirectional(a: TcpStream, b: TcpStream) {
    let Ok(mut a_r) = a.try_clone() else { return };
    let Ok(mut b_w) = b.try_clone() else { return };
    let mut b_r = b;
    let mut a_w = a;
    let t1 = thread::spawn(move || {
        let _ = std::io::copy(&mut a_r, &mut b_w);
        let _ = b_w.shutdown(std::net::Shutdown::Write);
    });
    let _ = std::io::copy(&mut b_r, &mut a_w);
    let _ = a_w.shutdown(std::net::Shutdown::Write);
    let _ = t1.join();
}

#[derive(Default, Debug)]
struct HttpProxyAudit {
    targets: Vec<String>,
    saw_basic_auth: bool,
}

struct MockHttpProxy {
    addr: SocketAddr,
    audit: Arc<Mutex<HttpProxyAudit>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockHttpProxy {
    fn start(expected_auth_b64: Option<&'static str>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let audit = Arc::new(Mutex::new(HttpProxyAudit::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let audit_bg = Arc::clone(&audit);
        let stop_bg = Arc::clone(&stop);

        let handle = thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut client, _)) => {
                        let a = Arc::clone(&audit_bg);
                        thread::spawn(move || {
                            let _ = client.set_nonblocking(false);
                            let _ = client.set_read_timeout(Some(Duration::from_secs(5)));
                            let _ = client.set_write_timeout(Some(Duration::from_secs(5)));
                            let mut buf = Vec::new();
                            let mut b = [0u8; 1];
                            while client.read_exact(&mut b).is_ok() {
                                buf.push(b[0]);
                                if buf.ends_with(b"\r\n\r\n") || buf.len() > 8192 {
                                    break;
                                }
                            }
                            let req = String::from_utf8_lossy(&buf);
                            let first = req.lines().next().unwrap_or("");
                            let mut parts = first.split_whitespace();
                            if parts.next() != Some("CONNECT") {
                                let _ =
                                    client.write_all(b"HTTP/1.1 405 Method Not Allowed\r\n\r\n");
                                return;
                            }
                            let target = parts.next().unwrap_or("").to_string();
                            if let Some(expected) = expected_auth_b64 {
                                let expected_hdr = format!("Proxy-Authorization: Basic {expected}");
                                let ok = req
                                    .lines()
                                    .any(|l| l.trim().eq_ignore_ascii_case(&expected_hdr));
                                if !ok {
                                    let _ = client
                                        .write_all(b"HTTP/1.1 407 Proxy Auth Required\r\n\r\n");
                                    return;
                                }
                                a.lock().unwrap().saw_basic_auth = true;
                            }
                            a.lock().unwrap().targets.push(target.clone());
                            if let Ok(upstream) = TcpStream::connect(&target) {
                                let _ = client
                                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n");
                                let _ = client.flush();
                                relay_bidirectional(client, upstream);
                            } else {
                                let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n");
                            }
                        });
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            addr,
            audit,
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for MockHttpProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(self.addr);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[derive(Default, Debug)]
struct Socks5Audit {
    saw_auth_user: Option<String>,
    atyp_seen: Vec<u8>,
    domains_seen: Vec<String>,
}

struct MockSocks5Proxy {
    addr: SocketAddr,
    audit: Arc<Mutex<Socks5Audit>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockSocks5Proxy {
    fn start(require_user: Option<(&'static str, &'static str)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let audit = Arc::new(Mutex::new(Socks5Audit::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let audit_bg = Arc::clone(&audit);
        let stop_bg = Arc::clone(&stop);

        let handle = thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut client, _)) => {
                        let a = Arc::clone(&audit_bg);
                        thread::spawn(move || {
                            let _ = client.set_nonblocking(false);
                            let _ = client.set_read_timeout(Some(Duration::from_secs(5)));
                            let _ = client.set_write_timeout(Some(Duration::from_secs(5)));
                            let mut hdr = [0u8; 2];
                            if client.read_exact(&mut hdr).is_err() || hdr[0] != 0x05 {
                                return;
                            }
                            let mut methods = vec![0u8; hdr[1] as usize];
                            if client.read_exact(&mut methods).is_err() {
                                return;
                            }
                            if let Some((exp_u, exp_p)) = require_user {
                                if !methods.contains(&0x02) {
                                    let _ = client.write_all(&[0x05, 0xFF]);
                                    return;
                                }
                                let _ = client.write_all(&[0x05, 0x02]);
                                let mut a_hdr = [0u8; 2];
                                if client.read_exact(&mut a_hdr).is_err() {
                                    return;
                                }
                                let mut u = vec![0u8; a_hdr[1] as usize];
                                if client.read_exact(&mut u).is_err() {
                                    return;
                                }
                                let mut plen = [0u8; 1];
                                if client.read_exact(&mut plen).is_err() {
                                    return;
                                }
                                let mut p = vec![0u8; plen[0] as usize];
                                if client.read_exact(&mut p).is_err() {
                                    return;
                                }
                                if u == exp_u.as_bytes() && p == exp_p.as_bytes() {
                                    a.lock().unwrap().saw_auth_user =
                                        Some(String::from_utf8_lossy(&u).into_owned());
                                    let _ = client.write_all(&[0x01, 0x00]);
                                } else {
                                    let _ = client.write_all(&[0x01, 0x01]);
                                    return;
                                }
                            } else {
                                let _ = client.write_all(&[0x05, 0x00]);
                            }

                            let mut req = [0u8; 4];
                            if client.read_exact(&mut req).is_err()
                                || req[0] != 0x05
                                || req[1] != 0x01
                            {
                                return;
                            }
                            let atyp = req[3];
                            a.lock().unwrap().atyp_seen.push(atyp);
                            let target_host = match atyp {
                                0x01 => {
                                    let mut ip = [0u8; 4];
                                    if client.read_exact(&mut ip).is_err() {
                                        return;
                                    }
                                    format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])
                                }
                                0x03 => {
                                    let mut dlen = [0u8; 1];
                                    if client.read_exact(&mut dlen).is_err() {
                                        return;
                                    }
                                    let mut dom = vec![0u8; dlen[0] as usize];
                                    if client.read_exact(&mut dom).is_err() {
                                        return;
                                    }
                                    let s = String::from_utf8_lossy(&dom).into_owned();
                                    a.lock().unwrap().domains_seen.push(s.clone());
                                    s
                                }
                                _ => return,
                            };
                            let mut port_b = [0u8; 2];
                            if client.read_exact(&mut port_b).is_err() {
                                return;
                            }
                            let port = u16::from_be_bytes(port_b);

                            if atyp == 0x03 && target_host.ends_with(".invalid") {
                                // Domain ATYP 0x03 verified cleanly without touching external DNS!
                                let _ =
                                    client.write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0]);
                                return;
                            }

                            if let Ok(upstream) = TcpStream::connect((target_host.as_str(), port)) {
                                let _ =
                                    client.write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0]);
                                let _ = client.flush();
                                relay_bidirectional(client, upstream);
                            } else {
                                let _ =
                                    client.write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0]);
                            }
                        });
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            addr,
            audit,
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for MockSocks5Proxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(self.addr);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

// ============================================================================
// Workbench HTTP + Disk Leak Helpers
// ============================================================================

fn wb_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    token: &str,
    body: Option<&[u8]>,
) -> (u16, Vec<u8>) {
    let mut stream = TcpStream::connect(addr).unwrap();
    let payload = body.unwrap_or(&[]);
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-SubVault-Token: {token}\r\n",
        addr.port()
    );
    if !payload.is_empty() {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    req.push_str("Connection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).unwrap();
    if !payload.is_empty() {
        stream.write_all(payload).unwrap();
    }
    stream.flush().unwrap();

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("valid HTTP response");
    let head = String::from_utf8_lossy(&raw[..sep]);
    let status: u16 = head
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (status, raw[sep + 4..].to_vec())
}

fn wb_json(
    addr: SocketAddr,
    method: &str,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let bytes = body.map(|v| serde_json::to_vec(&v).unwrap());
    let (status, resp) = wb_http(addr, method, path, token, bytes.as_deref());
    let parsed: Value = serde_json::from_slice(&resp).unwrap_or_else(|e| {
        panic!(
            "HTTP {status} non-JSON response ({e}): {}",
            String::from_utf8_lossy(&resp)
        )
    });
    (status, parsed)
}

fn scan_dir_for_plaintext(dir: &Path, needles: &[&str]) -> Vec<String> {
    let mut hits = Vec::new();
    fn walk(dir: &Path, needles: &[&str], hits: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk(&p, needles, hits);
            } else if p.is_file() {
                let bytes = fs::read(&p).unwrap_or_default();
                let lossy = String::from_utf8_lossy(&bytes);
                for needle in needles {
                    if lossy.contains(needle) {
                        hits.push(format!("{} contains {:?}", p.display(), needle));
                    }
                }
            }
        }
    }
    walk(dir, needles, &mut hits);
    hits
}

fn exec_cli(args: &[&str]) -> (i32, Value) {
    let rep = subvault::execute(args.iter().map(|s| (*s).to_string()).collect());
    (rep.code, rep.body)
}

// ============================================================================
// Test 1: IMAP Core Security, Modified UTF-7, X-GM-RAW, Proxies & Plain Refusal
// ============================================================================

#[test]
fn imap_core_readonly_utf7_xgmraw_proxies_and_non_loopback_plain_refusal() {
    let imap = MockImapServer::start(EXPECTED_SECRET_NORM);
    let http_proxy = MockHttpProxy::start(Some("cHJveHl1c2VyOnByb3h5cGFzcw==")); // proxyuser:proxypass
    let socks5_proxy = MockSocks5Proxy::start(Some(("suser", "spass")));

    // 1. Direct loopback connect with Gmail spaced App Password -> decodes Modified UTF-7 `账单`
    let base_cfg = MailConnectConfig {
        provider: "gmail".into(),
        host: "127.0.0.1".into(),
        port: imap.addr.port(),
        username: "vault.secret.gmail@example.test".into(),
        secret: EXPECTED_SECRET_RAW.into(),
        proxy_url: None,
        allow_insecure_loopback_plain: true,
    };

    // Debug redaction audit
    let dbg_cfg = format!("{base_cfg:?}");
    assert!(
        !dbg_cfg.contains(EXPECTED_SECRET_RAW) && !dbg_cfg.contains(EXPECTED_SECRET_NORM),
        "MailConnectConfig Debug leaked secret: {dbg_cfg}"
    );

    let test_res = test_connection_and_list(&base_cfg).expect("direct test_connection_and_list");
    assert!(test_res.has_gmail_ext);
    assert!(test_res.mailboxes.iter().any(|m| m.name == "INBOX"));
    assert!(test_res
        .mailboxes
        .iter()
        .any(|m| m.name == "[Gmail]/All Mail" && m.is_gmail_all));
    assert!(
        test_res
            .mailboxes
            .iter()
            .any(|m| m.name == CHINESE_FOLDER_NAME && m.selectable),
        "expected decoded Chinese folder `账单`, got {:?}",
        test_res.mailboxes
    );

    // 2. Preview Chinese folder `账单` with X-GM-RAW query -> verifies EXAMINE "&jSZTVQ-", X-GM-RAW & PDF badge
    let prev = preview_messages(
        &base_cfg,
        &MailPreviewRequest {
            mailbox: CHINESE_FOLDER_NAME.into(),
            since_days: Some(90),
            search_query: Some("receipt OR 账单".into()),
            max_items: 50,
        },
    )
    .expect("preview Chinese folder");
    assert_eq!(prev.uidvalidity, 42001);
    assert_eq!(prev.items.len(), 2);
    let item_101 = prev.items.iter().find(|i| i.uid == 101).unwrap();
    let item_102 = prev.items.iter().find(|i| i.uid == 102).unwrap();
    assert!(!item_101.has_pdf_attachment);
    assert!(item_102.has_pdf_attachment);
    assert!(item_101.subject.contains("Google Play"));

    {
        let audit = imap.audit.lock().unwrap();
        assert!(audit.login_secret_matched, "Gmail space stripping failed");
        assert!(audit.saw_xgmraw, "expected X-GM-RAW search on wire");
        assert!(
            audit
                .examined_mailboxes
                .iter()
                .any(|m| m == CHINESE_FOLDER_MUTF7),
            "expected Modified UTF-7 EXAMINE {CHINESE_FOLDER_MUTF7}, saw {:?}",
            audit.examined_mailboxes
        );
    }

    // 3. Fetch raw EML and verify FetchedMessage Debug does not dump email body
    let (uv, fetched) = fetch_messages(&base_cfg, CHINESE_FOLDER_NAME, &[101, 102]).unwrap();
    assert_eq!(uv, 42001);
    assert_eq!(fetched.len(), 2);
    let m101 = fetched[0].as_ref().unwrap();
    let dbg_msg = format!("{m101:?}");
    assert!(!dbg_msg.contains("alice.mail.secret@example.test"));

    // 4. HTTP CONNECT proxy with Basic Auth
    let mut http_cfg = base_cfg.clone();
    http_cfg.proxy_url = Some(format!(
        "http://proxyuser:proxypass@127.0.0.1:{}",
        http_proxy.addr.port()
    ));
    let dbg_http = format!("{http_cfg:?}");
    assert!(
        !dbg_http.contains("proxypass"),
        "proxy password leaked in Debug: {dbg_http}"
    );
    let res_http = test_connection_and_list(&http_cfg).expect("HTTP CONNECT proxy IMAP");
    assert!(res_http
        .mailboxes
        .iter()
        .any(|m| m.name == CHINESE_FOLDER_NAME));
    {
        let pa = http_proxy.audit.lock().unwrap();
        assert!(pa.saw_basic_auth, "HTTP proxy Basic auth missing");
        assert!(pa
            .targets
            .iter()
            .any(|t| t == &format!("127.0.0.1:{}", imap.addr.port())));
    }

    // 5. SOCKS5 proxy with RFC 1929 auth (loopback IP tunnel)
    let mut socks_cfg = base_cfg.clone();
    socks_cfg.proxy_url = Some(format!(
        "socks5://suser:spass@127.0.0.1:{}",
        socks5_proxy.addr.port()
    ));
    let res_socks = test_connection_and_list(&socks_cfg).expect("SOCKS5 proxy IMAP");
    assert!(res_socks.mailboxes.iter().any(|m| m.name == "INBOX"));
    assert_eq!(
        socks5_proxy.audit.lock().unwrap().saw_auth_user.as_deref(),
        Some("suser")
    );

    // 6. SOCKS5 proxy ATYP 0x03 domain-name remote DNS resolution audit (never hits external DNS)
    let domain_cfg = MailConnectConfig {
        provider: "gmail".into(),
        host: "imap.mock-socks5.invalid".into(),
        port: 993,
        username: "u@example.test".into(),
        secret: "abcd1234efgh5678".into(),
        proxy_url: Some(format!(
            "socks5h://suser:spass@127.0.0.1:{}",
            socks5_proxy.addr.port()
        )),
        allow_insecure_loopback_plain: false,
    };
    let domain_err = test_connection_and_list(&domain_cfg).unwrap_err();
    assert_eq!(domain_err.code, "mail_proxy_failed");
    {
        let sa = socks5_proxy.audit.lock().unwrap();
        assert!(
            sa.atyp_seen.contains(&0x03),
            "expected SOCKS5 ATYP 0x03 for domain host, saw {:?}",
            sa.atyp_seen
        );
        assert!(
            sa.domains_seen
                .iter()
                .any(|d| d == "imap.mock-socks5.invalid"),
            "expected remote domain in ATYP 0x03, saw {:?}",
            sa.domains_seen
        );
    }

    // 7. Non-loopback plain-TCP hard refusal
    let remote_plain_cfg = MailConnectConfig {
        provider: "gmail".into(),
        host: "imap.gmail.com".into(),
        port: 993,
        username: "u@gmail.com".into(),
        secret: "abcd1234efgh5678".into(),
        proxy_url: None,
        allow_insecure_loopback_plain: true,
    };
    let plain_err = test_connection_and_list(&remote_plain_cfg).unwrap_err();
    assert_eq!(
        plain_err.code, "mail_tls_failed",
        "non-loopback plain TCP MUST be hard refused: {plain_err:?}"
    );

    // 8. Strictly read-only IMAP command audit across entire session
    imap.audit.lock().unwrap().assert_strictly_readonly();
}

// ============================================================================
// Test 2: Full Workbench Mail Sync E2E, Encryption At-Rest, Exports & CLI
// ============================================================================

#[test]
fn workbench_mail_sync_full_e2e_passphrase_encryption_dedup_temp_secret_and_cli() {
    std::env::set_var("SUBVAULT_NO_RECENT", "1");
    std::env::set_var("SUBVAULT_TEST_PLAIN_IMAP", "1");

    let imap = MockImapServer::start(EXPECTED_SECRET_NORM);
    let http_proxy = MockHttpProxy::start(None);
    let proxy_url = format!("http://127.0.0.1:{}", http_proxy.addr.port());

    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let root: PathBuf =
        std::env::temp_dir().join(format!("subvault-mail-e2e-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let vault_dir = root.join("enc-vault");
    let pass_file = root.join("pass.txt");
    let pass = "MailSyncVaultPass2026!#";
    fs::write(&pass_file, format!("{pass}\n")).unwrap();

    let server = WorkbenchServer::start(WorkbenchOptions {
        port: 0,
        open_browser: false,
        initial_vault: None,
    })
    .unwrap();
    let addr = server.addr();
    let tok = server.token().to_string();

    // 1. Bootstrap reports mail_sync feature
    let (st, boot) = wb_json(addr, "GET", "/api/bootstrap", &tok, None);
    assert_eq!(st, 200, "{boot}");
    assert_eq!(boot["features"]["mail_sync"], true, "{boot}");

    // 2. Init passphrase-encrypted Format 6 vault
    let (st, init_res) = wb_json(
        addr,
        "POST",
        "/api/vault/init",
        &tok,
        Some(json!({
            "path": vault_dir.display().to_string(),
            "protection": "passphrase",
            "passphrase": pass
        })),
    );
    assert_eq!(st, 200, "{init_res}");

    // 3. Save Gmail account via local HTTP CONNECT proxy & spaced App Password
    let secret_label = "MySecretGmailLabel8841";
    let secret_user = "vault.secret.gmail@example.test";
    let (st, saved) = wb_json(
        addr,
        "POST",
        "/api/mail/accounts/save",
        &tok,
        Some(json!({
            "provider": "gmail",
            "label": secret_label,
            "host": "127.0.0.1",
            "port": imap.addr.port(),
            "username": secret_user,
            "secret": EXPECTED_SECRET_RAW,
            "save_secret": true,
            "mailbox": CHINESE_FOLDER_NAME,
            "proxy_url": proxy_url,
            "default_days": 90,
            "search_query": "receipt OR 账单",
            "extract_pdf_attachments": true
        })),
    );
    assert_eq!(st, 200, "{saved}");
    let account_id = saved["account"]["account_id"].as_str().unwrap().to_string();

    // 4. GET /api/mail/accounts MUST NOT leak secret
    let (st, acc_list) = wb_json(addr, "GET", "/api/mail/accounts", &tok, None);
    assert_eq!(st, 200, "{acc_list}");
    let acc_list_str = acc_list.to_string();
    assert!(
        !acc_list_str.contains(EXPECTED_SECRET_NORM) && !acc_list_str.contains(EXPECTED_SECRET_RAW),
        "/api/mail/accounts leaked mail secret: {acc_list_str}"
    );
    assert_eq!(acc_list["accounts"][0]["has_saved_secret"], true);

    // 5. POST /api/mail/test -> INBOX & Chinese folder `账单`
    let (st, test_res) = wb_json(
        addr,
        "POST",
        "/api/mail/test",
        &tok,
        Some(json!({ "account_id": account_id })),
    );
    assert_eq!(st, 200, "{test_res}");
    assert_eq!(test_res["has_gmail_ext"], true);
    let mboxes = test_res["mailboxes"].as_array().unwrap();
    assert!(mboxes.iter().any(|m| m["name"] == "INBOX"));
    assert!(mboxes.iter().any(|m| m["name"] == CHINESE_FOLDER_NAME));

    // 6. POST /api/mail/preview -> both new, UID 102 has PDF badge
    let (st, prev1) = wb_json(
        addr,
        "POST",
        "/api/mail/preview",
        &tok,
        Some(json!({
            "account_id": account_id,
            "mailbox": CHINESE_FOLDER_NAME,
            "days": 90,
            "search_query": "receipt OR 账单"
        })),
    );
    assert_eq!(st, 200, "{prev1}");
    let items1 = prev1["items"].as_array().unwrap();
    assert_eq!(items1.len(), 2);
    let p101 = items1.iter().find(|i| i["uid"] == 101).unwrap();
    let p102 = items1.iter().find(|i| i["uid"] == 102).unwrap();
    assert_eq!(p101["has_pdf_attachment"], false);
    assert_eq!(p101["already_synced"], false);
    assert_eq!(p102["has_pdf_attachment"], true);
    assert_eq!(p102["already_synced"], false);

    // 7. POST /api/mail/sync -> ingests 2 .eml + 1 embedded PDF attachment
    let (st, sync1) = wb_json(
        addr,
        "POST",
        "/api/mail/sync",
        &tok,
        Some(json!({
            "account_id": account_id,
            "mailbox": CHINESE_FOLDER_NAME,
            "uids": [101, 102],
            "extract_pdf_attachments": true
        })),
    );
    assert_eq!(st, 200, "{sync1}");
    assert_eq!(sync1["synced_count"], 2, "{sync1}");
    assert_eq!(sync1["pdf_attachment_count"], 1, "{sync1}");
    assert_eq!(sync1["failed_count"], 0, "{sync1}");

    let ws_items = sync1["workspace"]["items"].as_array().unwrap();
    let g1_item = ws_items
        .iter()
        .find(|it| it["amount_fact"]["value"]["amount_text"] == "9.99")
        .expect("Google One $9.99 item extracted from .eml");
    let g1_sid = g1_item["source_id"].as_str().unwrap().to_string();
    assert!(
        ws_items
            .iter()
            .any(|it| it["amount_fact"]["value"]["amount_text"] == "20.00"
                && it["media_type"] == "application/pdf"),
        "OpenAI $20.00 PDF attachment must be extracted into ledger: {ws_items:?}"
    );
    let initial_item_count = ws_items.len();

    // 8. Human edit on Google One item -> must survive re-sync untouched!
    let (st, save_edit) = wb_json(
        addr,
        "POST",
        "/api/sources/save",
        &tok,
        Some(json!({
            "source_id": g1_sid,
            "vendor": "Google One Human Edited",
            "amount_text": "$8.88",
            "currency": "USD",
            "notes": "SacredMailNote991"
        })),
    );
    assert_eq!(st, 200, "{save_edit}");

    // 9. Second preview shows already_synced == true for both UIDs
    let (st, prev2) = wb_json(
        addr,
        "POST",
        "/api/mail/preview",
        &tok,
        Some(json!({
            "account_id": account_id,
            "mailbox": CHINESE_FOLDER_NAME,
            "days": 90
        })),
    );
    assert_eq!(st, 200, "{prev2}");
    for it in prev2["items"].as_array().unwrap() {
        assert_eq!(
            it["already_synced"], true,
            "expected already_synced=true on second preview: {it}"
        );
    }

    // 10. Re-syncing already-synced UIDs does NOT duplicate items/spend or overwrite human edits
    let (st, sync2) = wb_json(
        addr,
        "POST",
        "/api/mail/sync",
        &tok,
        Some(json!({
            "account_id": account_id,
            "mailbox": CHINESE_FOLDER_NAME,
            "uids": [101, 102],
            "extract_pdf_attachments": true
        })),
    );
    assert_eq!(st, 200, "{sync2}");
    assert_eq!(
        sync2["synced_count"], 0,
        "re-sync must not create new mail: {sync2}"
    );
    assert!(
        sync2["reused_count"].as_u64().unwrap_or(0) >= 2,
        "re-sync must reuse existing objects: {sync2}"
    );
    let ws_after = sync2["workspace"]["items"].as_array().unwrap();
    assert_eq!(
        ws_after.len(),
        initial_item_count,
        "zero duplicate items on re-sync"
    );
    let g1_after = ws_after
        .iter()
        .find(|it| it["source_id"] == g1_sid)
        .unwrap();
    assert_eq!(g1_after["amount_fact"]["value"]["amount_text"], "8.88");
    assert_eq!(g1_after["annotation"]["vendor"], "Google One Human Edited");
    assert_eq!(g1_after["annotation"]["notes"], "SacredMailNote991");

    // 11. `save_secret: false` + `temp_secret` session mode
    let (st, saved_temp) = wb_json(
        addr,
        "POST",
        "/api/mail/accounts/save",
        &tok,
        Some(json!({
            "provider": "gmail",
            "label": "TempSecretAccount",
            "host": "127.0.0.1",
            "port": imap.addr.port(),
            "username": "temp.only.user@example.test",
            "save_secret": false,
            "mailbox": "INBOX"
        })),
    );
    assert_eq!(st, 200, "{saved_temp}");
    assert_eq!(saved_temp["account"]["has_saved_secret"], false);
    let temp_acc_id = saved_temp["account"]["account_id"]
        .as_str()
        .unwrap()
        .to_string();

    // Missing temp_secret rejected cleanly with 401 mail_secret_required
    let (st_miss, err_miss) = wb_json(
        addr,
        "POST",
        "/api/mail/preview",
        &tok,
        Some(json!({ "account_id": temp_acc_id, "mailbox": "INBOX" })),
    );
    assert_eq!(st_miss, 401, "missing temp_secret must fail: {err_miss}");
    assert_eq!(err_miss["error"], "mail_secret_required", "{err_miss}");

    // Supplying temp_secret succeeds
    let (st_ok, ok_temp) = wb_json(
        addr,
        "POST",
        "/api/mail/preview",
        &tok,
        Some(json!({
            "account_id": temp_acc_id,
            "mailbox": "INBOX",
            "temp_secret": EXPECTED_SECRET_RAW
        })),
    );
    assert_eq!(st_ok, 200, "preview with temp_secret must pass: {ok_temp}");
    assert_eq!(ok_temp["items"].as_array().unwrap().len(), 2);

    // 12. Excel CSV export excludes all mail secrets and proxy URLs
    let (st_csv, csv_bytes) = wb_http(addr, "GET", "/api/export/csv", &tok, None);
    assert_eq!(st_csv, 200);
    let csv_str = String::from_utf8_lossy(&csv_bytes);
    assert!(
        !csv_str.contains(EXPECTED_SECRET_NORM)
            && !csv_str.contains(EXPECTED_SECRET_RAW)
            && !csv_str.contains(&proxy_url),
        "Excel CSV leaked mail secret or proxy URL!"
    );

    // 13. Encrypted Format 6 at-rest zero-plaintext disk scan of entire vault/
    let disk_leaks = scan_dir_for_plaintext(
        &vault_dir,
        &[
            secret_user,
            "alice.mail.secret@example.test",
            "temp.only.user@example.test",
            EXPECTED_SECRET_NORM,
            EXPECTED_SECRET_RAW,
            &proxy_url,
            secret_label,
            CHINESE_FOLDER_NAME,
            "您的 Google Play 订单收据",
            "Your OpenAI receipt #2026-1005",
            "SacredMailNote991",
            "Google One Human Edited",
        ],
    );
    assert!(
        disk_leaks.is_empty(),
        "Encrypted Format 6 vault leaked plaintext on disk: {disk_leaks:?}"
    );

    // Drop server before CLI operations on the same vault
    drop(server);

    // 14. Plaintext export + verify-package passes AND contains ZERO mail secrets/proxy
    let export_dir = root.join("exit-pack");
    let (code, exp_res) = exec_cli(&[
        "export",
        "--vault",
        vault_dir.to_str().unwrap(),
        "--out",
        export_dir.to_str().unwrap(),
        "--acknowledge-plaintext",
        "yes",
        "--passphrase-file",
        pass_file.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "export failed: {exp_res}");
    let (code, vpkg) = exec_cli(&["verify-package", "--package", export_dir.to_str().unwrap()]);
    assert_eq!(code, 0, "verify-package failed: {vpkg}");
    assert_eq!(vpkg["outcome"], "Verified", "{vpkg}");
    let export_secret_leaks = scan_dir_for_plaintext(
        &export_dir,
        &[
            EXPECTED_SECRET_NORM,
            EXPECTED_SECRET_RAW,
            &proxy_url,
            secret_label,
        ],
    );
    assert!(
        export_secret_leaks.is_empty(),
        "Export package leaked mail credentials/config: {export_secret_leaks:?}"
    );

    // 15. CLI `subvault sync-mail --dry-run` works and sees both UIDs already synced
    let (code, dry_res) = exec_cli(&[
        "sync-mail",
        "--vault",
        vault_dir.to_str().unwrap(),
        "--account-id",
        &account_id,
        "--mailbox",
        CHINESE_FOLDER_NAME,
        "--dry-run",
        "--passphrase-file",
        pass_file.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "CLI sync-mail --dry-run failed: {dry_res}");
    let dry_str = dry_res.to_string();
    assert!(
        !dry_str.contains(EXPECTED_SECRET_NORM),
        "CLI dry-run output leaked mail secret!"
    );

    // 16. CLI strictly forbids raw `--mail-secret` and `--mail-secret=...`
    let (code_raw, err_raw) = exec_cli(&[
        "sync-mail",
        "--vault",
        vault_dir.to_str().unwrap(),
        "--account-id",
        &account_id,
        "--mail-secret",
        EXPECTED_SECRET_NORM,
    ]);
    assert_ne!(code_raw, 0);
    assert_eq!(
        err_raw["reason"], "mail_secret_cli_arg_forbidden",
        "{err_raw}"
    );

    let eq_flag = format!("--mail-secret={EXPECTED_SECRET_NORM}");
    let (code_eq, err_eq) = exec_cli(&[
        "sync-mail",
        "--vault",
        vault_dir.to_str().unwrap(),
        "--account-id",
        &account_id,
        &eq_flag,
    ]);
    assert_ne!(code_eq, 0);
    assert_eq!(
        err_eq["reason"], "mail_secret_cli_arg_forbidden",
        "{err_eq}"
    );

    // 17. Strictly read-only IMAP command audit across entire E2E test
    imap.audit.lock().unwrap().assert_strictly_readonly();
    assert!(
        !http_proxy.audit.lock().unwrap().targets.is_empty(),
        "Workbench Mail Sync did not route through configured HTTP proxy"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn mail_sync_3a_multi_account_dedup_guard_provenance_delete_repreview_and_cli_all() {
    std::env::set_var("SUBVAULT_TEST_PLAIN_IMAP", "1");
    std::env::set_var("SUBVAULT_NO_RECENT", "1");

    let n = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("subvault-mail-3a-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();

    let imap_personal = MockImapServer::start("passpersonal1234");
    let imap_work = MockImapServer::start("passwork56789012");

    let vault_dir = root.join("multi-mail-vault");
    let pass_file = root.join("pass.txt");
    let pass2_file = root.join("pass2.txt");
    fs::write(&pass_file, "MultiMailPass!2026\n").unwrap();
    fs::write(&pass2_file, "MultiMailRotated!2026\n").unwrap();

    let server = WorkbenchServer::start(WorkbenchOptions {
        port: 0,
        open_browser: false,
        initial_vault: None,
    })
    .unwrap();
    let addr = server.addr();
    let tok = server.token().to_string();

    let (st, init_res) = wb_json(
        addr,
        "POST",
        "/api/vault/init",
        &tok,
        Some(json!({
            "path": vault_dir.display().to_string(),
            "protection": "passphrase",
            "passphrase": "MultiMailPass!2026"
        })),
    );
    assert_eq!(st, 200, "{init_res}");

    // 1. Verify all 10 presets including outlook oauth_required: true
    let (st, acc_list) = wb_json(addr, "GET", "/api/mail/accounts", &tok, None);
    assert_eq!(st, 200, "{acc_list}");
    let presets = acc_list["presets"].as_array().unwrap();
    assert_eq!(presets.len(), 10, "{presets:?}");
    let outlook = presets.iter().find(|p| p["id"] == "outlook").unwrap();
    assert_eq!(outlook["oauth_required"], true);

    // 2. Save personal + work accounts with default_account_label
    let (st, saved1) = wb_json(
        addr,
        "POST",
        "/api/mail/accounts/save",
        &tok,
        Some(json!({
            "provider": "gmail",
            "label": "个人主邮箱",
            "default_account_label": "个人账号",
            "enabled": true,
            "host": "127.0.0.1",
            "port": imap_personal.addr.port(),
            "username": "personal.user@example.test",
            "secret": "pass personal 1234",
            "save_secret": true,
            "mailbox": "INBOX",
            "default_days": 90,
            "extract_pdf_attachments": true
        })),
    );
    assert_eq!(st, 200, "{saved1}");
    let acc1_id = saved1["account"]["account_id"].as_str().unwrap().to_string();
    assert_eq!(saved1["account"]["default_account_label"], "个人账号");
    assert_eq!(saved1["account"]["enabled"], true);

    // 3. Duplicate (host, port, username, mailbox) returns 409 duplicate_mail_account
    let (st_dup, dup_err) = wb_json(
        addr,
        "POST",
        "/api/mail/accounts/save",
        &tok,
        Some(json!({
            "provider": "gmail",
            "label": "重复配置",
            "host": "127.0.0.1",
            "port": imap_personal.addr.port(),
            "username": "PERSONAL.USER@example.test",
            "secret": "pass personal 1234",
            "save_secret": true,
            "mailbox": "inbox"
        })),
    );
    assert_eq!(st_dup, 409, "duplicate mail account must return 409: {dup_err}");
    assert_eq!(dup_err["error"], "duplicate_mail_account", "{dup_err}");

    // Different folder on the same account is allowed!
    let (st_diff_mb, saved_folder) = wb_json(
        addr,
        "POST",
        "/api/mail/accounts/save",
        &tok,
        Some(json!({
            "provider": "gmail",
            "label": "个人账单文件夹",
            "default_account_label": "个人账单",
            "enabled": false,
            "host": "127.0.0.1",
            "port": imap_personal.addr.port(),
            "username": "personal.user@example.test",
            "secret": "pass personal 1234",
            "save_secret": true,
            "mailbox": CHINESE_FOLDER_NAME
        })),
    );
    assert_eq!(st_diff_mb, 200, "different folder must succeed: {saved_folder}");

    // Save second distinct mail server (work exmail) + a save_secret=false account for CLI --all skip test
    let (st, saved2) = wb_json(
        addr,
        "POST",
        "/api/mail/accounts/save",
        &tok,
        Some(json!({
            "provider": "tencent_exmail",
            "label": "公司企业邮",
            "default_account_label": "公司报销",
            "enabled": true,
            "host": "127.0.0.1",
            "port": imap_work.addr.port(),
            "username": "work.user@corp.example",
            "secret": "passwork56789012",
            "save_secret": true,
            "mailbox": "INBOX",
            "default_days": 90,
            "extract_pdf_attachments": false
        })),
    );
    assert_eq!(st, 200, "{saved2}");
    let acc2_id = saved2["account"]["account_id"].as_str().unwrap().to_string();

    let (st, saved_nosec) = wb_json(
        addr,
        "POST",
        "/api/mail/accounts/save",
        &tok,
        Some(json!({
            "provider": "fastmail",
            "label": "临时免存密邮箱",
            "enabled": true,
            "host": "127.0.0.1",
            "port": imap_work.addr.port(),
            "username": "nosecret@fastmail.example",
            "save_secret": false,
            "mailbox": "INBOX"
        })),
    );
    assert_eq!(st, 200, "{saved_nosec}");
    let nosec_id = saved_nosec["account"]["account_id"]
        .as_str()
        .unwrap()
        .to_string();

    // 4. Sync UID 101 from personal server & UID 102 from work server into same vault
    let (st, sync1) = wb_json(
        addr,
        "POST",
        "/api/mail/sync",
        &tok,
        Some(json!({
            "account_id": acc1_id,
            "mailbox": "INBOX",
            "uids": [101],
            "extract_pdf_attachments": false
        })),
    );
    assert_eq!(st, 200, "{sync1}");
    assert_eq!(sync1["synced_count"], 1, "{sync1}");
    let sid1 = sync1["entries"][0]["source_id"].as_str().unwrap().to_string();

    let (st, sync2) = wb_json(
        addr,
        "POST",
        "/api/mail/sync",
        &tok,
        Some(json!({
            "account_id": acc2_id,
            "mailbox": "INBOX",
            "uids": [102],
            "extract_pdf_attachments": false
        })),
    );
    assert_eq!(st, 200, "{sync2}");
    assert_eq!(sync2["synced_count"], 1, "{sync2}");
    let sid2 = sync2["entries"][0]["source_id"].as_str().unwrap().to_string();

    // Verify workspace items expose mail_account_id & mail_account_label and fallback default_account_label
    let (st, ws) = wb_json(addr, "GET", "/api/workspace", &tok, None);
    assert_eq!(st, 200, "{ws}");
    let items = ws["items"].as_array().unwrap();
    let it1 = items.iter().find(|i| i["source_id"] == sid1).unwrap();
    assert_eq!(it1["mail_account_id"], acc1_id, "{it1}");
    assert_eq!(it1["mail_account_label"], "个人主邮箱", "{it1}");
    let it2 = items.iter().find(|i| i["source_id"] == sid2).unwrap();
    assert_eq!(it2["mail_account_id"], acc2_id, "{it2}");
    assert_eq!(it2["mail_account_label"], "公司企业邮", "{it2}");
    assert_eq!(
        it2["annotation"]["account_label"], "公司报销",
        "email without extracted account_label must inherit default_account_label: {it2}"
    );

    // 5. Deleting a synced source clears its mail_sync_items watermark so re-preview shows already_synced: false
    let (st, prev_before_del) = wb_json(
        addr,
        "POST",
        "/api/mail/preview",
        &tok,
        Some(json!({ "account_id": acc1_id, "mailbox": "INBOX" })),
    );
    assert_eq!(st, 200, "{prev_before_del}");
    let p101_before = prev_before_del["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["uid"] == 101)
        .unwrap();
    assert_eq!(p101_before["already_synced"], true);

    let (st, del_res) = wb_json(
        addr,
        "POST",
        "/api/sources/delete",
        &tok,
        Some(json!({ "source_id": sid1 })),
    );
    assert_eq!(st, 200, "{del_res}");

    let (st, prev_after_del) = wb_json(
        addr,
        "POST",
        "/api/mail/preview",
        &tok,
        Some(json!({ "account_id": acc1_id, "mailbox": "INBOX" })),
    );
    assert_eq!(st, 200, "{prev_after_del}");
    let p101_after = prev_after_del["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["uid"] == 101)
        .unwrap();
    assert_eq!(
        p101_after["already_synced"], false,
        "deleted source must clear mail_sync_items watermark"
    );

    drop(server);

    // 6. CLI `mail-accounts` and `sync-mail --all --dry-run`
    let (code, list_cli) = exec_cli(&[
        "mail-accounts",
        "--vault",
        vault_dir.to_str().unwrap(),
        "--passphrase-file",
        pass_file.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{list_cli}");
    assert_eq!(list_cli["count"], 4, "{list_cli}");
    assert!(!list_cli.to_string().contains("passpersonal1234"));
    assert!(!list_cli.to_string().contains("passwork56789012"));

    let (code, all_dry) = exec_cli(&[
        "sync-mail",
        "--vault",
        vault_dir.to_str().unwrap(),
        "--all",
        "--dry-run",
        "--passphrase-file",
        pass_file.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{all_dry}");
    assert_eq!(all_dry["all"], true);
    assert_eq!(all_dry["account_count"], 3, "only enabled=true accounts: {all_dry}");
    assert_eq!(all_dry["skipped_accounts_count"], 1, "{all_dry}");
    let acc_results = all_dry["accounts"].as_array().unwrap();
    assert!(
        acc_results
            .iter()
            .any(|a| a["account_id"] == nosec_id && a["status"] == "skipped_secret_required"),
        "{acc_results:?}"
    );
    assert!(
        acc_results
            .iter()
            .any(|a| a["account_id"] == acc1_id && a["status"] == "dry_run"),
        "{acc_results:?}"
    );
    assert!(
        acc_results
            .iter()
            .any(|a| a["account_id"] == acc2_id && a["status"] == "dry_run"),
        "{acc_results:?}"
    );

    // 7. Rotate passphrase keeps all multi-email accounts & default_account_label readable
    let (code, rot) = exec_cli(&[
        "rotate-passphrase",
        "--vault",
        vault_dir.to_str().unwrap(),
        "--passphrase-file",
        pass_file.to_str().unwrap(),
        "--new-passphrase-file",
        pass2_file.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{rot}");
    let (code, list_after_rot) = exec_cli(&[
        "mail-accounts",
        "--vault",
        vault_dir.to_str().unwrap(),
        "--passphrase-file",
        pass2_file.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{list_after_rot}");
    assert_eq!(list_after_rot["count"], 4);
    assert!(list_after_rot["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["account_id"] == acc2_id && a["default_account_label"] == "公司报销"));

    imap_personal.audit.lock().unwrap().assert_strictly_readonly();
    imap_work.audit.lock().unwrap().assert_strictly_readonly();
    let _ = fs::remove_dir_all(&root);
}
