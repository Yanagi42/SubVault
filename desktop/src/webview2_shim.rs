//! Single-file WebView2Loader shim for Windows GNU builds.
//!
//! `webview2-com-sys` dynamically links `WebView2Loader.dll` when `target_env != "msvc"`.
//! By exporting both the functions and their `__imp_*` import pointers from the main
//! executable, the linker resolves all WebView2Loader symbols statically without adding
//! `WebView2Loader.dll` to the PE import table. At runtime, the embedded official
//! `WebView2Loader.dll` is materialized once under `%LOCALAPPDATA%\SubVault\runtime\`
//! and loaded via `LoadLibraryW`.

#![cfg(all(windows, not(target_env = "msvc")))]

use std::ffi::c_void;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{E_FAIL, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

const EMBEDDED_DLL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/WebView2Loader.dll"));

type FnCompareBrowserVersions = unsafe extern "system" fn(*const u16, *const u16, *mut i32) -> i32;
type FnCreateEnv = unsafe extern "system" fn(*mut c_void) -> i32;
type FnCreateEnvWithOptions =
    unsafe extern "system" fn(*const u16, *const u16, *mut c_void, *mut c_void) -> i32;
type FnGetVersionString = unsafe extern "system" fn(*const u16, *mut *mut u16) -> i32;
type FnGetVersionStringWithOptions =
    unsafe extern "system" fn(*const u16, *mut c_void, *mut *mut u16) -> i32;

struct LoaderFns {
    compare: FnCompareBrowserVersions,
    create_env: FnCreateEnv,
    create_env_with_options: FnCreateEnvWithOptions,
    get_version: FnGetVersionString,
    get_version_with_options: FnGetVersionStringWithOptions,
}

static LOADER: OnceLock<Result<LoaderFns, String>> = OnceLock::new();

pub fn ensure_loaded() -> Result<(), String> {
    match LOADER.get_or_init(load_embedded_dll) {
        Ok(_) => Ok(()),
        Err(msg) => Err(msg.clone()),
    }
}

fn runtime_dll_path() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("SubVault").join("runtime");
    fs::create_dir_all(&dir)
        .map_err(|e| format!("无法创建 WebView2 运行目录 {}: {e}", dir.display()))?;

    // Derive a deterministic filename from byte length + FNV-1a 64-bit fingerprint so
    // upgrading WebView2Loader.dll never collides with an older locked DLL in use.
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in EMBEDDED_DLL {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    Ok(dir.join(format!("WebView2Loader-{:016x}.dll", hash)))
}

fn materialize_dll(path: &Path) -> Result<(), String> {
    if let Ok(meta) = fs::metadata(path) {
        if meta.is_file() && meta.len() == EMBEDDED_DLL.len() as u64 {
            return Ok(());
        }
    }
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&tmp, EMBEDDED_DLL)
        .map_err(|e| format!("无法写入内置 WebView2Loader.dll: {e}"))?;
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = fs::remove_file(&tmp);
            if path.is_file()
                && fs::metadata(path)
                    .map(|m| m.len() == EMBEDDED_DLL.len() as u64)
                    .unwrap_or(false)
            {
                Ok(())
            } else {
                Err(format!(
                    "无法部署 WebView2Loader.dll 到 {}: {err}",
                    path.display()
                ))
            }
        }
    }
}

fn load_symbol<T: Copy>(module: HMODULE, name: &[u8]) -> Result<T, String> {
    let proc = unsafe { GetProcAddress(module, name.as_ptr()) };
    match proc {
        Some(f) => Ok(unsafe { std::mem::transmute_copy(&f) }),
        None => Err(format!(
            "WebView2Loader.dll 缺少导出符号 {}",
            String::from_utf8_lossy(name)
        )),
    }
}

