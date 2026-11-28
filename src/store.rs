use std::collections::BTreeSet;
use std::fmt;

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::crypto::{KeySlotRecord, ProtectionMode, VaultCipher};

#[derive(Debug)]
pub struct CipherTamperError(pub String);

impl fmt::Display for CipherTamperError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ciphertext authentication failed: {}", self.0)
    }
}

impl std::error::Error for CipherTamperError {}

pub fn cipher_tamper_sql_err(msg: impl Into<String>) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        Box::new(CipherTamperError(msg.into())),
    )
}

pub fn cipher_tamper_detail(err: &rusqlite::Error) -> Option<String> {
    if let rusqlite::Error::FromSqlConversionFailure(_, _, inner) = err {
        if let Some(tamper) = inner.downcast_ref::<CipherTamperError>() {
            return Some(tamper.0.clone());
        }
    }
    None
}

pub const REAL_SCHEMA: &str = r#"
CREATE TABLE meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE keyslots (
    slot_kind TEXT PRIMARY KEY CHECK (slot_kind IN ('passphrase', 'recovery')),
    kdf TEXT NOT NULL,
    kdf_params_json TEXT NOT NULL,
    salt_b64 TEXT NOT NULL,
    nonce_b64 TEXT NOT NULL,
    wrapped_dek_b64 TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE objects (
    object_id TEXT PRIMARY KEY,
    content_sha256 TEXT NOT NULL,
    content_dedup_key TEXT NOT NULL UNIQUE,
    byte_length INTEGER NOT NULL,
    relpath TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state = 'complete')
);
CREATE TABLE sources (
    source_id TEXT PRIMARY KEY,
    object_id TEXT NOT NULL REFERENCES objects(object_id),
    content_sha256 TEXT NOT NULL,
    content_dedup_key TEXT NOT NULL UNIQUE,
    byte_length INTEGER NOT NULL,
    media_type TEXT NOT NULL,
    user_marker TEXT,
    preservation TEXT NOT NULL CHECK (preservation = 'preserved'),
    arrangement TEXT NOT NULL CHECK (arrangement = 'not_arranged'),
    searchability TEXT NOT NULL CHECK (searchability = 'not_searchable')
);
CREATE TABLE occurrences (
    occurrence_id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES sources(source_id),
    command_id TEXT NOT NULL,
    batch_id TEXT NOT NULL,
    display_name TEXT NOT NULL,
    external_path TEXT,
    storage_reused INTEGER NOT NULL CHECK (storage_reused IN (0, 1)),
    recorded_at INTEGER NOT NULL
);
CREATE TABLE commands (
    command_id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    payload_fingerprint TEXT NOT NULL,
    result_json TEXT NOT NULL,
    outcome TEXT NOT NULL,
    committed_at INTEGER NOT NULL
);
"#;

pub const SCHEMA: &str = r#"
CREATE TABLE meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE objects (
    object_id TEXT PRIMARY KEY,
    content_sha256 TEXT NOT NULL UNIQUE,
    byte_length INTEGER NOT NULL,
    relpath TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state = 'complete')
);
CREATE TABLE sources (
    source_id TEXT PRIMARY KEY,
    object_id TEXT NOT NULL REFERENCES objects(object_id),
    content_sha256 TEXT NOT NULL UNIQUE,
    byte_length INTEGER NOT NULL,
    media_type TEXT NOT NULL,
    user_marker TEXT,
    preservation TEXT NOT NULL CHECK (preservation = 'preserved'),
    arrangement TEXT NOT NULL CHECK (arrangement = 'not_arranged'),
    searchability TEXT NOT NULL CHECK (searchability = 'not_searchable')
);
CREATE TABLE occurrences (
    occurrence_id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES sources(source_id),
    command_id TEXT NOT NULL,
    batch_id TEXT NOT NULL,
    display_name TEXT NOT NULL,
    external_path TEXT,
    storage_reused INTEGER NOT NULL CHECK (storage_reused IN (0, 1)),
    recorded_at INTEGER NOT NULL
);
CREATE TABLE commands (
    command_id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    payload_fingerprint TEXT NOT NULL,
    result_json TEXT NOT NULL,
    outcome TEXT NOT NULL,
    committed_at INTEGER NOT NULL
);
"#;

#[derive(Clone)]
pub struct ObjectRow {
    pub object_id: String,
    pub content_sha256: String,
    pub byte_length: i64,
    pub relpath: String,
}

#[derive(Clone)]
pub struct SourceRow {
    pub source_id: String,
    pub object_id: String,
    pub content_sha256: String,
    pub byte_length: i64,
    pub media_type: String,
    pub user_marker: Option<String>,
}

#[derive(Clone)]
pub struct OccurrenceRow {
    pub occurrence_id: String,
    pub source_id: String,
    pub command_id: String,
    pub batch_id: String,
    pub display_name: String,
    pub external_path: Option<String>,
    pub storage_reused: bool,
    pub recorded_at: i64,
}

#[derive(Clone)]
pub struct CommandRow {
    pub command_id: String,
    pub kind: String,
    pub payload_fingerprint: String,
    pub result_json: String,
    pub outcome: String,
}

pub fn configure(conn: &Connection) -> rusqlite::Result<()> {
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.busy_timeout(std::time::Duration::from_millis(0))?;
    conn.pragma_update(None, "synchronous", "FULL")?;
    conn.pragma_update(None, "secure_delete", "ON")?;
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    Ok(())
}

pub fn init_schema(conn: &Connection, vault_id: &str) -> rusqlite::Result<()> {
    conn.execute_batch(SCHEMA)?;
    conn.execute_batch("PRAGMA user_version = 1;")?;
    let meta = [
        ("schema_version", "1"),
        ("vault_id", vault_id),
        ("synthetic_only", "true"),
        ("disposable", "true"),
        ("protection", "unanswered_synthetic_plaintext"),
        ("primary_input", "unanswered"),
        ("slice", "T1"),
    ];
    for (key, value) in meta {
        conn.execute(
            "INSERT INTO meta(key, value) VALUES (?1, ?2)",
            params![key, value],
        )?;
    }
    Ok(())
}

pub fn init_real_schema(
    conn: &Connection,
    vault_id: &str,
    protection: ProtectionMode,
) -> rusqlite::Result<()> {
    conn.execute_batch(REAL_SCHEMA)?;
    conn.execute_batch(REAL_BODY_DDL)?;
    conn.execute_batch(REAL_FACT_DDL)?;
    conn.execute_batch(MAIL_SYNC_DDL)?;
    conn.execute_batch(PREFERENCES_DDL)?;
    conn.execute_batch(SUBSCRIPTION_DDL)?;
    conn.execute_batch("PRAGMA user_version = 6;")?;
    let meta = [
        ("schema_version", "1"),
        ("vault_format", "6"),
        ("vault_id", vault_id),
        ("synthetic_only", "false"),
        ("disposable", "false"),
        ("protection", protection.as_meta()),
        ("primary_input", "local_static_files"),
        ("slice", "M4-real"),
        ("real_body_schema", REAL_BODY_SCHEMA),
    ];
    for (key, value) in meta {
        conn.execute(
            "INSERT INTO meta(key, value) VALUES (?1, ?2)",
            params![key, value],
        )?;
    }
    Ok(())
}

pub fn upsert_keyslot(conn: &Connection, slot: &KeySlotRecord) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO keyslots(slot_kind, kdf, kdf_params_json, salt_b64, nonce_b64, wrapped_dek_b64, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
         ON CONFLICT(slot_kind) DO UPDATE SET \
           kdf = excluded.kdf, \
           kdf_params_json = excluded.kdf_params_json, \
           salt_b64 = excluded.salt_b64, \
           nonce_b64 = excluded.nonce_b64, \
           wrapped_dek_b64 = excluded.wrapped_dek_b64, \
           updated_at = excluded.updated_at",
        params![
            slot.slot_kind,
            slot.kdf,
            slot.kdf_params_json,
            slot.salt_b64,
            slot.nonce_b64,
            slot.wrapped_dek_b64,
            slot.updated_at
        ],
    )?;
    Ok(())
}

pub fn load_keyslot(conn: &Connection, slot_kind: &str) -> rusqlite::Result<Option<KeySlotRecord>> {
    conn.query_row(
        "SELECT slot_kind, kdf, kdf_params_json, salt_b64, nonce_b64, wrapped_dek_b64, updated_at \
         FROM keyslots WHERE slot_kind = ?1",
        [slot_kind],
        |row| {
            Ok(KeySlotRecord {
                slot_kind: row.get(0)?,
                kdf: row.get(1)?,
                kdf_params_json: row.get(2)?,
                salt_b64: row.get(3)?,
                nonce_b64: row.get(4)?,
                wrapped_dek_b64: row.get(5)?,
                updated_at: row.get(6)?,
            })
        },
    )
    .optional()
}

pub fn user_version(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("PRAGMA user_version", [], |row| row.get(0))
}

pub fn meta(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
        row.get(0)
    })
    .optional()
}

pub fn command_with_cipher(
    conn: &Connection,
    id: &str,
    cipher: &VaultCipher,
) -> rusqlite::Result<Option<CommandRow>> {
    let row = conn
        .query_row(
            "SELECT command_id, kind, payload_fingerprint, result_json, outcome FROM commands WHERE command_id = ?1",
            [id],
            |row| {
                Ok(CommandRow {
                    command_id: row.get(0)?,
                    kind: row.get(1)?,
                    payload_fingerprint: row.get(2)?,
                    result_json: row.get(3)?,
                    outcome: row.get(4)?,
                })
            },
        )
        .optional()?;
    match row {
        None => Ok(None),
        Some(mut cmd) => {
            cmd.result_json = cipher
                .decrypt_field("commands", &cmd.command_id, "result_json", &cmd.result_json)
                .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
            Ok(Some(cmd))
        }
    }
}

pub fn object_by_id_with_cipher(
    conn: &Connection,
    id: &str,
    cipher: &VaultCipher,
) -> rusqlite::Result<Option<ObjectRow>> {
    let row = conn
        .query_row(
            "SELECT object_id, content_sha256, byte_length, relpath FROM objects WHERE object_id = ?1",
            [id],
            map_object,
        )
        .optional()?;
    match row {
        None => Ok(None),
        Some(obj) => decrypt_object_row(obj, cipher).map(Some),
    }
}

pub fn object_by_hash_with_cipher(
    conn: &Connection,
    vault_format: i64,
    hash: &str,
    cipher: &VaultCipher,
) -> rusqlite::Result<Option<ObjectRow>> {
    let row = if vault_format >= 6 {
        let key = cipher.dedup_key("object_sha256", hash);
        conn.query_row(
            "SELECT object_id, content_sha256, byte_length, relpath FROM objects WHERE content_dedup_key = ?1",
            [key],
            map_object,
        )
        .optional()?
    } else {
        conn.query_row(
            "SELECT object_id, content_sha256, byte_length, relpath FROM objects WHERE content_sha256 = ?1",
            [hash],
            map_object,
        )
        .optional()?
    };
    match row {
        None => Ok(None),
        Some(obj) => decrypt_object_row(obj, cipher).map(Some),
    }
}

pub fn list_objects_with_cipher(
    conn: &Connection,
    cipher: &VaultCipher,
) -> rusqlite::Result<Vec<ObjectRow>> {
    let mut stmt = conn.prepare(
        "SELECT object_id, content_sha256, byte_length, relpath FROM objects ORDER BY object_id",
    )?;
    let rows: Vec<ObjectRow> = stmt
        .query_map([], map_object)?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(|row| decrypt_object_row(row, cipher))
        .collect()
}

pub fn source_by_hash_with_cipher(
    conn: &Connection,
    vault_format: i64,
    hash: &str,
    cipher: &VaultCipher,
) -> rusqlite::Result<Option<SourceRow>> {
    let row = if vault_format >= 6 {
        let key = cipher.dedup_key("source_sha256", hash);
        conn.query_row(
            "SELECT source_id, object_id, content_sha256, byte_length, media_type, user_marker FROM sources WHERE content_dedup_key = ?1",
            [key],
            map_source,
        )
        .optional()?
    } else {
        conn.query_row(
            "SELECT source_id, object_id, content_sha256, byte_length, media_type, user_marker FROM sources WHERE content_sha256 = ?1",
            [hash],
            map_source,
        )
        .optional()?
    };
    match row {
        None => Ok(None),
        Some(src) => decrypt_source_row(src, cipher).map(Some),
    }
}

pub fn source_by_id_with_cipher(
    conn: &Connection,
    id: &str,
    cipher: &VaultCipher,
) -> rusqlite::Result<Option<SourceRow>> {
    let row = conn
        .query_row(
            "SELECT source_id, object_id, content_sha256, byte_length, media_type, user_marker FROM sources WHERE source_id = ?1",
            [id],
            map_source,
        )
        .optional()?;
    match row {
        None => Ok(None),
        Some(src) => decrypt_source_row(src, cipher).map(Some),
    }
}

pub fn list_sources_with_cipher(
    conn: &Connection,
    cipher: &VaultCipher,
) -> rusqlite::Result<Vec<SourceRow>> {
    let mut stmt = conn.prepare(
        "SELECT source_id, object_id, content_sha256, byte_length, media_type, user_marker FROM sources ORDER BY source_id",
    )?;
    let rows: Vec<SourceRow> = stmt
        .query_map([], map_source)?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(|row| decrypt_source_row(row, cipher))
        .collect()
}

