#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod webview2_shim;
mod win32;

use std::cell::RefCell;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::exit;
use std::rc::Rc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use subvault::workbench::{WorkbenchOptions, WorkbenchServer, DEFAULT_WORKBENCH_PORT};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
#[cfg(windows)]
use tao::platform::windows::WindowBuilderExtWindows;
use tao::window::{Icon, Theme, WindowBuilder};
#[cfg(windows)]
use wry::WebViewExtWindows;
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

const WINDOW_TITLE: &str = "SubVault — 本地订阅与账单金库";
const ICON_64_RGBA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_64.rgba"));
const ICON_64_DIM: u32 = 64;

/// Injects lightweight desktop integration into the embedded workbench page:
/// 1. Synchronizes the Windows native titlebar light/dark theme with SubVault's `data-theme`.
/// 2. Exposes a minimal toast helper so completed downloads show a clickable "打开所在文件夹" prompt.
const DESKTOP_INIT_SCRIPT: &str = r#"
(() => {
  if (window.__subvaultDesktopBridgeInstalled) return;
  window.__subvaultDesktopBridgeInstalled = true;

  const post = (msg) => {
    try {
      if (window.ipc && typeof window.ipc.postMessage === "function") {
        window.ipc.postMessage(String(msg));
      }
    } catch (_) {}
  };

  const syncTheme = () => {
    const t = document.documentElement.getAttribute("data-theme") || "gallery";
    post("theme:" + t);
  };

  if (document.documentElement) {
    syncTheme();
    const obs = new MutationObserver(syncTheme);
    obs.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  }
  window.addEventListener("DOMContentLoaded", syncTheme, { once: true });

  let desktopToastTimer = null;
  window.__subvaultDesktopNotifyDownload = (filename, ok) => {
    const el = document.getElementById("toast");
    const msgEl = document.getElementById("toast-msg");
    if (!el || !msgEl) return;
    msgEl.textContent = "";
    if (!ok) {
      msgEl.textContent = "文件导出未能完成，请重试";
      el.className = "toast toast-error";
    } else {
      const span = document.createElement("span");
      span.textContent = "已保存到下载：" + filename + " ";
      const btn = document.createElement("button");
      btn.type = "button";
      btn.textContent = "打开所在文件夹";
      btn.style.cssText =
        "margin-left:8px;padding:2px 8px;border-radius:6px;border:1px solid rgba(255,255,255,0.32);" +
        "background:rgba(255,255,255,0.14);color:inherit;font:inherit;font-size:12px;cursor:pointer;";
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        post("reveal-last-download");
      });
      msgEl.appendChild(span);
      msgEl.appendChild(btn);
      el.className = "toast toast-ok";
    }
    el.classList.remove("hidden");
    void el.offsetWidth;
    el.classList.add("toast-anim");
    clearTimeout(desktopToastTimer);
    desktopToastTimer = setTimeout(() => el.classList.add("hidden"), 6500);
  };
})();
"#;

#[derive(Debug)]
enum AppEvent {
    ServerShutdown,
    SyncTheme(String),
    DownloadCompleted { path: Option<PathBuf>, success: bool },
    RevealLastDownload,
}

struct CliConfig {
    port: u16,
    initial_vault: Option<PathBuf>,
    self_test: bool,
}

