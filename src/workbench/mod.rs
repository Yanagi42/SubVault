//! Embedded local-only graphical workbench server (`subvault-app` / `subvault app`).
//!
//! Security model:
//! - Strictly binds loopback `127.0.0.1:<port>` (never LAN/WAN).
//! - Requires a 256-bit cryptographic session token on every `/api/*` call
//!   via `X-SubVault-Token` (never in URL query strings).
//! - Verifies `Host`, `Origin`, and `Sec-Fetch-Site` headers to prevent
//!   cross-site and DNS-rebinding CSRF.
//! - Holds unlocked Format 6 `VaultCipher` strictly in process memory (`Zeroizing` DEK)
//!   and drops it immediately on lock or shutdown; passphrases never touch disk.

use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::json;
use zeroize::Zeroize;

use crate::ids;
use crate::model::{Report, EXIT_OK, EXIT_USAGE};

mod assets;
mod helpers;
mod http;
mod routes_ai;
mod routes_demo;
mod routes_evidence;
mod routes_export;
mod routes_facts;
mod routes_import;
mod routes_mail;
mod routes_manual;
mod routes_redact;
mod routes_subscriptions;
mod routes_vault;
mod snapshot;
mod state;

pub use state::{WorkbenchOptions, DEFAULT_WORKBENCH_PORT};

use self::http::{
    check_token, is_allowed_host, is_allowed_origin, read_http_request, write_http_response,
    HttpRequest, HttpResponse, REQUEST_DEADLINE,
};
use self::state::{clear_active_vault, ServerState};

const MAX_CONCURRENT_CONNS: usize = 32;

pub struct WorkbenchServer {
    addr: SocketAddr,
    token: String,
    state: Arc<ServerState>,
    handle: Option<JoinHandle<()>>,
}

