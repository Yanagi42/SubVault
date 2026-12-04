use super::*;

#[test]
fn parses_international_and_chinese_money_tokens() {
    assert_eq!(find_money_in_str("$19.99"), Some(("USD", "19.99".into())));
    assert_eq!(
        find_money_in_str("US$ 1,299.50"),
        Some(("USD", "1299.50".into()))
    );
    assert_eq!(find_money_in_str("¥98.00"), Some(("CNY", "98.00".into())));
    assert_eq!(find_money_in_str("￥128"), Some(("CNY", "128.00".into())));
    assert_eq!(find_money_in_str("68.50元"), Some(("CNY", "68.50".into())));
    assert_eq!(find_money_in_str("98.00 元"), Some(("CNY", "98.00".into())));
    assert_eq!(find_money_in_str("€12,99"), Some(("EUR", "12.99".into())));
    assert_eq!(find_money_in_str("19,99 €"), Some(("EUR", "19.99".into())));
    assert_eq!(
        find_money_in_str("1.299,50 €"),
        Some(("EUR", "1299.50".into()))
    );
    assert_eq!(find_money_in_str("20.00 $"), Some(("USD", "20.00".into())));
    assert_eq!(find_money_in_str("15.00 £"), Some(("GBP", "15.00".into())));
    assert_eq!(
        find_money_in_str("$20.00/mo"),
        Some(("USD", "20.00".into()))
    );
    assert_eq!(find_money_in_str("¥98/年"), Some(("CNY", "98.00".into())));
    assert_eq!(
        find_money_in_str("(USD 19.99)"),
        Some(("USD", "19.99".into()))
    );
    assert_eq!(find_money_in_str("A$29.00"), Some(("AUD", "29.00".into())));
    assert_eq!(find_money_in_str("C$35.00"), Some(("CAD", "35.00".into())));
    assert_eq!(find_money_in_str("S$12.50"), Some(("SGD", "12.50".into())));
    assert_eq!(
        find_money_in_str("VISA$20.00"),
        Some(("USD", "20.00".into()))
    );
    assert_eq!(
        find_money_in_str("Qty 1 $20.00"),
        Some(("USD", "20.00".into()))
    );
    assert_eq!(find_money_in_str("GBP 9.99"), Some(("GBP", "9.99".into())));
    assert_eq!(
        find_money_in_str("JPY 1,200"),
        Some(("JPY", "1200.00".into()))
    );
    assert_eq!(
        find_money_in_str("$25.00 CAD"),
        Some(("CAD", "25.00".into()))
    );
    // Turkish Lira (`TRY` / `₺` / `TL` / `里拉`) without colliding with English "Try ..."
    assert_eq!(normalize_currency("try"), Some("TRY"));
    assert_eq!(normalize_currency("TL"), Some("TRY"));
    assert_eq!(find_money_in_str("₺199.99"), Some(("TRY", "199.99".into())));
    assert_eq!(
        find_money_in_str("₺ 1.299,50"),
        Some(("TRY", "1299.50".into()))
    );
    assert_eq!(
        find_money_in_str("199,99 ₺"),
        Some(("TRY", "199.99".into()))
    );
    assert_eq!(
        find_money_in_str("TRY 249.99"),
        Some(("TRY", "249.99".into()))
    );
    assert_eq!(
        find_money_in_str("TRY ₺149,99"),
        Some(("TRY", "149.99".into()))
    );
    assert_eq!(
        find_money_in_str("249.99 TRY"),
        Some(("TRY", "249.99".into()))
    );
    assert_eq!(
        find_money_in_str("149,99 TL"),
        Some(("TRY", "149.99".into()))
    );
    assert_eq!(
        find_money_in_str("TL 149,99"),
        Some(("TRY", "149.99".into()))
    );
    assert_eq!(
        find_money_in_str("299.00里拉"),
        Some(("TRY", "299.00".into()))
    );
    assert_eq!(
        find_money_in_str("299.00 土耳其里拉"),
        Some(("TRY", "299.00".into()))
    );
    assert_eq!(find_money_in_str("Try 7 days free"), None);
    assert_eq!(find_money_in_str("try 30 days for free"), None);
    assert_eq!(find_money_in_str("TRY 7 DAYS FREE"), None);
    assert_eq!(find_money_in_str("1 try remaining"), None);
    // Reject malformed European grouping and date-like commas
    assert_eq!(normalize_amount_text("1.299,50"), Some("1299.50".into()));
    assert_eq!(normalize_amount_text("1.2.3,45"), None);
    assert_eq!(normalize_amount_text("2026.01,00"), None);
    assert_eq!(find_money_in_str("1.2.3,45 EUR"), None);
}

#[test]
fn parses_bilingual_service_periods_and_dot_dates() {
    assert_eq!(
        match_period_line("Billing period: Oct 1, 2026 - Nov 1, 2026"),
        Some(("2026-10-01".into(), "2026-11-01".into()))
    );
    assert_eq!(
        match_period_line("服务周期：2026年1月1日 至 2026年12月31日"),
        Some(("2026-01-01".into(), "2026-12-31".into()))
    );
    assert_eq!(
        match_period_line("Jan 15 - Feb 15, 2026"),
        Some(("2026-01-15".into(), "2026-02-15".into()))
    );
    assert_eq!(
        parse_date_token("2026.05.01"),
        Some("2026-05-01".to_string())
    );
    assert_eq!(
        parse_date_token("2024.02.29"),
        Some("2024-02-29".to_string())
    );
    assert_eq!(parse_date_token("2026.02.29"), None);
    assert_eq!(parse_date_token("2026-04-31"), None);
    assert_eq!(parse_date_token("2026-13-01"), None);
}

#[test]
fn extracts_styled_html_email_safely_ignoring_hidden_and_scripts() {
    let html = r#"<!doctype html>
<html>
<head><style>.price { color: green; }</style><script>alert("Amount paid $999.00");</script></head>
<body>
  <div style="display: none">Amount paid $888.00</div>
  <h1>OpenAI Receipt</h1>
  <p>From: OpenAI, LLC</p>
  <p>Account email: alice@example.com</p>
  <p>Date paid: October 5, 2026</p>
  <table style="border:1px solid #ccc">
    <tr><th>Plan</th><td>ChatGPT Plus (Monthly)</td></tr>
    <tr><th>Billing period</th><td>Oct 5, 2026 - Nov 5, 2026</td></tr>
    <tr><th>Amount paid</th><td class="price">$20.00</td></tr>
  </table>
</body>
</html>"#;
    let res = extract_real_html(html);
    assert_eq!(res.status, "matched");
    let amt = &res.candidates[res.adopt_amount_idx.unwrap()];
    assert_eq!(amt.value["currency"], "USD");
    assert_eq!(amt.value["amount_text"], "20.00");
    let per = &res.candidates[res.adopt_period_idx.unwrap()];
    assert_eq!(per.value["period_start"], "2026-10-05");
    assert_eq!(per.value["period_end"], "2026-11-05");
    assert_eq!(res.hints.vendor.as_deref(), Some("OpenAI, LLC"));
    assert_eq!(
        res.hints.account_label.as_deref(),
        Some("alice@example.com")
    );
    assert_eq!(res.hints.billing_cycle.as_deref(), Some("monthly"));
    assert_eq!(res.hints.bill_date.as_deref(), Some("2026-10-05"));
}

#[test]
fn handles_nested_html_tables_br_splitting_preheaders_del_and_zwsp() {
    let html = concat!(
        "<html><body>",
        "<div style=\"opacity:0; max-height:0px; font-size:0; mso-hide:all\">Amount paid: $777.00</div>",
        "<div style=\"opacity: 0.5\">From: Cursor</div>",
        "<table><tr><td>",
        "<table>",
        "<tr><th>Plan</th><td>Cursor Pro<br>2026.05.01 - 2026.06.01</td></tr>",
        "<tr><th>A\u{200B}mount p\u{200C}aid</th><td><del>$40.00</del> <s>$35.00</s> ",
        "<span style=\"text-decoration: line-through\">$30.00</span> $\u{FEFF}20.00\u{00AD}/mo</td></tr>",
        "</table>",
        "</td></tr></table>",
        "</body></html>",
    );
    let res = extract_real_html(html);
    assert_eq!(res.status, "matched");
    let amt = &res.candidates[res.adopt_amount_idx.unwrap()];
    assert_eq!(amt.value["currency"], "USD");
    assert_eq!(amt.value["amount_text"], "20.00");
    let per = &res.candidates[res.adopt_period_idx.unwrap()];
    assert_eq!(per.value["period_start"], "2026-05-01");
    assert_eq!(per.value["period_end"], "2026-06-01");
    assert_eq!(res.hints.vendor.as_deref(), Some("Cursor"));
}

