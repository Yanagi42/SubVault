use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const ICON_SIZES: &[u32] = &[16, 24, 32, 48, 64, 128, 256];
const RUNTIME_ICON_SIZE: u32 = 64;

fn main() {
    println!("cargo:rerun-if-env-changed=SUBVAULT_GIT_SHA");
    let sha = env::var("SUBVAULT_GIT_SHA").unwrap_or_else(|_| "unknown".into());
    println!("cargo:rustc-env=SUBVAULT_GIT_SHA={sha}");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let svg_path = manifest_dir.join("..").join("web").join("assets").join("icon.svg");
    println!("cargo:rerun-if-changed={}", svg_path.display());

    let svg_bytes = fs::read(&svg_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", svg_path.display()));
    let tree = resvg::usvg::Tree::from_data(&svg_bytes, &resvg::usvg::Options::default())
        .expect("failed to parse SubVault icon.svg");

    let ico_path = out_dir.join("subvault.ico");
    let runtime_rgba_path = out_dir.join("icon_64.rgba");
    generate_icons(&tree, &ico_path, &runtime_rgba_path);

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
            bundle_webview2_loader_dll(&out_dir);
        }

        #[cfg(windows)]
        embed_windows_resources(&ico_path);
    }
}

fn render_svg_rgba(tree: &resvg::usvg::Tree, size: u32) -> Vec<u8> {
    let mut pixmap = tiny_skia::Pixmap::new(size, size).expect("allocate pixmap");
    let svg_size = tree.size();
    let scale_x = size as f32 / svg_size.width();
    let scale_y = size as f32 / svg_size.height();
    let transform = tiny_skia::Transform::from_scale(scale_x, scale_y);
    resvg::render(tree, transform, &mut pixmap.as_mut());

    // tiny-skia stores premultiplied RGBA; convert to straight RGBA for ICO & tao Icon.
    let src = pixmap.data();
    let mut rgba = Vec::with_capacity(src.len());
    for px in src.chunks_exact(4) {
        let a = px[3];
        if a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            rgba.extend_from_slice(px);
        } else {
            let af = a as u16;
            let r = ((px[0] as u16 * 255 + af / 2) / af).min(255) as u8;
            let g = ((px[1] as u16 * 255 + af / 2) / af).min(255) as u8;
            let b = ((px[2] as u16 * 255 + af / 2) / af).min(255) as u8;
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }
    rgba
}

fn generate_icons(tree: &resvg::usvg::Tree, ico_path: &Path, runtime_rgba_path: &Path) {
    let mut icon_dir = ico::IconDir::new(ico::ResourceType::Icon);
    for &size in ICON_SIZES {
        let rgba = render_svg_rgba(tree, size);
        if size == RUNTIME_ICON_SIZE {
            fs::write(runtime_rgba_path, &rgba).expect("write icon_64.rgba");
        }
        let img = ico::IconImage::from_rgba_data(size, size, rgba);
        let entry = ico::IconDirEntry::encode_as_png(&img)
            .or_else(|_| ico::IconDirEntry::encode(&img))
            .expect("encode ico frame");
        icon_dir.add_entry(entry);
    }

    let file = fs::File::create(ico_path).expect("create subvault.ico");
    icon_dir.write(file).expect("write subvault.ico");
}

fn bundle_webview2_loader_dll(out_dir: &Path) {
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => "x64",
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        other => panic!("unsupported Windows arch for WebView2Loader.dll: {other:?}"),
    };

    let dll_src = find_webview2_loader_dll(out_dir, arch)
        .unwrap_or_else(|| panic!("could not locate WebView2Loader.dll for arch `{arch}`"));
    println!("cargo:rerun-if-changed={}", dll_src.display());

    let dll_dest = out_dir.join("WebView2Loader.dll");
    fs::copy(&dll_src, &dll_dest).unwrap_or_else(|e| {
        panic!(
            "failed to copy {} -> {}: {e}",
            dll_src.display(),
            dll_dest.display()
        )
    });
}

fn find_webview2_loader_dll(out_dir: &Path, arch: &str) -> Option<PathBuf> {
    // 1. Prefer the build output produced by webview2-com-sys in this target dir.
    if let Some(build_dir) = out_dir.parent().and_then(Path::parent) {
        let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
        if let Ok(entries) = fs::read_dir(build_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name.to_string_lossy().starts_with("webview2-com-sys-") {
                    let cand = entry.path().join("out").join(arch).join("WebView2Loader.dll");
                    if cand.is_file() {
                        let mtime = fs::metadata(&cand)
                            .and_then(|m| m.modified())
                            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                        candidates.push((mtime, cand));
                    }
                }
            }
        }
        candidates.sort_by_key(|(mtime, _)| *mtime);
        if let Some((_, best)) = candidates.pop() {
            return Some(best);
        }
    }

    // 2. Fallback to Cargo registry source cache.
    let cargo_home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(".cargo")))?;
    let registry_src = cargo_home.join("registry").join("src");
    let mut fallback: Option<PathBuf> = None;
    if let Ok(registries) = fs::read_dir(&registry_src) {
        for reg in registries.flatten() {
            if let Ok(crates) = fs::read_dir(reg.path()) {
                for krate in crates.flatten() {
                    if krate
                        .file_name()
                        .to_string_lossy()
                        .starts_with("webview2-com-sys-")
                    {
                        let cand = krate.path().join(arch).join("WebView2Loader.dll");
                        if cand.is_file() {
                            fallback = Some(cand);
                        }
                    }
                }
            }
        }
    }
    fallback
}

#[cfg(windows)]
fn embed_windows_resources(ico_path: &Path) {
    let manifest = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity
    version="0.1.0.0"
    processorArchitecture="*"
    name="SubVault.Desktop"
    type="win32"
  />
  <description>SubVault 本地订阅与账单金库</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"
      />
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
    </windowsSettings>
  </application>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
      <supportedOS Id="{1f676c76-80e1-4239-95bb-83d0f6d0da78}"/>
    </application>
  </compatibility>
</assembly>
"#;

    let mut res = tauri_winres::WindowsResource::new();
    res.set_icon(ico_path.to_str().expect("ico path utf-8"))
        .set("ProductName", "SubVault")
        .set("FileDescription", "SubVault 本地订阅与账单金库")
        .set("OriginalFilename", "SubVault.exe")
        .set("InternalName", "SubVault")
        .set_manifest(manifest);
    res.compile().expect("failed to compile Windows resources");
}
