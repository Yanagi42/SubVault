use super::dates::parse_date_token;
use super::money::find_money_in_str;
use super::plan_table::is_non_item_row_label;
use super::text::{
    clean_hint_value, strip_label_ascii, strip_label_ascii_kv, strip_label_zh_delimited,
};
use super::types::RealLine;

fn is_customer_block_stop_line(line: &str) -> bool {
    let trimmed = line.trim().trim_end_matches([':', '：']).trim();
    let low = trimmed.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "invoice"
            | "receipt"
            | "summary"
            | "item"
            | "items"
            | "description"
            | "date"
            | "date paid"
            | "order date"
            | "total"
            | "subtotal"
            | "amount"
            | "amount paid"
            | "payment method"
            | "from"
            | "seller"
            | "merchant"
    ) || matches!(
        trimmed,
        "总计" | "合计" | "小计" | "项目" | "商品" | "金额" | "付款方式" | "销售方" | "销方"
    )
}

pub(super) fn match_email_at(
    lines: &[RealLine],
    idx: usize,
    sender_domain: Option<&str>,
) -> Option<(String, usize)> {
    const EN: &[&str] = &[
        "account email",
        "buyer email",
        "customer email",
        "subscriber email",
        "member email",
        "billed to",
        "bill to",
        "customer",
        "your account",
        "google account",
        "apple account",
        "apple id",
        "user account",
        "account",
        "email",
    ];
    const ZH: &[&str] = &[
        "账号邮箱",
        "绑定邮箱",
        "您的账号",
        "你的账号",
        "您的账户",
        "你的账户",
        "google 账号",
        "google账号",
        "apple 账户",
        "apple账户",
        "apple 账号",
        "apple账号",
        "购买账号",
        "登录账号",
        "订阅账号",
        "付款账号",
        "用户账号",
        "账户信息",
        "用户信息",
        "邮箱",
        "账号",
        "账户",
    ];
    let text = lines[idx].text.trim();
    let mut matched_rest: Option<&str> = None;
    let mut allow_multiline_block = false;

    for &label in EN {
        if let Some(rest) = strip_label_ascii(text, label) {
            matched_rest = Some(rest);
            allow_multiline_block = matches!(
                label,
                "bill to"
                    | "billed to"
                    | "customer"
                    | "your account"
                    | "apple id"
                    | "apple account"
            );
            break;
        }
    }
    if matched_rest.is_none() {
        for &label in ZH {
            let stripped = if label.is_ascii() {
                strip_label_ascii(text, label)
            } else {
                strip_label_zh_delimited(text, label)
            };
            if let Some(rest) = stripped {
                matched_rest = Some(rest);
                allow_multiline_block = matches!(
                    label,
                    "账户信息" | "用户信息" | "apple 账户" | "apple账户" | "您的账号" | "你的账号"
                );
                break;
            }
        }
    }

    let rest = matched_rest?;
    if let Some(email) = first_email_token(rest) {
        if !is_non_customer_email(&email, sender_domain) {
            return Some((email, 0));
        }
    }
    let max_lookahead = if allow_multiline_block { 5 } else { 1 };
    if rest.is_empty() || allow_multiline_block {
        for step in 1..=max_lookahead {
            let Some(next_line) = lines.get(idx + step) else {
                break;
            };
            let next = next_line.text.trim();
            if step > 1 && is_customer_block_stop_line(next) {
                break;
            }
            if let Some(email) = first_email_token(next) {
                if !is_non_customer_email(&email, sender_domain) {
                    return Some((email, step));
                }
            }
        }
    }
    None
}

pub(super) fn is_free_webmail_domain(domain: &str) -> bool {
    matches!(
        domain,
        "gmail.com"
            | "googlemail.com"
            | "outlook.com"
            | "hotmail.com"
            | "live.com"
            | "icloud.com"
            | "me.com"
            | "mac.com"
            | "qq.com"
            | "foxmail.com"
            | "163.com"
            | "126.com"
            | "yeah.net"
            | "sina.com"
            | "sohu.com"
            | "yahoo.com"
            | "proton.me"
            | "protonmail.com"
            | "fastmail.com"
            | "example.com"
            | "example.org"
            | "example.net"
    )
}

pub(super) fn is_non_customer_email(email: &str, sender_domain: Option<&str>) -> bool {
    let low = email.to_ascii_lowercase();
    let Some((local, domain)) = low.split_once('@') else {
        return false;
    };
    let local_norm: String = local
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if local_norm.contains("noreply")
        || local_norm.contains("donotreply")
        || local_norm.contains("noemail")
        || local_norm.contains("postmaster")
        || local_norm.contains("mailerdaemon")
    {
        return true;
    }
    // Check base local part before `+` tag (`invoice+statements@...`)
    let base_local = local.split('+').next().unwrap_or(local);
    let base_norm: String = base_local
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if matches!(
        base_norm.as_str(),
        "support"
            | "help"
            | "helpdesk"
            | "billing"
            | "invoice"
            | "invoices"
            | "receipt"
            | "receipts"
            | "payment"
            | "payments"
            | "service"
            | "services"
            | "customer"
            | "customercare"
            | "customerservice"
            | "info"
            | "hello"
            | "contact"
            | "team"
            | "admin"
            | "system"
            | "notice"
            | "notify"
            | "notification"
            | "notifications"
            | "mailer"
            | "mail"
            | "bounce"
            | "accounts"
            | "security"
            | "privacy"
            | "legal"
            | "feedback"
            | "sales"
            | "orders"
            | "order"
            | "store"
            | "auto"
            | "automated"
            | "reply"
            | "confirm"
            | "confirmation"
            | "subscriptions"
            | "newsletter"
            | "marketing"
            | "ar"
    ) {
        return true;
    }
    if let Some(sdom) = sender_domain {
        if !is_free_webmail_domain(sdom) && domain_matches_root(domain, sdom) {
            return true;
        }
    }
    false
}

