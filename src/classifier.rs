//! Lightweight deterministic bilingual billing vs. non-bill email/document classifier.
//!
//! Pure Rust, zero external dependencies, <1 ms per item, and biased strictly toward
//! high recall for real receipts: ambiguous items stay `"uncertain"` so real bills are
//! never silently hidden or dropped.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillClassification {
    pub label: &'static str, // "bill_likely" | "uncertain" | "non_bill_likely"
    pub score: i32,
    pub reason: Option<&'static str>,
}

impl BillClassification {
    pub fn is_non_bill_likely(&self) -> bool {
        self.label == "non_bill_likely"
    }
}

/// Classifies an email from IMAP headers (sender, subject, PDF attachment cue).
pub fn classify_mail_headers(
    from: &str,
    subject: &str,
    has_pdf_attachment: bool,
) -> BillClassification {
    let from_low = from.to_ascii_lowercase();
    let subj_low = subject.to_ascii_lowercase();
    let combined_low = format!("{from_low} {subj_low}");
    let combined_raw = format!("{from} {subject}");

    let mut score: i32 = 0;

    // 1. Strong positive billing signals (high recall for real receipts)
    const BILL_STRONG_EN: &[&str] = &[
        "receipt",
        "invoice",
        "billing statement",
        "order receipt",
        "order confirmation",
        "subscription confirmed",
        "your subscription is confirmed",
        "payment confirmation",
        "payment received",
        "payment succeeded",
        "you sent a payment",
        "tax invoice",
        "e-invoice",
        "charged ",
    ];
    const BILL_STRONG_ZH: &[&str] = &[
        "订单收据",
        "收据",
        "电子发票",
        "数电票",
        "增值税发票",
        "发票",
        "付款成功",
        "支付成功",
        "扣款成功",
        "扣费成功",
        "续费成功",
        "已续订",
        "购买成功",
        "消费通知",
        "账单明细",
        "电子账单",
        "月度账单",
        "实付",
    ];
    let has_strong_bill = BILL_STRONG_EN.iter().any(|k| subj_low.contains(k))
        || BILL_STRONG_ZH.iter().any(|k| subject.contains(k));
    if has_strong_bill {
        score += 7;
    }

    if has_pdf_attachment {
        score += 4;
    }

    const BILL_SENDERS: &[&str] = &[
        "billing@",
        "receipt@",
        "receipts@",
        "invoice@",
        "invoices@",
        "payments@",
        "googleplay-noreply@",
        "no_reply@email.apple.com",
        "service@paypal",
        "stripe.com",
        "paddle.com",
        "lemonsqueezy.com",
    ];
    if BILL_SENDERS.iter().any(|s| from_low.contains(s)) {
        score += 3;
    }

    // 2. Strong negative non-bill signals (OTP/security, marketing/newsletter, shipping/social)
    const SECURITY_OTP_EN: &[&str] = &[
        "verification code",
        "security alert",
        "verify your email",
        "confirm your email",
        "reset your password",
        "password reset",
        "new sign-in",
        "new login",
        "one-time passcode",
        "one-time code",
        "two-factor",
        "2fa code",
        "login code",
        "sign-in attempt",
    ];
    const SECURITY_OTP_ZH: &[&str] = &[
        "验证码",
        "安全提醒",
        "安全警报",
        "新设备登录",
        "异地登录",
        "登录提醒",
        "登录通知",
        "重置密码",
        "修改密码",
        "验证您的邮箱",
        "验证邮箱",
        "邮箱验证",
        "账号安全",
    ];
    let is_security_otp = SECURITY_OTP_EN.iter().any(|k| subj_low.contains(k))
        || SECURITY_OTP_ZH.iter().any(|k| subject.contains(k));

    const MARKETING_EN: &[&str] = &[
        "newsletter",
        "weekly digest",
        "daily digest",
        "monthly digest",
        "product update",
        "what's new",
        "flash sale",
        "limited time offer",
        "limited-time offer",
        "save up to",
        "black friday",
        "cyber monday",
        "webinar",
        "join us live",
        "take our survey",
        "share your feedback",
        "special offer",
        "exclusive deal",
        "promo code",
        "don't miss out",
        "last chance",
        "introducing ",
    ];
    const MARKETING_ZH: &[&str] = &[
        "周报",
        "日报",
        "精选推荐",
        "每日精选",
        "每周精选",
        "产品更新",
        "功能上新",
        "新品发布",
        "限时优惠",
        "限时特惠",
        "特惠来袭",
        "大促",
        "双十一",
        "双11",
        "618",
        "邀请函",
        "问卷调查",
        "用户调研",
        "直播预告",
        "活动通知",
        "优惠券",
        "推广",
        "广告",
    ];
    let is_marketing = MARKETING_EN.iter().any(|k| combined_low.contains(k))
        || MARKETING_ZH.iter().any(|k| combined_raw.contains(k))
        || from_low.contains("newsletter@")
        || from_low.contains("marketing@")
        || from_low.contains("promo@")
        || from_low.contains("digest@");

    const SHIPPING_SOCIAL_EN: &[&str] = &[
        "has shipped",
        "out for delivery",
        "tracking number",
        "package delivered",
        "mentioned you",
        "commented on",
        "pull request",
        "new follower",
        "invited you to collaborate",
    ];
    const SHIPPING_SOCIAL_ZH: &[&str] = &[
        "已发货",
        "派送中",
        "已签收",
        "物流通知",
        "包裹",
        "评论了",
        "回复了你",
        "关注了你",
        "提到了你",
    ];
    let is_shipping_social = SHIPPING_SOCIAL_EN.iter().any(|k| subj_low.contains(k))
        || SHIPPING_SOCIAL_ZH.iter().any(|k| subject.contains(k));

    const NOTICE_NOT_PAID_EN: &[&str] = &[
        "upcoming renewal",
        "renewal reminder",
        "payment failed",
        "payment declined",
        "action required",
        "your trial is ending",
        "welcome to ",
    ];
    const NOTICE_NOT_PAID_ZH: &[&str] = &[
        "续费提醒",
        "即将自动续费",
        "扣款失败",
        "支付失败",
        "欢迎加入",
        "欢迎使用",
        "欢迎注册",
    ];
    let is_notice_not_paid = NOTICE_NOT_PAID_EN.iter().any(|k| subj_low.contains(k))
        || NOTICE_NOT_PAID_ZH.iter().any(|k| subject.contains(k));

    let mut reason: Option<&'static str> = None;
    if is_security_otp {
        score -= 9;
        reason = Some("security_or_otp");
    }
    if is_marketing {
        score -= 7;
        reason.get_or_insert("marketing_or_newsletter");
    }
    if is_shipping_social {
        score -= 6;
        reason.get_or_insert("shipping_or_social");
    }
    if is_notice_not_paid && !has_strong_bill {
        score -= 5;
        reason.get_or_insert("notice_not_paid");
    }

    let label = if score <= -4 {
        "non_bill_likely"
    } else if score >= 3 {
        reason = None;
        "bill_likely"
    } else {
        reason = None;
        "uncertain"
    };

    BillClassification {
        label,
        score,
        reason,
    }
}

