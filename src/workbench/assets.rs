use std::sync::OnceLock;

const INDEX_HTML: &str = include_str!("../../app/index.html");
const ICON_SVG: &str = include_str!("../../web/assets/icon.svg");

const JS_MODULES: &[(&str, &str)] = &[
    ("js/00-auth-constants.js", include_str!("../../app/js/00-auth-constants.js")),
    ("js/05-state-format.js", include_str!("../../app/js/05-state-format.js")),
    ("js/10-fx-prefs.js", include_str!("../../app/js/10-fx-prefs.js")),
    ("js/15-api-media.js", include_str!("../../app/js/15-api-media.js")),
    ("js/20-theme-motion.js", include_str!("../../app/js/20-theme-motion.js")),
    ("js/25-lobby-workspace.js", include_str!("../../app/js/25-lobby-workspace.js")),
    ("js/30-subscriptions-model.js", include_str!("../../app/js/30-subscriptions-model.js")),
    ("js/35-view-assets.js", include_str!("../../app/js/35-view-assets.js")),
    ("js/36-view-csv-table.js", include_str!("../../app/js/36-view-csv-table.js")),
    ("js/40-view-calendar.js", include_str!("../../app/js/40-view-calendar.js")),
    ("js/45-view-insights.js", include_str!("../../app/js/45-view-insights.js")),
    ("js/50-view-triage.js", include_str!("../../app/js/50-view-triage.js")),
    ("js/55-view-security.js", include_str!("../../app/js/55-view-security.js")),
    ("js/60-drawer-redact.js", include_str!("../../app/js/60-drawer-redact.js")),
    ("js/61-drawer-tabs.js", include_str!("../../app/js/61-drawer-tabs.js")),
    ("js/65-mail-ops.js", include_str!("../../app/js/65-mail-ops.js")),
    ("js/66-mail-ui.js", include_str!("../../app/js/66-mail-ui.js")),
    ("js/70-modals-import.js", include_str!("../../app/js/70-modals-import.js")),
    ("js/90-events.js", include_str!("../../app/js/90-events.js")),
    ("app.js", include_str!("../../app/app.js")),
];

const CSS_MODULES: &[(&str, &str)] = &[
    ("css/00-tokens.css", include_str!("../../app/css/00-tokens.css")),
    ("css/01-base-overlays.css", include_str!("../../app/css/01-base-overlays.css")),
    ("css/02-primitives.css", include_str!("../../app/css/02-primitives.css")),
    ("css/03-lobby.css", include_str!("../../app/css/03-lobby.css")),
    ("css/04-shell-masthead.css", include_str!("../../app/css/04-shell-masthead.css")),
    ("css/05-hero-controls.css", include_str!("../../app/css/05-hero-controls.css")),
    ("css/06-cards-csv-table.css", include_str!("../../app/css/06-cards-csv-table.css")),
    ("css/07-views-cal-ins-triage.css", include_str!("../../app/css/07-views-cal-ins-triage.css")),
    ("css/08-modals-drawer.css", include_str!("../../app/css/08-modals-drawer.css")),
    ("css/09-delight-animations.css", include_str!("../../app/css/09-delight-animations.css")),
    ("css/10-kanban-fx.css", include_str!("../../app/css/10-kanban-fx.css")),
    (
        "css/11-import-triage-lightbox.css",
        include_str!("../../app/css/11-import-triage-lightbox.css"),
    ),
    ("css/12-mail.css", include_str!("../../app/css/12-mail.css")),
    ("css/13-enhancements-redact.css", include_str!("../../app/css/13-enhancements-redact.css")),
];

static ASSEMBLED_JS: OnceLock<String> = OnceLock::new();
static ASSEMBLED_CSS: OnceLock<String> = OnceLock::new();

fn app_js() -> &'static str {
    ASSEMBLED_JS.get_or_init(|| {
        let mut total = 32;
        for &(name, src) in JS_MODULES {
            total += name.len() + src.len() + 24;
        }
        let mut out = String::with_capacity(total);
        out.push_str("(() => {\n  \"use strict\";\n");
        for &(name, src) in JS_MODULES {
            out.push_str("  /* === app/");
            out.push_str(name);
            out.push_str(" === */\n");
            out.push_str(src);
            if !src.ends_with('\n') {
                out.push('\n');
            }
        }
        out.push_str("})();\n");
        out
    })
}

