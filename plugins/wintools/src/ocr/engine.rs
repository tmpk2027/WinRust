//! Getting pixels for OCR (clipboard DIB/PNG, or an image file through WIC in `decode.rs`) and
//! Windows' own OCR engine (`Windows.Media.Ocr`, the one Snipping Tool uses; the same call
//! topbar's snip overlay makes). The engine follows the user's profile languages: no OCR
//! language pack is an error that says how to install one, never an empty success.
use crate::gui::HWND;
use windows::{
    Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
};
use windows_sys::Win32::System::{
    DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW},
    Memory::{GlobalLock, GlobalSize, GlobalUnlock},
};
use winrust_common::{t, tf};

/// Top-down rows of `w × h` BGRA pixels.
pub(super) struct Image {
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) bgra: Vec<u8>,
}

pub(super) const MAX_PIXELS: usize = 64 << 20; // a screenshot is a few megapixels; more is not a picture to read

fn no_image() -> String {
    t!("В буфере обмена нет картинки. Скопируйте картинку или откройте файл изображения.", "There is no image on the clipboard. Copy an image, or open an image file.", zh: "剪贴板里没有图片。请复制一张图片，或打开图片文件。", tw: "剪貼簿裡沒有圖片。請複製一張圖片，或開啟圖片檔案。").into()
}

/// The clipboard image as BGRA: CF_DIB when the copying app offered one, else its PNG format
/// (browsers and messengers often put only PNG there; Windows does not synthesize a DIB from it).
pub(super) fn from_clipboard(owner: HWND) -> Result<Image, String> {
    const CF_DIB: u32 = 8;
    unsafe {
        let png = RegisterClipboardFormatW(crate::gui::w("PNG").as_ptr());
        if IsClipboardFormatAvailable(CF_DIB) == 0 && (png == 0 || IsClipboardFormatAvailable(png) == 0) {
            return Err(no_image());
        }
        if OpenClipboard(owner) == 0 {
            return Err(t!("Буфер обмена занят другой программой. Попробуйте ещё раз.", "The clipboard is busy in another program. Try again.", zh: "剪贴板正被其他程序占用，请重试。", tw: "剪貼簿正被其他程式占用，請重試。").into());
        }
        let grab = |format: u32| -> Option<Vec<u8>> {
            let h = GetClipboardData(format);
            if h.is_null() {
                return None;
            }
            let len = GlobalSize(h as _);
            let p = GlobalLock(h as _) as *const u8;
            let bytes = (!p.is_null() && (40..=MAX_PIXELS * 4 + 4096).contains(&len))
                .then(|| std::slice::from_raw_parts(p, len).to_vec());
            if !p.is_null() {
                GlobalUnlock(h as _);
            }
            bytes
        };
        let dib = grab(CF_DIB);
        let png_bytes = if png != 0 { grab(png) } else { None };
        CloseClipboard();
        dib.and_then(|d| dib_to_bgra(&d))
            .or_else(|| png_bytes.and_then(|b| super::decode::from_bytes(&b)))
            .ok_or_else(no_image)
    }
}

/// A clipboard DIB (BITMAPINFOHEADER or later, 24/32 bpp uncompressed) as top-down BGRA. Pure: tested below.
fn dib_to_bgra(dib: &[u8]) -> Option<Image> {
    let u32_at = |at: usize| dib.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes);
    let header = u32_at(0)? as usize;
    if header < 40 || dib.len() < header {
        return None;
    }
    let (width, height) = (u32_at(4)? as i32, u32_at(8)? as i32);
    let bpp = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?) as usize;
    let compression = u32_at(16)?;
    let used = u32_at(32).unwrap_or(0) as usize;
    if width <= 0 || height == 0 || !matches!(bpp, 24 | 32) || !matches!(compression, 0 | 3) {
        return None;
    }
    let (w, h) = (width as usize, height.unsigned_abs() as usize);
    if w.checked_mul(h).is_none_or(|n| n > MAX_PIXELS) {
        return None;
    }
    // colour masks sit after a 40-byte header when compression is BI_BITFIELDS; a palette (unused at 24/32 bpp) after that
    let masks = if compression == 3 && header == 40 { 12 } else { 0 };
    let start = header + masks + used * 4;
    let stride = (bpp * w).div_ceil(32) * 4;
    if dib.len() < start + stride * h {
        return None;
    }
    let bytes = bpp / 8;
    let mut bgra = vec![0u8; w * h * 4];
    for y in 0..h {
        let from = if height < 0 { y } else { h - 1 - y }; // a positive height stores the bottom row first
        let row = &dib[start + from * stride..];
        for x in 0..w {
            let (src, dst) = (&row[x * bytes..x * bytes + 3], (y * w + x) * 4);
            bgra[dst..dst + 3].copy_from_slice(src);
            bgra[dst + 3] = 255;
        }
    }
    Some(Image { w: width, h: h as i32, bgra })
}

/// An image file decoded by WIC (`decode.rs`: upright, webp/heic when their codec is installed).
pub(super) fn from_file(path: &std::path::Path) -> Result<Image, String> {
    super::decode::from_file(path)
}

