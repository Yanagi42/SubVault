use super::*;

#[test]
fn redacts_chinese_fapiao_fields_uscc_and_yuan_amounts() {
    let input = concat!(
        "名 称：北京星云科技有限公司\n",
        "名\u{3000}称：上海测试网络有限公司\n",
        "购买方名称：深圳示例科技股份有限公司\n",
        "纳税人识别号：91110108MA01ABCD12\n",
        "统一社会信用代码 91310000775785552L 与 91110108MA01ABCD12\n",
        "地址、电话：北京市海淀区中关村大街1号 010-12345678\n",
        "开户行及账号：中国工商银行 6222021001123456789\n",
        "发票代码：011002200111\n",
        "发票号码：24112000000123456789\n",
        "校验码：12345 67890 12345 67890\n",
        "机器编号：661619901234\n",
        "订单号：ORD202610150001\n",
        "开票人：王五\n",
        "收款人：张三\n",
        "复 核：李四\n",
        "价税合计：98.00元\n",
        "优惠：98元\n",
        "标签：ABCDEFGHJKLMNPQRTU\n",
    );

    let mut redactor = Redactor::new(Vec::new());
    let (out, _) = redact_plain_text(input, &mut redactor);

    assert!(out.contains("名 称：[REDACTED_FIELD_"), "{out}");
    assert!(out.contains("名\u{3000}称：[REDACTED_FIELD_"), "{out}");
    assert!(out.contains("购买方名称：[REDACTED_FIELD_"), "{out}");
    assert!(out.contains("纳税人识别号：[REDACTED_FIELD_"), "{out}");
    assert!(
        out.contains("统一社会信用代码 [REDACTED_ID_1] 与 [REDACTED_ID_2]"),
        "{out}"
    );
    assert!(out.contains("地址、电话：[REDACTED_FIELD_"), "{out}");
    assert!(out.contains("开户行及账号：[REDACTED_FIELD_"), "{out}");
    assert!(out.contains("发票号码：[REDACTED_FIELD_"), "{out}");
    assert!(out.contains("价税合计：[AMOUNT_"), "{out}");
    assert!(out.contains("]元"), "{out}");
    assert!(out.contains("标签：ABCDEFGHJKLMNPQRTU"), "{out}");

    for secret in [
        "北京星云科技有限公司",
        "上海测试网络有限公司",
        "深圳示例科技股份有限公司",
        "91110108MA01ABCD12",
        "91310000775785552L",
        "中关村大街1号",
        "010-12345678",
        "6222021001123456789",
        "011002200111",
        "24112000000123456789",
        "661619901234",
        "ORD202610150001",
        "王五",
        "张三",
        "李四",
        "98.00",
        "98元",
    ] {
        assert!(!out.contains(secret), "leaked {secret:?} in:\n{out}");
    }
}

#[test]
fn redacts_national_ids_phones_masked_cards_and_last4_refs() {
    let input = concat!(
        "Resident ID 11010119900307123X and 31010119851215002x\n",
        "US SSN 123-45-6789\n",
        "Federal Tax EIN 12-3456789\n",
        "FEIN: 98-7654321\n",
        "Catalog code 12-3456789\n",
        "Phones: (415) 555-0199, +1 (415) 555-0199, 415.555.0199\n",
        "Landlines: 010-12345678 and 0755-88886666.\n",
        "Cards: 6222 **** **** 1234 and **** **** **** 4242\n",
        "Cell numbers: 138****8000 and 138 **** 8000\n",
        "Paid with Visa ending in 4242, card ends in 6184, last 4 digits: 9012\n",
        "银行卡尾号8899 / 卡号尾号 7766\n",
        "Resolution: 1920x1080\n",
    );

    let mut redactor = Redactor::new(Vec::new());
    let (out, _) = redact_plain_text(input, &mut redactor);

    assert_eq!(redactor.counts.header_fields, 0, "{out}");
    assert!(out.contains("Catalog code 12-3456789"), "{out}");
    assert!(out.contains("Resolution: 1920x1080"), "{out}");
    assert!(out.contains("Cell numbers: [REDACTED_ID_"), "{out}");
    assert!(out.contains("Visa ending in [REDACTED_ID_"), "{out}");
    assert!(out.contains("card ends in [REDACTED_ID_"), "{out}");
    assert!(out.contains("last 4 digits: [REDACTED_ID_"), "{out}");
    assert!(out.contains("银行卡尾号[REDACTED_ID_"), "{out}");
    assert!(out.contains("卡号尾号 [REDACTED_ID_"), "{out}");

    for secret in [
        "11010119900307123X",
        "31010119851215002x",
        "123-45-6789",
        "98-7654321",
        "(415) 555-0199",
        "+1 (415) 555-0199",
        "555-0199",
        "415.555.0199",
        "010-12345678",
        "0755-88886666",
        "6222 **** **** 1234",
        "**** **** **** 4242",
        "138****8000",
        "138 **** 8000",
        "4242",
        "6184",
        "9012",
        "8899",
        "7766",
    ] {
        assert!(!out.contains(secret), "leaked {secret:?} in:\n{out}");
    }
    assert!(!out.contains("Federal Tax EIN 12-3456789"), "{out}");
}

