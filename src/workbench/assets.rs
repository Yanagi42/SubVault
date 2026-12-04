const INDEX_HTML: &str = include_str!("../../app/index.html");
const STYLES_CSS: &str = include_str!("../../app/styles.css");
const APP_JS: &str = include_str!("../../app/app.js");
const ICON_SVG: &str = include_str!("../../web/assets/icon.svg");

pub(super) fn lookup_static(path: &str) -> Option<(&'static str, &'static [u8])> {
    match path {
        "/" | "/index.html" => Some(("text/html; charset=utf-8", INDEX_HTML.as_bytes())),
        "/styles.css" => Some(("text/css; charset=utf-8", STYLES_CSS.as_bytes())),
        "/app.js" => Some(("application/javascript; charset=utf-8", APP_JS.as_bytes())),
        "/icon.svg" => Some(("image/svg+xml", ICON_SVG.as_bytes())),
        _ => None,
    }
}