fn parse_args() -> Result<CliConfig, i32> {
    let mut port: u16 = DEFAULT_WORKBENCH_PORT;
    let mut initial_vault: Option<PathBuf> = None;
    let mut self_test = false;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("错误：--port 缺少端口号参数（示例：--port 18421）");
                    return Err(2);
                };
                match val.parse::<u16>() {
                    Ok(p) => port = p,
                    Err(_) => {
                        eprintln!("错误：无效的端口号 `{val}`，请输入 0–65535 的整数");
                        return Err(2);
                    }
                }
                i += 2;
            }
            "--vault" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("错误：--vault 缺少账本路径参数");
                    return Err(2);
                };
                initial_vault = Some(PathBuf::from(val));
                i += 2;
            }
            "--self-test" => {
                self_test = true;
                i += 1;
            }
            "-V" | "--version" => {
                println!(
                    "SubVault Desktop {} ({})",
                    env!("CARGO_PKG_VERSION"),
                    env!("SUBVAULT_GIT_SHA")
                );
                return Err(0);
            }
            "-h" | "--help" => {
                println!(
                    "SubVault 本地订阅与账单金库（Windows 桌面版）\n\n用法:\n  SubVault.exe [--vault 路径] [--port 端口] [--self-test] [--version]"
                );
                return Err(0);
            }
            other => {
                eprintln!("错误：未知参数 `{other}`。运行 `SubVault.exe --help` 查看用法。");
                return Err(2);
            }
        }
    }

    Ok(CliConfig {
        port,
        initial_vault,
        self_test,
    })
}

fn webview2_data_dir() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("SubVault").join("WebView2");
    fs::create_dir_all(&dir)
        .map_err(|e| format!("无法创建 WebView2 数据目录 {}: {e}", dir.display()))?;
    Ok(dir)
}

fn load_app_icon() -> Option<Icon> {
    Icon::from_rgba(ICON_64_RGBA.to_vec(), ICON_64_DIM, ICON_64_DIM).ok()
}

