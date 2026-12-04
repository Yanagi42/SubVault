use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::crypto::{AuthInput, ProtectionMode, VaultCipher};
use crate::model::{PRODUCTION_BANNER_FILE, PRODUCTION_BANNER_OS_DISK, PRODUCTION_BANNER_PASSPHRASE};

use super::http::HttpResponse;

/// Fixed loopback port used by default so browser password managers and
/// local preferences (theme, etc.) persist across restarts on a stable origin.
pub const DEFAULT_WORKBENCH_PORT: u16 = 18421;

#[derive(Clone, Debug)]
pub struct WorkbenchOptions {
    pub port: u16,
    pub open_browser: bool,
    pub initial_vault: Option<PathBuf>,
}

pub(super) struct ActiveVault {
    pub(super) path: PathBuf,
    pub(super) vault_id: String,
    pub(super) vault_format: i64,
    pub(super) protection: Option<ProtectionMode>,
    pub(super) cipher: VaultCipher,
    /// Serializes engine operations on this vault inside the workbench process so
    /// concurrent browser requests (e.g. `/raw` + `/text` when opening the drawer)
    /// queue cleanly instead of colliding on the OS single-writer `VaultLock`.
    pub(super) op_lock: Mutex<()>,
}

impl ActiveVault {
    pub(super) fn auth(&self) -> AuthInput {
        AuthInput::from_cipher(self.cipher.clone())
    }
}

pub(super) struct ServerState {
    pub(super) port: u16,
    pub(super) token: String,
    pub(super) initial_vault: Option<PathBuf>,
    pub(super) active: Mutex<Option<Arc<ActiveVault>>>,
    pub(super) shutdown: AtomicBool,
    pub(super) in_flight: AtomicUsize,
}

pub(super) fn clear_active_vault(state: &ServerState) {
    let mut guard = state
        .active
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = None;
}

pub(super) fn set_active_vault(state: &ServerState, vault: ActiveVault) {
    let mut guard = state
        .active
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = Some(Arc::new(vault));
}

pub(super) fn get_active_vault(state: &ServerState) -> Result<Arc<ActiveVault>, HttpResponse> {
    let guard = match state.active.lock() {
        Ok(g) => g,
        Err(_) => return Err(HttpResponse::error(500, "lock_poisoned", "内部状态异常")),
    };
    guard
        .as_ref()
        .map(Arc::clone)
        .ok_or_else(|| HttpResponse::error(423, "vault_locked", "请先解锁或创建一个本地账本"))
}

pub(super) fn with_active<F>(state: &ServerState, f: F) -> HttpResponse
where
    F: FnOnce(&ActiveVault) -> HttpResponse,
{
    let active = match get_active_vault(state) {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let _op_guard = active
        .op_lock
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    f(&active)
}

// --- Recent Vaults & Default Path Helpers ---

pub(super) fn default_vault_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            return PathBuf::from(profile)
                .join("Documents")
                .join("SubVault")
                .join("我的订阅账本");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join("Documents")
            .join("SubVault")
            .join("my-vault");
    }
    PathBuf::from("SubVault-Vault")
}

fn recent_store_path() -> Option<PathBuf> {
    if std::env::var("SUBVAULT_NO_RECENT").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
    {
        return None;
    }
    if let Ok(dir) = std::env::var("SUBVAULT_CONFIG_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join("recent_vaults.json"));
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return Some(
                PathBuf::from(appdata)
                    .join("SubVault")
                    .join("recent_vaults.json"),
            );
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return Some(
            PathBuf::from(home)
                .join(".config")
                .join("subvault")
                .join("recent_vaults.json"),
        );
    }
    None
}

pub(super) fn load_recent_vaults() -> Vec<String> {
    let Some(path) = recent_store_path() else {
        return Vec::new();
    };
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<String>>(&text).unwrap_or_default()
}

pub(super) fn remember_recent_vault(vault_path: &Path) {
    let Some(store_path) = recent_store_path() else {
        return;
    };
    let canonical_str = vault_path.display().to_string();
    let mut list = load_recent_vaults();
    list.retain(|item| item != &canonical_str);
    list.insert(0, canonical_str);
    list.truncate(8);
    if let Ok(bytes) = serde_json::to_vec_pretty(&list) {
        let _ = crate::fsutil::atomic_write(&store_path, &bytes);
    }
}

pub(super) fn probe_vault_info(path: &Path) -> Value {
    let banner_path = path.join(PRODUCTION_BANNER_FILE);
    let exists = path.is_dir() && path.join("vault.db").is_file();
    let protection = if let Ok(text) = fs::read_to_string(&banner_path) {
        if text == PRODUCTION_BANNER_PASSPHRASE {
            Some("passphrase_aead_v1")
        } else if text == PRODUCTION_BANNER_OS_DISK {
            Some("os_disk_assumed")
        } else {
            None
        }
    } else {
        None
    };
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("本地账本")
        .to_string();
    json!({
        "name": name,
        "path": path.display().to_string(),
        "exists": exists,
        "protection": protection,
        "needs_passphrase": protection == Some("passphrase_aead_v1"),
    })
}