fn load_embedded_dll() -> Result<LoaderFns, String> {
    let dll_path = runtime_dll_path()?;
    materialize_dll(&dll_path)?;

    let wide: Vec<u16> = dll_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let module = unsafe { LoadLibraryW(wide.as_ptr()) };
    if module.is_null() {
        return Err(format!(
            "LoadLibraryW 加载 {} 失败: {}",
            dll_path.display(),
            std::io::Error::last_os_error()
        ));
    }

    Ok(LoaderFns {
        compare: load_symbol(module, b"CompareBrowserVersions\0")?,
        create_env: load_symbol(module, b"CreateCoreWebView2Environment\0")?,
        create_env_with_options: load_symbol(
            module,
            b"CreateCoreWebView2EnvironmentWithOptions\0",
        )?,
        get_version: load_symbol(module, b"GetAvailableCoreWebView2BrowserVersionString\0")?,
        get_version_with_options: load_symbol(
            module,
            b"GetAvailableCoreWebView2BrowserVersionStringWithOptions\0",
        )?,
    })
}

fn fns() -> Option<&'static LoaderFns> {
    LOADER.get_or_init(load_embedded_dll).as_ref().ok()
}

#[no_mangle]
pub unsafe extern "system" fn CompareBrowserVersions(
    version1: *const u16,
    version2: *const u16,
    result: *mut i32,
) -> i32 {
    match fns() {
        Some(f) => (f.compare)(version1, version2, result),
        None => E_FAIL,
    }
}

#[no_mangle]
pub unsafe extern "system" fn CreateCoreWebView2Environment(
    environment_created_handler: *mut c_void,
) -> i32 {
    match fns() {
        Some(f) => (f.create_env)(environment_created_handler),
        None => E_FAIL,
    }
}

#[no_mangle]
pub unsafe extern "system" fn CreateCoreWebView2EnvironmentWithOptions(
    browser_executable_folder: *const u16,
    user_data_folder: *const u16,
    environment_options: *mut c_void,
    environment_created_handler: *mut c_void,
) -> i32 {
    match fns() {
        Some(f) => (f.create_env_with_options)(
            browser_executable_folder,
            user_data_folder,
            environment_options,
            environment_created_handler,
        ),
        None => E_FAIL,
    }
}

#[no_mangle]
pub unsafe extern "system" fn GetAvailableCoreWebView2BrowserVersionString(
    browser_executable_folder: *const u16,
    version_info: *mut *mut u16,
) -> i32 {
    match fns() {
        Some(f) => (f.get_version)(browser_executable_folder, version_info),
        None => E_FAIL,
    }
}

#[no_mangle]
pub unsafe extern "system" fn GetAvailableCoreWebView2BrowserVersionStringWithOptions(
    browser_executable_folder: *const u16,
    environment_options: *mut c_void,
    version_info: *mut *mut u16,
) -> i32 {
    match fns() {
        Some(f) => (f.get_version_with_options)(
            browser_executable_folder,
            environment_options,
            version_info,
        ),
        None => E_FAIL,
    }
}

#[export_name = "__imp_CompareBrowserVersions"]
#[used]
pub static IMP_COMPARE_BROWSER_VERSIONS: FnCompareBrowserVersions = CompareBrowserVersions;

#[export_name = "__imp_CreateCoreWebView2Environment"]
#[used]
pub static IMP_CREATE_CORE_WEBVIEW2_ENVIRONMENT: FnCreateEnv = CreateCoreWebView2Environment;

#[export_name = "__imp_CreateCoreWebView2EnvironmentWithOptions"]
#[used]
pub static IMP_CREATE_CORE_WEBVIEW2_ENVIRONMENT_WITH_OPTIONS: FnCreateEnvWithOptions =
    CreateCoreWebView2EnvironmentWithOptions;

#[export_name = "__imp_GetAvailableCoreWebView2BrowserVersionString"]
#[used]
pub static IMP_GET_AVAILABLE_CORE_WEBVIEW2_BROWSER_VERSION_STRING: FnGetVersionString =
    GetAvailableCoreWebView2BrowserVersionString;

#[export_name = "__imp_GetAvailableCoreWebView2BrowserVersionStringWithOptions"]
#[used]
pub static IMP_GET_AVAILABLE_CORE_WEBVIEW2_BROWSER_VERSION_STRING_WITH_OPTIONS:
    FnGetVersionStringWithOptions = GetAvailableCoreWebView2BrowserVersionStringWithOptions;
