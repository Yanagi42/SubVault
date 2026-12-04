use super::*;

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde_json::Value;

use crate::engine;

use super::helpers::{guess_media_type, normalize_user_amount, parse_csv_provenance};
use super::routes_demo::pdf_ascii_escape;

static WSEQ: AtomicU64 = AtomicU64::new(1);

struct WbTmp(PathBuf);
impl WbTmp {
    fn new(label: &str) -> Self {
        let n = WSEQ.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!(
            "subvault-w2b-wb-{label}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for WbTmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn http_req(
    addr: SocketAddr,
    method: &str,
    path: &str,
    token: &str,
    body: Option<&[u8]>,
) -> (u16, String, Vec<u8>) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let bytes = body.unwrap_or(&[]);
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-SubVault-Token: {token}\r\nConnection: close\r\n",
        addr.port()
    );
    if body.is_some() {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", bytes.len()));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).unwrap();
    if !bytes.is_empty() {
        stream.write_all(bytes).unwrap();
    }
    stream.flush().unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("missing http header separator");
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let status: u16 = head
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let content_type = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            if k.eq_ignore_ascii_case("content-type") {
                Some(v.trim().to_string())
            } else {
                None
            }
        })
        .unwrap_or_default();
    (status, content_type, raw[split + 4..].to_vec())
}

fn post_json(addr: SocketAddr, path: &str, token: &str, payload: &Value) -> (u16, Value) {
    let raw = serde_json::to_vec(payload).unwrap();
    let (status, _, body) = http_req(addr, "POST", path, token, Some(&raw));
    let val = serde_json::from_slice(&body).unwrap_or_else(|e| {
        panic!(
            "non-JSON response ({e}): {}",
            String::from_utf8_lossy(&body)
        )
    });
    (status, val)
}

fn get_json(addr: SocketAddr, path: &str, token: &str) -> (u16, Value) {
    let (status, _, body) = http_req(addr, "GET", path, token, None);
    let val = serde_json::from_slice(&body).unwrap_or_else(|e| {
        panic!(
            "non-JSON response ({e}): {}",
            String::from_utf8_lossy(&body)
        )
    });
    (status, val)
}

#[test]
fn helpers_normalize_amounts_parse_provenance_and_sniff_media() {
    assert_eq!(normalize_user_amount("¥68.00").as_deref(), Some("68.00"));
    assert_eq!(
        normalize_user_amount("US$ 1,299.50").as_deref(),
        Some("1299.50")
    );
    assert_eq!(normalize_user_amount("€15,99").as_deref(), Some("15.99"));
    assert_eq!(normalize_user_amount("98元").as_deref(), Some("98.00"));
    assert_eq!(normalize_user_amount("₺199,99").as_deref(), Some("199.99"));
    assert_eq!(
        normalize_user_amount("TRY 249.00").as_deref(),
        Some("249.00")
    );
    assert_eq!(
        normalize_user_amount("149,99 TL").as_deref(),
        Some("149.99")
    );
    assert_eq!(normalize_user_amount("299里拉").as_deref(), Some("299.00"));
    assert_eq!(normalize_user_amount("not-a-number"), None);

    assert_eq!(
        parse_csv_provenance(Some(
            "源自 CSV 流水第 4 行（src_0123456789abcdef0123456789abcdef）"
        )),
        Some(("src_0123456789abcdef0123456789abcdef".into(), 4))
    );
    assert_eq!(
        guess_media_type("shot.bin", b"RIFF\x00\x00\x00\x00WEBP"),
        "image/webp"
    );
    assert_eq!(guess_media_type("shot.bmp", b"BM\x00\x00"), "image/bmp");
    assert_eq!(guess_media_type("anim.gif", b"GIF89a"), "image/gif");
    assert_eq!(guess_media_type("photo.heic", b"\x00\x00"), "image/heic");
}