#[test]
fn redacts_uuids_payment_ids_eu_vat_dates_and_suffix_amounts() {
    let input = concat!(
        "Trace: 550e8400-e29b-41d4-a716-446655440000\n",
        "Stripe: in_1Ab2Cd3Ef4Gh5Ij6 cus_NffrFeUfNV2Hib pi_3MtwBwLkdIwHu7ix pm_1CardToken99 ch_3Abcdefgh sub_12345678 cs_test_a1b2c3d4e5f6 py_1A2B3C4D re_9Z8Y7X6W\n",
        "Labels: in_memory sub_total re_authentication\n",
        "Registration: DE123456789 FRXX123456789 GB123456789 IE1A23456B NL123456789B01 ESA1234567B IT12345678901\n",
        "Dates: 15 Oct 2026, 3 November 2026, 2026.05.01, 2026.10.15, 1985-04-20\n",
        "Prices: 10,00 €, 19,99 €, 20.00 $, 15.00 £, 98.00元, 98元, ₺199,99, 149.99 TL, TRY 249.00\n",
        "Promo: Try 7 days free / TRY 30 DAYS FREE\n",
        "Qty: Item 1 $9.99\n",
    );

    let mut redactor = Redactor::new(Vec::new());
    let (out, _) = redact_plain_text(input, &mut redactor);

    assert_eq!(redactor.counts.header_fields, 0, "{out}");
    assert!(
        out.contains("Labels: in_memory sub_total re_authentication"),
        "{out}"
    );
    assert!(out.contains("Promo: Try 7 days free / TRY 30 DAYS FREE"), "{out}");
    assert!(out.contains("Registration: [REDACTED_ID_"), "{out}");
    assert!(out.contains("Qty: Item 1 $[AMOUNT_"), "{out}");
    assert!(out.contains("[DATE_TEXT_"), "{out}");
    assert!(out.contains("[DATE_ISO_"), "{out}");
    assert!(out.contains("] €"), "{out}");
    assert!(out.contains("] $"), "{out}");
    assert!(out.contains("] £"), "{out}");
    assert!(out.contains("]元"), "{out}");
    assert!(out.contains("₺[AMOUNT_"), "{out}");
    assert!(out.contains("] TL"), "{out}");
    assert!(out.contains("TRY [AMOUNT_"), "{out}");
    assert!(!out.contains("199,99"), "{out}");
    assert!(!out.contains("149.99"), "{out}");
    assert!(!out.contains("249.00"), "{out}");

    for secret in [
        "550e8400-e29b-41d4-a716-446655440000",
        "in_1Ab2Cd3Ef4Gh5Ij6",
        "cus_NffrFeUfNV2Hib",
        "pi_3MtwBwLkdIwHu7ix",
        "pm_1CardToken99",
        "ch_3Abcdefgh",
        "sub_12345678",
        "cs_test_a1b2c3d4e5f6",
        "py_1A2B3C4D",
        "re_9Z8Y7X6W",
        "DE123456789",
        "FRXX123456789",
        "GB123456789",
        "IE1A23456B",
        "NL123456789B01",
        "ESA1234567B",
        "IT12345678901",
        "15 Oct 2026",
        "3 November 2026",
        "2026.05.01",
        "2026.10.15",
        "1985-04-20",
        "10,00",
        "19,99",
        "20.00",
        "15.00",
        "98.00",
        "9.99",
    ] {
        assert!(!out.contains(secret), "leaked {secret:?} in:\n{out}");
    }
}