pub fn list_occurrences_with_cipher(
    conn: &Connection,
    cipher: &VaultCipher,
) -> rusqlite::Result<Vec<OccurrenceRow>> {
    let mut stmt = conn.prepare(
        "SELECT occurrence_id, source_id, command_id, batch_id, display_name, external_path, storage_reused, recorded_at FROM occurrences ORDER BY recorded_at, occurrence_id",
    )?;
    let rows: Vec<OccurrenceRow> = stmt
        .query_map([], |row| {
            Ok(OccurrenceRow {
                occurrence_id: row.get(0)?,
                source_id: row.get(1)?,
                command_id: row.get(2)?,
                batch_id: row.get(3)?,
                display_name: row.get(4)?,
                external_path: row.get(5)?,
                storage_reused: row.get::<_, i64>(6)? != 0,
                recorded_at: row.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(|mut row| {
            row.display_name = cipher
                .decrypt_field(
                    "occurrences",
                    &row.occurrence_id,
                    "display_name",
                    &row.display_name,
                )
                .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
            row.external_path = cipher
                .decrypt_opt_field(
                    "occurrences",
                    &row.occurrence_id,
                    "external_path",
                    row.external_path.as_deref(),
                )
                .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
            Ok(row)
        })
        .collect()
}

pub fn first_display_name_for_source_with_cipher(
    conn: &Connection,
    source_id: &str,
    cipher: &VaultCipher,
) -> rusqlite::Result<Option<String>> {
    let found: Option<(String, String)> = conn
        .query_row(
            "SELECT occurrence_id, display_name FROM occurrences WHERE source_id = ?1 ORDER BY recorded_at, occurrence_id LIMIT 1",
            [source_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match found {
        None => Ok(None),
        Some((occurrence_id, stored)) => cipher
            .decrypt_field("occurrences", &occurrence_id, "display_name", &stored)
            .map(Some)
            .map_err(|err| cipher_tamper_sql_err(err.to_string())),
    }
}

pub fn list_commands_with_cipher(
    conn: &Connection,
    cipher: &VaultCipher,
) -> rusqlite::Result<Vec<CommandRow>> {
    let mut stmt = conn.prepare(
        "SELECT command_id, kind, payload_fingerprint, result_json, outcome FROM commands ORDER BY committed_at, command_id",
    )?;
    let rows: Vec<CommandRow> = stmt
        .query_map([], |row| {
            Ok(CommandRow {
                command_id: row.get(0)?,
                kind: row.get(1)?,
                payload_fingerprint: row.get(2)?,
                result_json: row.get(3)?,
                outcome: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(|mut cmd| {
            cmd.result_json = cipher
                .decrypt_field("commands", &cmd.command_id, "result_json", &cmd.result_json)
                .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
            Ok(cmd)
        })
        .collect()
}

fn decrypt_object_row(mut row: ObjectRow, cipher: &VaultCipher) -> rusqlite::Result<ObjectRow> {
    row.content_sha256 = cipher
        .decrypt_field(
            "objects",
            &row.object_id,
            "content_sha256",
            &row.content_sha256,
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    Ok(row)
}

fn decrypt_source_row(mut row: SourceRow, cipher: &VaultCipher) -> rusqlite::Result<SourceRow> {
    row.content_sha256 = cipher
        .decrypt_field(
            "sources",
            &row.source_id,
            "content_sha256",
            &row.content_sha256,
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    row.user_marker = cipher
        .decrypt_opt_field(
            "sources",
            &row.source_id,
            "user_marker",
            row.user_marker.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    Ok(row)
}

pub fn checkpoint(conn: &Connection) -> rusqlite::Result<()> {
    let mode = match read_journal_mode(conn) {
        SqlAnswer::Value(mode) => mode,
        SqlAnswer::Sqlite(err) => return Err(err),
        SqlAnswer::Shape(detail) => {
            return Err(rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::other(format!(
                    "journal_mode shape error: {detail}"
                ))),
            ))
        }
    };
    let row = match read_truncate_checkpoint(conn) {
        SqlAnswer::Value(row) => row,
        SqlAnswer::Sqlite(err) => return Err(err),
        SqlAnswer::Shape(detail) => {
            return Err(rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Integer,
                Box::new(std::io::Error::other(format!(
                    "wal_checkpoint shape error: {detail}"
                ))),
            ))
        }
    };
    match judge_truncate_checkpoint(&mode, row) {
        TruncateVerdict::Complete => Ok(()),
        TruncateVerdict::Busy(r) => Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
            Some(format!(
                "wal_checkpoint(TRUNCATE) busy: busy={} log={} checkpointed={}",
                r.busy, r.log, r.checkpointed
            )),
        )),
        TruncateVerdict::Abnormal(r) => Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_ERROR),
            Some(format!(
                "wal_checkpoint(TRUNCATE) incomplete in mode {mode}: busy={} log={} checkpointed={}",
                r.busy, r.log, r.checkpointed
            )),
        )),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckpointRow {
    pub busy: i64,
    pub log: i64,
    pub checkpointed: i64,
}

#[derive(Debug)]
pub enum SqlAnswer<T> {
    Value(T),
    Sqlite(rusqlite::Error),
    Shape(&'static str),
}

#[derive(Debug, PartialEq, Eq)]
pub enum TruncateVerdict {
    Complete,
    Busy(CheckpointRow),
    Abnormal(CheckpointRow),
}

/// One row from bundled SQLite 3.46 `PRAGMA journal_mode`.
/// The mode name is the lowercase string from `sqlite3JournalModename`.
pub fn read_journal_mode(conn: &Connection) -> SqlAnswer<String> {
    let mut stmt = match conn.prepare("PRAGMA journal_mode") {
        Ok(stmt) => stmt,
        Err(err) => return SqlAnswer::Sqlite(err),
    };
    if stmt.column_count() != 1 {
        return SqlAnswer::Shape("column_count");
    }
    let mut rows = match stmt.query([]) {
        Ok(rows) => rows,
        Err(err) => return SqlAnswer::Sqlite(err),
    };
    let mode = match rows.next() {
        Ok(Some(row)) => match row.get(0) {
            Ok(mode) => mode,
            Err(_) => return SqlAnswer::Shape("mode"),
        },
        Ok(None) => return SqlAnswer::Shape("no_row"),
        Err(err) => return SqlAnswer::Sqlite(err),
    };
    match rows.next() {
        Ok(None) => SqlAnswer::Value(mode),
        Ok(Some(_)) => SqlAnswer::Shape("extra_row"),
        Err(err) => SqlAnswer::Sqlite(err),
    }
}

/// One `PRAGMA wal_checkpoint(TRUNCATE)` row: busy, log, checkpointed.
/// `SQLITE_BUSY` is a row with busy=1, not a statement error.
pub fn read_truncate_checkpoint(conn: &Connection) -> SqlAnswer<CheckpointRow> {
    let mut stmt = match conn.prepare("PRAGMA wal_checkpoint(TRUNCATE)") {
        Ok(stmt) => stmt,
        Err(err) => return SqlAnswer::Sqlite(err),
    };
    if stmt.column_count() != 3 {
        return SqlAnswer::Shape("column_count");
    }
    let mut rows = match stmt.query([]) {
        Ok(rows) => rows,
        Err(err) => return SqlAnswer::Sqlite(err),
    };
    let row = match rows.next() {
        Ok(Some(row)) => row,
        Ok(None) => return SqlAnswer::Shape("no_row"),
        Err(err) => return SqlAnswer::Sqlite(err),
    };
    let busy = match row.get(0) {
        Ok(value) => value,
        Err(_) => return SqlAnswer::Shape("busy"),
    };
    let log = match row.get(1) {
        Ok(value) => value,
        Err(_) => return SqlAnswer::Shape("log"),
    };
    let checkpointed = match row.get(2) {
        Ok(value) => value,
        Err(_) => return SqlAnswer::Shape("checkpointed"),
    };
    let row = CheckpointRow {
        busy,
        log,
        checkpointed,
    };
    match rows.next() {
        Ok(None) => SqlAnswer::Value(row),
        Ok(Some(_)) => SqlAnswer::Shape("extra_row"),
        Err(err) => SqlAnswer::Sqlite(err),
    }
}

/// Judge a TRUNCATE row for the journal mode that was actually read back.
///
/// WAL success is busy=0, log=0, checkpointed=0: SQLite's TRUNCATE note says
/// both frame counts are zero because the log was truncated to zero bytes.
/// Non-WAL success is busy=0, log=-1, checkpointed=-1. All-zero is not success
/// in that mode. busy!=0 is blocked even when the other columns are not zero.
/// A statement that returned `Ok` is not itself a completed checkpoint.
pub fn judge_truncate_checkpoint(journal_mode: &str, row: CheckpointRow) -> TruncateVerdict {
    if row.busy != 0 {
        return TruncateVerdict::Busy(row);
    }
    if journal_mode == "wal" {
        if row.log == 0 && row.checkpointed == 0 {
            return TruncateVerdict::Complete;
        }
        return TruncateVerdict::Abnormal(row);
    }
    if row.log == -1 && row.checkpointed == -1 {
        return TruncateVerdict::Complete;
    }
    TruncateVerdict::Abnormal(row)
}

fn map_object(row: &rusqlite::Row<'_>) -> rusqlite::Result<ObjectRow> {
    Ok(ObjectRow {
        object_id: row.get(0)?,
        content_sha256: row.get(1)?,
        byte_length: row.get(2)?,
        relpath: row.get(3)?,
    })
}

fn map_source(row: &rusqlite::Row<'_>) -> rusqlite::Result<SourceRow> {
    Ok(SourceRow {
        source_id: row.get(0)?,
        object_id: row.get(1)?,
        content_sha256: row.get(2)?,
        byte_length: row.get(3)?,
        media_type: row.get(4)?,
        user_marker: row.get(5)?,
    })
}

pub fn insert_object_with_cipher(
    tx: &Transaction<'_>,
    vault_format: i64,
    object: &ObjectRow,
    cipher: &VaultCipher,
) -> rusqlite::Result<()> {
    if vault_format >= 6 {
        let stored_hash = cipher
            .encrypt_field(
                "objects",
                &object.object_id,
                "content_sha256",
                &object.content_sha256,
            )
            .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
        let dedup = cipher.dedup_key("object_sha256", &object.content_sha256);
        tx.execute(
            "INSERT INTO objects(object_id, content_sha256, content_dedup_key, byte_length, relpath, state) VALUES (?1, ?2, ?3, ?4, ?5, 'complete')",
            params![object.object_id, stored_hash, dedup, object.byte_length, object.relpath],
        )?;
    } else {
        tx.execute(
            "INSERT INTO objects(object_id, content_sha256, byte_length, relpath, state) VALUES (?1, ?2, ?3, ?4, 'complete')",
            params![object.object_id, object.content_sha256, object.byte_length, object.relpath],
        )?;
    }
    Ok(())
}

pub fn insert_source_with_cipher(
    tx: &Transaction<'_>,
    vault_format: i64,
    source: &SourceRow,
    cipher: &VaultCipher,
) -> rusqlite::Result<()> {
    if vault_format >= 6 {
        let stored_hash = cipher
            .encrypt_field(
                "sources",
                &source.source_id,
                "content_sha256",
                &source.content_sha256,
            )
            .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
        let dedup = cipher.dedup_key("source_sha256", &source.content_sha256);
        let stored_marker = cipher
            .encrypt_opt_field(
                "sources",
                &source.source_id,
                "user_marker",
                source.user_marker.as_deref(),
            )
            .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
        tx.execute(
            "INSERT INTO sources(source_id, object_id, content_sha256, content_dedup_key, byte_length, media_type, user_marker, preservation, arrangement, searchability) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'preserved', 'not_arranged', 'not_searchable')",
            params![
                source.source_id,
                source.object_id,
                stored_hash,
                dedup,
                source.byte_length,
                source.media_type,
                stored_marker
            ],
        )?;
    } else {
        tx.execute(
            "INSERT INTO sources(source_id, object_id, content_sha256, byte_length, media_type, user_marker, preservation, arrangement, searchability) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'preserved', 'not_arranged', 'not_searchable')",
            params![
                source.source_id,
                source.object_id,
                source.content_sha256,
                source.byte_length,
                source.media_type,
                source.user_marker
            ],
        )?;
    }
    Ok(())
}

pub fn insert_occurrence_with_cipher(
    tx: &Transaction<'_>,
    row: &OccurrenceRow,
    cipher: &VaultCipher,
) -> rusqlite::Result<()> {
    let display_name = cipher
        .encrypt_field(
            "occurrences",
            &row.occurrence_id,
            "display_name",
            &row.display_name,
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let external_path = cipher
        .encrypt_opt_field(
            "occurrences",
            &row.occurrence_id,
            "external_path",
            row.external_path.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    tx.execute(
        "INSERT INTO occurrences(occurrence_id, source_id, command_id, batch_id, display_name, external_path, storage_reused, recorded_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            row.occurrence_id,
            row.source_id,
            row.command_id,
            row.batch_id,
            display_name,
            external_path,
            if row.storage_reused { 1 } else { 0 },
            row.recorded_at
        ],
    )?;
    Ok(())
}

pub fn insert_command_with_cipher(
    tx: &Transaction<'_>,
    row: &CommandRow,
    committed_at: i64,
    cipher: &VaultCipher,
) -> rusqlite::Result<()> {
    let fp = cipher.dedup_key("payload_fingerprint", &row.payload_fingerprint);
    let result_json = cipher
        .encrypt_field("commands", &row.command_id, "result_json", &row.result_json)
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    tx.execute(
        "INSERT INTO commands(command_id, kind, payload_fingerprint, result_json, outcome, committed_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            row.command_id,
            row.kind,
            fp,
            result_json,
            row.outcome,
            committed_at
        ],
    )?;
    Ok(())
}

pub const BODY_SCHEMA: &str = "1";

/// Format 4 only. This is not `body_schema` and it is not applied to an older vault.
pub const HTML_BODY_SCHEMA: &str = "1";

/// Format 5 only. Supports text-PDF and static HTML sources in one isolated vault.
pub const PDF_BODY_SCHEMA: &str = "1";

/// Format 6 only. Real-data local-first vault supporting PDF, HTML, and fragments.
pub const REAL_BODY_SCHEMA: &str = "1";

pub const BODY_TABLES: &[&str] = &[
    "source_versions",
    "extraction_runs",
    "extraction_attempts",
    "candidates",
];

pub const FACT_TABLES: &[&str] = &["facts", "decisions", "t3_receipts"];

pub const BODY_DDL: &str = r#"
CREATE TABLE source_versions (
    source_version_id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES sources(source_id),
    object_id TEXT NOT NULL,
    content_sha256 TEXT NOT NULL,
    byte_length INTEGER NOT NULL,
    media_type TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role = 'user_provided_fragment'),
    eml INTEGER NOT NULL CHECK (eml = 0)
);
CREATE TABLE extraction_runs (
    run_id TEXT PRIMARY KEY,
    logical_key TEXT NOT NULL UNIQUE,
    source_version_id TEXT NOT NULL REFERENCES source_versions(source_version_id),
    source_id TEXT NOT NULL,
    extractor TEXT NOT NULL,
    extractor_version TEXT NOT NULL,
    normalization TEXT NOT NULL,
    join_version TEXT NOT NULL,
    rules_version TEXT NOT NULL,
    config_json TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('open', 'succeeded', 'failed', 'cancelled'))
);
CREATE TABLE extraction_attempts (
    attempt_id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES extraction_runs(run_id),
    attempt_no INTEGER NOT NULL,
    command_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('running', 'succeeded', 'failed', 'cancelled', 'late', 'abandoned', 'partial')),
    published INTEGER NOT NULL CHECK (published IN (0, 1)),
    detail_json TEXT NOT NULL,
    UNIQUE (run_id, attempt_no)
);
CREATE TABLE candidates (
    candidate_id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES extraction_runs(run_id),
    attempt_id TEXT NOT NULL REFERENCES extraction_attempts(attempt_id),
    source_version_id TEXT NOT NULL REFERENCES source_versions(source_version_id),
    ordinal INTEGER NOT NULL,
    kind TEXT NOT NULL,
    usable INTEGER NOT NULL CHECK (usable IN (0, 1)),
    excerpt TEXT NOT NULL,
    value_json TEXT NOT NULL,
    locator_json TEXT NOT NULL,
    adopted INTEGER NOT NULL CHECK (adopted = 0),
    UNIQUE (run_id, ordinal)
);
"#;

/// Format 3 only. These tables are created with the vault, not by a later
/// migration. `source_versions` stays the existing body table.
pub const FACT_DDL: &str = r#"
CREATE TABLE facts (
    fact_id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES sources(source_id),
    source_version_id TEXT NOT NULL REFERENCES source_versions(source_version_id),
    run_id TEXT NOT NULL REFERENCES extraction_runs(run_id),
    candidate_id TEXT NOT NULL REFERENCES candidates(candidate_id),
    fact_type TEXT NOT NULL CHECK (fact_type IN ('stated_amount_paid', 'stated_service_period')),
    value_json TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    UNIQUE (candidate_id, fact_type)
);
CREATE TABLE decisions (
    decision_id TEXT PRIMARY KEY,
    fact_id TEXT NOT NULL REFERENCES facts(fact_id),
    command_id TEXT NOT NULL,
    candidate_id TEXT NOT NULL REFERENCES candidates(candidate_id),
    slot TEXT NOT NULL CHECK (slot IN ('stated_amount_paid', 'stated_service_period')),
    kind TEXT NOT NULL CHECK (kind IN ('rule_adopt', 'human_correct', 'undo')),
    actor_kind TEXT NOT NULL CHECK (actor_kind IN ('rule', 'human')),
    actor_id TEXT NOT NULL,
    recorded_at INTEGER NOT NULL,
    rule_version TEXT,
    prior_value_json TEXT,
    new_value_json TEXT NOT NULL,
    target_decision_id TEXT REFERENCES decisions(decision_id),
    CHECK (
        (kind = 'rule_adopt' AND actor_kind = 'rule' AND rule_version IS NOT NULL
            AND target_decision_id IS NULL AND prior_value_json IS NULL)
        OR (kind = 'human_correct' AND actor_kind = 'human' AND rule_version IS NULL
            AND target_decision_id IS NULL AND prior_value_json IS NOT NULL)
        OR (kind = 'undo' AND actor_kind = 'human' AND rule_version IS NULL
            AND target_decision_id IS NOT NULL AND prior_value_json IS NOT NULL)
    )
);
CREATE UNIQUE INDEX decisions_command_candidate_slot
    ON decisions(command_id, candidate_id, slot);
CREATE INDEX decisions_fact ON decisions(fact_id);
CREATE TABLE t3_receipts (
    command_id TEXT PRIMARY KEY,
    payload_version TEXT NOT NULL CHECK (payload_version = 't3-payload-1'),
    canonical_payload TEXT NOT NULL,
    result_json TEXT NOT NULL,
    recorded_at INTEGER NOT NULL
);
"#;

/// Format 4 only. The role check is not the plain-fragment role.
/// Older vaults keep `BODY_DDL` and are not altered to this schema.
pub const HTML_DDL: &str = r#"
CREATE TABLE source_versions (
    source_version_id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES sources(source_id),
    object_id TEXT NOT NULL,
    content_sha256 TEXT NOT NULL,
    byte_length INTEGER NOT NULL,
    media_type TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role = 'user_provided_html'),
    eml INTEGER NOT NULL CHECK (eml = 0)
);
CREATE TABLE extraction_runs (
    run_id TEXT PRIMARY KEY,
    logical_key TEXT NOT NULL UNIQUE,
    source_version_id TEXT NOT NULL REFERENCES source_versions(source_version_id),
    source_id TEXT NOT NULL,
    extractor TEXT NOT NULL,
    extractor_version TEXT NOT NULL,
    normalization TEXT NOT NULL,
    join_version TEXT NOT NULL,
    rules_version TEXT NOT NULL,
    config_json TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('open', 'succeeded', 'failed', 'cancelled'))
);
CREATE TABLE extraction_attempts (
    attempt_id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES extraction_runs(run_id),
    attempt_no INTEGER NOT NULL,
    command_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('running', 'succeeded', 'failed', 'cancelled', 'late', 'abandoned', 'partial')),
    published INTEGER NOT NULL CHECK (published IN (0, 1)),
    detail_json TEXT NOT NULL,
    UNIQUE (run_id, attempt_no)
);
CREATE TABLE candidates (
    candidate_id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES extraction_runs(run_id),
    attempt_id TEXT NOT NULL REFERENCES extraction_attempts(attempt_id),
    source_version_id TEXT NOT NULL REFERENCES source_versions(source_version_id),
    ordinal INTEGER NOT NULL,
    kind TEXT NOT NULL,
    usable INTEGER NOT NULL CHECK (usable IN (0, 1)),
    excerpt TEXT NOT NULL,
    value_json TEXT NOT NULL,
    locator_json TEXT NOT NULL,
    adopted INTEGER NOT NULL CHECK (adopted = 0),
    UNIQUE (run_id, ordinal)
);
"#;

/// Format 5 only. Accepts both static text-PDF and static HTML sources.
/// Older vaults keep their original schema and are never migrated.
pub const PDF_DDL: &str = r#"
CREATE TABLE source_versions (
    source_version_id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES sources(source_id),
    object_id TEXT NOT NULL,
    content_sha256 TEXT NOT NULL,
    byte_length INTEGER NOT NULL,
    media_type TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('user_provided_pdf', 'user_provided_html')),
    eml INTEGER NOT NULL CHECK (eml = 0)
);
CREATE TABLE extraction_runs (
    run_id TEXT PRIMARY KEY,
    logical_key TEXT NOT NULL UNIQUE,
    source_version_id TEXT NOT NULL REFERENCES source_versions(source_version_id),
    source_id TEXT NOT NULL,
    extractor TEXT NOT NULL,
    extractor_version TEXT NOT NULL,
    normalization TEXT NOT NULL,
    join_version TEXT NOT NULL,
    rules_version TEXT NOT NULL,
    config_json TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('open', 'succeeded', 'failed', 'cancelled'))
);
CREATE TABLE extraction_attempts (
    attempt_id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES extraction_runs(run_id),
    attempt_no INTEGER NOT NULL,
    command_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('running', 'succeeded', 'failed', 'cancelled', 'late', 'abandoned', 'partial')),
    published INTEGER NOT NULL CHECK (published IN (0, 1)),
    detail_json TEXT NOT NULL,
    UNIQUE (run_id, attempt_no)
);
CREATE TABLE candidates (
    candidate_id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES extraction_runs(run_id),
    attempt_id TEXT NOT NULL REFERENCES extraction_attempts(attempt_id),
    source_version_id TEXT NOT NULL REFERENCES source_versions(source_version_id),
    ordinal INTEGER NOT NULL,
    kind TEXT NOT NULL,
    usable INTEGER NOT NULL CHECK (usable IN (0, 1)),
    excerpt TEXT NOT NULL,
    value_json TEXT NOT NULL,
    locator_json TEXT NOT NULL,
    adopted INTEGER NOT NULL CHECK (adopted = 0),
    UNIQUE (run_id, ordinal)
);
"#;