/// Classifies an already-imported unmatched/pending source in the workspace for triage batch selection.
pub fn classify_pending_source(
    display_name: &str,
    vendor: Option<&str>,
    extraction_reason: Option<&str>,
    has_amount_fact: bool,
    is_csv_statement: bool,
) -> BillClassification {
    if has_amount_fact || is_csv_statement {
        return BillClassification {
            label: "bill_likely",
            score: 10,
            reason: None,
        };
    }

    let mut cls = classify_mail_headers(vendor.unwrap_or(""), display_name, false);

    // Explicit non-paid extraction refusals are also clear non-bill candidates for cleanup
    if let Some(r) = extraction_reason {
        if matches!(
            r,
            "credit_note_total" | "unjudged_order_total" | "webmail_shell_iframe_only"
        ) && cls.label != "bill_likely"
        {
            cls.score = cls.score.min(-5);
            cls.label = "non_bill_likely";
            cls.reason = Some(match r {
                "credit_note_total" => "refund_or_credit_note",
                "unjudged_order_total" => "unpaid_order_notice",
                _ => "webmail_shell_iframe",
            });
        }
    }
    cls
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_receipts_vs_otp_marketing_and_shipping_with_high_bill_recall() {
        let apple = classify_mail_headers(
            "Apple <no_reply@email.apple.com>",
            "Your Subscription is Confirmed",
            false,
        );
        assert_eq!(apple.label, "bill_likely");

        let gplay = classify_mail_headers(
            "Google Play <googleplay-noreply@google.com>",
            "您的Google Play订单收据(2026年10月1日)",
            false,
        );
        assert_eq!(gplay.label, "bill_likely");

        let pdf_inv = classify_mail_headers("support@acme.io", "Monthly summary", true);
        assert_eq!(pdf_inv.label, "bill_likely");

        let otp = classify_mail_headers(
            "no-reply@accounts.google.com",
            "Security alert: 您的验证码是 482910",
            false,
        );
        assert_eq!(otp.label, "non_bill_likely");
        assert_eq!(otp.reason, Some("security_or_otp"));

        let promo = classify_mail_headers(
            "newsletter@shop.example",
            "Black Friday Flash Sale — Save up to 50%",
            false,
        );
        assert_eq!(promo.label, "non_bill_likely");
        assert_eq!(promo.reason, Some("marketing_or_newsletter"));

        let welcome = classify_mail_headers("hello@saas.io", "欢迎注册 Acme Cloud", false);
        assert_eq!(welcome.label, "non_bill_likely");
        assert_eq!(welcome.reason, Some("notice_not_paid"));

        // Real receipt that happens to mention "Black Friday" promo must NOT be misclassified as non-bill!
        let promo_receipt = classify_mail_headers(
            "billing@saas.io",
            "Your Payment Receipt — Black Friday Special Offer",
            true,
        );
        assert_ne!(
            promo_receipt.label, "non_bill_likely",
            "real paid receipt with promo text must never be marked non-bill: {promo_receipt:?}"
        );
    }
}