#[test]
fn redacts_html_adjacent_cells_entities_and_expanded_url_attrs() {
    let html = concat!(
        "<!doctype html><html><body>\n",
        "<table>\n",
        "<tr><th>纳税人识别号</th><td>91110108MA01ABCD12</td></tr>\n",
        "<tr><th>名 称：</th><td>星云科技有限公司</td></tr>\n",
        "<tr><td>Billing Name</td><td>Alice Secret</td><td>订单号</td><td>ORD-889900</td></tr>\n",
        "<tr><th>Amount</th><td>19,99 €</td></tr>\n",
        "</table>\n",
        "<p>Contact: alice&#64;example&#x2E;com for AT&amp;T &lt;Pro&gt;</p>\n",
        "<img srcset=\"https://cdn.example.com/u1-1x.png 1x, https://cdn.example.com/u1-2x.png 2x\" />\n",
        "<button formaction=\"https://pay.example.com/checkout?acct=secret99\">Pay</button>\n",
        "<svg><use xlink:href=\"https://tracker.example.com/icon.svg#user42\" /></svg>\n",
        "</body></html>\n",
    );

    let mut redactor = Redactor::new(Vec::new());
    let (out, lines) = redact_html(html, &mut redactor);

    assert!(!lines.is_empty());
    assert_eq!(redactor.counts.header_fields, 4, "{out}");
    assert_eq!(redactor.counts.amounts, 1, "{out}");
    assert_eq!(redactor.counts.emails, 1, "{out}");
    assert_eq!(redactor.counts.urls_and_ips, 3, "{out}");
    assert!(
        out.contains("<tr><th>纳税人识别号</th><td>[REDACTED_FIELD_"),
        "{out}"
    );
    assert!(
        out.contains("<tr><th>名 称：</th><td>[REDACTED_FIELD_"),
        "{out}"
    );
    assert!(
        out.contains("<td>Billing Name</td><td>[REDACTED_FIELD_"),
        "{out}"
    );
    assert!(out.contains("<td>订单号</td><td>[REDACTED_FIELD_"), "{out}");
    assert!(out.contains("<tr><th>Amount</th><td>[AMOUNT_"), "{out}");
    assert!(
        out.contains("Contact: [REDACTED_EMAIL_1] for AT&amp;T &lt;Pro&gt;"),
        "{out}"
    );
    assert!(out.contains("srcset=\"[REDACTED_URL_"), "{out}");
    assert!(out.contains("formaction=\"[REDACTED_URL_"), "{out}");
    assert!(out.contains("xlink:href=\"[REDACTED_URL_"), "{out}");

    for secret in [
        "91110108MA01ABCD12",
        "星云科技有限公司",
        "Alice Secret",
        "ORD-889900",
        "19,99",
        "alice",
        "example.com",
        "cdn.example.com",
        "pay.example.com",
        "tracker.example.com",
        "secret99",
        "user42",
    ] {
        assert!(!out.contains(secret), "leaked {secret:?} in:\n{out}");
    }
}

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    fn zip_crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = out.len() as u32;
        let crc = zip_crc32(data);
        let len = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        // Local file header (method 0 = stored)
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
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
    out.extend_from_slice(&central);

    // End of central directory
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn unwrap_redact(res: Result<RedactedPayload, Fail>) -> RedactedPayload {
    res.unwrap_or_else(|err| panic!("redact_loaded failed: {}", err.into_report().body))
}

