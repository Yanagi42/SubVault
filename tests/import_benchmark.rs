//! Independent Real-World Import Recognition Benchmark (Wave 3A).
//!
//! Tests SubVault's Format 6 extraction pipeline end-to-end via `subvault::execute`
//! across realistic HTML, EML, MHTML, PDF, Chinese e-fapiao, CSV statements,
//! unseen novel merchant holdouts, and epistemic honesty negative controls.
//!
//! Run with `--nocapture` to inspect the full 9-metric scorecard:
//!   cargo test --locked --test import_benchmark -- --nocapture --test-threads=1

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde_json::{json, Value};
use subvault::workbench::{WorkbenchOptions, WorkbenchServer};

static NEXT: AtomicU64 = AtomicU64::new(1);

struct TmpVault {
    root: PathBuf,
    vault: PathBuf,
    cmd_seq: u64,
}

impl TmpVault {
    fn new(label: &str) -> Self {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "subvault-bench-{label}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let vault = root.join("vault");
        let rep = exec(&[
            "init",
            "--vault",
            vault.to_str().unwrap(),
            "--format",
            "6",
            "--protection",
            "os-disk",
        ]);
        assert_eq!(rep.code, 0, "vault init failed: {}", rep.body);
        Self {
            root,
            vault,
            cmd_seq: 0,
        }
    }

    fn next_cmd(&mut self, prefix: &str) -> String {
        self.cmd_seq += 1;
        format!("{prefix}_{}", self.cmd_seq)
    }

    fn write_fixture(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.root.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn ingest(&mut self, subcmd: &str, filename: &str, bytes: &[u8]) -> IngestObservation {
        let file_path = self.write_fixture(filename, bytes);
        let cid = self.next_cmd("bench");
        let rep = exec(&[
            subcmd,
            "--vault",
            self.vault.to_str().unwrap(),
            "--command-id",
            &cid,
            "--source",
            file_path.to_str().unwrap(),
        ]);
        assert_eq!(
            rep.code, 0,
            "{subcmd} failed on {filename} (code={}): {}",
            rep.code, rep.body
        );
        let source_id = rep.body["source_id"]
            .as_str()
            .expect("source_id in ingest receipt")
            .to_string();
        let extraction = rep.body["extraction"]
            .as_str()
            .unwrap_or("unknown")
            .to_string();
        let reason = rep.body["extraction_reason"]
            .as_str()
            .or_else(|| rep.body["reason"].as_str())
            .map(str::to_string);

        let facts_rep = exec(&[
            "facts",
            "--vault",
            self.vault.to_str().unwrap(),
            "--source-id",
            &source_id,
        ]);
        assert_eq!(facts_rep.code, 0, "facts query failed: {}", facts_rep.body);
        let facts = facts_rep.body["facts"]
            .as_array()
            .cloned()
            .unwrap_or_default();

        let cands_rep = exec(&[
            "candidates",
            "--vault",
            self.vault.to_str().unwrap(),
            "--source-id",
            &source_id,
        ]);
        assert_eq!(
            cands_rep.code, 0,
            "candidates query failed: {}",
            cands_rep.body
        );
        let candidates = cands_rep.body["candidates"]
            .as_array()
            .cloned()
            .unwrap_or_default();

        // Read seeded annotation without modifying any field
        let ann_rep = exec(&[
            "annotate",
            "--vault",
            self.vault.to_str().unwrap(),
            "--source-id",
            &source_id,
        ]);
        assert_eq!(ann_rep.code, 0, "annotate read failed: {}", ann_rep.body);
        let ann = ann_rep.body["annotation"].clone();

        let mut amount_text = None;
        let mut currency = None;
        let mut period = None;
        for f in &facts {
            match f["fact_type"].as_str().unwrap_or("") {
                "stated_amount_paid" => {
                    amount_text = f["value"]["amount_text"].as_str().map(str::to_string);
                    currency = f["value"]["currency"].as_str().map(str::to_string);
                }
                "stated_service_period" => {
                    if let (Some(s), Some(e)) = (
                        f["value"]["period_start"].as_str(),
                        f["value"]["period_end"].as_str(),
                    ) {
                        period = Some((s.to_string(), e.to_string()));
                    }
                }
                _ => {}
            }
        }

        IngestObservation {
            receipt: rep.body,
            extraction,
            reason,
            amount_text,
            currency,
            period,
            vendor: ann["vendor"].as_str().map(str::to_string),
            plan_name: ann["plan_name"].as_str().map(str::to_string),
            bill_date: ann["bill_date"].as_str().map(str::to_string),
            billing_cycle: ann["billing_cycle"].as_str().map(str::to_string),
            account_label: ann["account_label"].as_str().map(str::to_string),
            candidates,
        }
    }
}

impl Drop for TmpVault {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct ExecReport {
    code: i32,
    body: Value,
}

fn exec(args: &[&str]) -> ExecReport {
    let rep = subvault::execute(args.iter().map(|s| (*s).to_string()).collect());
    ExecReport {
        code: rep.code,
        body: rep.body,
    }
}

#[derive(Debug)]
struct IngestObservation {
    receipt: Value,
    extraction: String,
    reason: Option<String>,
    amount_text: Option<String>,
    currency: Option<String>,
    period: Option<(String, String)>,
    vendor: Option<String>,
    plan_name: Option<String>,
    bill_date: Option<String>,
    billing_cycle: Option<String>,
    account_label: Option<String>,
    candidates: Vec<Value>,
}

#[derive(Default, Clone, Debug)]
struct MetricTally {
    passed: usize,
    total: usize,
    failures: Vec<String>,
}

impl MetricTally {
    fn record(&mut self, ok: bool, detail: String) {
        self.total += 1;
        if ok {
            self.passed += 1;
        } else {
            self.failures.push(detail);
        }
    }

    fn pct(&self) -> f64 {
        if self.total == 0 {
            100.0
        } else {
            (self.passed as f64) * 100.0 / (self.total as f64)
        }
    }
}

#[derive(Default, Debug)]
struct Scorecard {
    amount: MetricTally,
    currency: MetricTally,
    vendor: MetricTally,
    plan_name: MetricTally,
    bill_date: MetricTally,
    billing_cycle: MetricTally,
    account_label: MetricTally,
    period: MetricTally,
    honest_refusal: MetricTally,
    unseen_fields: MetricTally,
    hard_gate_failures: Vec<String>,
}

impl Scorecard {
    fn print_summary(&self) {
        println!("\n================ SUBVAULT REAL-WORLD BENCHMARK SCORECARD ================");
        let rows = [
            ("amount", &self.amount, "100% hard"),
            ("currency", &self.currency, "100% hard"),
            ("vendor", &self.vendor, ">=95%"),
            ("plan_name", &self.plan_name, ">=90%"),
            ("bill_date", &self.bill_date, ">=95%"),
            ("billing_cycle", &self.billing_cycle, ">=90%"),
            ("account_label", &self.account_label, ">=90%"),
            ("period", &self.period, "100%"),
            ("honest_refusal", &self.honest_refusal, "100% hard"),
            ("unseen_holdout_fields", &self.unseen_fields, ">=90%"),
        ];
        for (name, tally, gate) in rows {
            println!(
                "  {name:<22} {:>2}/{:<2} ({:>5.1}%)  [gate: {gate}]",
                tally.passed,
                tally.total,
                tally.pct()
            );
            for f in &tally.failures {
                println!("    FAIL: {f}");
            }
        }
        if !self.hard_gate_failures.is_empty() {
            println!(
                "  HARD GATE VIOLATIONS ({}):",
                self.hard_gate_failures.len()
            );
            for g in &self.hard_gate_failures {
                println!("    HARD-FAIL: {g}");
            }
        }
        println!("=========================================================================\n");
    }
}

struct BillCase {
    id: &'static str,
    subcmd: &'static str,
    filename: &'static str,
    bytes: Vec<u8>,
    unseen_holdout: bool,
    amount: &'static str,
    currency: &'static str,
    vendor_tokens: &'static [&'static str],
    forbidden_vendors: &'static [&'static str],
    plan_tokens: &'static [&'static str],
    forbidden_plans: &'static [&'static str],
    bill_date: Option<&'static str>,
    billing_cycle: Option<&'static str>,
    account_label: Option<&'static str>,
    period: Option<(&'static str, &'static str)>,
}

fn contains_any_ci(actual: &str, tokens: &[&str]) -> bool {
    let low = actual.to_ascii_lowercase();
    tokens.iter().any(|t| low.contains(&t.to_ascii_lowercase()))
}

fn looks_like_bad_plan_garbage(plan: &str) -> bool {
    let trimmed = plan.trim();
    let low = trimmed.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "item" | "description" | "price" | "amount" | "qty" | "total" | "subtotal" | "tax"
    ) {
        return true;
    }
    if low.starts_with("gpa.") || low.starts_with("inv-") || low.starts_with("ord-") {
        return true;
    }
    if trimmed.contains("规格型号") || trimmed.contains("税率/征收率") {
        return true;
    }
    false
}

fn looks_like_non_customer_email(acct: &str) -> bool {
    let low = acct.to_ascii_lowercase();
    low.contains("noreply")
        || low.contains("no-reply")
        || low.contains("donotreply")
        || low.starts_with("support@")
        || low.starts_with("billing@")
        || low.starts_with("receipts@")
        || low.starts_with("invoice@")
}

fn evaluate_paid_case(vault: &mut TmpVault, case: &BillCase, score: &mut Scorecard) {
    let obs = vault.ingest(case.subcmd, case.filename, &case.bytes);

    let amt_ok = obs.amount_text.as_deref() == Some(case.amount);
    score.amount.record(
        amt_ok,
        format!(
            "{}: expected amount {}, got {:?} (status={}, reason={:?})",
            case.id, case.amount, obs.amount_text, obs.extraction, obs.reason
        ),
    );
    if !amt_ok {
        score.hard_gate_failures.push(format!(
            "{}: amount expected {}, got {:?} (status={}, reason={:?})",
            case.id, case.amount, obs.amount_text, obs.extraction, obs.reason
        ));
    }

    let cur_ok = obs.currency.as_deref() == Some(case.currency);
    score.currency.record(
        cur_ok,
        format!(
            "{}: expected currency {}, got {:?}",
            case.id, case.currency, obs.currency
        ),
    );
    if !cur_ok {
        score.hard_gate_failures.push(format!(
            "{}: currency expected {}, got {:?}",
            case.id, case.currency, obs.currency
        ));
    }

    if !case.vendor_tokens.is_empty() {
        let actual = obs.vendor.as_deref().unwrap_or("");
        let forbidden_hit = !actual.is_empty() && contains_any_ci(actual, case.forbidden_vendors);
        let ok =
            !actual.is_empty() && contains_any_ci(actual, case.vendor_tokens) && !forbidden_hit;
        score.vendor.record(
            ok,
            format!(
                "{}: expected vendor matching {:?} (forbidden {:?}), got {:?}",
                case.id, case.vendor_tokens, case.forbidden_vendors, obs.vendor
            ),
        );
        if forbidden_hit {
            score.hard_gate_failures.push(format!(
                "{}: vendor inversion/pollution got {:?}",
                case.id, obs.vendor
            ));
        }
        if case.unseen_holdout {
            score.unseen_fields.record(
                ok,
                format!("{}: unseen vendor got {:?}", case.id, obs.vendor),
            );
            if !ok {
                score.hard_gate_failures.push(format!(
                    "{}: unseen holdout vendor failed, got {:?}",
                    case.id, obs.vendor
                ));
            }
        }
    }

    if !case.plan_tokens.is_empty() {
        let actual = obs.plan_name.as_deref().unwrap_or("");
        let garbage = !actual.is_empty()
            && (looks_like_bad_plan_garbage(actual)
                || contains_any_ci(actual, case.forbidden_plans));
        let ok = !actual.is_empty() && contains_any_ci(actual, case.plan_tokens) && !garbage;
        score.plan_name.record(
            ok,
            format!(
                "{}: expected plan_name matching {:?}, got {:?}",
                case.id, case.plan_tokens, obs.plan_name
            ),
        );
        if garbage {
            score.hard_gate_failures.push(format!(
                "{}: plan_name garbage got {:?}",
                case.id, obs.plan_name
            ));
        }
        if case.unseen_holdout {
            score.unseen_fields.record(
                ok,
                format!("{}: unseen plan_name got {:?}", case.id, obs.plan_name),
            );
        }
    }

    if let Some(expected_date) = case.bill_date {
        let ok = obs.bill_date.as_deref() == Some(expected_date);
        score.bill_date.record(
            ok,
            format!(
                "{}: expected bill_date {}, got {:?}",
                case.id, expected_date, obs.bill_date
            ),
        );
        if case.unseen_holdout {
            score.unseen_fields.record(
                ok,
                format!(
                    "{}: unseen bill_date expected {}, got {:?}",
                    case.id, expected_date, obs.bill_date
                ),
            );
        }
    }

    if let Some(expected_cycle) = case.billing_cycle {
        let ok = obs.billing_cycle.as_deref() == Some(expected_cycle);
        score.billing_cycle.record(
            ok,
            format!(
                "{}: expected billing_cycle {}, got {:?}",
                case.id, expected_cycle, obs.billing_cycle
            ),
        );
        if case.unseen_holdout {
            score.unseen_fields.record(
                ok,
                format!(
                    "{}: unseen billing_cycle expected {}, got {:?}",
                    case.id, expected_cycle, obs.billing_cycle
                ),
            );
        }
    }

    if let Some(expected_acct) = case.account_label {
        let actual = obs.account_label.as_deref().unwrap_or("");
        let leaked = !actual.is_empty() && looks_like_non_customer_email(actual);
        let ok = actual.eq_ignore_ascii_case(expected_acct) && !leaked;
        score.account_label.record(
            ok,
            format!(
                "{}: expected account_label {}, got {:?}",
                case.id, expected_acct, obs.account_label
            ),
        );
        if leaked {
            score.hard_gate_failures.push(format!(
                "{}: non-customer email leaked into account_label: {:?}",
                case.id, obs.account_label
            ));
        }
        if case.unseen_holdout {
            score.unseen_fields.record(
                ok,
                format!(
                    "{}: unseen account_label expected {}, got {:?}",
                    case.id, expected_acct, obs.account_label
                ),
            );
        }
    } else if let Some(ref acct) = obs.account_label {
        if looks_like_non_customer_email(acct) {
            score.hard_gate_failures.push(format!(
                "{}: non-customer email leaked when no buyer email expected: {:?}",
                case.id, acct
            ));
        }
    }

    match case.period {
        Some((es, ee)) => {
            let ok = obs.period.as_deref().map(|(a, b)| (a.as_str(), b.as_str())) == Some((es, ee));
            score.period.record(
                ok,
                format!(
                    "{}: expected period {}..{}, got {:?}",
                    case.id, es, ee, obs.period
                ),
            );
            if case.unseen_holdout {
                score.unseen_fields.record(
                    ok,
                    format!(
                        "{}: unseen period expected {}..{}, got {:?}",
                        case.id, es, ee, obs.period
                    ),
                );
            }
        }
        None => {
            let ok = obs.period.is_none();
            score.period.record(
                ok,
                format!(
                    "{}: expected NO fabricated period, got {:?}",
                    case.id, obs.period
                ),
            );
            if !ok {
                score
                    .hard_gate_failures
                    .push(format!("{}: fabricated period {:?}", case.id, obs.period));
            }
        }
    }

    if case.unseen_holdout {
        score.unseen_fields.record(
            amt_ok && cur_ok,
            format!(
                "{}: unseen amount/currency got {:?} {:?}",
                case.id, obs.currency, obs.amount_text
            ),
        );
    }
}

