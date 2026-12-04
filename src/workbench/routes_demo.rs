use std::collections::BTreeMap;
use std::fs;

use serde_json::{json, Value};

use crate::engine::{self, Hooks};
use crate::ids;

use super::helpers::{
    civil_from_days, crc32_slices, format_epoch_days, is_demo_source, map_engine_error,
    resolve_today_days, PrivateTempDir,
};
use super::http::{HttpRequest, HttpResponse};
use super::snapshot::build_workspace_snapshot_for_today;
use super::state::{with_active, ServerState};

pub(super) fn api_import_demo_pack(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = serde_json::from_slice::<Value>(&req.body).ok();
    let today_days = resolve_today_days(Some(req), body.as_ref());
    with_active(state, |active| {
        let tmp_guard = match PrivateTempDir::create("demo") {
            Ok(d) => d,
            Err(err) => return HttpResponse::error(500, "temp_failed", &err.to_string()),
        };
        let tmp_dir = tmp_guard.path().to_path_buf();
        let batch_id = ids::random_id("b_").unwrap_or_else(|_| "b_demo".into());
        let auth = active.auth();
        let d_shot = format_epoch_days(today_days - 1);
        let d_csv_1 = format_epoch_days(today_days - 14);
        let d_csv_2 = format_epoch_days(today_days - 9);
        let d_csv_3 = format_epoch_days(today_days - 4);
        let d_wps_start = format_epoch_days(today_days - 60);
        let d_wps_end = format_epoch_days(today_days + 305);
        let d_wps_start_zh = format_zh_epoch_days(today_days - 60);
        let d_wps_end_zh = format_zh_epoch_days(today_days + 305);
        let d_oai_prev_start = format_epoch_days(today_days - 38);
        let d_oai_prev_end = format_epoch_days(today_days - 8);
        let d_oai_curr_start = format_epoch_days(today_days - 8);
        let d_oai_curr_end = format_epoch_days(today_days + 22);
        let d_gh_start = format_epoch_days(today_days - 5);
        let d_gh_end = format_epoch_days(today_days + 25);
        let d_ap_start = format_epoch_days(today_days - 12);
        let d_ap_start_zh = format_zh_epoch_days(today_days - 12);
        let d_ap_end_zh = format_zh_epoch_days(today_days + 18);
        let d_nf_start = format_epoch_days(today_days - 2);
        let d_nf_end = format_epoch_days(today_days + 28);
        let hw_buy_date = format_epoch_days(today_days - 320);
        let hw_warranty_end = format_epoch_days(today_days + 45);
        let d_raycast = format_epoch_days(today_days - 90);
        let d_tencent = format_epoch_days(today_days - 3);

        // 0a. Scanned-receipt style image (unextracted, lets user try Quick Triage!)
        let receipt_png = build_demo_receipt_png(&d_shot);
        let shot_path = tmp_dir.join("示例-待补录收据截图.png");
        let _ = fs::write(&shot_path, &receipt_png);
        let _ = engine::import_file(engine::ImportRequest {
            vault: active.path.clone(),
            command_id: ids::random_id("dm_").unwrap_or_else(|_| "dm_img".into()),
            batch_id: Some(batch_id.clone()),
            media_type: "image/png".into(),
            source: shot_path,
            display_name: Some("示例-待补录收据截图.png".into()),
            auth: auth.clone(),
            hooks: Hooks::default(),
        });

        // 0b. Alipay GBK CSV sample statement
        let alipay_str = format!(
            "支付宝交易记录明细查询（示例）\n账号:[personal@example.com]\n------------------------------------\n交易时间,交易分类,交易对方,商品说明,收/支,金额,收/付款方式,交易状态\n{d_csv_1} 09:00:00,云服务,Apple,iCloud+ 2TB 连续包月,支出,68.00,招商银行,交易成功\n{d_csv_2} 14:20:00,影音娱乐,哔哩哔哩,大会员连续包月,支出,15.00,余额宝,交易成功\n{d_csv_3} 20:00:00,开发工具,JetBrains,All Products Pack 年付,支出,1980.00,信用卡,交易成功\n"
        );
        let (gbk_bytes, _, _) = encoding_rs::GB18030.encode(&alipay_str);
        let csv_path = tmp_dir.join("示例-支付宝账单明细.csv");
        let _ = fs::write(&csv_path, gbk_bytes.as_ref());
        let _ = engine::submit_csv(engine::CsvRequest {
            vault: active.path.clone(),
            command_id: ids::random_id("dm_").unwrap_or_else(|_| "dm_4".into()),
            source: csv_path,
            batch_id: Some(batch_id.clone()),
            auth: auth.clone(),
            hooks: Hooks::default(),
        });

        // 1. Chinese electronic invoice PDF (WPS ¥98.00 yearly, crisp visual vector layout + Chinese text layer)
        let wps_pdf_bytes = build_visual_demo_fapiao_pdf(
            "2631200000018421",
            "Kingsoft Office Software (Jinshan)",
            "WPS Super VIP Annual Plan",
            &format!("{d_wps_start} to {d_wps_end}"),
            "CNY 98.00",
            &[
                "增值税电子普通发票（示例）".to_string(),
                "销售方名称：金山办公软件股份有限公司".to_string(),
                "商品名称：WPS超级会员年卡".to_string(),
                format!("服务周期：{d_wps_start_zh} 至 {d_wps_end_zh}"),
                "价税合计（小写）¥98.00".to_string(),
            ],
        );
        let zh_pdf = tmp_dir.join("示例-WPS年卡电子发票.pdf");
        let _ = fs::write(&zh_pdf, &wps_pdf_bytes);
        let _ = engine::submit_pdf(engine::PdfRequest {
            vault: active.path.clone(),
            command_id: ids::random_id("dm_").unwrap_or_else(|_| "dm_1".into()),
            source: zh_pdf,
            batch_id: Some(batch_id.clone()),
            auth: auth.clone(),
            hooks: Hooks::default(),
        });

        // 2. Historical OpenAI HTML receipt ($18.00 prior month) + current ($20.00, triggers +11% price drift!) + renamed duplicate copy
        let openai_sep_html = format!(
            r#"<!doctype html>
<html>
<head><meta charset="utf-8"><style>body{{font-family:sans-serif;color:#111;margin:20px}}.box{{border:1px solid #e2e8f0;border-radius:10px;padding:18px;max-width:560px}}table{{width:100%;border-collapse:collapse;margin-top:12px}}th,td{{text-align:left;padding:8px 0;border-bottom:1px solid #f1f5f9}}</style></head>
<body>
  <div class="box">
    <h2>OpenAI Receipt (Sample - Prior Month)</h2>
    <p>From: OpenAI, LLC</p>
    <p>Account email: work@example.com</p>
    <p>Date paid: {d_oai_prev_start}</p>
    <table>
      <tr><th>Plan</th><td>ChatGPT Plus (Monthly)</td></tr>
      <tr><th>Billing period</th><td>{d_oai_prev_start} through {d_oai_prev_end}</td></tr>
      <tr><th>Amount paid</th><td>$18.00</td></tr>
    </table>
  </div>
</body>
</html>"#
        );
        let html_sep = tmp_dir.join("sample-openai-sep.html");
        let _ = fs::write(&html_sep, openai_sep_html.as_bytes());
        let _ = engine::submit_html(engine::HtmlRequest {
            vault: active.path.clone(),
            command_id: ids::random_id("dm_").unwrap_or_else(|_| "dm_2a".into()),
            source: html_sep,
            batch_id: Some(batch_id.clone()),
            auth: auth.clone(),
            hooks: Hooks::default(),
        });

        let openai_html = format!(
            r#"<!doctype html>
<html>
<head><meta charset="utf-8"><style>body{{font-family:sans-serif;color:#111;margin:20px}}.box{{border:1px solid #e2e8f0;border-radius:10px;padding:18px;max-width:560px}}table{{width:100%;border-collapse:collapse;margin-top:12px}}th,td{{text-align:left;padding:8px 0;border-bottom:1px solid #f1f5f9}}</style></head>
<body>
  <div class="box">
    <h2>OpenAI Receipt (Sample)</h2>
    <p>From: OpenAI, LLC</p>
    <p>Account email: work@example.com</p>
    <p>Date paid: {d_oai_curr_start}</p>
    <table>
      <tr><th>Plan</th><td>ChatGPT Plus (Monthly)</td></tr>
      <tr><th>Billing period</th><td>{d_oai_curr_start} through {d_oai_curr_end}</td></tr>
      <tr><th>Amount paid</th><td>$20.00</td></tr>
    </table>
  </div>
</body>
</html>"#
        );
        let html_1 = tmp_dir.join("sample-openai-receipt.html");
        let html_2 = tmp_dir.join("sample-openai-receipt-renamed-copy.html");
        let _ = fs::write(&html_1, openai_html.as_bytes());
        let _ = fs::write(&html_2, openai_html.as_bytes());
        let _ = engine::submit_html(engine::HtmlRequest {
            vault: active.path.clone(),
            command_id: ids::random_id("dm_").unwrap_or_else(|_| "dm_2".into()),
            source: html_1,
            batch_id: Some(batch_id.clone()),
            auth: auth.clone(),
            hooks: Hooks::default(),
        });
        let _ = engine::submit_html(engine::HtmlRequest {
            vault: active.path.clone(),
            command_id: ids::random_id("dm_").unwrap_or_else(|_| "dm_3".into()),
            source: html_2,
            batch_id: Some(batch_id.clone()),
            auth: auth.clone(),
            hooks: Hooks::default(),
        });

        // 3. GitHub Copilot (Work account, $10.00 monthly)
        let github_html = format!(
            r#"<!doctype html>
<html>
<head><meta charset="utf-8"><style>body{{font-family:sans-serif;color:#111;margin:20px}}table{{width:100%;max-width:560px;border-collapse:collapse;margin-top:12px}}th,td{{text-align:left;padding:8px 0;border-bottom:1px solid #f1f5f9}}</style></head>
<body>
  <h2>GitHub Payment Receipt</h2>
  <p>From: GitHub, Inc.</p>
  <p>Account email: dev-work@company.example</p>
  <p>Date paid: {d_gh_start}</p>
  <table>
    <tr><th>Plan</th><td>GitHub Copilot Individual (Monthly)</td></tr>
    <tr><th>Billing period</th><td>{d_gh_start} through {d_gh_end}</td></tr>
    <tr><th>Amount paid</th><td>$10.00</td></tr>
  </table>
</body>
</html>"#
        );
        let gh_path = tmp_dir.join("sample-github-copilot.html");
        let _ = fs::write(&gh_path, github_html.as_bytes());
        let _ = engine::submit_html(engine::HtmlRequest {
            vault: active.path.clone(),
            command_id: ids::random_id("dm_").unwrap_or_else(|_| "dm_gh".into()),
            source: gh_path,
            batch_id: Some(batch_id.clone()),
            auth: auth.clone(),
            hooks: Hooks::default(),
        });

        // 4. Apple iCloud+ 2TB (Personal account, ¥68.00 monthly)
        let apple_html = format!(
            r#"<!doctype html>
<html>
<head><meta charset="utf-8"><style>body{{font-family:sans-serif;color:#111;margin:20px}}table{{width:100%;max-width:560px;border-collapse:collapse;margin-top:12px}}th,td{{text-align:left;padding:8px 0;border-bottom:1px solid #f1f5f9}}</style></head>
<body>
  <h2>Apple 电子收据（示例）</h2>
  <p>收款方：Apple iCloud</p>
  <p>账号：个人</p>
  <p>账单日期：{d_ap_start}</p>
  <table>
    <tr><th>套餐</th><td>iCloud+ 2TB 云存储（连续包月）</td></tr>
    <tr><th>服务周期</th><td>{d_ap_start_zh} 至 {d_ap_end_zh}</td></tr>
    <tr><th>实付金额</th><td>¥68.00</td></tr>
  </table>
</body>
</html>"#
        );
        let apple_path = tmp_dir.join("示例-Apple-iCloud月账单.html");
        let _ = fs::write(&apple_path, apple_html.as_bytes());
        let _ = engine::submit_html(engine::HtmlRequest {
            vault: active.path.clone(),
            command_id: ids::random_id("dm_").unwrap_or_else(|_| "dm_ap".into()),
            source: apple_path,
            batch_id: Some(batch_id.clone()),
            auth: auth.clone(),
            hooks: Hooks::default(),
        });

        // 5. Netflix Standard ($15.49 monthly)
        let nf_html = format!(
            r#"<!doctype html>
<html>
<head><meta charset="utf-8"><style>body{{font-family:sans-serif;color:#111;margin:20px}}table{{width:100%;max-width:560px;border-collapse:collapse;margin-top:12px}}th,td{{text-align:left;padding:8px 0;border-bottom:1px solid #f1f5f9}}</style></head>
<body>
  <h2>Netflix Payment Confirmation</h2>
  <p>From: Netflix</p>
  <p>Date paid: {d_nf_start}</p>
  <table>
    <tr><th>Subscription</th><td>Standard Monthly Plan</td></tr>
    <tr><th>Billing period</th><td>{d_nf_start} through {d_nf_end}</td></tr>
    <tr><th>Amount paid</th><td>$15.49</td></tr>
  </table>
</body>
</html>"#
        );
        let nf_path = tmp_dir.join("sample-netflix-nov.html");
        let _ = fs::write(&nf_path, nf_html.as_bytes());
        let _ = engine::submit_html(engine::HtmlRequest {
            vault: active.path.clone(),
            command_id: ids::random_id("dm_").unwrap_or_else(|_| "dm_nf".into()),
            source: nf_path,
            batch_id: Some(batch_id.clone()),
            auth: auth.clone(),
            hooks: Hooks::default(),
        });

        // 6. Hardware purchase invoice PDF (Apple MacBook Air ¥8,999 with warranty countdown + cost-per-day)
        let hw_pdf_bytes = build_visual_demo_fapiao_pdf(
            "2631200000089990",
            "Apple Electronic Products Commerce Co., Ltd.",
            "MacBook Air M4 16GB+512GB Midnight",
            &format!("Issued {hw_buy_date} (1Y Warranty to {hw_warranty_end})"),
            "CNY 8999.00",
            &[
                "增值税电子普通发票（示例）".to_string(),
                "销售方名称：苹果电子产品商贸有限公司".to_string(),
                "商品名称：MacBook Air M4 16G+512G 午夜色".to_string(),
                format!("开票日期：{hw_buy_date}"),
                "价税合计（小写）¥8999.00".to_string(),
            ],
        );
        let hw_pdf = tmp_dir.join("示例-MacBook-Air硬件保修发票.pdf");
        let _ = fs::write(&hw_pdf, &hw_pdf_bytes);
        let hw_rep = engine::submit_pdf(engine::PdfRequest {
            vault: active.path.clone(),
            command_id: ids::random_id("dm_").unwrap_or_else(|_| "dm_hw".into()),
            source: hw_pdf,
            batch_id: Some(batch_id.clone()),
            auth: auth.clone(),
            hooks: Hooks::default(),
        });
        if let Some(sid) = hw_rep.body["source_id"].as_str() {
            let _ = engine::annotate_source(engine::AnnotateRequest {
                vault: active.path.clone(),
                source_id: sid.to_string(),
                vendor: Some("Apple MacBook Air".into()),
                plan_name: Some("M4 16G+512G 午夜色".into()),
                account_label: Some("个人".into()),
                billing_cycle: Some("one_time".into()),
                category: Some("数码硬件".into()),
                bill_date: Some(hw_buy_date),
                notes: Some("官方一年保修，电子发票已保存".into()),
                asset_kind: Some("hardware".into()),
                warranty_end: Some(hw_warranty_end),
                license_key: None,
                license_scope: None,
                reimburse_status: Some("none".into()),
                subscription_id: None,
                is_addon_or_prorated: None,
                auth: auth.clone(),
            });
        }

        // 7. Perpetual software license (Raycast Pro $99.00 with AEAD-encrypted license key)
        let lic_html = format!(
            r#"<!doctype html>
<html>
<head><meta charset="utf-8"><style>body{{font-family:sans-serif;color:#111;margin:20px}}.card{{border:1px solid #e2e8f0;border-radius:10px;padding:18px;max-width:560px}}table{{width:100%;border-collapse:collapse;margin-top:12px}}th,td{{text-align:left;padding:8px 0;border-bottom:1px solid #f1f5f9}}</style></head>
<body>
  <div class="card">
    <h2>Raycast Store Receipt (Sample)</h2>
    <p>From: Raycast Technologies Ltd.</p>
    <p>Date paid: {d_raycast}</p>
    <table>
      <tr><th>Product</th><td>Raycast Pro Perpetual License (One-Time)</td></tr>
      <tr><th>Amount paid</th><td>$99.00</td></tr>
    </table>
  </div>
</body>
</html>"#
        );
        let lic_path = tmp_dir.join("sample-raycast-license.html");
        let _ = fs::write(&lic_path, lic_html.as_bytes());
        let lic_rep = engine::submit_html(engine::HtmlRequest {
            vault: active.path.clone(),
            command_id: ids::random_id("dm_").unwrap_or_else(|_| "dm_lic".into()),
            source: lic_path,
            batch_id: Some(batch_id.clone()),
            auth: auth.clone(),
            hooks: Hooks::default(),
        });
        if let Some(sid) = lic_rep.body["source_id"].as_str() {
            let _ = engine::annotate_source(engine::AnnotateRequest {
                vault: active.path.clone(),
                source_id: sid.to_string(),
                vendor: Some("Raycast".into()),
                plan_name: Some("Pro 终身买断版".into()),
                account_label: Some("个人".into()),
                billing_cycle: Some("one_time".into()),
                category: Some("办公效率".into()),
                bill_date: Some(d_raycast),
                notes: Some("密钥已加密保存在本地".into()),
                asset_kind: Some("license".into()),
                warranty_end: None,
                license_key: Some("RCST-DEMO-8842-K9X2".into()),
                license_scope: Some("终身买断 · 最多激活 3 台设备".into()),
                reimburse_status: Some("none".into()),
                subscription_id: None,
                is_addon_or_prorated: None,
                auth: auth.clone(),
            });
        }

        // 8. Company reimbursable invoice PDF (腾讯云 ¥420.00, pending reimbursement)
        let reimb_pdf_bytes = build_visual_demo_fapiao_pdf(
            "2611000000042000",
            "Tencent Cloud Computing (Beijing) Co., Ltd.",
            "R&D Test Cloud Server Resource Pack",
            &format!("Issued {d_tencent}"),
            "CNY 420.00",
            &[
                "增值税电子普通发票（示例）".to_string(),
                "销售方名称：腾讯云计算（北京）有限责任公司".to_string(),
                "商品名称：研发测试环境云服务器资源包".to_string(),
                format!("开票日期：{d_tencent}"),
                "价税合计（小写）¥420.00".to_string(),
            ],
        );
        let reimb_pdf = tmp_dir.join("示例-腾讯云企业报销发票.pdf");
        let _ = fs::write(&reimb_pdf, &reimb_pdf_bytes);
        let reimb_rep = engine::submit_pdf(engine::PdfRequest {
            vault: active.path.clone(),
            command_id: ids::random_id("dm_").unwrap_or_else(|_| "dm_rb".into()),
            source: reimb_pdf,
            batch_id: Some(batch_id.clone()),
            auth: auth.clone(),
            hooks: Hooks::default(),
        });
        if let Some(sid) = reimb_rep.body["source_id"].as_str() {
            let _ = engine::annotate_source(engine::AnnotateRequest {
                vault: active.path.clone(),
                source_id: sid.to_string(),
                vendor: Some("腾讯云".into()),
                plan_name: Some("测试环境云服务器资源包".into()),
                account_label: Some("公司工作".into()),
                billing_cycle: Some("one_time".into()),
                category: Some("云服务".into()),
                bill_date: Some(d_tencent),
                notes: Some("测试环境费用，待提交报销".into()),
                asset_kind: Some("reimbursable".into()),
                warranty_end: None,
                license_key: None,
                license_scope: None,
                reimburse_status: Some("pending".into()),
                subscription_id: None,
                is_addon_or_prorated: None,
                auth: auth.clone(),
            });
        }

        drop(tmp_guard);
        match build_workspace_snapshot_for_today(active, false, today_days) {
            Ok(snap) => HttpResponse::json(200, snap),
            Err(resp) => resp,
        }
    })
}

pub(super) fn api_clear_demo_pack(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = serde_json::from_slice::<Value>(&req.body).ok();
    let today_days = resolve_today_days(Some(req), body.as_ref());
    with_active(state, |active| {
        let auth = active.auth();
        let raw = match engine::read_workspace_data(&active.path, &auth, false) {
            Ok(r) => r,
            Err(fail) => return map_engine_error(&fail.into_report()),
        };
        let mut occ_by_src: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
        for occ in &raw.occurrences {
            if let Some(sid) = occ["source_id"].as_str() {
                occ_by_src.entry(sid).or_default().push(occ.clone());
            }
        }
        let demo_ids: Vec<String> = raw
            .sources
            .iter()
            .filter_map(|s| {
                let sid = s["source_id"].as_str()?;
                let occs = occ_by_src.get(sid).map(Vec::as_slice).unwrap_or(&[]);
                let display_name = occs
                    .first()
                    .and_then(|o| o["display_name"].as_str())
                    .unwrap_or("");
                if is_demo_source(display_name, occs) {
                    Some(sid.to_string())
                } else {
                    None
                }
            })
            .collect();

        let removed = if demo_ids.is_empty() {
            0
        } else {
            match engine::delete_sources(&active.path, &demo_ids, &auth) {
                Ok(n) => n,
                Err(fail) => return map_engine_error(&fail.into_report()),
            }
        };

        match build_workspace_snapshot_for_today(active, false, today_days) {
            Ok(mut updated) => {
                if let Some(obj) = updated.as_object_mut() {
                    obj.insert("removed_count".into(), json!(removed));
                }
                HttpResponse::json(200, updated)
            }
            Err(resp) => resp,
        }
    })
}

fn utf16be_pdf_hex(text: &str) -> String {
    let mut hex = String::from("<FEFF");
    for unit in text.encode_utf16() {
        hex.push_str(&format!("{unit:04X}"));
    }
    hex.push('>');
    hex
}

pub(super) fn pdf_ascii_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            _ => out.push(' '),
        }
    }
    out
}

fn build_visual_demo_fapiao_pdf(
    invoice_no: &str,
    seller_en: &str,
    item_en: &str,
    term_en: &str,
    amount_en: &str,
    zh_lines: &[String],
) -> Vec<u8> {
    let mut stream = String::new();
    // 1. Invisible UTF-16BE Chinese extraction layer placed at the top margin (y = 396 down by 5pt)
    //    so each Chinese line stays in its own row and never collides with visible Helvetica text (y <= 338).
    stream.push_str("BT\n/F1 1 Tf\n3 Tr\n5 TL\n36 396 Td\n");
    for (idx, line) in zh_lines.iter().enumerate() {
        if idx > 0 {
            stream.push_str("T* ");
        }
        stream.push_str(&utf16be_pdf_hex(line));
        stream.push_str(" Tj\n");
    }
    stream.push_str("0 Tr\nET\n");

    // 2. Crisp vector Chinese e-fapiao layout using PDF built-in Helvetica / Helvetica-Bold
    // Warm paper background & crimson double border
    stream.push_str("q\n0.992 0.988 0.976 rg\n0 0 595 400 re f\n");
    stream.push_str("0.74 0.16 0.16 RG 1.8 w\n24 24 547 352 re S\n");
    stream.push_str("0.74 0.16 0.16 RG 0.6 w\n29 29 537 342 re S\n");
    // Header crimson double underline
    stream.push_str("0.74 0.16 0.16 RG 1.4 w\n150 326 m 445 326 l S\n");
    stream.push_str("0.74 0.16 0.16 RG 0.7 w\n150 322 m 445 322 l S\n");
    // Decorative circular stamp on top-right
    stream.push_str("0.80 0.22 0.22 RG 1.2 w\n");
    stream.push_str("488 345 m 506 345 520 331 520 313 c 520 295 506 281 488 281 c 470 281 456 295 456 313 c 456 331 470 345 488 345 c S\n");
    // Inner table grid
    stream.push_str("0.74 0.16 0.16 RG 0.8 w\n42 82 511 196 re S\n");
    stream.push_str("42 232 m 553 232 l S\n42 184 m 553 184 l S\n42 132 m 553 132 l S\n");
    stream.push_str("168 82 m 168 278 l S\n");
    stream.push_str("Q\n");

    // Title & stamp label
    let inv_esc = pdf_ascii_escape(invoice_no);
    let sel_esc = pdf_ascii_escape(seller_en);
    let itm_esc = pdf_ascii_escape(item_en);
    let trm_esc = pdf_ascii_escape(term_en);
    let amt_esc = pdf_ascii_escape(amount_en);

    stream.push_str(&format!(
        "BT\n0.74 0.16 0.16 rg\n/F2 16 Tf\n158 338 Td (ELECTRONIC VAT INVOICE  /  DEMO) Tj\nET\n\
         BT\n0.80 0.22 0.22 rg\n/F2 8 Tf\n466 315 Td (DEMO SEAL) Tj\n2 -11 Td (SUBVAULT) Tj\nET\n\
         BT\n0.35 0.35 0.38 rg\n/F1 9 Tf\n42 292 Td (Invoice No: {inv_esc}) Tj\n230 0 Td (Sample Document - Local Preview) Tj\nET\n"
    ));

    // Table labels (left column, muted crimson)
    stream.push_str(
        "BT\n0.62 0.18 0.18 rg\n/F2 10 Tf\n\
         54 251 Td (Issued By) Tj\n\
         0 -48 Td (Description) Tj\n\
         0 -50 Td (Term / Date) Tj\n\
         0 -50 Td (Total Paid) Tj\nET\n",
    );

    // Table values (right column, crisp charcoal ink)
    stream.push_str(&format!(
        "BT\n0.12 0.13 0.16 rg\n/F1 11 Tf\n\
         182 251 Td ({sel_esc}) Tj\n\
         0 -48 Td ({itm_esc}) Tj\n\
         0 -50 Td ({trm_esc}) Tj\n\
         /F2 14 Tf\n0 -50 Td ({amt_esc}) Tj\nET\n\
         BT\n0.45 0.45 0.50 rg\n/F1 8 Tf\n\
         42 48 Td (SubVault Format 6 Sample PDF - Original bytes preserved verbatim; bilingual extraction verified.) Tj\nET\n"
    ));

    let raw_stream = stream.as_bytes();
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let o1 = pdf.len();
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    let o2 = pdf.len();
    pdf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
    let o3 = pdf.len();
    pdf.extend_from_slice(
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 400] /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> /Contents 4 0 R >>\nendobj\n",
    );
    let o4 = pdf.len();
    pdf.extend_from_slice(
        format!("4 0 obj\n<< /Length {} >>\nstream\n", raw_stream.len()).as_bytes(),
    );
    pdf.extend_from_slice(raw_stream);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");
    let o5 = pdf.len();
    pdf.extend_from_slice(
        b"5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
    );
    let o6 = pdf.len();
    pdf.extend_from_slice(
        b"6 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>\nendobj\n",
    );
    let xref = pdf.len();
    pdf.extend_from_slice(b"xref\n0 7\n0000000000 65535 f \n");
    for off in [o1, o2, o3, o4, o5, o6] {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!("trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    pdf
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '$' => [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '#' => [0x0A, 0x1F, 0x0A, 0x0A, 0x1F, 0x0A, 0x00],
        _ => [0x00; 7],
    }
}

fn png_chunk(chunk_type: &[u8; 4], data: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32_slices(&[chunk_type, data]).to_be_bytes());
}

fn build_demo_receipt_png(date_iso: &str) -> Vec<u8> {
    const W: usize = 360;
    const H: usize = 420;
    let mut rgb = vec![0u8; W * H * 3];

    // Background desk tint (#E8ECEF) and paper receipt sheet (#FCFBF8)
    for y in 0..H {
        for x in 0..W {
            let in_paper = (20..W - 20).contains(&x) && (18..H - 18).contains(&y);
            let on_border = in_paper && (x == 20 || x == W - 21 || y == 18 || y == H - 19);
            let color: [u8; 3] = if on_border {
                [210, 214, 220]
            } else if in_paper {
                [252, 251, 248]
            } else {
                [235, 239, 243]
            };
            let idx = (y * W + x) * 3;
            rgb[idx..idx + 3].copy_from_slice(&color);
        }
    }

    let mut fill_rect = |rx: usize, ry: usize, rw: usize, rh: usize, col: [u8; 3]| {
        for y in ry..(ry + rh).min(H) {
            for x in rx..(rx + rw).min(W) {
                let idx = (y * W + x) * 3;
                rgb[idx..idx + 3].copy_from_slice(&col);
            }
        }
    };

    // Top accent bar & dashed dividers
    fill_rect(20, 18, W - 40, 8, [31, 111, 95]);
    for dx in (38..W - 38).step_by(10) {
        fill_rect(dx, 108, 6, 2, [198, 203, 210]);
        fill_rect(dx, 252, 6, 2, [198, 203, 210]);
        fill_rect(dx, 326, 6, 2, [198, 203, 210]);
    }

    let mut draw_text = |text: &str, x0: usize, y0: usize, scale: usize, col: [u8; 3]| {
        let mut cx = x0;
        for ch in text.chars() {
            let rows = glyph_5x7(ch);
            for (ry, &bits) in rows.iter().enumerate() {
                for rx in 0..5 {
                    if (bits >> (4 - rx)) & 1 != 0 {
                        for sy in 0..scale {
                            for sx in 0..scale {
                                let px = cx + rx * scale + sx;
                                let py = y0 + ry * scale + sy;
                                if px < W && py < H {
                                    let idx = (py * W + px) * 3;
                                    rgb[idx..idx + 3].copy_from_slice(&col);
                                }
                            }
                        }
                    }
                }
            }
            cx += 6 * scale;
        }
    };

    let ink = [28, 32, 38];
    let muted = [100, 110, 122];
    let accent = [24, 102, 86];

    draw_text("COFFEE ROASTERS LAB", 46, 44, 2, ink);
    draw_text("SAMPLE RECEIPT IMAGE", 62, 74, 2, muted);
    draw_text(&format!("DATE: {date_iso}"), 44, 130, 2, ink);
    draw_text("ORDER: #CR-2048", 44, 158, 2, muted);
    draw_text("ITEM: BEAN BOX", 44, 192, 2, ink);
    draw_text("CYCLE: MONTHLY", 44, 220, 2, muted);
    draw_text("TOTAL", 44, 274, 2, muted);
    draw_text("USD 19.99", 154, 270, 3, accent);
    draw_text("IMAGE ONLY - NO OCR", 66, 348, 2, muted);
    draw_text("TRY QUICK TRIAGE", 84, 372, 2, accent);

    // Build raw PNG scanlines (filter byte 0 per row)
    let mut raw = Vec::with_capacity(H * (1 + W * 3));
    for y in 0..H {
        raw.push(0);
        let row_start = y * W * 3;
        raw.extend_from_slice(&rgb[row_start..row_start + W * 3]);
    }
    let idat = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);

    let mut png = Vec::new();
    png.extend_from_slice(b"\x89PNG\r\n\x1A\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(W as u32).to_be_bytes());
    ihdr.extend_from_slice(&(H as u32).to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(2); // color type RGB
    ihdr.push(0);
    ihdr.push(0);
    ihdr.push(0);
    png_chunk(b"IHDR", &ihdr, &mut png);
    png_chunk(b"IDAT", &idat, &mut png);
    png_chunk(b"IEND", &[], &mut png);
    png
}

fn format_zh_epoch_days(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}年{m}月{d}日")
}