#[test]
fn redacts_eml_and_mhtml_headers_qp_base64_and_omits_raw_attachments() {
    // 1. `.eml` with RFC 2047 headers, QP HTML body, base64 plain text, and base64 PDF attachment
    let eml = concat!(
        "From: =?UTF-8?B?S2VzdHJlbCBQYXk=?= <billing@kestrelpay.example>\r\n",
        "To: Alice Secretperson <alice.secret@private.example>\r\n",
        "Subject: Receipt #INV-77889900 for alice.secret@private.example on Oct 5, 2026\r\n",
        "Date: Mon, 05 Oct 2026 10:00:00 +0800\r\n",
        "MIME-Version: 1.0\r\n",
        "Content-Type: multipart/mixed; boundary=\"mix1\"\r\n\r\n",
        "--mix1\r\n",
        "Content-Type: multipart/alternative; boundary=\"alt1\"\r\n\r\n",
        "--alt1\r\n",
        "Content-Type: text/plain; charset=utf-8\r\n",
        "Content-Transfer-Encoding: base64\r\n\r\n",
        "UGxhaW4gdGV4dCBib2R5\r\n",
        "--alt1\r\n",
        "Content-Type: text/html; charset=utf-8\r\n",
        "Content-Transfer-Encoding: quoted-printable\r\n\r\n",
        "<html><body><script>var tok='LEAK_SCRIPT_TOKEN';</script>",
        "<p>Customer Name: Alice Secretperson</p>",
        "<p>Your account: alice.secret@private.example</p>",
        "<p>Amount paid: $29.=\r\n95</p>",
        "<p>Order: ORD-55443322</p>",
        "</body></html>\r\n",
        "--alt1--\r\n",
        "--mix1\r\n",
        "Content-Type: application/pdf; name=\"Alice_Secret_Invoice.pdf\"\r\n",
        "Content-Transfer-Encoding: base64\r\n\r\n",
        "JVBERi0xLjQKJVNFQ1JFVF9QREZfQkxPQg==\r\n",
        "--mix1--\r\n"
    );
    let loaded_eml = LoadedInput {
        bytes: eml.as_bytes().to_vec(),
        media_type: Some(super::super::html::EML_MEDIA_TYPE.into()),
        input_mode: "external_file",
        source_id: None,
        vault_format: None,
        protection: None,
    };
    let payload = unwrap_redact(redact_loaded(&loaded_eml, Vec::new()));
    assert_eq!(payload.kind, InputKind::Email);
    let out = &payload.final_output;
    assert!(out.contains("# input_kind: email"), "{out}");
    assert!(out.contains("--- EMAIL HEADERS ---"), "{out}");
    assert!(out.contains("From: [REDACTED_FIELD_"), "{out}");
    assert!(out.contains("To: [REDACTED_FIELD_"), "{out}");
    assert!(out.contains("--- EMAIL BODY ---"), "{out}");
    assert!(out.contains("Amount paid: $[AMOUNT_"), "{out}");
    assert!(
        out.contains("# attachments: pdf_attachment_omitted"),
        "{out}"
    );
    for secret in [
        "Kestrel Pay",
        "billing@kestrelpay.example",
        "Alice Secretperson",
        "alice.secret@private.example",
        "INV-77889900",
        "ORD-55443322",
        "29.95",
        "LEAK_SCRIPT_TOKEN",
        "Alice_Secret_Invoice.pdf",
        "JVBERi0xLjQK",
        "UGxhaW4gdGV4dCBib2R5",
        "=20",
    ] {
        assert!(!out.contains(secret), "EML leaked {secret:?}:\n{out}");
    }

    // 2. `.mhtml` webmail wrapper with embedded iframe receipt
    let mhtml = concat!(
        "From: <Saved by Blink>\r\n",
        "Subject: QQ Mail\r\n",
        "MIME-Version: 1.0\r\n",
        "Content-Type: multipart/related; type=\"text/html\"; boundary=\"mht1\"\r\n\r\n",
        "--mht1\r\n",
        "Content-Type: text/html; charset=utf-8\r\n",
        "Content-Location: https://mail.qq.com/cgi-bin/frame_html\r\n\r\n",
        "<html><body><nav>收件箱</nav><iframe src=\"cid:body\"></iframe></body></html>\r\n",
        "--mht1\r\n",
        "Content-Type: text/html; charset=utf-8\r\n",
        "Content-Location: cid:body\r\n\r\n",
        "<html><body><p>您的账号：secret.qq@qq.com</p><p>实付金额：¥68.00</p></body></html>\r\n",
        "--mht1--\r\n"
    );
    let loaded_mht = LoadedInput {
        bytes: mhtml.as_bytes().to_vec(),
        media_type: Some(super::super::html::MHTML_MEDIA_TYPE.into()),
        input_mode: "external_file",
        source_id: None,
        vault_format: None,
        protection: None,
    };
    let payload_mht = unwrap_redact(redact_loaded(&loaded_mht, Vec::new()));
    assert_eq!(payload_mht.kind, InputKind::Email);
    assert!(payload_mht.final_output.contains("¥[AMOUNT_"));
    for secret in ["secret.qq@qq.com", "68.00", "--mht1"] {
        assert!(
            !payload_mht.final_output.contains(secret),
            "MHTML leaked {secret:?}:\n{}",
            payload_mht.final_output
        );
    }
}