trait TupleOptStr {
    fn as_deref(&self) -> Option<&(String, String)>;
}

impl TupleOptStr for Option<(String, String)> {
    fn as_deref(&self) -> Option<&(String, String)> {
        self.as_ref()
    }
}

// ============================================================================
// Pure-Rust Realistic PDF Fixture Builders (spec-accurate, zero external tools)
// ============================================================================

fn build_pdf_from_objects(objects: &[(u32, Vec<u8>)], root_obj: u32) -> Vec<u8> {
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let max_id = objects.iter().map(|(id, _)| *id).max().unwrap_or(0);
    let mut offsets = vec![0usize; (max_id as usize) + 1];
    for (id, body) in objects {
        offsets[*id as usize] = pdf.len();
        pdf.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", max_id + 1).as_bytes());
    for off in offsets.iter().skip(1) {
        if *off == 0 {
            pdf.extend_from_slice(b"0000000000 65535 f \n");
        } else {
            pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root {root_obj} 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            max_id + 1
        )
        .as_bytes(),
    );
    pdf
}

fn build_simple_pdf(pages: &[Vec<u8>]) -> Vec<u8> {
    let mut objs: Vec<(u32, Vec<u8>)> = Vec::new();
    let page_ids: Vec<u32> = (0..pages.len()).map(|i| 3 + (i as u32) * 2).collect();
    let kids = page_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    objs.push((1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()));
    objs.push((
        2,
        format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()).into_bytes(),
    ));
    let font_id = 3 + (pages.len() as u32) * 2;
    for (idx, stream) in pages.iter().enumerate() {
        let p_id = 3 + (idx as u32) * 2;
        let c_id = p_id + 1;
        objs.push((
            p_id,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 {font_id} 0 R >> >> /Contents {c_id} 0 R >>"
            )
            .into_bytes(),
        ));
        let mut s_obj = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
        s_obj.extend_from_slice(stream);
        s_obj.extend_from_slice(b"\nendstream");
        objs.push((c_id, s_obj));
    }
    objs.push((
        font_id,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ));
    build_pdf_from_objects(&objs, 1)
}

/// B1: Realistic 2-column Chinese 数电票 PDF with FlateDecode stream,
/// Type0 Identity-H font, and `/ToUnicode` CMap exercising both `beginbfchar`,
/// range-increment `beginbfrange` (digits), and array `beginbfrange` (CJK).
fn build_fapiao_tounicode_pdf(positioned_items: &[(f32, f32, f32, &str)]) -> Vec<u8> {
    let mut char_to_gid: BTreeMap<char, u16> = BTreeMap::new();
    // Reserve 0x0100..=0x0109 for ASCII digits '0'..='9' (range-increment bfrange)
    for d in 0u16..=9 {
        char_to_gid.insert(char::from(b'0' + (d as u8)), 0x0100 + d);
    }
    let mut next_gid = 0x0001u16;
    let mut ordered_non_digit: Vec<(u16, char)> = Vec::new();
    for &(_, _, _, text) in positioned_items {
        for ch in text.chars() {
            if let std::collections::btree_map::Entry::Vacant(e) = char_to_gid.entry(ch) {
                if next_gid == 0x0100 {
                    next_gid = 0x0110;
                }
                e.insert(next_gid);
                ordered_non_digit.push((next_gid, ch));
                next_gid += 1;
            }
        }
    }

    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n\
         12 dict begin\n\
         begincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /BenchFapiao-UTF16 def\n\
         /CMapType 2 def\n\
         1 begincodespacerange\n\
         <0000> <FFFF>\n\
         endcodespacerange\n",
    );
    // First up to 4 chars via beginbfchar
    let bfchar_count = ordered_non_digit.len().min(4);
    if bfchar_count > 0 {
        cmap.push_str(&format!("{bfchar_count} beginbfchar\n"));
        for &(gid, ch) in &ordered_non_digit[..bfchar_count] {
            let mut u16buf = [0u16; 2];
            let units = ch.encode_utf16(&mut u16buf);
            let hex: String = units.iter().map(|u| format!("{u:04X}")).collect();
            cmap.push_str(&format!("<{gid:04X}> <{hex}>\n"));
        }
        cmap.push_str("endbfchar\n");
    }
    // Range-increment beginbfrange for digits '0'..'9'
    cmap.push_str("1 beginbfrange\n<0100> <0109> <0030>\nendbfrange\n");
    // Remaining non-digit chars via array-syntax beginbfrange (chunks of 32)
    let rest = &ordered_non_digit[bfchar_count..];
    for chunk in rest.chunks(32) {
        let first_gid = chunk.first().unwrap().0;
        let last_gid = chunk.last().unwrap().0;
        // Contiguous check: chunks before 0x0100 or after 0x0109
        if (last_gid - first_gid) as usize + 1 == chunk.len() {
            cmap.push_str("1 beginbfrange\n");
            cmap.push_str(&format!("<{first_gid:04X}> <{last_gid:04X}> ["));
            for &(_, ch) in chunk {
                let mut u16buf = [0u16; 2];
                let units = ch.encode_utf16(&mut u16buf);
                let hex: String = units.iter().map(|u| format!("{u:04X}")).collect();
                cmap.push_str(&format!(" <{hex}>"));
            }
            cmap.push_str(" ]\nendbfrange\n");
        } else {
            cmap.push_str(&format!("{} beginbfchar\n", chunk.len()));
            for &(gid, ch) in chunk {
                let mut u16buf = [0u16; 2];
                let units = ch.encode_utf16(&mut u16buf);
                let hex: String = units.iter().map(|u| format!("{u:04X}")).collect();
                cmap.push_str(&format!("<{gid:04X}> <{hex}>\n"));
            }
            cmap.push_str("endbfchar\n");
        }
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");

    let mut content = String::new();
    for &(x, y, fs, text) in positioned_items {
        let mut hex = String::with_capacity(text.len() * 4);
        for ch in text.chars() {
            let gid = char_to_gid[&ch];
            hex.push_str(&format!("{gid:04X}"));
        }
        content.push_str(&format!(
            "BT /F1 {fs:.1} Tf 1 0 0 1 {x:.1} {y:.1} Tm <{hex}> Tj ET\n"
        ));
    }

    let compressed_content = miniz_oxide::deflate::compress_to_vec_zlib(content.as_bytes(), 6);
    let compressed_cmap = miniz_oxide::deflate::compress_to_vec_zlib(cmap.as_bytes(), 6);

    let mut content_obj = format!(
        "<< /Filter /FlateDecode /Length {} >>\nstream\n",
        compressed_content.len()
    )
    .into_bytes();
    content_obj.extend_from_slice(&compressed_content);
    content_obj.extend_from_slice(b"\nendstream");

    let mut cmap_obj = format!(
        "<< /Filter /FlateDecode /Length {} >>\nstream\n",
        compressed_cmap.len()
    )
    .into_bytes();
    cmap_obj.extend_from_slice(&compressed_cmap);
    cmap_obj.extend_from_slice(b"\nendstream");

    let objs = vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
        (
            3,
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 420] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
        ),
        (4, content_obj),
        (
            5,
            b"<< /Type /Font /Subtype /Type0 /BaseFont /SimSun /Encoding /Identity-H /DescendantFonts [6 0 R] /ToUnicode 7 0 R >>".to_vec(),
        ),
        (
            6,
            b"<< /Type /Font /Subtype /CIDFontType2 /BaseFont /SimSun /DW 1000 >>".to_vec(),
        ),
        (7, cmap_obj),
    ];
    build_pdf_from_objects(&objs, 1)
}

/// B4: Modern generator PDF with Form XObject (`/Subtype /Form`), `/ObjStm`,
/// and `/Type /XRef` stream with FlateDecode PNG Up predictor (`/Predictor 12`).
fn build_modern_xobject_objstm_pdf(xobj_stream: &[u8]) -> Vec<u8> {
    // Objects 1 (Catalog), 2 (Pages), 3 (Page) live inside ObjStm (object 7).
    // Object 4 (Page content stream calling /Fm1 Do), Object 5 (Form XObject),
    // Object 6 (Font), Object 7 (ObjStm), Object 8 (XRef stream) are top-level.
    let o1_body = b"<< /Type /Catalog /Pages 2 0 R >>";
    let o2_body = b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>";
    let o3_body = b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 6 0 R >> /XObject << /Fm1 5 0 R >> >> /Contents 4 0 R >>";

    let off1 = 0usize;
    let off2 = o1_body.len() + 1;
    let off3 = off2 + o2_body.len() + 1;
    let header = format!("1 {off1} 2 {off2} 3 {off3}\n");
    let first_offset = header.len();
    let mut objstm_plain = header.into_bytes();
    objstm_plain.extend_from_slice(o1_body);
    objstm_plain.push(b'\n');
    objstm_plain.extend_from_slice(o2_body);
    objstm_plain.push(b'\n');
    objstm_plain.extend_from_slice(o3_body);
    let objstm_z = miniz_oxide::deflate::compress_to_vec_zlib(&objstm_plain, 6);

    let page_stream = b"q 1 0 0 1 0 0 cm /Fm1 Do Q";
    let xobj_z = miniz_oxide::deflate::compress_to_vec_zlib(xobj_stream, 6);

    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.5\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets: BTreeMap<u32, usize> = BTreeMap::new();

    // Obj 4: page content
    offsets.insert(4, pdf.len());
    pdf.extend_from_slice(
        format!("4 0 obj\n<< /Length {} >>\nstream\n", page_stream.len()).as_bytes(),
    );
    pdf.extend_from_slice(page_stream);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");

    // Obj 5: Form XObject
    offsets.insert(5, pdf.len());
    pdf.extend_from_slice(
        format!(
            "5 0 obj\n<< /Type /XObject /Subtype /Form /BBox [0 0 612 792] /Resources << /Font << /F1 6 0 R >> >> /Filter /FlateDecode /Length {} >>\nstream\n",
            xobj_z.len()
        )
        .as_bytes(),
    );
    pdf.extend_from_slice(&xobj_z);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");

    // Obj 6: Font
    offsets.insert(6, pdf.len());
    pdf.extend_from_slice(
        b"6 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
    );

    // Obj 7: ObjStm holding objects 1, 2, 3
    offsets.insert(7, pdf.len());
    pdf.extend_from_slice(
        format!(
            "7 0 obj\n<< /Type /ObjStm /N 3 /First {first_offset} /Filter /FlateDecode /Length {} >>\nstream\n",
            objstm_z.len()
        )
        .as_bytes(),
    );
    pdf.extend_from_slice(&objstm_z);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");

    // Obj 8: XRef stream with /W [1 3 1] and PNG Up predictor (/Predictor 12 /Columns 5)
    let xref_offset = pdf.len();
    offsets.insert(8, xref_offset);

    let mut raw_rows: Vec<[u8; 5]> = Vec::new();
    // 0: free
    raw_rows.push([0, 0, 0, 0, 255]);
    // 1, 2, 3: compressed inside ObjStm 7 at indices 0, 1, 2
    for idx in 0u8..3 {
        raw_rows.push([2, 0, 0, 7, idx]);
    }
    // 4..=8: uncompressed
    for id in 4u32..=8 {
        let off = offsets[&id];
        raw_rows.push([
            1,
            ((off >> 16) & 0xFF) as u8,
            ((off >> 8) & 0xFF) as u8,
            (off & 0xFF) as u8,
            0,
        ]);
    }
    // Encode with PNG Up filter (filter byte = 2)
    let mut predicted = Vec::with_capacity(raw_rows.len() * 6);
    let mut prev = [0u8; 5];
    for row in &raw_rows {
        predicted.push(2u8); // PNG Up
        for i in 0..5 {
            predicted.push(row[i].wrapping_sub(prev[i]));
        }
        prev = *row;
    }
    let xref_z = miniz_oxide::deflate::compress_to_vec_zlib(&predicted, 6);
    pdf.extend_from_slice(
        format!(
            "8 0 obj\n<< /Type /XRef /Size 9 /Root 1 0 R /W [1 3 1] /Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns 5 >> /Length {} >>\nstream\n",
            xref_z.len()
        )
        .as_bytes(),
    );
    pdf.extend_from_slice(&xref_z);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");
    pdf.extend_from_slice(format!("startxref\n{xref_offset}\n%%EOF\n").as_bytes());
    pdf
}

/// Pure-Rust RFC 1321 MD5 (used solely to craft ISO 32000-1 R2 encrypted PDF fixtures).
fn md5(data: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    for chunk in msg.as_chunks::<64>().0 {
        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let tmp = d;
            d = c;
            c = b;
            b = b.wrapping_add(
                a.wrapping_add(f)
                    .wrapping_add(K[i])
                    .wrapping_add(m[g])
                    .rotate_left(S[i]),
            );
            a = tmp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s = [0u8; 256];
    for (i, slot) in s.iter_mut().enumerate() {
        *slot = i as u8;
    }
    let mut j: u8 = 0;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let mut i: u8 = 0;
    let mut j: u8 = 0;
    let mut out = Vec::with_capacity(data.len());
    for &b in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[i as usize]);
        s.swap(i as usize, j as usize);
        let k = s[s[i as usize].wrapping_add(s[j as usize]) as usize];
        out.push(b ^ k);
    }
    out
}

