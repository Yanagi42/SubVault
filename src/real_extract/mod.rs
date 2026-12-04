//! Real-world bilingual (English & Chinese) static bill/invoice/CSV extraction for Format 6.
//!
//! Strictly deterministic, bounded-memory, zero JavaScript execution, zero network calls,
//! and epistemically honest:
//! - Credit notes / refunds (`红字` / `退款` / `credit note`) and unpaid orders/quotes are never
//!   adopted as paid amounts.
//! - Multiple distinct paid amounts on the same document produce `status = "conflict"` rather
//!   than guessing.
//! - Supports major currencies (`USD`, `CNY`, `EUR`, `GBP`, `JPY`, `HKD`, `CAD`, `AUD`, `SGD`,
//!   `TWD`, `KRW`, `CHF`, `TRY`).
//! - Supports UTF-8 (with/without BOM), UTF-16LE/BE BOM, and GB18030/GBK CSVs (Alipay / WeChat / Bank / Store).

mod account;
mod amounts;
mod csv_legacy;
mod cycle;
mod dates;
mod hints;
mod money;
mod pipeline;
mod plan_table;
mod promo;
mod text;
mod types;
mod vendor;

pub use dates::parse_date_token;
pub use money::{find_money_in_str, normalize_amount_text, normalize_currency};
pub use pipeline::{
    extract_real_email_bytes, extract_real_html, extract_real_ocr_lines,
    extract_real_pdf_from_pages, extract_real_text_bytes,
};
pub use types::{
    ExtractedHints, ExtractedPromoSchedule, RealBillExtraction, RealCandidate, MAX_CSV_BYTES,
    MAX_REAL_HTML_BYTES, REAL_HTML_RULES_VERSION, REAL_OCR_RULES_VERSION, REAL_RULES_VERSION,
    SUPPORTED_CURRENCIES,
};

#[allow(unused_imports)]
pub use csv_legacy::{decode_csv_bytes, parse_csv_statement, CsvExtraction, CsvTransaction};
#[allow(unused_imports)]
pub use dates::match_period_line;
#[allow(unused_imports)]
pub use pipeline::extract_from_lines;
#[allow(unused_imports)]
pub use types::{RealLine, MAX_CSV_CANDIDATES, REAL_CSV_RULES_VERSION};

#[cfg(test)]
mod tests;