#[test]
fn redacts_xlsx_workbook_rows_including_names_emails_bare_amounts_and_order_ids() {
    let shared_strings = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
        "<si><t>微信昵称：[张三丰]</t></si>",
        "<si><t>导出账号：alice.wx@private.cn</t></si>",
        "<si><t>交易时间</t></si>",
        "<si><t>交易对方</t></si>",
        "<si><t>商品</t></si>",
        "<si><t>金额(元)</t></si>",
        "<si><t>交易单号</t></si>",
        "<si><t>备注</t></si>",
        "<si><t>2026-10-01 09:00:00</t></si>",
        "<si><t>Kestrel Cloud</t></si>",
        "<si><t>Pro Plan (bob@secret.dev)</t></si>",
        "<si><t>WX9988776655</t></si>",
        "<si><t>给李四代付</t></si>",
        "</sst>"
    );
    let sheet1 = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>",
        "<row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c></row>",
        "<row r=\"2\"><c r=\"A2\" t=\"s\"><v>1</v></c></row>",
        "<row r=\"3\">",
        "<c r=\"A3\" t=\"s\"><v>2</v></c><c r=\"B3\" t=\"s\"><v>3</v></c>",
        "<c r=\"C3\" t=\"s\"><v>4</v></c><c r=\"D3\" t=\"s\"><v>5</v></c>",
        "<c r=\"E3\" t=\"s\"><v>6</v></c><c r=\"F3\" t=\"s\"><v>7</v></c>",
        "</row>",
        "<row r=\"4\">",
        "<c r=\"A4\" t=\"s\"><v>8</v></c><c r=\"B4\" t=\"s\"><v>9</v></c>",
        "<c r=\"C4\" t=\"s\"><v>10</v></c><c r=\"D4\"><v>68.00</v></c>",
        "<c r=\"E4\" t=\"s\"><v>11</v></c><c r=\"F4\" t=\"s\"><v>12</v></c>",
        "</row>",
        "</sheetData></worksheet>"
    );
    let workbook = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
        "<sheets><sheet name=\"Sheet1\" sheetId=\"1\"/></sheets></workbook>"
    );
    let content_types = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>"
    );
    let xlsx_bytes = build_stored_zip(&[
        ("[Content_Types].xml", content_types.as_bytes()),
        ("xl/workbook.xml", workbook.as_bytes()),
        ("xl/sharedStrings.xml", shared_strings.as_bytes()),
        ("xl/worksheets/sheet1.xml", sheet1.as_bytes()),
    ]);

    let loaded = LoadedInput {
        bytes: xlsx_bytes,
        media_type: Some(super::super::csv_ingest::XLSX_MEDIA_TYPE.into()),
        input_mode: "external_file",
        source_id: None,
        vault_format: None,
        protection: None,
    };
    let payload = unwrap_redact(redact_loaded(&loaded, Vec::new()));
    assert_eq!(payload.kind, InputKind::Xlsx);
    let out = &payload.final_output;
    assert!(out.contains("# input_kind: xlsx"), "{out}");
    assert!(
        out.contains("交易时间 | 交易对方 | 商品 | 金额(元)"),
        "{out}"
    );
    assert!(out.contains("[AMOUNT_"), "{out}");
    assert!(out.contains("[REDACTED_FIELD_"), "{out}");
    assert!(out.contains("[REDACTED_EMAIL_"), "{out}");
    for secret in [
        "张三丰",
        "alice.wx@private.cn",
        "bob@secret.dev",
        "68.00",
        "WX9988776655",
        "给李四代付",
        "2026-10-01",
        "PK\x03\x04",
    ] {
        assert!(!out.contains(secret), "XLSX leaked {secret:?}:\n{out}");
    }
}

