use serde_json::{json, Map, Value};

pub const REAL_RULES_VERSION: &str = "real-bilingual-2";
pub const REAL_HTML_RULES_VERSION: &str = "real-html-bilingual-3";
pub const REAL_OCR_RULES_VERSION: &str = "real-ocr-bilingual-1";
#[allow(dead_code)]
pub const REAL_CSV_RULES_VERSION: &str = "real-csv-bilingual-1";
pub const MAX_REAL_HTML_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_CSV_BYTES: u64 = 8 * 1024 * 1024;
#[allow(dead_code)]
pub const MAX_CSV_CANDIDATES: usize = 500;
pub(super) const MAX_REAL_CANDIDATES: usize = 64;

pub const SUPPORTED_CURRENCIES: &[&str] = &[
    "USD", "CNY", "EUR", "GBP", "JPY", "HKD", "CAD", "AUD", "SGD", "TWD", "KRW", "CHF", "TRY",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractedPromoSchedule {
    pub intro_kind: String, // "promo" | "trial"
    pub intro_currency: String,
    pub intro_amount_text: String,
    pub intro_cycles: Option<u32>,
    pub regular_currency: String,
    pub regular_amount_text: String,
    pub step_up_date: Option<String>,
}

impl ExtractedPromoSchedule {
    pub fn to_json(&self) -> Value {
        json!({
            "intro_kind": self.intro_kind,
            "intro_currency": self.intro_currency,
            "intro_amount_text": self.intro_amount_text,
            "intro_cycles": self.intro_cycles,
            "regular_currency": self.regular_currency,
            "regular_amount_text": self.regular_amount_text,
            "step_up_date": self.step_up_date,
        })
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        let obj = v.as_object()?;
        let intro_kind = obj.get("intro_kind")?.as_str()?.to_string();
        if !matches!(intro_kind.as_str(), "promo" | "trial") {
            return None;
        }
        let intro_currency = obj.get("intro_currency")?.as_str()?.to_string();
        let intro_amount_text = obj.get("intro_amount_text")?.as_str()?.to_string();
        let intro_cycles = obj
            .get("intro_cycles")
            .and_then(|c| c.as_u64())
            .and_then(|n| u32::try_from(n).ok());
        let regular_currency = obj.get("regular_currency")?.as_str()?.to_string();
        let regular_amount_text = obj.get("regular_amount_text")?.as_str()?.to_string();
        let step_up_date = obj
            .get("step_up_date")
            .and_then(|d| d.as_str())
            .map(str::to_string);
        if intro_cycles.is_none() && step_up_date.is_none() {
            return None;
        }
        Some(Self {
            intro_kind,
            intro_currency,
            intro_amount_text,
            intro_cycles,
            regular_currency,
            regular_amount_text,
            step_up_date,
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct ExtractedHints {
    pub vendor: Option<String>,
    pub plan_name: Option<String>,
    pub account_label: Option<String>,
    pub billing_cycle: Option<String>,
    pub category: Option<String>,
    pub bill_date: Option<String>,
    pub promo_schedule: Option<ExtractedPromoSchedule>,
}

impl ExtractedHints {
    pub fn is_empty(&self) -> bool {
        self.vendor.is_none()
            && self.plan_name.is_none()
            && self.account_label.is_none()
            && self.billing_cycle.is_none()
            && self.category.is_none()
            && self.bill_date.is_none()
    }
}

#[derive(Clone, Debug)]
pub struct RealCandidate {
    pub kind: String,
    pub usable: bool,
    pub excerpt: String,
    pub value: Map<String, Value>,
    pub locator: Value,
}

#[derive(Clone, Debug)]
pub struct RealBillExtraction {
    pub status: &'static str, // "matched" | "no_match" | "conflict" | "unsupported"
    pub reason: Option<&'static str>,
    pub page_count: usize,
    pub candidates: Vec<RealCandidate>,
    pub adopt_amount_idx: Option<usize>,
    pub adopt_period_idx: Option<usize>,
    pub hints: ExtractedHints,
}

#[derive(Clone, Debug)]
pub struct RealLine {
    pub text: String,
    pub locator: Value,
}

#[derive(Default)]
pub(super) struct DocContext<'a> {
    pub(super) title: Option<String>,
    pub(super) headings: Vec<String>,
    pub(super) header_img_alts: Vec<String>,
    pub(super) tables: Vec<crate::html_dom::HtmlTable>,
    pub(super) line_sections: Vec<crate::html_dom::LineSection>,
    pub(super) email_headers: Option<&'a crate::mime::EmailHeaders>,
    pub(super) webmail_shell_iframe_only: bool,
}