fn styles_css() -> &'static str {
    ASSEMBLED_CSS.get_or_init(|| {
        let mut total = 0;
        for &(_, src) in CSS_MODULES {
            total += src.len() + 1;
        }
        let mut out = String::with_capacity(total);
        for &(_, src) in CSS_MODULES {
            out.push_str(src);
            if !src.ends_with('\n') {
                out.push('\n');
            }
        }
        out
    })
}

pub(super) fn lookup_static(path: &str) -> Option<(&'static str, &'static [u8])> {
    match path {
        "/" | "/index.html" => Some(("text/html; charset=utf-8", INDEX_HTML.as_bytes())),
        "/styles.css" => Some(("text/css; charset=utf-8", styles_css().as_bytes())),
        "/app.js" => Some(("application/javascript; charset=utf-8", app_js().as_bytes())),
        "/icon.svg" => Some(("image/svg+xml", ICON_SVG.as_bytes())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    use super::*;

    fn list_files_with_ext(dir: &Path, ext: &str) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        let entries = fs::read_dir(dir).expect("read asset directory");
        for entry in entries {
            let path = entry.expect("read dir entry").path();
            if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some(ext) {
                let file_name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .expect("utf-8 asset file name");
                names.insert(file_name.to_string());
            }
        }
        names
    }

    #[test]
    fn js_modules_match_disk_and_end_with_bootstrap() {
        let app_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("app");
        let on_disk = list_files_with_ext(&app_dir.join("js"), "js");

        assert_eq!(JS_MODULES.len(), 20);
        let &(last_name, last_src) = JS_MODULES.last().expect("JS_MODULES");
        assert_eq!(last_name, "app.js");
        assert!(!last_src.is_empty());

        let mut registered = BTreeSet::new();
        for &(name, src) in &JS_MODULES[..JS_MODULES.len() - 1] {
            assert!(!src.is_empty(), "empty JS module: {name}");
            let rel = name.strip_prefix("js/").expect("js/ prefix");
            let inserted = registered.insert(rel.to_string());
            assert!(inserted, "duplicate JS module: {name}");
        }
        assert_eq!(registered, on_disk);
    }

    #[test]
    fn css_modules_match_disk() {
        let app_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("app");
        let on_disk = list_files_with_ext(&app_dir.join("css"), "css");

        assert_eq!(CSS_MODULES.len(), 14);
        let mut registered = BTreeSet::new();
        for &(name, src) in CSS_MODULES {
            assert!(!src.is_empty(), "empty CSS module: {name}");
            let rel = name.strip_prefix("css/").expect("css/ prefix");
            let inserted = registered.insert(rel.to_string());
            assert!(inserted, "duplicate CSS module: {name}");
        }
        assert_eq!(registered, on_disk);
    }

    #[test]
    fn assembled_assets_have_expected_structure() {
        let js = app_js();
        assert!(!js.is_empty());
        assert!(js.starts_with("(() => {\n  \"use strict\";\n"));
        assert!(js.ends_with("})();\n"));
        assert!(js.contains("DOMContentLoaded"));
        for &(name, _) in JS_MODULES {
            let banner = format!("  /* === app/{name} === */\n");
            assert!(js.contains(&banner), "missing JS banner for {name}");
        }

        let css = styles_css();
        assert!(!css.is_empty());
        assert!(css.contains(":root"));
        assert!(css.contains("html[data-theme=\"gallery\"]"));
    }

    #[test]
    fn lookup_static_routes_expected_assets_and_mime_types() {
        let expected = [
            ("/", "text/html; charset=utf-8"),
            ("/index.html", "text/html; charset=utf-8"),
            ("/styles.css", "text/css; charset=utf-8"),
            ("/app.js", "application/javascript; charset=utf-8"),
            ("/icon.svg", "image/svg+xml"),
        ];
        for (path, mime) in expected {
            let (actual_mime, body) = lookup_static(path).expect("static asset present");
            assert_eq!(actual_mime, mime, "unexpected MIME for {path}");
            assert!(!body.is_empty(), "empty body for {path}");
        }
        assert!(lookup_static("/unknown").is_none());
        assert!(lookup_static("/js/00-auth-constants.js").is_none());
        assert!(lookup_static("/css/00-tokens.css").is_none());
    }
}