#[test]
fn redacts_non_utf8_text_csv_html_and_chinese_fapiao_xml() {
    // 1. GB18030 `.txt`
    let txt_zh = "姓名：王小明\n邮箱：wang@secret.cn\n实付金额：¥88.00\n";
    let (gbk_txt, _, _) = encoding_rs::GB18030.encode(txt_zh);
    let p_txt = unwrap_redact(redact_loaded(
        &LoadedInput {
            bytes: gbk_txt.into_owned(),
            media_type: Some("text/plain".into()),
            input_mode: "external_file",
            source_id: None,
            vault_format: None,
            protection: None,
        },
        Vec::new(),
    ));
    assert_eq!(p_txt.kind, InputKind::Text);
    assert!(p_txt.final_output.contains("¥[AMOUNT_"));
    assert!(!p_txt.final_output.contains("王小明"));
    assert!(!p_txt.final_output.contains("wang@secret.cn"));
    assert!(!p_txt.final_output.contains("88.00"));

    // 2. UTF-16LE BOM `.csv`
    let csv_src = "Date,Account,Amount\r\n2026-10-05,alice@corp.dev,$19.99\r\n";
    let mut csv_u16 = vec![0xFFu8, 0xFEu8];
    for u in csv_src.encode_utf16() {
        csv_u16.extend_from_slice(&u.to_le_bytes());
    }
    let p_csv = unwrap_redact(redact_loaded(
        &LoadedInput {
            bytes: csv_u16,
            media_type: Some("text/csv".into()),
            input_mode: "external_file",
            source_id: None,
            vault_format: None,
            protection: None,
        },
        Vec::new(),
    ));
    assert_eq!(p_csv.kind, InputKind::Text);
    assert!(!p_csv.final_output.contains("alice@corp.dev"));
    assert!(!p_csv.final_output.contains("19.99"));
    assert!(!p_csv.final_output.contains("2026-10-05"));

    // 3. GB18030 `.html` decoded via `html_dom::decode_html_bytes_general`
    let html_zh = "<html><head><meta charset=\"gbk\"></head><body><table><tr><th>姓名</th><td>赵钱孙</td></tr><tr><th>实付金额</th><td>¥120.00</td></tr></table></body></html>";
    let (gbk_html, _, _) = encoding_rs::GB18030.encode(html_zh);
    let p_html = unwrap_redact(redact_loaded(
        &LoadedInput {
            bytes: gbk_html.into_owned(),
            media_type: None,
            input_mode: "external_file",
            source_id: None,
            vault_format: None,
            protection: None,
        },
        Vec::new(),
    ));
    assert_eq!(p_html.kind, InputKind::Html);
    assert!(p_html.final_output.contains("¥[AMOUNT_"));
    assert!(!p_html.final_output.contains("赵钱孙"));
    assert!(!p_html.final_output.contains("120.00"));

    // 4. Chinese 数电票 `.xml`
    let fapiao_xml = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<EInvoice>",
        "<Header><EInvoiceTag>电子发票（普通发票）</EInvoiceTag></Header>",
        "<EInvoiceData>",
        "<SellerInformation><SellerName>星澜算力科技有限公司</SellerName></SellerInformation>",
        "<BuyerInformation><BuyerName>张三个人秘密工作室</BuyerName></BuyerInformation>",
        "<BasicInformation><TotalTax-includedAmount>98.00</TotalTax-includedAmount>",
        "<Remark>订单号ORD-998877 手机13812345678</Remark></BasicInformation>",
        "<IssuItemInformation><ItemName>*信息技术服务*云算力年卡</ItemName></IssuItemInformation>",
        "</EInvoiceData>",
        "<TaxSupervisionInfo><InvoiceNumber>24112000000123456789</InvoiceNumber>",
        "<IssueTime>2026-10-20</IssueTime></TaxSupervisionInfo>",
        "</EInvoice>"
    );
    let p_xml = unwrap_redact(redact_loaded(
        &LoadedInput {
            bytes: fapiao_xml.as_bytes().to_vec(),
            media_type: Some("application/xml".into()),
            input_mode: "external_file",
            source_id: None,
            vault_format: None,
            protection: None,
        },
        Vec::new(),
    ));
    assert_eq!(p_xml.kind, InputKind::Xml);
    let xout = &p_xml.final_output;
    assert!(xout.contains("# input_kind: xml"), "{xout}");
    assert!(xout.contains("发票号码：[REDACTED_FIELD_"), "{xout}");
    assert!(xout.contains("购买方名称：[REDACTED_FIELD_"), "{xout}");
    assert!(xout.contains("价税合计：¥[AMOUNT_"), "{xout}");
    assert!(xout.contains("备注：[REDACTED_FIELD_"), "{xout}");
    for secret in [
        "张三个人秘密工作室",
        "24112000000123456789",
        "2026-10-20",
        "98.00",
        "ORD-998877",
        "13812345678",
    ] {
        assert!(!xout.contains(secret), "XML leaked {secret:?}:\n{xout}");
    }
}