#[test]
fn workbench_routes_eml_xlsx_xml_zip_scanned_pdf_reextract_and_csv_promote() {
    let tmp = WbTmp::new("routes");
    let vault = tmp.0.join("wb-vault");
    let server = WorkbenchServer::start(WorkbenchOptions {
        port: 0,
        open_browser: false,
        initial_vault: None,
    })
    .unwrap();
    let addr = server.addr();
    let tok = server.token().to_string();

    // 1. Bootstrap reports features.reextract = true and 13 currencies (including TRY)
    let (st, boot) = get_json(addr, "/api/bootstrap", &tok);
    assert_eq!(st, 200);
    assert_eq!(boot["features"]["reextract"], true);
    let curs = boot["currencies"].as_array().unwrap();
    assert_eq!(curs.len(), 13);
    assert!(curs.iter().any(|c| c == "TRY"), "TRY missing: {boot}");

    // Init vault
    let (st, init_res) = post_json(
        addr,
        "/api/vault/init",
        &tok,
        &json!({ "path": vault.display().to_string(), "protection": "os-disk" }),
    );
    assert_eq!(st, 200, "init failed: {init_res}");

    // 2. Import .eml -> extracts cleanly + /raw unwraps HTML while ?download=1 serves verbatim
    let eml_raw = b"From: Kestrel Billing <billing@kestrel.example>\r\n\
                    To: user@home.example\r\n\
                    Subject: Receipt for Kestrel Pro Monthly\r\n\
                    Date: Tue, 10 Mar 2026 08:00:00 +0000\r\n\
                    MIME-Version: 1.0\r\n\
                    Content-Type: text/html; charset=UTF-8\r\n\r\n\
                    <html><body><h1>Kestrel Cloud</h1><p>Amount paid: $24.00</p><p>Date paid: 2026-03-10</p></body></html>";
    let (st, r_eml) = post_json(
        addr,
        "/api/import",
        &tok,
        &json!({ "filename": "kestrel.eml", "content_base64": B64.encode(eml_raw) }),
    );
    assert_eq!(st, 200, "eml import failed: {r_eml}");
    let eml_sid = r_eml["source_id"].as_str().unwrap().to_string();
    assert_eq!(r_eml["result"]["extraction"], "matched");

    let (st_inline, ct_inline, body_inline) = http_req(
        addr,
        "GET",
        &format!("/api/sources/{eml_sid}/raw"),
        &tok,
        None,
    );
    assert_eq!(st_inline, 200);
    assert!(ct_inline.starts_with("text/html"), "ct={ct_inline}");
    assert!(String::from_utf8_lossy(&body_inline).contains("Amount paid: $24.00"));

    let (st_dl, _, body_dl) = http_req(
        addr,
        "GET",
        &format!("/api/sources/{eml_sid}/raw?download=1"),
        &tok,
        None,
    );
    assert_eq!(st_dl, 200);
    assert_eq!(body_dl, eml_raw);

    // 3. Reject encrypted ZIP and legacy OLE2 .xls with actionable Chinese 400
    let enc_zip =
        engine::csv_ingest::xlsx::build_test_zip(&[("alipay_2025.csv", b"secret", true, true)]);
    let (st, r_enc) = post_json(
        addr,
        "/api/import",
        &tok,
        &json!({ "filename": "alipay.zip", "content_base64": B64.encode(&enc_zip) }),
    );
    assert_eq!(st, 400);
    assert_eq!(r_enc["error"], "encrypted_zip");

    let ole_xls = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0];
    let (st, r_ole) = post_json(
        addr,
        "/api/import",
        &tok,
        &json!({ "filename": "bank.xls", "content_base64": B64.encode(ole_xls) }),
    );
    assert_eq!(st, 400);
    assert_eq!(r_ole["error"], "encrypted_or_legacy_xls");

    // 4. Unencrypted ZIP containing a CSV statement + XML fapiao unpacks safely
    let csv_inner = "交易时间,交易对方,商品说明,收/支,金额(元),交易状态\n\
                     2026-03-01 10:00:00,星澜算力,GPU 算力月卡,支出,99.00,交易成功\n\
                     2026-03-02 11:00:00,星澜算力,取消订单,不计收支,99.00,交易关闭\n";
    let ok_zip = engine::csv_ingest::xlsx::build_test_zip(&[
        ("bills/alipay.csv", csv_inner.as_bytes(), true, false),
        ("__MACOSX/._alipay.csv", b"junk", false, false),
    ]);
    let (st, r_zip) = post_json(
        addr,
        "/api/import",
        &tok,
        &json!({ "filename": "bills_bundle.zip", "content_base64": B64.encode(&ok_zip) }),
    );
    assert_eq!(st, 200, "zip import failed: {r_zip}");
    assert_eq!(r_zip["is_archive"], true);
    assert_eq!(r_zip["imported_count"], 1);
    let csv_sid = r_zip["source_id"].as_str().unwrap().to_string();

    // 5. Scanned (image-only) PDF returns pdf_empty + extraction_reason = scanned_pdf_no_text in /text
    let scanned_pdf = b"%PDF-1.4\n\
        1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
        2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n\
        3 0 obj << /Type /Page /Parent 2 0 R /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >> endobj\n\
        4 0 obj << /Length 14 >> stream\nq /Im0 Do Q\nendstream endobj\n\
        5 0 obj << /Type /XObject /Subtype /Image /Width 1 /Height 1 /BitsPerComponent 8 /ColorSpace /DeviceGray /Length 1 >> stream\n\x80\nendstream endobj\n\
        trailer << /Root 1 0 R >>\n%%EOF\n";
    let (st, r_scan) = post_json(
        addr,
        "/api/import",
        &tok,
        &json!({ "filename": "scanned.pdf", "content_base64": B64.encode(scanned_pdf) }),
    );
    assert_eq!(st, 200, "scanned pdf import failed: {r_scan}");
    let scan_sid = r_scan["source_id"].as_str().unwrap().to_string();
    let (st, scan_txt) = get_json(addr, &format!("/api/sources/{scan_sid}/text"), &tok);
    assert_eq!(st, 200);
    assert_eq!(scan_txt["kind"], "pdf_empty");
    assert_eq!(scan_txt["extraction_reason"], "scanned_pdf_no_text");

    // 6. BMP receipt serves inline image/bmp
    let bmp = b"BM\x36\x00\x00\x00\x00\x00\x00\x00\x36\x00\x00\x00";
    let (st, r_bmp) = post_json(
        addr,
        "/api/import",
        &tok,
        &json!({ "filename": "receipt.bmp", "content_base64": B64.encode(bmp) }),
    );
    assert_eq!(st, 200);
    let bmp_sid = r_bmp["source_id"].as_str().unwrap().to_string();
    let (st_bmp, ct_bmp, _) = http_req(
        addr,
        "GET",
        &format!("/api/sources/{bmp_sid}/raw"),
        &tok,
        None,
    );
    assert_eq!(st_bmp, 200);
    assert_eq!(ct_bmp, "image/bmp");

    // 7. CSV promote: refuses "closed", accepts "unknown" & pasted "¥99.00", auto-infers cycle/category/asset_kind
    let (st, r_closed) = post_json(
        addr,
        "/api/csv/promote",
        &tok,
        &json!({
            "parent_source_id": csv_sid,
            "row_number": 3,
            "merchant": "星澜算力",
            "description": "取消订单",
            "date": "2026-03-02",
            "currency": "CNY",
            "amount_text": "99.00",
            "direction": "closed"
        }),
    );
    assert_eq!(st, 400);
    assert_eq!(r_closed["error"], "csv_row_not_expense");

    let (st, r_prom) = post_json(
        addr,
        "/api/csv/promote",
        &tok,
        &json!({
            "parent_source_id": csv_sid,
            "row_number": 2,
            "merchant": "星澜算力",
            "description": "GPU 算力月卡",
            "date": "2026-03-01",
            "currency": "CNY",
            "amount_text": "¥99.00",
            "direction": "unknown"
        }),
    );
    assert_eq!(st, 200, "promote failed: {r_prom}");
    let prom_sid = r_prom["source_id"].as_str().unwrap().to_string();

    // 8. Workspace exposes csv_provenance, extraction_reason, extraction_meta, status_flags split
    let (st, ws) = get_json(addr, "/api/workspace", &tok);
    assert_eq!(st, 200);
    let items = ws["items"].as_array().unwrap();
    let prom_item = items.iter().find(|i| i["source_id"] == prom_sid).unwrap();
    assert_eq!(prom_item["annotation"]["billing_cycle"], "monthly");
    assert_eq!(prom_item["annotation"]["asset_kind"], "subscription");
    assert_eq!(prom_item["annotation"]["category"], "AI 工具");
    assert_eq!(prom_item["csv_provenance"]["parent_source_id"], csv_sid);
    assert_eq!(prom_item["csv_provenance"]["row_number"], 2);
    assert_eq!(prom_item["parent_source_id"], csv_sid);
    assert_eq!(prom_item["parent_row_number"], 2);

    let scan_item = items.iter().find(|i| i["source_id"] == scan_sid).unwrap();
    assert_eq!(scan_item["extraction_reason"], "scanned_pdf_no_text");
    assert_eq!(scan_item["status_flags"]["has_amount_conflict"], false);
    assert_eq!(scan_item["status_flags"]["has_period_conflict"], false);

    // 9. POST /api/sources/reextract returns refreshed workspace snapshot + reextract summary
    let (st, reex) = post_json(
        addr,
        "/api/sources/reextract",
        &tok,
        &json!({ "source_id": eml_sid }),
    );
    assert_eq!(st, 200, "reextract api failed: {reex}");
    assert_eq!(reex["ok"], true);
    assert_eq!(reex["reextract"]["extraction"], "matched");

    server.stop();
}