#[test]
fn infers_jpy_vs_cny_for_yen_symbol_from_document_context() {
    let jpy_html = r#"<html><body>
            <h2>Tokyo Cloud Receipt</h2>
            <p>消費税 10% included (日本)</p>
            <p>Amount paid: ¥1,500</p>
        </body></html>"#;
    let res_jpy = extract_real_html(jpy_html);
    assert_eq!(res_jpy.status, "matched");
    let amt = &res_jpy.candidates[res_jpy.adopt_amount_idx.unwrap()];
    assert_eq!(amt.value["currency"], "JPY");
    assert_eq!(amt.value["amount_text"], "1500.00");

    let cny_html = r#"<html><body>
            <h2>人民币收据 (日本旅游纪念品)</h2>
            <p>实付金额：¥98.00</p>
        </body></html>"#;
    let res_cny = extract_real_html(cny_html);
    assert_eq!(res_cny.status, "matched");
    let amt_cny = &res_cny.candidates[res_cny.adopt_amount_idx.unwrap()];
    assert_eq!(amt_cny.value["currency"], "CNY");
    assert_eq!(amt_cny.value["amount_text"], "98.00");
}

#[test]
fn extracts_chinese_shudianpiao_preferring_jiasuiheji_and_metadata() {
    let fapiao_html = r#"<html><body>
            <h2>电子发票（普通发票）数电票</h2>
            <p>销方名称：腾讯云计算（北京）有限责任公司</p>
            <p>项目名称：*信息技术服务*云服务器包年</p>
            <p>开票日期：2026.05.01</p>
            <p>账号：个人</p>
            <table>
              <tr><th>合计</th><td>¥92.45</td></tr>
              <tr><th>税额</th><td>¥5.55</td></tr>
              <tr><th>价税合计（大写）玖拾捌元整</th><td>（小写）98.00</td></tr>
            </table>
        </body></html>"#;
    let res = extract_real_html(fapiao_html);
    assert_eq!(res.status, "matched");
    let amt = &res.candidates[res.adopt_amount_idx.unwrap()];
    assert_eq!(amt.value["currency"], "CNY");
    assert_eq!(amt.value["amount_text"], "98.00");
    assert_eq!(
        res.hints.vendor.as_deref(),
        Some("腾讯云计算（北京）有限责任公司")
    );
    assert_eq!(
        res.hints.plan_name.as_deref(),
        Some("*信息技术服务*云服务器包年")
    );
    assert_eq!(res.hints.account_label.as_deref(), Some("个人"));
    assert_eq!(res.hints.bill_date.as_deref(), Some("2026-05-01"));
}

#[test]
fn avoids_false_vendor_and_zero_due_conflicts() {
    let html = r#"<html><body>
            <h2>Receipt</h2>
            <p>Powered by Stripe</p>
            <p>From: Stripe, Inc.</p>
            <p>From 2026-10-01 to 2026-11-01</p>
            <p>Merchant: Notion Labs</p>
            <p>Subtotal: $18.00</p>
            <p>Total excluding tax: $18.00</p>
            <p>Total tax: $2.00</p>
            <p>Total: $20.00</p>
            <p>Amount paid: $20.00</p>
            <p>Total due: $0.00</p>
            <p>Balance due: $0.00</p>
        </body></html>"#;
    let res = extract_real_html(html);
    assert_eq!(res.status, "matched");
    let amt = &res.candidates[res.adopt_amount_idx.unwrap()];
    assert_eq!(amt.value["currency"], "USD");
    assert_eq!(amt.value["amount_text"], "20.00");
    let per = &res.candidates[res.adopt_period_idx.unwrap()];
    assert_eq!(per.value["period_start"], "2026-10-01");
    assert_eq!(per.value["period_end"], "2026-11-01");
    assert_eq!(res.hints.vendor.as_deref(), Some("Notion Labs"));

    // Paid receipt with Total + Total due $0.00 (no explicit Amount paid) must not conflict
    let total_only = r#"<html><body>
            <h2>Invoice Paid</h2>
            <p>From 2026-10-01 to 2026-11-01</p>
            <p>Total: $20.00</p>
            <p>Total due: $0.00</p>
        </body></html>"#;
    let res2 = extract_real_html(total_only);
    assert_eq!(res2.status, "matched");
    let amt2 = &res2.candidates[res2.adopt_amount_idx.unwrap()];
    assert_eq!(amt2.value["amount_text"], "20.00");
    assert!(res2.hints.vendor.is_none());
}

#[test]
fn parses_alipay_gbk_and_wechat_utf8_csv_statements() {
    let alipay_utf8 = "支付宝交易记录明细查询\n账号:[alice@example.com]\n------------------------------------\n交易时间,交易分类,交易对方,商品说明,收/支,金额,收/付款方式,交易状态\n2026-10-01 09:00:00,数字娱乐,Apple,iCloud+ 2TB包月,支出,68.00,招商银行,交易成功\n2026-10-03 12:30:00,办公效率,金山办公,WPS超级会员年卡,支出,148.00,余额宝,交易成功\n2026-10-05 18:00:00,退款,某商家,退款测试,收入,15.00,余额,退款成功\n";
    let (gbk_bytes, _, _) = encoding_rs::GB18030.encode(alipay_utf8);
    let res = parse_csv_statement(&gbk_bytes);
    assert_eq!(res.encoding, "gb18030");
    assert_eq!(res.provider, "alipay");
    assert_eq!(res.status, "statement");
    assert_eq!(res.transactions.len(), 3);
    assert_eq!(res.transactions[0].merchant, "Apple");
    assert_eq!(res.transactions[0].currency, "CNY");
    assert_eq!(res.transactions[0].amount_text, "68.00");
    assert_eq!(res.transactions[0].direction, "expense");
    assert_eq!(res.transactions[2].direction, "refund");
}