fn domain_matches_root(a: &str, b: &str) -> bool {
    a == b || a.ends_with(&format!(".{b}")) || b.ends_with(&format!(".{a}"))
}

pub(super) fn first_email_token(s: &str) -> Option<String> {
    for tok in s.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '，' | '；')) {
        let cleaned = tok.trim_matches(|c: char| {
            matches!(
                c,
                '<' | '>' | '(' | ')' | '[' | ']' | '"' | '\'' | '.' | ':' | '：' | '。'
            )
        });
        if let Some((local, domain)) = cleaned.split_once('@') {
            if !local.is_empty()
                && !domain.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !cleaned.contains("..")
            {
                return Some(cleaned.to_string());
            }
        }
    }
    None
}

pub(super) fn extract_sender_domain(from_header: Option<&str>) -> Option<String> {
    let email = first_email_token(from_header?)?;
    let (_, domain) = email.split_once('@')?;
    Some(domain.to_ascii_lowercase())
}

pub(super) fn extract_recipient_email_from_sentence(
    line: &str,
    sender_domain: Option<&str>,
) -> Option<String> {
    let low = line.to_ascii_lowercase();
    let is_sent_to = low.contains("this email was sent to ")
        || low.contains("email was sent to ")
        || low.contains("receipt sent to ")
        || low.contains("sent to ")
        || low.contains("subscribed with ")
        || line.contains("此邮件发送至")
        || line.contains("已发送至")
        || line.contains("邮件发送至");
    if !is_sent_to {
        return None;
    }
    let email = first_email_token(line)?;
    if !email.contains('*') && !is_non_customer_email(&email, sender_domain) {
        Some(email)
    } else {
        None
    }
}

pub(super) fn match_account_label_at(
    lines: &[RealLine],
    idx: usize,
    sender_domain: Option<&str>,
) -> Option<String> {
    const EN: &[&str] = &[
        "account id",
        "account name",
        "account label",
        "your account",
        "google account",
        "apple account",
        "apple id",
        "billing account",
        "username",
        "account",
        "workspace",
        "organization",
        "team",
    ];
    const ZH: &[&str] = &[
        "账号名称",
        "账户名称",
        "您的账号",
        "你的账号",
        "您的账户",
        "你的账户",
        "google 账号",
        "google账号",
        "apple 账户",
        "apple账户",
        "apple 账号",
        "apple账号",
        "腾讯云账号",
        "阿里云账号",
        "华为云账号",
        "购买账号",
        "登录账号",
        "订阅账号",
        "会员名",
        "用户名",
        "登录名",
        "uin",
        "uid",
        "账号",
        "账户",
    ];
    let text = lines[idx].text.trim();
    let next_line = lines.get(idx + 1).map(|l| l.text.trim());
    for &lbl in EN {
        if let Some(rest) = strip_label_ascii(text, lbl) {
            let low = rest.to_ascii_lowercase();
            if low.starts_with("email")
                || low.starts_with("balance")
                || low.starts_with("summary")
                || low.starts_with("status")
                || low.starts_with("information")
                || low.starts_with("info")
            {
                continue;
            }
            let candidate = if rest.is_empty() {
                next_line.unwrap_or("")
            } else {
                rest
            };
            let v = clean_hint_value(candidate);
            if is_valid_account_label(&v, sender_domain) {
                return Some(v);
            }
        }
    }
    for &lbl in ZH {
        let stripped = if lbl.is_ascii() {
            strip_label_ascii_kv(text, lbl)
        } else {
            strip_label_zh_delimited(text, lbl)
        };
        if let Some(rest) = stripped {
            if rest.starts_with("邮箱")
                || rest.starts_with("余额")
                || rest.starts_with("状态")
                || rest.starts_with("信息")
            {
                continue;
            }
            let candidate = if rest.is_empty() {
                next_line.unwrap_or("")
            } else {
                rest
            };
            let v = clean_hint_value(candidate);
            if is_valid_account_label(&v, sender_domain) {
                return Some(v);
            }
        }
    }
    None
}

fn is_valid_account_label(v: &str, sender_domain: Option<&str>) -> bool {
    !v.is_empty()
        && !v.contains('*')
        && !is_non_customer_email(v, sender_domain)
        && find_money_in_str(v).is_none()
        && parse_date_token(v).is_none()
        && !is_non_item_row_label(v)
}
