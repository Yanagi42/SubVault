use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::engine;
use crate::ids;
use crate::model::Report;

use super::http::{HttpRequest, HttpResponse};

pub(super) const WORKBENCH_ACTOR_ID: &str = "act_776f726b62656e63685f757365723031";

const DEMO_PACK_FILENAMES: &[&str] = &[
    "示例-WPS年卡电子发票.pdf",
    "sample-openai-sep.html",
    "sample-openai-receipt.html",
    "sample-openai-receipt-renamed-copy.html",
    "sample-github-copilot.html",
    "示例-Apple-iCloud月账单.html",
    "sample-netflix-nov.html",
    "示例-MacBook-Air硬件保修发票.pdf",
    "sample-raycast-license.html",
    "示例-腾讯云企业报销发票.pdf",
    "示例-待补录收据截图.png",
    "示例-支付宝账单明细.csv",
];

pub(super) fn is_demo_source(display_name: &str, occurrences: &[Value]) -> bool {
    if DEMO_PACK_FILENAMES.contains(&display_name) {
        return true;
    }
    occurrences.iter().any(|o| {
        o["display_name"]
            .as_str()
            .is_some_and(|n| DEMO_PACK_FILENAMES.contains(&n))
    })
}

pub(super) struct PrivateTempDir {
    path: PathBuf,
}

impl PrivateTempDir {
    pub(super) fn create(prefix: &str) -> io::Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "subvault-{prefix}-{}",
            ids::random_id("tmp_").unwrap_or_else(|_| "0".into())
        ));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&path)?;
        }
        #[cfg(not(unix))]
        {
            fs::create_dir(&path)?;
        }
        Ok(Self { path })
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for PrivateTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub(super) fn resolve_today_days(req: Option<&HttpRequest>, body: Option<&Value>) -> i64 {
    if let Some(r) = req {
        if let Some(raw) = r.query.get("today") {
            if let Some(days) = parse_iso_days(raw.trim()) {
                return days;
            }
        }
    }
    if let Some(b) = body {
        if let Some(raw) = b.get("today").and_then(Value::as_str) {
            if let Some(days) = parse_iso_days(raw.trim()) {
                return days;
            }
        }
    }
    today_epoch_days()
}

