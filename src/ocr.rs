//! Local offline OCR engine backed by Windows built-in WinRT APIs
//! (`Windows.Media.Ocr` + `Windows.Data.Pdf`), adding zero bundled model weight.
//!
//! On non-Windows platforms this module compiles cleanly as a no-op fallback
//! returning `Err("ocr_unavailable")`, preserving cross-platform CI builds.

pub const MAX_OCR_INPUT_BYTES: usize = 8 * 1024 * 1024;
pub const DEFAULT_MAX_OCR_PDF_PAGES: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OcrOutcome {
    pub lines: Vec<String>,
    pub language: String,
    pub page_count: usize,
}

impl OcrOutcome {
    pub fn joined_text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn char_count(&self) -> usize {
        self.lines.iter().map(|l| l.chars().count()).sum()
    }
}

pub fn is_available() -> bool {
    !available_languages().is_empty()
}

pub fn available_languages() -> Vec<String> {
    #[cfg(windows)]
    {
        winrt_impl::available_languages()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn ocr_image_bytes(bytes: &[u8]) -> Result<OcrOutcome, &'static str> {
    if bytes.is_empty() || bytes.len() > MAX_OCR_INPUT_BYTES {
        return Err("ocr_input_out_of_bounds");
    }
    #[cfg(windows)]
    {
        winrt_impl::ocr_image_bytes(bytes)
    }
    #[cfg(not(windows))]
    {
        let _ = bytes;
        Err("ocr_unavailable")
    }
}

pub fn ocr_scanned_pdf_bytes(
    bytes: &[u8],
    max_pages: usize,
) -> Result<(Vec<(usize, Vec<String>)>, String), &'static str> {
    if bytes.is_empty() || bytes.len() > MAX_OCR_INPUT_BYTES {
        return Err("ocr_input_out_of_bounds");
    }
    let page_cap = max_pages.clamp(1, 20);
    #[cfg(windows)]
    {
        winrt_impl::ocr_scanned_pdf_bytes(bytes, page_cap)
    }
    #[cfg(not(windows))]
    {
        let _ = (bytes, page_cap);
        Err("ocr_unavailable")
    }
}

#[cfg(any(windows, test))]
fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3000..=0x303F
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xFF01..=0xFF60
    )
}