/// Format 6 only. Accepts static text-PDF, static HTML, text fragments, CSV statements,
/// and manual entries in one real-data vault, plus encrypted user annotations.
pub const REAL_BODY_DDL: &str = r#"
CREATE TABLE source_versions (
    source_version_id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES sources(source_id),
    object_id TEXT NOT NULL,
    content_sha256 TEXT NOT NULL,
    byte_length INTEGER NOT NULL,
    media_type TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('user_provided_pdf', 'user_provided_html', 'user_provided_fragment', 'user_provided_csv', 'user_provided_manual')),
    eml INTEGER NOT NULL CHECK (eml = 0)
);
CREATE TABLE extraction_runs (
    run_id TEXT PRIMARY KEY,
    logical_key TEXT NOT NULL UNIQUE,
    source_version_id TEXT NOT NULL REFERENCES source_versions(source_version_id),
    source_id TEXT NOT NULL,
    extractor TEXT NOT NULL,
    extractor_version TEXT NOT NULL,
    normalization TEXT NOT NULL,
    join_version TEXT NOT NULL,
    rules_version TEXT NOT NULL,
    config_json TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('open', 'succeeded', 'failed', 'cancelled'))
);
CREATE TABLE extraction_attempts (
    attempt_id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES extraction_runs(run_id),
    attempt_no INTEGER NOT NULL,
    command_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('running', 'succeeded', 'failed', 'cancelled', 'late', 'abandoned', 'partial')),
    published INTEGER NOT NULL CHECK (published IN (0, 1)),
    detail_json TEXT NOT NULL,
    UNIQUE (run_id, attempt_no)
);
CREATE TABLE candidates (
    candidate_id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES extraction_runs(run_id),
    attempt_id TEXT NOT NULL REFERENCES extraction_attempts(attempt_id),
    source_version_id TEXT NOT NULL REFERENCES source_versions(source_version_id),
    ordinal INTEGER NOT NULL,
    kind TEXT NOT NULL,
    usable INTEGER NOT NULL CHECK (usable IN (0, 1)),
    excerpt TEXT NOT NULL,
    value_json TEXT NOT NULL,
    locator_json TEXT NOT NULL,
    adopted INTEGER NOT NULL CHECK (adopted = 0),
    UNIQUE (run_id, ordinal)
);
CREATE TABLE source_annotations (
    source_id TEXT PRIMARY KEY REFERENCES sources(source_id),
    vendor TEXT,
    plan_name TEXT,
    account_label TEXT,
    billing_cycle TEXT NOT NULL DEFAULT 'unknown',
    category TEXT,
    bill_date TEXT,
    notes TEXT,
    user_edited INTEGER NOT NULL DEFAULT 0 CHECK (user_edited IN (0, 1)),
    updated_at INTEGER NOT NULL,
    asset_kind TEXT NOT NULL DEFAULT 'general',
    warranty_end TEXT,
    license_key TEXT,
    license_scope TEXT,
    reimburse_status TEXT NOT NULL DEFAULT 'none',
    subscription_id TEXT,
    is_addon_or_prorated INTEGER NOT NULL DEFAULT 0 CHECK (is_addon_or_prorated IN (0, 1))
);
"#;

/// Format 6 only. Extends `FACT_DDL` with `human_record` for user-entered facts on
/// scanned PDFs, receipt images, and promoted CSV transactions while keeping
/// Formats 3-5 strictly unchanged.
pub const REAL_FACT_DDL: &str = r#"
CREATE TABLE facts (
    fact_id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES sources(source_id),
    source_version_id TEXT NOT NULL REFERENCES source_versions(source_version_id),
    run_id TEXT NOT NULL REFERENCES extraction_runs(run_id),
    candidate_id TEXT NOT NULL REFERENCES candidates(candidate_id),
    fact_type TEXT NOT NULL CHECK (fact_type IN ('stated_amount_paid', 'stated_service_period')),
    value_json TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    UNIQUE (candidate_id, fact_type)
);
CREATE TABLE decisions (
    decision_id TEXT PRIMARY KEY,
    fact_id TEXT NOT NULL REFERENCES facts(fact_id),
    command_id TEXT NOT NULL,
    candidate_id TEXT NOT NULL REFERENCES candidates(candidate_id),
    slot TEXT NOT NULL CHECK (slot IN ('stated_amount_paid', 'stated_service_period')),
    kind TEXT NOT NULL CHECK (kind IN ('rule_adopt', 'human_record', 'human_correct', 'undo')),
    actor_kind TEXT NOT NULL CHECK (actor_kind IN ('rule', 'human')),
    actor_id TEXT NOT NULL,
    recorded_at INTEGER NOT NULL,
    rule_version TEXT,
    prior_value_json TEXT,
    new_value_json TEXT NOT NULL,
    target_decision_id TEXT REFERENCES decisions(decision_id),
    CHECK (
        (kind = 'rule_adopt' AND actor_kind = 'rule' AND rule_version IS NOT NULL
            AND target_decision_id IS NULL AND prior_value_json IS NULL)
        OR (kind = 'human_record' AND actor_kind = 'human' AND rule_version IS NULL
            AND target_decision_id IS NULL AND prior_value_json IS NULL)
        OR (kind = 'human_correct' AND actor_kind = 'human' AND rule_version IS NULL
            AND target_decision_id IS NULL AND prior_value_json IS NOT NULL)
        OR (kind = 'undo' AND actor_kind = 'human' AND rule_version IS NULL
            AND target_decision_id IS NOT NULL AND prior_value_json IS NOT NULL)
    )
);
CREATE UNIQUE INDEX decisions_command_candidate_slot
    ON decisions(command_id, candidate_id, slot);
CREATE INDEX decisions_fact ON decisions(fact_id);
CREATE TABLE t3_receipts (
    command_id TEXT PRIMARY KEY,
    payload_version TEXT NOT NULL CHECK (payload_version = 't3-payload-1'),
    canonical_payload TEXT NOT NULL,
    result_json TEXT NOT NULL,
    recorded_at INTEGER NOT NULL
);
"#;

#[derive(Clone, Debug, Default)]
pub struct SourceAnnotation {
    pub source_id: String,
    pub vendor: Option<String>,
    pub plan_name: Option<String>,
    pub account_label: Option<String>,
    pub billing_cycle: String,
    pub category: Option<String>,
    pub bill_date: Option<String>,
    pub notes: Option<String>,
    pub user_edited: bool,
    pub updated_at: i64,
    pub asset_kind: String,
    pub warranty_end: Option<String>,
    pub license_key: Option<String>,
    pub license_scope: Option<String>,
    pub reimburse_status: String,
    pub subscription_id: Option<String>,
    pub is_addon_or_prorated: bool,
}

fn annotation_column_flags(conn: &Connection) -> rusqlite::Result<(bool, bool)> {
    let mut stmt = conn.prepare("PRAGMA table_info(source_annotations)")?;
    let cols: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<_>>()?;
    let has_asset = cols.iter().any(|c| c == "asset_kind");
    let has_plan =
        cols.iter().any(|c| c == "subscription_id") && cols.iter().any(|c| c == "is_addon_or_prorated");
    Ok((has_asset, has_plan))
}

pub fn ensure_annotation_asset_columns(conn: &Connection) -> rusqlite::Result<()> {
    if !table_exists(conn, "source_annotations")? {
        return Ok(());
    }
    let (has_asset, has_plan) = annotation_column_flags(conn)?;
    if !has_asset {
        conn.execute_batch(
            "ALTER TABLE source_annotations ADD COLUMN asset_kind TEXT NOT NULL DEFAULT 'general';
             ALTER TABLE source_annotations ADD COLUMN warranty_end TEXT;
             ALTER TABLE source_annotations ADD COLUMN license_key TEXT;
             ALTER TABLE source_annotations ADD COLUMN license_scope TEXT;
             ALTER TABLE source_annotations ADD COLUMN reimburse_status TEXT NOT NULL DEFAULT 'none';",
        )?;
    }
    if !has_plan {
        let mut stmt = conn.prepare("PRAGMA table_info(source_annotations)")?;
        let cols: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<_>>()?;
        drop(stmt);
        if !cols.iter().any(|c| c == "subscription_id") {
            conn.execute_batch("ALTER TABLE source_annotations ADD COLUMN subscription_id TEXT;")?;
        }
        if !cols.iter().any(|c| c == "is_addon_or_prorated") {
            conn.execute_batch(
                "ALTER TABLE source_annotations ADD COLUMN is_addon_or_prorated INTEGER NOT NULL DEFAULT 0 CHECK (is_addon_or_prorated IN (0, 1));",
            )?;
        }
    }
    Ok(())
}