impl WorkbenchServer {
    pub fn start(opts: WorkbenchOptions) -> io::Result<Self> {
        let listener = match TcpListener::bind(("127.0.0.1", opts.port)) {
            Ok(l) => l,
            Err(err)
                if opts.port == DEFAULT_WORKBENCH_PORT
                    && matches!(
                        err.kind(),
                        io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
                    ) =>
            {
                TcpListener::bind(("127.0.0.1", 0))?
            }
            Err(err) => return Err(err),
        };
        let addr = listener.local_addr()?;
        listener.set_nonblocking(true)?;

        let mut token_bytes = [0u8; 32];
        crate::platform::fill_random(&mut token_bytes)?;
        let token = ids::hex_encode(&token_bytes);

        let state = Arc::new(ServerState {
            port: addr.port(),
            token: token.clone(),
            initial_vault: opts.initial_vault,
            active: Mutex::new(None),
            shutdown: AtomicBool::new(false),
            in_flight: AtomicUsize::new(0),
        });

        let thread_state = Arc::clone(&state);
        let handle = thread::spawn(move || {
            serve_loop(listener, thread_state);
        });

        Ok(Self {
            addr,
            token,
            state,
            handle: Some(handle),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn url(&self) -> String {
        format!(
            "http://127.0.0.1:{}/#token={}",
            self.addr.port(),
            self.token
        )
    }

    pub fn wait(mut self) {
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }

    pub fn is_shutdown(&self) -> bool {
        self.state.shutdown.load(Ordering::SeqCst)
    }

    pub fn request_shutdown(&self) {
        if !self.state.shutdown.swap(true, Ordering::SeqCst) {
            clear_active_vault(&self.state);
        }
    }

    pub fn stop(mut self) {
        self.request_shutdown();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WorkbenchServer {
    fn drop(&mut self) {
        self.request_shutdown();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

pub fn run_standalone(opts: WorkbenchOptions) -> io::Result<()> {
    let open = opts.open_browser;
    let server = WorkbenchServer::start(opts)?;
    let url = server.url();
    println!("SubVault 本地工作台已启动（仅限本机访问，不联网）：");
    println!("  {url}");
    println!("关闭工作台请在页面左上角点击账本名称 → 「退出 SubVault」，或在此窗口按 Ctrl+C。");
    if open {
        open_in_browser(&url);
    }
    server.wait();
    println!("SubVault 已安全锁定并退出。");
    Ok(())
}

pub fn run_cli_app(opts: WorkbenchOptions) -> Report {
    match run_standalone(opts) {
        Ok(()) => Report {
            code: EXIT_OK,
            body: json!({
                "program": "subvault",
                "outcome": "WorkbenchStopped",
                "new_effect": false
            }),
        },
        Err(err) => Report {
            code: EXIT_USAGE,
            body: json!({
                "program": "subvault",
                "outcome": "WorkbenchError",
                "os_error": err.to_string(),
                "new_effect": false
            }),
        },
    }
}

fn open_in_browser(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
}

struct ConnSlot {
    state: Arc<ServerState>,
}

impl Drop for ConnSlot {
    fn drop(&mut self) {
        self.state.in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

fn serve_loop(listener: TcpListener, state: Arc<ServerState>) {
    while !state.shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((mut stream, _peer)) => {
                if state.shutdown.load(Ordering::SeqCst) {
                    break;
                }
                let prev = state.in_flight.fetch_add(1, Ordering::SeqCst);
                if prev >= MAX_CONCURRENT_CONNS {
                    state.in_flight.fetch_sub(1, Ordering::SeqCst);
                    let _ = write_http_response(
                        &mut stream,
                        HttpResponse::error(503, "server_busy", "请求过于频繁，请稍后重试"),
                    );
                    continue;
                }
                let slot = ConnSlot {
                    state: Arc::clone(&state),
                };
                let _ = thread::Builder::new().spawn(move || {
                    let _slot = slot;
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(REQUEST_DEADLINE));
                    let _ = stream.set_write_timeout(Some(REQUEST_DEADLINE));
                    handle_connection(stream, &_slot.state);
                });
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(25));
            }
        }
    }
}

fn handle_connection(mut stream: TcpStream, state: &ServerState) {
    let mut req = match read_http_request(&mut stream) {
        Ok(Some(req)) => req,
        Ok(None) => return,
        Err(resp) => {
            let _ = write_http_response(&mut stream, resp);
            return;
        }
    };

    let host_ok = req
        .headers
        .get("host")
        .is_some_and(|h| is_allowed_host(h, state.port));
    if !host_ok {
        req.body.zeroize();
        let _ = write_http_response(
            &mut stream,
            HttpResponse::error(403, "host_forbidden", "仅允许通过本机回环地址访问"),
        );
        return;
    }

    if let Some(origin) = req.headers.get("origin") {
        if !is_allowed_origin(origin, state.port) {
            req.body.zeroize();
            let _ = write_http_response(
                &mut stream,
                HttpResponse::error(403, "origin_forbidden", "拒绝来自外部页面的访问"),
            );
            return;
        }
    }

    if req.path.starts_with("/api/") {
        if let Some(site) = req.headers.get("sec-fetch-site") {
            let lower = site.trim().to_ascii_lowercase();
            if lower != "same-origin" && lower != "none" {
                req.body.zeroize();
                let _ = write_http_response(
                    &mut stream,
                    HttpResponse::error(403, "fetch_site_forbidden", "拒绝跨站请求"),
                );
                return;
            }
        }
    }

    let resp = dispatch(&req, state);
    req.body.zeroize();
    let _ = write_http_response(&mut stream, resp);
}

fn dispatch(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    // Public static UI shell (never contains user data; APIs require session token)
    if req.method == "GET" {
        if let Some((content_type, body)) = assets::lookup_static(&req.path) {
            return HttpResponse::ok_bytes(content_type, body.to_vec());
        }
    }

    if !req.path.starts_with("/api/") {
        return HttpResponse::error(404, "not_found", "未找到页面");
    }

    if !check_token(req, &state.token) {
        return HttpResponse::error(
            401,
            "unauthorized",
            "本地会话凭证无效，请通过启动后的本地链接访问",
        );
    }

    // Dynamic source preview routes: `/api/sources/<id>/raw` and `/api/sources/<id>/text`
    if req.method == "GET" && req.path.starts_with("/api/sources/") {
        let rest = &req.path["/api/sources/".len()..];
        if let Some(source_id) = rest.strip_suffix("/raw") {
            return routes_evidence::api_source_raw(req, state, source_id);
        }
        if let Some(source_id) = rest.strip_suffix("/text") {
            return routes_evidence::api_source_text(state, source_id);
        }
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/bootstrap") => routes_vault::api_bootstrap(state),
        ("POST", "/api/pick-folder") => routes_vault::api_pick_folder(req),
        ("POST", "/api/vault/init") => routes_vault::api_vault_init(req, state),
        ("POST", "/api/vault/unlock") => routes_vault::api_vault_unlock(req, state),
        ("POST", "/api/vault/lock") => routes_vault::api_vault_lock(state),
        ("POST", "/api/vault/rotate-passphrase") => routes_vault::api_rotate_passphrase(req, state),
        ("GET", "/api/workspace") => snapshot::api_workspace(req, state),
        ("GET", "/api/preferences") => routes_vault::api_preferences_get(state),
        ("POST", "/api/preferences") => routes_vault::api_preferences_save(req, state),
        ("GET", "/api/ai/config") => routes_ai::api_ai_config_get(state),
        ("POST", "/api/ai/config") => routes_ai::api_ai_config_save(req, state),
        ("POST", "/api/ai/test") => routes_ai::api_ai_test(req, state),
        ("POST", "/api/sources/ai-extract") => routes_ai::api_source_ai_extract(req, state),
        ("POST", "/api/subscriptions/save") => {
            routes_subscriptions::api_subscription_save(req, state)
        }
        ("POST", "/api/subscriptions/status") => {
            routes_subscriptions::api_subscription_status(req, state)
        }
        ("POST", "/api/import") => routes_import::api_import_file(req, state),
        ("POST", "/api/import-demo-pack") => routes_demo::api_import_demo_pack(req, state),
        ("POST", "/api/clear-demo-pack") => routes_demo::api_clear_demo_pack(req, state),
        ("POST", "/api/manual-entry") => routes_manual::api_manual_entry(req, state),
        ("POST", "/api/csv/promote") => routes_import::api_csv_promote(req, state),
        ("POST", "/api/sources/save") => routes_facts::api_source_save(req, state),
        ("POST", "/api/sources/reextract") => routes_facts::api_source_reextract(req, state),
        ("POST", "/api/sources/reimburse") => routes_facts::api_source_reimburse(req, state),
        ("POST", "/api/sources/delete") => routes_facts::api_source_delete(req, state),
        ("POST", "/api/facts/undo") => routes_facts::api_fact_undo(req, state),
        ("POST", "/api/sources/redact") => routes_redact::api_source_redact(req, state),
        ("GET", "/api/export/csv") => routes_export::api_export_csv(state),
        ("GET", "/api/export/zip") => routes_export::api_export_zip(req, state),
        ("POST", "/api/export/package") => routes_export::api_export_package(req, state),
        ("POST", "/api/verify-package") => routes_export::api_verify_package(req),
        ("GET", "/api/mail/accounts") => routes_mail::api_mail_accounts(state),
        ("POST", "/api/mail/accounts/save") => routes_mail::api_mail_account_save(req, state),
        ("POST", "/api/mail/accounts/delete") => routes_mail::api_mail_account_delete(req, state),
        ("POST", "/api/mail/test") => routes_mail::api_mail_test(req, state),
        ("POST", "/api/mail/preview") => routes_mail::api_mail_preview(req, state),
        ("POST", "/api/mail/sync") => routes_mail::api_mail_sync(req, state),
        ("POST", "/api/shutdown") => {
            clear_active_vault(state);
            state.shutdown.store(true, Ordering::SeqCst);
            HttpResponse::json(200, json!({ "ok": true, "message": "已安全锁定并退出" }))
        }
        _ => HttpResponse::error(404, "not_found", "未知接口"),
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod wave2b_workbench_tests;