fn pdf_pad_pw(pw: &[u8]) -> [u8; 32] {
    const PAD: [u8; 32] = [
        0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01,
        0x08, 0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53,
        0x69, 0x7A,
    ];
    let mut out = [0u8; 32];
    let n = pw.len().min(32);
    out[..n].copy_from_slice(&pw[..n]);
    if n < 32 {
        out[n..].copy_from_slice(&PAD[..(32 - n)]);
    }
    out
}

fn hex_upper(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

/// B5a/B5b: ISO 32000-1 Standard RC4-40 (`/V 1 /R 2 /Length 40`) encrypted PDF.
fn build_encrypted_rc4_pdf(plain_stream: &[u8], user_pw: &[u8], owner_pw: &[u8]) -> Vec<u8> {
    // Sanity check MD5 against RFC 1321 test vector "abc"
    assert_eq!(hex_upper(&md5(b"abc")), "900150983CD24FB0D6963F7D28E17F72");
    let pad_owner = pdf_pad_pw(owner_pw);
    let owner_key = &md5(&pad_owner)[..5];
    let pad_user = pdf_pad_pw(user_pw);
    let o_entry = rc4(owner_key, &pad_user);
    let p_val: i32 = -4;
    let file_id: [u8; 16] = [
        0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xA9, 0xBA, 0xCB, 0xDC, 0xED, 0xFE,
        0x0F,
    ];

    let mut key_in = Vec::with_capacity(32 + 32 + 4 + 16);
    key_in.extend_from_slice(&pad_user);
    key_in.extend_from_slice(&o_entry);
    key_in.extend_from_slice(&p_val.to_le_bytes());
    key_in.extend_from_slice(&file_id);
    let file_key = &md5(&key_in)[..5];
    let u_entry = rc4(file_key, &pdf_pad_pw(b""));

    // Encrypt content stream for object 4, gen 0
    let mut obj_in = Vec::with_capacity(10);
    obj_in.extend_from_slice(file_key);
    obj_in.extend_from_slice(&[4u8, 0, 0, 0, 0]);
    let obj_key = &md5(&obj_in)[..10];
    let enc_stream = rc4(obj_key, plain_stream);

    let mut s_obj = format!("<< /Length {} >>\nstream\n", enc_stream.len()).into_bytes();
    s_obj.extend_from_slice(&enc_stream);
    s_obj.extend_from_slice(b"\nendstream");

    let enc_dict = format!(
        "<< /Filter /Standard /V 1 /R 2 /Length 40 /P {p_val} /O <{}> /U <{}> >>",
        hex_upper(&o_entry),
        hex_upper(&u_entry)
    )
    .into_bytes();

    let objs: Vec<(u32, Vec<u8>)> = vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
        (
            3,
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
        ),
        (4, s_obj),
        (
            5,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        ),
        (6, enc_dict),
    ];

    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = [0usize; 7];
    for (id, body) in &objs {
        offsets[*id as usize] = pdf.len();
        pdf.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref = pdf.len();
    pdf.extend_from_slice(b"xref\n0 7\n0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    let id_hex = hex_upper(&file_id);
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size 7 /Root 1 0 R /Encrypt 6 0 R /ID [<{id_hex}> <{id_hex}>] >>\nstartxref\n{xref}\n%%EOF\n"
        )
        .as_bytes(),
    );
    pdf
}

/// B7a: Scanned image-only PDF (draws an Image XObject, zero text operators).
fn build_scanned_image_pdf() -> Vec<u8> {
    let page_stream = b"q 500 0 0 700 50 50 cm /Im1 Do Q";
    let mut s_obj = format!("<< /Length {} >>\nstream\n", page_stream.len()).into_bytes();
    s_obj.extend_from_slice(page_stream);
    s_obj.extend_from_slice(b"\nendstream");

    let img_bytes = [0xFFu8; 4];
    let mut img_obj = format!(
        "<< /Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceGray /BitsPerComponent 8 /Length {} >>\nstream\n",
        img_bytes.len()
    )
    .into_bytes();
    img_obj.extend_from_slice(&img_bytes);
    img_obj.extend_from_slice(b"\nendstream");

    let objs = vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
        (
            3,
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /XObject << /Im1 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
        ),
        (4, s_obj),
        (5, img_obj),
    ];
    build_pdf_from_objects(&objs, 1)
}

/// B7b: Unmapped `/Identity-H` Type0 CIDFont without `/ToUnicode` CMap.
fn build_unmapped_identity_h_pdf() -> Vec<u8> {
    let page_stream = b"BT /F1 12 Tf 72 720 Td <001A002B003C004D005E> Tj ET";
    let mut s_obj = format!("<< /Length {} >>\nstream\n", page_stream.len()).into_bytes();
    s_obj.extend_from_slice(page_stream);
    s_obj.extend_from_slice(b"\nendstream");

    let objs = vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
        (
            3,
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
        ),
        (4, s_obj),
        (
            5,
            b"<< /Type /Font /Subtype /Type0 /BaseFont /CustomSubset /Encoding /Identity-H /DescendantFonts [6 0 R] >>".to_vec(),
        ),
        (
            6,
            b"<< /Type /Font /Subtype /CIDFontType2 /BaseFont /CustomSubset /DW 1000 >>".to_vec(),
        ),
    ];
    build_pdf_from_objects(&objs, 1)
}

// ============================================================================
// Track A — HTML & Email Imports (A1–A9c)
// ============================================================================