pub(super) fn parse_phases_json(val: &Value) -> Result<Vec<engine::PhaseInput>, HttpResponse> {
    let Some(arr) = val.as_array() else {
        return Err(HttpResponse::error(400, "bad_phases", "价格阶段列表格式无效"));
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let phase_kind = item["phase_kind"]
            .as_str()
            .unwrap_or("regular")
            .trim()
            .to_string();
        let amount_text = if let Some(s) = item["amount_text"].as_str() {
            s.trim().to_string()
        } else if let Some(n) = item["amount_text"].as_f64() {
            format!("{n:.2}")
        } else {
            return Err(HttpResponse::error(400, "bad_amount", "请填写阶段价格金额"));
        };
        let cycle_count = match item
            .get("cycle_count")
            .or_else(|| item.get("duration_cycles"))
        {
            None | Some(Value::Null) => None,
            Some(v) if v.as_str().is_some_and(|s| s.trim().is_empty()) => None,
            Some(v) => {
                let parsed = v
                    .as_u64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
                    .and_then(|n| u32::try_from(n).ok());
                match parsed {
                    Some(n) => Some(n),
                    None => {
                        return Err(HttpResponse::error(
                            400,
                            "bad_duration_cycles",
                            "阶段持续期数格式无效",
                        ))
                    }
                }
            }
        };
        let currency = item
            .get("currency")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let phase_id = item
            .get("phase_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let starts_on = item
            .get("starts_on")
            .or_else(|| item.get("start_date"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let ends_on = item
            .get("ends_on")
            .or_else(|| item.get("end_date"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        out.push(engine::PhaseInput {
            phase_id,
            phase_kind,
            amount_text,
            currency,
            cycle_count,
            starts_on,
            ends_on,
        });
    }
    Ok(out)
}

pub(super) fn reject_if_network_filesystem(path: &Path) -> Option<HttpResponse> {
    if let Ok(magic) = crate::fsutil::filesystem_magic(path) {
        if crate::fsutil::network_filesystem(magic) {
            return Some(HttpResponse::error(
                400,
                "network_filesystem",
                "不支持在网络共享盘上直接创建或导出账本，请先选择本机磁盘",
            ));
        }
    }
    let mut cur = path.parent();
    while let Some(ancestor) = cur {
        if ancestor.as_os_str().is_empty() {
            break;
        }
        if ancestor.exists() {
            if let Ok(magic) = crate::fsutil::filesystem_magic(ancestor) {
                if crate::fsutil::network_filesystem(magic) {
                    return Some(HttpResponse::error(
                        400,
                        "network_filesystem",
                        "不支持在网络共享盘上直接创建或导出账本，请先选择本机磁盘",
                    ));
                }
            }
            break;
        }
        cur = ancestor.parent();
    }
    None
}

fn lexical_normalize(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else if !out.has_root() {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub(super) fn path_is_inside_vault(vault: &Path, target: &Path) -> bool {
    let vault_abs = fs::canonicalize(vault).unwrap_or_else(|_| lexical_normalize(vault));
    let vault_id = crate::platform::directory_id(vault).ok();
    let raw_abs = if target.is_absolute() {
        target.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(target)
    };
    let mut probe = lexical_normalize(&raw_abs);
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    while !probe.exists() {
        let Some(name) = probe.file_name() else {
            break;
        };
        suffix.push(name.to_os_string());
        let Some(parent) = probe.parent() else {
            break;
        };
        probe = parent.to_path_buf();
    }
    if let Some(vid) = vault_id {
        let mut anc = probe.as_path();
        loop {
            if crate::platform::directory_id(anc).ok() == Some(vid) {
                return true;
            }
            match anc.parent() {
                Some(p) if p != anc => anc = p,
                _ => break,
            }
        }
    }
    let mut resolved = fs::canonicalize(&probe).unwrap_or(probe);
    for seg in suffix.into_iter().rev() {
        resolved.push(seg);
    }
    resolved == vault_abs || resolved.starts_with(&vault_abs)
}

// --- Pure-Rust Minimal Store ZIP Builder (CRC32, zero extra crates) ---

pub(super) fn crc32_slices(slices: &[&[u8]]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for slice in slices {
        for &byte in *slice {
            crc ^= byte as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
    }
    !crc
}

fn crc32(data: &[u8]) -> u32 {
    crc32_slices(&[data])
}

pub(super) fn build_store_zip(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>, HttpResponse> {
    let count = u16::try_from(entries.len()).map_err(|_| {
        HttpResponse::error(
            413,
            "zip_too_many_entries",
            "备份包文件数量超出标准 ZIP 上限",
        )
    })?;
    let mut zip = Vec::new();
    let mut central = Vec::new();

    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len())
            .map_err(|_| HttpResponse::error(400, "zip_name_too_long", "备份包内文件名过长"))?;
        let crc = crc32(data);
        let size = u32::try_from(data.len()).map_err(|_| {
            HttpResponse::error(
                413,
                "zip_entry_too_large",
                "单个备份文件超出标准 ZIP 4 GiB 上限",
            )
        })?;
        let offset = u32::try_from(zip.len()).map_err(|_| {
            HttpResponse::error(413, "zip_too_large", "备份包总大小超出标准 ZIP 4 GiB 上限")
        })?;

        // Local file header (UTF-8 flag 0x0800)
        zip.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        zip.extend_from_slice(&20u16.to_le_bytes());
        zip.extend_from_slice(&0x0800u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes()); // store
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&crc.to_le_bytes());
        zip.extend_from_slice(&size.to_le_bytes());
        zip.extend_from_slice(&size.to_le_bytes());
        zip.extend_from_slice(&name_len.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(name_bytes);
        zip.extend_from_slice(data);

        // Central directory header
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let central_offset = u32::try_from(zip.len()).map_err(|_| {
        HttpResponse::error(413, "zip_too_large", "备份包总大小超出标准 ZIP 4 GiB 上限")
    })?;
    let central_size = u32::try_from(central.len()).map_err(|_| {
        HttpResponse::error(413, "zip_too_large", "备份包目录区超出标准 ZIP 4 GiB 上限")
    })?;
    zip.extend_from_slice(&central);

    // End of central directory
    zip.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&count.to_le_bytes());
    zip.extend_from_slice(&count.to_le_bytes());
    zip.extend_from_slice(&central_size.to_le_bytes());
    zip.extend_from_slice(&central_offset.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    Ok(zip)
}

// --- Helpers ---

pub(super) fn map_engine_error(report: &Report) -> HttpResponse {
    let reason = report.body["reason"].as_str().unwrap_or("operation_failed");
    if let Some(mail_msg) = report.body["mail_error"].as_str() {
        let status = match reason {
            "mail_auth_failed" => 401,
            "mail_mailbox_not_found" => 404,
            "mail_too_large" => 413,
            "mail_bad_config" => 400,
            _ => 502,
        };
        return HttpResponse::json(
            status,
            json!({
                "ok": false,
                "error": reason,
                "message": mail_msg,
                "detail": report.body,
            }),
        );
    }
    let dynamic_budget_msg: String;
    let (status, friendly): (u16, &str) = match reason {
        "duplicate_mail_account" => (
            409,
            "该邮箱与文件夹配置已存在，请直接编辑现有配置或更换要同步的文件夹",
        ),
        "mail_account_not_found" => (404, "未找到对应的邮箱配置"),
        "subscription_not_found" => (404, "未找到对应的订阅方案"),
        "bad_vendor" => (400, "商家或服务名称不能为空且不能包含控制字符"),
        "bad_cadence_unit" | "bad_cadence_count" => (400, "计费周期参数无效"),
        "bad_lifecycle_status" => (400, "订阅状态选项无效"),
        "bad_phase_kind" => (400, "价格阶段类型无效"),
        "bad_duration_cycles" => (400, "优惠或试用持续期数无效"),
        "bad_personal_share_ratio" => (400, "个人分摊比例需大于 0 且不超过 100%"),
        "bad_date" => (400, "日期格式无效，请使用 YYYY-MM-DD"),
        "bad_amount" => (400, "金额格式不正确，例如 29.99 或 0"),
        "bad_subscription_id" => (400, "订阅编号格式无效"),
        "bad_insights_scope" => (400, "统计视角选项无效"),
        "bad_fx_rate" => (400, "汇率必须为大于 0 的有效数字"),
        "bad_fx_reference_date" => (400, "汇率参考日期格式无效"),
        "mail_secret_required" | "empty_mail_secret" => {
            (401, "请输入邮箱应用专用密码或授权码后再试")
        }
        "bad_mail_provider" => (400, "不支持该邮箱服务商预设"),
        "bad_mail_host" => (400, "IMAP 服务器地址格式无效"),
        "bad_mail_port" => (400, "IMAP 端口无效（通常为 993）"),
        "bad_mail_username" => (400, "邮箱地址 / 用户名格式无效"),
        "bad_mail_label" | "bad_mail_mailbox" | "bad_mail_field" | "bad_mail_account_id" => {
            (400, "邮箱配置参数格式无效")
        }
        "passphrase_required" => (401, "该账本已加密，请输入密码或离线恢复密钥"),
        "invalid_passphrase" => (401, "密码不正确，请重新输入"),
        "invalid_recovery_key" | "bad_recovery_key_format" => {
            (401, "恢复密钥格式有误或校验不通过，请核对后重试")
        }
        "writer_busy" => (409, "另一个 SubVault 窗口正在写入此账本，请稍后重试"),
        "vault_path_exists" | "path_exists" | "output_exists" => {
            (409, "目标文件夹或文件已存在，请换一个新名称")
        }
        "output_inside_vault" => (400, "导出位置不能放在账本文件夹内部，请选其他目录"),
        "plaintext_export_ack_required" => (400, "导出加密账本的明文备份前请先勾选确认"),
        "not_a_vault" | "vault_missing" => (404, "该路径不是有效的 SubVault 账本文件夹"),
        "requires_format_6" => (400, "该文件夹是旧版测试账本，请新建正式本地账本使用"),
        "invalid_pdf_header" => (400, "该文件不是有效的 PDF 文件"),
        "invalid_utf8" => (
            400,
            "无法识别该网页或文本文件的字符编码（已尝试 UTF-8、UTF-16、GB18030、Big5、Shift_JIS、Windows-1252）",
        ),
        "empty_pdf" | "empty_html" | "empty_csv" | "empty_fragment" => {
            (400, "文件内容为空，无法导入")
        }
        "over_line" => (400, "文本文件存在超长单行，请检查格式或另存为 PDF/HTML"),
        "too_many_candidates" => (400, "该文件包含过多候选金额条目，超出单文件解析上限"),
        "encrypted_zip" => (
            400,
            "这是加密压缩包（如支付宝/微信导出的带密码 .zip），请先输入密码解压出 .csv 或 .xlsx 后再拖入",
        ),
        "encrypted_or_legacy_xls" => (
            400,
            "这是旧版 .xls 或带密码保护的 Excel 文件，请先用 Excel/WPS 另存为无密码的 .xlsx 或 .csv 后再导入",
        ),
        "xlsx_encrypted" => (
            400,
            "该 .xlsx 文件已设置打开密码，请先取消密码保护后再导入",
        ),
        "invalid_xlsx" => (
            400,
            "该文件不是有效的 .xlsx 工作簿，请核对文件格式或另存为 .xlsx/.csv",
        ),
        "zip_no_supported_files" => (
            400,
            "该压缩包内未找到可识别的账单文件（支持 PDF / HTML / EML / MHTML / CSV / XLSX / XML / TXT / 图片）",
        ),
        "unsupported_reextract_format" => (
            400,
            "该原件为图片或不支持自动重解析的格式，请在详情面板中手动补录",
        ),
        "manual_or_promoted_source" => (400, "手动录入或流水转入的记录无需重新解析原件"),
        "bad_display_name" => (400, "文件名包含不支持的字符或长度超限"),
        "bad_bill_date" => (400, "账单日期格式无效，请使用 YYYY-MM-DD"),
        "bad_warranty_end" => (400, "保修截止日期格式无效，请使用 YYYY-MM-DD"),
        "bad_billing_cycle" => (400, "计费周期选项无效"),
        "bad_asset_kind" => (400, "资产类型选项无效"),
        "bad_reimburse_status" => (400, "报销状态选项无效"),
        "period_rejected" | "period_requires_both_bounds" => {
            (400, "服务周期日期无效或缺少开始/结束日期")
        }
        "amount_text_rejected" => (400, "金额格式不正确，例如 29.99 或 98"),
        "bad_currency" => (400, "不支持该币种代码"),
        "unknown_source" => (404, "未找到对应的账单记录"),
        "network_filesystem" => (400, "不支持在网络共享盘上直接打开账本，请先复制到本机磁盘"),
        "over_input_budget" => {
            if let Some(lim) = report.body["limit"].as_u64() {
                if lim >= 1024 * 1024 {
                    dynamic_budget_msg =
                        format!("文件体积超出单文件安全上限（上限 {} MiB）", lim / (1024 * 1024));
                } else {
                    dynamic_budget_msg =
                        format!("文件体积超出单文件安全上限（上限 {} KiB）", lim / 1024);
                }
                (413, dynamic_budget_msg.as_str())
            } else {
                (413, "文件体积超出单文件安全上限（上限 8 MiB）")
            }
        }
        "revision_conflict" | "successor_conflict" => (409, "该记录刚刚已被修改，请刷新后重试"),
        "object_missing" | "hash_mismatch" => {
            (500, "检测到账本原件缺失或哈希校验不通过，请核查磁盘备份")
        }
        "ciphertext_auth_failed" => (500, "检测到账本文件被篡改或损坏，已拒绝读取以保护安全"),
        _ => (400, "操作未能完成"),
    };
    HttpResponse::json(
        status,
        json!({
            "ok": false,
            "error": reason,
            "message": friendly,
            "detail": report.body,
        }),
    )
}

pub(super) fn normalize_user_amount(raw: &str) -> Option<String> {
    let mut s = raw.trim().replace('\u{00a0}', " ");
    let s_trim = s.trim();
    if s_trim.is_empty() {
        return None;
    }
    s = s_trim.to_string();
    // Strip common pasted currency prefixes (e.g. "US$ 20.00", "¥68.00", "RMB 199", "€15.00")
    for prefix in [
        "US$", "HK$", "CA$", "AU$", "NT$", "JP¥", "JP￥", "CN¥", "CN￥", "RMB", "CNY", "USD",
        "EUR", "GBP", "JPY", "HKD", "CAD", "AUD", "SGD", "TWD", "KRW", "CHF", "TRY", "TL", "S$",
        "A$", "C$", "¥", "￥", "$", "€", "£", "₩", "₺",
    ] {
        let up = s.to_ascii_uppercase();
        if up.starts_with(&prefix.to_ascii_uppercase()) {
            let byte_len = prefix.len();
            if s.is_char_boundary(byte_len) {
                s = s[byte_len..].trim().to_string();
                break;
            }
        }
    }
    for suffix in [
        "土耳其里拉",
        "里拉",
        "元",
        "円",
        "圆",
        "块",
        "RMB",
        "CNY",
        "USD",
        "EUR",
        "GBP",
        "JPY",
        "HKD",
        "CAD",
        "AUD",
        "SGD",
        "TWD",
        "KRW",
        "CHF",
        "TRY",
        "TL",
        "₺",
    ] {
        if let Some(rest) = s.strip_suffix(suffix) {
            s = rest.trim().to_string();
            break;
        }
    }
    // Support single EU decimal comma when no dot exists (e.g. "15,99")
    let cleaned = if !s.contains('.') && s.matches(',').count() == 1 {
        if let Some((whole, frac)) = s.split_once(',') {
            if !whole.is_empty() && (frac.len() == 1 || frac.len() == 2) {
                format!("{whole}.{frac}")
            } else {
                s.replace(',', "")
            }
        } else {
            s
        }
    } else {
        s
    };
    crate::real_extract::normalize_amount_text(&cleaned)
}

pub(super) fn parse_csv_provenance(notes: Option<&str>) -> Option<(String, u64)> {
    let text = notes?;
    let after_row = text.split_once("源自 CSV 流水第 ")?.1;
    let (row_str, rest) = after_row.split_once(" 行")?;
    let row_number: u64 = row_str.trim().parse().ok()?;
    let after_open = rest.split_once('（').or_else(|| rest.split_once('('))?.1;
    let parent_id = after_open.split(['）', ')', ' ', '\n']).next()?.trim();
    if ids::is_prefixed_id(parent_id, "src_") {
        Some((parent_id.to_string(), row_number))
    } else {
        None
    }
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

pub(super) fn sanitize_filename(raw: &str) -> String {
    const MAX_FILENAME_BYTES: usize = 190;
    let base = Path::new(raw)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("bill.bin");
    let cleaned: String = base
        .chars()
        .filter(|&c| {
            !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        .collect();
    let trimmed = cleaned.trim_end_matches(['.', ' ']);
    let bounded = if trimmed.len() <= MAX_FILENAME_BYTES {
        trimmed.to_string()
    } else if let Some(dot) = trimmed.rfind('.') {
        let ext = &trimmed[dot..];
        let ext_ok = dot > 0
            && ext.len() >= 2
            && ext.len() <= 16
            && ext[1..].bytes().all(|b| b.is_ascii_alphanumeric());
        if ext_ok {
            let max_stem = MAX_FILENAME_BYTES.saturating_sub(ext.len());
            let stem = truncate_utf8_bytes(&trimmed[..dot], max_stem).trim_end_matches(['.', ' ']);
            if stem.is_empty() {
                format!("bill{ext}")
            } else {
                format!("{stem}{ext}")
            }
        } else {
            truncate_utf8_bytes(trimmed, MAX_FILENAME_BYTES)
                .trim_end_matches(['.', ' '])
                .to_string()
        }
    } else {
        truncate_utf8_bytes(trimmed, MAX_FILENAME_BYTES)
            .trim_end_matches(['.', ' '])
            .to_string()
    };
    if bounded.is_empty()
        || bounded == "."
        || bounded == ".."
        || ids::is_windows_reserved_name(&bounded)
    {
        "bill.bin".to_string()
    } else {
        bounded
    }
}

pub(super) fn guess_media_type(lower_name: &str, bytes: &[u8]) -> &'static str {
    if lower_name.ends_with(".png") || bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if lower_name.ends_with(".jpg")
        || lower_name.ends_with(".jpeg")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
    {
        "image/jpeg"
    } else if lower_name.ends_with(".webp")
        || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
    {
        "image/webp"
    } else if lower_name.ends_with(".bmp") || bytes.starts_with(b"BM") {
        "image/bmp"
    } else if lower_name.ends_with(".gif")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
    {
        "image/gif"
    } else if lower_name.ends_with(".heic") || lower_name.ends_with(".heif") {
        "image/heic"
    } else if lower_name.ends_with(".eml") {
        "message/rfc822"
    } else if lower_name.ends_with(".mhtml") || lower_name.ends_with(".mht") {
        "multipart/related"
    } else if lower_name.ends_with(".xlsx") {
        engine::csv_ingest::XLSX_MEDIA_TYPE
    } else if lower_name.ends_with(".xml") {
        "application/xml"
    } else if lower_name.ends_with(".txt") {
        "text/plain;charset=utf-8"
    } else {
        "application/octet-stream"
    }
}

pub(super) fn amount_to_cents(text: &str) -> Option<i64> {
    let cleaned = text.trim().replace([',', ' '], "");
    if cleaned.is_empty() {
        return None;
    }
    let (neg, rest) = if let Some(r) = cleaned.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = cleaned.strip_prefix('+') {
        (false, r)
    } else {
        (false, cleaned.as_str())
    };
    if rest.is_empty() {
        return None;
    }
    let cents = if let Some((whole, frac)) = rest.split_once('.') {
        if whole.is_empty() || frac.is_empty() || frac.len() > 2 {
            return None;
        }
        if !whole.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let w: i64 = whole.parse().ok()?;
        let f_raw: i64 = frac.parse().ok()?;
        let f = if frac.len() == 1 { f_raw * 10 } else { f_raw };
        w.checked_mul(100)?.checked_add(f)?
    } else {
        if !rest.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let w: i64 = rest.parse().ok()?;
        w.checked_mul(100)?
    };
    if neg {
        cents.checked_neg()
    } else {
        Some(cents)
    }
}

pub(super) fn cents_to_text(cents: i64) -> String {
    let abs = cents.abs();
    let sign = if cents < 0 { "-" } else { "" };
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

pub(super) fn csv_escape_excel(field: &str, numeric: bool) -> String {
    let owned: String;
    let safe = if !numeric {
        let trimmed = field.trim_start_matches(' ');
        if trimmed
            .chars()
            .next()
            .is_some_and(|c| matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r'))
        {
            owned = format!("'{field}");
            owned.as_str()
        } else {
            field
        }
    } else {
        field
    };
    if safe.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe.to_string()
    }
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub(super) fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

pub(super) fn today_epoch_days() -> i64 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    secs / 86_400
}

pub(super) fn parse_iso_days(s: &str) -> Option<i64> {
    if s.len() != 10 {
        return None;
    }
    let mut parts = s.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || y < 1900 || !(1..=12).contains(&m) || d < 1 {
        return None;
    }
    let is_leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let max_d = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap {
                29
            } else {
                28
            }
        }
        _ => return None,
    };
    if d > max_d {
        return None;
    }
    Some(days_from_civil(y, m, d))
}

pub(super) fn format_epoch_days(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}