fn run_self_test() -> Result<(), String> {
    #[cfg(all(windows, not(target_env = "msvc")))]
    webview2_shim::ensure_loaded()?;

    let wv_version = wry::webview_version()
        .map_err(|e| format!("未检测到可用的 Microsoft Edge WebView2 Runtime: {e}"))?;

    let data_dir = webview2_data_dir()?;
    if !data_dir.is_dir() {
        return Err(format!("WebView2 数据目录不可用: {}", data_dir.display()));
    }

    let server = WorkbenchServer::start(WorkbenchOptions {
        port: 0,
        open_browser: false,
        initial_vault: None,
    })
    .map_err(|e| format!("本地加密工作台服务启动失败: {e}"))?;

    let addr = server.addr();
    let token = server.token().to_string();

    let mut stream = TcpStream::connect(addr)
        .map_err(|e| format!("连接本地工作台 {addr} 失败: {e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    let req = format!(
        "GET /api/bootstrap HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-SubVault-Token: {token}\r\nConnection: close\r\n\r\n",
        addr.port()
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("发送自检请求失败: {e}"))?;
    let mut resp = String::new();
    stream
        .read_to_string(&mut resp)
        .map_err(|e| format!("读取自检响应失败: {e}"))?;

    server.stop();

    if !resp.starts_with("HTTP/1.1 200 OK") || !resp.contains("\"default_vault_path\"") {
        return Err(format!("自检 /api/bootstrap 响应异常: {}", resp.lines().next().unwrap_or("")));
    }

    println!(
        "SubVault Desktop self-test OK (version={}, git={}, webview2={}, data_dir={})",
        env!("CARGO_PKG_VERSION"),
        env!("SUBVAULT_GIT_SHA"),
        wv_version,
        data_dir.display()
    );
    Ok(())
}

fn report_fatal(msg: &str) -> ! {
    eprintln!("SubVault 启动失败: {msg}");
    #[cfg(windows)]
    win32::show_error_dialog("SubVault 启动失败", msg);
    exit(1);
}

fn main() {
    let cfg = match parse_args() {
        Ok(c) => c,
        Err(code) => exit(code),
    };

    if cfg.self_test {
        if let Err(err) = run_self_test() {
            eprintln!("SubVault Desktop self-test FAILED: {err}");
            exit(1);
        }
        exit(0);
    }

    #[cfg(windows)]
    let _single_instance = match win32::SingleInstanceGuard::acquire(WINDOW_TITLE) {
        Ok(Some(guard)) => guard,
        Ok(None) => exit(0),
        Err(err) => report_fatal(&err),
    };

    #[cfg(all(windows, not(target_env = "msvc")))]
    if let Err(err) = webview2_shim::ensure_loaded() {
        report_fatal(&err);
    }

    if let Err(err) = wry::webview_version() {
        report_fatal(&format!(
            "未检测到 Microsoft Edge WebView2 Runtime（{err}）。\n\n请先安装系统自带的 WebView2 Runtime 后再启动 SubVault。"
        ));
    }

    let data_dir = match webview2_data_dir() {
        Ok(dir) => dir,
        Err(err) => report_fatal(&err),
    };

    let server = match WorkbenchServer::start(WorkbenchOptions {
        port: cfg.port,
        open_browser: false,
        initial_vault: cfg.initial_vault,
    }) {
        Ok(s) => Arc::new(s),
        Err(err) => report_fatal(&format!("无法启动本地加密工作台服务：{err}")),
    };

    let origin = format!("http://127.0.0.1:{}", server.addr().port());
    let launch_url = server.url();

    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    // Watch for in-page "退出 SubVault" (/api/shutdown) using a Weak ref so it never delays drop.
    let watcher_server = Arc::downgrade(&server);
    let watcher_proxy = proxy.clone();
    thread::spawn(move || loop {
        let Some(srv) = watcher_server.upgrade() else {
            break;
        };
        if srv.is_shutdown() {
            drop(srv);
            // Brief flush window for the /api/shutdown HTTP response before closing the window.
            thread::sleep(Duration::from_millis(50));
            let _ = watcher_proxy.send_event(AppEvent::ServerShutdown);
            break;
        }
        drop(srv);
        thread::sleep(Duration::from_millis(40));
    });

    let icon = load_app_icon();
    let mut window_builder = WindowBuilder::new()
        .with_title(WINDOW_TITLE)
        .with_inner_size(LogicalSize::new(1360.0_f64, 880.0_f64))
        .with_min_inner_size(LogicalSize::new(960.0_f64, 640.0_f64))
        .with_window_icon(icon.clone())
        .with_visible(false);

    #[cfg(windows)]
    {
        window_builder = window_builder.with_taskbar_icon(icon);
    }

    let window = match window_builder.build(&event_loop) {
        Ok(w) => w,
        Err(err) => {
            server.request_shutdown();
            report_fatal(&format!("无法创建桌面窗口：{err}"));
        }
    };

    // Fit and center window on the primary monitor so smaller laptop displays never clip.
    if let Some(monitor) = window.current_monitor().or_else(|| window.primary_monitor()) {
        let scale = monitor.scale_factor().max(1.0);
        let mon_size = monitor.size().to_logical::<f64>(scale);
        let mon_pos = monitor.position().to_logical::<f64>(scale);
        let w = (mon_size.width - 80.0).clamp(960.0, 1360.0);
        let h = (mon_size.height - 96.0).clamp(640.0, 880.0);
        window.set_inner_size(LogicalSize::new(w, h));
        let x = mon_pos.x + ((mon_size.width - w) / 2.0).max(0.0);
        let y = mon_pos.y + ((mon_size.height - h) / 2.0).max(0.0);
        window.set_outer_position(LogicalPosition::new(x, y));
    }

    let mut web_context = WebContext::new(Some(data_dir));
    let allowed_origin = origin.clone();
    let ipc_proxy = proxy.clone();
    let dl_proxy = proxy.clone();

    let webview_res = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_url(&launch_url)
        // Matches SubVault's default Daylight Folio `--canvas: #f5f5f2` to avoid white flash.
        .with_background_color((0xf5, 0xf5, 0xf2, 0xff))
        .with_devtools(cfg!(debug_assertions))
        .with_initialization_script(DESKTOP_INIT_SCRIPT)
        .with_ipc_handler(move |req| {
            let body = req.body().as_str();
            if let Some(theme) = body.strip_prefix("theme:") {
                if matches!(theme, "gallery" | "paper" | "night") {
                    let _ = ipc_proxy.send_event(AppEvent::SyncTheme(theme.to_string()));
                }
            } else if body == "reveal-last-download" {
                let _ = ipc_proxy.send_event(AppEvent::RevealLastDownload);
            }
        })
        .with_navigation_handler(move |url| {
            let is_local = url == allowed_origin
                || url.starts_with(&format!("{allowed_origin}/"))
                || url.starts_with(&format!("{allowed_origin}#"))
                || url.starts_with("blob:")
                || url.starts_with("data:")
                || url.starts_with("about:");
            if is_local {
                true
            } else {
                #[cfg(windows)]
                win32::open_external_url(&url);
                false
            }
        })
        .with_new_window_req_handler(|url, _features| {
            #[cfg(windows)]
            win32::open_external_url(&url);
            NewWindowResponse::Deny
        })
        .with_download_started_handler(|_uri, _path| true)
        .with_download_completed_handler(move |_uri, path, success| {
            let _ = dl_proxy.send_event(AppEvent::DownloadCompleted { path, success });
        })
        .build(&window);

    let webview = match webview_res {
        Ok(wv) => wv,
        Err(err) => {
            server.request_shutdown();
            report_fatal(&format!("无法初始化 WebView2 视图：{err}"));
        }
    };

    window.set_visible(true);
    window.set_focus();

    let last_download: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
    let server_slot = RefCell::new(Some(server));
    let webview_slot = RefCell::new(Some(webview));
    #[cfg(windows)]
    let single_instance_slot = RefCell::new(Some(_single_instance));

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                // Hide window immediately (<1ms) so closing feels instant while WebView2 & server tear down.
                window.set_visible(false);
                if let Some(srv) = server_slot.borrow().as_ref() {
                    srv.request_shutdown();
                }
                *webview_slot.borrow_mut() = None;
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(AppEvent::ServerShutdown) => {
                window.set_visible(false);
                if let Some(srv) = server_slot.borrow().as_ref() {
                    srv.request_shutdown();
                }
                *webview_slot.borrow_mut() = None;
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(AppEvent::SyncTheme(theme)) => {
                let is_dark = theme == "night";
                window.set_theme(Some(if is_dark { Theme::Dark } else { Theme::Light }));
                if let Some(wv) = webview_slot.borrow().as_ref() {
                    let _ = wv.set_theme(if is_dark {
                        wry::Theme::Dark
                    } else {
                        wry::Theme::Light
                    });
                    let bg = match theme.as_str() {
                        "night" => (0x0e, 0x10, 0x15, 0xff),
                        "paper" => (0xf8, 0xf4, 0xed, 0xff),
                        _ => (0xf5, 0xf5, 0xf2, 0xff),
                    };
                    let _ = wv.set_background_color(bg);
                }
            }
            Event::UserEvent(AppEvent::DownloadCompleted { path, success }) => {
                if success {
                    if let Some(p) = path.as_ref() {
                        *last_download.borrow_mut() = Some(p.clone());
                    }
                }
                let display_name = path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "导出文件".to_string());
                let escaped = display_name
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('\n', " ")
                    .replace('\r', " ");
                let script = format!(
                    "window.__subvaultDesktopNotifyDownload && window.__subvaultDesktopNotifyDownload(\"{escaped}\", {});",
                    if success { "true" } else { "false" }
                );
                if let Some(wv) = webview_slot.borrow().as_ref() {
                    let _ = wv.evaluate_script(&script);
                }
            }
            Event::UserEvent(AppEvent::RevealLastDownload) => {
                #[cfg(windows)]
                if let Some(p) = last_download.borrow().as_ref() {
                    win32::reveal_in_explorer(p);
                }
            }
            Event::LoopDestroyed => {
                *webview_slot.borrow_mut() = None;
                if let Some(srv) = server_slot.borrow_mut().take() {
                    srv.request_shutdown();
                }
                #[cfg(windows)]
                {
                    *single_instance_slot.borrow_mut() = None;
                }
            }
            _ => {}
        }
    });
}