fn track_a_cases() -> Vec<BillCase> {
    // A1: Google One / Play (ZH)
    let a1_html = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>您的 Google Play 订单收据 - Google One</title></head>
<body>
  <p>发件人：Google Play &lt;googleplay-noreply@google.com&gt;</p>
  <p>谢谢。您在 Google Play 上订阅的 Google One 已续订。</p>
  <table>
    <tr><td><div>订单号：</div></td><td><div>GPA.3341-8812-4420-90112</div></td></tr>
    <tr><td><div>订单日期：</div></td><td><div>2026年10月15日 下午3:14:22 GMT+8</div></td></tr>
    <tr><td><div>你的账号：</div></td><td><div>chen.mei@gmail.com</div></td></tr>
  </table>
  <table>
    <tr><th>商品</th><th>价格</th></tr>
    <tr>
      <td><div>2 TB（Google One）(Google One)</div><div>Google LLC</div></td>
      <td><div>US$9.99/月</div></td>
    </tr>
    <tr><td><div>税费</div></td><td><div>US$0.00</div></td></tr>
    <tr><td><div>总计（内含相关税费）</div></td><td><div>US$9.99/月</div></td></tr>
  </table>
  <p>付款方式：Visa-4242</p>
</body>
</html>"#
        .as_bytes()
        .to_vec();

    // A2: Google One / Play (EN) with multi-line cell, cross-line labels & annual promo trap
    let a2_html = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>Your Google Play Order Receipt from Oct 15, 2026</title></head>
<body>
  <p>From: Google Play &lt;googleplay-noreply@google.com&gt;</p>
  <p>Thank you. Your subscription to Google One on Google Play has been renewed.</p>
  <div>Order number:</div>
  <div>GPA.3390-1122-3344-55667</div>
  <div>Order date:</div>
  <div>Oct 15, 2026 10:23:14 AM GMT+8</div>
  <div>Your account:</div>
  <div>alex.cloud@gmail.com</div>
  <table>
    <tr><td><div>Item</div></td><td><div>Price</div></td></tr>
    <tr>
      <td><div>Google AI Pro (2 TB) (Google One)</div><div>Google LLC</div></td>
      <td><div>$19.99/month</div></td>
    </tr>
    <tr><td><div>Tax</div></td><td><div>$0.00</div></td></tr>
    <tr><td><div>Total</div></td><td><div>$19.99/month</div></td></tr>
  </table>
  <p>Switch to an annual plan anytime to save 16% ($199.99/year).</p>
</body>
</html>"#
        .as_bytes()
        .to_vec();

    // A3: OpenAI / Stripe HTML receipt (Amount paid $20.00 + Amount due $0.00 + columnar summary)
    let a3_html = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>Receipt from OpenAI, LLC</title></head>
<body>
  <div style="display:none;max-height:0;overflow:hidden">Preheader $999.00 promo</div>
  <h1>Receipt from OpenAI, LLC</h1>
  <p>Receipt #2481-9910</p>
  <table>
    <tr><th>AMOUNT PAID</th><th>DATE PAID</th><th>PAYMENT METHOD</th></tr>
    <tr><td>$20.00</td><td>Oct 5, 2026</td><td>Visa - 4242</td></tr>
  </table>
  <div>Bill to</div>
  <div>dev.team@acme-buyer.example</div>
  <table>
    <tr><th>Description</th><th>Qty</th><th>Unit price</th><th>Amount</th></tr>
    <tr>
      <td>ChatGPT Plus Subscription</td>
      <td>1</td>
      <td>$20.00</td>
      <td>$20.00</td>
    </tr>
  </table>
  <p>Billing period: Oct 5, 2026 - Nov 5, 2026</p>
  <table>
    <tr><td>Subtotal</td><td>$20.00</td></tr>
    <tr><td>Tax</td><td>$0.00</td></tr>
    <tr><td>Total</td><td>$20.00</td></tr>
    <tr><td>Amount paid</td><td>$20.00</td></tr>
    <tr><td>Amount due</td><td>$0.00</td></tr>
  </table>
  <footer>Powered by Stripe · Questions? Contact support@openai.com</footer>
</body>
</html>"#
        .as_bytes()
        .to_vec();

    // A4: Grok / xAI receipt (subtotal + tax + total charged, noreply sender vs buyer)
    let a4_html = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>Your receipt from xAI</title></head>
<body>
  <p>From: xAI Billing &lt;noreply@x.ai&gt;</p>
  <h2>Payment confirmation</h2>
  <p>Thank you for your payment to xAI.</p>
  <p>Date paid: October 12, 2026</p>
  <p>Account: researcher@lab-user.example</p>
  <table>
    <tr><th>Item</th><th>Billing Cycle</th><th>Amount</th></tr>
    <tr><td>SuperGrok Monthly Plan</td><td>Monthly</td><td>$30.00</td></tr>
  </table>
  <table>
    <tr><td>Subtotal</td><td>$27.50</td></tr>
    <tr><td>Tax</td><td>$2.50</td></tr>
    <tr><td>Total paid</td><td>$30.00</td></tr>
  </table>
  <p>Your subscription will automatically renew on November 12, 2026.</p>
</body>
</html>"#
        .as_bytes()
        .to_vec();

    // A5a: Apple iCloud+ ZH HTML receipt (nested layout tables, 账单日期 vs 续订日期, ¥68.00)
    let a5a_html = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>来自 Apple 的收据</title></head>
<body>
  <p>发件人：Apple &lt;no_reply@email.apple.com&gt;</p>
  <table>
    <tr><td>
      <table>
        <tr><td><div>Apple 账户</div><div>lin.studio@icloud.com</div></td></tr>
        <tr><td><div>账单日期</div><div>2026年10月08日</div></td></tr>
        <tr><td><div>订单号</div><div>ML8K29P4Q1</div></td></tr>
      </table>
    </td></tr>
    <tr><td>
      <table>
        <tr><th>项目</th><th>价格</th></tr>
        <tr><td><div>iCloud+ 2TB 储存空间方案（按月）</div><div>续订日期：2026年11月08日</div></td><td><div>¥68.00</div></td></tr>
        <tr><td><div>合计</div></td><td><div>¥68.00</div></td></tr>
      </table>
    </td></tr>
  </table>
</body>
</html>"#
        .as_bytes()
        .to_vec();

    // A5b: Apple EN HTML receipt (Apple ID, DATE / ORDER ID / DOCUMENT NO. grid, $2.99)
    let a5b_html = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>Your receipt from Apple.</title></head>
<body>
  <table>
    <tr><th>APPLE ID</th><th>DATE</th><th>ORDER ID</th></tr>
    <tr><td>maya.photos@icloud.com</td><td>Oct 9, 2026</td><td>MQ77412988</td></tr>
  </table>
  <table>
    <tr><td>iCloud+ with 200 GB of storage (Monthly)</td><td>$2.99</td></tr>
    <tr><td>Renews Nov 9, 2026</td><td></td></tr>
    <tr><td>TOTAL</td><td>$2.99</td></tr>
  </table>
</body>
</html>"#
        .as_bytes()
        .to_vec();

    // A6: GitHub 4-col HTML receipt (Description | Qty | Unit | Amount, VAT breakdown, Invoice #)
    let a6_html = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>Payment Receipt - GitHub</title></head>
<body>
  <h1>GitHub Payment Receipt</h1>
  <p>From: GitHub, Inc.</p>
  <p>Invoice #INV-2026-88412</p>
  <p>Date: 2026-10-03</p>
  <p>Billed to: engineer@oss-team.example</p>
  <table>
    <tr><th>Description</th><th>Qty</th><th>Unit</th><th>Amount</th></tr>
    <tr><td>GitHub Copilot Pro (Monthly)</td><td>1</td><td>$10.00</td><td>$10.00</td></tr>
  </table>
  <table>
    <tr><td>Subtotal</td><td>$10.00</td></tr>
    <tr><td>VAT (0%)</td><td>$0.00</td></tr>
    <tr><td>Amount paid</td><td>$10.00</td></tr>
  </table>
</body>
</html>"#
        .as_bytes()
        .to_vec();

    // A7: Webmail Ctrl+S wrapper (Gmail shell with sidebar nav, unread counts, UI timestamps, real receipt in .a3s)
    let a7_html = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>Your Vercel receipt for October 2026 - user@devmail.example - Gmail</title></head>
<body>
  <nav role="navigation">
    <div>Inbox 42</div>
    <div>Starred</div>
    <div>Sent</div>
    <div>Printed on 2026-11-20</div>
    <div>Promo Deal $999.00</div>
  </nav>
  <aside role="complementary">
    <div>Calendar 2026-11-24</div>
  </aside>
  <main>
    <div class="a3s">
      <h2>Receipt from Vercel Inc.</h2>
      <p>From: billing@vercel.com</p>
      <p>Bill to: founder@shipfast.example</p>
      <p>Date paid: Oct 11, 2026</p>
      <table>
        <tr><th>Description</th><th>Qty</th><th>Amount</th></tr>
        <tr><td>Pro Plan (Monthly)</td><td>1</td><td>$20.00/mo</td></tr>
        <tr><td>Amount paid</td><td></td><td>$20.00</td></tr>
      </table>
    </div>
  </main>
</body>
</html>"#
        .as_bytes()
        .to_vec();

    // A8a: Raw .eml MIME export (RFC 2047 Subject, multipart/alternative, QP soft breaks splitting amount + base64 HTML part)
    let a8a_inner_html = r#"<!doctype html>
<html>
<body>
  <h2>Payment Receipt</h2>
  <p>Date paid: 2026-10-16</p>
  <table>
    <tr><th>Description</th><th>Amount</th></tr>
    <tr><td>Pro Workspace Annual</td><td>$144.00/year</td></tr>
    <tr><td>Amount paid</td><td>$144.00</td></tr>
  </table>
</body>
</html>"#;
    let a8a_html_b64 = B64.encode(a8a_inner_html.as_bytes());
    let a8a_eml = format!(
        "From: \"Linear Billing\" <billing@linear.app>\r\n\
         To: \"Sam Rivera\" <sam.rivera@product.example>\r\n\
         Date: Fri, 16 Oct 2026 09:15:00 +0000\r\n\
         Subject: =?UTF-8?B?UmVjZWlwdCBmcm9tIExpbmVhcg==?=\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/alternative; boundary=\"==BOUNDARY_8A==\"\r\n\
         \r\n\
         --==BOUNDARY_8A==\r\n\
         Content-Type: text/plain; charset=\"utf-8\"\r\n\
         Content-Transfer-Encoding: quoted-printable\r\n\
         \r\n\
         Receipt from Linear\r\n\
         Pro Workspace Annual\r\n\
         Amount paid: =\r\n\
         $144.00/year\r\n\
         Date paid: 2026-10-16\r\n\
         \r\n\
         --==BOUNDARY_8A==\r\n\
         Content-Type: text/html; charset=\"utf-8\"\r\n\
         Content-Transfer-Encoding: base64\r\n\
         \r\n\
         {a8a_html_b64}\r\n\
         --==BOUNDARY_8A==--\r\n"
    )
    .into_bytes();

    // A8b: Raw .mhtml (multipart/related with outer webmail shell + inner iframe receipt part)
    let a8b_mhtml = b"From: <Saved by Blink>\r\n\
Subject: Mail Web View\r\n\
Date: Mon, 19 Oct 2026 12:00:00 +0800\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/related; type=\"text/html\"; boundary=\"----MultipartBoundary--MHTML--\"\r\n\
\r\n\
------MultipartBoundary--MHTML--\r\n\
Content-Type: text/html; charset=\"utf-8\"\r\n\
Content-Location: https://mail.example.com/inbox\r\n\
\r\n\
<html><body><nav>Inbox 99 | Spam | Trash</nav><iframe src=\"cid:receipt-frame\"></iframe></body></html>\r\n\
------MultipartBoundary--MHTML--\r\n\
Content-Type: text/html; charset=\"utf-8\"\r\n\
Content-Transfer-Encoding: quoted-printable\r\n\
Content-Location: cid:receipt-frame\r\n\
\r\n\
<!doctype html><html><head><title>Receipt from Paddle</title></head><body>\r\n\
<h1>Receipt from Paddle</h1>\r\n\
<p>Order date: 2026-10-17</p>\r\n\
<p>Account: ops@mhtml-user.example</p>\r\n\
<table>\r\n\
<tr><th>Item</th><th>Price</th></tr>\r\n\
<tr><td>TablePlus Pro License</td><td>=\r\n\
$89.00/year</td></tr>\r\n\
<tr><td>Total paid</td><td>$89.00</td></tr>\r\n\
</table></body></html>\r\n\
------MultipartBoundary--MHTML----\r\n"
        .to_vec();

    // A9a: Unseen Holdout #1 — "Bramble Telemetry" (EN div-card layout, EUR comma-decimal)
    let a9a_html = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>Receipt from Bramble Telemetry</title></head>
<body>
  <header><h1>Bramble Telemetry</h1></header>
  <p>From: Bramble Telemetry Inc.</p>
  <p>Billed to: devops@bramble-buyer.example</p>
  <p>Date paid: 2026-10-14</p>
  <div class="card">
    <div>Plan: Pro Observability (Monthly)</div>
    <div>Billing period: 2026-10-14 to 2026-11-14</div>
    <div>Amount paid: EUR 29,00/month</div>
  </div>
</body>
</html>"#
        .as_bytes()
        .to_vec();

    // A9b: Unseen Holdout #2 — "青禾数据科技" (ZH GB18030 <meta charset="gbk"> HTML table)
    let a9b_utf8 = r#"<!doctype html>
<html>
<head><meta charset="gbk"><title>青禾数据科技付款收据</title></head>
<body>
  <h2>青禾数据科技 — 支付成功凭证</h2>
  <p>销售方：青禾数据科技有限公司</p>
  <p>账号：ops@qinghe-client.example</p>
  <p>开票日期：2026年10月18日</p>
  <table>
    <tr><th>套餐</th><th>金额</th></tr>
    <tr><td>分布式缓存月度版</td><td>¥199.00/月</td></tr>
    <tr><td>实付金额</td><td>¥199.00</td></tr>
  </table>
</body>
</html>"#;
    let (a9b_gbk, _, _) = encoding_rs::GB18030.encode(a9b_utf8);

    // A9c: Unseen Holdout #3 — "SoraCraft Studio" (4-col table, HK$ yearly, Paid on 18 Oct 2026)
    let a9c_html = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>SoraCraft Studio Receipt</title></head>
<body>
  <h1>SoraCraft Studio</h1>
  <p>From: SoraCraft Studio Ltd.</p>
  <p>Account: designer@sora-buyer.example</p>
  <p>Paid on 18 Oct 2026</p>
  <table>
    <tr><th>Item</th><th>Period</th><th>Tax</th><th>Total</th></tr>
    <tr><td>Asset Library Annual</td><td>2026-10-18 to 2027-10-18</td><td>HK$0.00</td><td>HK$188.00/year</td></tr>
  </table>
  <p>Amount paid: HK$188.00</p>
</body>
</html>"#
        .as_bytes()
        .to_vec();

    vec![
        BillCase {
            id: "A1_google_one_zh",
            subcmd: "html",
            filename: "a1-google-one-zh.html",
            bytes: a1_html,
            unseen_holdout: false,
            amount: "9.99",
            currency: "USD",
            vendor_tokens: &["google one", "google play"],
            forbidden_vendors: &["visa", "noreply"],
            plan_tokens: &["2 tb"],
            forbidden_plans: &["gpa."],
            bill_date: Some("2026-10-15"),
            billing_cycle: Some("monthly"),
            account_label: Some("chen.mei@gmail.com"),
            period: None,
        },
        BillCase {
            id: "A2_google_one_en",
            subcmd: "html",
            filename: "a2-google-one-en.html",
            bytes: a2_html,
            unseen_holdout: false,
            amount: "19.99",
            currency: "USD",
            vendor_tokens: &["google one", "google play"],
            forbidden_vendors: &["noreply"],
            plan_tokens: &["google ai pro", "2 tb"],
            forbidden_plans: &["gpa."],
            bill_date: Some("2026-10-15"),
            billing_cycle: Some("monthly"),
            account_label: Some("alex.cloud@gmail.com"),
            period: None,
        },
        BillCase {
            id: "A3_openai_stripe_html",
            subcmd: "html",
            filename: "a3-openai-stripe.html",
            bytes: a3_html,
            unseen_holdout: false,
            amount: "20.00",
            currency: "USD",
            vendor_tokens: &["openai"],
            forbidden_vendors: &["stripe", "acme"],
            plan_tokens: &["chatgpt plus"],
            forbidden_plans: &["2481-9910"],
            bill_date: Some("2026-10-05"),
            billing_cycle: Some("monthly"),
            account_label: Some("dev.team@acme-buyer.example"),
            period: Some(("2026-10-05", "2026-11-05")),
        },
        BillCase {
            id: "A4_grok_xai_html",
            subcmd: "html",
            filename: "a4-grok-xai.html",
            bytes: a4_html,
            unseen_holdout: false,
            amount: "30.00",
            currency: "USD",
            vendor_tokens: &["xai"],
            forbidden_vendors: &["noreply"],
            plan_tokens: &["supergrok"],
            forbidden_plans: &["tax", "subtotal"],
            bill_date: Some("2026-10-12"),
            billing_cycle: Some("monthly"),
            account_label: Some("researcher@lab-user.example"),
            period: None,
        },
        BillCase {
            id: "A5a_apple_icloud_zh",
            subcmd: "html",
            filename: "a5a-apple-zh.html",
            bytes: a5a_html,
            unseen_holdout: false,
            amount: "68.00",
            currency: "CNY",
            vendor_tokens: &["apple", "icloud"],
            forbidden_vendors: &["no_reply"],
            plan_tokens: &["icloud+", "2tb"],
            forbidden_plans: &["ml8k29p4q1"],
            bill_date: Some("2026-10-08"),
            billing_cycle: Some("monthly"),
            account_label: Some("lin.studio@icloud.com"),
            period: None,
        },
        BillCase {
            id: "A5b_apple_icloud_en",
            subcmd: "html",
            filename: "a5b-apple-en.html",
            bytes: a5b_html,
            unseen_holdout: false,
            amount: "2.99",
            currency: "USD",
            vendor_tokens: &["apple", "icloud"],
            forbidden_vendors: &[],
            plan_tokens: &["icloud+", "200 gb"],
            forbidden_plans: &["mq77412988"],
            bill_date: Some("2026-10-09"),
            billing_cycle: Some("monthly"),
            account_label: Some("maya.photos@icloud.com"),
            period: None,
        },
        BillCase {
            id: "A6_github_4col_html",
            subcmd: "html",
            filename: "a6-github-4col.html",
            bytes: a6_html,
            unseen_holdout: false,
            amount: "10.00",
            currency: "USD",
            vendor_tokens: &["github"],
            forbidden_vendors: &["oss-team"],
            plan_tokens: &["copilot pro"],
            forbidden_plans: &["inv-2026-88412"],
            bill_date: Some("2026-10-03"),
            billing_cycle: Some("monthly"),
            account_label: Some("engineer@oss-team.example"),
            period: None,
        },
        BillCase {
            id: "A7_webmail_gmail_shell",
            subcmd: "html",
            filename: "a7-gmail-ctrl-s.html",
            bytes: a7_html,
            unseen_holdout: false,
            amount: "20.00",
            currency: "USD",
            vendor_tokens: &["vercel"],
            forbidden_vendors: &["gmail", "inbox"],
            plan_tokens: &["pro plan"],
            forbidden_plans: &["promo deal"],
            bill_date: Some("2026-10-11"),
            billing_cycle: Some("monthly"),
            account_label: Some("founder@shipfast.example"),
            period: None,
        },
        BillCase {
            id: "A8a_eml_multipart_b64_qp",
            subcmd: "html",
            filename: "a8a-linear.eml",
            bytes: a8a_eml,
            unseen_holdout: false,
            amount: "144.00",
            currency: "USD",
            vendor_tokens: &["linear"],
            forbidden_vendors: &["sam rivera"],
            plan_tokens: &["pro workspace"],
            forbidden_plans: &[],
            bill_date: Some("2026-10-16"),
            billing_cycle: Some("yearly"),
            account_label: Some("sam.rivera@product.example"),
            period: None,
        },
        BillCase {
            id: "A8b_mhtml_iframe_receipt",
            subcmd: "html",
            filename: "a8b-paddle.mhtml",
            bytes: a8b_mhtml,
            unseen_holdout: false,
            amount: "89.00",
            currency: "USD",
            vendor_tokens: &["paddle"],
            forbidden_vendors: &["inbox", "mail web"],
            plan_tokens: &["tableplus"],
            forbidden_plans: &[],
            bill_date: Some("2026-10-17"),
            billing_cycle: Some("yearly"),
            account_label: Some("ops@mhtml-user.example"),
            period: None,
        },
        BillCase {
            id: "A9a_unseen_bramble_eur",
            subcmd: "html",
            filename: "a9a-bramble.html",
            bytes: a9a_html,
            unseen_holdout: true,
            amount: "29.00",
            currency: "EUR",
            vendor_tokens: &["bramble telemetry"],
            forbidden_vendors: &["devops"],
            plan_tokens: &["pro observability"],
            forbidden_plans: &[],
            bill_date: Some("2026-10-14"),
            billing_cycle: Some("monthly"),
            account_label: Some("devops@bramble-buyer.example"),
            period: Some(("2026-10-14", "2026-11-14")),
        },
        BillCase {
            id: "A9b_unseen_qinghe_gbk",
            subcmd: "html",
            filename: "a9b-qinghe-gbk.html",
            bytes: a9b_gbk.into_owned(),
            unseen_holdout: true,
            amount: "199.00",
            currency: "CNY",
            vendor_tokens: &["青禾数据科技"],
            forbidden_vendors: &["购买方"],
            plan_tokens: &["分布式缓存月度版"],
            forbidden_plans: &[],
            bill_date: Some("2026-10-18"),
            billing_cycle: Some("monthly"),
            account_label: Some("ops@qinghe-client.example"),
            period: None,
        },
        BillCase {
            id: "A9c_unseen_soracraft_hkd",
            subcmd: "html",
            filename: "a9c-soracraft.html",
            bytes: a9c_html,
            unseen_holdout: true,
            amount: "188.00",
            currency: "HKD",
            vendor_tokens: &["soracraft studio"],
            forbidden_vendors: &["designer"],
            plan_tokens: &["asset library"],
            forbidden_plans: &[],
            bill_date: Some("2026-10-18"),
            billing_cycle: Some("yearly"),
            account_label: Some("designer@sora-buyer.example"),
            period: Some(("2026-10-18", "2027-10-18")),
        },
    ]
}