/// The size the engine is handed: shrunk to its max dimension (a 4000px photo used to fail
/// outright), and a picture under 40px on a side scaled up to 40, the smallest it reads.
/// Pure: tested below.
fn fit_dimensions(w: i32, h: i32, max_dim: i32) -> (i32, i32) {
    let (w, h, max_dim) = (w.max(1), h.max(1), max_dim.max(40));
    if w.max(h) > max_dim {
        let scale = max_dim as f64 / w.max(h) as f64;
        return (((w as f64 * scale).round() as i32).max(1), ((h as f64 * scale).round() as i32).max(1));
    }
    if w.min(h) < 40 {
        let scale = (40.0 / w.min(h) as f64).ceil().min(8.0);
        let (ow, oh) = ((w as f64 * scale) as i32, (h as f64 * scale) as i32);
        if ow.max(oh) <= max_dim {
            return (ow, oh);
        }
    }
    (w, h)
}

/// `image` at `fit_dimensions` size (nearest neighbour: OCR wants sharp edges, not smooth ones),
/// composited over white: a transparent picture's letters are usually black on nothing, and the
/// engine ignoring alpha would read them as black on black. Pure: tested below.
fn prepared(image: &Image, max_dim: i32) -> Image {
    let (ow, oh) = fit_dimensions(image.w, image.h, max_dim);
    let mut bgra = vec![0u8; ow as usize * oh as usize * 4];
    for y in 0..oh as usize {
        let sy = y * image.h as usize / oh as usize;
        for x in 0..ow as usize {
            let sx = x * image.w as usize / ow as usize;
            let (src, dst) = ((sy * image.w as usize + sx) * 4, (y * ow as usize + x) * 4);
            let a = image.bgra[src + 3] as u32;
            for c in 0..3 {
                bgra[dst + c] = ((image.bgra[src + c] as u32 * a + 255 * (255 - a)) / 255) as u8;
            }
            bgra[dst + 3] = 255;
        }
    }
    Image { w: ow, h: oh, bgra }
}

/// The engine's lines as one block, trailing blanks trimmed; None when there is nothing to show.
fn joined(lines: &[String]) -> Option<String> {
    let kept: Vec<&str> = lines.iter().map(|l| l.trim_end()).filter(|l| !l.trim().is_empty()).collect();
    (!kept.is_empty()).then(|| kept.join("\r\n"))
}

/// A finished read: the text (None = nothing found) and the recognizer's language tag
/// (e.g. `zh-Hans-CN`), so the window can say which language pack actually read it.
pub(super) struct Read {
    pub(super) text: Option<String>,
    pub(super) language: String,
}

/// Recognizes `image` on the calling thread (the window runs it on a thread of its own: the call waits).
/// The engine is created from the user's profile languages; Err says why not, in words.
pub(super) fn recognize(image: &Image) -> Result<Read, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let engine = match OcrEngine::TryCreateFromUserProfileLanguages() {
        Ok(engine) => engine,
        // a pack for some other language may exist while none of the user's languages has one:
        // either way the fix is the same, but a plain engine failure must not blame the pack
        Err(e) if OcrEngine::AvailableRecognizerLanguages().is_ok_and(|l| l.Size().unwrap_or(0) > 0) => {
            let e = e.to_string();
            return Err(tf!("Не удалось запустить распознавание текста Windows: {e}. Проверьте, что для вашего языка установлен пакет оптического распознавания символов (Параметры → Время и язык → Язык и регион → параметры языка).", "Windows text recognition could not start: {e}. Check that the optical character recognition pack is installed for your language (Settings → Time & language → Language & region → language options).", zh: "无法启动 Windows 文字识别：{e}。请确认已为您的语言安装光学字符识别包（设置 → 时间和语言 → 语言和区域 → 语言选项）。", tw: "無法啟動 Windows 文字辨識：{e}。請確認已為您的語言安裝光學字元辨識套件（設定 → 時間與語言 → 語言與地區 → 語言選項）。"));
        }
        Err(_) => return Err(t!("Распознавание текста Windows недоступно: не установлен языковой пакет OCR. Добавьте язык в параметрах Windows (Время и язык → Язык и регион → Добавить язык), затем в параметрах языка включите оптическое распознавание символов.", "Windows text recognition is not available: no OCR language pack is installed. Add a language in Windows Settings (Time & language → Language & region → Add a language), then turn on optical character recognition in that language's options.", zh: "Windows 文字识别不可用：未安装 OCR 语言包。请在 Windows 设置中添加语言（时间和语言 → 语言和区域 → 添加语言），再在该语言的语言选项里启用光学字符识别。", tw: "Windows 文字辨識無法使用：未安裝 OCR 語言套件。請在 Windows 設定中新增語言（時間與語言 → 語言與地區 → 新增語言），再在該語言的語言選項裡啟用光學字元辨識。").into()),
    };
    let max_dim = OcrEngine::MaxImageDimension().map(|n| n as i32).ok().filter(|&n| n >= 40).unwrap_or(2600);
    let language = engine.RecognizerLanguage().and_then(|l| l.LanguageTag()).map(|t| t.to_string()).unwrap_or_default();
    read(&engine, &prepared(image, max_dim))
        .map(|text| Read { text, language })
        .map_err(|e| {
            let e = e.to_string();
            tf!("Не удалось распознать текст: {e}", "Could not read the text: {e}", zh: "无法识别文字：{e}", tw: "無法辨識文字：{e}")
        })
}