pub fn upsert_annotation_with_cipher(
    conn: &Connection,
    ann: &SourceAnnotation,
    cipher: &VaultCipher,
) -> rusqlite::Result<()> {
    ensure_annotation_asset_columns(conn)?;
    let enc_vendor = cipher
        .encrypt_opt_field(
            "source_annotations",
            &ann.source_id,
            "vendor",
            ann.vendor.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_plan = cipher
        .encrypt_opt_field(
            "source_annotations",
            &ann.source_id,
            "plan_name",
            ann.plan_name.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_account = cipher
        .encrypt_opt_field(
            "source_annotations",
            &ann.source_id,
            "account_label",
            ann.account_label.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_category = cipher
        .encrypt_opt_field(
            "source_annotations",
            &ann.source_id,
            "category",
            ann.category.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_bill_date = cipher
        .encrypt_opt_field(
            "source_annotations",
            &ann.source_id,
            "bill_date",
            ann.bill_date.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_notes = cipher
        .encrypt_opt_field(
            "source_annotations",
            &ann.source_id,
            "notes",
            ann.notes.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_warranty = cipher
        .encrypt_opt_field(
            "source_annotations",
            &ann.source_id,
            "warranty_end",
            ann.warranty_end.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_license_key = cipher
        .encrypt_opt_field(
            "source_annotations",
            &ann.source_id,
            "license_key",
            ann.license_key.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_license_scope = cipher
        .encrypt_opt_field(
            "source_annotations",
            &ann.source_id,
            "license_scope",
            ann.license_scope.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let cycle = if ann.billing_cycle.is_empty() {
        "unknown"
    } else {
        ann.billing_cycle.as_str()
    };
    let asset_kind = if ann.asset_kind.is_empty() {
        "general"
    } else {
        ann.asset_kind.as_str()
    };
    let reimburse_status = if ann.reimburse_status.is_empty() {
        "none"
    } else {
        ann.reimburse_status.as_str()
    };
    conn.execute(
        "INSERT INTO source_annotations(source_id, vendor, plan_name, account_label, billing_cycle, category, bill_date, notes, user_edited, updated_at, asset_kind, warranty_end, license_key, license_scope, reimburse_status, subscription_id, is_addon_or_prorated) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17) \
         ON CONFLICT(source_id) DO UPDATE SET \
           vendor = excluded.vendor, \
           plan_name = excluded.plan_name, \
           account_label = excluded.account_label, \
           billing_cycle = excluded.billing_cycle, \
           category = excluded.category, \
           bill_date = excluded.bill_date, \
           notes = excluded.notes, \
           user_edited = excluded.user_edited, \
           updated_at = excluded.updated_at, \
           asset_kind = excluded.asset_kind, \
           warranty_end = excluded.warranty_end, \
           license_key = excluded.license_key, \
           license_scope = excluded.license_scope, \
           reimburse_status = excluded.reimburse_status, \
           subscription_id = excluded.subscription_id, \
           is_addon_or_prorated = excluded.is_addon_or_prorated",
        params![
            ann.source_id,
            enc_vendor,
            enc_plan,
            enc_account,
            cycle,
            enc_category,
            enc_bill_date,
            enc_notes,
            if ann.user_edited { 1 } else { 0 },
            ann.updated_at,
            asset_kind,
            enc_warranty,
            enc_license_key,
            enc_license_scope,
            reimburse_status,
            ann.subscription_id,
            if ann.is_addon_or_prorated { 1 } else { 0 }
        ],
    )?;
    Ok(())
}

pub fn seed_annotation_hints_with_cipher(
    conn: &Connection,
    source_id: &str,
    hints: &crate::real_extract::ExtractedHints,
    now_ms: i64,
    cipher: &VaultCipher,
) -> rusqlite::Result<()> {
    if hints.is_empty() || !table_exists(conn, "source_annotations")? {
        return Ok(());
    }
    if let Some(existing) = get_annotation_with_cipher(conn, source_id, cipher)? {
        if existing.user_edited {
            return Ok(());
        }
    }
    let cycle = hints
        .billing_cycle
        .clone()
        .unwrap_or_else(|| "unknown".into());
    let inferred_kind = match cycle.as_str() {
        "monthly" | "yearly" | "quarterly" | "weekly" => "subscription",
        "one_time" => "license",
        _ => "general",
    };
    let ann = SourceAnnotation {
        source_id: source_id.to_string(),
        vendor: hints.vendor.clone(),
        plan_name: hints.plan_name.clone(),
        account_label: hints.account_label.clone(),
        billing_cycle: cycle,
        category: hints.category.clone(),
        bill_date: hints.bill_date.clone(),
        notes: None,
        user_edited: false,
        updated_at: now_ms,
        asset_kind: inferred_kind.into(),
        warranty_end: None,
        license_key: None,
        license_scope: None,
        reimburse_status: "none".into(),
        subscription_id: None,
        is_addon_or_prorated: false,
    };
    upsert_annotation_with_cipher(conn, &ann, cipher)
}

/// Refresh auto-extracted hints during re-extraction while strictly guarding user edits:
/// - If no annotation exists: seeds hints (`user_edited = false`).
/// - If `user_edited == false`: refreshes auto-extracted hints with newly discovered values.
/// - If `user_edited == true`: NEVER overwrites any existing user field; only fills empty/`None`
///   fields or `"unknown"` `billing_cycle`, preserving `user_edited = true`.
pub fn refresh_annotation_hints_with_cipher(
    conn: &Connection,
    source_id: &str,
    hints: &crate::real_extract::ExtractedHints,
    now_ms: i64,
    cipher: &VaultCipher,
) -> rusqlite::Result<bool> {
    if hints.is_empty() || !table_exists(conn, "source_annotations")? {
        return Ok(false);
    }
    let Some(mut ann) = get_annotation_with_cipher(conn, source_id, cipher)? else {
        seed_annotation_hints_with_cipher(conn, source_id, hints, now_ms, cipher)?;
        return Ok(true);
    };

    let mut changed = false;
    if !ann.user_edited {
        if let Some(ref v) = hints.vendor {
            if ann.vendor.as_deref() != Some(v.as_str()) {
                ann.vendor = Some(v.clone());
                changed = true;
            }
        }
        if let Some(ref p) = hints.plan_name {
            if ann.plan_name.as_deref() != Some(p.as_str()) {
                ann.plan_name = Some(p.clone());
                changed = true;
            }
        }
        if let Some(ref a) = hints.account_label {
            if ann.account_label.as_deref() != Some(a.as_str()) {
                ann.account_label = Some(a.clone());
                changed = true;
            }
        }
        if let Some(ref c) = hints.category {
            if ann.category.as_deref() != Some(c.as_str()) {
                ann.category = Some(c.clone());
                changed = true;
            }
        }
        if let Some(ref d) = hints.bill_date {
            if ann.bill_date.as_deref() != Some(d.as_str()) {
                ann.bill_date = Some(d.clone());
                changed = true;
            }
        }
        if let Some(ref cyc) = hints.billing_cycle {
            if ann.billing_cycle != *cyc {
                ann.billing_cycle = cyc.clone();
                changed = true;
            }
            if ann.asset_kind == "general" {
                let inferred_kind = match cyc.as_str() {
                    "monthly" | "yearly" | "quarterly" | "weekly" => "subscription",
                    "one_time" => "license",
                    _ => "general",
                };
                if ann.asset_kind != inferred_kind {
                    ann.asset_kind = inferred_kind.into();
                    changed = true;
                }
            }
        }
    } else {
        let is_blank = |opt: &Option<String>| opt.as_deref().is_none_or(|s| s.trim().is_empty());
        if is_blank(&ann.vendor) {
            if let Some(ref v) = hints.vendor {
                ann.vendor = Some(v.clone());
                changed = true;
            }
        }
        if is_blank(&ann.plan_name) {
            if let Some(ref p) = hints.plan_name {
                ann.plan_name = Some(p.clone());
                changed = true;
            }
        }
        if is_blank(&ann.account_label) {
            if let Some(ref a) = hints.account_label {
                ann.account_label = Some(a.clone());
                changed = true;
            }
        }
        if is_blank(&ann.category) {
            if let Some(ref c) = hints.category {
                ann.category = Some(c.clone());
                changed = true;
            }
        }
        if is_blank(&ann.bill_date) {
            if let Some(ref d) = hints.bill_date {
                ann.bill_date = Some(d.clone());
                changed = true;
            }
        }
        if ann.billing_cycle.trim().is_empty() || ann.billing_cycle == "unknown" {
            if let Some(ref cyc) = hints.billing_cycle {
                ann.billing_cycle = cyc.clone();
                changed = true;
                if ann.asset_kind == "general" {
                    let inferred_kind = match cyc.as_str() {
                        "monthly" | "yearly" | "quarterly" | "weekly" => "subscription",
                        "one_time" => "license",
                        _ => "general",
                    };
                    ann.asset_kind = inferred_kind.into();
                }
            }
        }
    }

    if changed {
        ann.updated_at = now_ms;
        upsert_annotation_with_cipher(conn, &ann, cipher)?;
    }
    Ok(changed)
}

#[allow(clippy::type_complexity)]
struct RawAnnotationRow {
    source_id: String,
    vendor: Option<String>,
    plan_name: Option<String>,
    account_label: Option<String>,
    billing_cycle: String,
    category: Option<String>,
    bill_date: Option<String>,
    notes: Option<String>,
    user_edited: i64,
    updated_at: i64,
    asset_kind: String,
    warranty_end: Option<String>,
    license_key: Option<String>,
    license_scope: Option<String>,
    reimburse_status: String,
    subscription_id: Option<String>,
    is_addon_or_prorated: i64,
}

pub fn get_annotation_with_cipher(
    conn: &Connection,
    source_id: &str,
    cipher: &VaultCipher,
) -> rusqlite::Result<Option<SourceAnnotation>> {
    if !table_exists(conn, "source_annotations")? {
        return Ok(None);
    }
    let (has_asset, has_plan) = annotation_column_flags(conn)?;
    let row = if has_asset && has_plan {
        conn.query_row(
            "SELECT source_id, vendor, plan_name, account_label, billing_cycle, category, bill_date, notes, user_edited, updated_at, asset_kind, warranty_end, license_key, license_scope, reimburse_status, subscription_id, is_addon_or_prorated \
             FROM source_annotations WHERE source_id = ?1",
            [source_id],
            |row| {
                Ok(RawAnnotationRow {
                    source_id: row.get(0)?,
                    vendor: row.get(1)?,
                    plan_name: row.get(2)?,
                    account_label: row.get(3)?,
                    billing_cycle: row.get(4)?,
                    category: row.get(5)?,
                    bill_date: row.get(6)?,
                    notes: row.get(7)?,
                    user_edited: row.get(8)?,
                    updated_at: row.get(9)?,
                    asset_kind: row.get(10)?,
                    warranty_end: row.get(11)?,
                    license_key: row.get(12)?,
                    license_scope: row.get(13)?,
                    reimburse_status: row.get(14)?,
                    subscription_id: row.get(15)?,
                    is_addon_or_prorated: row.get(16)?,
                })
            },
        )
        .optional()?
    } else if has_asset {
        conn.query_row(
            "SELECT source_id, vendor, plan_name, account_label, billing_cycle, category, bill_date, notes, user_edited, updated_at, asset_kind, warranty_end, license_key, license_scope, reimburse_status \
             FROM source_annotations WHERE source_id = ?1",
            [source_id],
            |row| {
                Ok(RawAnnotationRow {
                    source_id: row.get(0)?,
                    vendor: row.get(1)?,
                    plan_name: row.get(2)?,
                    account_label: row.get(3)?,
                    billing_cycle: row.get(4)?,
                    category: row.get(5)?,
                    bill_date: row.get(6)?,
                    notes: row.get(7)?,
                    user_edited: row.get(8)?,
                    updated_at: row.get(9)?,
                    asset_kind: row.get(10)?,
                    warranty_end: row.get(11)?,
                    license_key: row.get(12)?,
                    license_scope: row.get(13)?,
                    reimburse_status: row.get(14)?,
                    subscription_id: None,
                    is_addon_or_prorated: 0,
                })
            },
        )
        .optional()?
    } else {
        conn.query_row(
            "SELECT source_id, vendor, plan_name, account_label, billing_cycle, category, bill_date, notes, user_edited, updated_at \
             FROM source_annotations WHERE source_id = ?1",
            [source_id],
            |row| {
                Ok(RawAnnotationRow {
                    source_id: row.get(0)?,
                    vendor: row.get(1)?,
                    plan_name: row.get(2)?,
                    account_label: row.get(3)?,
                    billing_cycle: row.get(4)?,
                    category: row.get(5)?,
                    bill_date: row.get(6)?,
                    notes: row.get(7)?,
                    user_edited: row.get(8)?,
                    updated_at: row.get(9)?,
                    asset_kind: "general".into(),
                    warranty_end: None,
                    license_key: None,
                    license_scope: None,
                    reimburse_status: "none".into(),
                    subscription_id: None,
                    is_addon_or_prorated: 0,
                })
            },
        )
        .optional()?
    };
    match row {
        None => Ok(None),
        Some(raw) => Ok(Some(decrypt_annotation_row(raw, cipher)?)),
    }
}

pub fn list_annotations_with_cipher(
    conn: &Connection,
    cipher: &VaultCipher,
) -> rusqlite::Result<Vec<SourceAnnotation>> {
    if !table_exists(conn, "source_annotations")? {
        return Ok(Vec::new());
    }
    let (has_asset, has_plan) = annotation_column_flags(conn)?;
    let mut out = Vec::new();
    if has_asset && has_plan {
        let mut stmt = conn.prepare(
            "SELECT source_id, vendor, plan_name, account_label, billing_cycle, category, bill_date, notes, user_edited, updated_at, asset_kind, warranty_end, license_key, license_scope, reimburse_status, subscription_id, is_addon_or_prorated \
             FROM source_annotations ORDER BY source_id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(RawAnnotationRow {
                source_id: row.get(0)?,
                vendor: row.get(1)?,
                plan_name: row.get(2)?,
                account_label: row.get(3)?,
                billing_cycle: row.get(4)?,
                category: row.get(5)?,
                bill_date: row.get(6)?,
                notes: row.get(7)?,
                user_edited: row.get(8)?,
                updated_at: row.get(9)?,
                asset_kind: row.get(10)?,
                warranty_end: row.get(11)?,
                license_key: row.get(12)?,
                license_scope: row.get(13)?,
                reimburse_status: row.get(14)?,
                subscription_id: row.get(15)?,
                is_addon_or_prorated: row.get(16)?,
            })
        })?;
        for item in rows {
            out.push(decrypt_annotation_row(item?, cipher)?);
        }
    } else if has_asset {
        let mut stmt = conn.prepare(
            "SELECT source_id, vendor, plan_name, account_label, billing_cycle, category, bill_date, notes, user_edited, updated_at, asset_kind, warranty_end, license_key, license_scope, reimburse_status \
             FROM source_annotations ORDER BY source_id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(RawAnnotationRow {
                source_id: row.get(0)?,
                vendor: row.get(1)?,
                plan_name: row.get(2)?,
                account_label: row.get(3)?,
                billing_cycle: row.get(4)?,
                category: row.get(5)?,
                bill_date: row.get(6)?,
                notes: row.get(7)?,
                user_edited: row.get(8)?,
                updated_at: row.get(9)?,
                asset_kind: row.get(10)?,
                warranty_end: row.get(11)?,
                license_key: row.get(12)?,
                license_scope: row.get(13)?,
                reimburse_status: row.get(14)?,
                subscription_id: None,
                is_addon_or_prorated: 0,
            })
        })?;
        for item in rows {
            out.push(decrypt_annotation_row(item?, cipher)?);
        }
    } else {
        let mut stmt = conn.prepare(
            "SELECT source_id, vendor, plan_name, account_label, billing_cycle, category, bill_date, notes, user_edited, updated_at \
             FROM source_annotations ORDER BY source_id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(RawAnnotationRow {
                source_id: row.get(0)?,
                vendor: row.get(1)?,
                plan_name: row.get(2)?,
                account_label: row.get(3)?,
                billing_cycle: row.get(4)?,
                category: row.get(5)?,
                bill_date: row.get(6)?,
                notes: row.get(7)?,
                user_edited: row.get(8)?,
                updated_at: row.get(9)?,
                asset_kind: "general".into(),
                warranty_end: None,
                license_key: None,
                license_scope: None,
                reimburse_status: "none".into(),
                subscription_id: None,
                is_addon_or_prorated: 0,
            })
        })?;
        for item in rows {
            out.push(decrypt_annotation_row(item?, cipher)?);
        }
    }
    Ok(out)
}