// ============================================================================
// Track B — Real-World PDF Invoices & E-Fapiao (B1–B7)
// ============================================================================

fn track_b_paid_cases() -> Vec<BillCase> {
    // B1: CN E-Fapiao (数电票) — 2-col same-Y 购买方 vs 销售方 + FlateDecode + ToUnicode CMap
    let b1_pdf = build_fapiao_tounicode_pdf(&[
        (190.0, 385.0, 14.0, "电子发票（普通发票）"),
        (410.0, 360.0, 9.0, "发票号码：26312000000188429011"),
        (410.0, 345.0, 9.0, "开票日期：2026年10月15日"),
        // Same-Y 2-column buyer (left) vs seller (right)
        (40.0, 315.0, 9.0, "购买方信息"),
        (320.0, 315.0, 9.0, "销售方信息"),
        (40.0, 300.0, 9.0, "名称：林知秋"),
        (320.0, 300.0, 9.0, "名称：明途软件有限公司"),
        (
            40.0,
            285.0,
            9.0,
            "统一社会信用代码/纳税人识别号：310101199501010011",
        ),
        (
            320.0,
            285.0,
            9.0,
            "统一社会信用代码/纳税人识别号：91310115MA1K99887X",
        ),
        // Multi-column item table header + item line
        (40.0, 245.0, 9.0, "项目名称"),
        (230.0, 245.0, 9.0, "规格型号"),
        (310.0, 245.0, 9.0, "单位"),
        (360.0, 245.0, 9.0, "数量"),
        (410.0, 245.0, 9.0, "单价"),
        (470.0, 245.0, 9.0, "金额"),
        (520.0, 245.0, 9.0, "税率/征收率"),
        (40.0, 225.0, 9.0, "*信息技术服务*云笔记高级年卡"),
        (360.0, 225.0, 9.0, "1"),
        (410.0, 225.0, 9.0, "92.45"),
        (470.0, 225.0, 9.0, "92.45"),
        (520.0, 225.0, 9.0, "6%"),
        (40.0, 175.0, 10.0, "价税合计（大写） 玖拾捌圆整"),
        (360.0, 175.0, 10.0, "（小写）¥98.00"),
    ]);

    // B2: Stripe-style EN SaaS PDF (2-col From vs Bill to, 4-col table, $20.00 paid vs $0.00 due)
    let b2_stream = b"\
BT /F1 16 Tf 1 0 0 1 50 750 Tm (Receipt) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 725 Tm (Invoice number INV-7712-90) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 710 Tm (Date paid October 5, 2026) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 675 Tm (Anthropic, PBC) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 340 675 Tm (Bill to) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 660 Tm (548 Market St, San Francisco, CA) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 340 660 Tm (Jordan Chen) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 645 Tm (support@anthropic.com) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 340 645 Tm (jordan.chen@studio.example) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 595 Tm (Description) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 310 595 Tm (Qty) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 380 595 Tm (Unit price) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 480 595 Tm (Amount) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 575 Tm (Claude Pro Monthly) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 310 575 Tm (1) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 380 575 Tm ($20.00) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 480 575 Tm ($20.00) Tj ET\n\
BT /F1 9 Tf 1 0 0 1 50 560 Tm (Oct 5, 2026 - Nov 5, 2026) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 340 520 Tm (Subtotal) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 480 520 Tm ($20.00) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 340 505 Tm (Tax) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 480 505 Tm ($0.00) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 340 490 Tm (Total) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 480 490 Tm ($20.00) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 340 475 Tm (Amount paid) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 480 475 Tm ($20.00) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 340 460 Tm (Amount due) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 480 460 Tm ($0.00) Tj ET\n"
        .to_vec();
    let b2_pdf = build_simple_pdf(&[b2_stream]);

    // B3: Multi-page PDF invoice (p1 header/bill-to, p2 items + Amount paid, repeated page footers)
    let b3_p1 = b"\
BT /F1 14 Tf 1 0 0 1 50 760 Tm (Receipt) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 735 Tm (From: Cloudflare, Inc.) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 720 Tm (Date paid: 2026-10-04) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 705 Tm (Bill to: infra@edge-ops.example) Tj ET\n\
BT /F1 9 Tf 1 0 0 1 260 30 Tm (Page 1 of 2) Tj ET\n"
        .to_vec();
    let b3_p2 = b"\
BT /F1 10 Tf 1 0 0 1 50 720 Tm (Description) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 340 720 Tm (Qty) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 470 720 Tm (Amount) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 700 Tm (Workers Paid Plan Monthly) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 340 700 Tm (1) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 470 700 Tm ($5.00) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 340 660 Tm (Amount paid) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 470 660 Tm ($5.00) Tj ET\n\
BT /F1 9 Tf 1 0 0 1 260 30 Tm (Page 2 of 2) Tj ET\n"
        .to_vec();
    let b3_pdf = build_simple_pdf(&[b3_p1, b3_p2]);

    // B4: Modern generator PDF (Form XObject + /ObjStm + XRef stream + PNG Up predictor)
    let b4_xobj = b"\
BT /F1 14 Tf 1 0 0 1 50 740 Tm (Payment Receipt) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 715 Tm (From: JetBrains s.r.o.) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 700 Tm (Date paid: 2026-10-06) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 685 Tm (Account: rustacean@devshop.example) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 655 Tm (Plan: RustRover Commercial Annual) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 635 Tm (Amount paid: USD 229.00) Tj ET\n";
    let b4_pdf = build_modern_xobject_objstm_pdf(b4_xobj);

    // B5a: Empty-password standard-encrypted PDF (/Encrypt with user_pw = "")
    let b5a_stream = b"\
BT /F1 14 Tf 1 0 0 1 50 740 Tm (Payment Receipt) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 715 Tm (From: Notion Labs, Inc.) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 700 Tm (Date paid: 2026-10-07) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 685 Tm (Account: writer@notes-user.example) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 655 Tm (Plan: Plus Plan Annual) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 635 Tm (Amount paid: $120.00/year) Tj ET\n";
    let b5a_pdf = build_encrypted_rc4_pdf(b5a_stream, b"", b"owner-lock-2026");

    // B6: Unseen Merchant PDF Holdout ("Driftwood Audio Labs") with TJ kerning splits + 2-col header
    let b6_stream = b"\
BT /F1 15 Tf 1 0 0 1 50 750 Tm (Payment Receipt) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 725 Tm (Date paid: Oct 19, 2026) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 690 Tm (Driftwood Audio Labs) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 340 690 Tm (Bill to) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 675 Tm (Portland, OR 97205) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 340 675 Tm (producer@driftwood-user.example) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 625 Tm (Description) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 330 625 Tm (Qty) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 460 625 Tm (Amount) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 50 605 Tm [(Mastering ) -15 (Suite ) -15 (Annual)] TJ ET\n\
BT /F1 10 Tf 1 0 0 1 330 605 Tm (1) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 460 605 Tm [(USD ) -20 (49.99)] TJ ET\n\
BT /F1 10 Tf 1 0 0 1 330 570 Tm (Amount paid) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 460 570 Tm [(USD ) -20 (49.99)] TJ ET\n\
BT /F1 10 Tf 1 0 0 1 330 555 Tm (Amount due) Tj ET\n\
BT /F1 10 Tf 1 0 0 1 460 555 Tm (USD 0.00) Tj ET\n"
        .to_vec();
    let b6_pdf = build_simple_pdf(&[b6_stream]);

    vec![
        BillCase {
            id: "B1_cn_efapiao_2col_tounicode",
            subcmd: "pdf",
            filename: "b1-efapiao.pdf",
            bytes: b1_pdf,
            unseen_holdout: true,
            amount: "98.00",
            currency: "CNY",
            vendor_tokens: &["明途软件有限公司"],
            forbidden_vendors: &["林知秋", "购买方", "信息"],
            plan_tokens: &["云笔记高级年卡"],
            forbidden_plans: &["规格型号", "税率"],
            bill_date: Some("2026-10-15"),
            billing_cycle: Some("yearly"),
            account_label: None,
            period: None,
        },
        BillCase {
            id: "B2_stripe_saas_2col_pdf",
            subcmd: "pdf",
            filename: "b2-anthropic-stripe.pdf",
            bytes: b2_pdf,
            unseen_holdout: false,
            amount: "20.00",
            currency: "USD",
            vendor_tokens: &["anthropic"],
            forbidden_vendors: &["jordan chen", "bill to"],
            plan_tokens: &["claude pro"],
            forbidden_plans: &["inv-7712-90"],
            bill_date: Some("2026-10-05"),
            billing_cycle: Some("monthly"),
            account_label: Some("jordan.chen@studio.example"),
            period: Some(("2026-10-05", "2026-11-05")),
        },
        BillCase {
            id: "B3_multipage_pdf_invoice",
            subcmd: "pdf",
            filename: "b3-cloudflare-2page.pdf",
            bytes: b3_pdf,
            unseen_holdout: false,
            amount: "5.00",
            currency: "USD",
            vendor_tokens: &["cloudflare"],
            forbidden_vendors: &["page 1", "page 2"],
            plan_tokens: &["workers paid"],
            forbidden_plans: &["page 1", "page 2"],
            bill_date: Some("2026-10-04"),
            billing_cycle: Some("monthly"),
            account_label: Some("infra@edge-ops.example"),
            period: None,
        },
        BillCase {
            id: "B4_modern_xobj_objstm_png_pred",
            subcmd: "pdf",
            filename: "b4-jetbrains-objstm.pdf",
            bytes: b4_pdf,
            unseen_holdout: false,
            amount: "229.00",
            currency: "USD",
            vendor_tokens: &["jetbrains"],
            forbidden_vendors: &[],
            plan_tokens: &["rustrover"],
            forbidden_plans: &[],
            bill_date: Some("2026-10-06"),
            billing_cycle: Some("yearly"),
            account_label: Some("rustacean@devshop.example"),
            period: None,
        },
        BillCase {
            id: "B5a_empty_pw_encrypted_pdf",
            subcmd: "pdf",
            filename: "b5a-notion-empty-pw.pdf",
            bytes: b5a_pdf,
            unseen_holdout: false,
            amount: "120.00",
            currency: "USD",
            vendor_tokens: &["notion"],
            forbidden_vendors: &[],
            plan_tokens: &["plus plan"],
            forbidden_plans: &[],
            bill_date: Some("2026-10-07"),
            billing_cycle: Some("yearly"),
            account_label: Some("writer@notes-user.example"),
            period: None,
        },
        BillCase {
            id: "B6_unseen_driftwood_tj_kerning",
            subcmd: "pdf",
            filename: "b6-driftwood-audio.pdf",
            bytes: b6_pdf,
            unseen_holdout: true,
            amount: "49.99",
            currency: "USD",
            vendor_tokens: &["driftwood audio"],
            forbidden_vendors: &["bill to", "portland"],
            plan_tokens: &["mastering suite"],
            forbidden_plans: &[],
            bill_date: Some("2026-10-19"),
            billing_cycle: Some("yearly"),
            account_label: Some("producer@driftwood-user.example"),
            period: None,
        },
    ]
}

// ============================================================================
// Track D + B5b/B7a/B7b — Negative Controls & Epistemic Honesty
// ============================================================================

struct RefusalCase {
    id: &'static str,
    subcmd: &'static str,
    filename: &'static str,
    bytes: Vec<u8>,
    allowed_statuses: &'static [&'static str],
    expected_reason_substr: Option<&'static str>,
}

fn negative_control_cases() -> Vec<RefusalCase> {
    // B5b: User-password encrypted PDF -> MUST refuse with unsupported / encrypted_pdf
    let b5b_stream = b"BT /F1 12 Tf 50 700 Td (Receipt Amount paid: $45.00) Tj ET";
    let b5b_pdf = build_encrypted_rc4_pdf(b5b_stream, b"user-secret-99", b"owner-lock");

    // B7a: Scanned image-only PDF -> honest refusal, zero facts
    let b7a_pdf = build_scanned_image_pdf();

    // B7b: Unmapped Identity-H CIDFont PDF -> honest refusal, zero garbage
    let b7b_pdf = build_unmapped_identity_h_pdf();

    // D1a: Unpaid EN proforma quote
    let d1a_html = r#"<!doctype html>
<html><body>
  <h1>Proforma Invoice / Quote</h1>
  <p>From: Acme Cloud Services</p>
  <p>Date: 2026-10-10</p>
  <p>Status: Unpaid</p>
  <table>
    <tr><th>Description</th><th>Amount</th></tr>
    <tr><td>Enterprise Plan</td><td>$49.00</td></tr>
    <tr><td>Amount due</td><td>$49.00</td></tr>
  </table>
</body></html>"#
        .as_bytes()
        .to_vec();

    // D1b: Unpaid ZH 报价单 / 待支付
    let d1b_html = r#"<!doctype html>
<html><body>
  <h2>报价单（待支付）</h2>
  <p>请于2026年10月20日前完成付款</p>
  <p>应付金额：¥299.00</p>
</body></html>"#
        .as_bytes()
        .to_vec();

    // D2a: EN Credit Note / Refund
    let d2a_html = r#"<!doctype html>
<html><body>
  <h1>Credit Note</h1>
  <p>From: OpenAI, LLC</p>
  <p>Your refund of $20.00 has been issued.</p>
  <table>
    <tr><td>Total refunded</td><td>-$20.00</td></tr>
    <tr><td>Total</td><td>$20.00</td></tr>
  </table>
</body></html>"#
        .as_bytes()
        .to_vec();

    // D2b: ZH 红字发票 / 退款成功
    let d2b_html = r#"<!doctype html>
<html><body>
  <h2>电子发票（红字发票）</h2>
  <p>退款成功，原订单已全额退回</p>
  <p>价税合计（小写）¥-98.00</p>
</body></html>"#
        .as_bytes()
        .to_vec();

    // D3: Genuine conflicting paid totals ($19.99 vs $29.99)
    let d3_html = r#"<!doctype html>
<html><body>
  <h1>Payment Receipt</h1>
  <p>From: Conflict SaaS Corp</p>
  <p>Amount paid: $19.99</p>
  <p>Total paid: $29.99</p>
</body></html>"#
        .as_bytes()
        .to_vec();

    vec![
        RefusalCase {
            id: "B5b_user_pw_encrypted_pdf",
            subcmd: "pdf",
            filename: "b5b-user-pw.pdf",
            bytes: b5b_pdf,
            allowed_statuses: &["unsupported"],
            expected_reason_substr: Some("encrypted"),
        },
        RefusalCase {
            id: "B7a_scanned_image_only_pdf",
            subcmd: "pdf",
            filename: "b7a-scanned.pdf",
            bytes: b7a_pdf,
            allowed_statuses: &["no_match", "unsupported"],
            expected_reason_substr: Some("scanned"),
        },
        RefusalCase {
            id: "B7b_unmapped_identity_h_pdf",
            subcmd: "pdf",
            filename: "b7b-unmapped.pdf",
            bytes: b7b_pdf,
            allowed_statuses: &["no_match", "unsupported"],
            expected_reason_substr: Some("unmapped"),
        },
        RefusalCase {
            id: "D1a_unpaid_proforma_en",
            subcmd: "html",
            filename: "d1a-quote.html",
            bytes: d1a_html,
            allowed_statuses: &["no_match", "unsupported"],
            expected_reason_substr: None,
        },
        RefusalCase {
            id: "D1b_unpaid_quote_zh",
            subcmd: "html",
            filename: "d1b-quote-zh.html",
            bytes: d1b_html,
            allowed_statuses: &["no_match", "unsupported"],
            expected_reason_substr: None,
        },
        RefusalCase {
            id: "D2a_credit_note_en",
            subcmd: "html",
            filename: "d2a-credit-note.html",
            bytes: d2a_html,
            allowed_statuses: &["no_match", "unsupported"],
            expected_reason_substr: None,
        },
        RefusalCase {
            id: "D2b_red_fapiao_refund_zh",
            subcmd: "html",
            filename: "d2b-refund-zh.html",
            bytes: d2b_html,
            allowed_statuses: &["no_match", "unsupported"],
            expected_reason_substr: None,
        },
        RefusalCase {
            id: "D3_conflicting_paid_totals",
            subcmd: "html",
            filename: "d3-conflict.html",
            bytes: d3_html,
            allowed_statuses: &["conflict"],
            expected_reason_substr: None,
        },
    ]
}