/// Reconstructs clean text from WinRT `OcrWord` bounding rectangles so `zh-Hans-CN`
/// does not leave spurious spaces between CJK characters, digits, currency symbols,
/// or decimal points (e.g. `实 付 金 额 ： ¥ 2 9 . 9 9` -> `实付金额：¥29.99`).
#[cfg(any(windows, test))]
pub(crate) fn reconstruct_ocr_line(words: &[(String, f32, f32, f32)]) -> String {
    let mut out = String::new();
    let mut prev: Option<(&str, f32, f32, f32)> = None; // (text, x, w, h)
    for (text, x, w, h) in words {
        let tok = text.trim();
        if tok.is_empty() {
            continue;
        }
        if let Some((p_tok, p_x, p_w, p_h)) = prev {
            let gap = *x - (p_x + p_w);
            let ref_h = p_h.max(*h).max(1.0);
            let p_last = p_tok.chars().next_back();
            let c_first = tok.chars().next();
            let both_cjk = p_last.is_some_and(is_cjk_char) && c_first.is_some_and(is_cjk_char);
            let currency_to_digit = p_last
                .is_some_and(|c| matches!(c, '$' | '€' | '£' | '¥' | '￥' | '₩' | '₺'))
                && c_first.is_some_and(|c| c.is_ascii_digit());
            let numeric_join = (p_last.is_some_and(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))
                && c_first.is_some_and(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-')))
                && gap < 0.45 * ref_h;
            let tight_glyph_gap = gap < 0.28 * ref_h;
            let need_space = !(both_cjk || currency_to_digit || numeric_join || tight_glyph_gap);
            if need_space {
                out.push(' ');
            }
        }
        out.push_str(tok);
        prev = Some((tok, *x, *w, *h));
    }
    crate::html_dom::collapse_ws(&out)
}

#[cfg(windows)]
mod winrt_impl {
    use super::OcrOutcome;
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapDecoder, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    const RPC_E_CHANGED_MODE: i32 = 0x8001_0106u32 as i32;

    fn ensure_winrt_init() {
        let res = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        if let Err(err) = res {
            if err.code().0 != RPC_E_CHANGED_MODE {
                // Best effort; WinRT calls below will report concrete error if uninitialized.
            }
        }
    }

    type OcrJob = Box<dyn FnOnce() + Send + 'static>;

    fn mta_sender() -> Result<&'static std::sync::mpsc::Sender<OcrJob>, &'static str> {
        static SENDER: std::sync::OnceLock<Result<std::sync::mpsc::Sender<OcrJob>, &'static str>> =
            std::sync::OnceLock::new();
        let res = SENDER.get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::channel::<OcrJob>();
            std::thread::Builder::new()
                .name("subvault-winrt-ocr".into())
                .spawn(move || {
                    ensure_winrt_init();
                    while let Ok(job) = rx.recv() {
                        job();
                    }
                })
                .map_err(|_| "ocr_thread_failed")?;
            Ok(tx)
        });
        match res {
            Ok(tx) => Ok(tx),
            Err(e) => Err(e),
        }
    }

    /// Runs WinRT OCR work on a single persistent MTA worker thread:
    /// 1. Never collides with WebView2 / `tao` STA GUI threads.
    /// 2. Keeps the process WinRT MTA alive so `windows-core` static `FactoryCache` pointers
    ///    are never invalidated by MTA teardown between calls.
    fn run_on_mta<T: Send + 'static, F: FnOnce() -> T + Send + 'static>(
        f: F,
    ) -> Result<T, &'static str> {
        let tx = mta_sender()?;
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        tx.send(Box::new(move || {
            let out = f();
            let _ = reply_tx.send(out);
        }))
        .map_err(|_| "ocr_thread_closed")?;
        reply_rx.recv().map_err(|_| "ocr_thread_panicked")
    }

    pub fn available_languages() -> Vec<String> {
        run_on_mta(|| {
            let Ok(list) = OcrEngine::AvailableRecognizerLanguages() else {
                return Vec::new();
            };
            let count = list.Size().unwrap_or(0);
            let mut out = Vec::with_capacity(count as usize);
            for idx in 0..count {
                if let Ok(lang) = list.GetAt(idx) {
                    if let Ok(tag) = lang.LanguageTag() {
                        let s = tag.to_string();
                        if !s.is_empty() {
                            out.push(s);
                        }
                    }
                }
            }
            out
        })
        .unwrap_or_default()
    }

    fn create_best_engine() -> Result<(OcrEngine, String), &'static str> {
        if let Ok(list) = OcrEngine::AvailableRecognizerLanguages() {
            let count = list.Size().unwrap_or(0);
            let mut tags: Vec<(i32, String)> = Vec::new();
            for idx in 0..count {
                if let Ok(lang) = list.GetAt(idx) {
                    let tag = lang
                        .LanguageTag()
                        .map(|t| t.to_string())
                        .unwrap_or_default();
                    if tag.is_empty() {
                        continue;
                    }
                    let lower = tag.to_ascii_lowercase();
                    // zh-Hans recognizes both Simplified Chinese and English/ASCII/digits natively.
                    let rank = if lower.starts_with("zh-hans") || lower == "zh-cn" {
                        0
                    } else if lower.starts_with("zh") {
                        1
                    } else if lower.starts_with("en") {
                        2
                    } else {
                        3
                    };
                    tags.push((rank, tag));
                }
            }
            tags.sort_by_key(|(rank, _)| *rank);
            for (_, tag) in tags {
                let htag = windows::core::HSTRING::from(tag.as_str());
                if let Ok(lang) = Language::CreateLanguage(&htag) {
                    if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                        return Ok((engine, tag));
                    }
                }
            }
        }
        if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
            let tag = engine
                .RecognizerLanguage()
                .ok()
                .and_then(|l| l.LanguageTag().ok())
                .map(|t| t.to_string())
                .unwrap_or_else(|| "profile".to_string());
            return Ok((engine, tag));
        }
        Err("ocr_no_language_pack")
    }

    fn bytes_to_stream(bytes: &[u8]) -> Result<InMemoryRandomAccessStream, &'static str> {
        let stream = InMemoryRandomAccessStream::new().map_err(|_| "ocr_stream_alloc")?;
        let writer = DataWriter::CreateDataWriter(&stream).map_err(|_| "ocr_stream_writer")?;
        writer.WriteBytes(bytes).map_err(|_| "ocr_stream_write")?;
        writer
            .StoreAsync()
            .map_err(|_| "ocr_stream_store")?
            .join()
            .map_err(|_| "ocr_stream_store")?;
        writer
            .FlushAsync()
            .map_err(|_| "ocr_stream_flush")?
            .join()
            .map_err(|_| "ocr_stream_flush")?;
        let _ = writer.DetachStream();
        stream.Seek(0).map_err(|_| "ocr_stream_seek")?;
        Ok(stream)
    }

    fn recognize_bitmap(engine: &OcrEngine, bitmap: &SoftwareBitmap) -> Result<Vec<String>, &'static str> {
        let max_dim = OcrEngine::MaxImageDimension().unwrap_or(10_000) as i32;
        let w = bitmap.PixelWidth().unwrap_or(0);
        let h = bitmap.PixelHeight().unwrap_or(0);
        if w <= 0 || h <= 0 || w > max_dim || h > max_dim {
            return Err("ocr_image_dimensions_invalid");
        }
        let result = engine
            .RecognizeAsync(bitmap)
            .map_err(|_| "ocr_recognize_failed")?
            .join()
            .map_err(|_| "ocr_recognize_failed")?;
        let lines_vec = result.Lines().map_err(|_| "ocr_lines_failed")?;
        let count = lines_vec.Size().unwrap_or(0);
        let mut out = Vec::with_capacity(count as usize);
        for idx in 0..count {
            if let Ok(line) = lines_vec.GetAt(idx) {
                let mut words_buf: Vec<(String, f32, f32, f32)> = Vec::new();
                if let Ok(words) = line.Words() {
                    let wcount = words.Size().unwrap_or(0);
                    for wi in 0..wcount {
                        if let Ok(word) = words.GetAt(wi) {
                            if let (Ok(wt), Ok(rect)) = (word.Text(), word.BoundingRect()) {
                                words_buf.push((wt.to_string(), rect.X, rect.Width, rect.Height));
                            }
                        }
                    }
                }
                let cleaned = if !words_buf.is_empty() {
                    super::reconstruct_ocr_line(&words_buf)
                } else {
                    line.Text()
                        .map(|t| crate::html_dom::collapse_ws(&t.to_string()))
                        .unwrap_or_default()
                };
                if !cleaned.is_empty() {
                    out.push(cleaned);
                }
            }
        }
        Ok(out)
    }

    pub fn ocr_image_bytes(bytes: &[u8]) -> Result<OcrOutcome, &'static str> {
        let owned = bytes.to_vec();
        run_on_mta(move || {
            let (engine, language) = create_best_engine()?;
            let stream = bytes_to_stream(&owned)?;
            let decoder = BitmapDecoder::CreateAsync(&stream)
                .map_err(|_| "ocr_image_decode_failed")?
                .join()
                .map_err(|_| "ocr_image_decode_failed")?;
            let bitmap = decoder
                .GetSoftwareBitmapAsync()
                .map_err(|_| "ocr_bitmap_failed")?
                .join()
                .map_err(|_| "ocr_bitmap_failed")?;
            let lines = recognize_bitmap(&engine, &bitmap)?;
            Ok(OcrOutcome {
                lines,
                language,
                page_count: 1,
            })
        })?
    }

    pub fn ocr_scanned_pdf_bytes(
        bytes: &[u8],
        max_pages: usize,
    ) -> Result<(Vec<(usize, Vec<String>)>, String), &'static str> {
        let owned = bytes.to_vec();
        run_on_mta(move || {
            let (engine, language) = create_best_engine()?;
            let pdf_stream = bytes_to_stream(&owned)?;
            let doc = PdfDocument::LoadFromStreamAsync(&pdf_stream)
                .map_err(|_| "ocr_pdf_load_failed")?
                .join()
                .map_err(|_| "ocr_pdf_load_failed")?;
            let total_pages = doc.PageCount().map_err(|_| "ocr_pdf_page_count")?;
            let limit = (total_pages as usize).min(max_pages);
            let mut pages_out = Vec::with_capacity(limit);

            for page_idx in 0..limit {
                let page = doc
                    .GetPage(page_idx as u32)
                    .map_err(|_| "ocr_pdf_get_page")?;
                let size = page.Size().map_err(|_| "ocr_pdf_page_size")?;
                let target_w = ((size.Width as f64) * 2.0).clamp(900.0, 2200.0) as u32;
                let opts = PdfPageRenderOptions::new().map_err(|_| "ocr_pdf_opts")?;
                let _ = opts.SetDestinationWidth(target_w);

                let img_stream =
                    InMemoryRandomAccessStream::new().map_err(|_| "ocr_stream_alloc")?;
                page.RenderWithOptionsToStreamAsync(&img_stream, &opts)
                    .map_err(|_| "ocr_pdf_render_failed")?
                    .join()
                    .map_err(|_| "ocr_pdf_render_failed")?;
                img_stream.Seek(0).map_err(|_| "ocr_stream_seek")?;

                let decoder = BitmapDecoder::CreateAsync(&img_stream)
                    .map_err(|_| "ocr_image_decode_failed")?
                    .join()
                    .map_err(|_| "ocr_image_decode_failed")?;
                let bitmap = decoder
                    .GetSoftwareBitmapAsync()
                    .map_err(|_| "ocr_bitmap_failed")?
                    .join()
                    .map_err(|_| "ocr_bitmap_failed")?;
                let lines = recognize_bitmap(&engine, &bitmap)?;
                pages_out.push((page_idx + 1, lines));
            }
            Ok((pages_out, language))
        })?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Renders crisp black-on-white uppercase ASCII + digits + `$ . :` text into a 24-bit BMP
    /// using a minimal 5x7 bitmap font (zero external dependencies) for offline WinRT OCR testing.
    #[cfg(windows)]
    fn glyph_5x7(ch: char) -> [u8; 7] {
        match ch {
            '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
            '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
            '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
            '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
            '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
            '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
            '6' => [0x0E, 0x10, 0x10, 0x1E, 0x11, 0x11, 0x0E],
            '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
            '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
            '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x0E],
            'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
            'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
            'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
            'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
            'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
            'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
            'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
            'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
            'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
            'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
            'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
            'S' => [0x0E, 0x11, 0x10, 0x0E, 0x01, 0x11, 0x0E],
            'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
            'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
            '$' => [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04],
            '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
            ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
            '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
            _ => [0x00; 7],
        }
    }

    #[cfg(windows)]
    fn render_text_bmp(lines: &[&str]) -> Vec<u8> {
        let scale = 6usize;
        let char_w = 7 * scale;
        let line_h = 12 * scale;
        let pad = 40usize;
        let max_cols = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1);
        let width = pad * 2 + max_cols * char_w;
        let height = pad * 2 + lines.len() * line_h;
        let row_stride = (width * 3 + 3) & !3;
        let img_size = row_stride * height;
        let mut pixels = vec![255u8; img_size];

        for (li, line) in lines.iter().enumerate() {
            for (ci, ch) in line.chars().enumerate() {
                let g = glyph_5x7(ch.to_ascii_uppercase());
                for (gy, row_bits) in g.iter().enumerate() {
                    for gx in 0..5 {
                        if (row_bits >> (4 - gx)) & 1 == 1 {
                            for sy in 0..scale {
                                for sx in 0..scale {
                                    let x = pad + ci * char_w + gx * scale + sx;
                                    let y = pad + li * line_h + gy * scale + sy;
                                    if x < width && y < height {
                                        // BMP rows are bottom-up
                                        let bmp_y = height - 1 - y;
                                        let off = bmp_y * row_stride + x * 3;
                                        pixels[off] = 0;
                                        pixels[off + 1] = 0;
                                        pixels[off + 2] = 0;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let file_size = (54 + img_size) as u32;
        let mut bmp = Vec::with_capacity(file_size as usize);
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&file_size.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&54u32.to_le_bytes());
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&(width as u32).to_le_bytes());
        bmp.extend_from_slice(&(height as u32).to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&24u16.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&(img_size as u32).to_le_bytes());
        bmp.extend_from_slice(&2835u32.to_le_bytes());
        bmp.extend_from_slice(&2835u32.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&pixels);
        bmp
    }

    #[test]
    fn windows_ocr_reads_rendered_receipt_bmp_and_reconstructs_zh_en_lines() {
        // 1. Cross-platform test of WinRT bounding-rect line reconstruction (zh-Hans-CN spacing fix)
        let zh_words = vec![
            ("实".into(), 10.0, 20.0, 22.0),
            ("付".into(), 32.0, 20.0, 22.0),
            ("金".into(), 54.0, 20.0, 22.0),
            ("额".into(), 76.0, 20.0, 22.0),
            ("：".into(), 98.0, 14.0, 22.0),
            ("¥".into(), 116.0, 14.0, 22.0),
            ("29".into(), 132.0, 24.0, 22.0),
            (".".into(), 158.0, 6.0, 22.0),
            ("99".into(), 166.0, 24.0, 22.0),
        ];
        assert_eq!(reconstruct_ocr_line(&zh_words), "实付金额：¥29.99");

        let en_words = vec![
            ("Amount".into(), 10.0, 70.0, 20.0),
            ("paid:".into(), 92.0, 48.0, 20.0),
            ("$".into(), 152.0, 12.0, 20.0),
            ("19.99".into(), 166.0, 52.0, 20.0),
        ];
        assert_eq!(reconstruct_ocr_line(&en_words), "Amount paid: $19.99");

        // Feed reconstructed OCR lines through real_extract -> exact paid amount & promo schedule!
        let ext = crate::real_extract::extract_real_ocr_lines(&[
            "Google One".into(),
            "实付金额：¥29.99".into(),
            "支付时间：2026-11-20".into(),
            "前 3 个月 ¥29.99/月，之后 ¥68.00/月".into(),
        ]);
        assert_eq!(ext.status, "matched");
        let adopted = &ext.candidates[ext.adopt_amount_idx.unwrap()];
        assert_eq!(adopted.value["currency"], "CNY");
        assert_eq!(adopted.value["amount_text"], "29.99");
        assert_eq!(ext.hints.bill_date.as_deref(), Some("2026-11-20"));
        assert!(ext.hints.promo_schedule.is_some());

        // 2. Live Windows WinRT OCR invocation on a rendered bitmap (proves persistent MTA + no crash)
        #[cfg(windows)]
        {
            assert!(
                is_available(),
                "Windows OCR should have at least one recognizer language"
            );
            let bmp = render_text_bmp(&["RECEIPT", "PAID"]);
            let outcome = ocr_image_bytes(&bmp).expect("WinRT OCR should succeed");
            // Calling twice proves persistent MTA never invalidates FactoryCache!
            let outcome2 = ocr_image_bytes(&bmp).expect("Second WinRT OCR call should succeed");
            assert_eq!(outcome.lines, outcome2.lines);
            assert!(
                outcome.joined_text().to_ascii_uppercase().contains("RECEIPT"),
                "expected WinRT OCR to read RECEIPT, got: {:?}",
                outcome.lines
            );
        }
        #[cfg(not(windows))]
        {
            assert!(!is_available());
            assert_eq!(ocr_image_bytes(b"abc"), Err("ocr_unavailable"));
        }
    }
}