fn decrypt_annotation_row(
    raw: RawAnnotationRow,
    cipher: &VaultCipher,
) -> rusqlite::Result<SourceAnnotation> {
    let source_id = raw.source_id;
    Ok(SourceAnnotation {
        vendor: cipher
            .decrypt_opt_field(
                "source_annotations",
                &source_id,
                "vendor",
                raw.vendor.as_deref(),
            )
            .map_err(|err| cipher_tamper_sql_err(err.to_string()))?,
        plan_name: cipher
            .decrypt_opt_field(
                "source_annotations",
                &source_id,
                "plan_name",
                raw.plan_name.as_deref(),
            )
            .map_err(|err| cipher_tamper_sql_err(err.to_string()))?,
        account_label: cipher
            .decrypt_opt_field(
                "source_annotations",
                &source_id,
                "account_label",
                raw.account_label.as_deref(),
            )
            .map_err(|err| cipher_tamper_sql_err(err.to_string()))?,
        billing_cycle: raw.billing_cycle,
        category: cipher
            .decrypt_opt_field(
                "source_annotations",
                &source_id,
                "category",
                raw.category.as_deref(),
            )
            .map_err(|err| cipher_tamper_sql_err(err.to_string()))?,
        bill_date: cipher
            .decrypt_opt_field(
                "source_annotations",
                &source_id,
                "bill_date",
                raw.bill_date.as_deref(),
            )
            .map_err(|err| cipher_tamper_sql_err(err.to_string()))?,
        notes: cipher
            .decrypt_opt_field(
                "source_annotations",
                &source_id,
                "notes",
                raw.notes.as_deref(),
            )
            .map_err(|err| cipher_tamper_sql_err(err.to_string()))?,
        user_edited: raw.user_edited != 0,
        updated_at: raw.updated_at,
        asset_kind: raw.asset_kind,
        warranty_end: cipher
            .decrypt_opt_field(
                "source_annotations",
                &source_id,
                "warranty_end",
                raw.warranty_end.as_deref(),
            )
            .map_err(|err| cipher_tamper_sql_err(err.to_string()))?,
        license_key: cipher
            .decrypt_opt_field(
                "source_annotations",
                &source_id,
                "license_key",
                raw.license_key.as_deref(),
            )
            .map_err(|err| cipher_tamper_sql_err(err.to_string()))?,
        license_scope: cipher
            .decrypt_opt_field(
                "source_annotations",
                &source_id,
                "license_scope",
                raw.license_scope.as_deref(),
            )
            .map_err(|err| cipher_tamper_sql_err(err.to_string()))?,
        reimburse_status: raw.reimburse_status,
        subscription_id: raw.subscription_id,
        is_addon_or_prorated: raw.is_addon_or_prorated != 0,
        source_id,
    })
}

pub fn table_exists(conn: &Connection, name: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [name],
        |_| Ok(()),
    )
    .optional()
    .map(|row| row.is_some())
}

/// Format 6 only. Stores encrypted read-only IMAP account configs and synced UID watermarks.
/// Sensitive columns are AEAD-encrypted per `(account_id, column)` in passphrase mode,
/// and folder/message-id dedup keys are always hashed (keyed HMAC in passphrase mode,
/// SHA-256 in os-disk mode) so zero plaintext folder names or message IDs appear in SQLite.
pub const MAIL_SYNC_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS mail_accounts (
    account_id TEXT PRIMARY KEY,
    provider TEXT NOT NULL,
    label TEXT NOT NULL,
    host TEXT NOT NULL,
    port INTEGER NOT NULL,
    username TEXT NOT NULL,
    secret_enc TEXT,
    save_secret INTEGER NOT NULL DEFAULT 1 CHECK (save_secret IN (0, 1)),
    mailbox TEXT NOT NULL DEFAULT 'INBOX',
    proxy_url TEXT,
    default_days INTEGER NOT NULL DEFAULT 90,
    search_query TEXT,
    extract_pdf_attachments INTEGER NOT NULL DEFAULT 1 CHECK (extract_pdf_attachments IN (0, 1)),
    last_sync_at INTEGER,
    last_sync_summary TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    default_account_label TEXT,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1))
);
CREATE TABLE IF NOT EXISTS mail_sync_items (
    account_id TEXT NOT NULL,
    mailbox_hash TEXT NOT NULL,
    uidvalidity INTEGER NOT NULL,
    uid INTEGER NOT NULL,
    message_id_hash TEXT,
    source_id TEXT,
    synced_at INTEGER NOT NULL,
    PRIMARY KEY (account_id, mailbox_hash, uidvalidity, uid)
);
"#;

pub const PREFERENCES_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS vault_preferences (
    pref_key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    user_edited INTEGER NOT NULL DEFAULT 0 CHECK (user_edited IN (0, 1)),
    updated_at INTEGER NOT NULL
);
"#;

pub const DEFAULT_FX_REFERENCE_DATE: &str = "2026-11";
pub const DEFAULT_BASE_CURRENCY: &str = "CNY";
pub const DEFAULT_INSIGHTS_SCOPE: &str = "subscription";

pub fn default_fx_rates_to_cny() -> std::collections::BTreeMap<String, f64> {
    let mut m = std::collections::BTreeMap::new();
    for (cur, rate) in [
        ("CNY", 1.0),
        ("USD", 7.25),
        ("EUR", 7.85),
        ("GBP", 9.20),
        ("JPY", 0.048),
        ("HKD", 0.93),
        ("CAD", 5.25),
        ("AUD", 4.70),
        ("SGD", 5.40),
        ("TWD", 0.225),
        ("KRW", 0.0052),
        ("CHF", 8.20),
        ("TRY", 0.131),
    ] {
        m.insert(cur.to_string(), rate);
    }
    m
}

#[derive(Clone, Debug)]
pub struct VaultPreferences {
    pub base_currency: String,
    pub fx_rates: std::collections::BTreeMap<String, f64>,
    pub fx_reference_date: String,
    pub insights_default_scope: String,
    pub user_edited: bool,
    pub updated_at: i64,
}

impl Default for VaultPreferences {
    fn default() -> Self {
        Self {
            base_currency: DEFAULT_BASE_CURRENCY.to_string(),
            fx_rates: default_fx_rates_to_cny(),
            fx_reference_date: DEFAULT_FX_REFERENCE_DATE.to_string(),
            insights_default_scope: DEFAULT_INSIGHTS_SCOPE.to_string(),
            user_edited: false,
            updated_at: 0,
        }
    }
}

impl VaultPreferences {
    pub fn to_json(&self) -> serde_json::Value {
        let mut rates_obj = serde_json::Map::new();
        for (k, v) in &self.fx_rates {
            if let Some(num) = serde_json::Number::from_f64(*v) {
                rates_obj.insert(k.clone(), serde_json::Value::Number(num));
            }
        }
        rates_obj.insert(
            "CNY".into(),
            serde_json::Value::Number(serde_json::Number::from_f64(1.0).unwrap()),
        );
        serde_json::json!({
            "base_currency": self.base_currency,
            "fx_rates": serde_json::Value::Object(rates_obj),
            "fx_reference_date": self.fx_reference_date,
            "insights_default_scope": self.insights_default_scope,
            "user_edited": self.user_edited,
            "updated_at": self.updated_at,
        })
    }
}

pub fn ensure_preferences_table(conn: &Connection) -> rusqlite::Result<()> {
    if table_exists(conn, "vault_preferences")? {
        return Ok(());
    }
    conn.execute_batch(PREFERENCES_DDL)?;
    Ok(())
}

pub fn get_preferences_with_cipher(
    conn: &Connection,
    cipher: &VaultCipher,
) -> rusqlite::Result<VaultPreferences> {
    if !table_exists(conn, "vault_preferences")? {
        return Ok(VaultPreferences::default());
    }
    let row: Option<(String, i64, i64)> = conn
        .query_row(
            "SELECT value_json, user_edited, updated_at FROM vault_preferences WHERE pref_key = 'workspace'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((stored_json, user_edited, updated_at)) = row else {
        return Ok(VaultPreferences::default());
    };
    let plain_json = cipher
        .decrypt_field("vault_preferences", "workspace", "value_json", &stored_json)
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let val: serde_json::Value = serde_json::from_str(&plain_json).unwrap_or_default();
    let mut prefs = VaultPreferences {
        user_edited: user_edited != 0,
        updated_at,
        ..VaultPreferences::default()
    };
    if let Some(bc) = val
        .get("base_currency")
        .and_then(serde_json::Value::as_str)
        .and_then(crate::real_extract::normalize_currency)
    {
        prefs.base_currency = bc.to_string();
    }
    if let Some(ref_date) = val
        .get("fx_reference_date")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 32)
    {
        prefs.fx_reference_date = ref_date.to_string();
    }
    if let Some(scope) = val
        .get("insights_default_scope")
        .and_then(serde_json::Value::as_str)
        .filter(|s| matches!(*s, "subscription" | "all" | "one_time" | "reimbursable"))
    {
        prefs.insights_default_scope = scope.to_string();
    }
    if let Some(obj) = val.get("fx_rates").and_then(serde_json::Value::as_object) {
        for (k, v) in obj {
            if let Some(cur) = crate::real_extract::normalize_currency(k) {
                if cur == "CNY" {
                    prefs.fx_rates.insert("CNY".into(), 1.0);
                } else if let Some(n) = v.as_f64().filter(|n| n.is_finite() && *n > 0.0) {
                    prefs.fx_rates.insert(cur.to_string(), n);
                }
            }
        }
    }
    prefs.fx_rates.insert("CNY".into(), 1.0);
    Ok(prefs)
}

pub fn upsert_preferences_with_cipher(
    conn: &Connection,
    prefs: &VaultPreferences,
    cipher: &VaultCipher,
) -> rusqlite::Result<()> {
    ensure_preferences_table(conn)?;
    let mut rates_obj = serde_json::Map::new();
    for (k, v) in &prefs.fx_rates {
        if let Some(num) = serde_json::Number::from_f64(*v) {
            rates_obj.insert(k.clone(), serde_json::Value::Number(num));
        }
    }
    rates_obj.insert(
        "CNY".into(),
        serde_json::Value::Number(serde_json::Number::from_f64(1.0).unwrap()),
    );
    let payload = serde_json::json!({
        "base_currency": prefs.base_currency,
        "fx_rates": serde_json::Value::Object(rates_obj),
        "fx_reference_date": prefs.fx_reference_date,
        "insights_default_scope": prefs.insights_default_scope,
    })
    .to_string();
    let enc_payload = cipher
        .encrypt_field("vault_preferences", "workspace", "value_json", &payload)
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    conn.execute(
        "INSERT INTO vault_preferences(pref_key, value_json, user_edited, updated_at) \
         VALUES ('workspace', ?1, ?2, ?3) \
         ON CONFLICT(pref_key) DO UPDATE SET \
            value_json = excluded.value_json, \
            user_edited = excluded.user_edited, \
            updated_at = excluded.updated_at",
        params![
            enc_payload,
            if prefs.user_edited { 1 } else { 0 },
            prefs.updated_at
        ],
    )?;
    Ok(())
}

pub fn get_ai_assist_config_with_cipher(
    conn: &Connection,
    cipher: &VaultCipher,
) -> rusqlite::Result<crate::ai_assist::AiAssistConfig> {
    if !table_exists(conn, "vault_preferences")? {
        return Ok(crate::ai_assist::AiAssistConfig::default());
    }
    let row: Option<(String, i64)> = conn
        .query_row(
            "SELECT value_json, updated_at FROM vault_preferences WHERE pref_key = 'ai_assist'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((stored_json, updated_at)) = row else {
        return Ok(crate::ai_assist::AiAssistConfig::default());
    };
    let plain_json = cipher
        .decrypt_field("vault_preferences", "ai_assist", "value_json", &stored_json)
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let val: serde_json::Value = serde_json::from_str(&plain_json).unwrap_or_default();
    Ok(crate::ai_assist::AiAssistConfig::from_storage_json(
        &val, updated_at,
    ))
}

pub fn upsert_ai_assist_config_with_cipher(
    conn: &Connection,
    cfg: &crate::ai_assist::AiAssistConfig,
    cipher: &VaultCipher,
) -> rusqlite::Result<()> {
    ensure_preferences_table(conn)?;
    let payload = cfg.to_storage_json().to_string();
    let enc_payload = cipher
        .encrypt_field("vault_preferences", "ai_assist", "value_json", &payload)
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    conn.execute(
        "INSERT INTO vault_preferences(pref_key, value_json, user_edited, updated_at) \
         VALUES ('ai_assist', ?1, 1, ?2) \
         ON CONFLICT(pref_key) DO UPDATE SET \
            value_json = excluded.value_json, \
            user_edited = 1, \
            updated_at = excluded.updated_at",
        params![enc_payload, cfg.updated_at],
    )?;
    Ok(())
}