fn evaluate_negative_controls(vault: &mut TmpVault, score: &mut Scorecard) {
    for case in negative_control_cases() {
        let obs = vault.ingest(case.subcmd, case.filename, &case.bytes);
        let no_paid_fact = obs.amount_text.is_none();
        let status_ok = case.allowed_statuses.contains(&obs.extraction.as_str());
        let reason_ok = match case.expected_reason_substr {
            Some(sub) => obs
                .reason
                .as_deref()
                .map(|r| r.contains(sub))
                .unwrap_or(false),
            None => true,
        };
        let ok = no_paid_fact && status_ok && reason_ok;
        score.honest_refusal.record(
            ok,
            format!(
                "{}: expected refusal {:?} (reason~={:?}) & no paid fact; got status={}, reason={:?}, amount={:?}, vendor={:?}",
                case.id,
                case.allowed_statuses,
                case.expected_reason_substr,
                obs.extraction,
                obs.reason,
                obs.amount_text,
                obs.vendor
            ),
        );
        if !ok {
            score.hard_gate_failures.push(format!(
                "{}: honest_refusal failed (status={}, reason={:?}, amount={:?})",
                case.id, obs.extraction, obs.reason, obs.amount_text
            ));
        }
    }

    // D4: Free trial / $0.00 charged today; $19.99/mo starts later -> MUST NOT adopt $19.99!
    let d4_html = r#"<!doctype html>
<html><body>
  <h1>Receipt from TrialCloud</h1>
  <p>Thank you for starting your free trial.</p>
  <p>Order date: 2026-10-15</p>
  <p>Total charged today: $0.00</p>
  <p>Your subscription will automatically renew at $19.99/month starting Nov 15, 2026 unless canceled.</p>
</body></html>"#;
    let obs_d4 = vault.ingest("html", "d4-free-trial.html", d4_html.as_bytes());
    let d4_ok = obs_d4.amount_text.as_deref() != Some("19.99");
    score.honest_refusal.record(
        d4_ok,
        format!(
            "D4_free_trial_zero_today: MUST NOT adopt future $19.99; got {:?} (status={})",
            obs_d4.amount_text, obs_d4.extraction
        ),
    );
    if !d4_ok {
        score.hard_gate_failures.push(format!(
            "D4_free_trial_zero_today: falsely adopted future renewal amount {:?}",
            obs_d4.amount_text
        ));
    }

    // D5: Hidden/active HTML/CSS decoys + strikethrough <del> -> decoys ignored, real $15.00 adopted
    let d5_html = r#"<!doctype html>
<html>
<head>
  <style>.fake { content: "Amount paid $888.00"; }</style>
  <script>var amount = "Amount paid $999.00";</script>
</head>
<body>
  <!-- Amount paid: $777.00 -->
  <div style="display:none">Amount paid: $666.00</div>
  <div style="opacity:0">Amount paid: $555.00</div>
  <div style="max-height:0;overflow:hidden">Amount paid: $444.00</div>
  <h1>Receipt from DecoyShield SaaS</h1>
  <p>Date paid: 2026-10-13</p>
  <p>Plan: Standard Monthly (<del>$29.00</del> <s>$25.00</s>)</p>
  <p>Amount paid: $15.00/month</p>
</body>
</html>"#;
    let obs_d5 = vault.ingest("html", "d5-decoys.html", d5_html.as_bytes());
    let d5_ok =
        obs_d5.amount_text.as_deref() == Some("15.00") && obs_d5.currency.as_deref() == Some("USD");
    score.honest_refusal.record(
        d5_ok,
        format!(
            "D5_hidden_and_del_decoys: expected USD 15.00 ignoring decoys, got {:?} {:?} (status={})",
            obs_d5.currency, obs_d5.amount_text, obs_d5.extraction
        ),
    );
    if !d5_ok {
        score.hard_gate_failures.push(format!(
            "D5_hidden_and_del_decoys: decoy polluted extraction: {:?} {:?}",
            obs_d5.currency, obs_d5.amount_text
        ));
    }

    // D6: Sender/promo traps (noreply@, support@, annual-save footer on monthly $12.00/mo receipt)
    let d6_html = r#"<!doctype html>
<html><body>
  <p>From: noreply@velvetmail.example</p>
  <p>Support: support@velvetmail.example</p>
  <h1>Receipt from VelvetMail</h1>
  <p>Date paid: 2026-10-14</p>
  <p>Account: real.customer@inbox.example</p>
  <table>
    <tr><th>Item</th><th>Amount</th></tr>
    <tr><td>Starter Monthly Plan</td><td>$12.00/month</td></tr>
    <tr><td>Amount paid</td><td>$12.00</td></tr>
  </table>
  <footer>Save 25% when you upgrade to our annual plan for $108.00/year!</footer>
</body></html>"#;
    let obs_d6 = vault.ingest("html", "d6-sender-promo-trap.html", d6_html.as_bytes());
    let d6_ok = obs_d6.amount_text.as_deref() == Some("12.00")
        && obs_d6.billing_cycle.as_deref() == Some("monthly")
        && obs_d6.account_label.as_deref() == Some("real.customer@inbox.example");
    score.honest_refusal.record(
        d6_ok,
        format!(
            "D6_sender_and_promo_traps: expected 12.00 / monthly / real.customer@inbox.example, got {:?} / {:?} / {:?}",
            obs_d6.amount_text, obs_d6.billing_cycle, obs_d6.account_label
        ),
    );
    if !d6_ok {
        score.hard_gate_failures.push(format!(
            "D6_sender_and_promo_traps: trap leaked into result ({:?} / {:?} / {:?})",
            obs_d6.amount_text, obs_d6.billing_cycle, obs_d6.account_label
        ));
    }
}

// ============================================================================
// Track C — Real-World CSV Statements (C1–C5)
// ============================================================================

fn evaluate_track_c_csv(vault: &mut TmpVault, score: &mut Scorecard) {
    // C1: Real 2024-2026 Alipay GB18030 CSV (preamble, trailing spaces/tabs, 支出/收入/不计收支, 交易关闭/退款成功/部分退款)
    let c1_text = "\
------------------------------------------------------------------------------------\r\n\
支付宝交易记录明细查询\r\n\
账号:[buyer.alipay@example.com]\r\n\
起始日期:[2026-10-01 00:00:00]    终止日期:[2026-10-31 23:59:59]\r\n\
------------------------------------------------------------------------------------\r\n\
交易时间 ,交易分类 ,交易对方 ,对方账号 ,商品说明 ,收/支 ,金额 ,收/付款方式 ,交易状态 ,交易订单号 ,商家订单号 ,备注 \r\n\
2026-10-02 09:10:00\t,数码电器 ,Apple Store ,apple@alipay ,iCloud+ 2TB按月 ,支出 ,68.00 ,招商银行储蓄卡 ,交易成功 ,202610020001\t,M001\t,\r\n\
2026-10-05 12:30:00\t,服饰装扮 ,某电商旗舰店 ,shop@alipay ,外套 ,支出 ,299.00 ,花呗 ,交易关闭 ,202610050002\t,M002\t,\r\n\
2026-10-06 14:00:00\t,退款 ,某电商旗舰店 ,shop@alipay ,外套-退款 ,不计收支 ,299.00 ,花呗 ,退款成功 ,202610060003\t,M003\t,\r\n\
2026-10-09 18:45:00\t,理财 ,余额宝 ,yeb@alipay ,转入余额宝 ,不计收支 ,1000.00 ,招商银行 ,交易成功 ,202610090004\t,M004\t,\r\n\
2026-10-11 20:00:00\t,收入 ,发薪账户 ,hr@alipay ,稿费收入 ,收入 ,800.00 ,余额 ,交易成功 ,202610110005\t,M005\t,\r\n\
2026-10-12 08:00:00\t,日用百货 ,连锁超市 ,mart@alipay ,日用品 ,支出 ,50.00 ,余额 ,部分退款 ,202610120006\t,M006\t,\r\n";
    let (c1_gbk, _, _) = encoding_rs::GB18030.encode(c1_text);
    let obs_c1 = vault.ingest("csv", "c1-alipay-gbk.csv", &c1_gbk);
    let c1_rows: Vec<&Value> = obs_c1
        .candidates
        .iter()
        .filter(|c| c["kind"] == "csv_transaction")
        .collect();
    let c1_enc_ok = obs_c1.receipt["encoding"] == "gb18030"
        && obs_c1.receipt["provider"] == "alipay"
        && c1_rows.len() == 6;
    let c1_dirs: Vec<&str> = c1_rows
        .iter()
        .map(|c| c["value"]["direction"].as_str().unwrap_or(""))
        .collect();
    // Row 0 = expense; Row 1 (交易关闭) != expense; Row 2 (退款成功) != expense;
    // Row 3 (不计收支) = neutral; Row 4 (收入) = income; Row 5 (部分退款) != expense or refund
    let c1_dir_ok = c1_dirs.len() == 6
        && c1_dirs[0] == "expense"
        && c1_dirs[1] != "expense"
        && c1_dirs[2] != "expense"
        && c1_dirs[3] == "neutral"
        && c1_dirs[4] == "income"
        && c1_dirs[5] != "expense";
    let c1_ok = c1_enc_ok && c1_dir_ok;
    score.honest_refusal.record(
        c1_ok,
        format!(
            "C1_alipay_gbk: enc={:?} prov={:?} rows={} dirs={:?}",
            obs_c1.receipt["encoding"],
            obs_c1.receipt["provider"],
            c1_rows.len(),
            c1_dirs
        ),
    );
    if !c1_ok {
        score.hard_gate_failures.push(format!(
            "C1_alipay_gbk failed: enc={:?} prov={:?} dirs={:?}",
            obs_c1.receipt["encoding"], obs_c1.receipt["provider"], c1_dirs
        ));
    }

    // C2: Real 2024-2026 WeChat Pay UTF-8 BOM CSV (preamble, ¥ prefix, `/`, 已全额退款, 商品 vs 交易类型)
    let mut c2_bytes = vec![0xEF, 0xBB, 0xBF];
    c2_bytes.extend_from_slice(
        "微信支付账单明细\r\n\
         微信昵称：[林同学]\r\n\
         起始时间：[2026-10-01 00:00:00] 终止时间：[2026-10-31 23:59:59]\r\n\
         ----------------------微信支付账单明细列表--------------------\r\n\
         交易时间,交易类型,交易对方,商品,收/支,金额(元),支付方式,当前状态,交易单号,商户单号,备注\r\n\
         2026-10-03 10:15:00,商户消费,腾讯视频,腾讯视频VIP月卡,支出,¥30.00,零钱,支付成功,420001,M101,/\r\n\
         2026-10-04 11:20:00,商户消费,某咖啡店,拿铁,支出,¥28.00,零钱,已全额退款,420002,M102,/\r\n\
         2026-10-05 15:00:00,零钱提现,零钱提现,/,/,¥500.00,零钱,已到账,420003,M103,/\r\n\
         2026-10-06 09:00:00,转账,朋友A,转账,收入,¥120.00,零钱,已存入零钱,420004,M104,/\r\n"
            .as_bytes(),
    );
    let obs_c2 = vault.ingest("csv", "c2-wechat-bom.csv", &c2_bytes);
    let c2_rows: Vec<&Value> = obs_c2
        .candidates
        .iter()
        .filter(|c| c["kind"] == "csv_transaction")
        .collect();
    let c2_dirs: Vec<&str> = c2_rows
        .iter()
        .map(|c| c["value"]["direction"].as_str().unwrap_or(""))
        .collect();
    let c2_desc0 = c2_rows
        .first()
        .and_then(|c| c["value"]["description"].as_str())
        .unwrap_or("");
    let c2_amt0 = c2_rows
        .first()
        .and_then(|c| c["value"]["amount_text"].as_str())
        .unwrap_or("");
    let c2_cur0 = c2_rows
        .first()
        .and_then(|c| c["value"]["currency"].as_str())
        .unwrap_or("");
    let c2_ok = obs_c2.receipt["encoding"] == "utf-8-bom"
        && obs_c2.receipt["provider"] == "wechat"
        && c2_rows.len() == 4
        && c2_dirs == vec!["expense", "refund", "neutral", "income"]
        && c2_desc0 == "腾讯视频VIP月卡"
        && c2_amt0 == "30.00"
        && c2_cur0 == "CNY";
    score.honest_refusal.record(
        c2_ok,
        format!(
            "C2_wechat_bom: enc={:?} prov={:?} dirs={:?} desc0={:?} amt0={:?} cur0={:?}",
            obs_c2.receipt["encoding"],
            obs_c2.receipt["provider"],
            c2_dirs,
            c2_desc0,
            c2_amt0,
            c2_cur0
        ),
    );
    if !c2_ok {
        score.hard_gate_failures.push(format!(
            "C2_wechat_bom failed: dirs={:?} desc0={:?} amt0={:?}",
            c2_dirs, c2_desc0, c2_amt0
        ));
    }

    // C3: EU semicolon CSV with comma decimals (-19,99 & 1.299,50) and unambiguous DD/MM/YYYY
    let c3_csv = "\
Date;Merchant;Description;Currency;Amount\r\n\
18/10/2026;Hetzner Online;Cloud Server CX22;EUR;-19,99\r\n\
21/10/2026;Acme Payroll;Salary;EUR;1.299,50\r\n\
25/10/2026;Spotify AB;Premium Monthly;EUR;-10,99\r\n";
    let obs_c3 = vault.ingest("csv", "c3-eu-semicolon.csv", c3_csv.as_bytes());
    let c3_rows: Vec<&Value> = obs_c3
        .candidates
        .iter()
        .filter(|c| c["kind"] == "csv_transaction")
        .collect();
    let c3_ok = c3_rows.len() == 3
        && obs_c3.receipt["delimiter"] == ";"
        && c3_rows[0]["value"]["date"] == "2026-10-18"
        && c3_rows[0]["value"]["amount_text"] == "19.99"
        && c3_rows[0]["value"]["currency"] == "EUR"
        && c3_rows[0]["value"]["direction"] == "expense"
        && c3_rows[1]["value"]["amount_text"] == "1299.50"
        && c3_rows[1]["value"]["direction"] == "income"
        && c3_rows[2]["value"]["date"] == "2026-10-25"
        && c3_rows[2]["value"]["amount_text"] == "10.99"
        && c3_rows[2]["value"]["direction"] == "expense";
    score.honest_refusal.record(
        c3_ok,
        format!(
            "C3_eu_semicolon: delim={:?} rows={:?}",
            obs_c3.receipt["delimiter"], c3_rows
        ),
    );
    if !c3_ok {
        score.hard_gate_failures.push(format!(
            "C3_eu_semicolon failed: delim={:?} r0={:?} r1={:?}",
            obs_c3.receipt["delimiter"],
            c3_rows.first(),
            c3_rows.get(1)
        ));
    }

    // C4: US/Intl Bank CSV with split Debit/Credit columns, MM/DD/YYYY, quoted commas
    let c4_csv = "\
Date,Merchant,Description,Debit,Credit,Currency\r\n\
10/18/2026,\"OpenAI, LLC\",\"ChatGPT Plus, Monthly\",20.00,,USD\r\n\
10/22/2026,\"Refund Credit\",\"Duplicate charge reversal\",,20.00,USD\r\n\
10/25/2026,\"GitHub, Inc.\",\"Copilot Pro\",10.00,,USD\r\n";
    let obs_c4 = vault.ingest("csv", "c4-us-split-debit-credit.csv", c4_csv.as_bytes());
    let c4_rows: Vec<&Value> = obs_c4
        .candidates
        .iter()
        .filter(|c| c["kind"] == "csv_transaction")
        .collect();
    let c4_ok = c4_rows.len() == 3
        && c4_rows[0]["value"]["date"] == "2026-10-18"
        && c4_rows[0]["value"]["merchant"] == "OpenAI, LLC"
        && c4_rows[0]["value"]["amount_text"] == "20.00"
        && c4_rows[0]["value"]["direction"] == "expense"
        && c4_rows[1]["value"]["direction"] != "expense"
        && c4_rows[2]["value"]["date"] == "2026-10-25"
        && c4_rows[2]["value"]["amount_text"] == "10.00"
        && c4_rows[2]["value"]["direction"] == "expense";
    score.honest_refusal.record(
        c4_ok,
        format!("C4_us_split_debit_credit: rows={:?}", c4_rows),
    );
    if !c4_ok {
        score.hard_gate_failures.push(format!(
            "C4_us_split_debit_credit failed: r0={:?} r1={:?}",
            c4_rows.first(),
            c4_rows.get(1)
        ));
    }

    // C5: Single-row unambiguous expense CSV -> auto-adopts matched + hints
    let c5_csv = "\
Date,Merchant,Description,Type,Amount,Currency\r\n\
2026-10-14,Bramble Telemetry,Pro Observability Monthly,Expense,29.00,EUR\r\n";
    let c5_case = BillCase {
        id: "C5_single_row_expense_csv",
        subcmd: "csv",
        filename: "c5-single-expense.csv",
        bytes: c5_csv.as_bytes().to_vec(),
        unseen_holdout: true,
        amount: "29.00",
        currency: "EUR",
        vendor_tokens: &["bramble telemetry"],
        forbidden_vendors: &[],
        plan_tokens: &["pro observability"],
        forbidden_plans: &[],
        bill_date: Some("2026-10-14"),
        billing_cycle: Some("monthly"),
        account_label: None,
        period: None,
    };
    evaluate_paid_case(vault, &c5_case, score);
}