fn bytes_contain(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn build_minimal_text_pdf(lines: &[&str]) -> Vec<u8> {
    let mut stream = String::from("BT\n/F1 12 Tf\n36 720 Td\n16 TL\n");
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            stream.push_str("T* ");
        }
        let esc = pdf_ascii_escape(line);
        stream.push_str(&format!("({esc}) Tj\n"));
    }
    stream.push_str("ET\n");
    let raw = stream.as_bytes();
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let o1 = pdf.len();
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    let o2 = pdf.len();
    pdf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
    let o3 = pdf.len();
    pdf.extend_from_slice(
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>\nendobj\n",
    );
    let o4 = pdf.len();
    pdf.extend_from_slice(format!("4 0 obj\n<< /Length {} >>\nstream\n", raw.len()).as_bytes());
    pdf.extend_from_slice(raw);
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

#[derive(Clone)]
struct TestImapMsg {
    uid: u32,
    internal_date: String,
    bodystructure: String,
    header_fields: Vec<u8>,
    raw_eml: Vec<u8>,
}

struct LoopbackMockImap {
    port: u16,
    stop: Arc<AtomicBool>,
    commands: Arc<Mutex<Vec<String>>>,
    join: Option<JoinHandle<()>>,
}

impl LoopbackMockImap {
    fn start(
        expected_user: String,
        expected_pass: String,
        uidvalidity: u32,
        messages: Vec<TestImapMsg>,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_c = Arc::clone(&stop);
        let commands = Arc::new(Mutex::new(Vec::new()));
        let cmds_c = Arc::clone(&commands);

        let join = thread::spawn(move || {
            while !stop_c.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                        serve_mock_imap_conn(
                            stream,
                            &expected_user,
                            &expected_pass,
                            uidvalidity,
                            &messages,
                            &cmds_c,
                        );
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(15));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            port,
            stop,
            commands,
            join: Some(join),
        }
    }