/// Format 6 only. First-class subscription plan entities & phased pricing schedules.
/// Sensitive columns are AEAD-encrypted per `(table, row_id, column)` in passphrase mode.
pub const SUBSCRIPTION_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS subscriptions (
    subscription_id TEXT PRIMARY KEY,
    vendor TEXT NOT NULL,
    plan_name TEXT,
    account_label TEXT,
    category TEXT,
    cadence_unit TEXT NOT NULL DEFAULT 'month' CHECK (cadence_unit IN ('day', 'week', 'month', 'year')),
    cadence_count INTEGER NOT NULL DEFAULT 1 CHECK (cadence_count >= 1),
    auto_renew INTEGER NOT NULL DEFAULT 1 CHECK (auto_renew IN (0, 1)),
    lifecycle_status TEXT NOT NULL DEFAULT 'active' CHECK (lifecycle_status IN ('active', 'trial', 'paused', 'cancel_at_period_end', 'cancelled', 'unconfirmed')),
    cancel_effective_date TEXT,
    commitment_end_date TEXT,
    anchor_date TEXT,
    next_billing_date_override TEXT,
    personal_share_ratio REAL NOT NULL DEFAULT 1.0,
    notes TEXT,
    user_edited INTEGER NOT NULL DEFAULT 0 CHECK (user_edited IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS subscription_price_phases (
    phase_id TEXT PRIMARY KEY,
    subscription_id TEXT NOT NULL REFERENCES subscriptions(subscription_id) ON DELETE CASCADE,
    phase_order INTEGER NOT NULL,
    phase_kind TEXT NOT NULL CHECK (phase_kind IN ('trial', 'promo', 'regular', 'scheduled')),
    amount_text TEXT NOT NULL,
    currency TEXT NOT NULL,
    starts_on TEXT,
    ends_on TEXT,
    cycle_count INTEGER,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS subscription_price_phases_sub
    ON subscription_price_phases(subscription_id, phase_order);
"#;

#[derive(Clone, Debug)]
pub struct SubscriptionRow {
    pub subscription_id: String,
    pub vendor: String,
    pub plan_name: Option<String>,
    pub account_label: Option<String>,
    pub category: Option<String>,
    pub cadence_unit: String,
    pub cadence_count: i64,
    pub auto_renew: bool,
    pub lifecycle_status: String,
    pub cancel_effective_date: Option<String>,
    pub commitment_end_date: Option<String>,
    pub anchor_date: Option<String>,
    pub next_billing_date_override: Option<String>,
    pub personal_share_ratio: f64,
    pub notes: Option<String>,
    pub user_edited: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug)]
pub struct PricePhaseRow {
    pub phase_id: String,
    pub subscription_id: String,
    pub phase_order: i64,
    pub phase_kind: String,
    pub amount_text: String,
    pub currency: String,
    pub starts_on: Option<String>,
    pub ends_on: Option<String>,
    pub cycle_count: Option<u32>,
    pub created_at: i64,
}

pub fn ensure_subscription_tables(conn: &Connection) -> rusqlite::Result<()> {
    ensure_annotation_asset_columns(conn)?;
    if table_exists(conn, "subscriptions")? && table_exists(conn, "subscription_price_phases")? {
        return Ok(());
    }
    conn.execute_batch(SUBSCRIPTION_DDL)?;
    Ok(())
}

struct RawSubscriptionRow {
    subscription_id: String,
    vendor: String,
    plan_name: Option<String>,
    account_label: Option<String>,
    category: Option<String>,
    cadence_unit: String,
    cadence_count: i64,
    auto_renew: i64,
    lifecycle_status: String,
    cancel_effective_date: Option<String>,
    commitment_end_date: Option<String>,
    anchor_date: Option<String>,
    next_billing_date_override: Option<String>,
    personal_share_ratio: f64,
    notes: Option<String>,
    user_edited: i64,
    created_at: i64,
    updated_at: i64,
}

fn map_raw_subscription(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawSubscriptionRow> {
    Ok(RawSubscriptionRow {
        subscription_id: row.get(0)?,
        vendor: row.get(1)?,
        plan_name: row.get(2)?,
        account_label: row.get(3)?,
        category: row.get(4)?,
        cadence_unit: row.get(5)?,
        cadence_count: row.get(6)?,
        auto_renew: row.get(7)?,
        lifecycle_status: row.get(8)?,
        cancel_effective_date: row.get(9)?,
        commitment_end_date: row.get(10)?,
        anchor_date: row.get(11)?,
        next_billing_date_override: row.get(12)?,
        personal_share_ratio: row.get(13)?,
        notes: row.get(14)?,
        user_edited: row.get(15)?,
        created_at: row.get(16)?,
        updated_at: row.get(17)?,
    })
}

fn decrypt_subscription_row(
    raw: RawSubscriptionRow,
    cipher: &VaultCipher,
) -> rusqlite::Result<SubscriptionRow> {
    let id = raw.subscription_id;
    let vendor = cipher
        .decrypt_field("subscriptions", &id, "vendor", &raw.vendor)
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let plan_name = cipher
        .decrypt_opt_field("subscriptions", &id, "plan_name", raw.plan_name.as_deref())
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let account_label = cipher
        .decrypt_opt_field(
            "subscriptions",
            &id,
            "account_label",
            raw.account_label.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let category = cipher
        .decrypt_opt_field("subscriptions", &id, "category", raw.category.as_deref())
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let cancel_effective_date = cipher
        .decrypt_opt_field(
            "subscriptions",
            &id,
            "cancel_effective_date",
            raw.cancel_effective_date.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let commitment_end_date = cipher
        .decrypt_opt_field(
            "subscriptions",
            &id,
            "commitment_end_date",
            raw.commitment_end_date.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let anchor_date = cipher
        .decrypt_opt_field(
            "subscriptions",
            &id,
            "anchor_date",
            raw.anchor_date.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let next_billing_date_override = cipher
        .decrypt_opt_field(
            "subscriptions",
            &id,
            "next_billing_date_override",
            raw.next_billing_date_override.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let notes = cipher
        .decrypt_opt_field("subscriptions", &id, "notes", raw.notes.as_deref())
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let ratio = if raw.personal_share_ratio.is_finite() && raw.personal_share_ratio > 0.0 {
        raw.personal_share_ratio.min(1.0)
    } else {
        1.0
    };
    Ok(SubscriptionRow {
        subscription_id: id,
        vendor,
        plan_name,
        account_label,
        category,
        cadence_unit: raw.cadence_unit,
        cadence_count: raw.cadence_count.max(1),
        auto_renew: raw.auto_renew != 0,
        lifecycle_status: raw.lifecycle_status,
        cancel_effective_date,
        commitment_end_date,
        anchor_date,
        next_billing_date_override,
        personal_share_ratio: ratio,
        notes,
        user_edited: raw.user_edited != 0,
        created_at: raw.created_at,
        updated_at: raw.updated_at,
    })
}

#[allow(clippy::too_many_arguments)]
fn decrypt_phase_row(
    phase_id: String,
    subscription_id: String,
    phase_order: i64,
    phase_kind: String,
    amount_text: String,
    currency: String,
    starts_on: Option<String>,
    ends_on: Option<String>,
    cycle_count: Option<i64>,
    created_at: i64,
    cipher: &VaultCipher,
) -> rusqlite::Result<PricePhaseRow> {
    let amount_text = cipher
        .decrypt_field(
            "subscription_price_phases",
            &phase_id,
            "amount_text",
            &amount_text,
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let currency = cipher
        .decrypt_field("subscription_price_phases", &phase_id, "currency", &currency)
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let starts_on = cipher
        .decrypt_opt_field(
            "subscription_price_phases",
            &phase_id,
            "starts_on",
            starts_on.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let ends_on = cipher
        .decrypt_opt_field(
            "subscription_price_phases",
            &phase_id,
            "ends_on",
            ends_on.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    Ok(PricePhaseRow {
        phase_id,
        subscription_id,
        phase_order,
        phase_kind,
        amount_text,
        currency,
        starts_on,
        ends_on,
        cycle_count: cycle_count.and_then(|n| u32::try_from(n).ok()),
        created_at,
    })
}

pub fn list_subscriptions_with_cipher(
    conn: &Connection,
    cipher: &VaultCipher,
) -> rusqlite::Result<Vec<(SubscriptionRow, Vec<PricePhaseRow>)>> {
    if !table_exists(conn, "subscriptions")? {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT subscription_id, vendor, plan_name, account_label, category, \
                cadence_unit, cadence_count, auto_renew, lifecycle_status, \
                cancel_effective_date, commitment_end_date, anchor_date, \
                next_billing_date_override, personal_share_ratio, notes, \
                user_edited, created_at, updated_at \
         FROM subscriptions ORDER BY created_at ASC, subscription_id ASC",
    )?;
    let raw_subs: Vec<RawSubscriptionRow> = stmt
        .query_map([], map_raw_subscription)?
        .collect::<rusqlite::Result<_>>()?;
    let mut phases_by_sub: std::collections::BTreeMap<String, Vec<PricePhaseRow>> =
        std::collections::BTreeMap::new();
    if table_exists(conn, "subscription_price_phases")? {
        let mut p_stmt = conn.prepare(
            "SELECT phase_id, subscription_id, phase_order, phase_kind, amount_text, currency, \
                    starts_on, ends_on, cycle_count, created_at \
             FROM subscription_price_phases ORDER BY subscription_id ASC, phase_order ASC",
        )?;
        let p_rows = p_stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<i64>>(8)?,
                r.get::<_, i64>(9)?,
            ))
        })?;
        for row in p_rows {
            let r = row?;
            let phase = decrypt_phase_row(
                r.0, r.1, r.2, r.3, r.4, r.5, r.6, r.7, r.8, r.9, cipher,
            )?;
            phases_by_sub
                .entry(phase.subscription_id.clone())
                .or_default()
                .push(phase);
        }
    }
    let mut out = Vec::with_capacity(raw_subs.len());
    for raw in raw_subs {
        let sub = decrypt_subscription_row(raw, cipher)?;
        let phases = phases_by_sub
            .remove(&sub.subscription_id)
            .unwrap_or_default();
        out.push((sub, phases));
    }
    Ok(out)
}

pub fn get_subscription_with_cipher(
    conn: &Connection,
    subscription_id: &str,
    cipher: &VaultCipher,
) -> rusqlite::Result<Option<(SubscriptionRow, Vec<PricePhaseRow>)>> {
    if !table_exists(conn, "subscriptions")? {
        return Ok(None);
    }
    let raw = conn
        .query_row(
            "SELECT subscription_id, vendor, plan_name, account_label, category, \
                    cadence_unit, cadence_count, auto_renew, lifecycle_status, \
                    cancel_effective_date, commitment_end_date, anchor_date, \
                    next_billing_date_override, personal_share_ratio, notes, \
                    user_edited, created_at, updated_at \
             FROM subscriptions WHERE subscription_id = ?1",
            [subscription_id],
            map_raw_subscription,
        )
        .optional()?;
    let Some(raw) = raw else {
        return Ok(None);
    };
    let sub = decrypt_subscription_row(raw, cipher)?;
    let mut phases = Vec::new();
    if table_exists(conn, "subscription_price_phases")? {
        let mut p_stmt = conn.prepare(
            "SELECT phase_id, subscription_id, phase_order, phase_kind, amount_text, currency, \
                    starts_on, ends_on, cycle_count, created_at \
             FROM subscription_price_phases WHERE subscription_id = ?1 ORDER BY phase_order ASC",
        )?;
        let p_rows = p_stmt.query_map([subscription_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<i64>>(8)?,
                r.get::<_, i64>(9)?,
            ))
        })?;
        for row in p_rows {
            let r = row?;
            phases.push(decrypt_phase_row(
                r.0, r.1, r.2, r.3, r.4, r.5, r.6, r.7, r.8, r.9, cipher,
            )?);
        }
    }
    Ok(Some((sub, phases)))
}

pub fn upsert_subscription_with_phases_with_cipher(
    conn: &Connection,
    sub: &SubscriptionRow,
    phases: Option<&[PricePhaseRow]>,
    cipher: &VaultCipher,
) -> rusqlite::Result<()> {
    ensure_subscription_tables(conn)?;
    let id = &sub.subscription_id;
    let enc_vendor = cipher
        .encrypt_field("subscriptions", id, "vendor", &sub.vendor)
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_plan = cipher
        .encrypt_opt_field("subscriptions", id, "plan_name", sub.plan_name.as_deref())
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_acc = cipher
        .encrypt_opt_field(
            "subscriptions",
            id,
            "account_label",
            sub.account_label.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_cat = cipher
        .encrypt_opt_field("subscriptions", id, "category", sub.category.as_deref())
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_cancel = cipher
        .encrypt_opt_field(
            "subscriptions",
            id,
            "cancel_effective_date",
            sub.cancel_effective_date.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_commit = cipher
        .encrypt_opt_field(
            "subscriptions",
            id,
            "commitment_end_date",
            sub.commitment_end_date.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_anchor = cipher
        .encrypt_opt_field(
            "subscriptions",
            id,
            "anchor_date",
            sub.anchor_date.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_next_ov = cipher
        .encrypt_opt_field(
            "subscriptions",
            id,
            "next_billing_date_override",
            sub.next_billing_date_override.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_notes = cipher
        .encrypt_opt_field("subscriptions", id, "notes", sub.notes.as_deref())
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;

    conn.execute(
        "INSERT INTO subscriptions(\
            subscription_id, vendor, plan_name, account_label, category, \
            cadence_unit, cadence_count, auto_renew, lifecycle_status, \
            cancel_effective_date, commitment_end_date, anchor_date, \
            next_billing_date_override, personal_share_ratio, notes, \
            user_edited, created_at, updated_at\
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18) \
         ON CONFLICT(subscription_id) DO UPDATE SET \
            vendor = excluded.vendor, \
            plan_name = excluded.plan_name, \
            account_label = excluded.account_label, \
            category = excluded.category, \
            cadence_unit = excluded.cadence_unit, \
            cadence_count = excluded.cadence_count, \
            auto_renew = excluded.auto_renew, \
            lifecycle_status = excluded.lifecycle_status, \
            cancel_effective_date = excluded.cancel_effective_date, \
            commitment_end_date = excluded.commitment_end_date, \
            anchor_date = excluded.anchor_date, \
            next_billing_date_override = excluded.next_billing_date_override, \
            personal_share_ratio = excluded.personal_share_ratio, \
            notes = excluded.notes, \
            user_edited = excluded.user_edited, \
            updated_at = excluded.updated_at",
        params![
            id,
            enc_vendor,
            enc_plan,
            enc_acc,
            enc_cat,
            sub.cadence_unit,
            sub.cadence_count.max(1),
            if sub.auto_renew { 1 } else { 0 },
            sub.lifecycle_status,
            enc_cancel,
            enc_commit,
            enc_anchor,
            enc_next_ov,
            sub.personal_share_ratio,
            enc_notes,
            if sub.user_edited { 1 } else { 0 },
            sub.created_at,
            sub.updated_at
        ],
    )?;

    if let Some(phase_list) = phases {
        conn.execute(
            "DELETE FROM subscription_price_phases WHERE subscription_id = ?1",
            [id],
        )?;
        for (idx, p) in phase_list.iter().enumerate() {
            let enc_amt = cipher
                .encrypt_field(
                    "subscription_price_phases",
                    &p.phase_id,
                    "amount_text",
                    &p.amount_text,
                )
                .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
            let enc_cur = cipher
                .encrypt_field(
                    "subscription_price_phases",
                    &p.phase_id,
                    "currency",
                    &p.currency,
                )
                .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
            let enc_start = cipher
                .encrypt_opt_field(
                    "subscription_price_phases",
                    &p.phase_id,
                    "starts_on",
                    p.starts_on.as_deref(),
                )
                .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
            let enc_end = cipher
                .encrypt_opt_field(
                    "subscription_price_phases",
                    &p.phase_id,
                    "ends_on",
                    p.ends_on.as_deref(),
                )
                .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
            conn.execute(
                "INSERT INTO subscription_price_phases(\
                    phase_id, subscription_id, phase_order, phase_kind, amount_text, currency, \
                    starts_on, ends_on, cycle_count, created_at\
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    p.phase_id,
                    id,
                    idx as i64,
                    p.phase_kind,
                    enc_amt,
                    enc_cur,
                    enc_start,
                    enc_end,
                    p.cycle_count.map(i64::from),
                    p.created_at
                ],
            )?;
        }
    }
    Ok(())
}

pub fn set_source_subscription_link(
    conn: &Connection,
    source_id: &str,
    subscription_id: Option<&str>,
) -> rusqlite::Result<()> {
    ensure_annotation_asset_columns(conn)?;
    conn.execute(
        "UPDATE source_annotations SET subscription_id = ?2 WHERE source_id = ?1",
        params![source_id, subscription_id],
    )?;
    Ok(())
}

#[derive(Clone)]
pub struct MailAccountRow {
    pub account_id: String,
    pub provider: String,
    pub label: String,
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
    pub last_sync_at: Option<i64>,
    pub last_sync_summary: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub default_account_label: Option<String>,
    pub enabled: bool,
}

impl fmt::Debug for MailAccountRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailAccountRow")
            .field("account_id", &self.account_id)
            .field("provider", &self.provider)
            .field("label", &self.label)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field(
                "secret",
                &if self.secret.is_some() {
                    "[REDACTED]"
                } else {
                    "None"
                },
            )
            .field("save_secret", &self.save_secret)
            .field("mailbox", &self.mailbox)
            .field("proxy_url", &self.proxy_url)
            .field("default_days", &self.default_days)
            .field("search_query", &self.search_query)
            .field("extract_pdf_attachments", &self.extract_pdf_attachments)
            .field("last_sync_at", &self.last_sync_at)
            .field("last_sync_summary", &self.last_sync_summary)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .field("default_account_label", &self.default_account_label)
            .field("enabled", &self.enabled)
            .finish()
    }
}

fn mail_accounts_has_extra_columns(conn: &Connection) -> rusqlite::Result<bool> {
    let mut stmt = conn.prepare("PRAGMA table_info(mail_accounts)")?;
    let cols: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(cols.iter().any(|c| c == "default_account_label") && cols.iter().any(|c| c == "enabled"))
}

pub fn ensure_mail_tables(conn: &Connection) -> rusqlite::Result<()> {
    if !table_exists(conn, "mail_accounts")? || !table_exists(conn, "mail_sync_items")? {
        conn.execute_batch(MAIL_SYNC_DDL)?;
    }
    if table_exists(conn, "mail_accounts")? && !mail_accounts_has_extra_columns(conn)? {
        let mut stmt = conn.prepare("PRAGMA table_info(mail_accounts)")?;
        let cols: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<_>>()?;
        drop(stmt);
        if !cols.iter().any(|c| c == "default_account_label") {
            conn.execute_batch("ALTER TABLE mail_accounts ADD COLUMN default_account_label TEXT;")?;
        }
        if !cols.iter().any(|c| c == "enabled") {
            conn.execute_batch(
                "ALTER TABLE mail_accounts ADD COLUMN enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1));",
            )?;
        }
    }
    Ok(())
}

pub fn mail_dedup_hash(cipher: &VaultCipher, domain: &str, material: &str) -> String {
    if cipher.is_encrypted() {
        cipher.dedup_key(domain, material)
    } else {
        let mut hasher = Sha256::new();
        hasher.update(domain.as_bytes());
        hasher.update(b"\0");
        hasher.update(material.as_bytes());
        format!("sha256:{}", crate::ids::hex_encode(&hasher.finalize()))
    }
}

struct RawMailAccountRow {
    account_id: String,
    provider: String,
    label: String,
    host: String,
    port: i64,
    username: String,
    secret_enc: Option<String>,
    save_secret: i64,
    mailbox: String,
    proxy_url: Option<String>,
    default_days: i64,
    search_query: Option<String>,
    extract_pdf_attachments: i64,
    last_sync_at: Option<i64>,
    last_sync_summary: Option<String>,
    created_at: i64,
    updated_at: i64,
    default_account_label: Option<String>,
    enabled: i64,
}

fn map_raw_mail_account_full(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawMailAccountRow> {
    Ok(RawMailAccountRow {
        account_id: row.get(0)?,
        provider: row.get(1)?,
        label: row.get(2)?,
        host: row.get(3)?,
        port: row.get(4)?,
        username: row.get(5)?,
        secret_enc: row.get(6)?,
        save_secret: row.get(7)?,
        mailbox: row.get(8)?,
        proxy_url: row.get(9)?,
        default_days: row.get(10)?,
        search_query: row.get(11)?,
        extract_pdf_attachments: row.get(12)?,
        last_sync_at: row.get(13)?,
        last_sync_summary: row.get(14)?,
        created_at: row.get(15)?,
        updated_at: row.get(16)?,
        default_account_label: row.get(17)?,
        enabled: row.get(18)?,
    })
}

fn map_raw_mail_account_legacy(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawMailAccountRow> {
    Ok(RawMailAccountRow {
        account_id: row.get(0)?,
        provider: row.get(1)?,
        label: row.get(2)?,
        host: row.get(3)?,
        port: row.get(4)?,
        username: row.get(5)?,
        secret_enc: row.get(6)?,
        save_secret: row.get(7)?,
        mailbox: row.get(8)?,
        proxy_url: row.get(9)?,
        default_days: row.get(10)?,
        search_query: row.get(11)?,
        extract_pdf_attachments: row.get(12)?,
        last_sync_at: row.get(13)?,
        last_sync_summary: row.get(14)?,
        created_at: row.get(15)?,
        updated_at: row.get(16)?,
        default_account_label: None,
        enabled: 1,
    })
}

fn decrypt_mail_account_row(
    raw: RawMailAccountRow,
    cipher: &VaultCipher,
) -> rusqlite::Result<MailAccountRow> {
    let account_id = raw.account_id;
    let label = cipher
        .decrypt_field("mail_accounts", &account_id, "label", &raw.label)
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let host = cipher
        .decrypt_field("mail_accounts", &account_id, "host", &raw.host)
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let username = cipher
        .decrypt_field("mail_accounts", &account_id, "username", &raw.username)
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let secret = cipher
        .decrypt_opt_field(
            "mail_accounts",
            &account_id,
            "secret_enc",
            raw.secret_enc.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?
        .map(Zeroizing::new);
    let mailbox = cipher
        .decrypt_field("mail_accounts", &account_id, "mailbox", &raw.mailbox)
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let proxy_url = cipher
        .decrypt_opt_field(
            "mail_accounts",
            &account_id,
            "proxy_url",
            raw.proxy_url.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let search_query = cipher
        .decrypt_opt_field(
            "mail_accounts",
            &account_id,
            "search_query",
            raw.search_query.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let last_sync_summary = cipher
        .decrypt_opt_field(
            "mail_accounts",
            &account_id,
            "last_sync_summary",
            raw.last_sync_summary.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let default_account_label = cipher
        .decrypt_opt_field(
            "mail_accounts",
            &account_id,
            "default_account_label",
            raw.default_account_label.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    Ok(MailAccountRow {
        account_id,
        provider: raw.provider,
        label,
        host,
        port: u16::try_from(raw.port).unwrap_or(993),
        username,
        secret,
        save_secret: raw.save_secret != 0,
        mailbox,
        proxy_url,
        default_days: u32::try_from(raw.default_days).unwrap_or(90),
        search_query,
        extract_pdf_attachments: raw.extract_pdf_attachments != 0,
        last_sync_at: raw.last_sync_at,
        last_sync_summary,
        created_at: raw.created_at,
        updated_at: raw.updated_at,
        default_account_label,
        enabled: raw.enabled != 0,
    })
}

pub fn list_mail_accounts_with_cipher(
    conn: &Connection,
    cipher: &VaultCipher,
) -> rusqlite::Result<Vec<MailAccountRow>> {
    if !table_exists(conn, "mail_accounts")? {
        return Ok(Vec::new());
    }
    let has_extra = mail_accounts_has_extra_columns(conn)?;
    let raw_rows: Vec<RawMailAccountRow> = if has_extra {
        let mut stmt = conn.prepare(
            "SELECT account_id, provider, label, host, port, username, secret_enc, save_secret, \
                    mailbox, proxy_url, default_days, search_query, extract_pdf_attachments, \
                    last_sync_at, last_sync_summary, created_at, updated_at, \
                    default_account_label, enabled \
             FROM mail_accounts ORDER BY created_at ASC, account_id ASC",
        )?;
        let rows: Vec<RawMailAccountRow> = stmt
            .query_map([], map_raw_mail_account_full)?
            .collect::<rusqlite::Result<_>>()?;
        rows
    } else {
        let mut stmt = conn.prepare(
            "SELECT account_id, provider, label, host, port, username, secret_enc, save_secret, \
                    mailbox, proxy_url, default_days, search_query, extract_pdf_attachments, \
                    last_sync_at, last_sync_summary, created_at, updated_at \
             FROM mail_accounts ORDER BY created_at ASC, account_id ASC",
        )?;
        let rows: Vec<RawMailAccountRow> = stmt
            .query_map([], map_raw_mail_account_legacy)?
            .collect::<rusqlite::Result<_>>()?;
        rows
    };
    raw_rows
        .into_iter()
        .map(|raw| decrypt_mail_account_row(raw, cipher))
        .collect()
}

pub fn get_mail_account_with_cipher(
    conn: &Connection,
    account_id: &str,
    cipher: &VaultCipher,
) -> rusqlite::Result<Option<MailAccountRow>> {
    if !table_exists(conn, "mail_accounts")? {
        return Ok(None);
    }
    let has_extra = mail_accounts_has_extra_columns(conn)?;
    let row = if has_extra {
        conn.query_row(
            "SELECT account_id, provider, label, host, port, username, secret_enc, save_secret, \
                    mailbox, proxy_url, default_days, search_query, extract_pdf_attachments, \
                    last_sync_at, last_sync_summary, created_at, updated_at, \
                    default_account_label, enabled \
             FROM mail_accounts WHERE account_id = ?1",
            [account_id],
            map_raw_mail_account_full,
        )
        .optional()?
    } else {
        conn.query_row(
            "SELECT account_id, provider, label, host, port, username, secret_enc, save_secret, \
                    mailbox, proxy_url, default_days, search_query, extract_pdf_attachments, \
                    last_sync_at, last_sync_summary, created_at, updated_at \
             FROM mail_accounts WHERE account_id = ?1",
            [account_id],
            map_raw_mail_account_legacy,
        )
        .optional()?
    };
    match row {
        None => Ok(None),
        Some(raw) => Ok(Some(decrypt_mail_account_row(raw, cipher)?)),
    }
}

pub fn list_mail_source_provenance_with_cipher(
    conn: &Connection,
    cipher: &VaultCipher,
) -> rusqlite::Result<std::collections::BTreeMap<String, (String, Option<String>)>> {
    let mut out = std::collections::BTreeMap::new();
    if !table_exists(conn, "mail_sync_items")? {
        return Ok(out);
    }
    let has_accounts = table_exists(conn, "mail_accounts")?;
    let mut label_by_account: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    if has_accounts {
        let mut a_stmt = conn.prepare("SELECT account_id, label FROM mail_accounts")?;
        let a_rows = a_stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in a_rows {
            let (acc_id, stored_label) = row?;
            let plain_label = cipher
                .decrypt_field("mail_accounts", &acc_id, "label", &stored_label)
                .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
            label_by_account.insert(acc_id, plain_label);
        }
    }
    let mut stmt = conn.prepare(
        "SELECT source_id, account_id FROM mail_sync_items \
         WHERE source_id IS NOT NULL ORDER BY synced_at ASC",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (sid, acc_id) = row?;
        let label = label_by_account.get(&acc_id).cloned();
        out.insert(sid, (acc_id, label));
    }
    Ok(out)
}

pub fn upsert_mail_account_with_cipher(
    conn: &Connection,
    account: &MailAccountRow,
    cipher: &VaultCipher,
) -> rusqlite::Result<()> {
    ensure_mail_tables(conn)?;
    let enc_label = cipher
        .encrypt_field(
            "mail_accounts",
            &account.account_id,
            "label",
            &account.label,
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_host = cipher
        .encrypt_field("mail_accounts", &account.account_id, "host", &account.host)
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_username = cipher
        .encrypt_field(
            "mail_accounts",
            &account.account_id,
            "username",
            &account.username,
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let secret_plain = if account.save_secret {
        account.secret.as_deref().map(String::as_str)
    } else {
        None
    };
    let enc_secret = cipher
        .encrypt_opt_field(
            "mail_accounts",
            &account.account_id,
            "secret_enc",
            secret_plain,
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_mailbox = cipher
        .encrypt_field(
            "mail_accounts",
            &account.account_id,
            "mailbox",
            &account.mailbox,
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_proxy = cipher
        .encrypt_opt_field(
            "mail_accounts",
            &account.account_id,
            "proxy_url",
            account.proxy_url.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_query = cipher
        .encrypt_opt_field(
            "mail_accounts",
            &account.account_id,
            "search_query",
            account.search_query.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_summary = cipher
        .encrypt_opt_field(
            "mail_accounts",
            &account.account_id,
            "last_sync_summary",
            account.last_sync_summary.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    let enc_default_acc_label = cipher
        .encrypt_opt_field(
            "mail_accounts",
            &account.account_id,
            "default_account_label",
            account.default_account_label.as_deref(),
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;

    conn.execute(
        "INSERT INTO mail_accounts(\
            account_id, provider, label, host, port, username, secret_enc, save_secret, \
            mailbox, proxy_url, default_days, search_query, extract_pdf_attachments, \
            last_sync_at, last_sync_summary, created_at, updated_at, \
            default_account_label, enabled\
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19) \
         ON CONFLICT(account_id) DO UPDATE SET \
            provider = excluded.provider, \
            label = excluded.label, \
            host = excluded.host, \
            port = excluded.port, \
            username = excluded.username, \
            secret_enc = excluded.secret_enc, \
            save_secret = excluded.save_secret, \
            mailbox = excluded.mailbox, \
            proxy_url = excluded.proxy_url, \
            default_days = excluded.default_days, \
            search_query = excluded.search_query, \
            extract_pdf_attachments = excluded.extract_pdf_attachments, \
            last_sync_at = excluded.last_sync_at, \
            last_sync_summary = excluded.last_sync_summary, \
            updated_at = excluded.updated_at, \
            default_account_label = excluded.default_account_label, \
            enabled = excluded.enabled",
        params![
            account.account_id,
            account.provider,
            enc_label,
            enc_host,
            i64::from(account.port),
            enc_username,
            enc_secret,
            if account.save_secret { 1 } else { 0 },
            enc_mailbox,
            enc_proxy,
            i64::from(account.default_days),
            enc_query,
            if account.extract_pdf_attachments {
                1
            } else {
                0
            },
            account.last_sync_at,
            enc_summary,
            account.created_at,
            account.updated_at,
            enc_default_acc_label,
            if account.enabled { 1 } else { 0 }
        ],
    )?;
    Ok(())
}

pub fn delete_mail_account_with_cipher(
    conn: &Connection,
    account_id: &str,
    _cipher: &VaultCipher,
) -> rusqlite::Result<bool> {
    if !table_exists(conn, "mail_accounts")? {
        return Ok(false);
    }
    if table_exists(conn, "mail_sync_items")? {
        conn.execute(
            "DELETE FROM mail_sync_items WHERE account_id = ?1",
            [account_id],
        )?;
    }
    let deleted = conn.execute(
        "DELETE FROM mail_accounts WHERE account_id = ?1",
        [account_id],
    )?;
    Ok(deleted > 0)
}

pub fn list_synced_uids_with_cipher(
    conn: &Connection,
    account_id: &str,
    mailbox: &str,
    uidvalidity: u32,
    cipher: &VaultCipher,
) -> rusqlite::Result<BTreeSet<u32>> {
    if !table_exists(conn, "mail_sync_items")? {
        return Ok(BTreeSet::new());
    }
    let mailbox_hash = mail_dedup_hash(cipher, "mail_mailbox", mailbox);
    let mut stmt = conn.prepare(
        "SELECT uid FROM mail_sync_items \
         WHERE account_id = ?1 AND mailbox_hash = ?2 AND uidvalidity = ?3",
    )?;
    let mut out = BTreeSet::new();
    let rows = stmt.query_map(
        params![account_id, mailbox_hash, i64::from(uidvalidity)],
        |row| row.get::<_, i64>(0),
    )?;
    for row in rows {
        if let Ok(uid) = u32::try_from(row?) {
            out.insert(uid);
        }
    }
    Ok(out)
}

pub fn list_synced_message_id_hashes_with_cipher(
    conn: &Connection,
    account_id: &str,
    mailbox: &str,
    cipher: &VaultCipher,
) -> rusqlite::Result<BTreeSet<String>> {
    if !table_exists(conn, "mail_sync_items")? {
        return Ok(BTreeSet::new());
    }
    let mailbox_hash = mail_dedup_hash(cipher, "mail_mailbox", mailbox);
    let mut stmt = conn.prepare(
        "SELECT message_id_hash FROM mail_sync_items \
         WHERE account_id = ?1 AND mailbox_hash = ?2 AND message_id_hash IS NOT NULL",
    )?;
    let mut out = BTreeSet::new();
    let rows = stmt.query_map(params![account_id, mailbox_hash], |row| {
        row.get::<_, String>(0)
    })?;
    for row in rows {
        out.insert(row?);
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub fn record_synced_uid_with_cipher(
    conn: &Connection,
    account_id: &str,
    mailbox: &str,
    uidvalidity: u32,
    uid: u32,
    message_id: Option<&str>,
    source_id: Option<&str>,
    synced_at: i64,
    cipher: &VaultCipher,
) -> rusqlite::Result<()> {
    ensure_mail_tables(conn)?;
    let mailbox_hash = mail_dedup_hash(cipher, "mail_mailbox", mailbox);
    let message_id_hash = message_id
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(|m| mail_dedup_hash(cipher, "mail_message_id", m));
    conn.execute(
        "INSERT INTO mail_sync_items(\
            account_id, mailbox_hash, uidvalidity, uid, message_id_hash, source_id, synced_at\
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
         ON CONFLICT(account_id, mailbox_hash, uidvalidity, uid) DO UPDATE SET \
            message_id_hash = COALESCE(excluded.message_id_hash, mail_sync_items.message_id_hash), \
            source_id = COALESCE(excluded.source_id, mail_sync_items.source_id), \
            synced_at = excluded.synced_at",
        params![
            account_id,
            mailbox_hash,
            i64::from(uidvalidity),
            i64::from(uid),
            message_id_hash,
            source_id,
            synced_at
        ],
    )?;
    Ok(())
}

pub fn update_mail_account_sync_status_with_cipher(
    conn: &Connection,
    account_id: &str,
    last_sync_at: i64,
    last_sync_summary: &str,
    updated_at: i64,
    cipher: &VaultCipher,
) -> rusqlite::Result<()> {
    ensure_mail_tables(conn)?;
    let enc_summary = cipher
        .encrypt_field(
            "mail_accounts",
            account_id,
            "last_sync_summary",
            last_sync_summary,
        )
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    conn.execute(
        "UPDATE mail_accounts SET last_sync_at = ?1, last_sync_summary = ?2, updated_at = ?3 \
         WHERE account_id = ?4",
        params![last_sync_at, enc_summary, updated_at, account_id],
    )?;
    Ok(())
}

pub fn delete_subscription(conn: &Connection, subscription_id: &str) -> rusqlite::Result<bool> {
    if !table_exists(conn, "subscriptions")? {
        return Ok(false);
    }
    if table_exists(conn, "subscription_price_phases")? {
        conn.execute(
            "DELETE FROM subscription_price_phases WHERE subscription_id = ?1",
            [subscription_id],
        )?;
    }
    let n = conn.execute(
        "DELETE FROM subscriptions WHERE subscription_id = ?1",
        [subscription_id],
    )?;
    Ok(n > 0)
}

pub fn update_marker_with_cipher(
    tx: &Transaction<'_>,
    source_id: &str,
    marker: &str,
    cipher: &VaultCipher,
) -> rusqlite::Result<usize> {
    let stored = cipher
        .encrypt_field("sources", source_id, "user_marker", marker)
        .map_err(|err| cipher_tamper_sql_err(err.to_string()))?;
    tx.execute(
        "UPDATE sources SET user_marker = ?1 WHERE source_id = ?2",
        params![stored, source_id],
    )
}

/// Format 6 only: atomically deletes the specified sources and all dependent
/// facts, decisions, extraction runs/candidates, occurrences, annotations, and
/// associated idempotency commands/receipts, returning
/// `(deleted_source_count, orphaned_object_ids_to_unlink, pruned_command_ids)`.
pub fn delete_sources_atomic(
    tx: &Transaction<'_>,
    source_ids: &[String],
    cipher: &VaultCipher,
) -> rusqlite::Result<(usize, Vec<String>, Vec<String>)> {
    let mut candidate_objects: Vec<String> = Vec::new();
    let mut candidate_commands: std::collections::BTreeSet<String> =
        std::collections::BTreeSet::new();
    let target_sources: std::collections::BTreeSet<&str> =
        source_ids.iter().map(String::as_str).collect();
    let mut deleted = 0usize;

    // Collect command_ids from commands whose result_json references a deleted source
    // (catches marker commands and any command row whose dependent tables were pruned).
    if let Ok(cmds) = list_commands_with_cipher(tx, cipher) {
        for cmd in cmds {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&cmd.result_json) {
                if val
                    .get("source_id")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|sid| target_sources.contains(sid))
                {
                    candidate_commands.insert(cmd.command_id);
                }
            }
        }
    }

    let mut affected_subs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let has_ann_plan = table_exists(tx, "source_annotations")?
        && annotation_column_flags(tx).map(|(_, p)| p).unwrap_or(false);

    for sid in source_ids {
        let obj_id: Option<String> = tx
            .query_row(
                "SELECT object_id FROM sources WHERE source_id = ?1",
                [sid],
                |r| r.get(0),
            )
            .optional()?;
        let Some(obj_id) = obj_id else {
            continue;
        };
        if has_ann_plan {
            if let Ok(Some(Some(sub_id))) = tx
                .query_row(
                    "SELECT subscription_id FROM source_annotations WHERE source_id = ?1",
                    [sid],
                    |r| r.get::<_, Option<String>>(0),
                )
                .optional()
            {
                if !sub_id.is_empty() {
                    affected_subs.insert(sub_id);
                }
            }
        }
        if !candidate_objects.contains(&obj_id) {
            candidate_objects.push(obj_id);
        }

        // Collect all command_ids tied to this source before deleting dependent rows.
        {
            let mut stmt = tx.prepare("SELECT command_id FROM occurrences WHERE source_id = ?1")?;
            for cid in stmt.query_map([sid], |r| r.get::<_, String>(0))? {
                candidate_commands.insert(cid?);
            }
        }
        {
            let mut stmt = tx.prepare(
                "SELECT command_id FROM extraction_attempts \
                 WHERE run_id IN (SELECT run_id FROM extraction_runs WHERE source_id = ?1)",
            )?;
            for cid in stmt.query_map([sid], |r| r.get::<_, String>(0))? {
                candidate_commands.insert(cid?);
            }
        }
        {
            let mut stmt = tx.prepare(
                "SELECT command_id FROM decisions \
                 WHERE fact_id IN (SELECT fact_id FROM facts WHERE source_id = ?1)",
            )?;
            for cid in stmt.query_map([sid], |r| r.get::<_, String>(0))? {
                candidate_commands.insert(cid?);
            }
        }

        // Remove self-referencing undo chains leaf-first before deleting root decisions
        loop {
            let n = tx.execute(
                "DELETE FROM decisions \
                 WHERE fact_id IN (SELECT fact_id FROM facts WHERE source_id = ?1) \
                   AND target_decision_id IS NOT NULL \
                   AND decision_id NOT IN ( \
                       SELECT target_decision_id FROM decisions WHERE target_decision_id IS NOT NULL \
                   )",
                [sid],
            )?;
            if n == 0 {
                break;
            }
        }
        tx.execute(
            "DELETE FROM decisions WHERE fact_id IN (SELECT fact_id FROM facts WHERE source_id = ?1)",
            [sid],
        )?;
        tx.execute("DELETE FROM facts WHERE source_id = ?1", [sid])?;
        tx.execute(
            "DELETE FROM candidates WHERE source_version_id IN (SELECT source_version_id FROM source_versions WHERE source_id = ?1)",
            [sid],
        )?;
        tx.execute(
            "DELETE FROM extraction_attempts WHERE run_id IN (SELECT run_id FROM extraction_runs WHERE source_id = ?1)",
            [sid],
        )?;
        tx.execute("DELETE FROM extraction_runs WHERE source_id = ?1", [sid])?;
        tx.execute("DELETE FROM source_versions WHERE source_id = ?1", [sid])?;
        tx.execute("DELETE FROM occurrences WHERE source_id = ?1", [sid])?;
        if table_exists(tx, "source_annotations")? {
            tx.execute("DELETE FROM source_annotations WHERE source_id = ?1", [sid])?;
        }
        if table_exists(tx, "mail_sync_items")? {
            tx.execute("DELETE FROM mail_sync_items WHERE source_id = ?1", [sid])?;
        }
        deleted += tx.execute("DELETE FROM sources WHERE source_id = ?1", [sid])?;
    }

    if !affected_subs.is_empty() && table_exists(tx, "subscriptions")? && has_ann_plan {
        for sub_id in affected_subs {
            let remaining: i64 = tx.query_row(
                "SELECT COUNT(*) FROM source_annotations WHERE subscription_id = ?1",
                [&sub_id],
                |r| r.get(0),
            )?;
            if remaining == 0 {
                if table_exists(tx, "subscription_price_phases")? {
                    tx.execute(
                        "DELETE FROM subscription_price_phases WHERE subscription_id = ?1",
                        [&sub_id],
                    )?;
                }
                tx.execute(
                    "DELETE FROM subscriptions WHERE subscription_id = ?1",
                    [&sub_id],
                )?;
            }
        }
    }

    let has_t3 = table_exists(tx, "t3_receipts")?;
    let mut pruned_commands = Vec::new();
    for cid in candidate_commands {
        let occ_left: i64 = tx.query_row(
            "SELECT COUNT(*) FROM occurrences WHERE command_id = ?1",
            [&cid],
            |r| r.get(0),
        )?;
        let att_left: i64 = tx.query_row(
            "SELECT COUNT(*) FROM extraction_attempts WHERE command_id = ?1",
            [&cid],
            |r| r.get(0),
        )?;
        let dec_left: i64 = tx.query_row(
            "SELECT COUNT(*) FROM decisions WHERE command_id = ?1",
            [&cid],
            |r| r.get(0),
        )?;
        if occ_left == 0 && att_left == 0 && dec_left == 0 {
            if has_t3 {
                tx.execute("DELETE FROM t3_receipts WHERE command_id = ?1", [&cid])?;
            }
            tx.execute("DELETE FROM commands WHERE command_id = ?1", [&cid])?;
            pruned_commands.push(cid);
        }
    }

    let mut orphaned_objects = Vec::new();
    for obj_id in candidate_objects {
        let remaining: i64 = tx.query_row(
            "SELECT COUNT(*) FROM sources WHERE object_id = ?1",
            [&obj_id],
            |r| r.get(0),
        )?;
        if remaining == 0 {
            tx.execute("DELETE FROM objects WHERE object_id = ?1", [&obj_id])?;
            orphaned_objects.push(obj_id);
        }
    }

    Ok((deleted, orphaned_objects, pruned_commands))
}

#[cfg(test)]
mod checkpoint_contract {
    use super::{
        judge_truncate_checkpoint, read_journal_mode, read_truncate_checkpoint, CheckpointRow,
        SqlAnswer, TruncateVerdict,
    };
    use rusqlite::Connection;
    use std::fs;
    use std::path::PathBuf;

    fn row(busy: i64, log: i64, checkpointed: i64) -> CheckpointRow {
        CheckpointRow {
            busy,
            log,
            checkpointed,
        }
    }

    #[test]
    fn truncate_rows_follow_the_bundled_sqlite_contract() {
        // Static rows from sqlite 3.46 OP_Checkpoint / wal_checkpoint_v2.
        // These are not a live fault and not an injection.
        assert_eq!(
            judge_truncate_checkpoint("wal", row(0, 0, 0)),
            TruncateVerdict::Complete
        );
        assert_eq!(
            judge_truncate_checkpoint("wal", row(1, 4, 2)),
            TruncateVerdict::Busy(row(1, 4, 2))
        );
        assert_eq!(
            judge_truncate_checkpoint("wal", row(0, 4, 4)),
            TruncateVerdict::Abnormal(row(0, 4, 4))
        );
        assert_eq!(
            judge_truncate_checkpoint("delete", row(0, -1, -1)),
            TruncateVerdict::Complete
        );
        assert_eq!(
            judge_truncate_checkpoint("delete", row(0, 0, 0)),
            TruncateVerdict::Abnormal(row(0, 0, 0))
        );
        assert_eq!(
            judge_truncate_checkpoint("WAL", row(0, 0, 0)),
            TruncateVerdict::Abnormal(row(0, 0, 0))
        );
    }

    #[test]
    fn bundled_sqlite_returns_wal_truncate_zeros_and_non_wal_negatives() {
        // Live answers from the bundled library. Not a power loss and not an injection.
        let dir = std::env::temp_dir().join(format!(
            "subvault-checkpoint-contract-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let wal_path = dir.join("wal.db");
        let delete_path = dir.join("delete.db");

        let wal = Connection::open(&wal_path).unwrap();
        wal.pragma_update(None, "journal_mode", "WAL").unwrap();
        wal.busy_timeout(std::time::Duration::from_millis(0))
            .unwrap();
        match read_journal_mode(&wal) {
            SqlAnswer::Value(mode) => assert_eq!(mode, "wal"),
            other => panic!("journal_mode read was not the wal string: {other:?}"),
        }
        wal.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1);")
            .unwrap();
        match read_truncate_checkpoint(&wal) {
            SqlAnswer::Value(got) => assert_eq!(got, row(0, 0, 0)),
            other => panic!("WAL TRUNCATE did not return one complete row: {other:?}"),
        }
        wal.close().unwrap();
        assert!(
            !companion(&wal_path, "-wal"),
            "writer close left a wal file"
        );
        assert!(
            !companion(&wal_path, "-shm"),
            "writer close left an shm file"
        );

        let plain = Connection::open(&delete_path).unwrap();
        match read_journal_mode(&plain) {
            SqlAnswer::Value(mode) => assert_eq!(mode, "delete"),
            other => panic!("default journal_mode was not delete: {other:?}"),
        }
        match read_truncate_checkpoint(&plain) {
            SqlAnswer::Value(got) => assert_eq!(got, row(0, -1, -1)),
            other => panic!("non-WAL TRUNCATE did not return 0,-1,-1: {other:?}"),
        }
        plain.close().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    fn companion(db: &PathBuf, suffix: &str) -> bool {
        let mut name = db.as_os_str().to_os_string();
        name.push(suffix);
        PathBuf::from(name).exists()
    }
}