#[test]
fn parses_rfc4180_multiline_utf16_negatives_neutral_and_honest_unknown_csv() {
    // 1. Multiline RFC 4180 CSV with embedded newline, escaped quotes, and negative formats
    let multiline = "Date,Merchant,Description,Amount\r\n\
2026-10-01,OpenAI,\"ChatGPT Plus\r\n\"\"Team\"\" renewal\",$-20.00\r\n\
2026-10-02,WeChat,\"Note\nline 2\",¥-15.00\r\n\
2026-10-03,Bank,Credit adjustment,(20.00)\r\n\
2026-10-04,Stripe,Refund,($35.50)\r\n";
    let res = parse_csv_statement(multiline.as_bytes());
    assert_eq!(res.status, "statement");
    assert_eq!(res.transactions.len(), 4);
    assert_eq!(
        res.transactions[0].description,
        "ChatGPT Plus\n\"Team\" renewal"
    );
    assert_eq!(res.transactions[0].currency, "USD");
    assert_eq!(res.transactions[0].amount_text, "20.00");
    assert_eq!(res.transactions[0].direction, "refund");
    assert_eq!(res.transactions[1].currency, "CNY");
    assert_eq!(res.transactions[1].amount_text, "15.00");
    assert_eq!(res.transactions[1].direction, "refund");
    assert_eq!(res.transactions[2].amount_text, "20.00");
    assert_eq!(res.transactions[2].direction, "refund");
    assert_eq!(res.transactions[3].currency, "USD");
    assert_eq!(res.transactions[3].amount_text, "35.50");
    assert_eq!(res.transactions[3].direction, "refund");

    // 2. UTF-16LE BOM CSV
    let utf16_text =
        "Date,Merchant,Amount (USD),Direction\r\n2026-10-01,Cursor,20.00,expense\r\n";
    let mut utf16_bytes = vec![0xFFu8, 0xFEu8];
    for unit in utf16_text.encode_utf16() {
        utf16_bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let res16 = parse_csv_statement(&utf16_bytes);
    assert_eq!(res16.encoding, "utf-16le");
    assert_eq!(res16.status, "matched");
    assert_eq!(res16.adopt_amount_idx, Some(0));
    assert_eq!(res16.transactions[0].currency, "USD");
    assert_eq!(res16.transactions[0].amount_text, "20.00");

    // 3. 2024-2026 Alipay preamble, neutral transaction, and paid-amount column priority
    let alipay_new = "导出信息：\n支付宝账户：alice@example.com\n交易时间,交易分类,交易对方,商品说明,收/支,优惠金额,实付金额,交易状态\n2026-10-01 09:00:00,转账,余额宝,转入余额宝,中性交易,0.00,500.00,交易成功\n2026-10-02 10:00:00,软件,金山办公,WPS会员,支出,10.00,88.00,交易成功\n";
    let res_ali = parse_csv_statement(alipay_new.as_bytes());
    assert_eq!(res_ali.provider, "alipay");
    assert_eq!(
        res_ali.hints.account_label.as_deref(),
        Some("alice@example.com")
    );
    assert_eq!(res_ali.transactions.len(), 2);
    assert_eq!(res_ali.transactions[0].direction, "neutral");
    assert_eq!(res_ali.transactions[1].direction, "expense");
    assert_eq!(res_ali.transactions[1].amount_text, "88.00");

    // 4. Generic 1-row CSV without explicit direction/currency MUST NOT auto-adopt blindly
    let generic_one = "Date,Merchant,Amount\n2026-10-01,Acme,20.00\n";
    let res_gen = parse_csv_statement(generic_one.as_bytes());
    assert_eq!(res_gen.status, "statement");
    assert!(res_gen.adopt_amount_idx.is_none());
    assert_eq!(res_gen.transactions[0].direction, "unknown");
}

#[test]
fn refuses_credit_note_and_conflicting_amounts() {
    let credit = r#"<html><body><p>Document: Credit Note</p><p>Total $20.00</p></body></html>"#;
    let res = extract_real_html(credit);
    assert!(res.adopt_amount_idx.is_none());

    let refund_zh =
        r#"<html><body><p>负数发票（红字发票）</p><p>价税合计（小写）¥98.00</p></body></html>"#;
    let res_zh = extract_real_html(refund_zh);
    assert!(res_zh.adopt_amount_idx.is_none());

    let refund_en = r#"<html><body><p>Refund Confirmation</p><p>Amount refunded: $20.00</p><p>Amount paid: $20.00</p></body></html>"#;
    let res_en = extract_real_html(refund_en);
    assert!(res_en.adopt_amount_idx.is_none());

    let conflict =
        r#"<html><body><p>Amount paid: $20.00</p><p>Amount paid: $35.00</p></body></html>"#;
    let res2 = extract_real_html(conflict);
    assert_eq!(res2.status, "conflict");
    assert!(res2.adopt_amount_idx.is_none());
}

#[test]
fn extracts_google_one_play_receipts_chinese_and_english_with_nested_tables() {
    // 1. Realistic Chinese Google Play / Google One receipt with nested <div> inside <td>
    let zh_html = r#"<!doctype html>
<html>
<body>
  <table>
    <tr><td><div>Google Play</div></td></tr>
    <tr><td><div>感谢您。您已续订来自 Google LLC 的 Google One 订阅。</div></td></tr>
    <tr><td><div>订单号：GPA.3318-1234-5678-90123</div></td></tr>
    <tr><td><div>订购日期：2026年10月15日 上午10:23:14 GMT+8</div></td></tr>
    <tr><td><div>您的账号：alice.cloud@gmail.com</div></td></tr>
    <tr><td>
      <table>
        <tr>
          <th><div>项</div></th>
          <th><div>价格</div></th>
        </tr>
        <tr>
          <td><div>2 TB（Google One）(Google One)</div></td>
          <td><div>US$9.99/月</div></td>
        </tr>
        <tr>
          <td><div>自动续订价格</div></td>
          <td><div>US$9.99/月</div></td>
        </tr>
        <tr>
          <td><div>税费</div></td>
          <td><div>US$0.00</div></td>
        </tr>
        <tr>
          <td><div>总计</div></td>
          <td><div>US$9.99/月</div></td>
        </tr>
      </table>
    </td></tr>
    <tr><td><div>付款方式：Visa-1234</div></td></tr>
  </table>
</body>
</html>"#;
    let res_zh = extract_real_html(zh_html);
    assert_eq!(res_zh.status, "matched");
    let amt = &res_zh.candidates[res_zh.adopt_amount_idx.unwrap()];
    assert_eq!(amt.value["currency"], "USD");
    assert_eq!(amt.value["amount_text"], "9.99");
    assert_eq!(res_zh.hints.vendor.as_deref(), Some("Google One"));
    assert_eq!(
        res_zh.hints.plan_name.as_deref(),
        Some("2 TB（Google One）(Google One)")
    );
    assert_eq!(res_zh.hints.bill_date.as_deref(), Some("2026-10-15"));
    assert_eq!(
        res_zh.hints.account_label.as_deref(),
        Some("alice.cloud@gmail.com")
    );
    assert_eq!(res_zh.hints.billing_cycle.as_deref(), Some("monthly"));
    assert_eq!(res_zh.hints.category.as_deref(), Some("云存储"));

    // 2. Realistic English Google Play / Google One receipt with multi-line item cell,
    //    cross-line labels, noreply sender trap, and annual promo footer
    let en_html = r#"<!doctype html>
<html>
<body>
  <p>From: Google Play</p>
  <p>Email: googleplay-noreply@google.com</p>
  <p>Thank you. Your subscription to Google One on Google Play has been renewed.</p>
  <p>Subscription will automatically renew unless canceled.</p>
  <div>Order number:</div>
  <div>GPA.3318-9999-8888-77777</div>
  <div>Order date:</div>
  <div>Oct 15, 2026 10:23:14 AM GMT+8</div>
  <div>Your account:</div>
  <div>bob.dev@gmail.com</div>
  <table>
    <tr><td><div>Item</div></td><td><div>Price</div></td></tr>
    <tr>
      <td><div>Google AI Pro (2 TB) (Google One)</div><div>Google LLC</div></td>
      <td><div>$19.99/month</div></td>
    </tr>
    <tr><td><div>Tax</div></td><td><div>$0.00</div></td></tr>
    <tr><td><div>Total</div></td><td><div>$19.99/month</div></td></tr>
  </table>
  <p>Switch to an annual plan anytime to save 16%.</p>
</body>
</html>"#;
    let res_en = extract_real_html(en_html);
    assert_eq!(res_en.status, "matched");
    let amt_en = &res_en.candidates[res_en.adopt_amount_idx.unwrap()];
    assert_eq!(amt_en.value["currency"], "USD");
    assert_eq!(amt_en.value["amount_text"], "19.99");
    assert_eq!(res_en.hints.vendor.as_deref(), Some("Google One"));
    assert_eq!(
        res_en.hints.plan_name.as_deref(),
        Some("Google AI Pro (2 TB) (Google One)")
    );
    assert_eq!(res_en.hints.bill_date.as_deref(), Some("2026-10-15"));
    assert_eq!(
        res_en.hints.account_label.as_deref(),
        Some("bob.dev@gmail.com")
    );
    assert_eq!(res_en.hints.billing_cycle.as_deref(), Some("monthly"));
    assert_eq!(res_en.hints.category.as_deref(), Some("云存储"));

    // 3. Multi-column Stripe/SaaS table + headerless yearly Google One receipt
    let stripe_3col = r#"<html><body>
            <h2>Receipt</h2>
            <table><tr><td>From: Notion Labs</td><td>Order date: 2026-11-01</td></tr></table>
            <table>
              <tr><th>Description</th><th>Qty</th><th>Amount</th></tr>
              <tr><td>Plus Plan (Annual)</td><td>1</td><td>$120.00/year</td></tr>
            </table>
            <p>Total: $120.00</p>
        </body></html>"#;
    let res_3col = extract_real_html(stripe_3col);
    assert_eq!(res_3col.status, "matched");
    assert_eq!(res_3col.hints.vendor.as_deref(), Some("Notion Labs"));
    assert_eq!(res_3col.hints.bill_date.as_deref(), Some("2026-11-01"));
    assert_eq!(
        res_3col.hints.plan_name.as_deref(),
        Some("Plus Plan (Annual)")
    );
    assert_eq!(res_3col.hints.billing_cycle.as_deref(), Some("yearly"));

    let headerless_zh = r#"<html><body>
            <h2>您的 Google One 收据</h2>
            <p>购买日期：2026年11月02日</p>
            <table>
              <tr><td>Google One (100 GB)</td><td>HK$150.00/年</td></tr>
              <tr><td>总计（含税）</td><td>HK$150.00/年</td></tr>
            </table>
        </body></html>"#;
    let res_hl = extract_real_html(headerless_zh);
    assert_eq!(res_hl.status, "matched");
    let amt_hl = &res_hl.candidates[res_hl.adopt_amount_idx.unwrap()];
    assert_eq!(amt_hl.value["currency"], "HKD");
    assert_eq!(amt_hl.value["amount_text"], "150.00");
    assert_eq!(res_hl.hints.vendor.as_deref(), Some("Google One"));
    assert_eq!(
        res_hl.hints.plan_name.as_deref(),
        Some("Google One (100 GB)")
    );
    assert_eq!(res_hl.hints.bill_date.as_deref(), Some("2026-11-02"));
    assert_eq!(res_hl.hints.billing_cycle.as_deref(), Some("yearly"));
}

#[test]
fn extracts_google_one_tax_included_and_free_trial_zero_without_future_price() {
    // 1. Tax-included Chinese total must NOT be dropped by tax-line filter
    let tax_incl_zh = r#"<html><body>
            <h2>您的 Google Play 订单收据</h2>
            <p>订购日期：2026年10月15日 上午10:23:14 GMT+8</p>
            <p>您的账号：user.one@gmail.com</p>
            <table>
              <tr><th>项</th><th>价格</th></tr>
              <tr><td>2 TB（Google One）</td><td>US$9.99/月</td></tr>
              <tr><td>自动续订价格</td><td>US$9.99/月</td></tr>
              <tr><td>总计（内含相关税费）</td><td>US$9.99/月</td></tr>
            </table>
        </body></html>"#;
    let res_zh = extract_real_html(tax_incl_zh);
    assert_eq!(res_zh.status, "matched");
    let amt = &res_zh.candidates[res_zh.adopt_amount_idx.unwrap()];
    assert_eq!(amt.value["currency"], "USD");
    assert_eq!(amt.value["amount_text"], "9.99");
    assert_eq!(res_zh.hints.vendor.as_deref(), Some("Google One"));
    assert_eq!(
        res_zh.hints.plan_name.as_deref(),
        Some("2 TB（Google One）")
    );
    assert_eq!(res_zh.hints.bill_date.as_deref(), Some("2026-10-15"));
    assert_eq!(res_zh.hints.billing_cycle.as_deref(), Some("monthly"));
    assert_eq!(
        res_zh.hints.account_label.as_deref(),
        Some("user.one@gmail.com")
    );

    // 2. Free-trial $0.00 receipt with future Auto-renewing price $9.99 & "will renew on" clause
    let trial_en = r#"<html><body>
            <h2>Your Google Play Order Receipt</h2>
            <p>Order date: Oct 15, 2026 10:23:14 AM GMT+8</p>
            <p>Your account: trial.user@gmail.com</p>
            <table>
              <tr><th>Item</th><th>Price</th></tr>
              <tr><td>Google One (2 TB) - 1 month free trial</td><td>$0.00</td></tr>
              <tr><td>Auto-renewing price</td><td>$9.99/month</td></tr>
              <tr><td>Tax</td><td>$0.00</td></tr>
              <tr><td>Total</td><td>$0.00</td></tr>
            </table>
            <p>Your subscription will renew on Nov 15, 2026 unless canceled.</p>
        </body></html>"#;
    let res_trial = extract_real_html(trial_en);
    assert_eq!(res_trial.status, "matched");
    let amt_trial = &res_trial.candidates[res_trial.adopt_amount_idx.unwrap()];
    assert_eq!(amt_trial.value["currency"], "USD");
    assert_eq!(amt_trial.value["amount_text"], "0.00");
    assert_eq!(res_trial.hints.bill_date.as_deref(), Some("2026-10-15"));
}

#[test]
fn extracts_stripe_mjml_display_block_and_unseen_merchant_kestrel_metrics() {
    let html = r#"<!doctype html>
<html>
<head><title>Your receipt from Kestrel Metrics #1042-8891</title></head>
<body>
  <table>
    <tr>
      <td style="font-size:0px; padding:0">
        <div style="font-size:14px">
          <img src="https://cdn.example/logo.png" alt="Kestrel Metrics">
          <p><span style="display:block">Amount paid</span><span style="display:block">$32.48</span></p>
          <table>
            <tr><th>AMOUNT PAID</th><th>DATE PAID</th><th>PAYMENT METHOD</th></tr>
            <tr><td>$32.48</td><td>Oct 5, 2026</td><td>Visa - 4242</td></tr>
          </table>
          <h3>Summary</h3>
          <table>
            <tr>
              <td><div>Pro Team Plan</div><div>Oct 5 – Nov 5, 2026</div></td>
              <td>$30.00</td>
            </tr>
            <tr><td>Tax</td><td>$2.48</td></tr>
            <tr><td>Amount paid</td><td>$32.48</td></tr>
            <tr><td>Amount due</td><td>$0.00</td></tr>
          </table>
          <div>Bill to</div>
          <div>Alice Chen</div>
          <div>123 Market St, San Francisco</div>
          <div>alice@kestrel-user.dev</div>
        </div>
      </td>
    </tr>
  </table>
  <footer>Powered by Stripe · Download on the Apple App Store</footer>
</body>
</html>"#;
    let res = extract_real_html(html);
    assert_eq!(res.status, "matched");
    let amt = &res.candidates[res.adopt_amount_idx.unwrap()];
    assert_eq!(amt.value["currency"], "USD");
    assert_eq!(amt.value["amount_text"], "32.48");
    let per = &res.candidates[res.adopt_period_idx.unwrap()];
    assert_eq!(per.value["period_start"], "2026-10-05");
    assert_eq!(per.value["period_end"], "2026-11-05");
    assert_eq!(res.hints.vendor.as_deref(), Some("Kestrel Metrics"));
    assert_eq!(res.hints.plan_name.as_deref(), Some("Pro Team Plan"));
    assert_eq!(res.hints.bill_date.as_deref(), Some("2026-10-05"));
    assert_eq!(res.hints.billing_cycle.as_deref(), Some("monthly"));
    assert_eq!(
        res.hints.account_label.as_deref(),
        Some("alice@kestrel-user.dev")
    );
}

#[test]
fn extracts_apple_receipt_uppercase_xhtml_and_unseen_kumodesk_vat_table() {
    let apple_html = r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Transitional//EN"
  "http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd">
<HTML>
<HEAD><META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=utf-8"><TITLE>Your receipt from Apple.</TITLE></HEAD>
<BODY>
  <IMG SRC="cid:logo" ALT="Apple"><BR>
  <P>From: no_reply@email.apple.com</P>
  <P>Apple Account: me.cloud@icloud.com</P>
  <TABLE>
    <TR><TH>DATE</TH><TH>ORDER ID</TH><TH>DOCUMENT NO.</TH></TR>
    <TR><TD>Oct 24, 2026</TD><TD>MQT123456</TD><TD>198273645</TD></TR>
  </TABLE>
  <TABLE>
    <TR><TD>iCloud+ with 2TB of Storage (Monthly)<BR>Renews Nov 24, 2026</TD><TD>$9.99</TD></TR>
    <TR><TD>TOTAL</TD><TD>$9.99</TD></TR>
  </TABLE>
</BODY>
</HTML>"#;
    let res_apple = extract_real_html(apple_html);
    assert_eq!(res_apple.status, "matched");
    let amt = &res_apple.candidates[res_apple.adopt_amount_idx.unwrap()];
    assert_eq!(amt.value["currency"], "USD");
    assert_eq!(amt.value["amount_text"], "9.99");
    assert_eq!(res_apple.hints.vendor.as_deref(), Some("Apple"));
    assert_eq!(
        res_apple.hints.account_label.as_deref(),
        Some("me.cloud@icloud.com")
    );
    assert_eq!(res_apple.hints.bill_date.as_deref(), Some("2026-10-24"));
    assert_eq!(res_apple.hints.billing_cycle.as_deref(), Some("monthly"));
    assert!(res_apple
        .hints
        .plan_name
        .as_deref()
        .unwrap_or("")
        .contains("iCloud+ with 2TB"));

    let kumodesk_html = r#"<html><body>
            <h2>Receipt #KD-99</h2>
            <p>From: KumoDesk B.V.</p>
            <p>Support: billing@kumodesk.io</p>
            <p>Customer email: ops@acme.dev</p>
            <table>
              <tr><th>Item</th><th>Period</th><th>Tax</th><th>Total</th></tr>
              <tr>
                <td>Team Workspace ($19.00/seat/month)</td>
                <td>2026-10-01 - 2026-11-01</td>
                <td>€3.80</td>
                <td>€23.80</td>
              </tr>
            </table>
            <p>Total VAT: €3.80</p>
            <p>Total: €23.80</p>
        </body></html>"#;
    let res_kd = extract_real_html(kumodesk_html);
    assert_eq!(res_kd.status, "matched");
    let amt_kd = &res_kd.candidates[res_kd.adopt_amount_idx.unwrap()];
    assert_eq!(amt_kd.value["currency"], "EUR");
    assert_eq!(amt_kd.value["amount_text"], "23.80");
    assert_eq!(res_kd.hints.vendor.as_deref(), Some("KumoDesk B.V."));
    assert_eq!(res_kd.hints.account_label.as_deref(), Some("ops@acme.dev"));
    assert_eq!(res_kd.hints.billing_cycle.as_deref(), Some("monthly"));
    assert!(res_kd
        .hints
        .plan_name
        .as_deref()
        .unwrap_or("")
        .contains("Team Workspace"));
}

#[test]
fn extracts_steam_spaced_hkd_and_paypal_unseen_studio() {
    let steam_html = r#"<html><body>
            <h2>Thank you for your Steam purchase!</h2>
            <p>Receipt</p>
            <p>Date issued: 15 Oct, 2026</p>
            <p>Account name: steam_player_01</p>
            <table>
              <tr><th>Item</th><th>Price</th></tr>
              <tr><td>Hollow Expedition Deluxe</td><td>HK $150.00</td></tr>
              <tr><td>Subtotal</td><td>HK $150.00</td></tr>
              <tr><td>Total</td><td>HK $150.00</td></tr>
            </table>
        </body></html>"#;
    let res_steam = extract_real_html(steam_html);
    assert_eq!(res_steam.status, "matched");
    let amt_s = &res_steam.candidates[res_steam.adopt_amount_idx.unwrap()];
    assert_eq!(amt_s.value["currency"], "HKD");
    assert_eq!(amt_s.value["amount_text"], "150.00");
    assert_eq!(res_steam.hints.bill_date.as_deref(), Some("2026-10-15"));
    assert_eq!(
        res_steam.hints.account_label.as_deref(),
        Some("steam_player_01")
    );

    let paypal_html = r#"<html><body>
            <p>From: service@paypal.com</p>
            <h2>You sent a payment of $25.00 USD to Unseen Studio</h2>
            <p>Transaction date: Oct 18, 2026</p>
            <p>Account email: buyer@example.com</p>
        </body></html>"#;
    let res_pp = extract_real_html(paypal_html);
    assert_eq!(res_pp.status, "matched");
    let amt_pp = &res_pp.candidates[res_pp.adopt_amount_idx.unwrap()];
    assert_eq!(amt_pp.value["currency"], "USD");
    assert_eq!(amt_pp.value["amount_text"], "25.00");
    assert_eq!(res_pp.hints.bill_date.as_deref(), Some("2026-10-18"));
    assert_eq!(
        res_pp.hints.account_label.as_deref(),
        Some("buyer@example.com")
    );
}

#[test]
fn extracts_pdf_semantic_edge_cases_and_unseen_chinese_efapiao() {
    // 1. Spaced CJK e-fapiao for unseen merchant 星澜算力科技有限公司
    let fapiao_pages = vec![(
        1usize,
        vec![
            "电 子 发 票 （ 普 通 发 票 ）".to_string(),
            "开 票 日 期 ： 2026年10月20日".to_string(),
            "购 买 方 信 息".to_string(),
            "名 称 ： 张三个人工作室".to_string(),
            "销 售 方 信 息".to_string(),
            "名 称 ： 星澜算力科技有限公司".to_string(),
            "项目名称 规格型号 单位 数量 单价 金额 税率 税额".to_string(),
            "*信息技术服务*GPU算力会员年卡 1 92.45 92.45 6% 5.55".to_string(),
            "合 计 ¥92.45 ¥5.55".to_string(),
            "价 税 合 计 （ 大 写 ） 玖拾捌元整 （ 小 写 ） ¥98.00".to_string(),
            "活动说明：实付满¥200.00赠券".to_string(),
            "腾讯云账号：dev_star_01".to_string(),
        ],
    )];
    let res_fp = extract_real_pdf_from_pages(fapiao_pages);
    assert_eq!(res_fp.status, "matched");
    let amt_fp = &res_fp.candidates[res_fp.adopt_amount_idx.unwrap()];
    assert_eq!(amt_fp.value["currency"], "CNY");
    assert_eq!(amt_fp.value["amount_text"], "98.00");
    assert_eq!(res_fp.hints.vendor.as_deref(), Some("星澜算力科技有限公司"));
    assert_eq!(
        res_fp.hints.plan_name.as_deref(),
        Some("*信息技术服务*GPU算力会员年卡")
    );
    assert_eq!(res_fp.hints.bill_date.as_deref(), Some("2026-10-20"));
    assert_eq!(res_fp.hints.billing_cycle.as_deref(), Some("yearly"));
    assert_eq!(res_fp.hints.account_label.as_deref(), Some("dev_star_01"));

    // 2. Stripe/OpenAI-style PDF with inline `$20.00 paid on October 5, 2026`
    let stripe_pdf_pages = vec![(
        1usize,
        vec![
            "Receipt".to_string(),
            "From: Kestrel Cloud Inc.".to_string(),
            "$20.00 paid on October 5, 2026".to_string(),
            "Description Qty Unit price Amount".to_string(),
            "Pro Compute Plan 1 $20.00 $20.00".to_string(),
            "Oct 5, 2026 - Nov 5, 2026".to_string(),
            "Amount due $0.00".to_string(),
        ],
    )];
    let res_sp = extract_real_pdf_from_pages(stripe_pdf_pages);
    assert_eq!(res_sp.status, "matched");
    let amt_sp = &res_sp.candidates[res_sp.adopt_amount_idx.unwrap()];
    assert_eq!(amt_sp.value["currency"], "USD");
    assert_eq!(amt_sp.value["amount_text"], "20.00");
    assert_eq!(res_sp.hints.bill_date.as_deref(), Some("2026-10-05"));
    assert_eq!(res_sp.hints.vendor.as_deref(), Some("Kestrel Cloud Inc."));
    assert_eq!(res_sp.hints.billing_cycle.as_deref(), Some("monthly"));

    // 3. Multi-service AWS invoice with `Total for ...` subtotals must NOT conflict
    let aws_pages = vec![(
        1usize,
        vec![
            "Payment Confirmation".to_string(),
            "Total for Amazon EC2: $12.00".to_string(),
            "Total for Amazon S3: $3.00".to_string(),
            "Invoice Total: $15.00".to_string(),
        ],
    )];
    let res_aws = extract_real_pdf_from_pages(aws_pages);
    assert_eq!(res_aws.status, "matched");
    let amt_aws = &res_aws.candidates[res_aws.adopt_amount_idx.unwrap()];
    assert_eq!(amt_aws.value["amount_text"], "15.00");

    // 4. Pipe-joined multi-column tables emitted by `pdf_parse.rs` (e-fapiao + SaaS)
    let pipe_fapiao = vec![(
        1usize,
        vec![
            "电子发票（普通发票）".to_string(),
            "销售方名称：星澜算力科技有限公司".to_string(),
            "项目名称 | 数量 | 单价 | 金额".to_string(),
            "*信息技术服务*星澜云年卡 | 1 | 92.45 | 92.45".to_string(),
            "价税合计（小写）¥98.00".to_string(),
        ],
    )];
    let res_pf = extract_real_pdf_from_pages(pipe_fapiao);
    assert_eq!(res_pf.status, "matched");
    assert_eq!(
        res_pf.hints.plan_name.as_deref(),
        Some("*信息技术服务*星澜云年卡")
    );

    let pipe_saas = vec![(
        1usize,
        vec![
            "Receipt".to_string(),
            "From: Kestrel Cloud".to_string(),
            "Description | Qty | Unit price | Amount".to_string(),
            "Compute Pro Plan | 1 | $20.00 | $20.00".to_string(),
            "Amount paid: $20.00".to_string(),
        ],
    )];
    let res_ps = extract_real_pdf_from_pages(pipe_saas);
    assert_eq!(res_ps.status, "matched");
    assert_eq!(res_ps.hints.plan_name.as_deref(), Some("Compute Pro Plan"));

    // 5. Unlabeled top-left sender block before `Bill to` on unseen Stripe-style PDF (#33)
    let unlabeled_sender = vec![(
        1usize,
        vec![
            "Payment Receipt".to_string(),
            "Receipt number: 2841-9912".to_string(),
            "Date paid: October 5, 2026".to_string(),
            "Driftwood Audio Labs".to_string(),
            "Portland, OR 97205".to_string(),
            "United States".to_string(),
            "Bill to".to_string(),
            "producer@driftwood-user.example".to_string(),
            "$24.00 paid on October 5, 2026".to_string(),
        ],
    )];
    let res_us = extract_real_pdf_from_pages(unlabeled_sender);
    assert_eq!(res_us.status, "matched");
    assert_eq!(res_us.hints.vendor.as_deref(), Some("Driftwood Audio Labs"));
    assert_eq!(
        res_us.hints.account_label.as_deref(),
        Some("producer@driftwood-user.example")
    );

    // 6. Chinese `<title>` receipt signal + mixed-case `Apple 账户` account label (#33)
    let apple_zh_title = r#"<html>
<head><title>来自 Apple 的收据</title></head>
<body>
  <p>Apple 账户：lin.studio@icloud.com</p>
  <p>日期：2026年10月24日</p>
  <table>
    <tr><td>iCloud+ 2TB 存储空间（每月）</td><td>¥68.00</td></tr>
    <tr><td>合计</td><td>¥68.00</td></tr>
  </table>
</body>
</html>"#;
    let res_az = extract_real_html(apple_zh_title);
    assert_eq!(res_az.status, "matched");
    let amt_az = &res_az.candidates[res_az.adopt_amount_idx.unwrap()];
    assert_eq!(amt_az.value["currency"], "CNY");
    assert_eq!(amt_az.value["amount_text"], "68.00");
    assert_eq!(
        res_az.hints.account_label.as_deref(),
        Some("lin.studio@icloud.com")
    );
}

#[test]
fn extracts_eml_mhtml_gmail_ctrls_qq_iframe_shell_and_plain_text() {
    // 1. RFC 5322 .eml with RFC 2047 headers & quoted-printable soft break inside price
    let eml = concat!(
        "From: =?UTF-8?B?S2VzdHJlbCBDbG91ZA==?= <billing@kestrelcloud.dev>\r\n",
        "To: Alice <alice@example.com>\r\n",
        "Subject: =?UTF-8?B?WW91ciByZWNlaXB0IGZyb20gS2VzdHJlbCBDbG91ZA==?=\r\n",
        "Date: Mon, 05 Oct 2026 10:00:00 +0800\r\n",
        "MIME-Version: 1.0\r\n",
        "Content-Type: multipart/alternative; boundary=\"b1\"\r\n",
        "\r\n",
        "--b1\r\n",
        "Content-Type: text/html; charset=utf-8\r\n",
        "Content-Transfer-Encoding: quoted-printable\r\n",
        "\r\n",
        "<html><body><table><tr><th>Plan</th><td>Starter Monthly</td></tr>",
        "<tr><th>Amount paid</th><td>$19.=\r\n99/mo</td></tr></table></body></html>\r\n",
        "--b1--\r\n"
    );
    let res_eml = extract_real_email_bytes(eml.as_bytes());
    assert_eq!(res_eml.status, "matched");
    let amt_eml = &res_eml.candidates[res_eml.adopt_amount_idx.unwrap()];
    assert_eq!(amt_eml.value["currency"], "USD");
    assert_eq!(amt_eml.value["amount_text"], "19.99");
    assert_eq!(res_eml.hints.vendor.as_deref(), Some("Kestrel Cloud"));
    assert_eq!(
        res_eml.hints.account_label.as_deref(),
        Some("alice@example.com")
    );
    assert_eq!(res_eml.hints.bill_date.as_deref(), Some("2026-10-05"));
    assert_eq!(res_eml.hints.billing_cycle.as_deref(), Some("monthly"));

    // 2. .eml whose body only announces a PDF attachment sets `email_has_pdf_attachment`
    let eml_pdf_only = concat!(
        "From: Billing <billing@example.com>\r\n",
        "Subject: Your monthly invoice is attached\r\n",
        "MIME-Version: 1.0\r\n",
        "Content-Type: multipart/mixed; boundary=\"m1\"\r\n",
        "\r\n",
        "--m1\r\n",
        "Content-Type: text/plain; charset=utf-8\r\n\r\n",
        "Please find your PDF invoice attached.\r\n",
        "--m1\r\n",
        "Content-Type: application/pdf; name=\"inv.pdf\"\r\n",
        "Content-Transfer-Encoding: base64\r\n\r\n",
        "JVBERi0xLjQ=\r\n",
        "--m1--\r\n"
    );
    let res_pdf_only = extract_real_email_bytes(eml_pdf_only.as_bytes());
    assert_eq!(res_pdf_only.status, "no_match");
    assert_eq!(res_pdf_only.reason, Some("email_has_pdf_attachment"));

    // 3. .eml image-only HTML part falls back cleanly to text/plain alternative
    let eml_plain_fallback = concat!(
        "From: Horizon Labs <receipts@horizonlabs.dev>\r\n",
        "Subject: Receipt from Horizon Labs\r\n",
        "Date: Tue, 06 Oct 2026 08:00:00 +0000\r\n",
        "MIME-Version: 1.0\r\n",
        "Content-Type: multipart/alternative; boundary=\"alt1\"\r\n",
        "\r\n",
        "--alt1\r\n",
        "Content-Type: text/plain; charset=utf-8\r\n\r\n",
        "Horizon Labs Receipt\r\nAmount paid: $14.00\r\n",
        "--alt1\r\n",
        "Content-Type: text/html; charset=utf-8\r\n\r\n",
        "<html><body><img src=\"cid:receipt_img\"><p>View in browser</p></body></html>\r\n",
        "--alt1--\r\n"
    );
    let res_fb = extract_real_email_bytes(eml_plain_fallback.as_bytes());
    assert_eq!(res_fb.status, "matched");
    let amt_fb = &res_fb.candidates[res_fb.adopt_amount_idx.unwrap()];
    assert_eq!(amt_fb.value["amount_text"], "14.00");

    // 4. .mhtml QQ Mail shell + embedded iframe receipt part
    let mhtml = concat!(
        "From: <Saved by Blink>\r\n",
        "Subject: QQ Mail Receipt\r\n",
        "MIME-Version: 1.0\r\n",
        "Content-Type: multipart/related; type=\"text/html\"; boundary=\"mht-b\"\r\n",
        "\r\n",
        "--mht-b\r\n",
        "Content-Type: text/html; charset=utf-8\r\n",
        "Content-Location: https://mail.qq.com/cgi-bin/frame_html\r\n\r\n",
        "<html><body><nav>收件箱 群邮件</nav><iframe src=\"cid:mailbody\"></iframe></body></html>\r\n",
        "--mht-b\r\n",
        "Content-Type: text/html; charset=utf-8\r\n",
        "Content-Location: cid:mailbody\r\n\r\n",
        "<html><body><h2>收据</h2><p>收款方：星海云服务</p><p>付款日期：2026-10-12</p><p>实付金额：¥49.00/月</p></body></html>\r\n",
        "--mht-b--\r\n"
    );
    let res_mht = extract_real_email_bytes(mhtml.as_bytes());
    assert_eq!(res_mht.status, "matched");
    let amt_mht = &res_mht.candidates[res_mht.adopt_amount_idx.unwrap()];
    assert_eq!(amt_mht.value["currency"], "CNY");
    assert_eq!(amt_mht.value["amount_text"], "49.00");
    assert_eq!(res_mht.hints.vendor.as_deref(), Some("星海云服务"));
    assert_eq!(res_mht.hints.bill_date.as_deref(), Some("2026-10-12"));

    // 5. Gmail Ctrl+S with `<script>` containing `<`, `<nav>` sidebar chrome, and `.a3s` body
    let gmail_html = r#"<!doctype html>
<html>
<head>
  <title>Receipt from Aurora Note - alice@gmail.com - Gmail</title>
  <script>for (var i = 0; i < 10; i++) { if (i < 5) console.log("$999.00"); }</script>
</head>
<body>
  <nav>Inbox (24) · Starred · Sent · Amount paid: $888.00</nav>
  <div class="a3s">
    <h2>Receipt from Aurora Note</h2>
    <p>Date paid: Oct 12, 2026</p>
    <p>Plan: Aurora Pro (Monthly)</p>
    <p>Amount paid: $12.00</p>
  </div>
</body>
</html>"#;
    let res_gm = extract_real_html(gmail_html);
    assert_eq!(res_gm.status, "matched");
    let amt_gm = &res_gm.candidates[res_gm.adopt_amount_idx.unwrap()];
    assert_eq!(amt_gm.value["amount_text"], "12.00");
    assert_eq!(res_gm.hints.vendor.as_deref(), Some("Aurora Note"));
    assert_eq!(res_gm.hints.bill_date.as_deref(), Some("2026-10-12"));

    // 6. QQ Mail Ctrl+S iframe-only shell reports `webmail_shell_iframe_only`
    let qq_shell = r#"<html><body><nav>QQ邮箱 收件箱</nav><iframe id="mainFrame" src="https://mail.qq.com/cgi-bin/readmail?mailid=ZL123"></iframe></body></html>"#;
    let res_qq = extract_real_html(qq_shell);
    assert_eq!(res_qq.status, "no_match");
    assert_eq!(res_qq.reason, Some("webmail_shell_iframe_only"));
    assert!(res_qq.adopt_amount_idx.is_none());

    // 7. Plain-text `.txt` receipt (UTF-8 and GB18030)
    let txt_zh = "电子收据\n商家名称：极光文档\n付款日期：2026-10-21\n实付金额：¥36.00/月\n";
    let (gbk_txt, _, _) = encoding_rs::GB18030.encode(txt_zh);
    let res_txt = extract_real_text_bytes(&gbk_txt);
    assert_eq!(res_txt.status, "matched");
    let amt_txt = &res_txt.candidates[res_txt.adopt_amount_idx.unwrap()];
    assert_eq!(amt_txt.value["currency"], "CNY");
    assert_eq!(amt_txt.value["amount_text"], "36.00");
    assert_eq!(res_txt.hints.vendor.as_deref(), Some("极光文档"));
    assert_eq!(res_txt.hints.bill_date.as_deref(), Some("2026-10-21"));
}

#[test]
fn enforces_epistemic_honesty_on_unpaid_upcoming_failed_refund_masked_and_promo() {
    // 1. Unpaid invoice with `Amount paid: $0.00` + non-zero `Amount due: $20.00`
    let unpaid = r#"<html><body>
            <h2>Invoice #INV-99</h2>
            <p>Amount due: $20.00</p>
            <p>Amount paid: $0.00</p>
        </body></html>"#;
    assert!(extract_real_html(unpaid).adopt_amount_idx.is_none());

    // 2. Upcoming renewal reminder with future-tense receipt note
    let upcoming = r#"<html><body>
            <p>Your Kestrel Cloud subscription will renew on Nov 15, 2026 for $19.99.</p>
            <p>Total: $19.99</p>
            <p>You will receive a receipt after payment.</p>
        </body></html>"#;
    assert!(extract_real_html(upcoming).adopt_amount_idx.is_none());

    // 3. Failed payment (EN & ZH)
    let failed_en = r#"<html><body>
            <h2>Receipt notice</h2>
            <p>Your subscription could not be renewed because your card was declined.</p>
            <p>Amount due: $19.99</p>
            <p>Total: $19.99</p>
        </body></html>"#;
    assert!(extract_real_html(failed_en).adopt_amount_idx.is_none());
    let failed_zh = r#"<html><body>
            <p>扣款失败，您的会员续费未成功。</p>
            <p>总计：¥68.00</p>
        </body></html>"#;
    assert!(extract_real_html(failed_zh).adopt_amount_idx.is_none());

    // 4. Refund (EN & ZH)
    let refund_en = r#"<html><body>
            <p>Your order has been refunded to your Visa card.</p>
            <p>Total: $20.00</p>
        </body></html>"#;
    assert!(extract_real_html(refund_en).adopt_amount_idx.is_none());
    let refund_zh = r#"<html><body>
            <p>您的订单已原路退回。</p>
            <p>实付金额：¥98.00</p>
        </body></html>"#;
    assert!(extract_real_html(refund_zh).adopt_amount_idx.is_none());

    // 5. Masked email must NOT be adopted as account_label
    let masked = r#"<html><body>
            <h2>收据</h2>
            <p>您的账号：a***@gmail.com</p>
            <p>实付金额：¥28.00</p>
        </body></html>"#;
    let res_masked = extract_real_html(masked);
    assert_eq!(res_masked.status, "matched");
    assert!(res_masked.hints.account_label.is_none());

    // 6. Promo & warranty traps must NOT override monthly cycle
    let promo_cycle = r#"<html><body>
            <h2>Receipt from PulseBox</h2>
            <p>Plan: PulseBox Basic ($9.00/mo)</p>
            <p>Amount paid: $9.00</p>
            <p>Switch to annual billing and save 20%.</p>
            <p>Includes a one-year warranty on hardware adapters.</p>
        </body></html>"#;
    let res_pc = extract_real_html(promo_cycle);
    assert_eq!(res_pc.status, "matched");
    assert_eq!(res_pc.hints.billing_cycle.as_deref(), Some("monthly"));

    // 7. Ambiguous slash dates remain None; unambiguous DD/MM/YYYY and MM/DD/YYYY parse cleanly
    assert_eq!(parse_date_token("10/01/2026"), None);
    assert_eq!(parse_date_token("25/10/2026"), Some("2026-10-25".into()));
    assert_eq!(parse_date_token("10/25/2026"), Some("2026-10-25".into()));
    assert_eq!(
        parse_date_token("Thu, 15 Oct 2026 10:23:14 GMT"),
        Some("2026-10-15".into())
    );
}

#[test]
fn extracts_apple_subscription_confirmed_try_promo_and_google_play_zh_jpy_promo() {
    // 1. Apple "Your Subscription is Confirmed" (Thunderbird HTML export, Turkish Lira, 3-month promo)
    let apple_confirmed_html = r#"<!DOCTYPE html>
<html>
<head><title>Your Subscription is Confirmed</title></head>
<body>
<table class="moz-header-part1 moz-main-header"><tr><td><b>Subject: </b>Your Subscription is Confirmed</td></tr><tr><td><b>From: </b>Apple &lt;no_reply@email.apple.com&gt;</td></tr><tr><td><b>Date: </b>11/25/2026, 2:38 PM</td></tr></table>
<table class="moz-header-part2 moz-main-header"><tr><td><b>To: </b>user@example.com</td></tr></table><br>
<div class="aapl-desktop-div">
<table class="aapl-desktop-tbl">
  <tr>
    <td><img alt="Apple" src="cid:logo"></td>
    <td>Subscription Confirmed</td>
  </tr>
  <tr>
    <td colspan="2">
      <table id="content-tbl">
        <tr><td>
          <table class="content-lockup"><tr>
            <td><img alt="Google AI Pro (5 TB)" src="cid:art"></td>
            <td><table>
              <tr><td><span>Google One</span></td></tr>
              <tr><td><span>Google AI Pro (5 TB) (1&nbsp;month)</span></td></tr>
              <tr><td><span>₺2,049.99/month</span></td></tr>
            </table></td>
          </tr></table>
        </td></tr>
        <tr><td>Dear Alex,</td></tr>
        <tr><td>This email confirms your subscription purchase:</td></tr>
        <tr><td>
          <table>
            <tr><td><b>App</b></td><td width="10"></td><td>Google One</td></tr>
            <tr><td><b>Subscription</b></td><td width="10"></td><td>Google AI Pro (5 TB)</td></tr>
            <tr><td><b>Content Provider</b></td><td width="10"></td><td>Google LLC</td></tr>
            <tr><td><b>Date of Purchase
</b></td><td width="10"></td><td>25 November 2026</td></tr>
            <tr><td><b>Renewal Price</b></td><td width="10"></td><td>₺2,049.99/month</td></tr>
            <tr><td><b>Details</b></td><td width="10"></td><td>
              <table>
                <tr><td>Google AI Pro (5 TB)</td></tr>
                <tr><td>₺2,049.99/month</td></tr>
                <tr><td>You will be charged ₺699.99/month for 3&nbsp;months, then ₺2,049.99/month.</td></tr>
              </table>
            </td></tr>
          </table>
        </td></tr>
        <tr><td>Your subscription continues for ₺2,049.99/month starting 25 February 2027 until cancelled. You can cancel at any time.</td></tr>
        <tr><td>Sincerely,<br>Apple</td></tr>
      </table>
    </td>
  </tr>
  <tr><td colspan="2">Copyright © 2026 Apple Distribution International Ltd.</td></tr>
</table>
</div>
</body></html>"#;
    let res_apple = extract_real_html(apple_confirmed_html);

    // 2. Chinese Google Play order receipt billed in JPY (`￥` + `GMT+9` + 3-month promo)
    let gplay_zh_jpy_html = r#"<!DOCTYPE html>
<html>
<head><title>您的Google Play订单收据(2026年10月1日)</title></head>
<body>
<table class="moz-header-part1 moz-main-header"><tr><td><b>Subject: </b>您的Google Play订单收据(2026年10月1日)</td></tr><tr><td><b>From: </b>Google Play &lt;googleplay-noreply@google.com&gt;</td></tr><tr><td><b>Date: </b>10/1/2026, 5:26 PM</td></tr></table>
<table class="moz-header-part2 moz-main-header"><tr><td><b>To: </b>buyer@example.com</td></tr></table><br>
<div style="color: #333333;">
<div>非常感谢！</div>
<div>
您在 Google Play 上向Google Digital Inc.购买了订阅。如果您未取消订阅，我们会<b>自动向您收取 3 个月的费用，价格为 ￥18,200/月，之后自 2027年1月1日起，价格为 ￥36,400/月</b>。您可以随时取消订阅。
</div>
<div>
<b>
订单号： </b> SOP.3312-4456-7789-12345<br>
<b>
订购时间： </b> 2026年10月1日 GMT+9 18:26:30
<br><b>
您的账号：</b> buyer@example.com
</div>
<table role="presentation"><tbody><tr><td>商品 </td><td>价格 </td></tr></tbody></table>
<table role="presentation">
<tr>
<tr>
<td><span><span dir="ltr">Google AI Ultra (30 TB) (Google One)</span>（开发者：Google LLC）</span></td>
<td><span itemprop="price"><span>￥18,200/月</span></span></td>
</tr>
<tr><td>自动续订的订阅 </td><td></td></tr>
</tr>
</table>
<table role="presentation">
<tr><td colspan="2"><span dir="left">总计</span>: <span>
￥18,200/月 </span></td></tr>
<tr><td colspan="2">（内含 ￥1,655 的增值税）</td></tr>
</table>
<table role="presentation">
<tr><td>付款方式： </td><td><table role="presentation"><tbody><tr><td>Mastercard-4321</td></tr></tbody></table></td></tr>
</table>
<div>© 2026 Google | 保留所有权利。</div>
</div>
</body></html>"#;
    let res_gplay = extract_real_html(gplay_zh_jpy_html);

    assert_eq!(res_apple.status, "matched", "apple failed: {res_apple:?}");
    let a_amt = &res_apple.candidates[res_apple.adopt_amount_idx.unwrap()];
    assert_eq!(a_amt.value["currency"], "TRY");
    assert_eq!(a_amt.value["amount_text"], "699.99");
    assert_eq!(res_apple.hints.vendor.as_deref(), Some("Google One"));
    assert_eq!(
        res_apple.hints.plan_name.as_deref(),
        Some("Google AI Pro (5 TB)")
    );
    assert_eq!(res_apple.hints.bill_date.as_deref(), Some("2026-11-25"));
    assert_eq!(res_apple.hints.billing_cycle.as_deref(), Some("monthly"));
    assert_eq!(
        res_apple.hints.account_label.as_deref(),
        Some("user@example.com")
    );
    assert_eq!(
        res_apple.hints.promo_schedule,
        Some(ExtractedPromoSchedule {
            intro_kind: "promo".into(),
            intro_currency: "TRY".into(),
            intro_amount_text: "699.99".into(),
            intro_cycles: Some(3),
            regular_currency: "TRY".into(),
            regular_amount_text: "2049.99".into(),
            step_up_date: Some("2027-02-25".into()),
        })
    );

    assert_eq!(res_gplay.status, "matched", "gplay failed: {res_gplay:?}");
    let g_amt = &res_gplay.candidates[res_gplay.adopt_amount_idx.unwrap()];
    assert_eq!(g_amt.value["currency"], "JPY");
    assert_eq!(g_amt.value["amount_text"], "18200.00");
    assert_eq!(res_gplay.hints.bill_date.as_deref(), Some("2026-10-01"));
    assert_eq!(res_gplay.hints.billing_cycle.as_deref(), Some("monthly"));
    assert_eq!(
        res_gplay.hints.account_label.as_deref(),
        Some("buyer@example.com")
    );
    assert!(
        res_gplay
            .hints
            .plan_name
            .as_deref()
            .unwrap_or("")
            .contains("Google AI Ultra (30 TB)"),
        "gplay plan_name={:?}",
        res_gplay.hints.plan_name
    );
    assert_eq!(res_gplay.hints.vendor.as_deref(), Some("Google One"));
    assert_eq!(
        res_gplay.hints.promo_schedule,
        Some(ExtractedPromoSchedule {
            intro_kind: "promo".into(),
            intro_currency: "JPY".into(),
            intro_amount_text: "18200.00".into(),
            intro_cycles: Some(3),
            regular_currency: "JPY".into(),
            regular_amount_text: "36400.00".into(),
            step_up_date: Some("2027-01-01".into()),
        })
    );

    // 3. Apple "Subscription Confirmed" WITHOUT promo -> falls back cleanly to Renewal Price, NO promo schedule
    let apple_regular_html = r#"<html><head><title>Your Subscription is Confirmed</title></head><body>
            <p>This email confirms your subscription purchase:</p>
            <table>
              <tr><td><b>App</b></td><td width="10"></td><td>Notion</td></tr>
              <tr><td><b>Subscription</b></td><td width="10"></td><td>Plus Plan</td></tr>
              <tr><td><b>Date of Purchase</b></td><td width="10"></td><td>10 October 2026</td></tr>
              <tr><td><b>Renewal Price</b></td><td width="10"></td><td>₺349.99/month</td></tr>
            </table>
        </body></html>"#;
    let res_reg = extract_real_html(apple_regular_html);
    assert_eq!(res_reg.status, "matched");
    let reg_amt = &res_reg.candidates[res_reg.adopt_amount_idx.unwrap()];
    assert_eq!(reg_amt.value["currency"], "TRY");
    assert_eq!(reg_amt.value["amount_text"], "349.99");
    assert_eq!(res_reg.hints.vendor.as_deref(), Some("Notion"));
    assert_eq!(res_reg.hints.promo_schedule, None);

    // 4. Apple "Subscription Confirmed" with FREE TRIAL must NOT adopt future Renewal Price as paid
    let apple_trial_html = r#"<html><head><title>Your Subscription is Confirmed</title></head><body>
            <p>This email confirms your subscription purchase:</p>
            <p>Enjoy a 7-day free trial. You won't be charged until 17 October 2026.</p>
            <table>
              <tr><td><b>Renewal Price</b></td><td width="10"></td><td>₺349.99/month</td></tr>
            </table>
        </body></html>"#;
    let res_trial = extract_real_html(apple_trial_html);
    assert!(
        res_trial.adopt_amount_idx.is_none(),
        "free trial must not adopt future renewal price: {res_trial:?}"
    );
    assert_eq!(res_trial.hints.promo_schedule, None);

    // 5. General Chinese promo without explicit date (`前 3 个月 ¥15/月，之后 ¥45/月`)
    let zh_promo_html = r#"<html><body>
            <h2>扣款成功通知</h2>
            <p>商户名称：云盘会员</p>
            <p>套餐：超级会员连续包月</p>
            <p>支付时间：2026-08-10</p>
            <p>实付金额：¥15.00</p>
            <p>活动说明：前 3 个月 ¥15.00/月，之后恢复 ¥45.00/月 自动续费。</p>
        </body></html>"#;
    let res_zh_promo = extract_real_html(zh_promo_html);
    assert_eq!(res_zh_promo.status, "matched");
    assert_eq!(
        res_zh_promo.hints.promo_schedule,
        Some(ExtractedPromoSchedule {
            intro_kind: "promo".into(),
            intro_currency: "CNY".into(),
            intro_amount_text: "15.00".into(),
            intro_cycles: Some(3),
            regular_currency: "CNY".into(),
            regular_amount_text: "45.00".into(),
            step_up_date: None,
        })
    );
}