    fn recorded_commands(&self) -> Vec<String> {
        self.commands.lock().unwrap().clone()
    }
}

impl Drop for LoopbackMockImap {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn read_imap_line(reader: &mut BufReader<TcpStream>) -> Option<String> {
    let mut s = String::new();
    let n = reader.read_line(&mut s).ok()?;
    if n == 0 {
        return None;
    }
    Some(s.trim_end_matches(['\r', '\n']).to_string())
}

fn serve_mock_imap_conn(
    stream: TcpStream,
    expected_user: &str,
    expected_pass: &str,
    uidvalidity: u32,
    messages: &[TestImapMsg],
    commands: &Arc<Mutex<Vec<String>>>,
) {
    let mut reader = BufReader::new(stream);
    let _ = reader
        .get_mut()
        .write_all(b"* OK [CAPABILITY IMAP4rev1 ID X-GM-EXT-1] Mock Ready\r\n");
    let _ = reader.get_mut().flush();

    while let Some(line) = read_imap_line(&mut reader) {
        let mut parts = line.splitn(2, ' ');
        let tag = parts.next().unwrap_or("").to_string();
        let rest = parts.next().unwrap_or("").to_string();
        let upper = rest.to_ascii_uppercase();

        if upper.starts_with("LOGIN ") {
            commands.lock().unwrap().push("LOGIN".to_string());
            let ulen: usize = rest
                .trim_end_matches('}')
                .rsplit_once('{')
                .and_then(|(_, n)| n.parse().ok())
                .unwrap_or(0);
            let _ = reader.get_mut().write_all(b"+ go ahead\r\n");
            let _ = reader.get_mut().flush();
            let mut ubuf = vec![0u8; ulen];
            if reader.read_exact(&mut ubuf).is_err() {
                break;
            }
            let Some(pline) = read_imap_line(&mut reader) else {
                break;
            };
            let plen: usize = pline
                .trim_end_matches('}')
                .rsplit_once('{')
                .and_then(|(_, n)| n.parse().ok())
                .unwrap_or(0);
            let _ = reader.get_mut().write_all(b"+ go ahead\r\n");
            let _ = reader.get_mut().flush();
            let mut pbuf = vec![0u8; plen];
            if reader.read_exact(&mut pbuf).is_err() {
                break;
            }
            let _ = read_imap_line(&mut reader);
            if String::from_utf8_lossy(&ubuf) == expected_user
                && String::from_utf8_lossy(&pbuf) == expected_pass
            {
                let _ = reader.get_mut().write_all(
                    format!("{tag} OK [CAPABILITY IMAP4rev1 ID X-GM-EXT-1] Authenticated\r\n")
                        .as_bytes(),
                );
            } else {
                let _ = reader.get_mut().write_all(
                    format!("{tag} NO [AUTHENTICATIONFAILED] Bad credentials\r\n").as_bytes(),
                );
            }
            let _ = reader.get_mut().flush();
            continue;
        }

        if upper.starts_with("UID SEARCH ") && rest.ends_with('}') {
            let lit_len: usize = rest
                .trim_end_matches('}')
                .rsplit_once('{')
                .and_then(|(_, n)| n.parse().ok())
                .unwrap_or(0);
            let _ = reader.get_mut().write_all(b"+ go ahead\r\n");
            let _ = reader.get_mut().flush();
            let mut qbuf = vec![0u8; lit_len];
            if reader.read_exact(&mut qbuf).is_err() {
                break;
            }
            let _ = read_imap_line(&mut reader);
            commands.lock().unwrap().push(rest.clone());
            let uids: Vec<String> = messages.iter().map(|m| m.uid.to_string()).collect();
            let _ = reader.get_mut().write_all(
                format!("* SEARCH {}\r\n{tag} OK SEARCH done\r\n", uids.join(" ")).as_bytes(),
            );
            let _ = reader.get_mut().flush();
            continue;
        }

        commands.lock().unwrap().push(rest.clone());

        if upper == "CAPABILITY" {
            let _ = reader.get_mut().write_all(
                format!("* CAPABILITY IMAP4rev1 ID X-GM-EXT-1\r\n{tag} OK CAPABILITY done\r\n")
                    .as_bytes(),
            );
        } else if upper.starts_with("ID ") {
            let _ = reader
                .get_mut()
                .write_all(format!("* ID NIL\r\n{tag} OK ID done\r\n").as_bytes());
        } else if upper.starts_with("LIST ") {
            let _ = reader.get_mut().write_all(
                format!(
                    "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n\
                     * LIST (\\HasNoChildren \\All) \"/\" \"[Gmail]/All Mail\"\r\n\
                     * LIST (\\HasNoChildren) \"/\" \"SubVault\"\r\n\
                     {tag} OK LIST done\r\n"
                )
                .as_bytes(),
            );
        } else if upper.starts_with("EXAMINE ") {
            let _ = reader.get_mut().write_all(
                format!(
                    "* {} EXISTS\r\n* OK [UIDVALIDITY {uidvalidity}] UIDs valid\r\n{tag} OK [READ-ONLY] EXAMINE done\r\n",
                    messages.len()
                )
                .as_bytes(),
            );
        } else if upper.starts_with("UID SEARCH ") {
            let uids: Vec<String> = messages.iter().map(|m| m.uid.to_string()).collect();
            let _ = reader.get_mut().write_all(
                format!("* SEARCH {}\r\n{tag} OK SEARCH done\r\n", uids.join(" ")).as_bytes(),
            );
        } else if upper.starts_with("UID FETCH ") {
            let after = &rest["UID FETCH ".len()..];
            let (uid_set, items_str) = after.split_once(' ').unwrap_or(("", ""));
            let wanted: BTreeSet<u32> = uid_set
                .split(',')
                .filter_map(|s| s.parse::<u32>().ok())
                .collect();
            let items_up = items_str.to_ascii_uppercase();
            for (idx, msg) in messages.iter().enumerate() {
                if !wanted.contains(&msg.uid) {
                    continue;
                }
                let seq = idx + 1;
                let sz = msg.raw_eml.len();
                if items_up.contains("BODY.PEEK[]") {
                    let _ = reader.get_mut().write_all(
                        format!(
                            "* {seq} FETCH (UID {} RFC822.SIZE {sz} BODY[] {{{sz}}}\r\n",
                            msg.uid
                        )
                        .as_bytes(),
                    );
                    let _ = reader.get_mut().write_all(&msg.raw_eml);
                    let _ = reader.get_mut().write_all(b")\r\n");
                } else if items_up.contains("BODYSTRUCTURE") {
                    let _ = reader.get_mut().write_all(
                        format!(
                            "* {seq} FETCH (UID {} RFC822.SIZE {sz} INTERNALDATE \"{}\" BODYSTRUCTURE {} BODY[HEADER.FIELDS (FROM SUBJECT DATE MESSAGE-ID)] {{{}}}\r\n",
                            msg.uid,
                            msg.internal_date,
                            msg.bodystructure,
                            msg.header_fields.len()
                        )
                        .as_bytes(),
                    );
                    let _ = reader.get_mut().write_all(&msg.header_fields);
                    let _ = reader.get_mut().write_all(b")\r\n");
                } else {
                    let _ = reader.get_mut().write_all(
                        format!("* {seq} FETCH (UID {} RFC822.SIZE {sz})\r\n", msg.uid).as_bytes(),
                    );
                }
            }
            let _ = reader
                .get_mut()
                .write_all(format!("{tag} OK UID FETCH done\r\n").as_bytes());
        } else if upper == "LOGOUT" {
            let _ = reader
                .get_mut()
                .write_all(format!("* BYE Bye\r\n{tag} OK LOGOUT done\r\n").as_bytes());
            let _ = reader.get_mut().flush();
            break;
        } else {
            let _ = reader
                .get_mut()
                .write_all(format!("{tag} BAD Unsupported\r\n").as_bytes());
        }
        let _ = reader.get_mut().flush();
    }
}

#[test]
fn mail_accounts_crud_encrypts_at_rest_and_never_leaks_secret() {
    let tmp = WbTmp::new("mail-crud");
    let vault = tmp.0.join("pass-vault");
    let server = WorkbenchServer::start(WorkbenchOptions {
        port: 0,
        open_browser: false,
        initial_vault: None,
    })
    .unwrap();
    let addr = server.addr();
    let tok = server.token().to_string();

    // 1. Bootstrap advertises features.mail_sync = true
    let (st, boot) = get_json(addr, "/api/bootstrap", &tok);
    assert_eq!(st, 200);
    assert_eq!(boot["features"]["mail_sync"], true);

    // 2. Init passphrase-protected Format 6 vault
    let (st, init_res) = post_json(
        addr,
        "/api/vault/init",
        &tok,
        &json!({
            "path": vault.display().to_string(),
            "protection": "passphrase",
            "passphrase": "vault-master-password-99"
        }),
    );
    assert_eq!(st, 200, "init failed: {init_res}");

    // 3. Initial GET /api/mail/accounts returns protection="passphrase" and presets
    let (st, list0) = get_json(addr, "/api/mail/accounts", &tok);
    assert_eq!(st, 200, "list failed: {list0}");
    assert_eq!(list0["ok"], true);
    assert_eq!(list0["protection"], "passphrase");
    assert_eq!(list0["accounts"].as_array().unwrap().len(), 0);
    assert!(list0["presets"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["id"] == "gmail"));

    // 4. Create account with spaced Gmail App Password
    let (st, saved) = post_json(
        addr,
        "/api/mail/accounts/save",
        &tok,
        &json!({
            "provider": "gmail",
            "label": "主 Gmail 账单",
            "host": "imap.gmail.com",
            "port": 993,
            "username": "alice.billing@gmail.com",
            "secret": "abcd efgh ijkl mnop",
            "save_secret": true,
            "mailbox": "SubVault/发票",
            "proxy_url": "http://127.0.0.1:7890",
            "default_days": 90,
            "search_query": "receipt OR 发票",
            "extract_pdf_attachments": true
        }),
    );
    assert_eq!(st, 200, "save failed: {saved}");
    let acc = &saved["account"];
    let acc_id = acc["account_id"].as_str().unwrap().to_string();
    assert_eq!(acc["has_saved_secret"], true);
    assert!(acc.get("secret").is_none());
    assert!(acc.get("secret_enc").is_none());

    // 5. GET /api/mail/accounts never exposes secret or secret_enc
    let (st, list1) = get_json(addr, "/api/mail/accounts", &tok);
    assert_eq!(st, 200);
    let raw_json = serde_json::to_string(&list1).unwrap();
    assert!(!raw_json.contains("abcd"));
    assert!(!raw_json.contains("mnop"));
    assert!(!raw_json.contains("secret_enc"));
    assert_eq!(list1["accounts"][0]["has_saved_secret"], true);

    // 6. Verify ZERO plaintext appears in vault.db on disk in passphrase mode!
    let db_bytes = fs::read(vault.join("vault.db")).unwrap();
    for sensitive in [
        "abcd efgh ijkl mnop",
        "abcdefghijklmnop",
        "alice.billing@gmail.com",
        "主 Gmail 账单",
        "imap.gmail.com",
        "SubVault/发票",
        "http://127.0.0.1:7890",
        "receipt OR 发票",
    ] {
        assert!(
            !bytes_contain(&db_bytes, sensitive.as_bytes()),
            "plaintext leaked in vault.db: {sensitive}"
        );
    }

    // 7. Editing existing account with empty secret and save_secret=true preserves secret
    let (st, upd1) = post_json(
        addr,
        "/api/mail/accounts/save",
        &tok,
        &json!({
            "account_id": acc_id,
            "provider": "gmail",
            "label": "主 Gmail 账单-改名",
            "host": "imap.gmail.com",
            "port": 993,
            "username": "alice.billing@gmail.com",
            "secret": "",
            "save_secret": true,
            "mailbox": "INBOX",
            "proxy_url": "",
            "default_days": 30,
            "search_query": "",
            "extract_pdf_attachments": true
        }),
    );
    assert_eq!(st, 200, "update1 failed: {upd1}");
    assert_eq!(upd1["account"]["has_saved_secret"], true);
    assert_eq!(upd1["account"]["label"], "主 Gmail 账单-改名");

    // 8. Editing with save_secret=false clears stored secret
    let (st, upd2) = post_json(
        addr,
        "/api/mail/accounts/save",
        &tok,
        &json!({
            "account_id": acc_id,
            "provider": "gmail",
            "label": "主 Gmail 账单-免存密",
            "host": "imap.gmail.com",
            "port": 993,
            "username": "alice.billing@gmail.com",
            "save_secret": false,
            "mailbox": "INBOX",
            "default_days": 30,
            "extract_pdf_attachments": true
        }),
    );
    assert_eq!(st, 200, "update2 failed: {upd2}");
    assert_eq!(upd2["account"]["has_saved_secret"], false);

    // 9. Delete account cleanly
    let (st, del) = post_json(
        addr,
        "/api/mail/accounts/delete",
        &tok,
        &json!({ "account_id": acc_id }),
    );
    assert_eq!(st, 200, "delete failed: {del}");
    assert_eq!(del["deleted"], true);
    assert_eq!(del["accounts"].as_array().unwrap().len(), 0);

    server.stop();
}

#[test]
fn mail_sync_loopback_mock_imap_preview_sync_pdf_and_incremental_dedup() {
    let tmp = WbTmp::new("mail-sync");
    let vault = tmp.0.join("sync-vault");

    let pdf_bytes = build_minimal_text_pdf(&[
        "INVOICE RECEIPT",
        "Service: ChatGPT Plus Monthly",
        "Total Paid: USD 20.00",
    ]);
    let eml_101 = format!(
        concat!(
            "From: \"OpenAI Billing\" <billing@openai.example>\r\n",
            "To: alice@gmail.example\r\n",
            "Date: Thu, 15 Oct 2026 10:23:14 +0800\r\n",
            "Message-ID: <openai-101@openai.example>\r\n",
            "Subject: Your receipt from OpenAI #101\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=\"MIX101\"\r\n\r\n",
            "--MIX101\r\n",
            "Content-Type: text/html; charset=UTF-8\r\n\r\n",
            "<html><body><h2>Receipt from OpenAI</h2><p>Amount paid: $20.00</p><p>Date paid: 2026-10-15</p></body></html>\r\n",
            "--MIX101\r\n",
            "Content-Type: application/pdf; name=\"invoice-openai.pdf\"\r\n",
            "Content-Disposition: attachment; filename=\"invoice-openai.pdf\"\r\n",
            "Content-Transfer-Encoding: base64\r\n\r\n",
            "{}\r\n",
            "--MIX101--\r\n"
        ),
        B64.encode(&pdf_bytes)
    )
    .into_bytes();
    let hdr_101 = b"From: \"OpenAI Billing\" <billing@openai.example>\r\n\
                    Subject: Your receipt from OpenAI #101\r\n\
                    Date: Thu, 15 Oct 2026 10:23:14 +0800\r\n\
                    Message-ID: <openai-101@openai.example>\r\n\r\n"
        .to_vec();

    let eml_102 = concat!(
        "From: Kestrel Cloud <billing@kestrel.example>\r\n",
        "To: alice@gmail.example\r\n",
        "Date: Fri, 16 Oct 2026 09:00:00 +0800\r\n",
        "Message-ID: <kestrel-102@kestrel.example>\r\n",
        "Subject: Kestrel Cloud Monthly Invoice\r\n",
        "MIME-Version: 1.0\r\n",
        "Content-Type: text/html; charset=UTF-8\r\n\r\n",
        "<html><body><h2>Kestrel Cloud</h2><p>Amount paid: $15.00</p><p>Date paid: 2026-10-16</p></body></html>"
    )
    .as_bytes()
    .to_vec();
    let hdr_102 = b"From: Kestrel Cloud <billing@kestrel.example>\r\n\
                    Subject: Kestrel Cloud Monthly Invoice\r\n\
                    Date: Fri, 16 Oct 2026 09:00:00 +0800\r\n\
                    Message-ID: <kestrel-102@kestrel.example>\r\n\r\n"
        .to_vec();

    let mock = LoopbackMockImap::start(
        "alice@gmail.example".into(),
        "testpass12345678".into(),
        4242,
        vec![
            TestImapMsg {
                uid: 101,
                internal_date: "15-Oct-2026 10:23:14 +0800".into(),
                bodystructure: "((\"TEXT\" \"HTML\" (\"CHARSET\" \"UTF-8\") NIL NIL \"7BIT\" 110 1)(\"APPLICATION\" \"PDF\" (\"NAME\" \"invoice-openai.pdf\") NIL NIL \"BASE64\" 600) \"MIXED\")".into(),
                header_fields: hdr_101,
                raw_eml: eml_101,
            },
            TestImapMsg {
                uid: 102,
                internal_date: "16-Oct-2026 09:00:00 +0800".into(),
                bodystructure: "(\"TEXT\" \"HTML\" (\"CHARSET\" \"UTF-8\") NIL NIL \"7BIT\" 110 1)".into(),
                header_fields: hdr_102,
                raw_eml: eml_102,
            },
        ],
    );

    let server = WorkbenchServer::start(WorkbenchOptions {
        port: 0,
        open_browser: false,
        initial_vault: None,
    })
    .unwrap();
    let addr = server.addr();
    let tok = server.token().to_string();

    // Init passphrase vault
    let (st, _) = post_json(
        addr,
        "/api/vault/init",
        &tok,
        &json!({
            "path": vault.display().to_string(),
            "protection": "passphrase",
            "passphrase": "sync-test-passphrase-42"
        }),
    );
    assert_eq!(st, 200);

    // 1. Inline POST /api/mail/test (with spaces in Gmail App Password -> normalized!)
    let (st, test_res) = post_json(
        addr,
        "/api/mail/test",
        &tok,
        &json!({
            "provider": "gmail",
            "host": "127.0.0.1",
            "port": mock.port,
            "username": "alice@gmail.example",
            "secret": "test pass 1234 5678",
            "proxy_url": ""
        }),
    );
    assert_eq!(st, 200, "inline test failed: {test_res}");
    assert_eq!(test_res["ok"], true);
    assert_eq!(test_res["has_gmail_ext"], true);
    let boxes = test_res["mailboxes"].as_array().unwrap();
    assert!(boxes.iter().any(|b| b["name"] == "INBOX"));
    assert!(boxes.iter().any(|b| b["is_gmail_all"] == true));

    // 2. Save account targeting dedicated label `SubVault`
    let (st, save_res) = post_json(
        addr,
        "/api/mail/accounts/save",
        &tok,
        &json!({
            "provider": "gmail",
            "label": "我的 Gmail",
            "host": "127.0.0.1",
            "port": mock.port,
            "username": "alice@gmail.example",
            "secret": "test pass 1234 5678",
            "save_secret": true,
            "mailbox": "SubVault",
            "default_days": 90,
            "search_query": "",
            "extract_pdf_attachments": true
        }),
    );
    assert_eq!(st, 200, "save failed: {save_res}");
    let acc_id = save_res["account"]["account_id"]
        .as_str()
        .unwrap()
        .to_string();

    // 3. Preview -> 2 new items, UID 101 has PDF badge
    let (st, prev1) = post_json(
        addr,
        "/api/mail/preview",
        &tok,
        &json!({ "account_id": acc_id, "mailbox": "SubVault", "days": 90, "search_query": "" }),
    );
    assert_eq!(st, 200, "preview1 failed: {prev1}");
    assert_eq!(prev1["uidvalidity"], 4242);
    let pitems = prev1["items"].as_array().unwrap();
    assert_eq!(pitems.len(), 2);
    let p101 = pitems.iter().find(|i| i["uid"] == 101).unwrap();
    assert_eq!(p101["has_pdf_attachment"], true);
    assert_eq!(p101["already_synced"], false);

    // 4. Sync both UIDs with extract_pdf_attachments=true
    let (st, sync1) = post_json(
        addr,
        "/api/mail/sync",
        &tok,
        &json!({
            "account_id": acc_id,
            "mailbox": "SubVault",
            "uids": [101, 102],
            "extract_pdf_attachments": true
        }),
    );
    assert_eq!(st, 200, "sync1 failed: {sync1}");
    assert_eq!(sync1["synced_count"], 2);
    assert_eq!(sync1["pdf_attachment_count"], 1);
    assert_eq!(sync1["reused_count"], 0);
    assert_eq!(sync1["failed_count"], 0);
    let ws_items = sync1["workspace"]["items"].as_array().unwrap();
    assert_eq!(ws_items.len(), 3, "expected 2 .eml + 1 .pdf in workspace");
    let pdf_item = ws_items
        .iter()
        .find(|i| i["media_type"] == "application/pdf")
        .expect("extracted pdf should be in workspace");
    assert_eq!(pdf_item["amount_fact"]["value"]["amount_text"], "20.00");
    assert_eq!(pdf_item["annotation"]["bill_date"], "2026-10-15");
    assert!(pdf_item["annotation"]["notes"]
        .as_str()
        .unwrap_or("")
        .contains("来自邮件附件：Your receipt from OpenAI #101"));

    // 5. Re-preview marks BOTH UIDs as already_synced = true
    let (st, prev2) = post_json(
        addr,
        "/api/mail/preview",
        &tok,
        &json!({ "account_id": acc_id, "mailbox": "SubVault" }),
    );
    assert_eq!(st, 200, "preview2 failed: {prev2}");
    for it in prev2["items"].as_array().unwrap() {
        assert_eq!(it["already_synced"], true, "expected already_synced: {it}");
    }

    // 6. Verify ZERO plaintext folder/message-id/secret on disk in passphrase vault
    let db_bytes = fs::read(vault.join("vault.db")).unwrap();
    for sensitive in [
        "testpass12345678",
        "alice@gmail.example",
        "我的 Gmail",
        "<openai-101@openai.example>",
        "<kestrel-102@kestrel.example>",
        "SubVault",
    ] {
        assert!(
            !bytes_contain(&db_bytes, sensitive.as_bytes()),
            "plaintext leaked in vault.db: {sensitive}"
        );
    }

    // 7. Verify protocol-level read-only commands ONLY
    let cmds = mock.recorded_commands();
    assert!(cmds
        .iter()
        .any(|c| c.to_ascii_uppercase().starts_with("EXAMINE ")));
    assert!(cmds
        .iter()
        .any(|c| c.to_ascii_uppercase().contains("BODY.PEEK[]")));
    for forbidden in [
        "SELECT ", "STORE ", "EXPUNGE", "DELETE ", "APPEND ", "COPY ", "MOVE ",
    ] {
        assert!(
            !cmds
                .iter()
                .any(|c| c.to_ascii_uppercase().starts_with(forbidden)),
            "forbidden write IMAP command sent: {forbidden}"
        );
    }

    // 8. Export CSV NEVER contains mail account secret
    let (st_csv, _, csv_bytes) = http_req(addr, "GET", "/api/export/csv", &tok, None);
    assert_eq!(st_csv, 200);
    assert!(!bytes_contain(&csv_bytes, b"testpass12345678"));

    // 9. CLI `sync-mail --dry-run` works with passphrase file and sees both UIDs already synced
    let pass_file = tmp.0.join("pass.txt");
    fs::write(&pass_file, "sync-test-passphrase-42\n").unwrap();
    let dry_rep = crate::execute(vec![
        "sync-mail".into(),
        "--vault".into(),
        vault.display().to_string(),
        "--account-id".into(),
        acc_id.clone(),
        "--dry-run".into(),
        "--passphrase-file".into(),
        pass_file.display().to_string(),
    ]);
    assert_eq!(
        dry_rep.code, EXIT_OK,
        "cli dry-run failed: {}",
        dry_rep.body
    );
    assert_eq!(dry_rep.body["outcome"], "DryRun");
    assert_eq!(dry_rep.body["new_count"], 0);
    assert_eq!(dry_rep.body["already_synced_count"], 2);

    // 10. Delete mail account keeps all 3 imported bills intact!
    let (st, del_res) = post_json(
        addr,
        "/api/mail/accounts/delete",
        &tok,
        &json!({ "account_id": acc_id }),
    );
    assert_eq!(st, 200);
    assert_eq!(del_res["deleted"], true);
    let (st, ws_after) = get_json(addr, "/api/workspace", &tok);
    assert_eq!(st, 200);
    assert_eq!(ws_after["items"].as_array().unwrap().len(), 3);

    // 11. CLI forbids raw `--mail-secret` argument
    let cli_rep = crate::execute(vec![
        "sync-mail".into(),
        "--vault".into(),
        vault.display().to_string(),
        "--account-id".into(),
        "mail_dummy".into(),
        "--mail-secret".into(),
        "plain-secret".into(),
    ]);
    assert_eq!(cli_rep.code, EXIT_USAGE);
    assert_eq!(cli_rep.body["reason"], "mail_secret_cli_arg_forbidden");

    server.stop();
}

#[test]
fn shutdown_is_idempotent_and_fast_without_closed_port_stall() {
    let server = WorkbenchServer::start(WorkbenchOptions {
        port: 0,
        open_browser: false,
        initial_vault: None,
    })
    .expect("start workbench");
    let t0 = Instant::now();
    // Simulate CloseRequested -> listener closes -> LoopDestroyed second shutdown -> Drop/stop
    server.request_shutdown();
    thread::sleep(Duration::from_millis(60));
    server.request_shutdown();
    server.stop();
    let elapsed = t0.elapsed();
    assert!(
        elapsed < Duration::from_millis(500),
        "shutdown stalled for {elapsed:?} (expected <500ms)"
    );
}