#[test]
fn build_redacted_preview_html_sanitizes_and_highlights_email_and_html() {
    let eml = concat!(
        "From: Billing <secret-sender@example.com>\r\n",
        "To: Alice Zhang <alice@personal.test>\r\n",
        "Subject: Receipt for Alice Zhang Order INV-778899\r\n",
        "Date: Thu, 15 Oct 2026 10:00:00 +0000\r\n",
        "MIME-Version: 1.0\r\n",
        "Content-Type: text/html; charset=\"utf-8\"\r\n",
        "\r\n",
        "<!doctype html><html><head><style>@import url('https://evil.test/x.css'); .box { background: url(https://track.test/p.png); color: #222; }</style></head>",
        "<body><script>alert('xss')</script>",
        "<img src=\"https://track.test/logo.png\" alt=\"Acme Logo alice@personal.test\" onclick=\"evil()\">",
        "<div class=\"box\" style=\"background-image:url('https://evil.test/bg.jpg');padding:8px\">",
        "<table><tr><th>Customer</th><td>Alice Zhang</td></tr>",
        "<tr><th>Total</th><td>$29.99</td></tr></table>",
        "<a href=\"https://billing.example.com/inv/99\" onclick=\"bad()\">View invoice</a>",
        "</div></body></html>"
    );
    let loaded_eml = LoadedInput {
        bytes: eml.as_bytes().to_vec(),
        media_type: Some("message/rfc822".into()),
        input_mode: "vault_source",
        source_id: Some("src_test_eml".into()),
        vault_format: Some(6),
        protection: None,
    };
    let terms = vec!["Alice Zhang".to_string()];
    let preview = build_redacted_preview_html(&loaded_eml, InputKind::Email, &terms)
        .expect("HTML email should produce visual redacted preview");

    assert!(preview.contains("Content-Security-Policy"), "{preview}");
    assert!(preview.contains("img-src 'none'"), "{preview}");
    assert!(preview.contains("sv-mail-hdr"), "{preview}");
    assert!(preview.contains("sv-rp-term"), "{preview}");
    assert!(preview.contains("sv-rp-amount"), "{preview}");
    assert!(preview.contains("sv-img-ph"), "{preview}");
    assert!(preview.contains("padding:8px"), "{preview}");
    for forbidden in [
        "Alice Zhang",
        "alice@personal.test",
        "secret-sender@example.com",
        "INV-778899",
        "29.99",
        "evil.test",
        "track.test",
        "billing.example.com",
        "<script",
        "alert(",
        "onclick",
        "@import",
    ] {
        assert!(
            !preview.contains(forbidden),
            "preview HTML leaked {forbidden:?}:\n{preview}"
        );
    }

    // Plain-text PDF returns None (uses highlighted text viewer instead).
    let loaded_pdf = LoadedInput {
        bytes: b"%PDF-1.4\n".to_vec(),
        media_type: Some("application/pdf".into()),
        input_mode: "vault_source",
        source_id: Some("src_test_pdf".into()),
        vault_format: Some(6),
        protection: None,
    };
    assert!(build_redacted_preview_html(&loaded_pdf, InputKind::Pdf, &terms).is_none());
}