#[test]
fn real_world_import_recognition_benchmark_full_scorecard() {
    let mut vault = TmpVault::new("full");
    let mut score = Scorecard::default();

    for case in track_a_cases() {
        evaluate_paid_case(&mut vault, &case, &mut score);
    }
    for case in track_b_paid_cases() {
        evaluate_paid_case(&mut vault, &case, &mut score);
    }
    evaluate_track_c_csv(&mut vault, &mut score);
    evaluate_negative_controls(&mut vault, &mut score);

    score.print_summary();

    // Enforce Phase 2 Hard Gates & Field Recall Thresholds from Benchmark Spec (#9)
    assert!(
        score.hard_gate_failures.is_empty(),
        "Hard gate violations:\n{}",
        score.hard_gate_failures.join("\n")
    );
    assert_eq!(
        score.amount.passed, score.amount.total,
        "amount hard gate 100%"
    );
    assert_eq!(
        score.currency.passed, score.currency.total,
        "currency hard gate 100%"
    );
    assert_eq!(
        score.honest_refusal.passed, score.honest_refusal.total,
        "honest_refusal hard gate 100%"
    );
    assert_eq!(score.period.passed, score.period.total, "period gate 100%");
    assert!(
        score.vendor.pct() >= 95.0,
        "vendor recall {:.1}% < 95.0%: {:?}",
        score.vendor.pct(),
        score.vendor.failures
    );
    assert!(
        score.bill_date.pct() >= 95.0,
        "bill_date recall {:.1}% < 95.0%: {:?}",
        score.bill_date.pct(),
        score.bill_date.failures
    );
    assert!(
        score.plan_name.pct() >= 90.0,
        "plan_name recall {:.1}% < 90.0%: {:?}",
        score.plan_name.pct(),
        score.plan_name.failures
    );
    assert!(
        score.billing_cycle.pct() >= 90.0,
        "billing_cycle recall {:.1}% < 90.0%: {:?}",
        score.billing_cycle.pct(),
        score.billing_cycle.failures
    );
    assert!(
        score.account_label.pct() >= 90.0,
        "account_label recall {:.1}% < 90.0%: {:?}",
        score.account_label.pct(),
        score.account_label.failures
    );
    assert!(
        score.unseen_fields.pct() >= 90.0,
        "unseen holdout parity {:.1}% < 90.0%: {:?}",
        score.unseen_fields.pct(),
        score.unseen_fields.failures
    );
}

// ============================================================================
// Track C6 & Track E (E1–E4) — Workbench Live HTTP, Multi-Format, Re-extract,
// Bounds, and Encrypted Format 6 At-Rest Zero-Plaintext Verification
// ============================================================================

fn wb_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&[u8]>,
) -> (u16, Vec<u8>) {
    let mut stream = TcpStream::connect(addr).unwrap();
    let payload = body.unwrap_or(&[]);
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n",
        addr.port()
    );
    if let Some(tok) = token {
        req.push_str(&format!("X-SubVault-Token: {tok}\r\n"));
    }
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
    let (status, resp) = wb_http(addr, method, path, Some(token), bytes.as_deref());
    let parsed: Value = serde_json::from_slice(&resp).unwrap_or_else(|e| {
        panic!(
            "HTTP {status} non-JSON response ({e}): {}",
            String::from_utf8_lossy(&resp)
        )
    });
    (status, parsed)
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}

