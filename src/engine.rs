use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::crypto::{
    self, AuthInput, Credential, CredentialError, CryptoError, NewPassphraseInput, ProtectionMode,
    VaultCipher, VaultKeys,
};
use crate::facts::{self, ObjectFacts};
use crate::fsutil::{
    self, atomic_write, filesystem_magic, network_filesystem, sha256_file, MAX_OBJECT_BYTES,
};
use crate::ids::{
    self, canonical_object_relpath, hex_encode, is_command_id, is_display_name, is_media_type,
    is_prefixed_id,
};
use crate::journal::{self, path as journal_path, staging_path, Journal};
#[cfg(target_os = "linux")]
use crate::lockfile::sigstop;
use crate::lockfile::{self, VaultLock, LOCK_TEXT};
use crate::model::{
    apply_format_honesty, capabilities, capabilities_for, db_fail, honesty, io_fail,
    platform_limits, unseen_db, unseen_io, Fail, Report, EXIT_AUTH, EXIT_DAMAGED,
    EXIT_FAULT_MISSED, EXIT_INTEGRITY, EXIT_LOCKED, EXIT_NOT_PRESERVED, EXIT_NOT_SYNTHETIC,
    EXIT_NOT_VAULT, EXIT_OK, EXIT_RECOVERY, EXIT_REJECTED, EXIT_STOP_MISSED, EXIT_UNCERTAIN,
    EXIT_UNSUPPORTED_FS, EXIT_USAGE, EXIT_VERSION, NOT_ARRANGED, NOT_PRESERVED, NOT_SEARCHABLE,
    PRESERVED, PRODUCTION_BANNER_FILE, PRODUCTION_BANNER_OS_DISK, PRODUCTION_BANNER_PASSPHRASE,
    SYNTHETIC_BANNER_FILE, VAULT_BANNER,
};
use crate::store::{self, CommandRow, ObjectRow, OccurrenceRow, SourceRow};

#[path = "csv_ingest.rs"]
pub(crate) mod csv_ingest;
#[path = "decide.rs"]
mod decide;
#[path = "export.rs"]
mod export;
#[path = "fragment.rs"]
mod fragment;
#[path = "html.rs"]
pub(crate) mod html;
#[path = "pdf.rs"]
pub(crate) mod pdf;
#[path = "redact/mod.rs"]
mod redact;
#[path = "review.rs"]
mod review;

pub use csv_ingest::{submit_csv, submit_xlsx, CsvRequest};
pub use decide::{
    clear_service_period_fact, correct_fact, query_facts, record_manual_fact, undo_decision,
    ClearPeriodRequest, CorrectRequest, ManualFactRequest, UndoRequest,
};
pub(crate) use export::export_package_in_memory;
pub use export::{export_copy, ExportRequest};
pub use fragment::{query_candidates, submit_fragment, FragmentRequest};
pub(crate) use html::decode_html_bytes;
pub use html::{submit_email, submit_html, HtmlRequest};
pub use pdf::{submit_pdf, PdfRequest};
pub(crate) use redact::redact_vault_source_in_memory;
pub use redact::{redact_template, RedactRequest};
pub use review::review_sheet;
pub(crate) use review::review_sheet_in_memory;

const IMPORT_STOPS: &[&str] = &[
    "before_copy",
    "during_copy",
    "after_copy_before_publish",
    "object_ready",
    "before_db_commit",
    "after_db_commit",
    "before_receipt",
];
const IMPORT_INJECTS: &[&str] = &["after_staging_fsync", "object_fsync", "db_commit"];
const MARKER_STOPS: &[&str] = &["before_db_commit", "after_db_commit", "before_receipt"];
const MARKER_INJECTS: &[&str] = &["db_commit"];
const RECOGNIZED_INJECTS: &[&str] = &["after_staging_fsync", "object_fsync", "db_commit"];
const INIT_STOPS: &[&str] = &[
    "version_set",
    "version_checkpoint",
    "before_checkpoint",
    "before_main_verify",
    "before_publish",
    "before_final_set",
    "before_sync_vault_db",
    "before_sync_synthetic_only",
    "before_sync_writer_lock",
    "before_sync_objects",
    "before_sync_staging",
    "before_sync_journal",
    "before_sync_control",
    "before_sync_stage",
    "before_dir_publish",
    "before_parent_sync",
    "after_publish",
];
const INIT_INJECTS: &[&str] = &[
    "version_checkpoint",
    "version_verify",
    "checkpoint_unexpected",
    "writer_close",
    "verify_close",
    "publish_dir_fsync",
];
const FORMAT_1_EXCLUDED_STOPS: &[&str] = &[
    "version_set",
    "version_checkpoint",
    "before_publish",
    "after_publish",
];
const FORMAT_1_EXCLUDED_INJECTS: &[&str] = &["version_checkpoint", "version_verify"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InjectAction {
    Enospc,
    IoError,
}

#[derive(Clone, Default)]
pub struct Hooks {
    pub stop_at: Option<String>,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub checkpoint: Option<PathBuf>,
    pub inject_action: Option<InjectAction>,
    pub inject_point: Option<String>,
    pub witness: Option<PathBuf>,
}

struct HookRun {
    hooks: Hooks,
    inject_reached: bool,
}

impl HookRun {
    fn new(hooks: Hooks) -> Self {
        Self {
            hooks,
            inject_reached: false,
        }
    }

    fn stop(&mut self, point: &str, details: Map<String, Value>) -> Result<(), Fail> {
        stop_checkpoint(&self.hooks, point, details)
    }

    /// Writes the witness when this point was requested. Does not decide the
    /// outcome: callers before publish still report NotPreserved, and the
    /// publish-directory fsync caller reports the directory as already renamed.
    fn note_inject(&mut self, point: &str, details: Map<String, Value>) -> Result<bool, Fail> {
        if self.hooks.inject_point.as_deref() != Some(point) {
            return Ok(false);
        }
        let action = self
            .hooks
            .inject_action
            .ok_or_else(|| Fail::new(EXIT_USAGE, "Usage", "inject_action_required"))?;
        let path = self.hooks.witness.clone().ok_or_else(|| {
            Fail::new(EXIT_USAGE, "Usage", "witness_required").extra("point", json!(point))
        })?;
        let mut body = details;
        body.insert("reached".into(), Value::Bool(true));
        body.insert("point".into(), json!(point));
        body.insert("action".into(), json!(action_name(action)));
        let bytes = serde_json::to_vec_pretty(&Value::Object(body))
            .map_err(|_| Fail::new(EXIT_USAGE, "Usage", "witness_encode"))?;
        atomic_write(&path, &bytes).map_err(|err| io_fail(err, "witness"))?;
        self.inject_reached = true;
        Ok(true)
    }

    fn inject(&mut self, point: &str, details: Map<String, Value>) -> Result<(), Fail> {
        if !self.note_inject(point, details)? {
            return Ok(());
        }
        let action = self
            .hooks
            .inject_action
            .ok_or_else(|| Fail::new(EXIT_USAGE, "Usage", "inject_action_required"))?;
        let reason = match action {
            InjectAction::Enospc => "injected_enospc",
            InjectAction::IoError => "injected_io_error",
        };
        Err(Fail::new(EXIT_NOT_PRESERVED, "NotPreserved", reason)
            .keep_staging()
            .extra("injected", Value::Bool(true))
            .extra("inject_point", json!(point))
            .extra("inject_action", json!(action_name(action)))
            .extra(
                "note",
                json!("injected fault, not a full device and not a failed disk"),
            )
            .extra("preservation", json!(NOT_PRESERVED)))
    }
}

pub(super) fn stop_checkpoint(
    hooks: &Hooks,
    point: &str,
    mut details: Map<String, Value>,
) -> Result<(), Fail> {
    if hooks.stop_at.as_deref() != Some(point) {
        return Ok(());
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = &mut details;
        Err(
            Fail::new(EXIT_USAGE, "Usage", "stop_hook_not_supported_on_platform")
                .extra("point", json!(point)),
        )
    }
    #[cfg(target_os = "linux")]
    {
        let path = hooks.checkpoint.clone().ok_or_else(|| {
            Fail::new(EXIT_USAGE, "Usage", "checkpoint_required").extra("point", json!(point))
        })?;
        details.insert("point".into(), json!(point));
        let bytes = serde_json::to_vec_pretty(&Value::Object(details))
            .map_err(|_| Fail::new(EXIT_USAGE, "Usage", "checkpoint_encode"))?;
        atomic_write(&path, &bytes).map_err(|err| io_fail(err, "checkpoint"))?;
        sigstop();
        Ok(())
    }
}

fn action_name(action: InjectAction) -> &'static str {
    match action {
        InjectAction::Enospc => "enospc",
        InjectAction::IoError => "io_error",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VaultBannerKind {
    Synthetic,
    Production(ProtectionMode),
}

struct Session {
    root: PathBuf,
    conn: Connection,
    _lock: VaultLock,
    magic: i64,
    vault_format: i64,
    protection: Option<ProtectionMode>,
    cipher: VaultCipher,
}

pub struct InitRequest {
    pub vault: PathBuf,
    pub format: u8,
    pub protection: Option<ProtectionMode>,
    pub auth: AuthInput,
    pub recovery_key_out: Option<PathBuf>,
    pub hooks: Hooks,
}

pub struct RotatePassphraseRequest {
    pub vault: PathBuf,
    pub auth: AuthInput,
    pub new_passphrase: NewPassphraseInput,
    pub rotate_recovery_key: bool,
    pub recovery_key_out: Option<PathBuf>,
}

struct Phase {
    published: bool,
}

pub fn help_report() -> Report {
    let mut body = honesty("Help");
    body.insert(
        "note".into(),
        json!("T1 preserves original bytes in a synthetic vault. It does not arrange, search, or accept real data. fragment publishes source-stated candidates for one user-submitted text fragment. On a new format 3 vault, that same publish also records a stated paid amount and a stated service period as facts. Those facts are source statements, not verified payments, purchases, or account links. correct can replace the stated USD amount text, and undo appends a compensating decision. export writes one offline package outside the vault: originals, candidates, current facts, and the decision chain. It does not choose a protection mode. PDF extraction is not available. Security is not complete. This is not a user-ready product. format 4 takes local UTF-8 HTML files and keeps each distinct byte sequence as its own source. The same bytes reuse that source and do not create another fact. Its extraction is a limited static-text pass, not browser visibility, and it does not migrate an older vault. review writes one UTF-8 text sheet of stored facts and candidates outside the vault. It does not change them, and it is not a Windows screen. Optional --package names an existing export directory. The sheet writes originals/OBJECT only after that file exists and its bytes match the stored hash."),
    );
    body.insert(
        "commands".into(),
        json!([
            "help",
            "version",
            "init --vault PATH [--format 1|2|3|4|5|6] [--protection passphrase|os-disk] [--passphrase-file PATH|--passphrase-stdin] [--recovery-key-out PATH]",
            "rotate-passphrase --vault PATH [--passphrase-file PATH|--recovery-key-file PATH] --new-passphrase-file PATH [--rotate-recovery-key] [--recovery-key-out PATH]",
            "app [--vault PATH] [--port PORT] [--no-browser]",
            "open --vault PATH [--passphrase-file PATH|--recovery-key-file PATH]",
            "verify --vault PATH [--passphrase-file PATH|--recovery-key-file PATH]",
            "import --vault PATH --command-id ID --media-type TYPE --source PATH [--batch-id ID] [--display-name NAME]",
            "read --vault PATH --source-id ID --out PATH",
            "marker --vault PATH --command-id ID --source-id ID --value TEXT",
            "fragment --vault PATH --command-id ID --fragment PATH [--batch-id ID]",
            "html --vault PATH --command-id ID --source PATH [--batch-id ID]",
            "pdf --vault PATH --command-id ID --source PATH [--batch-id ID]",
            "csv --vault PATH --command-id ID --source PATH [--batch-id ID]",
            "xlsx --vault PATH --command-id ID --source PATH [--batch-id ID]",
            "reextract --vault PATH [--source-id ID]",
            "annotate --vault PATH --source-id ID [--vendor NAME] [--plan NAME] [--account LABEL] [--cycle monthly|yearly|quarterly|weekly|one_time|unknown] [--category NAME] [--bill-date YYYY-MM-DD] [--notes TEXT] [--asset-kind subscription|license|hardware|reimbursable|general] [--warranty-end YYYY-MM-DD] [--license-scope TEXT] [--reimburse-status none|pending|submitted|reimbursed]",
            "record-fact --vault PATH --command-id ID --source-id ID [--currency CODE --amount-text TEXT] [--period-start YYYY-MM-DD --period-end YYYY-MM-DD] --actor-id ID",
            "candidates --vault PATH [--source-id ID]",
            "facts --vault PATH [--source-id ID] [--fact-id ID]",
            "review --vault PATH --out PATH [--package PATH]",
            "export --vault PATH --out PATH [--allow-partial yes] [--acknowledge-plaintext yes]",
            "verify-package --package PATH",
            "redact (--source PATH | --vault PATH --source-id ID) --out PATH [--redact-term STR]...",
            "correct --vault PATH --command-id ID --fact-id ID --expected-revision N --amount-text TEXT [--currency CODE] --actor-id ID",
            "undo --vault PATH --command-id ID --decision-id ID --expected-revision N --actor-id ID",
            "mail-accounts --vault PATH",
            "sync-mail --vault PATH (--account-id ID | --all) [--mailbox NAME] [--days N] [--query STR] [--max N] [--dry-run] [--mail-secret-file PATH|--mail-secret-stdin]",
            "cancel --vault PATH --command-id ID --generation N [--kind preservation|fragment|extraction|csv]",
            "recover --vault PATH",
            "hold --vault PATH --stop-at lock_held --checkpoint PATH"
        ]),
    );
    body.insert(
        "test_hooks".into(),
        json!("--stop-at and --inject are explicit test hooks. A missed hook does not report success. --inject never means the disk or device really failed."),
    );
    body.insert(
        "exit_codes".into(),
        json!({
            "20": EXIT_STOP_MISSED,
            "21": EXIT_UNCERTAIN,
            "22": EXIT_AUTH
        }),
    );
    Report {
        code: EXIT_OK,
        body: Value::Object(body),
    }
}

pub fn version_report() -> Report {
    let mut body = honesty("Version");
    body.insert("git_sha".into(), json!(env!("SUBVAULT_GIT_SHA")));
    body.insert("vault_format".into(), json!(1));
    body.insert("supported_vault_formats".into(), json!([1, 2, 3, 4, 5, 6]));
    body.insert("capabilities".into(), capabilities());
    body.insert("platform_limits".into(), platform_limits(None));
    Report {
        code: EXIT_OK,
        body: Value::Object(body),
    }
}

pub fn init_vault(req: InitRequest) -> Report {
    match init_inner(req) {
        Ok(report) => report,
        Err(fail) => note_uncommitted(fail).into_report(),
    }
}

fn init_inner(req: InitRequest) -> Result<Report, Fail> {
    let path = req.vault.as_path();
    let format = req.format;
    let hooks = req.hooks;
    let protection = req.protection;
    let recovery_key_out = req.recovery_key_out;
    // A trailing slash makes this lstat follow the final symlink. A dangling
    // name then looks missing, and a loop or file fails the stat itself.
    // The directory entry is the same name with those slashes removed.
    // This does not canonicalize, so the final symlink is not replaced by
    // its target. Ancestor components are unchanged.
    match fs::symlink_metadata(crate::platform::final_directory_entry(path)) {
        Ok(_) => {
            return Err(Fail::new(EXIT_REJECTED, "Rejected", "vault_path_exists")
                .extra("created_new_vault", json!(false)));
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(io_fail(err, "init_stat").extra("created_new_vault", json!(false))),
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !parent.exists() {
        return Err(Fail::new(EXIT_NOT_VAULT, "NotAVault", "parent_missing")
            .extra("created_new_vault", json!(false)));
    }
    let magic = filesystem_magic(parent).map_err(|err| io_fail(err, "statfs"))?;
    if network_filesystem(magic) {
        return Err(unsupported_fs(magic));
    }
    if format == 1 {
        if protection.is_some() {
            return Err(
                Fail::new(EXIT_USAGE, "Usage", "protection_requires_format_6")
                    .extra("created_new_vault", json!(false)),
            );
        }
        if recovery_key_out.is_some() {
            return Err(
                Fail::new(EXIT_USAGE, "Usage", "recovery_key_out_requires_passphrase")
                    .extra("created_new_vault", json!(false)),
            );
        }
        let stop = hooks.stop_at.as_deref();
        let point = hooks.inject_point.as_deref();
        let stop_ok = match stop {
            None => true,
            Some(name) => INIT_STOPS.contains(&name) && !FORMAT_1_EXCLUDED_STOPS.contains(&name),
        };
        let inject_ok = match point {
            None => true,
            Some(name) => {
                INIT_INJECTS.contains(&name) && !FORMAT_1_EXCLUDED_INJECTS.contains(&name)
            }
        };
        if !stop_ok || !inject_ok {
            return Err(
                Fail::new(EXIT_USAGE, "Usage", "format_1_has_no_version_hook")
                    .extra("created_new_vault", json!(false)),
            );
        }
    } else if format == 2 || format == 3 || format == 4 || format == 5 {
        if protection.is_some() {
            return Err(
                Fail::new(EXIT_USAGE, "Usage", "protection_requires_format_6")
                    .extra("created_new_vault", json!(false)),
            );
        }
        if recovery_key_out.is_some() {
            return Err(
                Fail::new(EXIT_USAGE, "Usage", "recovery_key_out_requires_passphrase")
                    .extra("created_new_vault", json!(false)),
            );
        }
        validate_hook_names(
            hooks.stop_at.as_deref(),
            hooks.inject_point.as_deref(),
            INIT_STOPS,
            INIT_INJECTS,
            INIT_INJECTS,
        )?;
    } else if format == 6 {
        let Some(mode) = protection else {
            return Err(
                Fail::new(EXIT_USAGE, "Usage", "protection_required_for_format_6")
                    .extra("created_new_vault", json!(false)),
            );
        };
        if mode == ProtectionMode::OsDisk && recovery_key_out.is_some() {
            return Err(
                Fail::new(EXIT_USAGE, "Usage", "recovery_key_out_requires_passphrase")
                    .extra("created_new_vault", json!(false)),
            );
        }
        validate_hook_names(
            hooks.stop_at.as_deref(),
            hooks.inject_point.as_deref(),
            INIT_STOPS,
            INIT_INJECTS,
            INIT_INJECTS,
        )?;
    } else {
        return Err(
            Fail::new(EXIT_USAGE, "Usage", "bad_format").extra("created_new_vault", json!(false))
        );
    }

    let passphrase = if format == 6 && protection == Some(ProtectionMode::Passphrase) {
        let secret = map_cred_err(req.auth.resolve_passphrase_only())?.ok_or_else(|| {
            Fail::new(EXIT_AUTH, "KeyRequired", "passphrase_required")
                .extra("created_new_vault", json!(false))
                .extra("vault_format", json!(6))
                .extra("protection", json!(crypto::PROTECTION_PASSPHRASE))
                .extra("synthetic_only", json!(false))
        })?;
        Some(secret)
    } else {
        None
    };

    if let Some(ref key_out) = recovery_key_out {
        validate_new_key_out_before_init(path, key_out)?;
    }

    let scratch = parent.join(format!(
        ".subvault-init-{}",
        ids::random_id("tmp").map_err(|err| io_fail(err, "random"))?
    ));
    fs::create_dir(&scratch).map_err(|err| io_fail(err, "init_dir"))?;
    let mut hooks = HookRun::new(hooks);
    let built = (|| -> Result<(String, Option<zeroize::Zeroizing<String>>), Fail> {
        let (banner_file, banner_text) = if format == 6 {
            let text = match protection.unwrap() {
                ProtectionMode::Passphrase => PRODUCTION_BANNER_PASSPHRASE,
                ProtectionMode::OsDisk => PRODUCTION_BANNER_OS_DISK,
            };
            (PRODUCTION_BANNER_FILE, text)
        } else {
            (SYNTHETIC_BANNER_FILE, VAULT_BANNER)
        };
        fs::write(scratch.join(banner_file), banner_text).map_err(|err| io_fail(err, "banner"))?;
        for dir in ["objects", "staging", "journal", "control"] {
            fs::create_dir(scratch.join(dir)).map_err(|err| io_fail(err, "init_dir"))?;
        }
        fs::write(scratch.join("writer.lock"), LOCK_TEXT)
            .map_err(|err| io_fail(err, "lock_file"))?;
        let conn =
            Connection::open(scratch.join("vault.db")).map_err(|err| db_fail(err, "init_open"))?;
        store::configure(&conn).map_err(|err| db_fail(err, "init_pragma"))?;
        let vault_id = ids::random_id("vlt_").map_err(|err| io_fail(err, "random"))?;
        let mut recovery_key_text = None;
        if format == 6 {
            let mode = protection.unwrap();
            store::init_real_schema(&conn, &vault_id, mode)
                .map_err(|err| db_fail(err, "init_schema"))?;
            if mode == ProtectionMode::Passphrase {
                let dek = crypto::generate_dek().map_err(crypto_init_fail)?;
                let (rec_raw, rec_str) =
                    crypto::generate_recovery_key().map_err(crypto_init_fail)?;
                let now = now_ms();
                let pass_slot = crypto::wrap_dek_with_passphrase(
                    &vault_id,
                    &dek,
                    passphrase.as_ref().expect("passphrase checked"),
                    now,
                )
                .map_err(crypto_init_fail)?;
                let rec_slot = crypto::wrap_dek_with_recovery(&vault_id, &dek, &rec_raw, now)
                    .map_err(crypto_init_fail)?;
                store::upsert_keyslot(&conn, &pass_slot)
                    .map_err(|err| db_fail(err, "init_keyslot"))?;
                store::upsert_keyslot(&conn, &rec_slot)
                    .map_err(|err| db_fail(err, "init_keyslot"))?;
                recovery_key_text = Some(rec_str);
            }
            hooks.stop("version_set", init_point(false, format))?;
            hooks.inject("version_checkpoint", init_point(false, format))?;
        } else {
            store::init_schema(&conn, &vault_id).map_err(|err| db_fail(err, "init_schema"))?;
            if format != 1 {
                let format_text = format.to_string();
                conn.execute_batch(&format!("PRAGMA user_version = {format};"))
                    .map_err(|err| db_fail(err, "init_version"))?;
                conn.execute(
                    "INSERT INTO meta(key, value) VALUES ('vault_format', ?1)",
                    [&format_text],
                )
                .map_err(|err| db_fail(err, "init_version"))?;
                if format == 3 {
                    conn.execute_batch(store::BODY_DDL)
                        .map_err(|err| db_fail(err, "init_schema"))?;
                    conn.execute(
                        "INSERT INTO meta(key, value) VALUES ('body_schema', ?1)",
                        [store::BODY_SCHEMA],
                    )
                    .map_err(|err| db_fail(err, "init_schema"))?;
                    conn.execute_batch(store::FACT_DDL)
                        .map_err(|err| db_fail(err, "init_schema"))?;
                }
                if format == 4 {
                    conn.execute_batch(store::HTML_DDL)
                        .map_err(|err| db_fail(err, "init_schema"))?;
                    conn.execute(
                        "INSERT INTO meta(key, value) VALUES ('html_body_schema', ?1)",
                        [store::HTML_BODY_SCHEMA],
                    )
                    .map_err(|err| db_fail(err, "init_schema"))?;
                    conn.execute_batch(store::FACT_DDL)
                        .map_err(|err| db_fail(err, "init_schema"))?;
                }
                if format == 5 {
                    conn.execute_batch(store::PDF_DDL)
                        .map_err(|err| db_fail(err, "init_schema"))?;
                    conn.execute(
                        "INSERT INTO meta(key, value) VALUES ('pdf_body_schema', ?1)",
                        [store::PDF_BODY_SCHEMA],
                    )
                    .map_err(|err| db_fail(err, "init_schema"))?;
                    conn.execute_batch(store::FACT_DDL)
                        .map_err(|err| db_fail(err, "init_schema"))?;
                }
                hooks.stop("version_set", init_point(false, format))?;
                hooks.inject("version_checkpoint", init_point(false, format))?;
            }
        }
        seal_init_stage(&mut hooks, &scratch, conn, format, &vault_id, protection)?;
        Ok((vault_id, recovery_key_text))
    })();
    let (vault_id, recovery_key_text) = match built {
        Ok(pair) => pair,
        Err(fail) => {
            return Err(finish_init_scratch(
                &scratch,
                fail.extra("created_new_vault", json!(false)),
            ));
        }
    };
    // The early check is only a friendly diagnosis. This second check reports
    // a name that appeared while the private directory was being built. The
    // stop is after it, so the atomic publish is what refuses a later name.
    match fs::symlink_metadata(crate::platform::final_directory_entry(path)) {
        Ok(_) => {
            return Err(finish_init_scratch(
                &scratch,
                Fail::new(EXIT_REJECTED, "Rejected", "vault_path_exists")
                    .extra("created_new_vault", json!(false)),
            ));
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(finish_init_scratch(
                &scratch,
                io_fail(err, "init_stat").extra("created_new_vault", json!(false)),
            ));
        }
    }
    if let Err(fail) = hooks.stop("before_dir_publish", init_point(false, format)) {
        return Err(finish_init_scratch(
            &scratch,
            fail.extra("created_new_vault", json!(false)),
        ));
    }
    let mut wrote_key_out = false;
    if let (Some(ref key_out), Some(ref key_text)) = (&recovery_key_out, &recovery_key_text) {
        if let Err(fail) = write_recovery_key_file(key_out, key_text) {
            return Err(finish_init_scratch(
                &scratch,
                fail.extra("created_new_vault", json!(false)),
            ));
        }
        wrote_key_out = true;
    }
    let published = match publish_init_dir(&scratch, path) {
        Ok(dir) => dir,
        Err(fail) => {
            if wrote_key_out {
                if let Some(ref key_out) = recovery_key_out {
                    let _ = fs::remove_file(key_out);
                }
            }
            return Err(finish_init_scratch(&scratch, fail));
        }
    };
    // Rename has succeeded. Later returns are published receipts. Dropping
    // `published` only closes the handle; it does not sync.
    let mut point = init_point(true, format);
    published.checkpoint_identity(&mut point);
    if let Err(fail) = hooks.stop("before_parent_sync", point) {
        return Ok(report_published_init(
            fail, &vault_id, format, protection, magic, path, false,
        ));
    }
    // Explicit sync of the same file renameat2 used. Release it after the
    // call returns. Drop does not sync.
    if let Err(err) = published.sync() {
        drop(published);
        return Ok(report_published_init(
            io_fail(err, "publish_dir_fsync"),
            &vault_id,
            format,
            protection,
            magic,
            path,
            false,
        ));
    }
    drop(published);
    let injected = match hooks.note_inject("publish_dir_fsync", init_point(true, format)) {
        Ok(value) => value,
        Err(fail) => {
            return Ok(report_published_init(
                fail, &vault_id, format, protection, magic, path, true,
            ));
        }
    };
    if injected {
        let Some(action) = hooks.hooks.inject_action else {
            return Ok(report_published_init(
                Fail::new(EXIT_INTEGRITY, "Initialized", "inject_action_required")
                    .extra("during", json!("publish_dir_fsync"))
                    .extra("injected", json!(true)),
                &vault_id,
                format,
                protection,
                magic,
                path,
                true,
            ));
        };
        return Ok(report_published_init(
            directory_witness("publish_dir_fsync", action),
            &vault_id,
            format,
            protection,
            magic,
            path,
            true,
        ));
    }
    // Sync on the rename parent file has returned Ok. A later checkpoint
    // write stays published. directory_durable=false means final durability
    // is unconfirmed. It does not rewrite that Ok.
    match hooks.stop("after_publish", init_point(true, format)) {
        Ok(()) => Ok(init_ready(
            &vault_id,
            format,
            protection,
            magic,
            recovery_key_out.as_deref(),
            recovery_key_text.as_deref().map(String::as_str),
        )),
        Err(fail) => Ok(report_published_init(
            fail, &vault_id, format, protection, magic, path, true,
        )),
    }
}

fn publish_init_dir(scratch: &Path, path: &Path) -> Result<crate::platform::PublishedDir, Fail> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent_file = crate::platform::open_dir_for_publish(parent)
        .map_err(|err| io_fail(err, "init_rename").extra("created_new_vault", json!(false)))?;
    let from = scratch.file_name().ok_or_else(|| {
        io_fail(
            io::Error::new(io::ErrorKind::InvalidInput, "init staging has no file name"),
            "init_rename",
        )
        .extra("created_new_vault", json!(false))
    })?;
    let destination = crate::platform::final_directory_entry(path);
    let to = destination.file_name().ok_or_else(|| {
        io_fail(
            io::Error::new(io::ErrorKind::InvalidInput, "init target has no file name"),
            "init_rename",
        )
        .extra("created_new_vault", json!(false))
    })?;
    crate::platform::rename_dir_noreplace(&parent_file, from, to).map_err(init_rename_failure)?;
    Ok(crate::platform::PublishedDir::hold(parent_file))
}

fn init_rename_failure(err: io::Error) -> Fail {
    match crate::platform::classify_rename_dir(&err) {
        crate::platform::RenameDirClass::Exists => {
            Fail::new(EXIT_REJECTED, "Rejected", "vault_path_exists")
                .extra("created_new_vault", json!(false))
                .extra("during", json!("init_rename"))
                .extra("os_error", json!(err.to_string()))
                .extra("injected", json!(false))
        }
        crate::platform::RenameDirClass::Unavailable => Fail::new(
            EXIT_UNSUPPORTED_FS,
            "Unsupported",
            "rename_noreplace_unavailable",
        )
        .extra("created_new_vault", json!(false))
        .extra("during", json!("init_rename"))
        .extra("os_error", json!(err.to_string()))
        .extra("injected", json!(false)),
        crate::platform::RenameDirClass::NoSpace
        | crate::platform::RenameDirClass::Permission
        | crate::platform::RenameDirClass::Busy
        | crate::platform::RenameDirClass::Invalid
        | crate::platform::RenameDirClass::CrossDevice
        | crate::platform::RenameDirClass::Other => {
            io_fail(err, "init_rename").extra("created_new_vault", json!(false))
        }
    }
}

const STAGING_CLEANUP_REASON: &str = "automatic path deletion is disabled because a path is not ownership; this is the original staging path, and its current location and current owner are unknown";

/// The private directory exists. Failure does not delete that path: a name is
/// not ownership, so a recursive delete could remove a replacement. The receipt
/// says deletion was not attempted and repeats the original path. It does not
/// say that a directory is still there, where it is, or who it belongs to.
/// There is no `Drop` that deletes this directory.
fn finish_init_scratch(scratch: &Path, fail: Fail) -> Fail {
    fail.extra("staging_cleanup", json!("not_attempted"))
        .extra("staging_cleanup_reason", json!(STAGING_CLEANUP_REASON))
        .extra("staging_path", json!(scratch.display().to_string()))
}

fn init_ready(
    vault_id: &str,
    format: u8,
    protection: Option<ProtectionMode>,
    magic: i64,
    recovery_key_out: Option<&Path>,
    recovery_key_text: Option<&str>,
) -> Report {
    let mut body = init_body(vault_id, format, protection, magic);
    if let Some(out) = recovery_key_out {
        body.insert("recovery_key_out".into(), json!(out.display().to_string()));
    } else if let Some(key) = recovery_key_text {
        body.insert("recovery_key".into(), json!(key));
    }
    Report {
        code: EXIT_OK,
        body: Value::Object(body),
    }
}

fn init_body(
    vault_id: &str,
    format: u8,
    protection: Option<ProtectionMode>,
    magic: i64,
) -> Map<String, Value> {
    let mut body = honesty("Initialized");
    body.insert("vault_id".into(), json!(vault_id));
    body.insert("vault_format".into(), json!(format));
    body.insert("created_new_vault".into(), json!(true));
    body.insert(
        "protection".into(),
        json!(if format == 6 {
            protection
                .map(ProtectionMode::as_meta)
                .unwrap_or(crypto::PROTECTION_OS_DISK)
        } else {
            crypto::PROTECTION_SYNTHETIC
        }),
    );
    body.insert(
        "primary_input".into(),
        json!(if format == 6 {
            "local_static_files"
        } else {
            "unanswered"
        }),
    );
    body.insert("capabilities".into(), capabilities_for(i64::from(format)));
    body.insert("platform_limits".into(), platform_limits(Some(magic)));
    body.insert("new_effect".into(), json!(true));
    apply_format_honesty(&mut body, i64::from(format), protection);
    body
}

fn directory_witness(point: &str, action: InjectAction) -> Fail {
    let reason = match action {
        InjectAction::Enospc => "injected_enospc",
        InjectAction::IoError => "injected_io_error",
    };
    Fail::new(EXIT_INTEGRITY, "Initialized", reason)
        .extra("during", json!(point))
        .extra("injected", json!(true))
        .extra("inject_point", json!(point))
        .extra("inject_action", json!(action_name(action)))
        .extra(
            "note",
            json!("injected fault, not a full device and not a failed disk"),
        )
}

/// Published-directory receipt. The rename has already succeeded.
///
/// Extras are copied first. Published facts are written after that, so a
/// failure's `new_effect=false` cannot cover them. Staging-cleanup keys are
/// dropped. `parent_fsync_returned_ok` is true only when `sync_all` on the
/// rename parent file returned `Ok`. `directory_durable=false` means final
/// directory durability is unconfirmed. It does not mean the sync call failed.
/// `output` is the requested path string. It is not updated if that parent is
/// later renamed, and it is not an identity check.
fn report_published_init(
    fail: Fail,
    vault_id: &str,
    format: u8,
    protection: Option<ProtectionMode>,
    magic: i64,
    output: &Path,
    parent_fsync_returned_ok: bool,
) -> Report {
    let mut body = init_body(vault_id, format, protection, magic);
    for (key, value) in fail.extra {
        if matches!(
            key.as_str(),
            "preservation"
                | "staging_cleanup"
                | "staging_cleanup_reason"
                | "staging_path"
                | "output_cleanup"
                | "output_cleanup_reason"
                | "output_staging_path"
        ) {
            continue;
        }
        body.insert(key, value);
    }
    body.insert("outcome".into(), json!("Initialized"));
    body.insert("reason".into(), json!(fail.reason));
    body.insert("published".into(), json!(true));
    body.insert("created_new_vault".into(), json!(true));
    body.insert("new_effect".into(), json!(true));
    body.insert("directory_durable".into(), json!(false));
    body.insert(
        "parent_fsync_returned_ok".into(),
        json!(parent_fsync_returned_ok),
    );
    body.insert("output".into(), json!(output.display().to_string()));
    Report {
        code: EXIT_INTEGRITY,
        body: Value::Object(body),
    }
}

fn init_point(published: bool, format: u8) -> Map<String, Value> {
    map_of(&[
        ("published", json!(published)),
        ("vault_format", json!(format)),
    ])
}

fn unpublished(fail: Fail) -> Fail {
    fail.extra("created_new_vault", json!(false))
        .extra("published", json!(false))
}

fn seal_init_stage(
    hooks: &mut HookRun,
    scratch: &Path,
    conn: Connection,
    format: u8,
    vault_id: &str,
    protection: Option<ProtectionMode>,
) -> Result<(), Fail> {
    let mode = match store::read_journal_mode(&conn) {
        store::SqlAnswer::Value(mode) if mode == "wal" => mode,
        other => return Err(journal_mode_fail(other)),
    };
    hooks.stop("before_checkpoint", init_point(false, format))?;
    if let Some(fail) = injected_checkpoint_row(hooks, format)? {
        return Err(fail);
    }
    let row = match store::read_truncate_checkpoint(&conn) {
        store::SqlAnswer::Value(row) => row,
        other => return Err(checkpoint_read_fail(other)),
    };
    match store::judge_truncate_checkpoint(&mode, row) {
        store::TruncateVerdict::Complete => {}
        store::TruncateVerdict::Busy(row) => {
            return Err(checkpoint_row_fail(row, "checkpoint_busy"))
        }
        store::TruncateVerdict::Abnormal(row) => {
            return Err(checkpoint_row_fail(row, "checkpoint_status_unexpected"));
        }
    }
    hooks
        .inject("writer_close", init_point(false, format))
        .map_err(|fail| fail.extra("during", json!("writer_close")))?;
    close_checked(conn, "writer_close")?;

    hooks.stop("before_main_verify", init_point(false, format))?;
    if format != 1 {
        hooks.stop("version_checkpoint", init_point(false, format))?;
    }
    let verify = open_immutable(&scratch.join("vault.db"))?;
    let verdict =
        read_main_meta(&verify).and_then(|main| compare_main(format, vault_id, protection, &main));
    if let Err(fail) = verdict {
        return Err(prefer_verify_error(verify, fail));
    }
    hooks
        .inject("verify_close", init_point(false, format))
        .map_err(|fail| fail.extra("during", json!("verify_close")))?;
    close_checked(verify, "verify_close")?;
    if format != 1 {
        hooks.inject("version_verify", init_point(false, format))?;
        hooks.stop("before_publish", init_point(false, format))?;
    }
    hooks.stop("before_final_set", init_point(false, format))?;
    let banner_file = if format == 6 {
        PRODUCTION_BANNER_FILE
    } else {
        SYNTHETIC_BANNER_FILE
    };
    require_final_set(scratch, banner_file)?;
    for (stop, during, name) in [
        ("before_sync_vault_db", "sync_vault_db", "vault.db"),
        (
            "before_sync_synthetic_only",
            "sync_synthetic_only",
            banner_file,
        ),
        ("before_sync_writer_lock", "sync_writer_lock", "writer.lock"),
    ] {
        hooks.stop(stop, init_point(false, format))?;
        sync_regular_file(&scratch.join(name), during)?;
    }
    for (stop, during, name) in [
        ("before_sync_objects", "sync_objects", "objects"),
        ("before_sync_staging", "sync_staging", "staging"),
        ("before_sync_journal", "sync_journal", "journal"),
        ("before_sync_control", "sync_control", "control"),
    ] {
        hooks.stop(stop, init_point(false, format))?;
        sync_directory(&scratch.join(name), during)?;
    }
    hooks.stop("before_sync_stage", init_point(false, format))?;
    sync_directory(scratch, "sync_stage")
}

fn journal_mode_fail(answer: store::SqlAnswer<String>) -> Fail {
    match answer {
        store::SqlAnswer::Sqlite(err) => unpublished(db_fail(err, "journal_mode")),
        store::SqlAnswer::Shape(shape) => unpublished(Fail::new(
            EXIT_NOT_PRESERVED,
            "NotPreserved",
            "journal_mode_status_unexpected",
        ))
        .extra("during", json!("journal_mode"))
        .extra("injected", json!(false))
        .extra("journal_mode_shape", json!(shape)),
        store::SqlAnswer::Value(mode) => unpublished(Fail::new(
            EXIT_NOT_PRESERVED,
            "NotPreserved",
            "journal_mode_not_wal",
        ))
        .extra("during", json!("journal_mode"))
        .extra("injected", json!(false))
        .extra("journal_mode", json!(mode)),
    }
}

fn checkpoint_row_fail(row: store::CheckpointRow, reason: &'static str) -> Fail {
    unpublished(Fail::new(EXIT_NOT_PRESERVED, "NotPreserved", reason))
        .extra("during", json!("init_checkpoint"))
        .extra("injected", json!(false))
        .extra("checkpoint_busy", json!(row.busy))
        .extra("checkpoint_log", json!(row.log))
        .extra("checkpoint_checkpointed", json!(row.checkpointed))
}

fn checkpoint_read_fail(answer: store::SqlAnswer<store::CheckpointRow>) -> Fail {
    match answer {
        store::SqlAnswer::Sqlite(err) => unpublished(db_fail(err, "init_checkpoint")),
        store::SqlAnswer::Shape(shape) => unpublished(Fail::new(
            EXIT_NOT_PRESERVED,
            "NotPreserved",
            "checkpoint_status_unexpected",
        ))
        .extra("during", json!("init_checkpoint"))
        .extra("injected", json!(false))
        .extra("checkpoint_shape", json!(shape)),
        store::SqlAnswer::Value(row) => checkpoint_row_fail(row, "checkpoint_status_unexpected"),
    }
}

/// The row is chosen here so the judge runs on a non-success TRUNCATE shape.
/// It is not a row SQLite returned.
fn injected_checkpoint_row(hooks: &mut HookRun, format: u8) -> Result<Option<Fail>, Fail> {
    if !hooks.note_inject("checkpoint_unexpected", init_point(false, format))? {
        return Ok(None);
    }
    let row = store::CheckpointRow {
        busy: 0,
        log: 1,
        checkpointed: 0,
    };
    let fail = match store::judge_truncate_checkpoint("wal", row) {
        store::TruncateVerdict::Abnormal(row) => {
            checkpoint_row_fail(row, "checkpoint_status_unexpected")
        }
        store::TruncateVerdict::Busy(row) => checkpoint_row_fail(row, "checkpoint_busy"),
        store::TruncateVerdict::Complete => {
            return Err(Fail::new(
                EXIT_USAGE,
                "Usage",
                "checkpoint_injection_not_abnormal",
            ));
        }
    };
    Ok(Some(
        fail.extra("injected", json!(true))
            .extra("inject_point", json!("checkpoint_unexpected"))
            .extra(
                "note",
                json!("injected checkpoint status row, not a return from SQLite"),
            ),
    ))
}

/// `Connection::close` reports the first `sqlite3_close` result. On failure the
/// connection is returned and dropped; that later drop is not a second success.
fn close_checked(conn: Connection, during: &'static str) -> Result<(), Fail> {
    match conn.close() {
        Ok(()) => Ok(()),
        Err((conn, err)) => {
            drop(conn);
            Err(unpublished(db_fail(err, during)))
        }
    }
}

fn prefer_verify_error(conn: Connection, main: Fail) -> Fail {
    match conn.close() {
        Ok(()) => main,
        Err((conn, err)) => {
            drop(conn);
            main.extra("verify_close_error", json!(err.to_string()))
        }
    }
}

fn open_immutable(db: &Path) -> Result<Connection, Fail> {
    let uri = readonly_uri(db)?;
    Connection::open_with_flags(
        &uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|_| {
        unpublished(Fail::new(
            EXIT_DAMAGED,
            "ReadOnlyDamaged",
            "sqlite_unreadable",
        ))
        .extra("during", json!("init_verify"))
    })
}

struct MainMeta {
    version: i64,
    values: Vec<(&'static str, Option<String>)>,
}

fn read_main_meta(conn: &Connection) -> Result<MainMeta, Fail> {
    let version =
        store::user_version(conn).map_err(|_| verify_damaged("user_version_unreadable"))?;
    let mut values = Vec::new();
    for key in [
        "schema_version",
        "vault_format",
        "vault_id",
        "synthetic_only",
        "disposable",
        "protection",
        "primary_input",
        "slice",
        "body_schema",
        "html_body_schema",
        "pdf_body_schema",
        "real_body_schema",
    ] {
        let value = store::meta(conn, key).map_err(|_| verify_damaged("meta_unreadable"))?;
        values.push((key, value));
    }
    Ok(MainMeta { version, values })
}

fn verify_damaged(reason: &'static str) -> Fail {
    unpublished(Fail::new(EXIT_DAMAGED, "ReadOnlyDamaged", reason))
        .extra("during", json!("init_verify"))
}

fn meta_value<'a>(values: &'a [(&'static str, Option<String>)], key: &str) -> Option<&'a str> {
    values
        .iter()
        .find(|(name, _)| *name == key)
        .and_then(|(_, value)| value.as_deref())
}

fn compare_main(
    format: u8,
    vault_id: &str,
    protection: Option<ProtectionMode>,
    main: &MainMeta,
) -> Result<(), Fail> {
    let schema = meta_value(&main.values, "schema_version");
    let companion = meta_value(&main.values, "vault_format");
    let format_text = format.to_string();
    let format_ok = format == 1 || companion == Some(format_text.as_str());
    if main.version != i64::from(format) || schema != Some("1") || !format_ok {
        return Err(unpublished(Fail::new(
            EXIT_VERSION,
            "VersionUnsupported",
            "version_not_in_main_db",
        ))
        .extra("during", json!("init_verify"))
        .extra("schema_version_found", json!(main.version))
        .extra("vault_format_seen", json!(companion)));
    }
    let expected_meta: [(&str, &str); 6] = if format == 6 {
        [
            ("vault_id", vault_id),
            ("synthetic_only", "false"),
            ("disposable", "false"),
            (
                "protection",
                protection
                    .map(ProtectionMode::as_meta)
                    .unwrap_or(crypto::PROTECTION_OS_DISK),
            ),
            ("primary_input", "local_static_files"),
            ("slice", "M4-real"),
        ]
    } else {
        [
            ("vault_id", vault_id),
            ("synthetic_only", "true"),
            ("disposable", "true"),
            ("protection", crypto::PROTECTION_SYNTHETIC),
            ("primary_input", "unanswered"),
            ("slice", "T1"),
        ]
    };
    for (key, expected) in expected_meta {
        let seen = meta_value(&main.values, key);
        if seen == Some(expected) {
            continue;
        }
        let reason = if key == "vault_id" {
            "vault_id_mismatch"
        } else {
            "meta_mismatch"
        };
        return Err(
            unpublished(Fail::new(EXIT_NOT_PRESERVED, "NotPreserved", reason))
                .extra("during", json!("init_verify"))
                .extra("meta_key", json!(key))
                .extra("meta_seen", json!(seen)),
        );
    }
    if format == 3 {
        let seen = meta_value(&main.values, "body_schema");
        if seen != Some(store::BODY_SCHEMA) {
            return Err(unpublished(Fail::new(
                EXIT_NOT_PRESERVED,
                "NotPreserved",
                "body_schema_mismatch",
            ))
            .extra("during", json!("init_verify"))
            .extra("meta_key", json!("body_schema"))
            .extra("meta_seen", json!(seen)));
        }
    }
    if format == 4 {
        let plain = meta_value(&main.values, "body_schema");
        if plain.is_some() {
            return Err(unpublished(Fail::new(
                EXIT_NOT_PRESERVED,
                "NotPreserved",
                "body_schema_mismatch",
            ))
            .extra("during", json!("init_verify"))
            .extra("meta_key", json!("body_schema"))
            .extra("meta_seen", json!(plain)));
        }
        let seen = meta_value(&main.values, "html_body_schema");
        if seen != Some(store::HTML_BODY_SCHEMA) {
            return Err(unpublished(Fail::new(
                EXIT_NOT_PRESERVED,
                "NotPreserved",
                "html_body_schema_mismatch",
            ))
            .extra("during", json!("init_verify"))
            .extra("meta_key", json!("html_body_schema"))
            .extra("meta_seen", json!(seen)));
        }
    }
    if format == 5 {
        let plain = meta_value(&main.values, "body_schema");
        if plain.is_some() {
            return Err(unpublished(Fail::new(
                EXIT_NOT_PRESERVED,
                "NotPreserved",
                "body_schema_mismatch",
            ))
            .extra("during", json!("init_verify"))
            .extra("meta_key", json!("body_schema"))
            .extra("meta_seen", json!(plain)));
        }
        let seen = meta_value(&main.values, "pdf_body_schema");
        if seen != Some(store::PDF_BODY_SCHEMA) {
            return Err(unpublished(Fail::new(
                EXIT_NOT_PRESERVED,
                "NotPreserved",
                "pdf_body_schema_mismatch",
            ))
            .extra("during", json!("init_verify"))
            .extra("meta_key", json!("pdf_body_schema"))
            .extra("meta_seen", json!(seen)));
        }
    }
    if format == 6 {
        let seen = meta_value(&main.values, "real_body_schema");
        if seen != Some(store::REAL_BODY_SCHEMA) {
            return Err(unpublished(Fail::new(
                EXIT_NOT_PRESERVED,
                "NotPreserved",
                "real_body_schema_mismatch",
            ))
            .extra("during", json!("init_verify"))
            .extra("meta_key", json!("real_body_schema"))
            .extra("meta_seen", json!(seen)));
        }
    }
    Ok(())
}

fn require_final_set(scratch: &Path, banner_file: &str) -> Result<(), Fail> {
    let mut seen = Vec::new();
    for entry in fs::read_dir(scratch).map_err(|err| unpublished(io_fail(err, "final_set")))? {
        let entry = entry.map_err(|err| unpublished(io_fail(err, "final_set")))?;
        seen.push(entry.file_name().to_string_lossy().into_owned());
    }
    seen.sort();
    let expected = [
        banner_file,
        "control",
        "journal",
        "objects",
        "staging",
        "vault.db",
        "writer.lock",
    ];
    let mut unexpected: Vec<String> = seen
        .iter()
        .filter(|name| !expected.contains(&name.as_str()))
        .cloned()
        .collect();
    let missing: Vec<String> = expected
        .iter()
        .filter(|name| !seen.iter().any(|got| got == *name))
        .map(|name| (*name).to_string())
        .collect();
    for name in [banner_file, "vault.db", "writer.lock"] {
        if missing.iter().any(|item| item == name) {
            continue;
        }
        let meta = fs::symlink_metadata(scratch.join(name))
            .map_err(|err| unpublished(io_fail(err, "final_set")))?;
        if !meta.file_type().is_file() {
            unexpected.push(format!("{name}:not_a_file"));
        }
    }
    for name in ["objects", "staging", "journal", "control"] {
        if missing.iter().any(|item| item == name) {
            continue;
        }
        let path = scratch.join(name);
        let meta =
            fs::symlink_metadata(&path).map_err(|err| unpublished(io_fail(err, "final_set")))?;
        if !meta.file_type().is_dir() {
            unexpected.push(format!("{name}:not_a_directory"));
            continue;
        }
        let mut nested = Vec::new();
        for entry in fs::read_dir(&path).map_err(|err| unpublished(io_fail(err, "final_set")))? {
            let entry = entry.map_err(|err| unpublished(io_fail(err, "final_set")))?;
            nested.push(entry.file_name().to_string_lossy().into_owned());
        }
        nested.sort();
        for child in nested {
            unexpected.push(format!("{name}/{child}"));
        }
    }
    if unexpected.is_empty() && missing.is_empty() {
        return Ok(());
    }
    Err(unpublished(Fail::new(
        EXIT_NOT_PRESERVED,
        "NotPreserved",
        "stage_set_mismatch",
    ))
    .extra("during", json!("final_set"))
    .extra("injected", json!(false))
    .extra("unexpected", json!(unexpected))
    .extra("missing", json!(missing)))
}

fn sync_regular_file(path: &Path, during: &'static str) -> Result<(), Fail> {
    crate::platform::sync_file(path).map_err(|err| unpublished(io_fail(err, during)))
}

fn sync_directory(path: &Path, during: &'static str) -> Result<(), Fail> {
    fsutil::fsync_dir(path).map_err(|err| unpublished(io_fail(err, during)))
}

pub fn open_vault(path: &Path, auth: AuthInput) -> Report {
    reopen(path, &auth)
}

pub fn verify_vault(path: &Path, auth: AuthInput) -> Report {
    reopen(path, &auth)
}

pub fn recover_vault(path: &Path, auth: AuthInput) -> Report {
    reopen(path, &auth)
}

fn reopen(path: &Path, auth: &AuthInput) -> Report {
    match reopen_inner(path, auth) {
        Ok(report) => report,
        Err(fail) => demote_unscoped(fail).into_report(),
    }
}

fn reopen_inner(path: &Path, auth: &AuthInput) -> Result<Report, Fail> {
    let session = open_session_with_auth(path, auth)?;
    let notices = journal::clean_temps(&session.root);
    let reconciled = journal::reconcile_with_cipher(&session.root, &session.conn, &session.cipher)?;
    let decision_misses =
        decide::reconcile_decision_journals(&session.root, &session.conn, &session.cipher)?;
    let fragment_misses =
        decide::reconcile_fragment_journals(&session.root, &session.conn, &session.cipher)?;
    let mut inspection = crate::inspect::report(
        &session.root,
        &session.conn,
        session.magic,
        &session.cipher,
        session.protection,
    )?;
    for notice in notices {
        attach_notice(
            &mut inspection,
            notice.code,
            notice.during,
            &notice.os_error,
        );
    }
    let mut label_misses = reconciled.misses;
    label_misses.extend(decision_misses);
    label_misses.extend(fragment_misses);
    apply_label_misses(&mut inspection, &label_misses);
    if let Err(err) = store::checkpoint(&session.conn) {
        attach_notice(
            &mut inspection,
            "checkpoint_failed",
            "checkpoint",
            &err.to_string(),
        );
    }
    Ok(inspection)
}

pub struct AnnotateRequest {
    pub vault: PathBuf,
    pub source_id: String,
    pub vendor: Option<String>,
    pub plan_name: Option<String>,
    pub account_label: Option<String>,
    pub billing_cycle: Option<String>,
    pub category: Option<String>,
    pub bill_date: Option<String>,
    pub notes: Option<String>,
    pub asset_kind: Option<String>,
    pub warranty_end: Option<String>,
    pub license_key: Option<String>,
    pub license_scope: Option<String>,
    pub reimburse_status: Option<String>,
    pub subscription_id: Option<String>,
    pub is_addon_or_prorated: Option<bool>,
    pub auth: AuthInput,
}

pub fn annotate_source(req: AnnotateRequest) -> Report {
    match annotate_inner(req) {
        Ok(report) => report,
        Err(fail) => note_uncommitted(fail).into_report(),
    }
}

fn annotate_inner(req: AnnotateRequest) -> Result<Report, Fail> {
    if !is_prefixed_id(&req.source_id, "src_") {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_id"));
    }
    if let Some(ref cycle) = req.billing_cycle {
        if !matches!(
            cycle.as_str(),
            "monthly"
                | "yearly"
                | "quarterly"
                | "weekly"
                | "semi_annual"
                | "biennial"
                | "custom"
                | "one_time"
                | "unknown"
        ) {
            return Err(Fail::new(EXIT_USAGE, "Usage", "bad_billing_cycle"));
        }
    }
    if let Some(ref kind) = req.asset_kind {
        if !matches!(
            kind.as_str(),
            "subscription" | "license" | "hardware" | "reimbursable" | "general"
        ) {
            return Err(Fail::new(EXIT_USAGE, "Usage", "bad_asset_kind"));
        }
    }
    if let Some(ref reimb) = req.reimburse_status {
        if !matches!(
            reimb.as_str(),
            "none" | "pending" | "submitted" | "reimbursed"
        ) {
            return Err(Fail::new(EXIT_USAGE, "Usage", "bad_reimburse_status"));
        }
    }
    if let Some(ref date) = req.bill_date {
        let trimmed = date.trim();
        if !trimmed.is_empty() && crate::real_extract::parse_date_token(trimmed).is_none() {
            return Err(Fail::new(EXIT_USAGE, "Usage", "bad_bill_date"));
        }
    }
    if let Some(ref date) = req.warranty_end {
        let trimmed = date.trim();
        if !trimmed.is_empty() && crate::real_extract::parse_date_token(trimmed).is_none() {
            return Err(Fail::new(EXIT_USAGE, "Usage", "bad_warranty_end"));
        }
    }
    let session = open_real_session(&req.vault, &req.auth)?;
    let _source = store::source_by_id_with_cipher(&session.conn, &req.source_id, &session.cipher)
        .map_err(|err| unseen_db(err, "source_lookup"))?
        .ok_or_else(|| {
            Fail::new(EXIT_REJECTED, "Rejected", "unknown_source").extra("new_effect", json!(false))
        })?;
    let existing =
        store::get_annotation_with_cipher(&session.conn, &req.source_id, &session.cipher)
            .map_err(|err| unseen_db(err, "annotation_lookup"))?
            .unwrap_or_else(|| store::SourceAnnotation {
                source_id: req.source_id.clone(),
                billing_cycle: "unknown".into(),
                asset_kind: "general".into(),
                reimburse_status: "none".into(),
                ..Default::default()
            });

    let clean_opt = |incoming: Option<String>, current: Option<String>| -> Option<String> {
        match incoming {
            Some(v) => {
                let t = v.trim().to_string();
                if t.is_empty() {
                    None
                } else {
                    Some(t)
                }
            }
            None => current,
        }
    };
    let clean_date = |incoming: Option<String>, current: Option<String>| -> Option<String> {
        match incoming {
            Some(v) => {
                let t = v.trim();
                if t.is_empty() {
                    None
                } else {
                    crate::real_extract::parse_date_token(t)
                }
            }
            None => current,
        }
    };

    let updated = store::SourceAnnotation {
        source_id: req.source_id.clone(),
        vendor: clean_opt(req.vendor, existing.vendor),
        plan_name: clean_opt(req.plan_name, existing.plan_name),
        account_label: clean_opt(req.account_label, existing.account_label),
        billing_cycle: req.billing_cycle.unwrap_or(existing.billing_cycle),
        category: clean_opt(req.category, existing.category),
        bill_date: clean_date(req.bill_date, existing.bill_date),
        notes: clean_opt(req.notes, existing.notes),
        user_edited: true,
        updated_at: now_ms(),
        asset_kind: req.asset_kind.unwrap_or(existing.asset_kind),
        warranty_end: clean_date(req.warranty_end, existing.warranty_end),
        license_key: clean_opt(req.license_key, existing.license_key),
        license_scope: clean_opt(req.license_scope, existing.license_scope),
        reimburse_status: req.reimburse_status.unwrap_or(existing.reimburse_status),
        subscription_id: clean_opt(req.subscription_id, existing.subscription_id),
        is_addon_or_prorated: req
            .is_addon_or_prorated
            .unwrap_or(existing.is_addon_or_prorated),
    };
    let tx = session
        .conn
        .unchecked_transaction()
        .map_err(|err| db_fail(err, "annotate_begin"))?;
    store::upsert_annotation_with_cipher(&tx, &updated, &session.cipher)
        .map_err(|err| db_fail(err, "upsert_annotation"))?;
    tx.commit().map_err(|err| db_fail(err, "annotate_commit"))?;
    let _ = store::checkpoint(&session.conn);

    let mut body = honesty("Annotated");
    body.insert("slice".into(), json!("M4-real"));
    body.insert("source_id".into(), json!(updated.source_id));
    body.insert(
        "annotation".into(),
        json!({
            "source_id": updated.source_id,
            "vendor": updated.vendor,
            "plan_name": updated.plan_name,
            "account_label": updated.account_label,
            "billing_cycle": updated.billing_cycle,
            "category": updated.category,
            "bill_date": updated.bill_date,
            "notes": updated.notes,
            "asset_kind": updated.asset_kind,
            "warranty_end": updated.warranty_end,
            "license_scope": updated.license_scope,
            "has_license_key": updated.license_key.is_some(),
            "reimburse_status": updated.reimburse_status,
            "user_edited": updated.user_edited,
            "updated_at": updated.updated_at,
        }),
    );
    body.insert("new_effect".into(), json!(true));
    apply_format_honesty(&mut body, session.vault_format, session.protection);
    Ok(Report {
        code: EXIT_OK,
        body: Value::Object(body),
    })
}

pub(crate) struct UnlockedVault {
    pub vault_id: String,
    pub vault_format: i64,
    pub protection: Option<ProtectionMode>,
    pub cipher: VaultCipher,
}

pub(crate) fn unlock_vault_session(path: &Path, auth: &AuthInput) -> Result<UnlockedVault, Fail> {
    let session = open_real_session(path, auth)?;
    let vault_id = store::meta(&session.conn, "vault_id")
        .map_err(|err| unseen_db(err, "vault_id"))?
        .unwrap_or_default();
    Ok(UnlockedVault {
        vault_id,
        vault_format: session.vault_format,
        protection: session.protection,
        cipher: session.cipher,
    })
}

pub(crate) const REAL_TEXT_RULES_VERSION: &str = "real-text-bilingual-2";
pub(crate) const REAL_XML_RULES_VERSION: &str = "real-fapiao-xml-1";
const MAX_REAL_TEXT_BYTES: u64 = 8 * 1024 * 1024;
const MAX_FAPIAO_XML_BYTES: u64 = 4 * 1024 * 1024;

pub(crate) fn has_pdf_magic(bytes: &[u8]) -> bool {
    let rest = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let start = rest
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(rest.len());
    rest[start..].starts_with(b"%PDF-")
}

#[derive(Clone, Debug)]
pub(crate) struct WorkspaceExtractionInfo {
    pub extractor: String,
    pub rules_version: String,
    pub run_status: String,
    pub detail: Value,
    pub outdated_rules: bool,
}

pub(crate) struct WorkspaceRawData {
    pub sources: Vec<Value>,
    pub occurrences: Vec<Value>,
    pub facts: Vec<Value>,
    pub candidates: Vec<Value>,
    pub annotations: Vec<store::SourceAnnotation>,
    pub subscriptions: Vec<(store::SubscriptionRow, Vec<store::PricePhaseRow>)>,
    pub preferences: store::VaultPreferences,
    pub mail_provenance: std::collections::BTreeMap<String, (String, Option<String>)>,
    pub extractions: std::collections::BTreeMap<String, WorkspaceExtractionInfo>,
    pub alerts: Vec<Value>,
}

fn looks_extractable_source(media_type: &str, display_name: &str) -> bool {
    if display_name.starts_with("自录-") {
        return false;
    }
    let base = media_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if matches!(
        base.as_str(),
        "application/pdf"
            | "text/html"
            | "message/rfc822"
            | "multipart/related"
            | "text/csv"
            | "application/xml"
            | "text/xml"
            | "text/plain"
            | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    ) {
        return true;
    }
    let low = display_name.to_ascii_lowercase();
    [
        ".pdf", ".html", ".htm", ".eml", ".mhtml", ".mht", ".csv", ".xlsx", ".xml", ".txt",
    ]
    .iter()
    .any(|ext| low.ends_with(ext))
}

fn compute_run_outdated(
    extractor: &str,
    rules_version: &str,
    detail: &Value,
    source_candidates: &[Value],
) -> bool {
    match extractor {
        "subvault-csv" => rules_version != csv_ingest::statement::REAL_CSV_RULES_VERSION,
        "subvault-pdf" => {
            rules_version != crate::real_extract::REAL_RULES_VERSION
                && detail.get("extracted_chars").is_none()
        }
        "subvault-html" => {
            if rules_version == crate::real_extract::REAL_HTML_RULES_VERSION {
                return false;
            }
            if matches!(
                rules_version,
                "real-html-bilingual-1" | "real-html-bilingual-2"
            ) {
                return true;
            }
            if source_candidates.iter().any(|c| {
                c["locator"]["rules_version"].as_str()
                    == Some(crate::real_extract::REAL_HTML_RULES_VERSION)
                    || c["locator"]["display_version"].as_str()
                        == Some(crate::real_extract::REAL_HTML_RULES_VERSION)
            }) {
                return false;
            }
            if source_candidates.iter().any(|c| {
                matches!(
                    c["locator"]["rules_version"].as_str(),
                    Some("real-html-bilingual-1" | "real-html-bilingual-2")
                ) || matches!(
                    c["locator"]["display_version"].as_str(),
                    Some("real-html-bilingual-1" | "real-html-bilingual-2")
                )
            }) {
                return true;
            }
            let status = detail["extraction"].as_str().unwrap_or("");
            let reason = detail["reason"].as_str();
            status == "no_match"
                && !matches!(
                    reason,
                    Some(
                        "webmail_shell_iframe_only"
                            | "email_has_pdf_attachment"
                            | "credit_note_total"
                            | "unjudged_order_total"
                    )
                )
        }
        "subvault-fragment" => true,
        "subvault-text" => rules_version != REAL_TEXT_RULES_VERSION,
        "subvault-ocr" => rules_version != crate::real_extract::REAL_OCR_RULES_VERSION,
        "subvault-xml" => rules_version != REAL_XML_RULES_VERSION,
        _ => false,
    }
}

/// Single-connection read-only loader for the local workbench snapshot.
/// Opens the vault once, batches facts/decisions/candidates, and avoids redundant
/// full-disk decryption/hashing on routine UI refreshes (`verify_objects = false`).
pub(crate) fn read_workspace_data(
    path: &Path,
    auth: &AuthInput,
    verify_objects: bool,
) -> Result<WorkspaceRawData, Fail> {
    let (conn, version, protection, cipher) = open_readonly_unlocked(path, auth)?;
    let source_rows = store::list_sources_with_cipher(&conn, &cipher)
        .map_err(|err| unseen_db(err, "list_sources"))?;
    let object_rows = store::list_objects_with_cipher(&conn, &cipher)
        .map_err(|err| unseen_db(err, "list_objects"))?;
    let occurrence_rows = store::list_occurrences_with_cipher(&conn, &cipher)
        .map_err(|err| unseen_db(err, "list_occurrences"))?;
    let annotations = store::list_annotations_with_cipher(&conn, &cipher)
        .map_err(|err| unseen_db(err, "list_annotations"))?;
    let subscriptions = store::list_subscriptions_with_cipher(&conn, &cipher)
        .map_err(|err| unseen_db(err, "list_subscriptions"))?;
    let preferences = store::get_preferences_with_cipher(&conn, &cipher)
        .map_err(|err| unseen_db(err, "get_preferences"))?;
    let mail_provenance = store::list_mail_source_provenance_with_cipher(&conn, &cipher)
        .map_err(|err| unseen_db(err, "list_mail_provenance"))?;

    let obj_relpaths: std::collections::BTreeMap<&str, &str> = object_rows
        .iter()
        .map(|o| (o.object_id.as_str(), o.relpath.as_str()))
        .collect();

    let mut alerts: Vec<Value> = Vec::new();
    let mut checked_objects: std::collections::BTreeMap<String, Option<bool>> =
        std::collections::BTreeMap::new();
    let mut sources = Vec::with_capacity(source_rows.len());

    for src in &source_rows {
        let intact_opt = if let Some(&cached) = checked_objects.get(&src.object_id) {
            cached
        } else if verify_objects {
            let f = facts::object_facts_with_cipher(
                path,
                &src.object_id,
                obj_relpaths.get(src.object_id.as_str()).copied(),
                &src.content_sha256,
                src.byte_length,
                &cipher,
            );
            let res = if let Some(message) = &f.io_error {
                alerts.push(json!({
                    "code": "object_unreadable",
                    "source_id": src.source_id,
                    "object_id": src.object_id,
                    "during": "hash_object",
                    "os_error": message,
                }));
                None
            } else if f.id_rejected {
                alerts.push(json!({"code": "object_id_rejected", "source_id": src.source_id, "object_id": src.object_id}));
                Some(false)
            } else if f.missing {
                alerts.push(json!({"code": "object_missing", "source_id": src.source_id, "object_id": src.object_id}));
                Some(false)
            } else if f.auth_error.is_some() {
                alerts.push(json!({"code": "ciphertext_auth_failed", "source_id": src.source_id, "object_id": src.object_id, "detail": f.auth_error}));
                Some(false)
            } else if !f.hash_matches || !f.length_matches {
                alerts.push(json!({"code": "hash_mismatch", "source_id": src.source_id, "object_id": src.object_id}));
                Some(false)
            } else {
                Some(true)
            };
            checked_objects.insert(src.object_id.clone(), res);
            res
        } else {
            let res = match canonical_object_relpath(&src.object_id) {
                None => {
                    alerts.push(json!({"code": "object_id_rejected", "source_id": src.source_id, "object_id": src.object_id}));
                    Some(false)
                }
                Some(relpath) => match fs::metadata(path.join(&relpath)) {
                    Ok(meta) if meta.is_file() => Some(true),
                    Ok(_) => {
                        alerts.push(json!({"code": "object_missing", "source_id": src.source_id, "object_id": src.object_id}));
                        Some(false)
                    }
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {
                        alerts.push(json!({"code": "object_missing", "source_id": src.source_id, "object_id": src.object_id}));
                        Some(false)
                    }
                    Err(err) => {
                        alerts.push(json!({
                            "code": "object_unreadable",
                            "source_id": src.source_id,
                            "object_id": src.object_id,
                            "os_error": err.to_string(),
                        }));
                        None
                    }
                },
            };
            checked_objects.insert(src.object_id.clone(), res);
            res
        };

        let intact_val = match intact_opt {
            Some(b) => json!(b),
            None => Value::Null,
        };
        sources.push(json!({
            "source_id": src.source_id,
            "object_id": src.object_id,
            "content_sha256": src.content_sha256,
            "byte_length": src.byte_length,
            "media_type": src.media_type,
            "user_marker": src.user_marker,
            "object_intact": intact_val,
        }));
    }

    let mut first_display_by_source: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    let occurrences: Vec<Value> = occurrence_rows
        .into_iter()
        .map(|row| {
            first_display_by_source
                .entry(row.source_id.clone())
                .or_insert_with(|| row.display_name.clone());
            json!({
                "occurrence_id": row.occurrence_id,
                "source_id": row.source_id,
                "command_id": row.command_id,
                "batch_id": row.batch_id,
                "display_name": row.display_name,
                "external_path": row.external_path,
                "storage_reused": row.storage_reused,
                "recorded_at": row.recorded_at,
            })
        })
        .collect();

    let facts = if version >= 3 {
        let (_, body) = decide::read_facts(&conn, version, None, None, &cipher, protection)?;
        body["facts"].as_array().cloned().unwrap_or_default()
    } else {
        match decide::read_facts(&conn, version, None, None, &cipher, protection) {
            Ok((_, body)) => body["facts"].as_array().cloned().unwrap_or_default(),
            Err(_) => Vec::new(),
        }
    };

    // Latest static extraction run (excluding `subvault-manual`) per source_id & source_version_id
    let mut latest_static_run_by_sv: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    let mut latest_extraction_raw: std::collections::BTreeMap<
        String,
        (String, String, String, Value),
    > = std::collections::BTreeMap::new();

    if store::table_exists(&conn, "extraction_runs").unwrap_or(false)
        && store::table_exists(&conn, "extraction_attempts").unwrap_or(false)
    {
        let mut r_stmt = conn
            .prepare(
                "SELECT r.run_id, r.source_id, r.source_version_id, r.extractor, r.rules_version, \
                 r.status, a.attempt_id, a.detail_json \
                 FROM extraction_runs r \
                 LEFT JOIN extraction_attempts a ON a.run_id = r.run_id \
                   AND a.attempt_no = (SELECT MAX(a2.attempt_no) FROM extraction_attempts a2 WHERE a2.run_id = r.run_id) \
                 WHERE r.extractor != 'subvault-manual' \
                 ORDER BY r.rowid DESC",
            )
            .map_err(|err| unseen_db(err, "extraction_runs"))?;
        let r_rows = r_stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                ))
            })
            .map_err(|err| unseen_db(err, "extraction_runs"))?;
        for r_row in r_rows {
            let (run_id, source_id, sv_id, extractor, rules_version, status, att_id, enc_detail) =
                r_row.map_err(|err| unseen_db(err, "extraction_runs"))?;
            if status == "succeeded" {
                latest_static_run_by_sv
                    .entry(sv_id)
                    .or_insert_with(|| run_id.clone());
            }
            latest_extraction_raw.entry(source_id).or_insert_with(|| {
                let detail = match (att_id, enc_detail) {
                    (Some(aid), Some(enc)) => cipher
                        .decrypt_field("extraction_attempts", &aid, "detail_json", &enc)
                        .ok()
                        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                        .unwrap_or_else(|| json!({})),
                    _ => json!({}),
                };
                (extractor, rules_version, status, detail)
            });
        }
    }

    let mut candidates = Vec::new();
    let mut cands_by_source_tmp: std::collections::BTreeMap<String, Vec<Value>> =
        std::collections::BTreeMap::new();
    if store::table_exists(&conn, "candidates").unwrap_or(false) {
        let mut stmt = conn
            .prepare(
                "SELECT c.candidate_id, c.run_id, c.attempt_id, c.ordinal, c.kind, c.usable, \
                 c.excerpt, c.value_json, c.locator_json, c.adopted, sv.source_id, sv.object_id, \
                 sv.content_sha256, sv.role, sv.eml, r.status, sv.source_version_id, r.extractor \
                 FROM candidates c \
                 JOIN source_versions sv ON sv.source_version_id = c.source_version_id \
                 JOIN extraction_runs r ON r.run_id = c.run_id \
                 ORDER BY sv.source_id, c.ordinal",
            )
            .map_err(|err| unseen_db(err, "candidates"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?,
                    row.get::<_, i64>(9)?,
                    row.get::<_, String>(10)?,
                    row.get::<_, String>(11)?,
                    row.get::<_, String>(12)?,
                    row.get::<_, String>(13)?,
                    row.get::<_, i64>(14)?,
                    row.get::<_, String>(15)?,
                    row.get::<_, String>(16)?,
                    row.get::<_, String>(17)?,
                ))
            })
            .map_err(|err| unseen_db(err, "candidates"))?;
        for row in rows {
            let row = row.map_err(|err| unseen_db(err, "candidates"))?;
            if checked_objects.get(&row.11).copied().flatten() == Some(false) {
                continue;
            }
            // Select candidates from the latest succeeded static extraction_runs row per source_version_id
            if row.17 == "subvault-manual" {
                continue;
            }
            if let Some(latest_run_id) = latest_static_run_by_sv.get(&row.16) {
                if &row.1 != latest_run_id {
                    continue;
                }
            } else if row.15 != "succeeded" {
                continue;
            }
            let plain_sv_hash = cipher
                .decrypt_field("source_versions", &row.16, "content_sha256", &row.12)
                .map_err(|err| {
                    crate::model::cipher_tamper_fail(err, "candidates")
                        .extra("source_version_id", json!(row.16))
                })?;
            let plain_excerpt = cipher
                .decrypt_field("candidates", &row.0, "excerpt", &row.6)
                .map_err(|err| {
                    crate::model::cipher_tamper_fail(err, "candidates")
                        .extra("candidate_id", json!(row.0))
                })?;
            let plain_value_str = cipher
                .decrypt_field("candidates", &row.0, "value_json", &row.7)
                .map_err(|err| {
                    crate::model::cipher_tamper_fail(err, "candidates")
                        .extra("candidate_id", json!(row.0))
                })?;
            let plain_locator_str = cipher
                .decrypt_field("candidates", &row.0, "locator_json", &row.8)
                .map_err(|err| {
                    crate::model::cipher_tamper_fail(err, "candidates")
                        .extra("candidate_id", json!(row.0))
                })?;
            let Ok(value) = serde_json::from_str::<Value>(&plain_value_str) else {
                continue;
            };
            let Ok(locator) = serde_json::from_str::<Value>(&plain_locator_str) else {
                continue;
            };
            let mut item = json!({
                "candidate_id": row.0,
                "run_id": row.1,
                "attempt_id": row.2,
                "ordinal": row.3,
                "kind": row.4,
                "usable": row.5 == 1,
                "excerpt": plain_excerpt,
                "value": value,
                "locator": locator,
                "adopted": row.9 == 1,
                "source_id": row.10,
                "object_id": row.11,
                "content_sha256": plain_sv_hash,
                "role": row.13,
                "eml": if row.14 == 0 { Value::Null } else { json!(true) },
                "run_status": row.15,
            });
            if let Some(display) = item
                .get("locator")
                .and_then(|loc| loc.get("display_excerpt"))
                .cloned()
            {
                if let Some(map) = item.as_object_mut() {
                    map.insert("display_excerpt".into(), display);
                }
            }
            cands_by_source_tmp
                .entry(row.10.clone())
                .or_default()
                .push(item.clone());
            candidates.push(item);
        }
    }

    let mut human_fact_sources: std::collections::BTreeSet<String> =
        std::collections::BTreeSet::new();
    for fact in &facts {
        if let Some(sid) = fact["source_id"].as_str() {
            if fact["decisions"].as_array().is_some_and(|ds| {
                ds.iter()
                    .any(|d| d["kind"].as_str() == Some("human_record"))
            }) {
                human_fact_sources.insert(sid.to_string());
            }
        }
    }

    let mut extractions: std::collections::BTreeMap<String, WorkspaceExtractionInfo> =
        std::collections::BTreeMap::new();
    for src in &source_rows {
        let sid = &src.source_id;
        if let Some((extractor, rules_version, run_status, detail)) =
            latest_extraction_raw.remove(sid)
        {
            let src_cands = cands_by_source_tmp
                .get(sid)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let outdated_rules =
                compute_run_outdated(&extractor, &rules_version, &detail, src_cands);
            extractions.insert(
                sid.clone(),
                WorkspaceExtractionInfo {
                    extractor,
                    rules_version,
                    run_status,
                    detail,
                    outdated_rules,
                },
            );
        } else {
            let disp = first_display_by_source
                .get(sid)
                .map(String::as_str)
                .unwrap_or("");
            let outdated_rules = !human_fact_sources.contains(sid)
                && looks_extractable_source(&src.media_type, disp);
            if outdated_rules {
                extractions.insert(
                    sid.clone(),
                    WorkspaceExtractionInfo {
                        extractor: "none".into(),
                        rules_version: "none".into(),
                        run_status: "none".into(),
                        detail: json!({ "extraction": "unextracted" }),
                        outdated_rules: true,
                    },
                );
            }
        }
    }

    Ok(WorkspaceRawData {
        sources,
        occurrences,
        facts,
        candidates,
        annotations,
        subscriptions,
        preferences,
        mail_provenance,
        extractions,
        alerts,
    })
}

pub(crate) fn is_source_rules_outdated(path: &Path, source_id: &str, auth: &AuthInput) -> bool {
    if !is_prefixed_id(source_id, "src_") {
        return false;
    }
    let Ok(raw) = read_workspace_data(path, auth, false) else {
        return false;
    };
    raw.extractions
        .get(source_id)
        .is_some_and(|e| e.outdated_rules)
}

// --- Format 6 Real Text (.txt), Chinese 数电票 (.xml), and Re-extraction ---

pub struct RealTextRequest {
    pub vault: PathBuf,
    pub command_id: String,
    pub source: PathBuf,
    pub batch_id: Option<String>,
    pub auth: AuthInput,
    pub hooks: Hooks,
}

pub struct ReextractRequest {
    pub vault: PathBuf,
    pub source_id: Option<String>,
    pub auth: AuthInput,
}

pub fn submit_real_text(req: RealTextRequest) -> Report {
    match submit_real_structured_file(req, StructuredFileKind::PlainText) {
        Ok(report) => report,
        Err(fail) => note_uncommitted(fail).into_report(),
    }
}

pub fn submit_fapiao_xml(req: RealTextRequest) -> Report {
    match submit_real_structured_file(req, StructuredFileKind::FapiaoXml) {
        Ok(report) => report,
        Err(fail) => note_uncommitted(fail).into_report(),
    }
}

/// Imports a raster receipt image (`.png`/`.jpg`/`.webp`/`.bmp`/`.gif`/`.tiff`), preserving
/// the raw bytes and running local WinRT OCR extraction on Windows when available.
pub fn submit_real_image(req: ImportRequest) -> Report {
    let vault = req.vault.clone();
    let command_id = req.command_id.clone();
    let auth = req.auth.clone();
    let imp = import_file(req);
    if imp.code != EXIT_OK {
        return imp;
    }
    let mut body = imp.body;
    let reused = body["storage_reused"].as_bool().unwrap_or(false)
        || body["outcome"].as_str() == Some("AlreadyPreserved");
    if reused || !crate::ocr::is_available() {
        return Report {
            code: EXIT_OK,
            body,
        };
    }
    let source_id = body["source_id"].as_str().unwrap_or("").to_string();
    if !is_prefixed_id(&source_id, "src_") {
        return Report {
            code: EXIT_OK,
            body,
        };
    }
    if let Ok(session) = open_real_session(&vault, &auth) {
        if let Ok(summary) = reextract_single_source_in_session(&session, &source_id, &command_id) {
            if let Some(map) = body.as_object_mut() {
                for key in [
                    "extraction",
                    "reason",
                    "rules_version",
                    "candidate_ids",
                    "facts",
                ] {
                    if let Some(v) = summary.get(key) {
                        map.insert(key.into(), v.clone());
                    }
                }
            }
        }
    }
    Report {
        code: EXIT_OK,
        body,
    }
}

/// Reads cached encrypted OCR text from the latest extraction attempt of a source, if any.
pub(crate) fn read_cached_ocr_text(
    path: &Path,
    source_id: &str,
    auth: &AuthInput,
) -> Option<String> {
    if !is_prefixed_id(source_id, "src_") {
        return None;
    }
    let (conn, _, _, cipher) = open_readonly_unlocked(path, auth).ok()?;
    if !store::table_exists(&conn, "extraction_runs").unwrap_or(false)
        || !store::table_exists(&conn, "extraction_attempts").unwrap_or(false)
    {
        return None;
    }
    let (aid, enc): (String, String) = conn
        .query_row(
            "SELECT a.attempt_id, a.detail_json \
             FROM extraction_runs r \
             JOIN extraction_attempts a ON a.run_id = r.run_id \
               AND a.attempt_no = (SELECT MAX(a2.attempt_no) FROM extraction_attempts a2 WHERE a2.run_id = r.run_id) \
             WHERE r.source_id = ?1 AND r.extractor != 'subvault-manual' \
             ORDER BY r.rowid DESC LIMIT 1",
            [source_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()?;
    let plain = cipher
        .decrypt_field("extraction_attempts", &aid, "detail_json", &enc)
        .ok()?;
    let val: Value = serde_json::from_str(&plain).ok()?;
    val.get("ocr_text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StructuredFileKind {
    PlainText,
    FapiaoXml,
}

fn submit_real_structured_file(
    req: RealTextRequest,
    kind: StructuredFileKind,
) -> Result<Report, Fail> {
    if req.hooks.stop_at.is_some() || req.hooks.inject_point.is_some() {
        return Err(Fail::new(EXIT_USAGE, "Usage", "real_text_has_no_hook")
            .extra("new_effect", json!(false)));
    }
    if !is_command_id(&req.command_id) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_command_id"));
    }
    let max_bytes = match kind {
        StructuredFileKind::PlainText => MAX_REAL_TEXT_BYTES,
        StructuredFileKind::FapiaoXml => MAX_FAPIAO_XML_BYTES,
    };
    let meta = fs::metadata(&req.source)
        .map_err(|err| io_fail(err, "source_stat").extra("preservation", json!(NOT_PRESERVED)))?;
    if !meta.is_file() {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "source_not_a_file")
            .extra("preservation", json!(NOT_PRESERVED))
            .extra("new_effect", json!(false)));
    }
    if meta.len() == 0 {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "empty_fragment")
            .extra("preservation", json!(NOT_PRESERVED))
            .extra("new_effect", json!(false)));
    }
    if meta.len() > max_bytes {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "over_input_budget")
            .extra("stat_size", json!(meta.len()))
            .extra("limit", json!(max_bytes))
            .extra("preservation", json!(NOT_PRESERVED))
            .extra("new_effect", json!(false)));
    }

    let media_type = match kind {
        StructuredFileKind::PlainText => "text/plain;charset=utf-8",
        StructuredFileKind::FapiaoXml => "application/xml",
    };
    let display_name = req
        .source
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string);

    let imp = import_file(ImportRequest {
        vault: req.vault.clone(),
        command_id: req.command_id.clone(),
        batch_id: req.batch_id.clone(),
        media_type: media_type.to_string(),
        source: req.source.clone(),
        display_name,
        auth: req.auth.clone(),
        hooks: Hooks::default(),
    });
    if imp.code != EXIT_OK {
        return Ok(imp);
    }

    let mut body = imp.body;
    let reused = body["storage_reused"].as_bool().unwrap_or(false)
        || body["outcome"].as_str() == Some("AlreadyPreserved");
    if reused {
        return Ok(Report {
            code: EXIT_OK,
            body,
        });
    }

    let source_id = body["source_id"].as_str().unwrap_or("").to_string();
    if !is_prefixed_id(&source_id, "src_") {
        return Ok(Report {
            code: EXIT_OK,
            body,
        });
    }

    let session = open_real_session(&req.vault, &req.auth)?;
    let summary = reextract_single_source_in_session(&session, &source_id, &req.command_id)?;
    if let Some(map) = body.as_object_mut() {
        for key in [
            "extraction",
            "reason",
            "rules_version",
            "candidate_ids",
            "facts",
        ] {
            if let Some(v) = summary.get(key) {
                map.insert(key.into(), v.clone());
            }
        }
    }
    Ok(Report {
        code: EXIT_OK,
        body,
    })
}

pub fn reextract_source(req: ReextractRequest) -> Report {
    match reextract_inner(req) {
        Ok(body) => Report {
            code: EXIT_OK,
            body,
        },
        Err(fail) => note_uncommitted(fail).into_report(),
    }
}

fn reextract_inner(req: ReextractRequest) -> Result<Value, Fail> {
    if let Some(ref sid) = req.source_id {
        if !is_prefixed_id(sid, "src_") {
            return Err(Fail::new(EXIT_USAGE, "Usage", "bad_id"));
        }
    }
    let session = open_real_session(&req.vault, &req.auth)?;
    let cmd_id = ids::random_id("reex_").map_err(|err| io_fail(err, "random"))?;

    if let Some(source_id) = req.source_id {
        let mut summary = reextract_single_source_in_session(&session, &source_id, &cmd_id)?;
        if let Some(map) = summary.as_object_mut() {
            map.insert("program".into(), json!("subvault"));
            map.insert("outcome".into(), json!("Reextracted"));
            map.insert("slice".into(), json!("M4-real"));
            map.insert("new_effect".into(), json!(true));
            apply_format_honesty(map, session.vault_format, session.protection);
        }
        return Ok(summary);
    }

    // Bulk CLI reextract across all eligible sources in the vault
    let all_sources = store::list_sources_with_cipher(&session.conn, &session.cipher)
        .map_err(|err| db_fail(err, "list_sources"))?;
    let mut results = Vec::new();
    let mut reextracted_count = 0usize;
    let mut skipped_count = 0usize;
    for src in all_sources {
        let item_cmd = ids::random_id("reex_").map_err(|err| io_fail(err, "random"))?;
        match reextract_single_source_in_session(&session, &src.source_id, &item_cmd) {
            Ok(summary) => {
                reextracted_count += 1;
                results.push(summary);
            }
            Err(fail)
                if matches!(
                    fail.reason.as_str(),
                    "unsupported_reextract_format" | "manual_or_promoted_source"
                ) =>
            {
                skipped_count += 1;
            }
            Err(fail) => return Err(fail),
        }
    }
    let mut body = honesty("Reextracted");
    body.insert("slice".into(), json!("M4-real"));
    body.insert("reextracted_count".into(), json!(reextracted_count));
    body.insert("skipped_count".into(), json!(skipped_count));
    body.insert("results".into(), Value::Array(results));
    body.insert("new_effect".into(), json!(reextracted_count > 0));
    apply_format_honesty(&mut body, session.vault_format, session.protection);
    Ok(Value::Object(body))
}

struct ReextractOutcome {
    extractor: &'static str,
    normalization: &'static str,
    join_version: &'static str,
    rules_version: &'static str,
    role: &'static str,
    extraction_status: &'static str,
    reason: Option<&'static str>,
    detail_json: Value,
    candidates: Vec<crate::real_extract::RealCandidate>,
    adopt_amount_idx: Option<usize>,
    adopt_period_idx: Option<usize>,
    hints: crate::real_extract::ExtractedHints,
}

fn extract_fapiao_xml_as_real(bytes: &[u8]) -> crate::real_extract::RealBillExtraction {
    let Some(fp) = csv_ingest::xlsx::parse_fapiao_xml(bytes) else {
        return crate::real_extract::RealBillExtraction {
            status: "no_match",
            reason: Some("xml_not_fapiao"),
            page_count: 1,
            candidates: Vec::new(),
            adopt_amount_idx: None,
            adopt_period_idx: None,
            hints: crate::real_extract::ExtractedHints::default(),
        };
    };
    let joined_items = fp.item_names.join("、");
    let row_hints = csv_ingest::statement::infer_csv_row_hints(
        fp.seller_name.as_deref().unwrap_or(""),
        &joined_items,
        fp.item_category.as_deref(),
    );
    let hints = crate::real_extract::ExtractedHints {
        vendor: fp.seller_name.clone(),
        plan_name: if joined_items.is_empty() {
            None
        } else {
            Some(joined_items.clone())
        },
        category: fp.item_category.clone().or(row_hints.category),
        billing_cycle: row_hints.billing_cycle,
        bill_date: fp.issue_date.clone(),
        ..Default::default()
    };

    let excerpt = format!(
        "{}{}{}",
        fp.seller_name.as_deref().unwrap_or("数电票"),
        if joined_items.is_empty() { "" } else { " · " },
        joined_items
    );

    if fp.is_credit_note {
        let mut value = Map::new();
        value.insert("kind".into(), json!("credit_note_total"));
        value.insert("currency".into(), json!(fp.currency));
        if let Some(ref amt) = fp.amount_text {
            value.insert("amount_text".into(), json!(amt));
        }
        value.insert("payment_verified".into(), json!(false));
        let locator = json!({
            "kind": "fapiao_xml",
            "rules_version": REAL_XML_RULES_VERSION,
            "invoice_number": fp.invoice_number,
            "invoice_type": fp.invoice_type,
            "is_credit_note": true,
        });
        return crate::real_extract::RealBillExtraction {
            status: "no_match",
            reason: Some("credit_note_total"),
            page_count: 1,
            candidates: vec![crate::real_extract::RealCandidate {
                kind: "credit_note_total".into(),
                usable: false,
                excerpt,
                value,
                locator,
            }],
            adopt_amount_idx: None,
            adopt_period_idx: None,
            hints,
        };
    }

    if let Some(amt) = fp
        .amount_text
        .as_deref()
        .and_then(crate::real_extract::normalize_amount_text)
    {
        let mut value = Map::new();
        value.insert("kind".into(), json!("stated_amount_paid"));
        value.insert("currency".into(), json!(fp.currency));
        value.insert("amount_text".into(), json!(amt));
        value.insert("payment_verified".into(), json!(false));
        let locator = json!({
            "kind": "fapiao_xml",
            "rules_version": REAL_XML_RULES_VERSION,
            "invoice_number": fp.invoice_number,
            "invoice_type": fp.invoice_type,
            "seller_name": fp.seller_name,
        });
        return crate::real_extract::RealBillExtraction {
            status: "matched",
            reason: None,
            page_count: 1,
            candidates: vec![crate::real_extract::RealCandidate {
                kind: "stated_amount_paid".into(),
                usable: true,
                excerpt,
                value,
                locator,
            }],
            adopt_amount_idx: Some(0),
            adopt_period_idx: None,
            hints,
        };
    }

    crate::real_extract::RealBillExtraction {
        status: "no_match",
        reason: Some("no_matching_lines"),
        page_count: 1,
        candidates: Vec::new(),
        adopt_amount_idx: None,
        adopt_period_idx: None,
        hints,
    }
}

fn run_static_extractor_in_memory(
    bytes: &[u8],
    media_type: &str,
    display_name: &str,
) -> Result<ReextractOutcome, Fail> {
    let base_mt = media_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let lower = display_name.to_ascii_lowercase();

    // Never overwrite manual self-declared or CSV-promoted evidence records
    if bytes.starts_with(b"SubVault Self-Declared Entry")
        || bytes.starts_with(b"SubVault CSV Row Evidence")
    {
        return Err(Fail::new(
            EXIT_REJECTED,
            "Rejected",
            "manual_or_promoted_source",
        ));
    }

    // 1. PDF
    if base_mt == "application/pdf" || lower.ends_with(".pdf") || has_pdf_magic(bytes) {
        match crate::pdf_parse::extract_pages_with_meta(bytes) {
            Ok((pages, mut meta)) => {
                let mut real = crate::real_extract::extract_real_pdf_from_pages(pages);
                if meta.extracted_chars == 0
                    && (meta.has_image_xobjects || meta.unmapped_glyph_runs > 0)
                    && crate::ocr::is_available()
                {
                    if let Ok((ocr_pages, ocr_lang)) = crate::ocr::ocr_scanned_pdf_bytes(
                        bytes,
                        crate::ocr::DEFAULT_MAX_OCR_PDF_PAGES,
                    ) {
                        let ocr_chars: usize = ocr_pages
                            .iter()
                            .flat_map(|(_, ls)| ls.iter())
                            .map(|l| l.chars().count())
                            .sum();
                        if ocr_chars > 0 {
                            let ocr_joined: String = ocr_pages
                                .iter()
                                .map(|(p, ls)| {
                                    format!("--- 第 {p} 页 (OCR) ---\n{}", ls.join("\n"))
                                })
                                .collect::<Vec<_>>()
                                .join("\n\n")
                                .chars()
                                .take(16_000)
                                .collect();
                            let ocr_real =
                                crate::real_extract::extract_real_pdf_from_pages(ocr_pages);
                            let ocr_found_fact = ocr_real.adopt_amount_idx.is_some()
                                || ocr_real.adopt_period_idx.is_some()
                                || !ocr_real.candidates.is_empty();
                            meta.ocr_used = true;
                            meta.ocr_language = Some(ocr_lang);
                            meta.ocr_text = Some(ocr_joined);
                            if ocr_found_fact || meta.unmapped_glyph_runs == 0 {
                                real = ocr_real;
                                meta.extracted_chars = ocr_chars;
                            }
                        }
                    }
                }
                if real.status == "no_match"
                    && real.candidates.is_empty()
                    && real.reason.is_none_or(|r| r == "no_matching_lines")
                {
                    if meta.extracted_chars == 0 {
                        if meta.unmapped_glyph_runs > 0 {
                            real.status = "unsupported";
                            real.reason = Some("unmapped_font_encoding");
                        } else if meta.has_image_xobjects {
                            real.reason = Some("scanned_pdf_no_text");
                        } else {
                            real.reason = Some("no_extractable_text");
                        }
                    } else {
                        real.reason = Some("no_matching_lines");
                    }
                }
                let mut detail_json = json!({
                    "extraction": real.status,
                    "reason": real.reason,
                    "rules_version": crate::real_extract::REAL_RULES_VERSION,
                    "page_count": meta.page_count,
                    "extracted_chars": meta.extracted_chars,
                    "has_image_xobjects": meta.has_image_xobjects,
                    "unmapped_glyph_runs": meta.unmapped_glyph_runs,
                    "decrypted_empty_password": meta.decrypted_empty_password,
                    "skipped_bad_xobjects": meta.skipped_bad_xobjects,
                });
                if meta.ocr_used {
                    if let Some(map) = detail_json.as_object_mut() {
                        map.insert("ocr_used".into(), json!(true));
                        map.insert("ocr_engine".into(), json!("windows-winrt-ocr"));
                        if let Some(ref lang) = meta.ocr_language {
                            map.insert("ocr_language".into(), json!(lang));
                        }
                        if let Some(ref txt) = meta.ocr_text {
                            map.insert("ocr_text".into(), json!(txt));
                        }
                    }
                }
                return Ok(ReextractOutcome {
                    extractor: "subvault-pdf",
                    normalization: "pdf-layout-2",
                    join_version: "pdf-lines-1",
                    rules_version: crate::real_extract::REAL_RULES_VERSION,
                    role: "user_provided_pdf",
                    extraction_status: real.status,
                    reason: real.reason,
                    detail_json,
                    candidates: real.candidates,
                    adopt_amount_idx: real.adopt_amount_idx,
                    adopt_period_idx: real.adopt_period_idx,
                    hints: real.hints,
                });
            }
            Err(reason) => {
                let detail_json = json!({
                    "extraction": "unsupported",
                    "reason": reason,
                    "rules_version": crate::real_extract::REAL_RULES_VERSION,
                    "page_count": 0,
                    "extracted_chars": 0,
                });
                return Ok(ReextractOutcome {
                    extractor: "subvault-pdf",
                    normalization: "pdf-layout-2",
                    join_version: "pdf-lines-1",
                    rules_version: crate::real_extract::REAL_RULES_VERSION,
                    role: "user_provided_pdf",
                    extraction_status: "unsupported",
                    reason: Some(reason),
                    detail_json,
                    candidates: Vec::new(),
                    adopt_amount_idx: None,
                    adopt_period_idx: None,
                    hints: crate::real_extract::ExtractedHints::default(),
                });
            }
        }
    }

    // 2. Email (.eml / .mhtml / .mht)
    if matches!(base_mt.as_str(), "message/rfc822" | "multipart/related")
        || lower.ends_with(".eml")
        || lower.ends_with(".mhtml")
        || lower.ends_with(".mht")
        || crate::mime::looks_like_eml_or_mhtml(bytes).is_some()
    {
        let real = crate::real_extract::extract_real_email_bytes(bytes);
        let detail_json = json!({
            "extraction": real.status,
            "reason": real.reason,
            "rules_version": crate::real_extract::REAL_HTML_RULES_VERSION,
        });
        return Ok(ReextractOutcome {
            extractor: "subvault-html",
            normalization: "html-dom-2",
            join_version: "html-block-1",
            rules_version: crate::real_extract::REAL_HTML_RULES_VERSION,
            role: "user_provided_html",
            extraction_status: real.status,
            reason: real.reason,
            detail_json,
            candidates: real.candidates,
            adopt_amount_idx: real.adopt_amount_idx,
            adopt_period_idx: real.adopt_period_idx,
            hints: real.hints,
        });
    }

    // 3. HTML
    if base_mt == "text/html" || lower.ends_with(".html") || lower.ends_with(".htm") {
        let real = match crate::html_dom::decode_html_bytes_general(bytes) {
            Some((decoded, _)) => crate::real_extract::extract_real_html(&decoded),
            None => crate::real_extract::RealBillExtraction {
                status: "no_match",
                reason: Some("invalid_utf8"),
                page_count: 1,
                candidates: Vec::new(),
                adopt_amount_idx: None,
                adopt_period_idx: None,
                hints: crate::real_extract::ExtractedHints::default(),
            },
        };
        let detail_json = json!({
            "extraction": real.status,
            "reason": real.reason,
            "rules_version": crate::real_extract::REAL_HTML_RULES_VERSION,
        });
        return Ok(ReextractOutcome {
            extractor: "subvault-html",
            normalization: "html-dom-2",
            join_version: "html-block-1",
            rules_version: crate::real_extract::REAL_HTML_RULES_VERSION,
            role: "user_provided_html",
            extraction_status: real.status,
            reason: real.reason,
            detail_json,
            candidates: real.candidates,
            adopt_amount_idx: real.adopt_amount_idx,
            adopt_period_idx: real.adopt_period_idx,
            hints: real.hints,
        });
    }

    // 4. XLSX statement
    if base_mt == csv_ingest::XLSX_MEDIA_TYPE
        || lower.ends_with(".xlsx")
        || (csv_ingest::xlsx::has_zip_signature(bytes)
            && csv_ingest::xlsx::inspect_zip(bytes).kind == csv_ingest::xlsx::ZipKind::XlsxWorkbook)
    {
        let stmt = csv_ingest::statement::parse_xlsx_statement(bytes);
        let detail_json = json!({
            "extraction": stmt.status,
            "reason": stmt.reason,
            "rules_version": csv_ingest::statement::REAL_CSV_RULES_VERSION,
            "encoding": stmt.encoding,
            "provider": stmt.provider,
            "delimiter": stmt.delimiter.to_string(),
            "sign_convention": stmt.sign_convention,
            "total_rows": stmt.total_rows,
            "candidate_count": stmt.candidates.len(),
            "truncated": stmt.truncated,
        });
        return Ok(ReextractOutcome {
            extractor: "subvault-csv",
            normalization: "csv-bilingual-2",
            join_version: "csv-rows-1",
            rules_version: csv_ingest::statement::REAL_CSV_RULES_VERSION,
            role: "user_provided_csv",
            extraction_status: stmt.status,
            reason: stmt.reason,
            detail_json,
            candidates: stmt.candidates,
            adopt_amount_idx: stmt.adopt_amount_idx,
            adopt_period_idx: None,
            hints: stmt.hints,
        });
    }

    // 5. CSV statement
    if base_mt == "text/csv" || lower.ends_with(".csv") {
        let stmt = csv_ingest::statement::parse_csv_statement(bytes);
        let detail_json = json!({
            "extraction": stmt.status,
            "reason": stmt.reason,
            "rules_version": csv_ingest::statement::REAL_CSV_RULES_VERSION,
            "encoding": stmt.encoding,
            "provider": stmt.provider,
            "delimiter": stmt.delimiter.to_string(),
            "sign_convention": stmt.sign_convention,
            "total_rows": stmt.total_rows,
            "candidate_count": stmt.candidates.len(),
            "truncated": stmt.truncated,
        });
        return Ok(ReextractOutcome {
            extractor: "subvault-csv",
            normalization: "csv-bilingual-2",
            join_version: "csv-rows-1",
            rules_version: csv_ingest::statement::REAL_CSV_RULES_VERSION,
            role: "user_provided_csv",
            extraction_status: stmt.status,
            reason: stmt.reason,
            detail_json,
            candidates: stmt.candidates,
            adopt_amount_idx: stmt.adopt_amount_idx,
            adopt_period_idx: None,
            hints: stmt.hints,
        });
    }

    // 6. Chinese 数电票 XML
    if matches!(base_mt.as_str(), "application/xml" | "text/xml") || lower.ends_with(".xml") {
        let real = extract_fapiao_xml_as_real(bytes);
        let detail_json = json!({
            "extraction": real.status,
            "reason": real.reason,
            "rules_version": REAL_XML_RULES_VERSION,
        });
        return Ok(ReextractOutcome {
            extractor: "subvault-xml",
            normalization: "xml-fapiao-1",
            join_version: "xml-nodes-1",
            rules_version: REAL_XML_RULES_VERSION,
            role: "user_provided_fragment",
            extraction_status: real.status,
            reason: real.reason,
            detail_json,
            candidates: real.candidates,
            adopt_amount_idx: real.adopt_amount_idx,
            adopt_period_idx: real.adopt_period_idx,
            hints: real.hints,
        });
    }

    // 7. Plain text (.txt)
    if base_mt == "text/plain" || lower.ends_with(".txt") {
        let real = crate::real_extract::extract_real_text_bytes(bytes);
        let detail_json = json!({
            "extraction": real.status,
            "reason": real.reason,
            "rules_version": REAL_TEXT_RULES_VERSION,
        });
        return Ok(ReextractOutcome {
            extractor: "subvault-text",
            normalization: "text-lines-2",
            join_version: "text-lines-1",
            rules_version: REAL_TEXT_RULES_VERSION,
            role: "user_provided_fragment",
            extraction_status: real.status,
            reason: real.reason,
            detail_json,
            candidates: real.candidates,
            adopt_amount_idx: real.adopt_amount_idx,
            adopt_period_idx: real.adopt_period_idx,
            hints: real.hints,
        });
    }

    // 8. Raster receipt images via offline native OCR (Windows WinRT `Windows.Media.Ocr`)
    let is_ocr_image = matches!(
        base_mt.as_str(),
        "image/png" | "image/jpeg" | "image/webp" | "image/bmp" | "image/gif" | "image/tiff"
    ) || [".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif", ".tiff"]
        .iter()
        .any(|ext| lower.ends_with(ext));
    if is_ocr_image {
        match crate::ocr::ocr_image_bytes(bytes) {
            Ok(outcome) => {
                let ocr_chars = outcome.char_count();
                let ocr_text: String = outcome.joined_text().chars().take(16_000).collect();
                let mut real = if ocr_chars > 0 {
                    crate::real_extract::extract_real_ocr_lines(&outcome.lines)
                } else {
                    crate::real_extract::RealBillExtraction {
                        status: "no_match",
                        reason: Some("image_ocr_no_text"),
                        page_count: 1,
                        candidates: Vec::new(),
                        adopt_amount_idx: None,
                        adopt_period_idx: None,
                        hints: crate::real_extract::ExtractedHints::default(),
                    }
                };
                if ocr_chars == 0 {
                    real.reason = Some("image_ocr_no_text");
                }
                let mut detail_json = json!({
                    "extraction": real.status,
                    "reason": real.reason,
                    "rules_version": crate::real_extract::REAL_OCR_RULES_VERSION,
                    "ocr_used": true,
                    "ocr_engine": "windows-winrt-ocr",
                    "ocr_language": outcome.language,
                    "ocr_chars": ocr_chars,
                });
                if !ocr_text.is_empty() {
                    if let Some(map) = detail_json.as_object_mut() {
                        map.insert("ocr_text".into(), json!(ocr_text));
                    }
                }
                return Ok(ReextractOutcome {
                    extractor: "subvault-ocr",
                    normalization: "ocr-winrt-1",
                    join_version: "ocr-lines-1",
                    rules_version: crate::real_extract::REAL_OCR_RULES_VERSION,
                    role: "user_provided_image",
                    extraction_status: real.status,
                    reason: real.reason,
                    detail_json,
                    candidates: real.candidates,
                    adopt_amount_idx: real.adopt_amount_idx,
                    adopt_period_idx: real.adopt_period_idx,
                    hints: real.hints,
                });
            }
            Err(reason) => {
                let detail_json = json!({
                    "extraction": "unsupported",
                    "reason": reason,
                    "rules_version": crate::real_extract::REAL_OCR_RULES_VERSION,
                    "ocr_used": false,
                });
                return Ok(ReextractOutcome {
                    extractor: "subvault-ocr",
                    normalization: "ocr-winrt-1",
                    join_version: "ocr-lines-1",
                    rules_version: crate::real_extract::REAL_OCR_RULES_VERSION,
                    role: "user_provided_image",
                    extraction_status: "unsupported",
                    reason: Some(reason),
                    detail_json,
                    candidates: Vec::new(),
                    adopt_amount_idx: None,
                    adopt_period_idx: None,
                    hints: crate::real_extract::ExtractedHints::default(),
                });
            }
        }
    }

    Err(Fail::new(
        EXIT_REJECTED,
        "Rejected",
        "unsupported_reextract_format",
    ))
}

fn reextract_single_source_in_session(
    session: &Session,
    source_id: &str,
    command_id: &str,
) -> Result<Value, Fail> {
    let source = store::source_by_id_with_cipher(&session.conn, source_id, &session.cipher)
        .map_err(|err| unseen_db(err, "source_lookup"))?
        .ok_or_else(|| Fail::new(EXIT_REJECTED, "Rejected", "unknown_source"))?;
    let Some(relpath) = canonical_object_relpath(&source.object_id) else {
        return Err(Fail::new(
            EXIT_RECOVERY,
            "RecoveryRequired",
            "object_id_rejected",
        ));
    };
    let bytes = session
        .cipher
        .decrypt_object_to_vec(&source.object_id, &session.root.join(&relpath))
        .map_err(|err| match err {
            CryptoError::Io(io_err) => io_fail(io_err, "read_object"),
            other => crate::model::cipher_tamper_fail(other, "decrypt_object"),
        })?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    if hex_encode(&hasher.finalize()) != source.content_sha256 {
        return Err(Fail::new(
            EXIT_RECOVERY,
            "RecoveryRequired",
            "hash_mismatch",
        ));
    }
    let display_name = store::first_display_name_for_source_with_cipher(
        &session.conn,
        &source.source_id,
        &session.cipher,
    )
    .ok()
    .flatten()
    .unwrap_or_else(|| format!("{}.bin", source.source_id));

    let outcome = run_static_extractor_in_memory(&bytes, &source.media_type, &display_name)?;

    let tx = session
        .conn
        .unchecked_transaction()
        .map_err(|err| db_fail(err, "reextract_begin"))?;

    use rusqlite::OptionalExtension;
    let existing_sv: Option<String> = tx
        .query_row(
            "SELECT source_version_id FROM source_versions WHERE source_id = ?1 ORDER BY rowid ASC LIMIT 1",
            [&source.source_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|err| db_fail(err, "lookup_source_version"))?;

    let source_version_id = if let Some(sv_id) = existing_sv {
        sv_id
    } else {
        let sv_id = ids::random_id("sv_").map_err(|err| io_fail(err, "random"))?;
        let enc_hash = session
            .cipher
            .encrypt_field(
                "source_versions",
                &sv_id,
                "content_sha256",
                &source.content_sha256,
            )
            .map_err(|err| crate::model::cipher_tamper_fail(err, "encrypt_version"))?;
        tx.execute(
            "INSERT INTO source_versions(source_version_id, source_id, object_id, content_sha256, byte_length, media_type, role, eml) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)",
            rusqlite::params![
                sv_id,
                source.source_id,
                source.object_id,
                enc_hash,
                source.byte_length,
                source.media_type,
                outcome.role
            ],
        )
        .map_err(|err| db_fail(err, "insert_version"))?;
        sv_id
    };

    let run_id = ids::random_id("run_").map_err(|err| io_fail(err, "random"))?;
    let attempt_id = ids::random_id("att_").map_err(|err| io_fail(err, "random"))?;
    let logical_key_plain = format!(
        "reextract:{}:{}:{}",
        source.source_id, run_id, outcome.rules_version
    );
    let stored_logical_key = session.cipher.dedup_key("logical_key", &logical_key_plain);
    tx.execute(
        "INSERT INTO extraction_runs(run_id, logical_key, source_version_id, source_id, extractor, extractor_version, normalization, join_version, rules_version, config_json, status) VALUES (?1, ?2, ?3, ?4, ?5, '1', ?6, ?7, ?8, '{}', 'succeeded')",
        rusqlite::params![
            run_id,
            stored_logical_key,
            source_version_id,
            source.source_id,
            outcome.extractor,
            outcome.normalization,
            outcome.join_version,
            outcome.rules_version
        ],
    )
    .map_err(|err| db_fail(err, "insert_run"))?;

    let mut detail_val = outcome.detail_json.clone();
    if let Some(ref promo) = outcome.hints.promo_schedule {
        if let Some(map) = detail_val.as_object_mut() {
            map.insert("promo_schedule".into(), promo.to_json());
        }
    }
    let enc_detail = session
        .cipher
        .encrypt_field(
            "extraction_attempts",
            &attempt_id,
            "detail_json",
            &detail_val.to_string(),
        )
        .map_err(|err| crate::model::cipher_tamper_fail(err, "encrypt_attempt"))?;
    tx.execute(
        "INSERT INTO extraction_attempts(attempt_id, run_id, attempt_no, command_id, status, published, detail_json) VALUES (?1, ?2, 1, ?3, 'succeeded', 1, ?4)",
        rusqlite::params![attempt_id, run_id, command_id, enc_detail],
    )
    .map_err(|err| db_fail(err, "insert_attempt"))?;

    let mut candidate_ids = Vec::with_capacity(outcome.candidates.len());
    for (ordinal, cand) in outcome.candidates.iter().enumerate() {
        let candidate_id = ids::random_id("cand_").map_err(|err| io_fail(err, "random"))?;
        let enc_excerpt = session
            .cipher
            .encrypt_field("candidates", &candidate_id, "excerpt", &cand.excerpt)
            .map_err(|err| crate::model::cipher_tamper_fail(err, "encrypt_candidate"))?;
        let enc_value = session
            .cipher
            .encrypt_field(
                "candidates",
                &candidate_id,
                "value_json",
                &Value::Object(cand.value.clone()).to_string(),
            )
            .map_err(|err| crate::model::cipher_tamper_fail(err, "encrypt_candidate"))?;
        let enc_locator = session
            .cipher
            .encrypt_field(
                "candidates",
                &candidate_id,
                "locator_json",
                &cand.locator.to_string(),
            )
            .map_err(|err| crate::model::cipher_tamper_fail(err, "encrypt_candidate"))?;
        tx.execute(
            "INSERT INTO candidates(candidate_id, run_id, attempt_id, source_version_id, ordinal, kind, usable, excerpt, value_json, locator_json, adopted) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0)",
            rusqlite::params![
                candidate_id,
                run_id,
                attempt_id,
                source_version_id,
                ordinal as i64,
                cand.kind,
                if cand.usable { 1 } else { 0 },
                enc_excerpt,
                enc_value,
                enc_locator
            ],
        )
        .map_err(|err| db_fail(err, "insert_candidate"))?;
        candidate_ids.push(candidate_id);
    }

    // Strict human-edit guard on facts:
    // - If an existing fact has ANY human decision (human_record / human_correct / undo), NEVER touch it.
    // - If an existing fact has ONLY rule_adopt (0 human decisions), supersede cleanly when value changed
    //   (or remove false-positive automated fact if new extraction refuses adoption).
    // - If no fact exists for this slot and new extraction adopts one, adopt it cleanly.
    let mut facts_adopted = 0usize;
    let mut facts_superseded = 0usize;
    let mut facts_removed_stale = 0usize;
    let mut facts_preserved_human = 0usize;
    let mut adopted_rows = Vec::new();

    for (slot, cand_idx_opt) in [
        ("stated_amount_paid", outcome.adopt_amount_idx),
        ("stated_service_period", outcome.adopt_period_idx),
    ] {
        let existing: Option<(String, String, i64)> = tx
            .query_row(
                "SELECT f.fact_id, f.value_json, \
                 (SELECT COUNT(*) FROM decisions d WHERE d.fact_id = f.fact_id AND d.kind IN ('human_record', 'human_correct', 'undo')) \
                 FROM facts f WHERE f.source_id = ?1 AND f.fact_type = ?2 ORDER BY f.rowid DESC LIMIT 1",
                rusqlite::params![source.source_id, slot],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|err| db_fail(err, "lookup_existing_fact"))?;

        match (existing, cand_idx_opt) {
            (Some((old_fact_id, old_enc_val, 0)), Some(idx)) => {
                let new_cand = &outcome.candidates[idx];
                let old_plain = session
                    .cipher
                    .decrypt_field("facts", &old_fact_id, "value_json", &old_enc_val)
                    .ok()
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok());
                let same_value = match (slot, old_plain) {
                    ("stated_amount_paid", Some(ref ov)) => {
                        ov["amount_text"].as_str()
                            == new_cand.value.get("amount_text").and_then(Value::as_str)
                            && ov["currency"].as_str()
                                == new_cand.value.get("currency").and_then(Value::as_str)
                    }
                    ("stated_service_period", Some(ref ov)) => {
                        ov["period_start"].as_str()
                            == new_cand.value.get("period_start").and_then(Value::as_str)
                            && ov["period_end"].as_str()
                                == new_cand.value.get("period_end").and_then(Value::as_str)
                    }
                    _ => false,
                };
                if !same_value {
                    tx.execute("DELETE FROM decisions WHERE fact_id = ?1", [&old_fact_id])
                        .map_err(|err| db_fail(err, "supersede_decision"))?;
                    tx.execute("DELETE FROM facts WHERE fact_id = ?1", [&old_fact_id])
                        .map_err(|err| db_fail(err, "supersede_fact"))?;
                    let draft = decide::StatedDraft {
                        candidate_id: &candidate_ids[idx],
                        kind: &new_cand.kind,
                        value: &new_cand.value,
                    };
                    let mut created = decide::adopt_statements(
                        &tx,
                        command_id,
                        &source.source_id,
                        &source_version_id,
                        &run_id,
                        outcome.rules_version,
                        &[draft],
                        &session.cipher,
                    )?;
                    facts_superseded += created.len();
                    adopted_rows.append(&mut created);
                }
            }
            (Some((old_fact_id, _, 0)), None) => {
                tx.execute("DELETE FROM decisions WHERE fact_id = ?1", [&old_fact_id])
                    .map_err(|err| db_fail(err, "remove_stale_decision"))?;
                tx.execute("DELETE FROM facts WHERE fact_id = ?1", [&old_fact_id])
                    .map_err(|err| db_fail(err, "remove_stale_fact"))?;
                facts_removed_stale += 1;
            }
            (Some(_), _) => {
                facts_preserved_human += 1;
            }
            (None, Some(idx)) => {
                let new_cand = &outcome.candidates[idx];
                let draft = decide::StatedDraft {
                    candidate_id: &candidate_ids[idx],
                    kind: &new_cand.kind,
                    value: &new_cand.value,
                };
                let mut created = decide::adopt_statements(
                    &tx,
                    command_id,
                    &source.source_id,
                    &source_version_id,
                    &run_id,
                    outcome.rules_version,
                    &[draft],
                    &session.cipher,
                )?;
                facts_adopted += created.len();
                adopted_rows.append(&mut created);
            }
            (None, None) => {}
        }
    }

    let annotations_updated = store::refresh_annotation_hints_with_cipher(
        &tx,
        &source.source_id,
        &outcome.hints,
        now_ms(),
        &session.cipher,
    )
    .map_err(|err| db_fail(err, "refresh_annotation"))?;

    tx.commit()
        .map_err(|err| db_fail(err, "reextract_commit"))?;
    let _ = store::checkpoint(&session.conn);

    Ok(json!({
        "source_id": source.source_id,
        "run_id": run_id,
        "extractor": outcome.extractor,
        "rules_version": outcome.rules_version,
        "extraction": outcome.extraction_status,
        "reason": outcome.reason,
        "candidate_count": candidate_ids.len(),
        "candidate_ids": candidate_ids,
        "facts_adopted": facts_adopted,
        "facts_superseded": facts_superseded,
        "facts_removed_stale": facts_removed_stale,
        "facts_preserved_human": facts_preserved_human,
        "annotations_updated": annotations_updated,
        "facts": adopted_rows.iter().map(|r| json!({
            "fact_id": r.fact_id,
            "decision_id": r.decision_id,
            "candidate_id": r.candidate_id,
            "fact_type": r.fact_type,
            "revision": 1,
        })).collect::<Vec<_>>(),
    }))
}

pub(crate) fn source_sha256(
    path: &Path,
    source_id: &str,
    auth: &AuthInput,
) -> Result<Option<String>, Fail> {
    if !is_prefixed_id(source_id, "src_") {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_id"));
    }
    let (conn, _, _, cipher) = open_readonly_unlocked(path, auth)?;
    let source = store::source_by_id_with_cipher(&conn, source_id, &cipher)
        .map_err(|err| unseen_db(err, "source_lookup"))?;
    Ok(source.map(|s| s.content_sha256))
}

pub(crate) fn read_source_bytes(
    path: &Path,
    source_id: &str,
    auth: &AuthInput,
) -> Result<(Vec<u8>, String, String), Fail> {
    if !is_prefixed_id(source_id, "src_") {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_id"));
    }
    let (conn, _, _, cipher) = open_readonly_unlocked(path, auth)?;
    let source = store::source_by_id_with_cipher(&conn, source_id, &cipher)
        .map_err(|err| unseen_db(err, "source_lookup"))?
        .ok_or_else(|| Fail::new(EXIT_REJECTED, "Rejected", "unknown_source"))?;
    let Some(relpath) = canonical_object_relpath(&source.object_id) else {
        return Err(Fail::new(
            EXIT_RECOVERY,
            "RecoveryRequired",
            "object_id_rejected",
        ));
    };
    let obj_path = path.join(&relpath);
    let bytes = cipher
        .decrypt_object_to_vec(&source.object_id, &obj_path)
        .map_err(|err| match err {
            CryptoError::Io(io_err) => io_fail(io_err, "read_object"),
            other => crate::model::cipher_tamper_fail(other, "decrypt_object"),
        })?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    if hex_encode(&hasher.finalize()) != source.content_sha256 {
        return Err(Fail::new(
            EXIT_RECOVERY,
            "RecoveryRequired",
            "hash_mismatch",
        ));
    }
    let display_name =
        store::first_display_name_for_source_with_cipher(&conn, &source.source_id, &cipher)
            .ok()
            .flatten()
            .unwrap_or_else(|| format!("{}.bin", source.source_id));
    Ok((bytes, source.media_type, display_name))
}

pub(crate) fn delete_sources(
    path: &Path,
    source_ids: &[String],
    auth: &AuthInput,
) -> Result<usize, Fail> {
    if source_ids.is_empty() {
        return Ok(0);
    }
    for sid in source_ids {
        if !is_prefixed_id(sid, "src_") {
            return Err(Fail::new(EXIT_USAGE, "Usage", "bad_id"));
        }
    }
    let session = open_real_session(path, auth)?;
    let tx = session
        .conn
        .unchecked_transaction()
        .map_err(|err| db_fail(err, "delete_sources_begin"))?;
    let (deleted, orphaned_objects, pruned_commands) =
        store::delete_sources_atomic(&tx, source_ids, &session.cipher)
            .map_err(|err| db_fail(err, "delete_sources"))?;
    tx.commit()
        .map_err(|err| db_fail(err, "delete_sources_commit"))?;
    let _ = store::checkpoint(&session.conn);

    let mut unlinked_object = false;
    for obj_id in orphaned_objects {
        if let Some(relpath) = canonical_object_relpath(&obj_id) {
            if fs::remove_file(session.root.join(relpath)).is_ok() {
                unlinked_object = true;
            }
        }
    }
    if unlinked_object {
        let _ = fsutil::fsync_dir(&session.root.join("objects"));
    }

    let mut unlinked_journal = false;
    for cid in pruned_commands {
        if is_command_id(&cid) {
            if fs::remove_file(journal_path(&session.root, &cid)).is_ok() {
                unlinked_journal = true;
            }
            let _ = fs::remove_file(staging_path(&session.root, &cid));
            let _ = fs::remove_file(session.root.join("control").join(&cid));
        }
    }
    if unlinked_journal {
        let _ = fsutil::fsync_dir(&session.root.join("journal"));
    }
    Ok(deleted)
}

pub fn rotate_passphrase(req: RotatePassphraseRequest) -> Report {
    match rotate_passphrase_inner(req) {
        Ok(report) => report,
        Err(fail) => note_uncommitted(fail).into_report(),
    }
}

fn rotate_passphrase_inner(req: RotatePassphraseRequest) -> Result<Report, Fail> {
    if req.recovery_key_out.is_some() && !req.rotate_recovery_key {
        return Err(Fail::new(
            EXIT_USAGE,
            "Usage",
            "recovery_key_out_requires_rotate_recovery_key",
        ));
    }
    let new_pass = map_cred_err(req.new_passphrase.resolve())?.ok_or_else(|| {
        Fail::new(EXIT_AUTH, "KeyRequired", "new_passphrase_required")
            .extra("new_effect", json!(false))
    })?;
    let session = open_session_with_auth(&req.vault, &req.auth)?;
    if session.vault_format < 6 || session.protection != Some(ProtectionMode::Passphrase) {
        return Err(
            Fail::new(EXIT_REJECTED, "Rejected", "vault_not_passphrase_encrypted")
                .extra("vault_format", json!(session.vault_format))
                .extra("new_effect", json!(false)),
        );
    }
    if let Some(ref key_out) = req.recovery_key_out {
        match place_output(&session.root, key_out) {
            Place::Inside => {
                return Err(Fail::new(EXIT_REJECTED, "Rejected", "output_inside_vault")
                    .extra("new_effect", json!(false)));
            }
            Place::Unresolved(msg) => {
                return Err(Fail::new(EXIT_REJECTED, "Rejected", "output_unresolved")
                    .extra("os_error", json!(msg))
                    .extra("new_effect", json!(false)));
            }
            Place::MissingParent => {
                return Err(
                    Fail::new(EXIT_REJECTED, "Rejected", "output_parent_missing")
                        .extra("new_effect", json!(false)),
                );
            }
            Place::Exists => {
                return Err(Fail::new(EXIT_REJECTED, "Rejected", "output_exists")
                    .extra("new_effect", json!(false)));
            }
            Place::Create => {}
        }
    }
    let keys = session.cipher.keys().ok_or_else(|| {
        Fail::new(EXIT_DAMAGED, "ReadOnlyDamaged", "missing_vault_keys")
            .extra("new_effect", json!(false))
    })?;
    let now = now_ms();
    let new_pass_slot =
        crypto::wrap_dek_with_passphrase(keys.vault_id(), keys.dek(), &new_pass, now)
            .map_err(crypto_init_fail)?;
    let new_recovery = if req.rotate_recovery_key {
        let (rec_raw, rec_str) = crypto::generate_recovery_key().map_err(crypto_init_fail)?;
        let rec_slot = crypto::wrap_dek_with_recovery(keys.vault_id(), keys.dek(), &rec_raw, now)
            .map_err(crypto_init_fail)?;
        Some((rec_slot, rec_str))
    } else {
        None
    };

    if let (Some(ref key_out), Some((_, ref rec_str))) = (&req.recovery_key_out, &new_recovery) {
        write_recovery_key_file(key_out, rec_str)?;
    }

    let commit_res: Result<(), Fail> = (|| {
        let tx = session
            .conn
            .unchecked_transaction()
            .map_err(|err| db_fail(err, "rotate_begin"))?;
        store::upsert_keyslot(&tx, &new_pass_slot)
            .map_err(|err| db_fail(err, "rotate_passphrase"))?;
        if let Some((ref rec_slot, _)) = new_recovery {
            store::upsert_keyslot(&tx, rec_slot).map_err(|err| db_fail(err, "rotate_recovery"))?;
        }
        tx.commit().map_err(|err| db_fail(err, "rotate_commit"))?;
        // Scrub overwritten keyslot bytes from SQLite free pages and truncate WAL
        let _ = session.conn.execute_batch("VACUUM;");
        let _ = store::checkpoint(&session.conn);
        Ok(())
    })();

    if let Err(fail) = commit_res {
        if let Some(ref key_out) = req.recovery_key_out {
            let _ = fs::remove_file(key_out);
        }
        return Err(fail);
    }

    let mut body = honesty("PassphraseRotated");
    body.insert("vault_id".into(), json!(keys.vault_id()));
    body.insert("vault_format".into(), json!(session.vault_format));
    body.insert("new_effect".into(), json!(true));
    body.insert(
        "recovery_key_rotated".into(),
        json!(req.rotate_recovery_key),
    );
    if let Some(ref key_out) = req.recovery_key_out {
        body.insert(
            "recovery_key_out".into(),
            json!(key_out.display().to_string()),
        );
    } else if let Some((_, ref rec_str)) = new_recovery {
        body.insert("recovery_key".into(), json!(rec_str.as_str()));
    }
    apply_format_honesty(&mut body, session.vault_format, session.protection);
    Ok(Report {
        code: EXIT_OK,
        body: Value::Object(body),
    })
}

pub fn hold_vault(path: &Path, hooks: Hooks) -> Report {
    match hold_inner(path, hooks) {
        Ok(report) => report,
        Err(fail) => demote_unscoped(fail).into_report(),
    }
}

fn hold_inner(path: &Path, hooks: Hooks) -> Result<Report, Fail> {
    if hooks.stop_at.as_deref() != Some("lock_held") {
        return Err(Fail::new(EXIT_USAGE, "Usage", "hold_requires_lock_held"));
    }
    let session = open_session(path)?;
    let mut hooks = HookRun::new(hooks);
    hooks.stop(
        "lock_held",
        map_of(&[
            ("published", json!(false)),
            ("db_committed", json!(false)),
            ("bytes_written", json!(0)),
        ]),
    )?;
    let mut body = honesty("Held");
    body.insert("new_effect".into(), json!(false));
    let _session = session;
    Ok(Report {
        code: EXIT_OK,
        body: Value::Object(body),
    })
}

pub struct ImportRequest {
    pub vault: PathBuf,
    pub command_id: String,
    pub batch_id: Option<String>,
    pub media_type: String,
    pub source: PathBuf,
    pub display_name: Option<String>,
    pub auth: AuthInput,
    pub hooks: Hooks,
}

pub fn import_file(req: ImportRequest) -> Report {
    match import_inner(req) {
        Ok(body) => Report {
            code: EXIT_OK,
            body,
        },
        Err(fail) => note_uncommitted(fail).into_report(),
    }
}

fn import_inner(req: ImportRequest) -> Result<Value, Fail> {
    validate_hook_names(
        req.hooks.stop_at.as_deref(),
        req.hooks.inject_point.as_deref(),
        IMPORT_STOPS,
        RECOGNIZED_INJECTS,
        IMPORT_INJECTS,
    )?;
    if !is_command_id(&req.command_id) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_command_id"));
    }
    if !is_media_type(&req.media_type) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_media_type"));
    }
    if let Some(batch) = &req.batch_id {
        if !is_command_id(batch) {
            return Err(Fail::new(EXIT_USAGE, "Usage", "bad_batch_id"));
        }
    }
    if let Ok(4) = accept_wal_format(&req.vault.join("vault.db")) {
        return Err(Fail::new(
            EXIT_VERSION,
            "VersionUnsupported",
            "format_4_refuses_import",
        )
        .extra("new_effect", json!(false))
        .extra("vault_format", json!(4))
        .extra("created_new_vault", json!(false)));
    }
    if let Ok(5) = accept_wal_format(&req.vault.join("vault.db")) {
        return Err(Fail::new(
            EXIT_VERSION,
            "VersionUnsupported",
            "format_5_refuses_import",
        )
        .extra("new_effect", json!(false))
        .extra("vault_format", json!(5))
        .extra("created_new_vault", json!(false)));
    }
    let session = open_session_with_auth(&req.vault, &req.auth)?;
    let reconciled = journal::reconcile_with_cipher(&session.root, &session.conn, &session.cipher)?;
    let journal_unlisted = reconciled.journal_unlisted.clone();
    let label_misses = reconciled.misses;
    if let Some(existing) =
        store::command_with_cipher(&session.conn, &req.command_id, &session.cipher)
            .map_err(|err| unseen_db(err, "command_lookup"))?
    {
        return match replay_committed(&session, &req, &existing) {
            Ok(body) => Ok(stamp_journal_list(
                stamp_label_misses_value(body, &label_misses),
                journal_unlisted.as_deref(),
            )),
            Err(fail) => Err(stamp_journal_list_fail(
                stamp_label_misses_fail(fail, &label_misses),
                journal_unlisted.as_deref(),
            )),
        };
    }
    decide::reject_if_t3_command(&session.conn, &req.command_id, &session.cipher)?;
    let meta = require_new_source(&req.source)?;
    let display_default = req
        .source
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("source")
        .to_string();
    let display_name = req.display_name.clone().unwrap_or(display_default);
    if !is_display_name(&display_name) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_display_name"));
    }

    let mut hooks = HookRun::new(req.hooks.clone());
    let mut journal = load_or_new_journal(&session.root, &req, &display_name, &session.cipher)?;
    if journal.kind != "import" {
        return Err(Fail::new(
            EXIT_REJECTED,
            "Rejected",
            "command_kind_conflict",
        ));
    }
    if let Some(media) = &journal.media_type {
        if media != &req.media_type {
            return Err(Fail::new(EXIT_REJECTED, "Rejected", "payload_conflict")
                .extra("command_id", json!(req.command_id))
                .extra("preservation", json!("not_preserved")));
        }
    }
    journal.media_type = Some(req.media_type.clone());
    journal.external_path = Some(req.source.display().to_string());
    if journal.display_name.is_none() {
        journal.display_name = Some(display_name.clone());
    }
    if journal.batch_id.is_none() {
        journal.batch_id = Some(match &req.batch_id {
            Some(id) => id.clone(),
            None => ids::random_id("b_").map_err(|err| io_fail(err, "random"))?,
        });
    }
    if journal.occurrence_id.is_none() {
        journal.occurrence_id = Some(ids::random_id("occ_").map_err(|err| io_fail(err, "random"))?);
    }
    journal.generation = 1;
    journal.state = "started".into();
    journal.reason = None;
    journal::write_with_cipher(&session.root, &journal, &session.cipher)?;

    let mut phase = Phase { published: false };
    let result = import_attempt(
        &session,
        &req,
        &mut journal,
        &mut hooks,
        &mut phase,
        meta.len(),
    );
    match result {
        Ok(value) => Ok(stamp_journal_list(value, journal_unlisted.as_deref())),
        Err(fail) => Err(unwind(
            &session.root,
            &mut journal,
            &phase,
            fail,
            &session.cipher,
        )?),
    }
}

fn import_attempt(
    session: &Session,
    req: &ImportRequest,
    journal: &mut Journal,
    hooks: &mut HookRun,
    phase: &mut Phase,
    expected_len: u64,
) -> Result<Value, Fail> {
    let command_id = req.command_id.clone();
    hooks.stop(
        "before_copy",
        checkpoint_map(&command_id, 0, Some(expected_len), None, false, false),
    )?;
    if take_cancel(
        &session.root,
        &command_id,
        journal.generation,
        "preservation",
    )? {
        return Err(cancelled());
    }
    journal.state = "copying".into();
    journal::write_with_cipher(&session.root, journal, &session.cipher)?;
    let staging = staging_path(&session.root, &command_id);
    let _ = fs::remove_file(&staging);
    let mut staged_object_id: Option<String> = None;
    let (hash, len) = if session.cipher.is_encrypted() {
        let mut candidate_id = journal
            .object_id
            .clone()
            .filter(|id| is_prefixed_id(id, "obj_"))
            .unwrap_or_default();
        if candidate_id.is_empty() || session.root.join("objects").join(&candidate_id).exists() {
            candidate_id = ids::random_id("obj_").map_err(|err| io_fail(err, "random"))?;
        }
        let pair = copy_source_encrypted(&req.source, &staging, &candidate_id, &session.cipher)?;
        staged_object_id = Some(candidate_id);
        pair
    } else {
        copy_source(
            &req.source,
            &staging,
            hooks,
            &session.root,
            &command_id,
            journal.generation,
            expected_len,
        )?;
        if take_cancel(
            &session.root,
            &command_id,
            journal.generation,
            "preservation",
        )? {
            return Err(cancelled());
        }
        sha256_file(&staging).map_err(|err| io_fail(err, "hash_staging"))?
    };
    journal.content_sha256 = Some(hash.clone());
    journal.byte_length = Some(len as i64);
    journal::write_with_cipher(&session.root, journal, &session.cipher)?;
    hooks.inject(
        "after_staging_fsync",
        checkpoint_map(&command_id, len, Some(len), Some(&hash), false, false),
    )?;
    hooks.stop(
        "after_copy_before_publish",
        checkpoint_map(&command_id, len, Some(len), Some(&hash), false, false),
    )?;
    let fingerprint = fingerprint(&["import", &hash, &req.media_type]);
    if let Some(previous) = &journal.payload_fingerprint {
        if previous != &fingerprint {
            return Err(Fail::new(EXIT_REJECTED, "Rejected", "payload_conflict")
                .extra("command_id", json!(command_id))
                .extra("preservation", json!("not_preserved")));
        }
    }
    journal.payload_fingerprint = Some(fingerprint.clone());
    journal.content_sha256 = Some(hash.clone());
    journal.byte_length = Some(len as i64);

    let existing = store::object_by_hash_with_cipher(
        &session.conn,
        session.vault_format,
        &hash,
        &session.cipher,
    )
    .map_err(|err| db_fail(err, "object_lookup"))?;
    let (object_id, storage_reused) = if let Some(object) = existing {
        refuse_unreached_object_fsync(hooks)?;
        require_hosted_object_with_cipher(
            &session.root,
            &object,
            &hash,
            object.byte_length,
            &session.cipher,
        )?;
        (object.object_id, true)
    } else if let Some(orphan) =
        find_orphan_with_hash_with_cipher(&session.root, &session.conn, &hash, &session.cipher)?
    {
        refuse_unreached_object_fsync(hooks)?;
        (orphan, true)
    } else {
        let object_id = if let Some(id) = staged_object_id {
            id
        } else {
            let mut id = journal
                .object_id
                .clone()
                .filter(|id| is_prefixed_id(id, "obj_"))
                .unwrap_or_default();
            if id.is_empty() || session.root.join("objects").join(&id).exists() {
                id = ids::random_id("obj_").map_err(|err| io_fail(err, "random"))?;
            }
            id
        };
        let dest = session.root.join("objects").join(&object_id);
        fs::hard_link(&staging, &dest).map_err(|err| io_fail(err, "publish_object"))?;
        phase.published = true;
        hooks.inject(
            "object_fsync",
            checkpoint_map(&command_id, len, Some(len), Some(&hash), true, false),
        )?;
        crate::platform::sync_file(&dest).map_err(|err| io_fail(err, "object_fsync"))?;
        fsutil::fsync_dir(dest.parent().unwrap_or(&session.root))
            .map_err(|err| io_fail(err, "object_dir_fsync"))?;
        (object_id, false)
    };

    journal.object_id = Some(object_id.clone());
    journal.storage_reused = Some(storage_reused);
    journal.state = "object_ready".into();
    journal::write_with_cipher(&session.root, journal, &session.cipher)?;
    let _ = fs::remove_file(&staging);

    hooks.stop(
        "object_ready",
        checkpoint_map(&command_id, len, Some(len), Some(&hash), true, false),
    )?;
    hooks.stop(
        "before_db_commit",
        checkpoint_map(&command_id, len, Some(len), Some(&hash), true, false),
    )?;
    if take_cancel(
        &session.root,
        &command_id,
        journal.generation,
        "preservation",
    )? {
        return Err(cancelled());
    }

    let committed = {
        let tx = session
            .conn
            .unchecked_transaction()
            .map_err(|err| db_fail(err, "begin"))?;
        if store::command_with_cipher(&tx, &command_id, &session.cipher)
            .map_err(|err| db_fail(err, "command_recheck"))?
            .is_some()
        {
            return Err(Fail::new(EXIT_REJECTED, "Rejected", "command_race"));
        }
        if store::object_by_hash_with_cipher(&tx, session.vault_format, &hash, &session.cipher)
            .map_err(|err| db_fail(err, "object_recheck"))?
            .is_none()
        {
            let relpath = canonical_object_relpath(&object_id)
                .ok_or_else(|| Fail::new(EXIT_REJECTED, "Rejected", "bad_object_id"))?;
            store::insert_object_with_cipher(
                &tx,
                session.vault_format,
                &ObjectRow {
                    object_id: object_id.clone(),
                    content_sha256: hash.clone(),
                    byte_length: len as i64,
                    relpath,
                },
                &session.cipher,
            )
            .map_err(|err| db_fail(err, "insert_object"))?;
        }
        let source = if let Some(source) =
            store::source_by_hash_with_cipher(&tx, session.vault_format, &hash, &session.cipher)
                .map_err(|err| db_fail(err, "source_lookup"))?
        {
            source
        } else {
            let source_id = ids::random_id("src_").map_err(|err| io_fail(err, "random"))?;
            let source = SourceRow {
                source_id,
                object_id: object_id.clone(),
                content_sha256: hash.clone(),
                byte_length: len as i64,
                media_type: req.media_type.clone(),
                user_marker: None,
            };
            store::insert_source_with_cipher(&tx, session.vault_format, &source, &session.cipher)
                .map_err(|err| db_fail(err, "insert_source"))?;
            source
        };
        let occurrence_id = journal.occurrence_id.clone().ok_or_else(|| {
            Fail::new(EXIT_NOT_PRESERVED, "NotPreserved", "missing_occurrence_id")
        })?;
        let recorded_at = now_ms();
        store::insert_occurrence_with_cipher(
            &tx,
            &OccurrenceRow {
                occurrence_id: occurrence_id.clone(),
                source_id: source.source_id.clone(),
                command_id: command_id.clone(),
                batch_id: journal.batch_id.clone().unwrap_or_default(),
                display_name: journal
                    .display_name
                    .clone()
                    .unwrap_or(display_name_fallback()),
                external_path: journal.external_path.clone(),
                storage_reused,
                recorded_at,
            },
            &session.cipher,
        )
        .map_err(|err| db_fail(err, "insert_occurrence"))?;
        let result = import_result(
            &command_id,
            &source,
            &occurrence_id,
            storage_reused,
            journal,
            session.vault_format,
            session.protection,
        );
        let encoded = serde_json::to_string(&result)
            .map_err(|_| Fail::new(EXIT_NOT_PRESERVED, "NotPreserved", "result_encode"))?;
        store::insert_command_with_cipher(
            &tx,
            &CommandRow {
                command_id: command_id.clone(),
                kind: "import".into(),
                payload_fingerprint: fingerprint,
                result_json: encoded,
                outcome: "Committed".into(),
            },
            recorded_at,
            &session.cipher,
        )
        .map_err(|err| db_fail(err, "insert_command"))?;
        hooks.inject(
            "db_commit",
            checkpoint_map(&command_id, len, Some(len), Some(&hash), true, false),
        )?;
        match tx.commit() {
            Ok(()) => result,
            Err(err) => return settle_commit(&session.root, &command_id, err, &session.cipher),
        }
    };
    finish_after_commit(committed, || {
        hooks.stop(
            "after_db_commit",
            checkpoint_map(&command_id, len, Some(len), Some(&hash), true, true),
        )?;
        journal.state = "committed".into();
        journal.reason = None;
        journal::write_with_cipher(&session.root, journal, &session.cipher)?;
        hooks.stop(
            "before_receipt",
            checkpoint_map(&command_id, len, Some(len), Some(&hash), true, true),
        )?;
        Ok(())
    })
}

pub struct MarkerRequest {
    pub vault: PathBuf,
    pub command_id: String,
    pub source_id: String,
    pub value: String,
    pub auth: AuthInput,
    pub hooks: Hooks,
}

pub fn set_marker(req: MarkerRequest) -> Report {
    match marker_inner(req) {
        Ok(body) => Report {
            code: EXIT_OK,
            body,
        },
        Err(fail) => note_uncommitted(fail).into_report(),
    }
}

fn marker_inner(req: MarkerRequest) -> Result<Value, Fail> {
    validate_hook_names(
        req.hooks.stop_at.as_deref(),
        req.hooks.inject_point.as_deref(),
        MARKER_STOPS,
        RECOGNIZED_INJECTS,
        MARKER_INJECTS,
    )?;
    if !is_command_id(&req.command_id) || !is_prefixed_id(&req.source_id, "src_") {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_id"));
    }
    if req.value.is_empty() || req.value.len() > 500 || req.value.contains(['\0', '\n', '\r']) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_marker"));
    }
    let session = open_session_with_auth(&req.vault, &req.auth)?;
    let fingerprint = fingerprint(&["marker", &req.source_id, &req.value]);
    let expected_fp = session
        .cipher
        .dedup_key("payload_fingerprint", &fingerprint);
    if let Some(existing) =
        store::command_with_cipher(&session.conn, &req.command_id, &session.cipher)
            .map_err(|err| unseen_db(err, "command_lookup"))?
    {
        if req.hooks.inject_point.is_some() || req.hooks.stop_at.is_some() {
            return Err(Fail::new(
                EXIT_FAULT_MISSED,
                "FaultNotReached",
                "command_already_committed",
            )
            .extra("injected", json!(req.hooks.inject_point.is_some()))
            .extra("new_effect", json!(false))
            .extra("command_id", json!(req.command_id)));
        }
        let source =
            store::source_by_id_with_cipher(&session.conn, &req.source_id, &session.cipher)
                .map_err(|err| unseen_db(err, "source_lookup"))?
                .ok_or_else(|| {
                    Fail::new(EXIT_RECOVERY, "RecoveryRequired", "source_row_missing")
                        .extra("new_effect", json!(false))
                })?;
        confirm_source_bytes(&session, &source, &req.command_id)?;
        if existing.payload_fingerprint != expected_fp {
            return Err(checked_conflict(&req.command_id, &source));
        }
        return already_committed(&existing);
    }
    decide::reject_if_t3_command(&session.conn, &req.command_id, &session.cipher)?;
    let source = store::source_by_id_with_cipher(&session.conn, &req.source_id, &session.cipher)
        .map_err(|err| unseen_db(err, "source_lookup"))?
        .ok_or_else(|| {
            Fail::new(EXIT_REJECTED, "Rejected", "unknown_source")
                .extra("source_id", json!(req.source_id))
        })?;
    let existing_journal = journal::path(&session.root, &req.command_id);
    if existing_journal.exists() {
        let existing =
            journal::read_file_with_cipher(&existing_journal, &session.cipher).map_err(|_| {
                Fail::new(EXIT_RECOVERY, "RecoveryRequired", "journal_invalid")
                    .extra("new_effect", json!(false))
            })?;
        if existing.kind != "marker" {
            return Err(
                Fail::new(EXIT_REJECTED, "Rejected", "command_kind_conflict")
                    .extra("new_effect", json!(false)),
            );
        }
    }
    let mut journal = Journal {
        command_id: req.command_id.clone(),
        kind: "marker".into(),
        generation: 1,
        state: "started".into(),
        batch_id: None,
        display_name: None,
        external_path: None,
        media_type: None,
        occurrence_id: None,
        object_id: Some(source.object_id.clone()),
        content_sha256: Some(source.content_sha256.clone()),
        byte_length: Some(source.byte_length),
        payload_fingerprint: Some(fingerprint.clone()),
        storage_reused: None,
        reason: None,
        marker_value: Some(req.value.clone()),
        source_id: Some(req.source_id.clone()),
    };
    journal::write_with_cipher(&session.root, &journal, &session.cipher)?;
    let mut hooks = HookRun::new(req.hooks.clone());
    hooks.stop(
        "before_db_commit",
        checkpoint_map(&req.command_id, 0, None, None, false, false),
    )?;
    let recorded_at = now_ms();
    let committed = {
        let tx = session
            .conn
            .unchecked_transaction()
            .map_err(|err| db_fail(err, "begin"))?;
        let updated =
            store::update_marker_with_cipher(&tx, &req.source_id, &req.value, &session.cipher)
                .map_err(|err| db_fail(err, "update_marker"))?;
        if updated != 1 {
            return Err(Fail::new(EXIT_REJECTED, "Rejected", "unknown_source"));
        }
        let result = marker_result(
            &req,
            &source,
            recorded_at,
            session.vault_format,
            session.protection,
        );
        store::insert_command_with_cipher(
            &tx,
            &CommandRow {
                command_id: req.command_id.clone(),
                kind: "marker".into(),
                payload_fingerprint: fingerprint,
                result_json: serde_json::to_string(&result)
                    .map_err(|_| Fail::new(EXIT_NOT_PRESERVED, "NotPreserved", "result_encode"))?,
                outcome: "Committed".into(),
            },
            recorded_at,
            &session.cipher,
        )
        .map_err(|err| db_fail(err, "insert_command"))?;
        hooks.inject(
            "db_commit",
            checkpoint_map(&req.command_id, 0, None, None, false, false),
        )?;
        match tx.commit() {
            Ok(()) => result,
            Err(err) => return settle_commit(&session.root, &req.command_id, err, &session.cipher),
        }
    };
    finish_after_commit(committed, || {
        hooks.stop(
            "after_db_commit",
            checkpoint_map(&req.command_id, 0, None, None, false, true),
        )?;
        journal.state = "committed".into();
        journal::write_with_cipher(&session.root, &journal, &session.cipher)?;
        hooks.stop(
            "before_receipt",
            checkpoint_map(&req.command_id, 0, None, None, false, true),
        )?;
        Ok(())
    })
}

pub struct ReadRequest {
    pub vault: PathBuf,
    pub source_id: String,
    pub out: PathBuf,
    pub auth: AuthInput,
}

pub fn read_source(req: ReadRequest) -> Report {
    match read_inner(req) {
        Ok(body) => Report {
            code: EXIT_OK,
            body,
        },
        Err(fail) => demote_unscoped(fail).into_report(),
    }
}

fn read_inner(req: ReadRequest) -> Result<Value, Fail> {
    if !is_prefixed_id(&req.source_id, "src_") {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_source_id"));
    }
    let session = open_session_with_auth(&req.vault, &req.auth)?;
    let source = store::source_by_id_with_cipher(&session.conn, &req.source_id, &session.cipher)
        .map_err(|err| unseen_db(err, "source_lookup"))?
        .ok_or_else(|| Fail::new(EXIT_REJECTED, "Rejected", "unknown_source"))?;
    let object = lookup_object(&session, &source.object_id)?;
    let facts = facts::object_facts_with_cipher(
        &session.root,
        &source.object_id,
        Some(&object.relpath),
        &source.content_sha256,
        source.byte_length,
        &session.cipher,
    );
    if facts.id_rejected {
        return Err(
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "object_id_rejected")
                .extra("source_id", json!(source.source_id)),
        );
    }
    if let Some(message) = &facts.io_error {
        return Err(
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "object_unreadable")
                .extra("source_id", json!(source.source_id))
                .extra("os_error", json!(message))
                .extra("new_effect", json!(false)),
        );
    }
    if facts.missing {
        return Err(
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "object_missing")
                .extra("source_id", json!(source.source_id))
                .extra("object_id", json!(source.object_id)),
        );
    }
    if let Some(detail) = &facts.auth_error {
        return Err(
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "ciphertext_auth_failed")
                .extra("source_id", json!(source.source_id))
                .extra("object_id", json!(source.object_id))
                .extra("detail", json!(detail)),
        );
    }
    if !facts.hash_matches || !facts.length_matches {
        return Err(
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "hash_mismatch")
                .extra("source_id", json!(source.source_id))
                .extra("object_id", json!(source.object_id))
                .extra("expected_sha256", json!(source.content_sha256))
                .extra("actual_sha256", json!(facts.actual_hash)),
        );
    }
    let relpath = facts.canonical_relpath.clone().unwrap_or_default();
    let path_rejected = facts.relpath_differs;
    let file_path = session.root.join(&relpath);
    let hash = facts.actual_hash.clone().unwrap_or_default();
    let len = facts.actual_len.unwrap_or(0);
    match place_output(&session.root, &req.out) {
        Place::Inside => {
            return Err(Fail::new(EXIT_REJECTED, "Rejected", "output_inside_vault"));
        }
        Place::Unresolved(message) => {
            return Err(Fail::new(EXIT_REJECTED, "Rejected", "output_unresolved")
                .extra("os_error", json!(message)));
        }
        Place::MissingParent => {
            return Err(Fail::new(
                EXIT_REJECTED,
                "Rejected",
                "output_parent_missing",
            ));
        }
        Place::Exists => {
            return Err(Fail::new(EXIT_REJECTED, "Rejected", "output_exists"));
        }
        Place::Create => {}
    }
    if let Err(err) =
        copy_exclusive_decrypted(&session.cipher, &source.object_id, &file_path, &req.out)
    {
        return Err(match err {
            FreshCopy::Exists => Fail::new(EXIT_REJECTED, "Rejected", "output_exists"),
            FreshCopy::Io {
                err,
                cleanup,
                cleanup_error,
            } => {
                let mut fail = Fail::new(EXIT_INTEGRITY, "IntegrityAlert", "io_error")
                    .extra("during", json!("read_copy"))
                    .extra("os_error", json!(err.to_string()))
                    .extra("preservation", json!(PRESERVED))
                    .extra("object_intact", json!(true))
                    .extra("new_effect", json!(false))
                    .extra("injected", json!(false))
                    .extra("output_written", json!(false))
                    .extra("output_cleanup", json!(cleanup))
                    .extra("source_id", json!(source.source_id))
                    .extra("object_id", json!(source.object_id))
                    .extra("content_sha256", json!(hash));
                if let Some(message) = cleanup_error {
                    fail = fail.extra("output_cleanup_error", json!(message));
                }
                fail
            }
        });
    }
    let mut body = honesty("Read");
    body.insert("source_id".into(), json!(source.source_id));
    body.insert("object_id".into(), json!(source.object_id));
    body.insert("content_sha256".into(), json!(hash));
    body.insert("hash_alg".into(), json!("sha256"));
    body.insert("byte_length".into(), json!(len));
    body.insert("preservation".into(), json!(PRESERVED));
    body.insert("arrangement".into(), json!(NOT_ARRANGED));
    body.insert("searchability".into(), json!(NOT_SEARCHABLE));
    body.insert("object_path_rejected".into(), json!(path_rejected));
    body.insert("new_effect".into(), json!(false));
    apply_format_honesty(&mut body, session.vault_format, session.protection);
    Ok(Value::Object(body))
}

enum Place {
    Inside,
    Unresolved(String),
    MissingParent,
    Exists,
    Create,
}

/// Where a new `--out` file would be created, before this call creates anything.
/// Ancestor symlinks and junctions are followed. The final component is not.
/// Identity is the OS directory identity (`(dev, ino)` on Linux; 128-bit
/// `FILE_ID_INFO` on Windows), never a string prefix.
fn place_output(vault: &Path, dst: &Path) -> Place {
    let vault_id = match vault_identity(vault) {
        Ok(id) => id,
        Err(err) => return Place::Unresolved(err.to_string()),
    };
    let abs = match absolute_existing_base(dst) {
        Ok(path) => path,
        Err(err) => return Place::Unresolved(err.to_string()),
    };
    let (mut cur, mut parts) = root_and_parts(&abs);
    let Some(file_name) = parts.pop() else {
        return Place::Unresolved("output path has no final component".into());
    };
    let mut missing = false;
    for part in parts {
        if missing {
            break;
        }
        let next = if cfg!(windows) && part == ".." {
            match cur.parent() {
                Some(parent) => parent.to_path_buf(),
                None => cur.clone(),
            }
        } else {
            cur.join(&part)
        };
        match fs::symlink_metadata(&next) {
            Ok(_) => match resolved_directory(&next) {
                Ok(dir) => cur = dir,
                Err(err) => return Place::Unresolved(err.to_string()),
            },
            Err(err) if err.kind() == io::ErrorKind::NotFound => missing = true,
            Err(err) => return Place::Unresolved(err.to_string()),
        }
    }
    match directory_is_vault_or_inside(vault_id, &cur) {
        Ok(true) => return Place::Inside,
        Ok(false) => {}
        Err(err) => return Place::Unresolved(err.to_string()),
    }
    if missing {
        return Place::MissingParent;
    }
    match fs::symlink_metadata(cur.join(file_name)) {
        Ok(_) => Place::Exists,
        Err(err) if err.kind() == io::ErrorKind::NotFound => Place::Create,
        Err(err) => Place::Unresolved(err.to_string()),
    }
}

fn vault_identity(vault: &Path) -> io::Result<crate::platform::DirectoryId> {
    let real = fs::canonicalize(vault)?;
    directory_id(&real)
}

fn absolute_existing_base(path: &Path) -> io::Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(std::env::current_dir()?.join(path))
    }
}

fn root_and_parts(path: &Path) -> (PathBuf, Vec<OsString>) {
    let mut root = PathBuf::new();
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => root.push(prefix.as_os_str()),
            Component::RootDir => root.push(component.as_os_str()),
            Component::CurDir => {}
            Component::Normal(part) => parts.push(part.to_os_string()),
            Component::ParentDir => parts.push(OsString::from("..")),
        }
    }
    if root.as_os_str().is_empty() {
        root.push(std::path::MAIN_SEPARATOR_STR);
    }
    (root, parts)
}

fn resolved_directory(path: &Path) -> io::Result<PathBuf> {
    let real = fs::canonicalize(path)?;
    let meta = fs::metadata(&real)?;
    if !meta.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "output ancestor is not a directory",
        ));
    }
    Ok(real)
}

fn directory_id(path: &Path) -> io::Result<crate::platform::DirectoryId> {
    crate::platform::directory_id(path)
}

fn directory_is_vault_or_inside(
    vault_id: crate::platform::DirectoryId,
    dir: &Path,
) -> io::Result<bool> {
    let mut cursor = fs::canonicalize(dir)?;
    for _ in 0..256 {
        let cur_id = directory_id(&cursor)?;
        if cur_id == vault_id {
            return Ok(true);
        }
        #[cfg(target_os = "linux")]
        let parent = cursor.join("..");
        #[cfg(target_os = "windows")]
        let Some(parent) = cursor.parent().map(Path::to_path_buf) else {
            return Ok(false);
        };
        if directory_id(&parent)? == cur_id {
            return Ok(false);
        }
        let next = fs::canonicalize(&parent)?;
        if next == cursor {
            return Ok(false);
        }
        cursor = next;
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "output directory identity did not resolve",
    ))
}

enum FreshCopy {
    Exists,
    Io {
        err: io::Error,
        cleanup: &'static str,
        cleanup_error: Option<String>,
    },
}

/// Create `dst` only when its final component is absent. An existing file,
/// directory, or symlink — dangling or not — is left untouched. Linux
/// `O_CREAT|O_EXCL|O_NOFOLLOW` covers a name that appears after the check.
/// `output_written` is not this function's concern: `cleanup` says whether a
/// file this call created was removed.
fn copy_exclusive_decrypted(
    cipher: &VaultCipher,
    object_id: &str,
    src: &Path,
    dst: &Path,
) -> Result<(), FreshCopy> {
    match fs::symlink_metadata(dst) {
        Ok(_) => return Err(FreshCopy::Exists),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(FreshCopy::Io {
                err,
                cleanup: "not_created",
                cleanup_error: None,
            })
        }
    }
    let mut writer = crate::platform::open_new_nofollow(dst).map_err(|err| {
        if err.kind() == io::ErrorKind::AlreadyExists || refused_output(&err) {
            FreshCopy::Exists
        } else {
            FreshCopy::Io {
                err,
                cleanup: "not_created",
                cleanup_error: None,
            }
        }
    })?;
    let copied = (|| -> io::Result<()> {
        let permissions = fs::metadata(src)?.permissions();
        cipher
            .copy_decrypted_object(object_id, src, &mut writer)
            .map_err(|err| match err {
                CryptoError::Io(io_err) => io_err,
                other => io::Error::new(io::ErrorKind::InvalidData, other.to_string()),
            })?;
        writer.flush()?;
        writer.set_permissions(permissions)?;
        Ok(())
    })();
    if let Err(err) = copied {
        let (cleanup, cleanup_error) = match fs::remove_file(dst) {
            Ok(()) => ("removed", None),
            Err(remove_err) => ("failed", Some(remove_err.to_string())),
        };
        return Err(FreshCopy::Io {
            err,
            cleanup,
            cleanup_error,
        });
    }
    Ok(())
}

fn refused_output(err: &io::Error) -> bool {
    crate::platform::exclusive_create_refused(err)
}

pub struct CancelRequest {
    pub vault: PathBuf,
    pub command_id: String,
    pub generation: i64,
    pub kind: String,
    pub auth: AuthInput,
}

pub fn cancel_command(req: CancelRequest) -> Report {
    match cancel_inner(req) {
        Ok(report) => report,
        Err(fail) => note_uncommitted(fail).into_report(),
    }
}

fn cancel_inner(req: CancelRequest) -> Result<Report, Fail> {
    if !is_command_id(&req.command_id) || req.generation < 1 {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_cancel"));
    }
    if req.kind == "fragment" {
        return fragment::cancel_fragment(req);
    }
    if req.kind == "extraction" {
        let session = open_session_with_auth(&req.vault, &req.auth)?;
        let _session = session;
        return Err(
            Fail::new(EXIT_REJECTED, "Rejected", "extraction_cancel_not_available")
                .extra("preservation_unchanged", json!(true))
                .extra("cancel_applied", json!(false))
                .extra("kind", json!("extraction")),
        );
    }
    if req.kind != "preservation" {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_cancel_kind"));
    }
    let (_, banner) = vault_shape(&req.vault)?;
    inspect_version_readonly_with_banner(&req.vault, banner)?;
    let lock = match lockfile::VaultLock::try_acquire(&req.vault.join("writer.lock"))
        .map_err(|err| unseen_io(err, "lock"))?
    {
        Some(lock) => lock,
        None => return cancel_without_lock(&req, banner),
    };
    let _lock = lock;
    let version = accept_wal_format_with_banner(&req.vault.join("vault.db"), banner)?;
    let conn = open_writer(&req.vault)?;
    let protection = match banner {
        VaultBannerKind::Synthetic => None,
        VaultBannerKind::Production(mode) => Some(mode),
    };
    let cipher = unlock_cipher(&conn, version, protection, &req.auth)?;
    if let Some(existing) = store::command_with_cipher(&conn, &req.command_id, &cipher)
        .map_err(|err| unseen_db(err, "command_lookup"))?
    {
        let generation = result_generation(&existing.result_json)?;
        if generation != req.generation {
            return Err(Fail::new(EXIT_REJECTED, "Rejected", "generation_mismatch")
                .extra("cancel_applied", json!(false)));
        }
        let mut body = already_committed(&existing)?;
        if let Some(map) = body.as_object_mut() {
            map.insert("cancel_applied".into(), json!(false));
            map.insert("outcome".into(), json!("AlreadyCommitted"));
        }
        return Ok(Report {
            code: EXIT_OK,
            body,
        });
    }
    let path = journal_path(&req.vault, &req.command_id);
    if !path.exists() {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "unknown_command")
            .extra("cancel_applied", json!(false))
            .extra("preservation", json!("not_preserved")));
    }
    let mut journal = journal::read_file_with_cipher(&path, &cipher).map_err(|_| {
        Fail::new(EXIT_RECOVERY, "RecoveryRequired", "journal_invalid")
            .extra("cancel_applied", json!(false))
    })?;
    if journal.kind == "fragment"
        || journal.kind == "decision"
        || journal.kind == "html"
        || journal.kind == "pdf"
        || journal.kind == "csv"
    {
        return Err(fragment_journal_conflict());
    }
    if journal.generation != req.generation {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "generation_mismatch")
            .extra("cancel_applied", json!(false)));
    }
    journal.state = "aborted".into();
    journal.reason = Some("cancelled".into());
    journal::write_with_cipher(&req.vault, &journal, &cipher)?;
    let _ = fs::remove_file(staging_path(&req.vault, &req.command_id));
    let _ = fs::remove_file(req.vault.join("control").join(&req.command_id));
    let mut body = honesty("Cancelled");
    body.insert("command_id".into(), json!(req.command_id));
    body.insert("generation".into(), json!(req.generation));
    body.insert("cancel_applied".into(), json!(true));
    body.insert("preservation".into(), json!("not_preserved"));
    body.insert("arrangement".into(), json!("not_arranged"));
    body.insert("searchability".into(), json!("not_searchable"));
    body.insert("new_effect".into(), json!(false));
    apply_format_honesty(&mut body, version, protection);
    Ok(Report {
        code: EXIT_OK,
        body: Value::Object(body),
    })
}

fn vault_shape(path: &Path) -> Result<(i64, VaultBannerKind), Fail> {
    let banner = inspect_vault_banner(path)?;
    if !sqlite_header_ok(&path.join("vault.db"))? {
        return Err(Fail::new(EXIT_DAMAGED, "ReadOnlyDamaged", "sqlite_header")
            .extra("created_new_vault", json!(false)));
    }
    let magic = filesystem_magic(path).map_err(|err| unseen_io(err, "statfs"))?;
    if network_filesystem(magic) {
        return Err(unsupported_fs(magic));
    }
    Ok((magic, banner))
}

fn guard_vault(path: &Path) -> Result<i64, Fail> {
    let (magic, banner) = vault_shape(path)?;
    inspect_version_readonly_with_banner(path, banner)?;
    Ok(magic)
}

fn acquire_writer_lock(path: &Path) -> Result<lockfile::VaultLock, Fail> {
    lockfile::VaultLock::try_acquire(&path.join("writer.lock"))
        .map_err(|err| unseen_io(err, "lock"))?
        .ok_or_else(|| {
            Fail::new(EXIT_LOCKED, "Locked", "writer_busy").extra("created_new_vault", json!(false))
        })
}

/// One read of a vault. The connection is declared before the lock so it
/// closes first. `BEGIN` keeps sources, facts, candidates, and decision
/// history on that connection. A writer either commits before this lock or
/// waits until the read drops it.
struct ReviewRead {
    conn: Connection,
    _lock: VaultLock,
    protection: Option<ProtectionMode>,
    cipher: VaultCipher,
}

impl ReviewRead {
    fn connection(&self) -> &Connection {
        &self.conn
    }

    fn protection(&self) -> Option<ProtectionMode> {
        self.protection
    }

    fn cipher(&self) -> &VaultCipher {
        &self.cipher
    }
}

fn open_review_read(vault: &Path, auth: &AuthInput) -> Result<(ReviewRead, i64), Fail> {
    let (_, banner) = vault_shape(vault)?;
    let lock = acquire_writer_lock(vault)?;
    let db = vault.join("vault.db");
    let uri = wal_visible_uri(&db)?;
    let conn = Connection::open_with_flags(
        &uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|err| busy_is_locked(err, "sqlite_unreadable", false))?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(0));
    conn.execute_batch("BEGIN")
        .map_err(|err| busy_is_locked(err, "user_version_unreadable", false))?;
    let version = accept_connection_format_with_banner(&db, &conn, banner)?;
    let protection = match banner {
        VaultBannerKind::Synthetic => None,
        VaultBannerKind::Production(mode) => Some(mode),
    };
    let cipher = unlock_cipher(&conn, version, protection, auth)?;
    Ok((
        ReviewRead {
            conn,
            _lock: lock,
            protection,
            cipher,
        },
        version,
    ))
}

fn open_readonly_unlocked(
    vault: &Path,
    auth: &AuthInput,
) -> Result<(Connection, i64, Option<ProtectionMode>, VaultCipher), Fail> {
    let (_, banner) = vault_shape(vault)?;
    inspect_version_readonly_with_banner(vault, banner)?;
    let db = vault.join("vault.db");
    let uri = wal_visible_uri(&db)?;
    let conn = Connection::open_with_flags(
        &uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|err| unseen_db(err, "readonly_open"))?;
    let version = accept_connection_format_with_banner(&db, &conn, banner)?;
    let protection = match banner {
        VaultBannerKind::Synthetic => None,
        VaultBannerKind::Production(mode) => Some(mode),
    };
    let cipher = unlock_cipher(&conn, version, protection, auth)?;
    Ok((conn, version, protection, cipher))
}

fn open_session(path: &Path) -> Result<Session, Fail> {
    open_session_with_auth(path, &AuthInput::default())
}

fn open_session_with_auth(path: &Path, auth: &AuthInput) -> Result<Session, Fail> {
    let (magic, banner) = vault_shape(path)?;
    let lock = acquire_writer_lock(path)?;
    inspect_version_readonly_with_banner(path, banner)?;
    let version = accept_wal_format_with_banner(&path.join("vault.db"), banner)?;
    finish_session(path, lock, magic, version, banner, auth)
}

fn open_html_session(path: &Path, auth: &AuthInput) -> Result<Session, Fail> {
    let (magic, banner) = vault_shape(path)?;
    let lock = acquire_writer_lock(path)?;
    let version = match accept_wal_format_with_banner(&path.join("vault.db"), banner)? {
        version @ 4..=6 => version,
        version => {
            return Err(
                Fail::new(EXIT_VERSION, "VersionUnsupported", "html_requires_format_4")
                    .extra("schema_version_found", json!(version))
                    .extra("vault_format", json!(version))
                    .extra("new_effect", json!(false))
                    .extra("created_new_vault", json!(false)),
            );
        }
    };
    finish_session(path, lock, magic, version, banner, auth)
}

fn open_real_session(path: &Path, auth: &AuthInput) -> Result<Session, Fail> {
    let (magic, banner) = vault_shape(path)?;
    let lock = acquire_writer_lock(path)?;
    let version = match accept_wal_format_with_banner(&path.join("vault.db"), banner)? {
        6 => 6,
        version => {
            return Err(
                Fail::new(EXIT_VERSION, "VersionUnsupported", "requires_format_6")
                    .extra("schema_version_found", json!(version))
                    .extra("vault_format", json!(version))
                    .extra("new_effect", json!(false))
                    .extra("created_new_vault", json!(false)),
            );
        }
    };
    finish_session(path, lock, magic, version, banner, auth)
}

fn open_pdf_session(path: &Path, auth: &AuthInput) -> Result<Session, Fail> {
    let (magic, banner) = vault_shape(path)?;
    let lock = acquire_writer_lock(path)?;
    let version = match accept_wal_format_with_banner(&path.join("vault.db"), banner)? {
        version @ (5 | 6) => version,
        version => {
            return Err(
                Fail::new(EXIT_VERSION, "VersionUnsupported", "pdf_requires_format_5")
                    .extra("schema_version_found", json!(version))
                    .extra("vault_format", json!(version))
                    .extra("new_effect", json!(false))
                    .extra("created_new_vault", json!(false)),
            );
        }
    };
    finish_session(path, lock, magic, version, banner, auth)
}

fn finish_session(
    path: &Path,
    lock: lockfile::VaultLock,
    magic: i64,
    vault_format: i64,
    banner: VaultBannerKind,
    auth: &AuthInput,
) -> Result<Session, Fail> {
    let protection = match banner {
        VaultBannerKind::Synthetic => None,
        VaultBannerKind::Production(mode) => Some(mode),
    };
    let conn = open_writer(path)?;
    let cipher = unlock_cipher(&conn, vault_format, protection, auth)?;
    if vault_format >= 6 {
        let has_mail_tables = store::table_exists(&conn, "mail_accounts").unwrap_or(false)
            && store::table_exists(&conn, "mail_sync_items").unwrap_or(false);
        if !has_mail_tables {
            store::ensure_mail_tables(&conn).map_err(|err| unseen_db(err, "ensure_mail_tables"))?;
            let _ = store::checkpoint(&conn);
        }
    }
    Ok(Session {
        root: path.to_path_buf(),
        _lock: lock,
        conn,
        magic,
        vault_format,
        protection,
        cipher,
    })
}

fn unlock_cipher(
    conn: &Connection,
    vault_format: i64,
    protection: Option<ProtectionMode>,
    auth: &AuthInput,
) -> Result<VaultCipher, Fail> {
    if vault_format < 6 || protection != Some(ProtectionMode::Passphrase) {
        return Ok(VaultCipher::Plain);
    }
    let vault_id = store::meta(conn, "vault_id")
        .map_err(|err| unseen_db(err, "vault_id"))?
        .ok_or_else(|| {
            Fail::new(EXIT_DAMAGED, "ReadOnlyDamaged", "missing_vault_id")
                .extra("new_effect", json!(false))
        })?;
    if let Some(ref cached) = auth.session_cipher {
        if cached.keys().is_some_and(|k| k.vault_id() == vault_id) {
            return Ok(cached.clone());
        }
        return Err(Fail::new(EXIT_AUTH, "AuthFailed", "session_vault_mismatch")
            .extra("vault_format", json!(vault_format))
            .extra("protection", json!(crypto::PROTECTION_PASSPHRASE))
            .extra("synthetic_only", json!(false))
            .extra("new_effect", json!(false)));
    }
    let cred = map_cred_err(auth.resolve())?;
    let dek = match cred {
        Credential::None => {
            return Err(Fail::new(EXIT_AUTH, "KeyRequired", "passphrase_required")
                .extra("vault_format", json!(vault_format))
                .extra("protection", json!(crypto::PROTECTION_PASSPHRASE))
                .extra("synthetic_only", json!(false))
                .extra("locked_at_rest", json!(true))
                .extra("new_effect", json!(false)));
        }
        Credential::Passphrase(pass) => {
            let slot = store::load_keyslot(conn, "passphrase")
                .map_err(|err| unseen_db(err, "keyslot"))?
                .ok_or_else(|| {
                    Fail::new(EXIT_DAMAGED, "ReadOnlyDamaged", "missing_passphrase_slot")
                        .extra("new_effect", json!(false))
                })?;
            match crypto::unwrap_dek_with_passphrase(&vault_id, &slot, &pass) {
                Ok(dek) => dek,
                Err(CryptoError::AuthFailed) => {
                    return Err(Fail::new(EXIT_AUTH, "AuthFailed", "invalid_passphrase")
                        .extra("vault_format", json!(vault_format))
                        .extra("protection", json!(crypto::PROTECTION_PASSPHRASE))
                        .extra("synthetic_only", json!(false))
                        .extra("new_effect", json!(false)));
                }
                Err(err) => {
                    return Err(
                        Fail::new(EXIT_DAMAGED, "ReadOnlyDamaged", "keyslot_corrupt")
                            .extra("detail", json!(err.to_string()))
                            .extra("new_effect", json!(false)),
                    );
                }
            }
        }
        Credential::RecoveryKey(rec) => {
            let slot = store::load_keyslot(conn, "recovery")
                .map_err(|err| unseen_db(err, "keyslot"))?
                .ok_or_else(|| {
                    Fail::new(EXIT_DAMAGED, "ReadOnlyDamaged", "missing_recovery_slot")
                        .extra("new_effect", json!(false))
                })?;
            match crypto::unwrap_dek_with_recovery(&vault_id, &slot, &rec) {
                Ok(dek) => dek,
                Err(CryptoError::AuthFailed) => {
                    return Err(Fail::new(EXIT_AUTH, "AuthFailed", "invalid_recovery_key")
                        .extra("vault_format", json!(vault_format))
                        .extra("protection", json!(crypto::PROTECTION_PASSPHRASE))
                        .extra("synthetic_only", json!(false))
                        .extra("new_effect", json!(false)));
                }
                Err(err) => {
                    return Err(
                        Fail::new(EXIT_DAMAGED, "ReadOnlyDamaged", "keyslot_corrupt")
                            .extra("detail", json!(err.to_string()))
                            .extra("new_effect", json!(false)),
                    );
                }
            }
        }
    };
    let keys = VaultKeys::from_dek(&vault_id, dek).map_err(|err| {
        Fail::new(EXIT_DAMAGED, "ReadOnlyDamaged", "subkey_derivation_failed")
            .extra("detail", json!(err.to_string()))
            .extra("new_effect", json!(false))
    })?;
    Ok(VaultCipher::Aead(Box::new(keys)))
}

fn map_cred_err<T>(res: Result<T, CredentialError>) -> Result<T, Fail> {
    res.map_err(|err| match err {
        CredentialError::Conflict => Fail::new(EXIT_USAGE, "Usage", "conflicting_credentials")
            .extra("new_effect", json!(false)),
        CredentialError::Empty(reason) => {
            Fail::new(EXIT_USAGE, "Usage", reason).extra("new_effect", json!(false))
        }
        CredentialError::Io(io_err) => Fail::new(EXIT_USAGE, "Usage", "credential_unreadable")
            .extra("os_error", json!(io_err.to_string()))
            .extra("new_effect", json!(false)),
    })
}

fn crypto_init_fail(err: CryptoError) -> Fail {
    Fail::new(EXIT_NOT_PRESERVED, "NotPreserved", "crypto_init_failed")
        .extra("detail", json!(err.to_string()))
        .extra("created_new_vault", json!(false))
}

fn validate_new_key_out_before_init(vault_path: &Path, key_out: &Path) -> Result<(), Fail> {
    let vault_abs = absolute_existing_base(&crate::platform::final_directory_entry(vault_path))
        .map_err(|err| io_fail(err, "recovery_key_out"))?;
    let out_abs = absolute_existing_base(&crate::platform::final_directory_entry(key_out))
        .map_err(|err| io_fail(err, "recovery_key_out"))?;
    if out_abs == vault_abs || out_abs.starts_with(&vault_abs) {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "output_inside_vault")
            .extra("created_new_vault", json!(false)));
    }
    let Some(parent) = out_abs.parent() else {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "output_unresolved")
            .extra("created_new_vault", json!(false)));
    };
    if !parent.is_dir() {
        return Err(
            Fail::new(EXIT_REJECTED, "Rejected", "output_parent_missing")
                .extra("created_new_vault", json!(false)),
        );
    }
    match fs::symlink_metadata(&out_abs) {
        Ok(_) => Err(Fail::new(EXIT_REJECTED, "Rejected", "output_exists")
            .extra("created_new_vault", json!(false))),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(io_fail(err, "recovery_key_out").extra("created_new_vault", json!(false))),
    }
}

fn write_recovery_key_file(path: &Path, key_text: &str) -> Result<(), Fail> {
    let mut file = match crate::platform::open_new_nofollow_private(path) {
        Ok(file) => file,
        Err(err) if crate::platform::exclusive_create_refused(&err) => {
            return Err(Fail::new(EXIT_REJECTED, "Rejected", "output_exists")
                .extra("new_effect", json!(false)));
        }
        Err(err) => return Err(io_fail(err, "recovery_key_write")),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(err) = file.set_permissions(fs::Permissions::from_mode(0o600)) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(io_fail(err, "recovery_key_chmod"));
        }
    }
    let content = format!(
        "# SubVault Format 6 Offline Recovery Key\n# Store this offline in a safe place. Losing both passphrase and recovery key permanently loses vault access.\n{key_text}\n"
    );
    if let Err(err) = file
        .write_all(content.as_bytes())
        .and_then(|_| file.sync_all())
    {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(io_fail(err, "recovery_key_write"));
    }
    drop(file);
    let _ = fsutil::fsync_dir(path.parent().unwrap_or_else(|| Path::new(".")));
    Ok(())
}

fn inspect_vault_banner(path: &Path) -> Result<VaultBannerKind, Fail> {
    if !path.exists() {
        return Err(Fail::new(EXIT_NOT_VAULT, "NotAVault", "missing_path")
            .extra("created_new_vault", json!(false)));
    }
    if !path.is_dir() {
        return Err(Fail::new(EXIT_NOT_VAULT, "NotAVault", "not_a_directory")
            .extra("created_new_vault", json!(false)));
    }
    let has_synthetic = path.join(SYNTHETIC_BANNER_FILE).is_file();
    let has_prod = path.join(PRODUCTION_BANNER_FILE).is_file();
    if has_synthetic && has_prod {
        return Err(
            Fail::new(EXIT_DAMAGED, "ReadOnlyDamaged", "mixed_vault_banners")
                .extra("created_new_vault", json!(false)),
        );
    }
    if (!has_synthetic && !has_prod) || !path.join("vault.db").is_file() {
        return Err(
            Fail::new(EXIT_NOT_VAULT, "NotAVault", "missing_vault_files")
                .extra("created_new_vault", json!(false)),
        );
    }
    if has_synthetic {
        // A failed read has not examined any object. That is the same class as an
        // unreadable vault.db: unknown, with no preservation verdict. Bytes that
        // were read and do not match stay NotSynthetic below, and are not rewritten.
        let bytes = fs::read(path.join(SYNTHETIC_BANNER_FILE))
            .map_err(|err| vault_unreadable(&err, "banner_unreadable", "banner"))?;
        if bytes != VAULT_BANNER.as_bytes() {
            return Err(
                Fail::new(EXIT_NOT_SYNTHETIC, "NotSynthetic", "banner_mismatch")
                    .extra("created_new_vault", json!(false)),
            );
        }
        Ok(VaultBannerKind::Synthetic)
    } else {
        let bytes = fs::read(path.join(PRODUCTION_BANNER_FILE))
            .map_err(|err| vault_unreadable(&err, "banner_unreadable", "banner"))?;
        if bytes == PRODUCTION_BANNER_PASSPHRASE.as_bytes() {
            Ok(VaultBannerKind::Production(ProtectionMode::Passphrase))
        } else if bytes == PRODUCTION_BANNER_OS_DISK.as_bytes() {
            Ok(VaultBannerKind::Production(ProtectionMode::OsDisk))
        } else {
            Err(
                Fail::new(EXIT_DAMAGED, "ReadOnlyDamaged", "vault_banner_mismatch")
                    .extra("created_new_vault", json!(false)),
            )
        }
    }
}

fn sqlite_header_ok(path: &Path) -> Result<bool, Fail> {
    // Opening the file failed, or the read itself failed. That is this call's
    // inability to see the database, not a COMMIT result and not evidence that
    // the stored bytes are unpreserved. A short or mismatched header is still
    // a damaged file, because those bytes were actually read.
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(err) => return Err(vault_unreadable(&err, "vault_unreadable", "sqlite_header")),
    };
    let mut buf = [0u8; 16];
    let n = match file.read(&mut buf) {
        Ok(n) => n,
        Err(err) => return Err(vault_unreadable(&err, "vault_unreadable", "sqlite_header")),
    };
    Ok(n == 16 && &buf == b"SQLite format 3\0")
}

fn vault_unreadable(err: &io::Error, reason: &'static str, during: &str) -> Fail {
    Fail::new(EXIT_UNCERTAIN, "Uncertain", reason)
        .extra("during", json!(during))
        .extra("os_error", json!(err.to_string()))
        .extra("new_effect", Value::Null)
        .extra("injected", json!(false))
}

fn inspect_version_readonly(path: &Path) -> Result<i64, Fail> {
    let banner = inspect_vault_banner(path)?;
    inspect_version_readonly_with_banner(path, banner)
}

fn inspect_version_readonly_with_banner(path: &Path, banner: VaultBannerKind) -> Result<i64, Fail> {
    let view = visible_main_format(&path.join("vault.db"))?;
    judge_format(view.version, view.version, &view, banner)
}

struct FormatView {
    version: i64,
    format: Option<String>,
    schema: Option<String>,
    html_schema: Option<String>,
    pdf_schema: Option<String>,
    real_schema: Option<String>,
    synthetic_only: Option<String>,
    protection: Option<String>,
}

fn visible_main_format(db: &Path) -> Result<FormatView, Fail> {
    let uri = readonly_uri(db)?;
    let conn = Connection::open_with_flags(
        &uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|err| busy_is_locked(err, "sqlite_unreadable", true))?;
    let version = store::user_version(&conn)
        .map_err(|err| busy_is_locked(err, "user_version_unreadable", true))?;
    let format = store::meta(&conn, "vault_format")
        .map_err(|err| busy_is_locked(err, "meta_unreadable", true))?;
    let schema = store::meta(&conn, "schema_version")
        .map_err(|err| busy_is_locked(err, "meta_unreadable", true))?;
    let html_schema = store::meta(&conn, "html_body_schema")
        .map_err(|err| busy_is_locked(err, "meta_unreadable", true))?;
    let pdf_schema = store::meta(&conn, "pdf_body_schema")
        .map_err(|err| busy_is_locked(err, "meta_unreadable", true))?;
    let real_schema = store::meta(&conn, "real_body_schema")
        .map_err(|err| busy_is_locked(err, "meta_unreadable", true))?;
    let synthetic_only = store::meta(&conn, "synthetic_only")
        .map_err(|err| busy_is_locked(err, "meta_unreadable", true))?;
    let protection = store::meta(&conn, "protection")
        .map_err(|err| busy_is_locked(err, "meta_unreadable", true))?;
    Ok(FormatView {
        version,
        format,
        schema,
        html_schema,
        pdf_schema,
        real_schema,
        synthetic_only,
        protection,
    })
}

fn percent_encode_uri_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() + 16);
    for &b in bytes {
        if matches!(b, b'%' | b'?' | b'#') || b < 0x20 || b == 0x7f {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        } else if b.is_ascii() {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

fn file_uri(path: &Path, query: &str) -> Result<String, Fail> {
    let abs = path
        .canonicalize()
        .map_err(|err| unseen_io(err, "canonicalize"))?;
    #[cfg(target_os = "windows")]
    {
        let text = abs.to_string_lossy();
        if text
            .as_bytes()
            .get(..8)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(br"\\?\UNC\"))
        {
            return Err(Fail::new(
                EXIT_UNSUPPORTED_FS,
                "UnsupportedFilesystem",
                "network_filesystem",
            ));
        }
        let stripped = text.strip_prefix(r"\\?\").unwrap_or(&text);
        let slash = stripped.replace('\\', "/");
        let encoded = percent_encode_uri_bytes(slash.as_bytes());
        Ok(format!("file:///{encoded}?{query}"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        use std::os::unix::ffi::OsStrExt;
        let encoded = percent_encode_uri_bytes(abs.as_os_str().as_bytes());
        Ok(format!("file:{encoded}?{query}"))
    }
}

/// Version inspection only. immutable=1 does not see a commit that is still in the WAL.
fn readonly_uri(path: &Path) -> Result<String, Fail> {
    file_uri(path, "mode=ro&immutable=1")
}

/// Main-file header, WAL-visible version, and the meta that version needs.
/// Read-only: no writer configuration, no cleanup, and no checkpoint.
/// This function does not take `writer.lock`. A writer takes it before calling
/// here. A review that must be one snapshot takes it before opening SQLite.
/// A locked database is `writer_busy`, not a damaged vault.
/// This open may create or touch `-shm`. It is not a claim that the directory
/// received no files.
fn accept_wal_format(db: &Path) -> Result<i64, Fail> {
    let vault_dir = db.parent().unwrap_or_else(|| Path::new("."));
    let banner = inspect_vault_banner(vault_dir)?;
    accept_wal_format_with_banner(db, banner)
}

fn accept_wal_format_with_banner(db: &Path, banner: VaultBannerKind) -> Result<i64, Fail> {
    // No WAL frames means the main file is the effective database. Skipping the
    // extra open avoids creating an empty `-wal` on a checkpointed vault.
    let mut wal_name = db.as_os_str().to_os_string();
    wal_name.push("-wal");
    let frames = fs::metadata(Path::new(&wal_name))
        .map(|meta| meta.is_file() && meta.len() > 0)
        .unwrap_or(false);
    if !frames {
        let view = visible_main_format(db)?;
        return judge_format(view.version, view.version, &view, banner);
    }
    let uri = wal_visible_uri(db)?;
    let conn = Connection::open_with_flags(
        &uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|err| busy_is_locked(err, "sqlite_unreadable", false))?;
    accept_connection_format_with_banner(db, &conn, banner)
}

fn sqlite_busy(err: &rusqlite::Error) -> bool {
    matches!(
        err,
        rusqlite::Error::SqliteFailure(ffi, _) if ffi.code == rusqlite::ErrorCode::DatabaseBusy
    )
}

/// A busy read is lock contention. It is not evidence the vault is damaged.
fn busy_is_locked(err: rusqlite::Error, damaged: &'static str, published: bool) -> Fail {
    if sqlite_busy(&err) {
        return Fail::new(EXIT_LOCKED, "Locked", "writer_busy")
            .extra("created_new_vault", json!(false))
            .extra("new_effect", json!(false));
    }
    let mut fail = Fail::new(EXIT_DAMAGED, "ReadOnlyDamaged", damaged)
        .extra("created_new_vault", json!(false));
    if published {
        fail = fail.extra("published", json!(false));
    }
    fail
}

fn accept_connection_format(db: &Path, conn: &Connection) -> Result<i64, Fail> {
    let vault_dir = db.parent().unwrap_or_else(|| Path::new("."));
    let banner = inspect_vault_banner(vault_dir)?;
    accept_connection_format_with_banner(db, conn, banner)
}

fn accept_connection_format_with_banner(
    db: &Path,
    conn: &Connection,
    banner: VaultBannerKind,
) -> Result<i64, Fail> {
    let _ = conn.busy_timeout(std::time::Duration::from_millis(0));
    let main = visible_main_format(db)?;
    let eff = effective_view(conn)?;
    judge_format(main.version, eff.version, &eff, banner)
}

fn effective_view(conn: &Connection) -> Result<FormatView, Fail> {
    let version = store::user_version(conn)
        .map_err(|err| busy_is_locked(err, "user_version_unreadable", false))?;
    let format = store::meta(conn, "vault_format")
        .map_err(|err| busy_is_locked(err, "meta_unreadable", false))?;
    let schema = store::meta(conn, "schema_version")
        .map_err(|err| busy_is_locked(err, "meta_unreadable", false))?;
    let html_schema = store::meta(conn, "html_body_schema")
        .map_err(|err| busy_is_locked(err, "meta_unreadable", false))?;
    let pdf_schema = store::meta(conn, "pdf_body_schema")
        .map_err(|err| busy_is_locked(err, "meta_unreadable", false))?;
    let real_schema = store::meta(conn, "real_body_schema")
        .map_err(|err| busy_is_locked(err, "meta_unreadable", false))?;
    let synthetic_only = store::meta(conn, "synthetic_only")
        .map_err(|err| busy_is_locked(err, "meta_unreadable", false))?;
    let protection = store::meta(conn, "protection")
        .map_err(|err| busy_is_locked(err, "meta_unreadable", false))?;
    Ok(FormatView {
        version,
        format,
        schema,
        html_schema,
        pdf_schema,
        real_schema,
        synthetic_only,
        protection,
    })
}

fn consistent_format_4(view: &FormatView) -> bool {
    view.format.as_deref() == Some("4")
        && view.schema.as_deref() == Some("1")
        && view.html_schema.as_deref() == Some(store::HTML_BODY_SCHEMA)
}

fn consistent_format_5(view: &FormatView) -> bool {
    view.format.as_deref() == Some("5")
        && view.schema.as_deref() == Some("1")
        && view.pdf_schema.as_deref() == Some(store::PDF_BODY_SCHEMA)
}

fn consistent_format_6(view: &FormatView, mode: ProtectionMode) -> bool {
    view.format.as_deref() == Some("6")
        && view.schema.as_deref() == Some("1")
        && view.real_schema.as_deref() == Some(store::REAL_BODY_SCHEMA)
        && view.synthetic_only.as_deref() == Some("false")
        && view.protection.as_deref() == Some(mode.as_meta())
}

fn judge_format(
    header: i64,
    effective: i64,
    view: &FormatView,
    banner: VaultBannerKind,
) -> Result<i64, Fail> {
    let format = view.format.as_deref();
    let schema = view.schema.as_deref();
    if effective == 6 {
        if let VaultBannerKind::Production(mode) = banner {
            if header == 6 && consistent_format_6(view, mode) {
                return Ok(6);
            }
        }
        return Err(
            Fail::new(EXIT_VERSION, "VersionUnsupported", "newer_schema")
                .extra("schema_version_found", json!(effective))
                .extra("created_new_vault", json!(false)),
        );
    }
    if matches!(banner, VaultBannerKind::Production(_)) {
        return Err(Fail::new(
            EXIT_VERSION,
            "VersionUnsupported",
            "vault_banner_format_mismatch",
        )
        .extra("schema_version_found", json!(effective))
        .extra("created_new_vault", json!(false)));
    }
    // A user_version of 5 is format 5 only when the header and the format meta
    // agree. A bumped older vault stays newer_schema and is not migrated.
    if effective == 5 {
        if header == 5 && consistent_format_5(view) {
            return Ok(5);
        }
        return Err(
            Fail::new(EXIT_VERSION, "VersionUnsupported", "newer_schema")
                .extra("schema_version_found", json!(effective))
                .extra("created_new_vault", json!(false)),
        );
    }
    // A user_version of 4 is format 4 only when the header and the format meta
    // agree. A format 2 or 3 vault whose version was bumped to 4 stays
    // newer_schema and is not migrated.
    if effective == 4 {
        if header == 4 && consistent_format_4(view) {
            return Ok(4);
        }
        return Err(
            Fail::new(EXIT_VERSION, "VersionUnsupported", "newer_schema")
                .extra("schema_version_found", json!(effective))
                .extra("created_new_vault", json!(false)),
        );
    }
    if effective > 6 {
        return Err(
            Fail::new(EXIT_VERSION, "VersionUnsupported", "newer_schema")
                .extra("schema_version_found", json!(effective))
                .extra("created_new_vault", json!(false)),
        );
    }
    if effective != 1 && effective != 2 && effective != 3 {
        return Err(
            Fail::new(EXIT_DAMAGED, "ReadOnlyDamaged", "unexpected_user_version")
                .extra("schema_version_found", json!(effective))
                .extra("created_new_vault", json!(false)),
        );
    }
    if header != effective {
        let seen = match format {
            Some(value) => json!(value),
            None => Value::Null,
        };
        return Err(
            Fail::new(EXIT_VERSION, "VersionUnsupported", "format_inconsistent")
                .extra("schema_version_found", json!(effective))
                .extra("header_user_version", json!(header))
                .extra("vault_format_seen", seen)
                .extra("created_new_vault", json!(false)),
        );
    }
    if effective == 1 {
        if schema != Some("1") {
            return Err(
                Fail::new(EXIT_RECOVERY, "RecoveryRequired", "schema_mismatch")
                    .extra("created_new_vault", json!(false)),
            );
        }
        if format.is_some() && format != Some("1") {
            return Err(Fail::new(
                EXIT_VERSION,
                "VersionUnsupported",
                "vault_format_unverified",
            )
            .extra("schema_version_found", json!(1))
            .extra("created_new_vault", json!(false)));
        }
        return Ok(1);
    }
    let expected = if effective == 2 { "2" } else { "3" };
    if format != Some(expected) || schema != Some("1") {
        return Err(Fail::new(
            EXIT_VERSION,
            "VersionUnsupported",
            "vault_format_unverified",
        )
        .extra("schema_version_found", json!(effective))
        .extra("created_new_vault", json!(false)));
    }
    Ok(effective)
}

/// Command lookup. mode=ro without immutable sees a committed row while the writer still holds the lock.
fn wal_visible_uri(path: &Path) -> Result<String, Fail> {
    file_uri(path, "mode=ro")
}

fn open_writer(path: &Path) -> Result<Connection, Fail> {
    let conn = Connection::open(path.join("vault.db")).map_err(|err| unseen_db(err, "open"))?;
    store::configure(&conn).map_err(|err| unseen_db(err, "pragma"))?;
    Ok(conn)
}

fn load_or_new_journal(
    root: &Path,
    req: &ImportRequest,
    display_name: &str,
    cipher: &VaultCipher,
) -> Result<Journal, Fail> {
    let path = journal_path(root, &req.command_id);
    if path.exists() {
        let journal = journal::read_file_with_cipher(&path, cipher).map_err(|_| {
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "journal_invalid")
                .extra("command_id", json!(req.command_id))
        })?;
        if journal.command_id != req.command_id {
            return Err(Fail::new(
                EXIT_RECOVERY,
                "RecoveryRequired",
                "journal_invalid",
            ));
        }
        return Ok(journal);
    }
    Ok(Journal {
        command_id: req.command_id.clone(),
        kind: "import".into(),
        generation: 1,
        state: "started".into(),
        batch_id: req.batch_id.clone(),
        display_name: Some(display_name.to_string()),
        external_path: Some(req.source.display().to_string()),
        media_type: Some(req.media_type.clone()),
        occurrence_id: None,
        object_id: None,
        content_sha256: None,
        byte_length: None,
        payload_fingerprint: None,
        storage_reused: None,
        reason: None,
        marker_value: None,
        source_id: None,
    })
}

fn copy_source_encrypted(
    src: &Path,
    dest: &Path,
    object_id: &str,
    cipher: &VaultCipher,
) -> Result<(String, u64), Fail> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|err| io_fail(err, "staging_dir"))?;
    }
    let input = File::open(src).map_err(|err| io_fail(err, "read_source"))?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|err| io_fail(err, "create_staging"))?;
    let (hash, len) = cipher
        .encrypt_object_stream(object_id, input, &mut output)
        .map_err(|err| match err {
            CryptoError::Io(io_err) => io_fail(io_err, "write_staging"),
            other => Fail::new(EXIT_NOT_PRESERVED, "NotPreserved", "object_encrypt_failed")
                .extra("detail", json!(other.to_string())),
        })?;
    output
        .sync_all()
        .map_err(|err| io_fail(err, "staging_fsync"))?;
    if let Some(parent) = dest.parent() {
        fsutil::fsync_dir(parent).map_err(|err| io_fail(err, "staging_dir_fsync"))?;
    }
    Ok((hash, len))
}

fn copy_source(
    src: &Path,
    dest: &Path,
    hooks: &mut HookRun,
    root: &Path,
    command_id: &str,
    generation: i64,
    expected_len: u64,
) -> Result<(), Fail> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|err| io_fail(err, "staging_dir"))?;
    }
    let mut input = File::open(src).map_err(|err| io_fail(err, "read_source"))?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|err| io_fail(err, "create_staging"))?;
    let mut buf = [0u8; 64 * 1024];
    let mut written = 0u64;
    let mut paused = hooks.hooks.stop_at.as_deref() != Some("during_copy");
    loop {
        let n = input
            .read(&mut buf)
            .map_err(|err| io_fail(err, "read_source"))?;
        if n == 0 {
            break;
        }
        if paused {
            output
                .write_all(&buf[..n])
                .map_err(|err| io_fail(err, "write_staging"))?;
            written += n as u64;
            continue;
        }
        // One pause, before this read is fully in the staging file and before publish.
        // A one-byte read stops with nothing of that byte written yet.
        let hold = if n == 1 { 0 } else { n - 1 };
        if hold > 0 {
            output
                .write_all(&buf[..hold])
                .map_err(|err| io_fail(err, "write_staging"))?;
            output
                .flush()
                .map_err(|err| io_fail(err, "flush_staging"))?;
            written += hold as u64;
        }
        hooks.stop(
            "during_copy",
            checkpoint_map(command_id, written, Some(expected_len), None, false, false),
        )?;
        if take_cancel(root, command_id, generation, "preservation")? {
            return Err(cancelled());
        }
        output
            .write_all(&buf[hold..n])
            .map_err(|err| io_fail(err, "write_staging"))?;
        written += (n - hold) as u64;
        paused = true;
    }
    if !paused {
        hooks.stop(
            "during_copy",
            checkpoint_map(command_id, written, Some(expected_len), None, false, false),
        )?;
        if take_cancel(root, command_id, generation, "preservation")? {
            return Err(cancelled());
        }
    }
    output
        .sync_all()
        .map_err(|err| io_fail(err, "staging_fsync"))?;
    if let Some(parent) = dest.parent() {
        fsutil::fsync_dir(parent).map_err(|err| io_fail(err, "staging_dir_fsync"))?;
    }
    Ok(())
}

fn find_orphan_with_hash_with_cipher(
    root: &Path,
    conn: &Connection,
    hash: &str,
    cipher: &VaultCipher,
) -> Result<Option<String>, Fail> {
    let objects = store::list_objects_with_cipher(conn, cipher)
        .map_err(|err| db_fail(err, "list_objects"))?;
    let known: std::collections::BTreeSet<String> =
        objects.into_iter().map(|o| o.object_id).collect();
    let dir = root.join("objects");
    if !dir.is_dir() {
        return Ok(None);
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|err| io_fail(err, "read_objects"))? {
        let entry = entry.map_err(|err| io_fail(err, "read_objects"))?;
        names.push(entry.file_name().to_string_lossy().to_string());
    }
    names.sort();
    for name in names {
        if !is_prefixed_id(&name, "obj_") || known.contains(&name) {
            continue;
        }
        match cipher.verify_object_file(&name, &dir.join(&name)) {
            Ok((file_hash, _)) if file_hash == hash => return Ok(Some(name)),
            Ok(_) => {}
            Err(CryptoError::Io(err)) => return Err(io_fail(err, "hash_orphan")),
            Err(_) => {}
        }
    }
    Ok(None)
}

fn lookup_object(session: &Session, object_id: &str) -> Result<ObjectRow, Fail> {
    store::object_by_id_with_cipher(&session.conn, object_id, &session.cipher)
        .map_err(|err| unseen_db(err, "object_lookup"))?
        .ok_or_else(|| Fail::new(EXIT_RECOVERY, "RecoveryRequired", "object_row_missing"))
}

fn unwind(
    root: &Path,
    journal: &mut Journal,
    phase: &Phase,
    fail: Fail,
    cipher: &VaultCipher,
) -> Result<Fail, Fail> {
    if !fail.keep_staging {
        let _ = fs::remove_file(staging_path(root, &journal.command_id));
    }
    if journal.state != "committed" {
        if fail.outcome == "Cancelled" || !phase.published {
            journal.state = "aborted".into();
        } else {
            journal.state = "object_ready".into();
        }
        journal.reason = Some(fail.reason.clone());
        journal::write_with_cipher(root, journal, cipher)?;
    }
    Ok(fail)
}

fn take_cancel(
    root: &Path,
    command_id: &str,
    generation: i64,
    expected_kind: &str,
) -> Result<bool, Fail> {
    let path = root.join("control").join(command_id);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(io_fail(err, "control_read")),
    };
    let mut cancel = false;
    let mut seen_generation = None;
    let mut kind = None;
    for line in text.lines() {
        if line == "cancel" {
            cancel = true;
        } else if let Some(value) = line.strip_prefix("generation=") {
            seen_generation = value.parse::<i64>().ok();
        } else if let Some(value) = line.strip_prefix("kind=") {
            kind = Some(value.to_string());
        }
    }
    if !cancel
        || seen_generation != Some(generation)
        || kind.as_deref().unwrap_or("preservation") != expected_kind
    {
        return Ok(false);
    }
    let _ = fs::remove_file(&path);
    Ok(true)
}

fn write_control(root: &Path, command_id: &str, generation: i64, kind: &str) -> Result<(), Fail> {
    fs::create_dir_all(root.join("control")).map_err(|err| io_fail(err, "control_dir"))?;
    let body = format!("cancel\ngeneration={generation}\nkind={kind}\n");
    atomic_write(&root.join("control").join(command_id), body.as_bytes())
        .map_err(|err| io_fail(err, "control_write"))
}

fn result_generation(json_text: &str) -> Result<i64, Fail> {
    let value: Value = serde_json::from_str(json_text).map_err(|_| {
        Fail::new(
            EXIT_RECOVERY,
            "RecoveryRequired",
            "command_result_unreadable",
        )
        .extra("new_effect", json!(false))
    })?;
    let Some(map) = value.as_object() else {
        return Err(Fail::new(
            EXIT_RECOVERY,
            "RecoveryRequired",
            "command_result_not_object",
        )
        .extra("new_effect", json!(false)));
    };
    Ok(map
        .get("generation")
        .and_then(|generation| generation.as_i64())
        .unwrap_or(1))
}

fn already_committed(row: &CommandRow) -> Result<Value, Fail> {
    let mut value: Value = serde_json::from_str(&row.result_json).map_err(|_| {
        Fail::new(
            EXIT_RECOVERY,
            "RecoveryRequired",
            "command_result_unreadable",
        )
        .extra("new_effect", json!(false))
    })?;
    let Some(map) = value.as_object_mut() else {
        return Err(Fail::new(
            EXIT_RECOVERY,
            "RecoveryRequired",
            "command_result_not_object",
        )
        .extra("new_effect", json!(false)));
    };
    map.insert("outcome".into(), json!("AlreadyCommitted"));
    map.insert("new_effect".into(), json!(false));
    map.entry("user_ready").or_insert_with(|| json!(false));
    map.entry("security_complete")
        .or_insert_with(|| json!(false));
    map.insert("purchase_id".into(), Value::Null);
    map.insert("entitlement_id".into(), Value::Null);
    Ok(value)
}

fn import_result(
    command_id: &str,
    source: &SourceRow,
    occurrence_id: &str,
    storage_reused: bool,
    journal: &Journal,
    vault_format: i64,
    protection: Option<ProtectionMode>,
) -> Value {
    let mut body = honesty("Committed");
    body.insert("new_effect".into(), json!(true));
    body.insert("preservation".into(), json!("preserved"));
    body.insert("arrangement".into(), json!("not_arranged"));
    body.insert("searchability".into(), json!("not_searchable"));
    body.insert("command_id".into(), json!(command_id));
    body.insert("generation".into(), json!(1));
    body.insert("batch_id".into(), json!(journal.batch_id));
    body.insert("source_id".into(), json!(source.source_id));
    body.insert("object_id".into(), json!(source.object_id));
    body.insert("occurrence_id".into(), json!(occurrence_id));
    body.insert("content_sha256".into(), json!(source.content_sha256));
    body.insert("hash_alg".into(), json!("sha256"));
    body.insert("byte_length".into(), json!(source.byte_length));
    body.insert("storage_reused".into(), json!(storage_reused));
    body.insert("media_type".into(), json!(source.media_type));
    body.insert("display_name".into(), json!(journal.display_name));
    body.insert("user_marker".into(), json!(source.user_marker));
    body.insert("injected".into(), json!(false));
    apply_format_honesty(&mut body, vault_format, protection);
    Value::Object(body)
}

fn marker_result(
    req: &MarkerRequest,
    source: &SourceRow,
    recorded_at: i64,
    vault_format: i64,
    protection: Option<ProtectionMode>,
) -> Value {
    let mut body = honesty("Committed");
    body.insert("new_effect".into(), json!(true));
    body.insert("kind".into(), json!("marker"));
    body.insert("command_id".into(), json!(req.command_id));
    body.insert("generation".into(), json!(1));
    body.insert("source_id".into(), json!(req.source_id));
    body.insert("user_marker".into(), json!(req.value));
    body.insert("previous_user_marker".into(), json!(source.user_marker));
    body.insert("content_sha256".into(), json!(source.content_sha256));
    body.insert("byte_length".into(), json!(source.byte_length));
    body.insert("preservation".into(), json!("preserved"));
    body.insert("arrangement".into(), json!("not_arranged"));
    body.insert("searchability".into(), json!("not_searchable"));
    body.insert("recorded_at".into(), json!(recorded_at));
    body.insert(
        "marker_role".into(),
        json!("committed metadata observation point, not a subscription fact"),
    );
    apply_format_honesty(&mut body, vault_format, protection);
    Value::Object(body)
}

fn cancelled() -> Fail {
    Fail::new(EXIT_OK, "Cancelled", "cancelled")
        .extra("preservation", json!("not_preserved"))
        .extra("arrangement", json!("not_arranged"))
        .extra("searchability", json!("not_searchable"))
        .extra("cancel_applied", json!(true))
        .extra("new_effect", json!(false))
        .extra("purchase_id", Value::Null)
}

fn validate_hook_names(
    stop: Option<&str>,
    inject: Option<&str>,
    reachable_stops: &[&str],
    recognized_injects: &[&str],
    reachable_injects: &[&str],
) -> Result<(), Fail> {
    if let Some(point) = stop {
        if !reachable_stops.contains(&point) {
            return Err(
                Fail::new(EXIT_USAGE, "Usage", "unknown_stop_point").extra("point", json!(point))
            );
        }
    }
    if let Some(point) = inject {
        if !recognized_injects.contains(&point) {
            return Err(
                Fail::new(EXIT_USAGE, "Usage", "unknown_inject_point").extra("point", json!(point))
            );
        }
        if !reachable_injects.contains(&point) {
            return Err(Fail::new(EXIT_FAULT_MISSED, "FaultNotReached", point)
                .extra("injected", json!(true))
                .extra("preservation", json!(NOT_PRESERVED))
                .extra("new_effect", json!(false)));
        }
    }
    Ok(())
}

fn checkpoint_map(
    command_id: &str,
    bytes_written: u64,
    byte_length: Option<u64>,
    hash: Option<&str>,
    published: bool,
    db_committed: bool,
) -> Map<String, Value> {
    map_of(&[
        ("command_id", json!(command_id)),
        ("bytes_written", json!(bytes_written)),
        ("byte_length", json!(byte_length)),
        ("content_sha256", json!(hash)),
        ("published", json!(published)),
        ("db_committed", json!(db_committed)),
    ])
}

fn map_of(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), v.clone()))
        .collect()
}

pub(super) fn fingerprint(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            hasher.update([0xff]);
        }
        hasher.update(part.as_bytes());
    }
    hex_encode(&hasher.finalize())
}

fn display_name_fallback() -> String {
    "source".into()
}

pub(super) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn cancel_without_lock(req: &CancelRequest, banner: VaultBannerKind) -> Result<Report, Fail> {
    let (_, _, _, cipher) = open_readonly_unlocked(&req.vault, &req.auth)?;
    if let Some(row) = read_committed_with_cipher(&req.vault, &req.command_id, &cipher)? {
        let generation = result_generation(&row.result_json)?;
        if generation != req.generation {
            return Err(Fail::new(EXIT_REJECTED, "Rejected", "generation_mismatch")
                .extra("cancel_applied", json!(false)));
        }
        let mut body = already_committed(&row)?;
        if let Some(map) = body.as_object_mut() {
            map.insert("cancel_applied".into(), json!(false));
        }
        return Ok(Report {
            code: EXIT_OK,
            body,
        });
    }
    let path = journal_path(&req.vault, &req.command_id);
    if !path.exists() {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "unknown_command")
            .extra("cancel_applied", json!(false))
            .extra("preservation", json!("not_preserved")));
    }
    let journal = journal::read_file_with_cipher(&path, &cipher).map_err(|_| {
        Fail::new(EXIT_RECOVERY, "RecoveryRequired", "journal_invalid")
            .extra("cancel_applied", json!(false))
    })?;
    if journal.kind == "fragment"
        || journal.kind == "decision"
        || journal.kind == "html"
        || journal.kind == "pdf"
        || journal.kind == "csv"
    {
        return Err(fragment_journal_conflict());
    }
    if journal.generation != req.generation {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "generation_mismatch")
            .extra("cancel_applied", json!(false)));
    }
    accept_wal_format_with_banner(&req.vault.join("vault.db"), banner)?;
    write_control(&req.vault, &req.command_id, req.generation, &req.kind)?;
    let mut body = honesty("CancelPending");
    body.insert("command_id".into(), json!(req.command_id));
    body.insert("generation".into(), json!(req.generation));
    body.insert("cancel_applied".into(), json!(false));
    body.insert("preservation".into(), json!("not_preserved"));
    body.insert("new_effect".into(), json!(false));
    Ok(Report {
        code: EXIT_OK,
        body: Value::Object(body),
    })
}

fn fragment_journal_conflict() -> Fail {
    Fail::new(EXIT_REJECTED, "Rejected", "command_kind_conflict")
        .extra("cancel_applied", json!(false))
        .extra("new_effect", json!(false))
}

fn read_committed_with_cipher(
    root: &Path,
    command_id: &str,
    cipher: &VaultCipher,
) -> Result<Option<CommandRow>, Fail> {
    let db = root.join("vault.db");
    if !sqlite_header_ok(&db)? {
        return Err(Fail::new(EXIT_DAMAGED, "ReadOnlyDamaged", "sqlite_header")
            .extra("created_new_vault", json!(false)));
    }
    let uri = wal_visible_uri(&db)?;
    let conn = Connection::open_with_flags(
        &uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|err| uncertain(command_id, "wal_open", &err.to_string()))?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(0));
    accept_connection_format(&db, &conn)?;
    store::command_with_cipher(&conn, command_id, cipher)
        .map_err(|err| uncertain(command_id, "wal_query", &err.to_string()))
}

enum SourceView {
    Absent,
    Unreadable(String),
    NotFile,
    TooLarge(u64),
    Ready { hash: String, len: u64 },
}

/// What the external path looks like on this call. This does not say whether
/// a previously hosted object is intact; the caller already checked that.
fn classify_source(path: &Path) -> SourceView {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return SourceView::Absent,
        Err(err) => return SourceView::Unreadable(err.to_string()),
    };
    if !meta.file_type().is_file() {
        return SourceView::NotFile;
    }
    if meta.len() > MAX_OBJECT_BYTES {
        return SourceView::TooLarge(meta.len());
    }
    match sha256_file(path) {
        Ok((hash, len)) => SourceView::Ready { hash, len },
        Err(err) => SourceView::Unreadable(err.to_string()),
    }
}

/// First import of a command that has no hosted object yet. A missing or
/// unreadable source here means this command was not preserved.
fn require_new_source(path: &Path) -> Result<fs::Metadata, Fail> {
    let meta = fs::symlink_metadata(path).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            Fail::new(EXIT_NOT_PRESERVED, "NotPreserved", "source_missing")
                .extra("preservation", json!(NOT_PRESERVED))
                .extra("injected", json!(false))
        } else {
            io_fail(err, "source_metadata")
        }
    })?;
    if !meta.file_type().is_file() {
        return Err(
            Fail::new(EXIT_NOT_PRESERVED, "NotPreserved", "source_not_a_file")
                .extra("preservation", json!(NOT_PRESERVED))
                .extra("injected", json!(false)),
        );
    }
    if meta.len() > MAX_OBJECT_BYTES {
        return Err(
            Fail::new(EXIT_NOT_PRESERVED, "NotPreserved", "object_too_large")
                .extra("preservation", json!(NOT_PRESERVED))
                .extra("byte_length", json!(meta.len()))
                .extra("limit", json!(MAX_OBJECT_BYTES))
                .extra("injected", json!(false)),
        );
    }
    Ok(meta)
}

fn replay_committed(
    session: &Session,
    req: &ImportRequest,
    existing: &CommandRow,
) -> Result<Value, Fail> {
    if req.hooks.inject_point.is_some() || req.hooks.stop_at.is_some() {
        return Err(Fail::new(
            EXIT_FAULT_MISSED,
            "FaultNotReached",
            "command_already_committed",
        )
        .extra("injected", json!(req.hooks.inject_point.is_some()))
        .extra("new_effect", json!(false))
        .extra("command_id", json!(req.command_id)));
    }
    let mut receipt = already_committed(existing)?;
    let source_id = receipt
        .get("source_id")
        .and_then(|value| value.as_str())
        .ok_or_else(|| {
            Fail::new(
                EXIT_RECOVERY,
                "RecoveryRequired",
                "command_result_incomplete",
            )
            .extra("new_effect", json!(false))
        })?;
    let source = store::source_by_id_with_cipher(&session.conn, source_id, &session.cipher)
        .map_err(|err| unseen_db(err, "source_lookup"))?
        .ok_or_else(|| {
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "source_row_missing")
                .extra("new_effect", json!(false))
                .extra("command_id", json!(req.command_id))
        })?;
    confirm_source_bytes(session, &source, &req.command_id)?;
    match classify_source(&req.source) {
        // The external file is gone, so its bytes are not read again. The hosted
        // hash was checked above, and the requested media type is still part of
        // the import fingerprint. Display name is not.
        SourceView::Absent => {
            let fp = fingerprint(&["import", &source.content_sha256, &req.media_type]);
            let expected_fp = session.cipher.dedup_key("payload_fingerprint", &fp);
            if expected_fp != existing.payload_fingerprint {
                return Err(checked_conflict(&req.command_id, &source)
                    .extra("requested_media_type", json!(req.media_type))
                    .extra("source_check", json!("absent")));
            }
            if let Some(map) = receipt.as_object_mut() {
                map.insert("source_check".into(), json!("absent"));
                map.insert(
                    "replay".into(),
                    json!("historical_receipt_source_not_rechecked"),
                );
                map.insert("payload_matches".into(), json!(true));
            }
            Ok(receipt)
        }
        SourceView::Unreadable(message) => Err(external_unverified(
            &receipt,
            &req.command_id,
            &req.media_type,
            "source_unreadable",
            "unreadable",
            Some(message),
        )),
        SourceView::NotFile => Err(external_unverified(
            &receipt,
            &req.command_id,
            &req.media_type,
            "source_not_a_file",
            "not_a_file",
            None,
        )),
        SourceView::TooLarge(len) => Err(checked_conflict(&req.command_id, &source)
            .extra("byte_length", json!(len))
            .extra("requested_media_type", json!(req.media_type))),
        SourceView::Ready { hash, len } => {
            let fp = fingerprint(&["import", &hash, &req.media_type]);
            let expected_fp = session.cipher.dedup_key("payload_fingerprint", &fp);
            if expected_fp != existing.payload_fingerprint || len as i64 != source.byte_length {
                return Err(checked_conflict(&req.command_id, &source)
                    .extra("requested_media_type", json!(req.media_type)));
            }
            if let Some(map) = receipt.as_object_mut() {
                map.insert("source_check".into(), json!("matched"));
            }
            Ok(receipt)
        }
    }
}

fn confirm_source_bytes(
    session: &Session,
    source: &SourceRow,
    command_id: &str,
) -> Result<(), Fail> {
    let object = store::object_by_id_with_cipher(&session.conn, &source.object_id, &session.cipher)
        .map_err(|err| unseen_db(err, "object_lookup"))?
        .ok_or_else(|| {
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "object_row_missing")
                .extra("new_effect", json!(false))
                .extra("command_id", json!(command_id))
        })?;
    let facts = facts::object_facts_with_cipher(
        &session.root,
        &object.object_id,
        Some(&object.relpath),
        &source.content_sha256,
        source.byte_length,
        &session.cipher,
    );
    hosted_facts_ok(&facts).map_err(|fail| fail.extra("command_id", json!(command_id)))
}

fn require_hosted_object_with_cipher(
    root: &Path,
    object: &ObjectRow,
    expected_hash: &str,
    expected_len: i64,
    cipher: &VaultCipher,
) -> Result<(), Fail> {
    let facts = facts::object_facts_with_cipher(
        root,
        &object.object_id,
        Some(&object.relpath),
        expected_hash,
        expected_len,
        cipher,
    );
    hosted_facts_ok(&facts)
}

fn hosted_facts_ok(facts: &ObjectFacts) -> Result<(), Fail> {
    if facts.id_rejected {
        return Err(bad_object("object_id_rejected"));
    }
    if let Some(message) = &facts.io_error {
        return Err(bad_object("object_unreadable").extra("os_error", json!(message)));
    }
    if facts.missing {
        return Err(bad_object("object_missing"));
    }
    if let Some(detail) = &facts.auth_error {
        return Err(bad_object("ciphertext_auth_failed").extra("detail", json!(detail)));
    }
    if !facts.hash_matches || !facts.length_matches {
        return Err(bad_object("hash_mismatch")
            .extra("actual_sha256", json!(facts.actual_hash))
            .extra("byte_length", json!(facts.actual_len)));
    }
    Ok(())
}

fn bad_object(reason: &str) -> Fail {
    Fail::new(EXIT_RECOVERY, "RecoveryRequired", reason)
        .extra("new_effect", json!(false))
        .extra("injected", json!(false))
}

fn payload_conflict(command_id: &str) -> Fail {
    Fail::new(EXIT_REJECTED, "Rejected", "payload_conflict")
        .extra("command_id", json!(command_id))
        .extra("new_effect", json!(false))
        .extra("payload_matches", json!(false))
        .extra("request_result", json!("rejected"))
}

fn checked_conflict(command_id: &str, source: &SourceRow) -> Fail {
    payload_conflict(command_id)
        .extra("preservation", json!(PRESERVED))
        .extra("object_intact", json!(true))
        .extra("source_id", json!(source.source_id))
        .extra("object_id", json!(source.object_id))
        .extra("content_sha256", json!(source.content_sha256))
        .extra("media_type", json!(source.media_type))
}

/// Hosted bytes for this command were checked. This call could not read the
/// external path, so the payload match is unknown and the hosted source stays
/// preserved. Media type is not compared here: unread bytes are not a conflict.
fn external_unverified(
    receipt: &Value,
    command_id: &str,
    requested_media: &str,
    reason: &'static str,
    source_check: &str,
    os_error: Option<String>,
) -> Fail {
    let mut fail = Fail::new(EXIT_INTEGRITY, "ExternalUnverified", reason)
        .extra("preservation", json!(PRESERVED))
        .extra("object_intact", json!(true))
        .extra("new_effect", json!(false))
        .extra("injected", json!(false))
        .extra("payload_verified", json!(false))
        .extra("payload_matches", Value::Null)
        .extra("source_check", json!(source_check))
        .extra("journal_label_update", json!("not_attempted"))
        .extra("request_result", json!("external_unverified"))
        .extra("command_id", json!(command_id))
        .extra("requested_media_type", json!(requested_media));
    if let Some(message) = os_error {
        fail = fail.extra("os_error", json!(message));
    }
    for key in [
        "source_id",
        "object_id",
        "content_sha256",
        "byte_length",
        "media_type",
        "occurrence_id",
    ] {
        if let Some(value) = receipt.get(key) {
            fail = fail.extra(key, value.clone());
        }
    }
    fail
}

fn label_miss_json(misses: &[journal::LabelMiss]) -> Value {
    json!(misses
        .iter()
        .map(|miss| {
            json!({
                "command_id": miss.command_id,
                "during": miss.during,
                "os_error": miss.os_error,
            })
        })
        .collect::<Vec<_>>())
}

fn stamp_label_misses_value(mut body: Value, misses: &[journal::LabelMiss]) -> Value {
    if misses.is_empty() {
        return body;
    }
    if let Some(map) = body.as_object_mut() {
        map.insert("journal_label_update".into(), json!("failed"));
        map.insert("journal_write_errors".into(), label_miss_json(misses));
    }
    body
}

fn stamp_label_misses_fail(fail: Fail, misses: &[journal::LabelMiss]) -> Fail {
    if misses.is_empty() {
        return fail;
    }
    fail.extra("journal_label_update", json!("failed"))
        .extra("journal_write_errors", label_miss_json(misses))
}

/// This command has no committed row. Exit 15 may say so. Any preservation
/// value already chosen by a replay stays as it is.
fn note_uncommitted(fail: Fail) -> Fail {
    if fail.code != EXIT_NOT_PRESERVED || fail.extra.contains_key("preservation") {
        return fail;
    }
    fail.extra("preservation", json!(NOT_PRESERVED))
}

/// An exit 15 that never learned whether history was committed must not keep
/// the NotPreserved outcome. Callers that already set preservation are left alone.
fn demote_unscoped(mut fail: Fail) -> Fail {
    if fail.code != EXIT_NOT_PRESERVED || fail.extra.contains_key("preservation") {
        return fail;
    }
    fail.code = EXIT_UNCERTAIN;
    fail.outcome = "Uncertain";
    fail.reason = "vault_unseen".into();
    fail.extra.insert("new_effect".into(), Value::Null);
    fail
}

fn stamp_journal_list(mut body: Value, message: Option<&str>) -> Value {
    let Some(message) = message else {
        return body;
    };
    if let Some(map) = body.as_object_mut() {
        map.insert("journal_list".into(), json!("failed"));
        map.insert("journal_list_error".into(), json!(message));
    }
    body
}

fn stamp_journal_list_fail(fail: Fail, message: Option<&str>) -> Fail {
    let Some(message) = message else {
        return fail;
    };
    fail.extra("journal_list", json!("failed"))
        .extra("journal_list_error", json!(message))
}

fn attach_notice(report: &mut Report, code: &str, during: &str, os_error: &str) {
    let Some(body) = report.body.as_object_mut() else {
        return;
    };
    if let Some(alerts) = body
        .entry("alerts")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
    {
        alerts.push(json!({
            "code": code,
            "during": during,
            "os_error": os_error,
        }));
    }
    body.insert("new_effect".into(), json!(false));
    if report.code == EXIT_OK {
        report.code = EXIT_INTEGRITY;
        body.insert("outcome".into(), json!("IntegrityAlert"));
    }
}

fn apply_label_misses(report: &mut Report, misses: &[journal::LabelMiss]) {
    if misses.is_empty() {
        return;
    }
    let Some(body) = report.body.as_object_mut() else {
        return;
    };
    if let Some(alerts) = body
        .entry("alerts")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
    {
        for miss in misses {
            alerts.push(json!({
                "code": "journal_label_not_updated",
                "command_id": miss.command_id,
                "during": miss.during,
                "os_error": miss.os_error,
            }));
        }
    }
    body.insert("journal_label_update".into(), json!("failed"));
    body.insert("journal_write_errors".into(), label_miss_json(misses));
    body.insert("new_effect".into(), json!(false));
    if report.code == EXIT_OK {
        report.code = EXIT_INTEGRITY;
        body.insert("outcome".into(), json!("IntegrityAlert"));
    }
}

fn refuse_unreached_object_fsync(hooks: &HookRun) -> Result<(), Fail> {
    if hooks.hooks.inject_point.as_deref() == Some("object_fsync") {
        return Err(
            Fail::new(EXIT_FAULT_MISSED, "FaultNotReached", "object_fsync")
                .extra("injected", json!(true))
                .extra("preservation", json!(NOT_PRESERVED))
                .extra("new_effect", json!(false))
                .extra("published", json!(false)),
        );
    }
    Ok(())
}

fn finish_after_commit(
    result: Value,
    after: impl FnOnce() -> Result<(), Fail>,
) -> Result<Value, Fail> {
    match after() {
        Ok(()) => Ok(result),
        Err(fail) => Ok(note_post_commit(result, &fail)),
    }
}

fn note_post_commit(mut result: Value, fail: &Fail) -> Value {
    if let Some(map) = result.as_object_mut() {
        map.insert("post_commit_io".into(), json!(true));
        map.insert("outcome".into(), json!("Committed"));
        map.insert("preservation".into(), json!(PRESERVED));
        map.insert("new_effect".into(), json!(true));
        map.insert("injected".into(), json!(false));
        if let Some(during) = fail.extra.get("during") {
            map.insert("during".into(), during.clone());
        }
        if let Some(os_error) = fail.extra.get("os_error") {
            map.insert("os_error".into(), os_error.clone());
        }
    }
    result
}

fn settle_commit(
    root: &Path,
    command_id: &str,
    err: rusqlite::Error,
    cipher: &VaultCipher,
) -> Result<Value, Fail> {
    match read_committed_with_cipher(root, command_id, cipher) {
        Ok(Some(row)) => {
            let mut body = already_committed(&row)?;
            if let Some(map) = body.as_object_mut() {
                map.insert("commit_error".into(), json!(err.to_string()));
                map.insert("visible_despite_commit_error".into(), json!(true));
            }
            Ok(body)
        }
        Ok(None) => Err(db_fail(err, "db_commit")),
        Err(_) => Err(uncertain(
            command_id,
            "after_commit_error",
            &err.to_string(),
        )),
    }
}

fn uncertain(command_id: &str, during: &str, detail: &str) -> Fail {
    Fail::new(EXIT_UNCERTAIN, "Uncertain", "commit_visibility_unknown")
        .extra("command_id", json!(command_id))
        .extra("during", json!(during))
        .extra("detail", json!(detail))
        .extra("new_effect", Value::Null)
}

fn unsupported_fs(magic: i64) -> Fail {
    Fail::new(
        EXIT_UNSUPPORTED_FS,
        "UnsupportedFilesystem",
        "network_filesystem",
    )
    .extra("filesystem_magic", json!(format!("0x{magic:x}")))
    .extra("created_new_vault", json!(false))
}

// --- Format 6 Read-Only Mail Sync Orchestration ---

const MAX_MAIL_SYNC_BATCH: usize = 300;
const MAX_MAIL_PREVIEW_ITEMS: usize = 300;

/// Plain TCP IMAP is strictly forbidden for all remote hosts.
/// Allowed ONLY for `127.0.0.1` loopback during unit tests (`cfg(test)`) or when
/// automated integration tests explicitly opt in via `SUBVAULT_TEST_PLAIN_IMAP=1`.
pub(crate) fn allow_loopback_plain_imap(host: &str) -> bool {
    if host.trim() != "127.0.0.1" {
        return false;
    }
    #[cfg(test)]
    {
        std::env::var("SUBVAULT_TEST_PLAIN_IMAP").as_deref() != Ok("0")
    }
    #[cfg(not(test))]
    {
        std::env::var("SUBVAULT_TEST_PLAIN_IMAP").as_deref() == Ok("1")
    }
}

#[derive(Clone, Debug)]
pub struct MailAccountPublic {
    pub account_id: String,
    pub provider: String,
    pub label: String,
    pub default_account_label: Option<String>,
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub has_saved_secret: bool,
    pub save_secret: bool,
    pub mailbox: String,
    pub proxy_url: Option<String>,
    pub default_days: u32,
    pub search_query: Option<String>,
    pub extract_pdf_attachments: bool,
    pub last_sync_at: Option<i64>,
    pub last_sync_summary: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl MailAccountPublic {
    pub fn from_row(row: &store::MailAccountRow) -> Self {
        Self {
            account_id: row.account_id.clone(),
            provider: row.provider.clone(),
            label: row.label.clone(),
            default_account_label: row.default_account_label.clone(),
            enabled: row.enabled,
            host: row.host.clone(),
            port: row.port,
            username: row.username.clone(),
            has_saved_secret: row.secret.as_deref().is_some_and(|s| !s.is_empty()),
            save_secret: row.save_secret,
            mailbox: row.mailbox.clone(),
            proxy_url: row.proxy_url.clone(),
            default_days: row.default_days,
            search_query: row.search_query.clone(),
            extract_pdf_attachments: row.extract_pdf_attachments,
            last_sync_at: row.last_sync_at,
            last_sync_summary: row.last_sync_summary.clone(),
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "account_id": self.account_id,
            "provider": self.provider,
            "label": self.label,
            "default_account_label": self.default_account_label,
            "enabled": self.enabled,
            "host": self.host,
            "port": self.port,
            "username": self.username,
            "has_saved_secret": self.has_saved_secret,
            "save_secret": self.save_secret,
            "mailbox": self.mailbox,
            "proxy_url": self.proxy_url,
            "default_days": self.default_days,
            "search_query": self.search_query,
            "extract_pdf_attachments": self.extract_pdf_attachments,
            "last_sync_at": self.last_sync_at,
            "last_sync_summary": self.last_sync_summary,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
        })
    }
}

pub struct SaveMailAccountRequest {
    pub vault: PathBuf,
    pub auth: AuthInput,
    pub account_id: Option<String>,
    pub provider: String,
    pub label: String,
    pub default_account_label: Option<String>,
    pub enabled: bool,
    pub allow_duplicate: bool,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub secret: Option<Zeroizing<String>>,
    pub save_secret: bool,
    pub mailbox: String,
    pub proxy_url: Option<String>,
    pub default_days: u32,
    pub search_query: Option<String>,
    pub extract_pdf_attachments: bool,
}

pub enum MailTestTarget {
    SavedAccount {
        vault: PathBuf,
        auth: AuthInput,
        account_id: String,
        temp_secret: Option<Zeroizing<String>>,
        provider_override: Option<String>,
        host_override: Option<String>,
        port_override: Option<u16>,
        username_override: Option<String>,
        proxy_override: Option<Option<String>>,
    },
    Inline {
        provider: String,
        host: String,
        port: u16,
        username: String,
        secret: Zeroizing<String>,
        proxy_url: Option<String>,
    },
}

pub struct MailPreviewParams {
    pub vault: PathBuf,
    pub auth: AuthInput,
    pub account_id: String,
    pub temp_secret: Option<Zeroizing<String>>,
    pub mailbox: Option<String>,
    pub days: Option<u32>,
    pub search_query: Option<String>,
    pub max_items: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct MailPreviewEntry {
    pub uid: u32,
    pub size_bytes: u64,
    pub internal_date: String,
    pub date_iso: Option<String>,
    pub from: String,
    pub subject: String,
    pub message_id: Option<String>,
    pub has_pdf_attachment: bool,
    pub already_synced: bool,
    pub bill_class: String,
    pub bill_class_reason: Option<String>,
}

impl MailPreviewEntry {
    pub fn to_json(&self) -> Value {
        json!({
            "uid": self.uid,
            "size_bytes": self.size_bytes,
            "internal_date": self.internal_date,
            "date_iso": self.date_iso,
            "from": self.from,
            "subject": self.subject,
            "message_id": self.message_id,
            "has_pdf_attachment": self.has_pdf_attachment,
            "already_synced": self.already_synced,
            "bill_class": self.bill_class,
            "bill_class_reason": self.bill_class_reason,
        })
    }
}

#[derive(Clone, Debug)]
pub struct MailAccountPreview {
    pub account_id: String,
    pub mailbox: String,
    pub uidvalidity: u32,
    pub total_matched: usize,
    pub items: Vec<MailPreviewEntry>,
}

pub struct MailSyncParams {
    pub vault: PathBuf,
    pub auth: AuthInput,
    pub account_id: String,
    pub temp_secret: Option<Zeroizing<String>>,
    pub mailbox: Option<String>,
    pub uids: Vec<u32>,
    pub extract_pdf_attachments: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct MailSyncResult {
    pub account_id: String,
    pub mailbox: String,
    pub uidvalidity: u32,
    pub synced_count: usize,
    pub pdf_attachment_count: usize,
    pub reused_count: usize,
    pub skipped_count: usize,
    pub failed_count: usize,
    pub entries: Vec<Value>,
}

pub struct SyncMailCliRequest {
    pub vault: PathBuf,
    pub account_id: Option<String>,
    pub all: bool,
    pub mailbox: Option<String>,
    pub days: Option<u32>,
    pub query: Option<String>,
    pub max_items: Option<usize>,
    pub dry_run: bool,
    pub mail_secret_file: Option<PathBuf>,
    pub mail_secret_stdin: bool,
    pub auth: AuthInput,
}

pub(crate) struct ResolvedMailSyncPlan {
    pub account: store::MailAccountRow,
    pub connect_cfg: crate::mail_imap::MailConnectConfig,
    pub mailbox: String,
    pub uids: Vec<u32>,
    pub extract_pdf_attachments: bool,
}

fn map_mail_error(err: crate::mail_imap::MailError) -> Fail {
    let code = match err.code {
        "mail_auth_failed" => EXIT_AUTH,
        "mail_mailbox_not_found" | "mail_too_large" | "mail_bad_config" => EXIT_REJECTED,
        _ => EXIT_NOT_PRESERVED,
    };
    Fail::new(code, "MailError", err.code)
        .extra("mail_error", json!(err.message))
        .extra("new_effect", json!(false))
}

fn normalize_mail_provider(raw: &str) -> Result<String, Fail> {
    let p = raw.trim().to_ascii_lowercase();
    let norm = if p.is_empty() { "custom" } else { p.as_str() };
    match norm {
        "gmail" | "qq" | "163" | "126" | "icloud" | "tencent_exmail" | "ali_exmail"
        | "fastmail" | "outlook" | "custom" => Ok(norm.to_string()),
        _ => Err(Fail::new(EXIT_USAGE, "Usage", "bad_mail_provider")),
    }
}

fn validate_mail_host(raw: &str) -> Result<String, Fail> {
    let host = raw.trim();
    if host.is_empty()
        || host.len() > 253
        || host.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_mail_host"));
    }
    Ok(host.to_string())
}

fn validate_mail_username(raw: &str) -> Result<String, Fail> {
    let user = raw.trim();
    if user.is_empty() || user.len() > 320 || user.chars().any(|c| c.is_control()) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_mail_username"));
    }
    Ok(user.to_string())
}

fn clean_opt_mail_text(raw: Option<String>, max_len: usize) -> Result<Option<String>, Fail> {
    let Some(val) = raw else {
        return Ok(None);
    };
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > max_len || trimmed.chars().any(|c| c == '\r' || c == '\n' || c == '\0') {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_mail_field"));
    }
    Ok(Some(trimmed.to_string()))
}

fn validate_mail_account_id(id: &str) -> Result<(), Fail> {
    if id.is_empty() || !is_command_id(id) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_mail_account_id"));
    }
    Ok(())
}

pub fn list_mail_accounts(
    vault: &Path,
    auth: &AuthInput,
) -> Result<(Vec<MailAccountPublic>, Option<ProtectionMode>), Fail> {
    let session = open_real_session(vault, auth)?;
    let rows = store::list_mail_accounts_with_cipher(&session.conn, &session.cipher)
        .map_err(|err| unseen_db(err, "list_mail_accounts"))?;
    let accounts = rows.iter().map(MailAccountPublic::from_row).collect();
    Ok((accounts, session.protection))
}

pub fn save_mail_account(req: SaveMailAccountRequest) -> Result<MailAccountPublic, Fail> {
    let provider = normalize_mail_provider(&req.provider)?;
    let host = validate_mail_host(&req.host)?;
    if req.port == 0 {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_mail_port"));
    }
    let username = validate_mail_username(&req.username)?;
    let label_raw = req.label.trim();
    let label = if label_raw.is_empty() {
        username.clone()
    } else if label_raw.len() > 200 || label_raw.chars().any(|c| c.is_control()) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_mail_label"));
    } else {
        label_raw.to_string()
    };
    let mailbox_raw = req.mailbox.trim();
    let mailbox = if mailbox_raw.is_empty() {
        "INBOX".to_string()
    } else if mailbox_raw.len() > 256 || mailbox_raw.chars().any(|c| c.is_control()) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_mail_mailbox"));
    } else {
        mailbox_raw.to_string()
    };
    let proxy_url = clean_opt_mail_text(req.proxy_url, 512)?;
    let search_query = clean_opt_mail_text(req.search_query, 512)?;
    let default_account_label = clean_opt_mail_text(req.default_account_label, 200)?;

    let session = open_real_session(&req.vault, &req.auth)?;
    let existing = match req
        .account_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(id) => {
            validate_mail_account_id(id)?;
            store::get_mail_account_with_cipher(&session.conn, id, &session.cipher)
                .map_err(|err| unseen_db(err, "get_mail_account"))?
        }
        None => None,
    };

    let account_id = match req
        .account_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(id) => id.to_string(),
        None => ids::random_id("mail_").map_err(|err| io_fail(err, "random"))?,
    };

    if !req.allow_duplicate {
        let existing_all = store::list_mail_accounts_with_cipher(&session.conn, &session.cipher)
            .map_err(|err| unseen_db(err, "list_mail_accounts"))?;
        let norm_mb = |m: &str| {
            let t = m.trim();
            if t.eq_ignore_ascii_case("INBOX") {
                "INBOX".to_string()
            } else {
                t.to_string()
            }
        };
        let target_key = (
            host.to_ascii_lowercase(),
            req.port,
            username.to_ascii_lowercase(),
            norm_mb(&mailbox),
        );
        if let Some(dup) = existing_all.iter().find(|other| {
            other.account_id != account_id
                && (
                    other.host.to_ascii_lowercase(),
                    other.port,
                    other.username.to_ascii_lowercase(),
                    norm_mb(&other.mailbox),
                ) == target_key
        }) {
            return Err(
                Fail::new(EXIT_REJECTED, "Rejected", "duplicate_mail_account")
                    .extra("new_effect", json!(false))
                    .extra("existing_account_id", json!(dup.account_id)),
            );
        }
    }

    let resolved_secret = if !req.save_secret {
        None
    } else {
        let incoming_norm = req
            .secret
            .as_deref()
            .map(|s| crate::mail_imap::normalize_secret_for_provider(&provider, s))
            .filter(|s| !s.is_empty())
            .map(Zeroizing::new);
        match incoming_norm {
            Some(sec) => Some(sec),
            None => existing.as_ref().and_then(|e| e.secret.clone()),
        }
    };

    let now = now_ms();
    let row = store::MailAccountRow {
        account_id,
        provider,
        label,
        default_account_label,
        enabled: req.enabled,
        host,
        port: req.port,
        username,
        secret: resolved_secret,
        save_secret: req.save_secret,
        mailbox,
        proxy_url,
        default_days: req.default_days.min(3650),
        search_query,
        extract_pdf_attachments: req.extract_pdf_attachments,
        last_sync_at: existing.as_ref().and_then(|e| e.last_sync_at),
        last_sync_summary: existing.as_ref().and_then(|e| e.last_sync_summary.clone()),
        created_at: existing.as_ref().map_or(now, |e| e.created_at),
        updated_at: now,
    };

    let tx = session
        .conn
        .unchecked_transaction()
        .map_err(|err| db_fail(err, "mail_account_begin"))?;
    store::upsert_mail_account_with_cipher(&tx, &row, &session.cipher)
        .map_err(|err| db_fail(err, "upsert_mail_account"))?;
    tx.commit()
        .map_err(|err| db_fail(err, "mail_account_commit"))?;
    let _ = store::checkpoint(&session.conn);
    Ok(MailAccountPublic::from_row(&row))
}

pub fn delete_mail_account(vault: &Path, account_id: &str, auth: &AuthInput) -> Result<bool, Fail> {
    let id = account_id.trim();
    validate_mail_account_id(id)?;
    let session = open_real_session(vault, auth)?;
    let tx = session
        .conn
        .unchecked_transaction()
        .map_err(|err| db_fail(err, "mail_delete_begin"))?;
    let deleted = store::delete_mail_account_with_cipher(&tx, id, &session.cipher)
        .map_err(|err| db_fail(err, "delete_mail_account"))?;
    tx.commit()
        .map_err(|err| db_fail(err, "mail_delete_commit"))?;
    let _ = store::checkpoint(&session.conn);
    Ok(deleted)
}

pub(crate) fn load_mail_account_row(
    vault: &Path,
    account_id: &str,
    auth: &AuthInput,
) -> Result<store::MailAccountRow, Fail> {
    let id = account_id.trim();
    validate_mail_account_id(id)?;
    let session = open_real_session(vault, auth)?;
    store::get_mail_account_with_cipher(&session.conn, id, &session.cipher)
        .map_err(|err| unseen_db(err, "get_mail_account"))?
        .ok_or_else(|| {
            Fail::new(EXIT_REJECTED, "Rejected", "mail_account_not_found")
                .extra("new_effect", json!(false))
        })
}

fn build_mail_connect_config(
    provider: &str,
    host: &str,
    port: u16,
    username: &str,
    secret_candidate: Option<&str>,
    proxy_url: Option<String>,
) -> Result<crate::mail_imap::MailConnectConfig, Fail> {
    let norm_provider = normalize_mail_provider(provider)?;
    let norm_host = validate_mail_host(host)?;
    if port == 0 {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_mail_port"));
    }
    let norm_user = validate_mail_username(username)?;
    let raw_secret = secret_candidate.unwrap_or("");
    let norm_secret = crate::mail_imap::normalize_secret_for_provider(&norm_provider, raw_secret);
    if norm_secret.is_empty() {
        return Err(Fail::new(EXIT_AUTH, "KeyRequired", "mail_secret_required")
            .extra("new_effect", json!(false)));
    }
    let clean_proxy = clean_opt_mail_text(proxy_url, 512)?;
    let allow_plain = allow_loopback_plain_imap(&norm_host);
    Ok(crate::mail_imap::MailConnectConfig {
        provider: norm_provider,
        host: norm_host,
        port,
        username: norm_user,
        secret: norm_secret,
        proxy_url: clean_proxy,
        allow_insecure_loopback_plain: allow_plain,
    })
}

pub(crate) fn resolve_mail_test_config(
    target: MailTestTarget,
) -> Result<crate::mail_imap::MailConnectConfig, Fail> {
    match target {
        MailTestTarget::SavedAccount {
            vault,
            auth,
            account_id,
            temp_secret,
            provider_override,
            host_override,
            port_override,
            username_override,
            proxy_override,
        } => {
            let acc = load_mail_account_row(&vault, &account_id, &auth)?;
            let provider = provider_override
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&acc.provider);
            let host = host_override
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&acc.host);
            let port = port_override.filter(|&p| p > 0).unwrap_or(acc.port);
            let username = username_override
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&acc.username);
            let proxy_url = match proxy_override {
                Some(over) => over,
                None => acc.proxy_url.clone(),
            };
            let secret = temp_secret
                .as_deref()
                .map(String::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| acc.secret.as_deref().map(String::as_str));
            build_mail_connect_config(provider, host, port, username, secret, proxy_url)
        }
        MailTestTarget::Inline {
            provider,
            host,
            port,
            username,
            secret,
            proxy_url,
        } => build_mail_connect_config(&provider, &host, port, &username, Some(&secret), proxy_url),
    }
}

pub fn test_mail_connection(
    target: MailTestTarget,
) -> Result<crate::mail_imap::TestConnectionResult, Fail> {
    let cfg = resolve_mail_test_config(target)?;
    crate::mail_imap::test_connection_and_list(&cfg).map_err(map_mail_error)
}

pub(crate) fn prepare_mail_preview(
    params: &MailPreviewParams,
) -> Result<
    (
        crate::mail_imap::MailConnectConfig,
        crate::mail_imap::MailPreviewRequest,
    ),
    Fail,
> {
    let acc = load_mail_account_row(&params.vault, &params.account_id, &params.auth)?;
    let secret = params
        .temp_secret
        .as_deref()
        .map(String::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| acc.secret.as_deref().map(String::as_str));
    let cfg = build_mail_connect_config(
        &acc.provider,
        &acc.host,
        acc.port,
        &acc.username,
        secret,
        acc.proxy_url.clone(),
    )?;
    let mailbox = params
        .mailbox
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&acc.mailbox)
        .to_string();
    let raw_days = params.days.unwrap_or(acc.default_days);
    let since_days = if raw_days == 0 {
        None
    } else {
        Some(raw_days.min(3650))
    };
    let search_query = match &params.search_query {
        Some(q) => {
            let trimmed = q.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        None => acc.search_query.clone().filter(|s| !s.trim().is_empty()),
    };
    let max_items = params
        .max_items
        .unwrap_or(100)
        .clamp(1, MAX_MAIL_PREVIEW_ITEMS);
    let req = crate::mail_imap::MailPreviewRequest {
        mailbox,
        since_days,
        search_query,
        max_items,
    };
    Ok((cfg, req))
}

pub(crate) fn annotate_mail_preview_synced(
    vault: &Path,
    auth: &AuthInput,
    account_id: &str,
    raw: crate::mail_imap::MailPreviewResult,
) -> Result<MailAccountPreview, Fail> {
    let session = open_real_session(vault, auth)?;
    let synced_uids = store::list_synced_uids_with_cipher(
        &session.conn,
        account_id,
        &raw.mailbox,
        raw.uidvalidity,
        &session.cipher,
    )
    .map_err(|err| unseen_db(err, "list_synced_uids"))?;
    let synced_mids = store::list_synced_message_id_hashes_with_cipher(
        &session.conn,
        account_id,
        &raw.mailbox,
        &session.cipher,
    )
    .map_err(|err| unseen_db(err, "list_synced_message_ids"))?;

    let items = raw
        .items
        .into_iter()
        .map(|item| {
            let mid_synced = item
                .message_id
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .is_some_and(|mid| {
                    synced_mids.contains(&store::mail_dedup_hash(
                        &session.cipher,
                        "mail_message_id",
                        mid,
                    ))
                });
            let already_synced = synced_uids.contains(&item.uid) || mid_synced;
            let cls = crate::classifier::classify_mail_headers(
                &item.from,
                &item.subject,
                item.has_pdf_attachment,
            );
            MailPreviewEntry {
                uid: item.uid,
                size_bytes: item.size_bytes,
                internal_date: item.internal_date,
                date_iso: item.date_iso,
                from: item.from,
                subject: item.subject,
                message_id: item.message_id,
                has_pdf_attachment: item.has_pdf_attachment,
                already_synced,
                bill_class: cls.label.to_string(),
                bill_class_reason: cls.reason.map(str::to_string),
            }
        })
        .collect();

    Ok(MailAccountPreview {
        account_id: account_id.to_string(),
        mailbox: raw.mailbox,
        uidvalidity: raw.uidvalidity,
        total_matched: raw.total_matched,
        items,
    })
}

pub fn preview_mail_account(params: MailPreviewParams) -> Result<MailAccountPreview, Fail> {
    let (cfg, req) = prepare_mail_preview(&params)?;
    let raw = crate::mail_imap::preview_messages(&cfg, &req).map_err(map_mail_error)?;
    annotate_mail_preview_synced(&params.vault, &params.auth, &params.account_id, raw)
}

pub(crate) fn prepare_mail_sync_plan(
    params: &MailSyncParams,
) -> Result<ResolvedMailSyncPlan, Fail> {
    let acc = load_mail_account_row(&params.vault, &params.account_id, &params.auth)?;
    let secret = params
        .temp_secret
        .as_deref()
        .map(String::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| acc.secret.as_deref().map(String::as_str));
    let connect_cfg = build_mail_connect_config(
        &acc.provider,
        &acc.host,
        acc.port,
        &acc.username,
        secret,
        acc.proxy_url.clone(),
    )?;
    let mailbox = params
        .mailbox
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&acc.mailbox)
        .to_string();
    let mut seen = BTreeSet::new();
    let mut uids = Vec::new();
    for &u in &params.uids {
        if u > 0 && seen.insert(u) {
            uids.push(u);
            if uids.len() >= MAX_MAIL_SYNC_BATCH {
                break;
            }
        }
    }
    let extract_pdf_attachments = params
        .extract_pdf_attachments
        .unwrap_or(acc.extract_pdf_attachments);
    Ok(ResolvedMailSyncPlan {
        account: acc,
        connect_cfg,
        mailbox,
        uids,
        extract_pdf_attachments,
    })
}

struct MailSyncTempDir(PathBuf);

impl MailSyncTempDir {
    fn create() -> io::Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "subvault-mail-sync-{}",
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
        Ok(Self(path))
    }
}

impl Drop for MailSyncTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn truncate_utf8_on_boundary(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn sanitize_mail_filename(raw: &str, fallback_stem: &str, required_ext: &str) -> String {
    let base = Path::new(raw)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(raw);
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches(['.', ' ']);
    let stem_raw = if trimmed
        .to_ascii_lowercase()
        .ends_with(&required_ext.to_ascii_lowercase())
    {
        &trimmed[..trimmed.len() - required_ext.len()]
    } else {
        trimmed
    };
    let stem_clean = stem_raw.trim_matches(['.', ' ']);
    let max_stem = 170usize.saturating_sub(required_ext.len());
    let bounded_stem = truncate_utf8_on_boundary(stem_clean, max_stem).trim_matches(['.', ' ']);
    let chosen_stem = if bounded_stem.is_empty()
        || bounded_stem == "."
        || bounded_stem == ".."
        || ids::is_windows_reserved_name(bounded_stem)
    {
        fallback_stem
    } else {
        bounded_stem
    };
    let candidate = format!("{chosen_stem}{required_ext}");
    if is_display_name(&candidate) {
        candidate
    } else {
        format!("{fallback_stem}{required_ext}")
    }
}

fn sender_display_hint(from: Option<&str>) -> Option<String> {
    let raw = from?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some((before, _)) = raw.split_once('<') {
        let name = before.trim().trim_matches('"').trim_matches('\'').trim();
        if !name.is_empty() && !name.contains('@') && name.len() <= 100 {
            return Some(name.to_string());
        }
    }
    let email_part = raw
        .split_once('<')
        .and_then(|(_, rest)| rest.split_once('>').map(|(e, _)| e))
        .unwrap_or(raw)
        .trim();
    let (_, domain) = email_part.split_once('@')?;
    let domain_lower = domain.trim().to_ascii_lowercase();
    let labels: Vec<&str> = domain_lower.split('.').filter(|s| !s.is_empty()).collect();
    if labels.len() < 2 {
        return None;
    }
    let root = labels[labels.len() - 2];
    if matches!(
        root,
        "gmail" | "qq" | "163" | "126" | "icloud" | "me" | "outlook" | "hotmail" | "yahoo" | "live"
    ) {
        return None;
    }
    let mut chars = root.chars();
    let first = chars.next()?;
    Some(format!("{}{}", first.to_ascii_uppercase(), chars.as_str()))
}

fn parse_rfc2822_date_iso(raw: Option<&str>) -> Option<String> {
    let text = raw?.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(d) = crate::real_extract::parse_date_token(text) {
        return Some(d);
    }
    let cleaned = text.replace(',', " ");
    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    for win in tokens.windows(3) {
        let Ok(day) = win[0].parse::<u32>() else {
            continue;
        };
        if !(1..=31).contains(&day) {
            continue;
        }
        let month = match win[1].to_ascii_lowercase().as_str() {
            "jan" | "january" => 1u32,
            "feb" | "february" => 2,
            "mar" | "march" => 3,
            "apr" | "april" => 4,
            "may" => 5,
            "jun" | "june" => 6,
            "jul" | "july" => 7,
            "aug" | "august" => 8,
            "sep" | "sept" | "september" => 9,
            "oct" | "october" => 10,
            "nov" | "november" => 11,
            "dec" | "december" => 12,
            _ => continue,
        };
        let Ok(year) = win[2].parse::<u32>() else {
            continue;
        };
        if !(1970..=2199).contains(&year) {
            continue;
        }
        let candidate = format!("{year:04}-{month:02}-{day:02}");
        if let Some(valid) = crate::real_extract::parse_date_token(&candidate) {
            return Some(valid);
        }
    }
    None
}

fn seed_pdf_attachment_metadata(
    vault: &Path,
    auth: &AuthInput,
    pdf_source_id: &str,
    parent_vendor: Option<&str>,
    parent_bill_date: Option<&str>,
    parent_account_label: Option<&str>,
    provenance_subject: &str,
) -> Result<(), Fail> {
    let session = open_real_session(vault, auth)?;
    let existing = store::get_annotation_with_cipher(&session.conn, pdf_source_id, &session.cipher)
        .map_err(|err| unseen_db(err, "get_pdf_annotation"))?;
    if existing.as_ref().is_some_and(|a| a.user_edited) {
        return Ok(());
    }
    let mut ann = existing.unwrap_or_else(|| store::SourceAnnotation {
        source_id: pdf_source_id.to_string(),
        billing_cycle: "unknown".into(),
        asset_kind: "general".into(),
        reimburse_status: "none".into(),
        ..Default::default()
    });
    let is_blank = |opt: &Option<String>| opt.as_deref().is_none_or(|s| s.trim().is_empty());
    let mut changed = false;

    if is_blank(&ann.vendor) {
        if let Some(v) = parent_vendor.map(str::trim).filter(|s| !s.is_empty()) {
            ann.vendor = Some(v.to_string());
            changed = true;
        }
    }
    if is_blank(&ann.bill_date) {
        if let Some(d) = parent_bill_date
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(crate::real_extract::parse_date_token)
        {
            ann.bill_date = Some(d);
            changed = true;
        }
    }
    if is_blank(&ann.account_label) {
        if let Some(a) = parent_account_label
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            ann.account_label = Some(a.to_string());
            changed = true;
        }
    }
    if is_blank(&ann.notes) {
        let clean_subj: String = provenance_subject
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let subj_short = clean_subj.split_whitespace().collect::<Vec<_>>().join(" ");
        let subj_bounded = truncate_utf8_on_boundary(&subj_short, 160);
        if !subj_bounded.is_empty() {
            ann.notes = Some(format!("来自邮件附件：{subj_bounded}"));
            changed = true;
        }
    }

    if changed {
        ann.updated_at = now_ms();
        let tx = session
            .conn
            .unchecked_transaction()
            .map_err(|err| db_fail(err, "seed_pdf_begin"))?;
        store::upsert_annotation_with_cipher(&tx, &ann, &session.cipher)
            .map_err(|err| db_fail(err, "seed_pdf_annotation"))?;
        tx.commit().map_err(|err| db_fail(err, "seed_pdf_commit"))?;
        let _ = store::checkpoint(&session.conn);
    }
    Ok(())
}

fn seed_email_account_label(
    vault: &Path,
    auth: &AuthInput,
    source_id: &str,
    fallback_label: Option<&str>,
    override_auto: bool,
) -> Result<(), Fail> {
    let Some(lbl) = fallback_label.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let session = open_real_session(vault, auth)?;
    let existing = store::get_annotation_with_cipher(&session.conn, source_id, &session.cipher)
        .map_err(|err| unseen_db(err, "get_email_annotation"))?;
    if existing.as_ref().is_some_and(|a| {
        a.user_edited
            || (!override_auto
                && a.account_label
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty()))
    }) {
        return Ok(());
    }
    let mut ann = existing.unwrap_or_else(|| store::SourceAnnotation {
        source_id: source_id.to_string(),
        billing_cycle: "unknown".into(),
        asset_kind: "general".into(),
        reimburse_status: "none".into(),
        ..Default::default()
    });
    ann.account_label = Some(lbl.to_string());
    ann.updated_at = now_ms();
    let tx = session
        .conn
        .unchecked_transaction()
        .map_err(|err| db_fail(err, "seed_email_label_begin"))?;
    store::upsert_annotation_with_cipher(&tx, &ann, &session.cipher)
        .map_err(|err| db_fail(err, "seed_email_label"))?;
    tx.commit()
        .map_err(|err| db_fail(err, "seed_email_label_commit"))?;
    let _ = store::checkpoint(&session.conn);
    Ok(())
}

fn resolve_mail_default_label(account: &store::MailAccountRow) -> Option<String> {
    account
        .default_account_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            let lbl = account.label.trim();
            if !lbl.is_empty() {
                Some(lbl.to_string())
            } else {
                let u = account.username.trim();
                if !u.is_empty() {
                    Some(u.to_string())
                } else {
                    None
                }
            }
        })
}

pub(crate) fn ingest_fetched_mail_messages(
    vault: &Path,
    auth: &AuthInput,
    plan: &ResolvedMailSyncPlan,
    uidvalidity: u32,
    fetched: Vec<Result<crate::mail_imap::FetchedMessage, (u32, crate::mail_imap::MailError)>>,
) -> Result<MailSyncResult, Fail> {
    let tmp_guard = MailSyncTempDir::create().map_err(|err| io_fail(err, "mail_sync_temp_dir"))?;
    let batch_id = ids::random_id("b_").map_err(|err| io_fail(err, "random"))?;

    let mut synced_count = 0usize;
    let mut pdf_attachment_count = 0usize;
    let mut reused_count = 0usize;
    let mut skipped_count = 0usize;
    let mut failed_count = 0usize;
    let mut entries: Vec<Value> = Vec::new();
    let mut to_record: Vec<(u32, Option<String>, Option<String>)> = Vec::new();

    for item in fetched {
        let msg = match item {
            Ok(m) => m,
            Err((uid, err)) => {
                if err.code == "mail_too_large" {
                    skipped_count += 1;
                    entries.push(json!({
                        "uid": uid,
                        "kind": "email",
                        "status": "skipped",
                        "error": err.code,
                        "message": err.message,
                    }));
                } else {
                    failed_count += 1;
                    entries.push(json!({
                        "uid": uid,
                        "kind": "email",
                        "status": "failed",
                        "error": err.code,
                        "message": err.message,
                    }));
                }
                continue;
            }
        };

        if msg.raw_eml.is_empty() || msg.raw_eml.len() > crate::mail_imap::MAX_MAIL_BYTES {
            skipped_count += 1;
            entries.push(json!({
                "uid": msg.uid,
                "kind": "email",
                "status": "skipped",
                "error": "mail_too_large",
                "message": "邮件体积为空或超出单封 8 MiB 上限，已跳过",
            }));
            continue;
        }

        let parsed = crate::mime::parse_email_or_mhtml(&msg.raw_eml);
        let subject = parsed
            .as_ref()
            .and_then(|p| p.headers.subject.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let message_id = parsed.as_ref().and_then(|p| p.headers.message_id.clone());
        let eml_filename = sanitize_mail_filename(
            subject.as_deref().unwrap_or(""),
            &format!("mail-{}", msg.uid),
            ".eml",
        );
        let msg_dir = tmp_guard.0.join(format!("m_{}", msg.uid));
        if let Err(err) = fs::create_dir_all(&msg_dir) {
            failed_count += 1;
            entries.push(json!({
                "uid": msg.uid,
                "kind": "email",
                "filename": eml_filename,
                "status": "failed",
                "error": "temp_dir_failed",
                "message": err.to_string(),
            }));
            continue;
        }
        let eml_path = msg_dir.join(&eml_filename);
        if let Err(err) = fs::write(&eml_path, &msg.raw_eml) {
            failed_count += 1;
            entries.push(json!({
                "uid": msg.uid,
                "kind": "email",
                "filename": eml_filename,
                "status": "failed",
                "error": "temp_write_failed",
                "message": err.to_string(),
            }));
            continue;
        }

        let eml_cmd = ids::random_id("mail_").unwrap_or_else(|_| format!("mail_{}", msg.uid));
        let eml_rep = submit_email(HtmlRequest {
            vault: vault.to_path_buf(),
            command_id: eml_cmd,
            source: eml_path,
            batch_id: Some(batch_id.clone()),
            auth: auth.clone(),
            hooks: Hooks::default(),
        });
        if eml_rep.code != EXIT_OK {
            failed_count += 1;
            entries.push(json!({
                "uid": msg.uid,
                "kind": "email",
                "filename": eml_filename,
                "subject": subject,
                "status": "failed",
                "error": eml_rep.body["reason"].as_str().unwrap_or("email_ingest_failed"),
                "detail": eml_rep.body,
            }));
            continue;
        }

        let eml_source_id = eml_rep.body["source_id"].as_str().map(str::to_string);
        let eml_reused = eml_rep.body["storage_reused"].as_bool().unwrap_or(false)
            || eml_rep.body["source_reused"].as_bool().unwrap_or(false)
            || eml_rep.body["outcome"].as_str() == Some("AlreadyPreserved");
        let explicit_default_label = plan
            .account
            .default_account_label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let default_mail_label = resolve_mail_default_label(&plan.account);
        if eml_reused {
            reused_count += 1;
        } else {
            synced_count += 1;
            if let Some(ref sid) = eml_source_id {
                let _ = seed_email_account_label(
                    vault,
                    auth,
                    sid,
                    default_mail_label.as_deref(),
                    explicit_default_label.is_some(),
                );
            }
        }
        entries.push(json!({
            "uid": msg.uid,
            "kind": "email",
            "filename": eml_filename,
            "subject": subject,
            "source_id": eml_source_id,
            "reused": eml_reused,
            "status": if eml_reused { "reused" } else { "synced" },
            "extraction": eml_rep.body["extraction"],
        }));
        to_record.push((msg.uid, message_id, eml_source_id.clone()));

        if plan.extract_pdf_attachments {
            if let Some(ref parsed_mail) = parsed {
                let pdfs = parsed_mail.pdf_attachments();
                if !pdfs.is_empty() {
                    let parent_ann = eml_source_id.as_deref().and_then(|sid| {
                        open_real_session(vault, auth).ok().and_then(|s| {
                            store::get_annotation_with_cipher(&s.conn, sid, &s.cipher)
                                .ok()
                                .flatten()
                        })
                    });
                    let parent_hints =
                        crate::real_extract::extract_real_email_bytes(&msg.raw_eml).hints;
                    let parent_vendor = parent_ann
                        .as_ref()
                        .and_then(|a| a.vendor.clone())
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| parent_hints.vendor.clone().filter(|s| !s.trim().is_empty()))
                        .or_else(|| sender_display_hint(parsed_mail.headers.from.as_deref()));
                    let parent_bill_date = parent_ann
                        .as_ref()
                        .and_then(|a| a.bill_date.clone())
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| {
                            parent_hints
                                .bill_date
                                .clone()
                                .filter(|s| !s.trim().is_empty())
                        })
                        .or_else(|| parse_rfc2822_date_iso(parsed_mail.headers.date.as_deref()));
                    let parent_account_label = parent_ann
                        .as_ref()
                        .and_then(|a| a.account_label.clone())
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| {
                            parent_hints
                                .account_label
                                .clone()
                                .filter(|s| !s.trim().is_empty())
                        })
                        .or_else(|| default_mail_label.clone());
                    let provenance_subject = subject.as_deref().unwrap_or(&eml_filename);

                    for (idx, (att_name, pdf_bytes)) in pdfs.into_iter().enumerate() {
                        if pdf_bytes.len() as u64 > crate::pdf_parse::MAX_PDF_BYTES
                            || !has_pdf_magic(&pdf_bytes)
                        {
                            skipped_count += 1;
                            entries.push(json!({
                                "uid": msg.uid,
                                "kind": "pdf_attachment",
                                "filename": att_name,
                                "parent_source_id": eml_source_id,
                                "status": "skipped",
                                "error": "invalid_or_oversized_pdf",
                            }));
                            continue;
                        }
                        let pdf_filename = sanitize_mail_filename(
                            &att_name,
                            &format!("mail-{}-att-{}", msg.uid, idx + 1),
                            ".pdf",
                        );
                        let att_dir = tmp_guard.0.join(format!("m_{}_p_{idx}", msg.uid));
                        if let Err(err) = fs::create_dir_all(&att_dir) {
                            failed_count += 1;
                            entries.push(json!({
                                "uid": msg.uid,
                                "kind": "pdf_attachment",
                                "filename": pdf_filename,
                                "parent_source_id": eml_source_id,
                                "status": "failed",
                                "error": "temp_dir_failed",
                                "message": err.to_string(),
                            }));
                            continue;
                        }
                        let pdf_path = att_dir.join(&pdf_filename);
                        if let Err(err) = fs::write(&pdf_path, &pdf_bytes) {
                            failed_count += 1;
                            entries.push(json!({
                                "uid": msg.uid,
                                "kind": "pdf_attachment",
                                "filename": pdf_filename,
                                "parent_source_id": eml_source_id,
                                "status": "failed",
                                "error": "temp_write_failed",
                                "message": err.to_string(),
                            }));
                            continue;
                        }
                        let pdf_cmd = ids::random_id("mpdf_")
                            .unwrap_or_else(|_| format!("mpdf_{}_{idx}", msg.uid));
                        let pdf_rep = submit_pdf(PdfRequest {
                            vault: vault.to_path_buf(),
                            command_id: pdf_cmd,
                            source: pdf_path,
                            batch_id: Some(batch_id.clone()),
                            auth: auth.clone(),
                            hooks: Hooks::default(),
                        });
                        if pdf_rep.code != EXIT_OK {
                            failed_count += 1;
                            entries.push(json!({
                                "uid": msg.uid,
                                "kind": "pdf_attachment",
                                "filename": pdf_filename,
                                "parent_source_id": eml_source_id,
                                "status": "failed",
                                "error": pdf_rep.body["reason"].as_str().unwrap_or("pdf_ingest_failed"),
                                "detail": pdf_rep.body,
                            }));
                            continue;
                        }
                        let pdf_source_id = pdf_rep.body["source_id"].as_str().map(str::to_string);
                        let pdf_reused = pdf_rep.body["storage_reused"].as_bool().unwrap_or(false)
                            || pdf_rep.body["source_reused"].as_bool().unwrap_or(false)
                            || pdf_rep.body["outcome"].as_str() == Some("AlreadyPreserved");
                        if pdf_reused {
                            reused_count += 1;
                        } else {
                            pdf_attachment_count += 1;
                            if let Some(ref psid) = pdf_source_id {
                                let _ = seed_pdf_attachment_metadata(
                                    vault,
                                    auth,
                                    psid,
                                    parent_vendor.as_deref(),
                                    parent_bill_date.as_deref(),
                                    parent_account_label.as_deref(),
                                    provenance_subject,
                                );
                            }
                        }
                        entries.push(json!({
                            "uid": msg.uid,
                            "kind": "pdf_attachment",
                            "filename": pdf_filename,
                            "parent_source_id": eml_source_id,
                            "source_id": pdf_source_id,
                            "reused": pdf_reused,
                            "status": if pdf_reused { "reused" } else { "synced" },
                            "extraction": pdf_rep.body["extraction"],
                        }));
                    }
                }
            }
        }
    }

    drop(tmp_guard);

    // Persist synced UID watermarks & account last-sync status atomically
    let session = open_real_session(vault, auth)?;
    let now = now_ms();
    let summary = format!(
        "入库 {synced_count} 封邮件、{pdf_attachment_count} 份 PDF 附件（重复 {reused_count}，跳过 {skipped_count}，失败 {failed_count}）"
    );
    let tx = session
        .conn
        .unchecked_transaction()
        .map_err(|err| db_fail(err, "mail_sync_record_begin"))?;
    for (uid, message_id, source_id) in &to_record {
        store::record_synced_uid_with_cipher(
            &tx,
            &plan.account.account_id,
            &plan.mailbox,
            uidvalidity,
            *uid,
            message_id.as_deref(),
            source_id.as_deref(),
            now,
            &session.cipher,
        )
        .map_err(|err| db_fail(err, "record_synced_uid"))?;
    }
    store::update_mail_account_sync_status_with_cipher(
        &tx,
        &plan.account.account_id,
        now,
        &summary,
        now,
        &session.cipher,
    )
    .map_err(|err| db_fail(err, "update_mail_sync_status"))?;
    tx.commit()
        .map_err(|err| db_fail(err, "mail_sync_record_commit"))?;
    let _ = store::checkpoint(&session.conn);

    Ok(MailSyncResult {
        account_id: plan.account.account_id.clone(),
        mailbox: plan.mailbox.clone(),
        uidvalidity,
        synced_count,
        pdf_attachment_count,
        reused_count,
        skipped_count,
        failed_count,
        entries,
    })
}

pub fn sync_mail_messages(params: MailSyncParams) -> Result<MailSyncResult, Fail> {
    let plan = prepare_mail_sync_plan(&params)?;
    if plan.uids.is_empty() {
        return Ok(MailSyncResult {
            account_id: plan.account.account_id,
            mailbox: plan.mailbox,
            uidvalidity: 0,
            synced_count: 0,
            pdf_attachment_count: 0,
            reused_count: 0,
            skipped_count: 0,
            failed_count: 0,
            entries: Vec::new(),
        });
    }
    let (uidvalidity, fetched) =
        crate::mail_imap::fetch_messages(&plan.connect_cfg, &plan.mailbox, &plan.uids)
            .map_err(map_mail_error)?;
    ingest_fetched_mail_messages(&params.vault, &params.auth, &plan, uidvalidity, fetched)
}

fn read_mail_secret_cli(
    file: Option<&Path>,
    from_stdin: bool,
) -> Result<Option<Zeroizing<String>>, Fail> {
    let raw = if let Some(path) = file {
        let text = Zeroizing::new(
            fs::read_to_string(path).map_err(|err| io_fail(err, "mail_secret_file"))?,
        );
        let first = text.lines().next().unwrap_or("");
        Some(Zeroizing::new(
            first.trim_end_matches(['\r', '\n']).to_string(),
        ))
    } else if from_stdin {
        let mut line = String::new();
        let stdin = io::stdin();
        let mut handle = stdin.lock();
        handle
            .read_line(&mut line)
            .map_err(|err| io_fail(err, "mail_secret_stdin"))?;
        Some(Zeroizing::new(
            line.trim_end_matches(['\r', '\n']).to_string(),
        ))
    } else if let Ok(path) = std::env::var("SUBVAULT_MAIL_SECRET_FILE") {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            None
        } else {
            let text = Zeroizing::new(
                fs::read_to_string(trimmed).map_err(|err| io_fail(err, "mail_secret_file"))?,
            );
            let first = text.lines().next().unwrap_or("");
            Some(Zeroizing::new(
                first.trim_end_matches(['\r', '\n']).to_string(),
            ))
        }
    } else if let Ok(val) = std::env::var("SUBVAULT_MAIL_SECRET") {
        let stripped = val.trim_end_matches(['\r', '\n']).to_string();
        if stripped.is_empty() {
            None
        } else {
            Some(Zeroizing::new(stripped))
        }
    } else {
        None
    };

    if let Some(secret) = raw {
        if secret.trim().is_empty() {
            return Err(Fail::new(EXIT_AUTH, "KeyRequired", "empty_mail_secret"));
        }
        Ok(Some(secret))
    } else {
        Ok(None)
    }
}

pub fn list_mail_accounts_cli(vault: &Path, auth: AuthInput) -> Report {
    match list_mail_accounts(vault, &auth) {
        Ok((accounts, protection)) => {
            let mut body = honesty("Listed");
            body.insert("slice".into(), json!("M4-real"));
            body.insert("count".into(), json!(accounts.len()));
            body.insert(
                "accounts".into(),
                Value::Array(accounts.iter().map(MailAccountPublic::to_json).collect()),
            );
            apply_format_honesty(&mut body, 6, protection);
            Report {
                code: EXIT_OK,
                body: Value::Object(body),
            }
        }
        Err(fail) => note_uncommitted(fail).into_report(),
    }
}

pub fn sync_mail_cli(req: SyncMailCliRequest) -> Report {
    match sync_mail_cli_inner(req) {
        Ok(report) => report,
        Err(fail) => note_uncommitted(fail).into_report(),
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_mail_cli_single_account(
    vault: &Path,
    auth: &AuthInput,
    account_id: &str,
    temp_secret: Option<Zeroizing<String>>,
    mailbox: Option<String>,
    days: Option<u32>,
    query: Option<String>,
    max_items: Option<usize>,
    dry_run: bool,
) -> Result<Value, Fail> {
    let preview = preview_mail_account(MailPreviewParams {
        vault: vault.to_path_buf(),
        auth: auth.clone(),
        account_id: account_id.to_string(),
        temp_secret: temp_secret.clone(),
        mailbox,
        days,
        search_query: query,
        max_items,
    })?;

    let mut new_uids = Vec::new();
    let mut already_synced_count = 0usize;
    for item in &preview.items {
        if item.already_synced {
            already_synced_count += 1;
        } else {
            new_uids.push(item.uid);
        }
    }

    if dry_run {
        return Ok(json!({
            "status": "dry_run",
            "account_id": preview.account_id,
            "mailbox": preview.mailbox,
            "uidvalidity": preview.uidvalidity,
            "total_matched": preview.total_matched,
            "new_count": new_uids.len(),
            "already_synced_count": already_synced_count,
            "items": preview.items.iter().map(MailPreviewEntry::to_json).collect::<Vec<_>>(),
        }));
    }

    if new_uids.is_empty() {
        return Ok(json!({
            "status": "synced",
            "account_id": preview.account_id,
            "mailbox": preview.mailbox,
            "uidvalidity": preview.uidvalidity,
            "synced_count": 0usize,
            "pdf_attachment_count": 0usize,
            "reused_count": 0usize,
            "skipped_count": already_synced_count,
            "failed_count": 0usize,
            "entries": [],
        }));
    }

    let synced = sync_mail_messages(MailSyncParams {
        vault: vault.to_path_buf(),
        auth: auth.clone(),
        account_id: account_id.to_string(),
        temp_secret,
        mailbox: Some(preview.mailbox),
        uids: new_uids,
        extract_pdf_attachments: None,
    })?;

    Ok(json!({
        "status": "synced",
        "account_id": synced.account_id,
        "mailbox": synced.mailbox,
        "uidvalidity": synced.uidvalidity,
        "synced_count": synced.synced_count,
        "pdf_attachment_count": synced.pdf_attachment_count,
        "reused_count": synced.reused_count,
        "skipped_count": synced.skipped_count + already_synced_count,
        "failed_count": synced.failed_count,
        "entries": synced.entries,
    }))
}

fn sync_mail_cli_inner(req: SyncMailCliRequest) -> Result<Report, Fail> {
    let temp_secret = read_mail_secret_cli(req.mail_secret_file.as_deref(), req.mail_secret_stdin)?;
    if req.all {
        let (all_accounts, protection) = list_mail_accounts(&req.vault, &req.auth)?;
        let enabled_accounts: Vec<MailAccountPublic> =
            all_accounts.into_iter().filter(|a| a.enabled).collect();
        let mut results: Vec<Value> = Vec::new();
        let mut total_synced = 0usize;
        let mut total_pdfs = 0usize;
        let mut total_reused = 0usize;
        let mut total_skipped = 0usize;
        let mut total_failed = 0usize;
        let mut total_matched = 0usize;
        let mut total_new = 0usize;
        let mut total_already_synced = 0usize;
        let mut skipped_accounts_count = 0usize;
        let mut failed_accounts_count = 0usize;

        for acc in &enabled_accounts {
            match sync_mail_cli_single_account(
                &req.vault,
                &req.auth,
                &acc.account_id,
                temp_secret.clone(),
                req.mailbox.clone(),
                req.days,
                req.query.clone(),
                req.max_items,
                req.dry_run,
            ) {
                Ok(mut entry) => {
                    if let Some(obj) = entry.as_object_mut() {
                        obj.insert("label".into(), json!(acc.label));
                    }
                    total_synced += entry["synced_count"].as_u64().unwrap_or(0) as usize;
                    total_pdfs += entry["pdf_attachment_count"].as_u64().unwrap_or(0) as usize;
                    total_reused += entry["reused_count"].as_u64().unwrap_or(0) as usize;
                    total_skipped += entry["skipped_count"].as_u64().unwrap_or(0) as usize;
                    total_failed += entry["failed_count"].as_u64().unwrap_or(0) as usize;
                    total_matched += entry["total_matched"].as_u64().unwrap_or(0) as usize;
                    total_new += entry["new_count"].as_u64().unwrap_or(0) as usize;
                    total_already_synced +=
                        entry["already_synced_count"].as_u64().unwrap_or(0) as usize;
                    results.push(entry);
                }
                Err(fail) => {
                    let rep = fail.into_report();
                    let reason = rep.body["reason"]
                        .as_str()
                        .unwrap_or("mail_sync_failed")
                        .to_string();
                    if reason == "mail_secret_required" || reason == "empty_mail_secret" {
                        skipped_accounts_count += 1;
                        results.push(json!({
                            "status": "skipped_secret_required",
                            "account_id": acc.account_id,
                            "label": acc.label,
                            "mailbox": req.mailbox.as_deref().unwrap_or(&acc.mailbox),
                            "error": reason,
                        }));
                    } else {
                        failed_accounts_count += 1;
                        results.push(json!({
                            "status": "failed",
                            "account_id": acc.account_id,
                            "label": acc.label,
                            "mailbox": req.mailbox.as_deref().unwrap_or(&acc.mailbox),
                            "error": reason,
                            "detail": rep.body,
                        }));
                    }
                }
            }
        }

        let mut body = honesty(if req.dry_run { "DryRun" } else { "Synced" });
        body.insert("slice".into(), json!("M4-real"));
        body.insert("all".into(), json!(true));
        body.insert("dry_run".into(), json!(req.dry_run));
        body.insert(
            "new_effect".into(),
            json!(!req.dry_run && (total_synced + total_pdfs > 0)),
        );
        body.insert("account_count".into(), json!(enabled_accounts.len()));
        body.insert(
            "skipped_accounts_count".into(),
            json!(skipped_accounts_count),
        );
        body.insert(
            "failed_accounts_count".into(),
            json!(failed_accounts_count),
        );
        if req.dry_run {
            body.insert("total_matched".into(), json!(total_matched));
            body.insert("new_count".into(), json!(total_new));
            body.insert("already_synced_count".into(), json!(total_already_synced));
        } else {
            body.insert("synced_count".into(), json!(total_synced));
            body.insert("pdf_attachment_count".into(), json!(total_pdfs));
            body.insert("reused_count".into(), json!(total_reused));
            body.insert("skipped_count".into(), json!(total_skipped));
            body.insert("failed_count".into(), json!(total_failed));
        }
        body.insert("accounts".into(), Value::Array(results));
        apply_format_honesty(&mut body, 6, protection);
        let code = if failed_accounts_count > 0 {
            EXIT_NOT_PRESERVED
        } else {
            EXIT_OK
        };
        return Ok(Report {
            code,
            body: Value::Object(body),
        });
    }

    let Some(account_id) = req.account_id else {
        return Err(Fail::new(EXIT_USAGE, "Usage", "sync_mail_required_flags"));
    };

    let entry = sync_mail_cli_single_account(
        &req.vault,
        &req.auth,
        &account_id,
        temp_secret,
        req.mailbox,
        req.days,
        req.query,
        req.max_items,
        req.dry_run,
    )?;
    let protection = open_real_session(&req.vault, &req.auth)?.protection;

    if req.dry_run {
        let mut body = honesty("DryRun");
        body.insert("slice".into(), json!("M4-real"));
        body.insert("dry_run".into(), json!(true));
        body.insert("new_effect".into(), json!(false));
        body.insert("account_id".into(), entry["account_id"].clone());
        body.insert("mailbox".into(), entry["mailbox"].clone());
        body.insert("uidvalidity".into(), entry["uidvalidity"].clone());
        body.insert("total_matched".into(), entry["total_matched"].clone());
        body.insert("new_count".into(), entry["new_count"].clone());
        body.insert(
            "already_synced_count".into(),
            entry["already_synced_count"].clone(),
        );
        body.insert("items".into(), entry["items"].clone());
        apply_format_honesty(&mut body, 6, protection);
        return Ok(Report {
            code: EXIT_OK,
            body: Value::Object(body),
        });
    }

    let synced_count = entry["synced_count"].as_u64().unwrap_or(0) as usize;
    let pdf_attachment_count = entry["pdf_attachment_count"].as_u64().unwrap_or(0) as usize;
    let mut body = honesty("Synced");
    body.insert("slice".into(), json!("M4-real"));
    body.insert("dry_run".into(), json!(false));
    body.insert(
        "new_effect".into(),
        json!(synced_count + pdf_attachment_count > 0),
    );
    body.insert("account_id".into(), entry["account_id"].clone());
    body.insert("mailbox".into(), entry["mailbox"].clone());
    body.insert("uidvalidity".into(), entry["uidvalidity"].clone());
    body.insert("synced_count".into(), entry["synced_count"].clone());
    body.insert(
        "pdf_attachment_count".into(),
        entry["pdf_attachment_count"].clone(),
    );
    body.insert("reused_count".into(), entry["reused_count"].clone());
    body.insert("skipped_count".into(), entry["skipped_count"].clone());
    body.insert("failed_count".into(), entry["failed_count"].clone());
    body.insert("entries".into(), entry["entries"].clone());
    apply_format_honesty(&mut body, 6, protection);
    Ok(Report {
        code: EXIT_OK,
        body: Value::Object(body),
    })
}

// --- Format 6 Vault Preferences (2A / 4A) & First-Class Subscriptions (1B) ---

pub struct SavePreferencesRequest {
    pub vault: PathBuf,
    pub auth: AuthInput,
    pub base_currency: Option<String>,
    pub fx_rates: Option<std::collections::BTreeMap<String, f64>>,
    pub fx_reference_date: Option<String>,
    pub insights_default_scope: Option<String>,
    pub reset_fx_rates: bool,
}

fn validate_iso_currency_code(raw: &str) -> Result<String, Fail> {
    let trimmed = raw.trim().to_ascii_uppercase();
    if trimmed.len() != 3 || !trimmed.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_currency"));
    }
    Ok(trimmed)
}

pub fn get_vault_preferences(
    vault: &Path,
    auth: &AuthInput,
) -> Result<store::VaultPreferences, Fail> {
    let session = open_real_session(vault, auth)?;
    store::get_preferences_with_cipher(&session.conn, &session.cipher)
        .map_err(|err| unseen_db(err, "get_preferences"))
}

pub fn get_ai_assist_config(
    vault: &Path,
    auth: &AuthInput,
) -> Result<crate::ai_assist::AiAssistConfig, Fail> {
    let session = open_real_session(vault, auth)?;
    store::get_ai_assist_config_with_cipher(&session.conn, &session.cipher)
        .map_err(|err| unseen_db(err, "get_ai_config"))
}

pub fn save_ai_assist_config(
    vault: &Path,
    auth: &AuthInput,
    mut cfg: crate::ai_assist::AiAssistConfig,
) -> Result<crate::ai_assist::AiAssistConfig, Fail> {
    let session = open_real_session(vault, auth)?;
    cfg.updated_at = now_ms();
    let tx = session
        .conn
        .unchecked_transaction()
        .map_err(|err| db_fail(err, "ai_config_begin"))?;
    store::upsert_ai_assist_config_with_cipher(&tx, &cfg, &session.cipher)
        .map_err(|err| db_fail(err, "upsert_ai_config"))?;
    tx.commit()
        .map_err(|err| db_fail(err, "ai_config_commit"))?;
    let _ = store::checkpoint(&session.conn);
    Ok(cfg)
}

pub fn save_vault_preferences(
    req: SavePreferencesRequest,
) -> Result<store::VaultPreferences, Fail> {
    let session = open_real_session(&req.vault, &req.auth)?;
    let mut prefs = store::get_preferences_with_cipher(&session.conn, &session.cipher)
        .map_err(|err| unseen_db(err, "get_preferences"))?;

    if req.reset_fx_rates {
        prefs.fx_rates = store::default_fx_rates_to_cny();
        prefs.fx_reference_date = "2026-11".to_string();
    }

    if let Some(ref cur_raw) = req.base_currency {
        let code = validate_iso_currency_code(cur_raw)?;
        prefs.base_currency = code;
    }

    if let Some(ref scope_raw) = req.insights_default_scope {
        let scope = scope_raw.trim();
        if !matches!(scope, "subscription" | "all" | "one_time" | "reimbursable") {
            return Err(Fail::new(EXIT_USAGE, "Usage", "bad_insights_scope"));
        }
        prefs.insights_default_scope = scope.to_string();
    }

    if let Some(ref incoming_rates) = req.fx_rates {
        for (k, &v) in incoming_rates {
            let code = validate_iso_currency_code(k)?;
            if !v.is_finite() || v <= 0.0 || v > 1_000_000.0 {
                return Err(Fail::new(EXIT_USAGE, "Usage", "bad_fx_rate"));
            }
            if code == "CNY" {
                prefs.fx_rates.insert(code, 1.0);
            } else {
                prefs.fx_rates.insert(code, v);
            }
        }
    }
    prefs.fx_rates.entry("CNY".to_string()).or_insert(1.0);

    if let Some(ref date_raw) = req.fx_reference_date {
        let trimmed = date_raw.trim();
        if trimmed.is_empty() || trimmed.len() > 32 || trimmed.chars().any(|c| c.is_control()) {
            return Err(Fail::new(EXIT_USAGE, "Usage", "bad_fx_reference_date"));
        }
        prefs.fx_reference_date = trimmed.to_string();
    }

    prefs.user_edited = true;
    prefs.updated_at = now_ms();
    let tx = session
        .conn
        .unchecked_transaction()
        .map_err(|err| db_fail(err, "save_prefs_begin"))?;
    store::upsert_preferences_with_cipher(&tx, &prefs, &session.cipher)
        .map_err(|err| db_fail(err, "upsert_preferences"))?;
    tx.commit()
        .map_err(|err| db_fail(err, "save_prefs_commit"))?;
    let _ = store::checkpoint(&session.conn);
    Ok(prefs)
}

#[derive(Clone, Debug)]
pub struct PhaseInput {
    pub phase_id: Option<String>,
    pub phase_kind: String,
    pub amount_text: String,
    pub currency: Option<String>,
    pub cycle_count: Option<u32>,
    pub starts_on: Option<String>,
    pub ends_on: Option<String>,
}

pub struct SaveSubscriptionRequest {
    pub vault: PathBuf,
    pub auth: AuthInput,
    pub subscription_id: Option<String>,
    pub vendor: String,
    pub plan_name: Option<String>,
    pub account_label: Option<String>,
    pub category: Option<String>,
    pub currency: String,
    pub cadence_unit: String,
    pub cadence_count: i64,
    pub auto_renew: bool,
    pub lifecycle_status: String,
    pub anchor_date: Option<String>,
    pub next_billing_date_override: Option<String>,
    pub cancel_effective_date: Option<String>,
    pub commitment_end_date: Option<String>,
    pub personal_share_ratio: f64,
    pub notes: Option<String>,
    pub phases: Option<Vec<PhaseInput>>,
    pub link_source_ids: Vec<String>,
    pub sync_linked_annotations: bool,
}

pub struct UpdateSubscriptionStatusRequest {
    pub vault: PathBuf,
    pub auth: AuthInput,
    pub subscription_id: String,
    pub lifecycle_status: String,
    pub cancel_effective_date: Option<Option<String>>,
    pub auto_renew: Option<bool>,
}

fn clean_opt_sub_date(raw: Option<String>) -> Result<Option<String>, Fail> {
    let Some(val) = raw else {
        return Ok(None);
    };
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if crate::subscriptions::parse_iso_ymd(trimmed).is_none() {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_date"));
    }
    Ok(Some(trimmed.to_string()))
}

fn clean_opt_sub_text(raw: Option<String>, max_len: usize) -> Result<Option<String>, Fail> {
    let Some(val) = raw else {
        return Ok(None);
    };
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > max_len || trimmed.chars().any(|c| c == '\0') {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_text_field"));
    }
    Ok(Some(trimmed.to_string()))
}

pub fn save_subscription(
    req: SaveSubscriptionRequest,
) -> Result<(store::SubscriptionRow, Vec<store::PricePhaseRow>), Fail> {
    let vendor_raw = req.vendor.trim();
    if vendor_raw.is_empty() || vendor_raw.len() > 200 || vendor_raw.chars().any(|c| c.is_control())
    {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_vendor"));
    }
    let vendor = vendor_raw.to_string();
    let plan_name = clean_opt_sub_text(req.plan_name, 200)?;
    let account_label = clean_opt_sub_text(req.account_label, 200)?;
    let category = clean_opt_sub_text(req.category, 100)?;
    let notes = clean_opt_sub_text(req.notes, 2000)?;
    let default_currency = validate_iso_currency_code(&req.currency)?;

    let cadence_unit = req.cadence_unit.trim().to_ascii_lowercase();
    if !crate::subscriptions::is_valid_cadence_unit(&cadence_unit) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_cadence_unit"));
    }
    if !(1..=120).contains(&req.cadence_count) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_cadence_count"));
    }
    let lifecycle_status = req.lifecycle_status.trim().to_ascii_lowercase();
    if !crate::subscriptions::is_valid_lifecycle_status(&lifecycle_status) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_lifecycle_status"));
    }
    if !req.personal_share_ratio.is_finite()
        || req.personal_share_ratio <= 0.0
        || req.personal_share_ratio > 1.0
    {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_personal_share_ratio"));
    }

    let anchor_date = clean_opt_sub_date(req.anchor_date)?;
    let next_billing_date_override = clean_opt_sub_date(req.next_billing_date_override)?;
    let cancel_effective_date = clean_opt_sub_date(req.cancel_effective_date)?;
    let commitment_end_date = clean_opt_sub_date(req.commitment_end_date)?;

    let session = open_real_session(&req.vault, &req.auth)?;
    let existing = match req
        .subscription_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(id) => {
            if !is_command_id(id) {
                return Err(Fail::new(EXIT_USAGE, "Usage", "bad_subscription_id"));
            }
            store::get_subscription_with_cipher(&session.conn, id, &session.cipher)
                .map_err(|err| unseen_db(err, "get_subscription"))?
        }
        None => None,
    };

    let sub_id = match req
        .subscription_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(id) => id.to_string(),
        None => ids::random_id("sub_").map_err(|err| io_fail(err, "random"))?,
    };

    let now = now_ms();
    let incoming_phases: Option<Vec<store::PricePhaseRow>> = match req.phases {
        Some(inputs) => {
            let mut out = Vec::with_capacity(inputs.len());
            for (idx, p) in inputs.into_iter().enumerate() {
                let kind = p.phase_kind.trim().to_ascii_lowercase();
                if !crate::subscriptions::is_valid_phase_kind(&kind) {
                    return Err(Fail::new(EXIT_USAGE, "Usage", "bad_phase_kind"));
                }
                let Some(cents) = crate::subscriptions::amount_to_cents(&p.amount_text) else {
                    return Err(Fail::new(EXIT_USAGE, "Usage", "bad_amount"));
                };
                if cents < 0 {
                    return Err(Fail::new(EXIT_USAGE, "Usage", "bad_amount"));
                }
                let p_cur = match p.currency.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    Some(c) => validate_iso_currency_code(c)?,
                    None => default_currency.clone(),
                };
                if let Some(d) = p.cycle_count {
                    if !(1..=600).contains(&d) {
                        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_duration_cycles"));
                    }
                }
                let p_start = clean_opt_sub_date(p.starts_on)?;
                let p_end = clean_opt_sub_date(p.ends_on)?;
                let pid = match p
                    .phase_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && is_command_id(s))
                {
                    Some(id) => id.to_string(),
                    None => ids::random_id("sph_").map_err(|err| io_fail(err, "random"))?,
                };
                out.push(store::PricePhaseRow {
                    phase_id: pid,
                    subscription_id: sub_id.clone(),
                    phase_order: idx as i64,
                    phase_kind: kind,
                    amount_text: crate::subscriptions::cents_to_text(cents),
                    currency: p_cur,
                    starts_on: p_start,
                    ends_on: p_end,
                    cycle_count: p.cycle_count,
                    created_at: now,
                });
            }
            Some(out)
        }
        None => None,
    };

    let sub_row = store::SubscriptionRow {
        subscription_id: sub_id.clone(),
        vendor: vendor.clone(),
        plan_name: plan_name.clone(),
        account_label: account_label.clone(),
        category: category.clone(),
        cadence_unit: cadence_unit.clone(),
        cadence_count: req.cadence_count,
        auto_renew: req.auto_renew,
        lifecycle_status,
        anchor_date: anchor_date
            .or_else(|| existing.as_ref().and_then(|(s, _)| s.anchor_date.clone())),
        next_billing_date_override,
        cancel_effective_date,
        commitment_end_date,
        personal_share_ratio: req.personal_share_ratio,
        notes,
        user_edited: true,
        created_at: existing.as_ref().map_or(now, |(s, _)| s.created_at),
        updated_at: now,
    };

    let tx = session
        .conn
        .unchecked_transaction()
        .map_err(|err| db_fail(err, "save_sub_begin"))?;
    store::upsert_subscription_with_phases_with_cipher(
        &tx,
        &sub_row,
        incoming_phases.as_deref(),
        &session.cipher,
    )
    .map_err(|err| db_fail(err, "upsert_subscription"))?;
    for sid in &req.link_source_ids {
        let trimmed = sid.trim();
        if !trimmed.is_empty() {
            store::set_source_subscription_link(&tx, trimmed, Some(&sub_id))
                .map_err(|err| db_fail(err, "link_source_subscription"))?;
        }
    }
    if req.sync_linked_annotations {
        let linked_cycle =
            crate::subscriptions::billing_cycle_from_cadence(&cadence_unit, req.cadence_count);
        let all_anns = store::list_annotations_with_cipher(&tx, &session.cipher)
            .map_err(|err| db_fail(err, "list_annotations_for_sub_sync"))?;
        for mut ann in all_anns {
            if ann.subscription_id.as_deref() == Some(sub_id.as_str()) {
                ann.vendor = Some(vendor.clone());
                ann.plan_name = plan_name.clone();
                ann.account_label = account_label.clone();
                ann.category = category.clone();
                ann.billing_cycle = linked_cycle.to_string();
                ann.asset_kind = "subscription".to_string();
                ann.user_edited = true;
                ann.updated_at = now;
                store::upsert_annotation_with_cipher(&tx, &ann, &session.cipher)
                    .map_err(|err| db_fail(err, "sync_linked_annotation"))?;
            }
        }
    }
    tx.commit()
        .map_err(|err| db_fail(err, "save_sub_commit"))?;
    let _ = store::checkpoint(&session.conn);
    let final_phases = incoming_phases
        .or_else(|| existing.map(|(_, ps)| ps))
        .unwrap_or_default();
    Ok((sub_row, final_phases))
}

pub fn update_subscription_status(
    req: UpdateSubscriptionStatusRequest,
) -> Result<(store::SubscriptionRow, Vec<store::PricePhaseRow>), Fail> {
    let sub_id = req.subscription_id.trim();
    if sub_id.is_empty() || !is_command_id(sub_id) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_subscription_id"));
    }
    let status = req.lifecycle_status.trim().to_ascii_lowercase();
    if !crate::subscriptions::is_valid_lifecycle_status(&status) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_lifecycle_status"));
    }
    let cancel_date_update = match req.cancel_effective_date {
        Some(inner) => Some(clean_opt_sub_date(inner)?),
        None => None,
    };

    let session = open_real_session(&req.vault, &req.auth)?;
    let Some((mut sub, phases)) =
        store::get_subscription_with_cipher(&session.conn, sub_id, &session.cipher)
            .map_err(|err| unseen_db(err, "get_subscription"))?
    else {
        return Err(
            Fail::new(EXIT_REJECTED, "Rejected", "subscription_not_found")
                .extra("new_effect", json!(false)),
        );
    };

    sub.lifecycle_status = status.clone();
    if let Some(opt_date) = cancel_date_update {
        sub.cancel_effective_date = opt_date;
    } else if status == "active" || status == "trial" {
        sub.cancel_effective_date = None;
    }
    if let Some(ar) = req.auto_renew {
        sub.auto_renew = ar;
    } else if status == "cancelled" || status == "cancel_at_period_end" {
        sub.auto_renew = false;
    } else if status == "active" {
        sub.auto_renew = true;
    }
    sub.user_edited = true;
    sub.updated_at = now_ms();

    let tx = session
        .conn
        .unchecked_transaction()
        .map_err(|err| db_fail(err, "sub_status_begin"))?;
    store::upsert_subscription_with_phases_with_cipher(&tx, &sub, None, &session.cipher)
        .map_err(|err| db_fail(err, "sub_status_upsert"))?;
    tx.commit()
        .map_err(|err| db_fail(err, "sub_status_commit"))?;
    let _ = store::checkpoint(&session.conn);
    Ok((sub, phases))
}

/// Lazily backfills and links recurring Format 6 bill sources into first-class
/// `subscriptions` rows, while strictly preserving `user_edited == true` records.
pub fn sync_auto_subscriptions(vault: &Path, auth: &AuthInput) -> Result<usize, Fail> {
    let session = open_real_session(vault, auth)?;
    let sources = store::list_sources_with_cipher(&session.conn, &session.cipher)
        .map_err(|err| unseen_db(err, "sync_sub_sources"))?;
    let annotations = store::list_annotations_with_cipher(&session.conn, &session.cipher)
        .map_err(|err| unseen_db(err, "sync_sub_annotations"))?;
    let existing_subs = store::list_subscriptions_with_cipher(&session.conn, &session.cipher)
        .map_err(|err| unseen_db(err, "sync_sub_list"))?;
    let (_, facts_body) = decide::read_facts(
        &session.conn,
        6,
        None,
        None,
        &session.cipher,
        session.protection,
    )?;
    let facts = facts_body["facts"].as_array().cloned().unwrap_or_default();

    let media_by_src: std::collections::BTreeMap<&str, &str> = sources
        .iter()
        .map(|s| (s.source_id.as_str(), s.media_type.as_str()))
        .collect();
    let mut amount_by_src: std::collections::BTreeMap<String, (String, String, i64)> =
        std::collections::BTreeMap::new();
    let mut period_by_src: std::collections::BTreeMap<String, (Option<String>, Option<String>)> =
        std::collections::BTreeMap::new();
    let mut promo_by_src: std::collections::BTreeMap<
        String,
        crate::real_extract::ExtractedPromoSchedule,
    > = std::collections::BTreeMap::new();
    if store::table_exists(&session.conn, "extraction_runs").unwrap_or(false)
        && store::table_exists(&session.conn, "extraction_attempts").unwrap_or(false)
    {
        if let Ok(mut stmt) = session.conn.prepare(
            "SELECT r.source_id, a.attempt_id, a.detail_json \
             FROM extraction_runs r \
             LEFT JOIN extraction_attempts a ON a.run_id = r.run_id \
               AND a.attempt_no = (SELECT MAX(a2.attempt_no) FROM extraction_attempts a2 WHERE a2.run_id = r.run_id) \
             WHERE r.extractor != 'subvault-manual' \
             ORDER BY r.rowid DESC",
        ) {
            if let Ok(rows) = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            }) {
                let mut seen_src: std::collections::BTreeSet<String> =
                    std::collections::BTreeSet::new();
                for row in rows.flatten() {
                    let (sid, att_id, enc_detail) = row;
                    if !seen_src.insert(sid.clone()) {
                        continue;
                    }
                    if let (Some(aid), Some(enc)) = (att_id, enc_detail) {
                        if let Ok(plain) = session.cipher.decrypt_field(
                            "extraction_attempts",
                            &aid,
                            "detail_json",
                            &enc,
                        ) {
                            if let Ok(val) = serde_json::from_str::<Value>(&plain) {
                                if let Some(ps) = val.get("promo_schedule") {
                                    if let Some(sched) =
                                        crate::real_extract::ExtractedPromoSchedule::from_json(ps)
                                    {
                                        promo_by_src.insert(sid, sched);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    for f in &facts {
        let Some(sid) = f["source_id"].as_str() else {
            continue;
        };
        if f["fact_type"] == "stated_amount_paid" {
            if let Some(amt) = f["value"]["amount_text"].as_str() {
                if let Some(cents) = crate::subscriptions::amount_to_cents(amt) {
                    let cur = f["value"]["currency"]
                        .as_str()
                        .unwrap_or("USD")
                        .trim()
                        .to_ascii_uppercase();
                    amount_by_src.insert(sid.to_string(), (cur, amt.to_string(), cents));
                }
            }
        } else if f["fact_type"] == "stated_service_period" {
            let ps = f["value"]["period_start"].as_str().map(str::to_string);
            let pe = f["value"]["period_end"].as_str().map(str::to_string);
            period_by_src.insert(sid.to_string(), (ps, pe));
        }
    }

    let is_statement = |sid: &str| {
        media_by_src.get(sid).is_some_and(|mt| {
            mt.contains("csv") || mt.contains("spreadsheetml") || mt.contains("ms-excel")
        })
    };
    let effective_date = |ann: &store::SourceAnnotation| -> String {
        ann.bill_date
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                period_by_src
                    .get(&ann.source_id)
                    .and_then(|(ps, _)| ps.as_deref())
                    .filter(|s| !s.trim().is_empty())
            })
            .or_else(|| {
                period_by_src
                    .get(&ann.source_id)
                    .and_then(|(_, pe)| pe.as_deref())
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or("")
            .to_string()
    };

    type SubGroupKey = (String, String, String, String, String);
    let source_group_key = |ann: &store::SourceAnnotation| -> Option<SubGroupKey> {
        if is_statement(&ann.source_id) {
            return None;
        }
        let (cur, _, _) = amount_by_src.get(&ann.source_id)?;
        if !crate::subscriptions::is_billing_cycle_recurring(&ann.billing_cycle) {
            return None;
        }
        if ann.asset_kind != "subscription" && ann.asset_kind != "general" {
            return None;
        }
        let vendor = ann.vendor.as_deref()?.trim();
        if vendor.is_empty() {
            return None;
        }
        Some((
            cur.clone(),
            vendor.to_lowercase(),
            ann.plan_name
                .as_deref()
                .map(|s| s.trim().to_lowercase())
                .unwrap_or_default(),
            ann.account_label
                .as_deref()
                .map(|s| s.trim().to_lowercase())
                .unwrap_or_default(),
            ann.billing_cycle.clone(),
        ))
    };

    let mut sub_by_id: std::collections::BTreeMap<
        String,
        (store::SubscriptionRow, Vec<store::PricePhaseRow>),
    > = existing_subs
        .into_iter()
        .map(|(s, ps)| (s.subscription_id.clone(), (s, ps)))
        .collect();

    let mut linked_by_sub: std::collections::BTreeMap<String, Vec<&store::SourceAnnotation>> =
        std::collections::BTreeMap::new();
    for ann in &annotations {
        if let Some(ref sid) = ann.subscription_id {
            if sub_by_id.contains_key(sid) {
                linked_by_sub.entry(sid.clone()).or_default().push(ann);
            }
        }
    }

    let sub_currency = |sub_id: &str, phases: &[store::PricePhaseRow]| -> String {
        phases
            .first()
            .map(|p| p.currency.to_ascii_uppercase())
            .or_else(|| {
                linked_by_sub.get(sub_id).and_then(|list| {
                    list.iter()
                        .find_map(|a| amount_by_src.get(&a.source_id).map(|(c, _, _)| c.clone()))
                })
            })
            .unwrap_or_else(|| "CNY".to_string())
    };
    let sub_group_key =
        |sub: &store::SubscriptionRow, phases: &[store::PricePhaseRow]| -> SubGroupKey {
            (
                sub_currency(&sub.subscription_id, phases),
                sub.vendor.trim().to_lowercase(),
                sub.plan_name
                    .as_deref()
                    .map(|s| s.trim().to_lowercase())
                    .unwrap_or_default(),
                sub.account_label
                    .as_deref()
                    .map(|s| s.trim().to_lowercase())
                    .unwrap_or_default(),
                crate::subscriptions::billing_cycle_from_cadence(
                    &sub.cadence_unit,
                    sub.cadence_count,
                )
                .to_string(),
            )
        };

    let mut to_unlink: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut to_delete_subs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut to_upsert_subs: std::collections::BTreeMap<
        String,
        (store::SubscriptionRow, Vec<store::PricePhaseRow>),
    > = std::collections::BTreeMap::new();
    let mut to_link: Vec<(String, String)> = Vec::new();
    let now = now_ms();

    let phases_semantically_equal =
        |existing: &[store::PricePhaseRow], desired: &[store::PricePhaseRow]| -> bool {
            existing.len() == desired.len()
                && existing.iter().zip(desired.iter()).all(|(a, b)| {
                    a.phase_order == b.phase_order
                        && a.phase_kind == b.phase_kind
                        && a.amount_text == b.amount_text
                        && a.currency == b.currency
                        && a.starts_on == b.starts_on
                        && a.ends_on == b.ends_on
                        && a.cycle_count == b.cycle_count
                })
        };

    let build_desired_phases = |sub_id: &str,
                                group_sorted_asc: &[&store::SourceAnnotation],
                                latest_cur: &str,
                                latest_amt_text: &str,
                                existing_phases: &[store::PricePhaseRow]|
     -> Vec<store::PricePhaseRow> {
        let mut sorted_existing = existing_phases.to_vec();
        sorted_existing.sort_by_key(|p| p.phase_order);
        let reuse_or_new_id = |idx: usize| -> String {
            sorted_existing
                .get(idx)
                .map(|p| p.phase_id.clone())
                .unwrap_or_else(|| {
                    ids::random_id("sph_").unwrap_or_else(|_| format!("sph_{sub_id}_{idx}"))
                })
        };

        let matched_promo = group_sorted_asc.iter().rev().find_map(|ann| {
            let promo = promo_by_src.get(&ann.source_id)?;
            if promo.intro_currency != latest_cur || promo.regular_currency != latest_cur {
                return None;
            }
            // Verify this source's current adopted amount still matches the extracted intro price
            // (so a manual human correction on the source amount never pairs with stale promo text).
            let (src_cur, _, src_cents) = amount_by_src.get(&ann.source_id)?;
            let src_amt_text = crate::subscriptions::cents_to_text(*src_cents);
            if src_cur != &promo.intro_currency || src_amt_text != promo.intro_amount_text {
                return None;
            }
            if latest_amt_text != promo.intro_amount_text
                && latest_amt_text != promo.regular_amount_text
            {
                return None;
            }
            Some((*ann, promo))
        });

        if let Some((promo_ann, promo)) = matched_promo {
            let promo_start = effective_date(promo_ann);
            let starts_on = if promo_start.is_empty() {
                None
            } else {
                Some(promo_start)
            };
            vec![
                store::PricePhaseRow {
                    phase_id: reuse_or_new_id(0),
                    subscription_id: sub_id.to_string(),
                    phase_order: 0,
                    phase_kind: promo.intro_kind.clone(),
                    amount_text: promo.intro_amount_text.clone(),
                    currency: promo.intro_currency.clone(),
                    starts_on,
                    ends_on: promo.step_up_date.clone(),
                    cycle_count: promo.intro_cycles,
                    created_at: now,
                },
                store::PricePhaseRow {
                    phase_id: reuse_or_new_id(1),
                    subscription_id: sub_id.to_string(),
                    phase_order: 1,
                    phase_kind: "regular".into(),
                    amount_text: promo.regular_amount_text.clone(),
                    currency: promo.regular_currency.clone(),
                    starts_on: promo.step_up_date.clone(),
                    ends_on: None,
                    cycle_count: None,
                    created_at: now,
                },
            ]
        } else {
            vec![store::PricePhaseRow {
                phase_id: reuse_or_new_id(0),
                subscription_id: sub_id.to_string(),
                phase_order: 0,
                phase_kind: "regular".into(),
                amount_text: latest_amt_text.to_string(),
                currency: latest_cur.to_string(),
                starts_on: None,
                ends_on: None,
                cycle_count: None,
                created_at: now,
            }]
        }
    };

    // Pass 1: Keep non-user-edited auto-subscriptions aligned with source edits/deletions
    let existing_ids: Vec<String> = sub_by_id.keys().cloned().collect();
    for sub_id in existing_ids {
        let Some((sub, phases)) = sub_by_id.get(&sub_id).cloned() else {
            continue;
        };
        if sub.user_edited {
            continue;
        }
        let expected_key = sub_group_key(&sub, &phases);
        let linked = linked_by_sub.get(&sub_id).cloned().unwrap_or_default();
        let mut surviving: Vec<&store::SourceAnnotation> = Vec::new();
        for ann in linked {
            if source_group_key(ann).as_ref() == Some(&expected_key) {
                surviving.push(ann);
            } else {
                to_unlink.insert(ann.source_id.clone());
            }
        }
        if surviving.is_empty() {
            to_delete_subs.insert(sub_id.clone());
            sub_by_id.remove(&sub_id);
        } else {
            surviving.sort_by(|a, b| {
                effective_date(a)
                    .cmp(&effective_date(b))
                    .then(a.source_id.cmp(&b.source_id))
            });
            let latest = surviving
                .iter()
                .rev()
                .find(|a| !a.is_addon_or_prorated)
                .copied()
                .unwrap_or_else(|| surviving[surviving.len() - 1]);
            if let Some((latest_cur, _, latest_cents)) = amount_by_src.get(&latest.source_id) {
                let latest_amt_text = crate::subscriptions::cents_to_text(*latest_cents);
                let latest_date = effective_date(latest);
                let latest_anchor = if latest_date.is_empty() {
                    None
                } else {
                    Some(latest_date)
                };
                let desired_phases = build_desired_phases(
                    &sub_id,
                    &surviving,
                    latest_cur,
                    &latest_amt_text,
                    &phases,
                );
                if sub.anchor_date != latest_anchor
                    || !phases_semantically_equal(&phases, &desired_phases)
                {
                    let mut updated_sub = sub.clone();
                    updated_sub.anchor_date = latest_anchor;
                    updated_sub.updated_at = now;
                    sub_by_id.insert(sub_id.clone(), (updated_sub.clone(), desired_phases.clone()));
                    to_upsert_subs.insert(sub_id.clone(), (updated_sub, desired_phases));
                }
            }
        }
    }

    // Build lookup of surviving subscriptions by normalized key (prefer non-cancelled)
    let mut sub_id_by_key: std::collections::BTreeMap<SubGroupKey, String> =
        std::collections::BTreeMap::new();
    for (sub_id, (sub, phases)) in &sub_by_id {
        let key = sub_group_key(sub, phases);
        let replace = match sub_id_by_key.get(&key) {
            None => true,
            Some(prev_id) => {
                let prev_cancelled = sub_by_id
                    .get(prev_id)
                    .is_some_and(|(s, _)| s.lifecycle_status == "cancelled");
                prev_cancelled && sub.lifecycle_status != "cancelled"
            }
        };
        if replace {
            sub_id_by_key.insert(key, sub_id.clone());
        }
    }

    // Pass 2: Group unlinked (or freshly unlinked) eligible sources and link/create
    let mut groups: std::collections::BTreeMap<SubGroupKey, Vec<&store::SourceAnnotation>> =
        std::collections::BTreeMap::new();
    for ann in &annotations {
        let needs_link = ann
            .subscription_id
            .as_deref()
            .is_none_or(|sid| !sub_by_id.contains_key(sid))
            || to_unlink.contains(&ann.source_id);
        if !needs_link {
            continue;
        }
        if let Some(key) = source_group_key(ann) {
            groups.entry(key).or_default().push(ann);
        }
    }

    for (key, mut group_anns) in groups {
        group_anns.sort_by(|a, b| {
            effective_date(a)
                .cmp(&effective_date(b))
                .then(a.source_id.cmp(&b.source_id))
        });
        let latest = group_anns
            .iter()
            .rev()
            .find(|a| !a.is_addon_or_prorated)
            .copied()
            .unwrap_or_else(|| group_anns[group_anns.len() - 1]);
        let Some((cur, _, latest_cents)) = amount_by_src.get(&latest.source_id) else {
            continue;
        };
        let latest_date = effective_date(latest);
        let latest_anchor = if latest_date.is_empty() {
            None
        } else {
            Some(latest_date)
        };

        if let Some(existing_id) = sub_id_by_key.get(&key).cloned() {
            for ann in &group_anns {
                to_unlink.remove(&ann.source_id);
                to_link.push((ann.source_id.clone(), existing_id.clone()));
            }
            if let Some((sub, phases)) = sub_by_id.get(&existing_id).cloned() {
                if !sub.user_edited {
                    let mut combined_anns: Vec<&store::SourceAnnotation> = linked_by_sub
                        .get(&existing_id)
                        .into_iter()
                        .flat_map(|v| v.iter().copied())
                        .filter(|a| !to_unlink.contains(&a.source_id))
                        .collect();
                    for ann in &group_anns {
                        if !combined_anns.iter().any(|a| a.source_id == ann.source_id) {
                            combined_anns.push(ann);
                        }
                    }
                    combined_anns.sort_by(|a, b| {
                        effective_date(a)
                            .cmp(&effective_date(b))
                            .then(a.source_id.cmp(&b.source_id))
                    });
                    let combined_latest = combined_anns
                        .iter()
                        .rev()
                        .find(|a| !a.is_addon_or_prorated)
                        .copied()
                        .unwrap_or(latest);
                    if let Some((comb_cur, _, comb_cents)) =
                        amount_by_src.get(&combined_latest.source_id)
                    {
                        let comb_amt = crate::subscriptions::cents_to_text(*comb_cents);
                        let comb_date = effective_date(combined_latest);
                        let comb_anchor = if comb_date.is_empty() {
                            None
                        } else {
                            Some(comb_date)
                        };
                        let desired_phases = build_desired_phases(
                            &existing_id,
                            &combined_anns,
                            comb_cur,
                            &comb_amt,
                            &phases,
                        );
                        let next_anchor = comb_anchor.or(sub.anchor_date.clone());
                        if sub.anchor_date != next_anchor
                            || !phases_semantically_equal(&phases, &desired_phases)
                        {
                            let mut updated_sub = sub.clone();
                            updated_sub.anchor_date = next_anchor;
                            updated_sub.updated_at = now;
                            sub_by_id.insert(
                                existing_id.clone(),
                                (updated_sub.clone(), desired_phases.clone()),
                            );
                            to_upsert_subs
                                .insert(existing_id.clone(), (updated_sub, desired_phases));
                        }
                    }
                }
            }
        } else {
            if !crate::subscriptions::is_billing_cycle_recurring(&latest.billing_cycle) {
                continue;
            }
            let (cadence_unit, cadence_count) =
                crate::subscriptions::cadence_from_billing_cycle(&latest.billing_cycle);
            let new_sub_id = ids::random_id("sub_").map_err(|err| io_fail(err, "random"))?;
            let sub_row = store::SubscriptionRow {
                subscription_id: new_sub_id.clone(),
                vendor: latest
                    .vendor
                    .as_deref()
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                plan_name: latest
                    .plan_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                account_label: latest
                    .account_label
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                category: latest
                    .category
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                cadence_unit: cadence_unit.to_string(),
                cadence_count,
                auto_renew: true,
                lifecycle_status: "active".to_string(),
                anchor_date: latest_anchor,
                next_billing_date_override: None,
                cancel_effective_date: None,
                commitment_end_date: None,
                personal_share_ratio: 1.0,
                notes: None,
                user_edited: false,
                created_at: now,
                updated_at: now,
            };
            let latest_amt_text = crate::subscriptions::cents_to_text(*latest_cents);
            let desired_phases = build_desired_phases(
                &new_sub_id,
                &group_anns,
                cur,
                &latest_amt_text,
                &[],
            );
            to_upsert_subs.insert(new_sub_id.clone(), (sub_row, desired_phases));
            for ann in &group_anns {
                to_unlink.remove(&ann.source_id);
                to_link.push((ann.source_id.clone(), new_sub_id.clone()));
            }
        }
    }

    let change_count =
        to_unlink.len() + to_delete_subs.len() + to_upsert_subs.len() + to_link.len();
    if change_count == 0 {
        return Ok(0);
    }

    let tx = session
        .conn
        .unchecked_transaction()
        .map_err(|err| db_fail(err, "sync_sub_begin"))?;
    for (sub_row, phase_rows) in to_upsert_subs.values() {
        store::upsert_subscription_with_phases_with_cipher(
            &tx,
            sub_row,
            Some(phase_rows.as_slice()),
            &session.cipher,
        )
        .map_err(|err| db_fail(err, "sync_sub_upsert"))?;
    }
    for sid in &to_unlink {
        store::set_source_subscription_link(&tx, sid, None)
            .map_err(|err| db_fail(err, "sync_sub_unlink"))?;
    }
    for (sid, sub_id) in &to_link {
        store::set_source_subscription_link(&tx, sid, Some(sub_id))
            .map_err(|err| db_fail(err, "sync_sub_link"))?;
    }
    for sub_id in &to_delete_subs {
        store::delete_subscription(&tx, sub_id).map_err(|err| db_fail(err, "sync_sub_delete"))?;
    }
    tx.commit()
        .map_err(|err| db_fail(err, "sync_sub_commit"))?;
    let _ = store::checkpoint(&session.conn);
    Ok(change_count)
}

#[cfg(test)]
mod rename_receipts {
    use super::*;

    fn os(code: i32) -> io::Error {
        io::Error::from_raw_os_error(code)
    }

    fn init_report(err: io::Error) -> Report {
        note_uncommitted(init_rename_failure(err)).into_report()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rename_errno_receipts_stay_in_their_existing_classes() {
        let exists = init_report(os(libc::EEXIST));
        assert_eq!(exists.code, EXIT_REJECTED);
        let exists = exists.body;
        assert_eq!(exists["outcome"], "Rejected");
        assert_eq!(exists["reason"], "vault_path_exists");
        assert_eq!(exists["created_new_vault"], false);
        assert_eq!(exists["during"], "init_rename");
        assert_eq!(exists["injected"], false);
        assert!(exists.get("preservation").is_none(), "{exists}");

        let unavailable = init_report(os(libc::ENOSYS));
        assert_eq!(unavailable.code, EXIT_UNSUPPORTED_FS);
        let unavailable = unavailable.body;
        assert_eq!(unavailable["outcome"], "Unsupported");
        assert_eq!(unavailable["reason"], "rename_noreplace_unavailable");
        assert_ne!(unavailable["outcome"], "NotPreserved");
        assert!(unavailable["os_error"]
            .as_str()
            .unwrap()
            .contains("os error 38"));

        let invalid = init_report(os(libc::EINVAL));
        assert_eq!(invalid.code, EXIT_NOT_PRESERVED);
        let invalid = invalid.body;
        assert_eq!(invalid["outcome"], "NotPreserved");
        assert_eq!(invalid["reason"], "io_error");
        assert_eq!(invalid["preservation"], "not_preserved");
        assert!(invalid["os_error"]
            .as_str()
            .unwrap()
            .contains("os error 22"));
        assert_ne!(invalid["reason"], "rename_noreplace_unavailable");

        let cross = init_report(os(libc::EXDEV));
        assert_eq!(cross.code, EXIT_NOT_PRESERVED);
        let cross = cross.body;
        assert_eq!(cross["outcome"], "NotPreserved");
        assert_eq!(cross["reason"], "io_error");
        assert!(cross["os_error"].as_str().unwrap().contains("os error 18"));
        assert_ne!(cross["outcome"], "Unsupported");
        assert_ne!(cross["reason"], "rename_noreplace_unavailable");

        let access = init_report(os(libc::EACCES)).body;
        let perm = init_report(os(libc::EPERM)).body;
        let busy = init_report(os(libc::EBUSY)).body;
        let full = init_report(os(libc::ENOSPC)).body;
        assert_eq!(access["reason"], "io_error");
        assert_eq!(perm["reason"], "io_error");
        assert_eq!(busy["reason"], "io_error");
        assert_eq!(full["reason"], "enospc");
        assert_ne!(access["reason"], "writer_busy");
        assert_ne!(busy["reason"], "writer_busy");
        assert_ne!(full["reason"], "writer_busy");
        assert!(access["os_error"].as_str().unwrap().contains("os error 13"));
        assert!(perm["os_error"].as_str().unwrap().contains("os error 1"));
        assert!(busy["os_error"].as_str().unwrap().contains("os error 16"));
        assert!(full["os_error"].as_str().unwrap().contains("os error 28"));
        assert_ne!(access["os_error"], busy["os_error"]);
        assert_ne!(busy["os_error"], full["os_error"]);
        assert_ne!(access["os_error"], perm["os_error"]);

        let export_exists = export::export_publish_failure(os(libc::EEXIST)).into_report();
        assert_eq!(export_exists.code, EXIT_REJECTED);
        assert_eq!(export_exists.body["reason"], "output_exists");
        assert_eq!(export_exists.body["output_written"], false);
        assert_eq!(export_exists.body["during"], "export_publish");
        assert_eq!(export_exists.body["injected"], false);

        let export_unavailable = export::export_publish_failure(os(libc::ENOSYS)).into_report();
        assert_eq!(export_unavailable.code, EXIT_UNSUPPORTED_FS);
        assert_eq!(
            export_unavailable.body["reason"],
            "rename_noreplace_unavailable"
        );
        assert_eq!(export_unavailable.body["output_written"], false);

        let export_invalid = export::export_publish_failure(os(libc::EINVAL)).into_report();
        assert_eq!(export_invalid.code, EXIT_INTEGRITY);
        assert_eq!(export_invalid.body["outcome"], "Incomplete");
        assert_eq!(export_invalid.body["reason"], "io_error");
        assert!(export_invalid.body["os_error"]
            .as_str()
            .unwrap()
            .contains("os error 22"));
        assert_ne!(export_invalid.body["outcome"], "Unsupported");

        let export_cross = export::export_publish_failure(os(libc::EXDEV)).into_report();
        assert_eq!(export_cross.code, EXIT_INTEGRITY);
        assert_eq!(export_cross.body["reason"], "io_error");
        assert!(export_cross.body["os_error"]
            .as_str()
            .unwrap()
            .contains("os error 18"));
        assert_ne!(export_cross.body["reason"], "rename_noreplace_unavailable");

        let export_access = export::export_publish_failure(os(libc::EACCES)).into_report();
        let export_busy = export::export_publish_failure(os(libc::EBUSY)).into_report();
        let export_full = export::export_publish_failure(os(libc::ENOSPC)).into_report();
        assert_eq!(export_access.code, EXIT_INTEGRITY);
        assert_eq!(export_busy.code, EXIT_INTEGRITY);
        assert_eq!(export_full.code, EXIT_INTEGRITY);
        assert_eq!(export_access.body["reason"], "io_error");
        assert_eq!(export_busy.body["reason"], "io_error");
        assert_eq!(export_full.body["reason"], "enospc");
        assert_ne!(export_access.body["reason"], "writer_busy");
        assert_ne!(export_busy.body["reason"], "writer_busy");
        assert_ne!(export_access.code, EXIT_LOCKED);
        assert_ne!(export_busy.code, EXIT_LOCKED);
        assert_ne!(export_full.code, EXIT_LOCKED);
        assert_ne!(export_access.body["os_error"], export_busy.body["os_error"]);
        assert_ne!(export_busy.body["os_error"], export_full.body["os_error"]);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn rename_win32_receipts_stay_in_their_classes() {
        let exists = init_report(os(183)); // ERROR_ALREADY_EXISTS
        assert_eq!(exists.code, EXIT_REJECTED);
        assert_eq!(exists.body["outcome"], "Rejected");
        assert_eq!(exists.body["reason"], "vault_path_exists");
        assert_eq!(exists.body["created_new_vault"], false);

        let unavailable = init_report(os(50)); // ERROR_NOT_SUPPORTED
        assert_eq!(unavailable.code, EXIT_UNSUPPORTED_FS);
        assert_eq!(unavailable.body["reason"], "rename_noreplace_unavailable");

        let cross = init_report(os(17)); // ERROR_NOT_SAME_DEVICE
        assert_eq!(cross.code, EXIT_NOT_PRESERVED);
        assert_eq!(cross.body["reason"], "io_error");

        let full = init_report(os(112)); // ERROR_DISK_FULL
        assert_eq!(full.code, EXIT_NOT_PRESERVED);
        assert_eq!(full.body["reason"], "enospc");

        let export_exists = export::export_publish_failure(os(80)).into_report(); // ERROR_FILE_EXISTS
        assert_eq!(export_exists.code, EXIT_REJECTED);
        assert_eq!(export_exists.body["reason"], "output_exists");

        let export_full = export::export_publish_failure(os(112)).into_report();
        assert_eq!(export_full.code, EXIT_INTEGRITY);
        assert_eq!(export_full.body["reason"], "enospc");
    }
}

#[cfg(test)]
mod published_sync_static {
    use super::*;

    /// Constructed `io::Error` values. `sync_all` is not called. This is not
    /// an observed fsync failure, and it is not EACCES from `File::open`.
    #[test]
    fn constructed_sync_error_stays_published_with_the_actual_reason() {
        let cases = [
            (crate::platform::test_enospc_error(), "enospc"),
            (io::Error::other("simulated sync io error"), "io_error"),
        ];
        for (err, reason) in cases {
            let fail = io_fail(err, "publish_dir_fsync");
            let report = report_published_init(
                fail,
                "vlt_static",
                1,
                None,
                0,
                Path::new("/requested/vault"),
                false,
            );
            assert_eq!(report.code, EXIT_INTEGRITY);
            let body = report.body.as_object().unwrap();
            assert_eq!(body["outcome"], "Initialized");
            assert_eq!(body["reason"], reason);
            assert_ne!(body["reason"], "directory_durability_unknown");
            assert_eq!(body["during"], "publish_dir_fsync");
            assert_eq!(body["injected"], false);
            assert_eq!(body["published"], true);
            assert_eq!(body["created_new_vault"], true);
            assert_eq!(body["new_effect"], true);
            assert_eq!(body["directory_durable"], false);
            assert_eq!(body["parent_fsync_returned_ok"], false);
            assert_eq!(body["output"], "/requested/vault");
            assert!(body.get("preservation").is_none(), "{body:?}");
            assert!(body.get("staging_cleanup").is_none(), "{body:?}");
            assert!(body.get("staging_path").is_none(), "{body:?}");
        }
    }

    #[test]
    fn witness_after_sync_ok_does_not_rewrite_that_ok_as_a_sync_failure() {
        let fail = directory_witness("publish_dir_fsync", InjectAction::IoError);
        let report = report_published_init(
            fail,
            "vlt_static",
            3,
            None,
            0,
            Path::new("/requested/vault"),
            true,
        );
        assert_eq!(report.code, EXIT_INTEGRITY);
        let body = report.body.as_object().unwrap();
        assert_eq!(body["reason"], "injected_io_error");
        assert_ne!(body["reason"], "directory_durability_unknown");
        assert_eq!(body["during"], "publish_dir_fsync");
        assert_eq!(body["injected"], true);
        assert_eq!(body["parent_fsync_returned_ok"], true);
        assert_eq!(body["directory_durable"], false);
        assert_eq!(body["published"], true);
        assert_eq!(body["output"], "/requested/vault");
        assert!(body["note"].as_str().unwrap().contains("not a failed disk"));
    }
}

#[cfg(test)]
mod wave2b_engine_tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(label: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "subvault-w2b-eng-{label}-{}-{n}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn init_v6(root: &Path) -> PathBuf {
        let vault = root.join("vault");
        let rep = init_vault(InitRequest {
            vault: vault.clone(),
            format: 6,
            protection: Some(ProtectionMode::OsDisk),
            auth: AuthInput::default(),
            recovery_key_out: None,
            hooks: Hooks::default(),
        });
        assert_eq!(rep.code, EXIT_OK, "init failed: {}", rep.body);
        vault
    }

    #[test]
    fn real_text_and_fapiao_xml_extract_honestly_without_legacy_line_caps() {
        let tmp = Tmp::new("text-xml");
        let vault = init_v6(&tmp.0);

        // Long-line (>2000 bytes) GB18030 plain text receipt (would crash legacy fragment with over_line + invalid_utf8)
        let long_pad = "备注信息".repeat(400);
        let txt = format!(
            "星澜云计算 电子收据\n套餐：GPU 算力月卡（连续包月）\n账单日期：2026-03-18\n实付金额：¥199.00\n说明：{long_pad}\n"
        );
        let (gbk_bytes, _, _) = encoding_rs::GB18030.encode(&txt);
        let txt_path = tmp.0.join("receipt_gbk.txt");
        fs::write(&txt_path, &*gbk_bytes).unwrap();

        let r_txt = submit_real_text(RealTextRequest {
            vault: vault.clone(),
            command_id: "cmd-txt-1".into(),
            source: txt_path,
            batch_id: None,
            auth: AuthInput::default(),
            hooks: Hooks::default(),
        });
        assert_eq!(
            r_txt.code, EXIT_OK,
            "submit_real_text failed: {}",
            r_txt.body
        );
        assert_eq!(r_txt.body["extraction"], "matched");
        assert_eq!(r_txt.body["facts"].as_array().unwrap().len(), 1);

        // Normal Chinese 数电票 XML
        let xml_path = tmp.0.join("fapiao_ok.xml");
        fs::write(
            &xml_path,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<EInvoice>
  <Header><EInvoiceTag>电子发票（普通发票）</EInvoiceTag></Header>
  <EInvoiceData>
    <SellerInformation><SellerName>星澜云计算有限公司</SellerName></SellerInformation>
    <BuyerInformation><BuyerName>个人用户</BuyerName></BuyerInformation>
    <BasicInformation>
      <TotalTax-includedAmount>299.00</TotalTax-includedAmount>
      <IssueTime>2026-03-18 14:22:00</IssueTime>
    </BasicInformation>
    <IssuItemInformation><ItemName>*信息技术服务*GPU 算力年卡</ItemName></IssuItemInformation>
  </EInvoiceData>
  <TaxSupervisionInfo><InvoiceNumber>26312000000999888777</InvoiceNumber></TaxSupervisionInfo>
</EInvoice>"#,
        )
        .unwrap();
        let r_xml = submit_fapiao_xml(RealTextRequest {
            vault: vault.clone(),
            command_id: "cmd-xml-1".into(),
            source: xml_path,
            batch_id: None,
            auth: AuthInput::default(),
            hooks: Hooks::default(),
        });
        assert_eq!(
            r_xml.code, EXIT_OK,
            "submit_fapiao_xml failed: {}",
            r_xml.body
        );
        assert_eq!(r_xml.body["extraction"], "matched");
        assert_eq!(r_xml.body["facts"].as_array().unwrap().len(), 1);

        // Red / credit-note 数电票 XML -> must refuse adoption honestly
        let red_path = tmp.0.join("fapiao_red.xml");
        fs::write(
            &red_path,
            r#"<EInvoice>
  <SellerInformation><SellerName>星澜云计算有限公司</SellerName></SellerInformation>
  <BasicInformation>
    <TotalTax-includedAmount>-299.00</TotalTax-includedAmount>
    <IssueTime>2026-03-19</IssueTime>
  </BasicInformation>
  <RedConfirmNo>91000000001</RedConfirmNo>
</EInvoice>"#,
        )
        .unwrap();
        let r_red = submit_fapiao_xml(RealTextRequest {
            vault: vault.clone(),
            command_id: "cmd-xml-red".into(),
            source: red_path,
            batch_id: None,
            auth: AuthInput::default(),
            hooks: Hooks::default(),
        });
        assert_eq!(r_red.code, EXIT_OK);
        assert_eq!(r_red.body["extraction"], "no_match");
        assert_eq!(r_red.body["reason"], "credit_note_total");
        assert!(r_red.body["facts"].as_array().unwrap().is_empty());
    }

    #[test]
    fn reextract_guards_human_edits_hides_stale_candidates_and_preserves_export_integrity() {
        let tmp = Tmp::new("reextract");
        let vault = init_v6(&tmp.0);

        let html_path = tmp.0.join("kestrel.html");
        fs::write(
            &html_path,
            "<html><head><title>Kestrel Cloud Receipt</title></head><body>\
             <h1>Receipt from Kestrel Cloud</h1>\
             <p>Plan: Compute Pro Monthly</p>\
             <p>Amount paid: $29.00</p>\
             <p>Date paid: 2026-02-10</p>\
             </body></html>",
        )
        .unwrap();
        let r_html = submit_html(HtmlRequest {
            vault: vault.clone(),
            command_id: "cmd-html-1".into(),
            source: html_path,
            batch_id: None,
            auth: AuthInput::default(),
            hooks: Hooks::default(),
        });
        assert_eq!(r_html.code, EXIT_OK, "submit_html failed: {}", r_html.body);
        let sid = r_html.body["source_id"].as_str().unwrap().to_string();
        let fact_id = r_html.body["facts"][0]["fact_id"]
            .as_str()
            .unwrap()
            .to_string();

        // Human edits vendor + corrects amount to 35.00
        let ann = annotate_source(AnnotateRequest {
            vault: vault.clone(),
            source_id: sid.clone(),
            vendor: Some("My Custom Kestrel Name".into()),
            plan_name: None,
            account_label: None,
            billing_cycle: None,
            category: None,
            bill_date: None,
            notes: Some("user note".into()),
            asset_kind: None,
            warranty_end: None,
            license_key: None,
            license_scope: None,
            reimburse_status: None,
            subscription_id: None,
            is_addon_or_prorated: None,
            auth: AuthInput::default(),
        });
        assert_eq!(ann.code, EXIT_OK);

        let corr = correct_fact(CorrectRequest {
            vault: vault.clone(),
            command_id: "cmd-corr-1".into(),
            fact_id,
            expected_revision: "1".into(),
            amount_text: "35.00".into(),
            currency: Some("USD".into()),
            actor_id: "act_776f726b62656e63685f757365723031".into(),
            auth: AuthInput::default(),
            hooks: Hooks::default(),
        });
        assert_eq!(corr.code, EXIT_OK, "correct_fact failed: {}", corr.body);

        // Re-extract: MUST NOT overwrite human-corrected amount ($35.00) or human vendor!
        let reex = reextract_source(ReextractRequest {
            vault: vault.clone(),
            source_id: Some(sid.clone()),
            auth: AuthInput::default(),
        });
        assert_eq!(reex.code, EXIT_OK, "reextract failed: {}", reex.body);
        assert_eq!(reex.body["facts_preserved_human"], 1);
        assert_eq!(reex.body["facts_superseded"], 0);

        let ws = read_workspace_data(&vault, &AuthInput::default(), false)
            .unwrap_or_else(|f| panic!("read_workspace_data failed: {}", f.into_report().body));
        let amt_fact = ws
            .facts
            .iter()
            .find(|f| f["source_id"] == sid && f["fact_type"] == "stated_amount_paid")
            .unwrap();
        assert_eq!(amt_fact["value"]["amount_text"], "35.00");
        let user_ann = ws.annotations.iter().find(|a| a.source_id == sid).unwrap();
        assert_eq!(user_ann.vendor.as_deref(), Some("My Custom Kestrel Name"));
        assert!(user_ann.user_edited);
        // Candidates come ONLY from latest run (no duplicate doubled candidates!)
        let src_cands: Vec<&Value> = ws
            .candidates
            .iter()
            .filter(|c| c["source_id"] == sid)
            .collect();
        assert_eq!(src_cands.len(), 1);
        assert!(!ws.extractions.get(&sid).unwrap().outdated_rules);

        // Un-edited second source: verify export_copy + verify_package passes 100% after reextract!
        let html2 = tmp.0.join("kumo.html");
        fs::write(
            &html2,
            "<html><body><h1>KumoDesk Invoice</h1><p>Total paid: $18.00</p><p>Date: 2026-03-01</p></body></html>",
        )
        .unwrap();
        let r2 = submit_html(HtmlRequest {
            vault: vault.clone(),
            command_id: "cmd-html-2".into(),
            source: html2,
            batch_id: None,
            auth: AuthInput::default(),
            hooks: Hooks::default(),
        });
        assert_eq!(r2.code, EXIT_OK);
        let sid2 = r2.body["source_id"].as_str().unwrap().to_string();
        let reex2 = reextract_source(ReextractRequest {
            vault: vault.clone(),
            source_id: Some(sid2),
            auth: AuthInput::default(),
        });
        assert_eq!(reex2.code, EXIT_OK);

        let out_pkg = tmp.0.join("exported-pkg");
        let exp = export_copy(ExportRequest {
            vault,
            out: out_pkg.clone(),
            allow_partial: false,
            acknowledge_plaintext: true,
            auth: AuthInput::default(),
            hooks: Hooks::default(),
        });
        assert_eq!(
            exp.code, EXIT_OK,
            "export after reextract failed: {}",
            exp.body
        );
        let ver = crate::verify_package::verify_package(&out_pkg);
        assert_eq!(
            ver.code, EXIT_OK,
            "verify_package after reextract failed: {}",
            ver.body
        );
    }
}