#[test]
fn redacts_google_play_sop_order_mastercard_nested_table_and_preserves_css_hex_colors() {
    let html = concat!(
        "<html><body style=\"color: #333333; background-color: #757575;\">\n",
        "<div style=\"color: #333333; background-color: #757575;\">\n",
        "<p>Dear Alex Chen,</p>\n",
        "<div><b>\n订单号： </b> SOP.3312-4456-7789-12345<br>\n",
        "<b>\n订购时间： </b> 2026年10月1日 GMT+9 18:26:30<br>\n",
        "<b>\n您的账号：</b> buyer@example.com</div>\n",
        "<table><tr><td>付款方式： </td><td><table><tbody><tr><td>Mastercard-4321</td></tr></tbody></table></td></tr></table>\n",
        "<p>Also Visa-9876 and GPA.1111-2222-3333-44444 and ₺699.99/month</p>\n",
        "<table><tr><td><b>Apple Account</b></td><td width=\"10\"></td><td>alice.icloud@example.com</td></tr></table>\n",
        "</div></body></html>\n"
    );
    let mut redactor = Redactor::new(Vec::new());
    let (out, _) = redact_html(html, &mut redactor);

    // CSS hex colors must NOT be corrupted into #[REDACTED_ID_...]
    assert!(out.contains("color: #333333;"), "{out}");
    assert!(out.contains("background-color: #757575;"), "{out}");
    // Sensitive order IDs, card numbers, salutations, emails, and amounts must be redacted
    for secret in [
        "SOP.3312-4456-7789-12345",
        "GPA.1111-2222-3333-44444",
        "Mastercard-4321",
        "4321",
        "9876",
        "Alex Chen",
        "buyer@example.com",
        "alice.icloud@example.com",
        "699.99",
    ] {
        assert!(!out.contains(secret), "HTML redaction leaked {secret:?}:\n{out}");
    }

    // Visual preview must also redact all of the above and preserve CSS hex colors
    let loaded = LoadedInput {
        bytes: html.as_bytes().to_vec(),
        media_type: Some("text/html".into()),
        input_mode: "vault_source",
        source_id: Some("src_gplay_html".into()),
        vault_format: Some(6),
        protection: None,
    };
    let preview = build_redacted_preview_html(&loaded, InputKind::Html, &[]).unwrap();
    assert!(preview.contains("#333333"), "{preview}");
    assert!(preview.contains("#757575"), "{preview}");
    for secret in [
        "SOP.3312-4456-7789-12345",
        "GPA.1111-2222-3333-44444",
        "4321",
        "9876",
        "Alex Chen",
        "buyer@example.com",
        "alice.icloud@example.com",
        "699.99",
    ] {
        assert!(
            !preview.contains(secret),
            "Visual preview leaked {secret:?}:\n{preview}"
        );
    }
}