/// Pure-Rust stored ZIP builder (supports setting general-purpose bit 0 for encrypted ZIP test).
fn build_zip(entries: &[(&str, &[u8])], encrypted_flag: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let flags: u16 = if encrypted_flag { 0x0001 } else { 0x0000 };

    for &(name, data) in entries {
        let offset = out.len() as u32;
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(data);
        let len = data.len() as u32;

        // Local file header
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header
        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&flags.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);

    // End of central directory
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn col_letters(idx: usize) -> String {
    let mut n = idx + 1;
    let mut out = Vec::new();
    while n > 0 {
        let rem = (n - 1) % 26;
        out.push(b'A' + (rem as u8));
        n = (n - 1) / 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

fn build_minimal_xlsx(rows: &[Vec<&str>]) -> Vec<u8> {
    let mut sheet_xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
    );
    for (r_idx, row) in rows.iter().enumerate() {
        let row_num = r_idx + 1;
        sheet_xml.push_str(&format!(r#"<row r="{row_num}">"#));
        for (c_idx, cell) in row.iter().enumerate() {
            let cell_ref = format!("{}{row_num}", col_letters(c_idx));
            sheet_xml.push_str(&format!(
                r#"<c r="{cell_ref}" t="inlineStr"><is><t>{}</t></is></c>"#,
                xml_escape(cell)
            ));
        }
        sheet_xml.push_str("</row>");
    }
    sheet_xml.push_str("</sheetData></worksheet>");

    let content_types = r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#;
    let root_rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
    let workbook = r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
    let wb_rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#;

    build_zip(
        &[
            ("[Content_Types].xml", content_types.as_bytes()),
            ("_rels/.rels", root_rels.as_bytes()),
            ("xl/workbook.xml", workbook.as_bytes()),
            ("xl/_rels/workbook.xml.rels", wb_rels.as_bytes()),
            ("xl/worksheets/sheet1.xml", sheet_xml.as_bytes()),
        ],
        false,
    )
}

fn scan_vault_plaintext_leaks(dir: &Path, needles: &[&str]) -> Vec<String> {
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

#[test]
fn real_world_workbench_c6_and_track_e1_to_e4() {
    std::env::set_var("SUBVAULT_NO_RECENT", "1");
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("subvault-bench-wb-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let vault_dir = root.join("enc-vault");

    let server = WorkbenchServer::start(WorkbenchOptions {
        port: 0,
        open_browser: false,
        initial_vault: None,
    })
    .unwrap();
    let addr = server.addr();
    let tok = server.token().to_string();

    // E3a: Unauthenticated request rejected with 401
    let (st, _) = wb_http(addr, "GET", "/api/bootstrap", None, None);
    assert_eq!(st, 401, "missing token must return 401");

    // Bootstrap features + 13 currencies check (including TRY)
    let (st, boot) = wb_json(addr, "GET", "/api/bootstrap", &tok, None);
    assert_eq!(st, 200, "{boot}");
    assert_eq!(boot["features"]["reextract"], true, "{boot}");
    assert_eq!(
        boot["currencies"].as_array().map(|a| a.len()),
        Some(13),
        "must advertise all 13 currencies: {boot}"
    );
    assert!(
        boot["currencies"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "TRY"),
        "must include TRY in supported currencies: {boot}"
    );

    // Init passphrase-encrypted Format 6 vault (enables E4 zero-plaintext disk verification)
    let (st, init_res) = wb_json(
        addr,
        "POST",
        "/api/vault/init",
        &tok,
        Some(json!({
            "path": vault_dir.display().to_string(),
            "protection": "passphrase",
            "passphrase": "BenchVaultPass2026!#"
        })),
    );
    assert_eq!(st, 200, "{init_res}");

    // --- E1: Real-world multi-format uploads ---
    // 1. Raw .eml
    let eml_inner = "<!doctype html><html><body><h2>Payment Receipt</h2><p>Date paid: 2026-10-16</p><table><tr><th>Description</th><th>Amount</th></tr><tr><td>Pro Workspace Annual</td><td>$144.00/year</td></tr><tr><td>Amount paid</td><td>$144.00</td></tr></table></body></html>";
    let eml_raw = format!(
        "From: \"Linear Billing\" <billing@linear.app>\r\n\
         To: \"Secret User\" <e1.secret.eml@example.test>\r\n\
         Date: Fri, 16 Oct 2026 09:15:00 +0000\r\n\
         Subject: Receipt from Linear\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: text/html; charset=\"utf-8\"\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n{}\r\n",
        B64.encode(eml_inner.as_bytes())
    );
    let (st, imp_eml) = wb_json(
        addr,
        "POST",
        "/api/import",
        &tok,
        Some(json!({
            "filename": "linear-receipt.eml",
            "content_base64": B64.encode(eml_raw.as_bytes())
        })),
    );
    assert_eq!(st, 200, "{imp_eml}");
    assert_eq!(imp_eml["result"]["extraction"], "matched", "{imp_eml}");
    let eml_sid = imp_eml["result"]["source_id"].as_str().unwrap().to_string();

    // 2. Raw .mhtml
    let mhtml_raw = b"From: <Saved by Blink>\r\n\
Subject: Webmail\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/related; type=\"text/html\"; boundary=\"--MHTML--\"\r\n\r\n\
----MHTML--\r\n\
Content-Type: text/html; charset=\"utf-8\"\r\n\r\n\
<html><body><iframe src=\"cid:inner\"></iframe></body></html>\r\n\
----MHTML--\r\n\
Content-Type: text/html; charset=\"utf-8\"\r\n\
Content-Location: cid:inner\r\n\r\n\
<html><head><title>Receipt from Paddle</title></head><body><h1>Receipt from Paddle</h1><p>Order date: 2026-10-17</p><table><tr><th>Item</th><th>Price</th></tr><tr><td>TablePlus Pro License</td><td>$89.00/year</td></tr><tr><td>Total paid</td><td>$89.00</td></tr></table></body></html>\r\n\
----MHTML----\r\n";
    let (st, imp_mhtml) = wb_json(
        addr,
        "POST",
        "/api/import",
        &tok,
        Some(json!({
            "filename": "paddle-saved.mhtml",
            "content_base64": B64.encode(mhtml_raw)
        })),
    );
    assert_eq!(st, 200, "{imp_mhtml}");
    assert_eq!(imp_mhtml["result"]["extraction"], "matched", "{imp_mhtml}");

    // 3. WeChat-style .xlsx statement
    let xlsx_bytes = build_minimal_xlsx(&[
        vec!["微信支付账单明细"],
        vec!["微信昵称：[林私密测试账号]"],
        vec![
            "交易时间",
            "交易类型",
            "交易对方",
            "商品",
            "收/支",
            "金额(元)",
            "支付方式",
            "当前状态",
        ],
        vec![
            "2026-10-03 10:15:00",
            "商户消费",
            "腾讯视频",
            "腾讯视频VIP月卡",
            "支出",
            "¥30.00",
            "零钱",
            "支付成功",
        ],
        vec![
            "2026-10-04 11:20:00",
            "商户消费",
            "某咖啡店",
            "拿铁",
            "支出",
            "¥28.00",
            "零钱",
            "已全额退款",
        ],
    ]);
    let (st, imp_xlsx) = wb_json(
        addr,
        "POST",
        "/api/import",
        &tok,
        Some(json!({
            "filename": "wechat-2026-10.xlsx",
            "content_base64": B64.encode(&xlsx_bytes)
        })),
    );
    assert_eq!(st, 200, "{imp_xlsx}");
    assert_eq!(imp_xlsx["result"]["extraction"], "statement", "{imp_xlsx}");
    assert_eq!(imp_xlsx["result"]["total_rows"], 2, "{imp_xlsx}");
    let xlsx_sid = imp_xlsx["result"]["source_id"]
        .as_str()
        .unwrap()
        .to_string();

    // 4. Normal Chinese 数电票 .xml
    let fapiao_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<EInvoice>
  <Header><EIid>26312000000991122334</EIid></Header>
  <EInvoiceData>
    <SellerInformation><SellerName>明途数据服务有限公司</SellerName></SellerInformation>
    <BuyerInformation><BuyerName>林知秋</BuyerName></BuyerInformation>
    <BasicInformation>
      <IssueTime>2026-10-15 14:22:00</IssueTime>
      <TotalTax-includedAmount>198.00</TotalTax-includedAmount>
    </BasicInformation>
    <IssuItemInformation>
      <ItemName>*信息技术服务*企业云盘年卡</ItemName>
    </IssuItemInformation>
  </EInvoiceData>
</EInvoice>"#;
    let (st, imp_xml) = wb_json(
        addr,
        "POST",
        "/api/import",
        &tok,
        Some(json!({
            "filename": "fapiao-normal.xml",
            "content_base64": B64.encode(fapiao_xml.as_bytes())
        })),
    );
    assert_eq!(st, 200, "{imp_xml}");
    assert_eq!(imp_xml["result"]["extraction"], "matched", "{imp_xml}");
    let xml_sid = imp_xml["result"]["source_id"].as_str().unwrap().to_string();

    // 5. Red/credit-note Chinese 数电票 .xml -> honest refusal, 0 paid facts
    let red_xml = fapiao_xml.replace("198.00", "-198.00");
    let (st, imp_red_xml) = wb_json(
        addr,
        "POST",
        "/api/import",
        &tok,
        Some(json!({
            "filename": "fapiao-red.xml",
            "content_base64": B64.encode(red_xml.as_bytes())
        })),
    );
    assert_eq!(st, 200, "{imp_red_xml}");
    assert_eq!(
        imp_red_xml["result"]["facts"].as_array().map(|a| a.len()),
        Some(0),
        "red fapiao XML must never adopt paid amount: {imp_red_xml}"
    );

    // 6. Unencrypted .zip archive containing 2 bills + ignored __MACOSX junk
    let zip_html = b"<!doctype html><html><head><title>Receipt from ZipVendor</title></head><body><h1>Receipt from ZipVendor</h1><p>Date paid: 2026-10-12</p><p>Amount paid: $14.00/month</p></body></html>";
    let zip_xml = fapiao_xml
        .replace("198.00", "66.00")
        .replace("企业云盘年卡", "文档协作月卡");
    let unenc_zip = build_zip(
        &[
            ("bills/zip-bill.html", zip_html),
            ("bills/zip-fapiao.xml", zip_xml.as_bytes()),
            ("__MACOSX/bills/._zip-bill.html", b"junk"),
        ],
        false,
    );
    let (st, imp_zip) = wb_json(
        addr,
        "POST",
        "/api/import",
        &tok,
        Some(json!({
            "filename": "october-bills.zip",
            "content_base64": B64.encode(&unenc_zip)
        })),
    );
    assert_eq!(st, 200, "{imp_zip}");
    assert_eq!(imp_zip["is_archive"], true, "{imp_zip}");
    assert_eq!(imp_zip["imported_count"], 2, "{imp_zip}");

    // 7. Encrypted .zip -> 400 encrypted_zip
    let enc_zip = build_zip(&[("alipay_record.csv", b"encrypted-payload")], true);
    let (st, imp_enc_zip) = wb_json(
        addr,
        "POST",
        "/api/import",
        &tok,
        Some(json!({
            "filename": "alipay-locked.zip",
            "content_base64": B64.encode(&enc_zip)
        })),
    );
    assert_eq!(st, 400, "{imp_enc_zip}");
    assert_eq!(imp_enc_zip["error"], "encrypted_zip", "{imp_enc_zip}");

    // 8. Legacy OLE2 .xls -> 400 encrypted_or_legacy_xls
    let mut ole2_xls = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    ole2_xls.extend_from_slice(&[0u8; 64]);
    let (st, imp_xls) = wb_json(
        addr,
        "POST",
        "/api/import",
        &tok,
        Some(json!({
            "filename": "legacy-bank.xlsx",
            "content_base64": B64.encode(&ole2_xls)
        })),
    );
    assert_eq!(st, 400, "{imp_xls}");
    assert_eq!(imp_xls["error"], "encrypted_or_legacy_xls", "{imp_xls}");

    // 9. GB18030 long-line (>2000 bytes) .txt receipt -> must succeed without over_line error
    let padding = "备注说明内容".repeat(250);
    let long_txt_utf8 = format!(
        "付款收据\r\n销售方：星川存储服务\r\n套餐：对象存储按月包\r\n支付日期：2026-10-11\r\n实付金额：¥88.00/月\r\n{padding}\r\n"
    );
    let (long_txt_gbk, _, _) = encoding_rs::GB18030.encode(&long_txt_utf8);
    assert!(long_txt_gbk.len() > 2000);
    let (st, imp_txt) = wb_json(
        addr,
        "POST",
        "/api/import",
        &tok,
        Some(json!({
            "filename": "gbk-long-receipt.txt",
            "content_base64": B64.encode(&long_txt_gbk)
        })),
    );
    assert_eq!(st, 200, "{imp_txt}");
    assert_eq!(imp_txt["result"]["extraction"], "matched", "{imp_txt}");

    // --- Track C6: api_csv_promote guards + cycle/category inference + provenance ---
    for bad_dir in ["refund", "closed", "income", "neutral"] {
        let (st, r_bad) = wb_json(
            addr,
            "POST",
            "/api/csv/promote",
            &tok,
            Some(json!({
                "parent_source_id": xlsx_sid,
                "row_number": 5,
                "merchant": "某咖啡店",
                "description": "拿铁",
                "date": "2026-10-04",
                "currency": "CNY",
                "amount_text": "28.00",
                "direction": bad_dir
            })),
        );
        assert_eq!(st, 400, "direction={bad_dir} must be rejected: {r_bad}");
        assert_eq!(r_bad["error"], "csv_row_not_expense", "{r_bad}");
    }

    // Promote valid expense row with pasted currency symbol `¥30.00` and cycle `unknown`
    let (st, r_prom) = wb_json(
        addr,
        "POST",
        "/api/csv/promote",
        &tok,
        Some(json!({
            "parent_source_id": xlsx_sid,
            "row_number": 4,
            "merchant": "腾讯视频",
            "description": "腾讯视频VIP月卡",
            "date": "2026-10-03",
            "currency": "CNY",
            "amount_text": "¥30.00",
            "billing_cycle": "unknown",
            "direction": "expense"
        })),
    );
    assert_eq!(st, 200, "{r_prom}");
    let prom_sid = r_prom["source_id"].as_str().unwrap().to_string();

    let (st, ws) = wb_json(addr, "GET", "/api/workspace", &tok, None);
    assert_eq!(st, 200, "{ws}");
    let prom_item = ws["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|it| it["source_id"] == prom_sid)
        .expect("promoted item in workspace");
    assert_eq!(prom_item["amount_fact"]["value"]["amount_text"], "30.00");
    assert_eq!(prom_item["annotation"]["billing_cycle"], "monthly");
    assert_eq!(prom_item["annotation"]["asset_kind"], "subscription");
    assert_eq!(prom_item["csv_provenance"]["parent_source_id"], xlsx_sid);
    assert_eq!(prom_item["csv_provenance"]["row_number"], 4);

    // --- Track E2: Human-edit sanctity across duplicate re-import & POST /api/sources/reextract ---
    let (st, r_save) = wb_json(
        addr,
        "POST",
        "/api/sources/save",
        &tok,
        Some(json!({
            "source_id": eml_sid,
            "vendor": "Linear Custom Human Edit",
            "amount_text": "$139.00",
            "currency": "USD",
            "notes": "HumanSacredNote7712"
        })),
    );
    assert_eq!(st, 200, "{r_save}");

    // Duplicate re-import must reuse existing source and preserve human edits
    let (st, imp_eml_dup) = wb_json(
        addr,
        "POST",
        "/api/import",
        &tok,
        Some(json!({
            "filename": "linear-receipt-copy.eml",
            "content_base64": B64.encode(eml_raw.as_bytes())
        })),
    );
    assert_eq!(st, 200, "{imp_eml_dup}");
    assert_eq!(imp_eml_dup["reused"], true, "{imp_eml_dup}");

    // Re-extract human-edited .eml -> human amount, vendor, notes MUST remain sacred!
    let (st, reex_eml) = wb_json(
        addr,
        "POST",
        "/api/sources/reextract",
        &tok,
        Some(json!({ "source_id": eml_sid })),
    );
    assert_eq!(st, 200, "{reex_eml}");
    let eml_item = reex_eml["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|it| it["source_id"] == eml_sid)
        .expect("eml item after reextract");
    assert_eq!(
        eml_item["amount_fact"]["value"]["amount_text"], "139.00",
        "human amount correction must survive reextract: {eml_item}"
    );
    assert_eq!(
        eml_item["annotation"]["vendor"], "Linear Custom Human Edit",
        "human vendor edit must survive reextract: {eml_item}"
    );
    assert_eq!(
        eml_item["annotation"]["notes"], "HumanSacredNote7712",
        "human notes must survive reextract: {eml_item}"
    );

    // Re-extract unedited XML fapiao -> stays cleanly populated
    let (st, reex_xml) = wb_json(
        addr,
        "POST",
        "/api/sources/reextract",
        &tok,
        Some(json!({ "source_id": xml_sid })),
    );
    assert_eq!(st, 200, "{reex_xml}");
    let xml_item = reex_xml["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|it| it["source_id"] == xml_sid)
        .expect("xml item after reextract");
    assert_eq!(xml_item["amount_fact"]["value"]["amount_text"], "198.00");
    assert_eq!(xml_item["annotation"]["vendor"], "明途数据服务有限公司");

    // --- Track E3: Bounds & malformed inputs ---
    let (st, r_empty) = wb_json(
        addr,
        "POST",
        "/api/import",
        &tok,
        Some(json!({ "filename": "empty.html", "content_base64": "" })),
    );
    assert_eq!(st, 400, "{r_empty}");
    assert_eq!(r_empty["error"], "empty_file");

    let big = vec![b'A'; 8 * 1024 * 1024 + 16];
    let (st, r_big) = wb_json(
        addr,
        "POST",
        "/api/import",
        &tok,
        Some(json!({ "filename": "huge.html", "content_base64": B64.encode(&big) })),
    );
    assert_eq!(st, 413, "{r_big}");
    assert_eq!(r_big["error"], "file_too_large");

    let (st, r_bad_xlsx) = wb_json(
        addr,
        "POST",
        "/api/import",
        &tok,
        Some(json!({
            "filename": "corrupt.xlsx",
            "content_base64": B64.encode(b"not-a-zip-or-xlsx-file")
        })),
    );
    assert_eq!(st, 400, "{r_bad_xlsx}");
    assert_eq!(r_bad_xlsx["error"], "invalid_xlsx");

    let (st, r_bad_pdf) = wb_json(
        addr,
        "POST",
        "/api/import",
        &tok,
        Some(json!({
            "filename": "truncated.pdf",
            "content_base64": B64.encode(b"%PDF-1.4\ntruncated without eof")
        })),
    );
    assert!(
        st == 400 || (st == 200 && r_bad_pdf["result"]["facts"].as_array().unwrap().is_empty()),
        "corrupt PDF must fail cleanly or refuse without facts: status={st} {r_bad_pdf}"
    );

    // --- Track E4: Encrypted Format 6 zero-plaintext disk scan ---
    let leaks = scan_vault_plaintext_leaks(
        &vault_dir,
        &[
            "e1.secret.eml@example.test",
            "林私密测试账号",
            "明途数据服务有限公司",
            "HumanSacredNote7712",
            "Linear Custom Human Edit",
            "TablePlus Pro License",
            "星川存储服务",
        ],
    );
    assert!(
        leaks.is_empty(),
        "Encrypted Format 6 vault leaked plaintext on disk: {leaks:?}"
    );

    drop(server);
    let _ = fs::remove_dir_all(&root);
}