fn read(engine: &OcrEngine, image: &Image) -> windows::core::Result<Option<String>> {
    // Ignore: the alpha byte may be 0, and a premultiplied bitmap would read as black
    let bitmap = SoftwareBitmap::CreateWithAlpha(BitmapPixelFormat::Bgra8, image.w, image.h, BitmapAlphaMode::Ignore)?;
    let writer = DataWriter::new()?;
    writer.WriteBytes(&image.bgra)?;
    bitmap.CopyFromBuffer(&writer.DetachBuffer()?)?;
    let result = engine.RecognizeAsync(&bitmap)?.join()?;
    let lines: Vec<String> = result.Lines()?.into_iter().filter_map(|l| l.Text().ok().map(|t| t.to_string())).collect();
    Ok(joined(&lines))
}

#[cfg(test)]
mod tests {
    use super::{Image, dib_to_bgra, fit_dimensions, joined, prepared};

    fn dib(width: i32, height: i32, bpp: u16, rows: &[u8]) -> Vec<u8> {
        let mut d = vec![0u8; 40];
        d[0..4].copy_from_slice(&40u32.to_le_bytes());
        d[4..8].copy_from_slice(&width.to_le_bytes());
        d[8..12].copy_from_slice(&height.to_le_bytes());
        d[12..14].copy_from_slice(&1u16.to_le_bytes());
        d[14..16].copy_from_slice(&bpp.to_le_bytes());
        d.extend_from_slice(rows);
        d
    }

    #[test]
    fn a_bottom_up_32bpp_dib_flips_to_top_down() {
        // 1x2: bottom row red (B,G,R,A = 0,0,255), top row blue (255,0,0)
        let img = dib_to_bgra(&dib(1, 2, 32, &[0, 0, 255, 0, 255, 0, 0, 0])).unwrap();
        assert_eq!((img.w, img.h), (1, 2));
        assert_eq!(img.bgra, [255, 0, 0, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn a_top_down_24bpp_dib_pads_rows_and_adds_alpha() {
        // 1x1 green, row padded to 4 bytes
        let img = dib_to_bgra(&dib(1, -1, 24, &[0, 255, 0, 0])).unwrap();
        assert_eq!(img.bgra, [0, 255, 0, 255]);
    }

    #[test]
    fn a_broken_or_unsupported_dib_is_none() {
        assert!(dib_to_bgra(&[]).is_none());
        assert!(dib_to_bgra(&dib(1, 1, 8, &[0, 0, 0, 0])).is_none()); // paletted: not a screenshot
        assert!(dib_to_bgra(&dib(4, 4, 32, &[0; 8])).is_none()); // truncated pixels
        assert!(dib_to_bgra(&dib(0, 1, 32, &[0; 4])).is_none());
    }

    #[test]
    fn joined_lines_trim_trailing_blanks_and_drop_empty_ones() {
        let lines = vec!["Hello  ".to_string(), "  ".to_string(), "world".to_string()];
        assert_eq!(joined(&lines).as_deref(), Some("Hello\r\nworld"));
        assert!(joined(&["   ".to_string()]).is_none());
        assert!(joined(&[]).is_none());
    }

    #[test]
    fn fit_dimensions_shrinks_to_the_engine_limit_and_lifts_tiny_pictures() {
        assert_eq!(fit_dimensions(4000, 3000, 2600), (2600, 1950), "a big photo shrinks, not fails");
        assert_eq!(fit_dimensions(800, 600, 2600), (800, 600));
        assert_eq!(fit_dimensions(20, 10, 2600), (80, 40), "under 40px scales up");
        assert_eq!(fit_dimensions(2000, 10, 2600), (2000, 10), "scaling up would pass the limit: left alone");
        assert_eq!(fit_dimensions(0, 0, 0), (8, 8), "degenerate sizes stay sane, upscale is capped");
    }

    #[test]
    fn prepared_composites_transparency_over_white_and_resamples() {
        // 20x10: left half opaque black, right half fully transparent (junk RGB the engine must not see)
        let mut bgra = Vec::new();
        for _y in 0..10 { for x in 0..20 { bgra.extend_from_slice(if x < 10 { &[0, 0, 0, 255] } else { &[0, 0, 0, 0] }); } }
        let img = Image { w: 20, h: 10, bgra };
        let out = prepared(&img, 2600);
        assert_eq!((out.w, out.h), (80, 40), "lifted to the readable minimum");
        assert_eq!(&out.bgra[..4], &[0, 0, 0, 255], "opaque stays black");
        let last = &out.bgra[out.bgra.len() - 4..];
        assert_eq!(last, &[255, 255, 255, 255], "transparent becomes white, not black");
    }
}
