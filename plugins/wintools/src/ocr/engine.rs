//! Getting pixels for OCR (clipboard DIB, or an image file through GDI+) and Windows' own OCR engine
//! (`Windows.Media.Ocr`, the one Snipping Tool uses; the same call topbar's snip overlay makes).
use crate::gui::{HWND, w};
use std::ptr::null_mut;
use windows::{
    Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
};
// Named imports, not globs: GdiPlus::* exports an `Ok` constant (GpStatus) that shadows Result::Ok.
use windows_sys::Win32::{
    Graphics::GdiPlus::{
        GdipCreateBitmapFromScan0, GdipDeleteGraphics, GdipDisposeImage, GdipDrawImageRectI, GdipGetImageGraphicsContext,
        GdipGetImageHeight, GdipGetImageWidth, GdipLoadImageFromFile, GdiplusShutdown, GdiplusStartup, GdiplusStartupInput,
        GpBitmap, GpGraphics, GpImage,
    },
    System::{
        DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard},
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
    },
};
use winrust_common::{t, tf};

/// Top-down rows of `w × h` BGRA pixels.
pub(super) struct Image {
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) bgra: Vec<u8>,
}

const MAX_PIXELS: usize = 64 << 20; // a screenshot is a few megapixels; more is not a picture to read

fn no_image() -> String {
    t!("В буфере обмена нет картинки. Скопируйте картинку или откройте файл изображения.", "There is no image on the clipboard. Copy an image, or open an image file.", zh: "剪贴板里没有图片。请复制一张图片，或打开图片文件。", tw: "剪貼簿裡沒有圖片。請複製一張圖片，或開啟圖片檔案。").into()
}

/// The clipboard image (CF_DIB), as BGRA.
pub(super) fn from_clipboard(owner: HWND) -> Result<Image, String> {
    const CF_DIB: u32 = 8;
    unsafe {
        if IsClipboardFormatAvailable(CF_DIB) == 0 || OpenClipboard(owner) == 0 {
            return Err(no_image());
        }
        let mut dib = None;
        let h = GetClipboardData(CF_DIB);
        if !h.is_null() {
            let len = GlobalSize(h as _);
            let p = GlobalLock(h as _) as *const u8;
            if !p.is_null() && (40..=MAX_PIXELS * 4 + 4096).contains(&len) {
                dib = Some(std::slice::from_raw_parts(p, len).to_vec());
            }
            if !p.is_null() {
                GlobalUnlock(h as _);
            }
        }
        CloseClipboard();
        dib.and_then(|d| dib_to_bgra(&d)).ok_or_else(no_image)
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

/// An image file decoded by GDI+ (png/jpg/bmp/gif/…), as BGRA.
pub(super) fn from_file(path: &std::path::Path) -> Result<Image, String> {
    const ARGB32: i32 = 0x0026_200A; // PixelFormat32bppARGB: BGRA in memory
    let name = path.display().to_string();
    let failed = || tf!("Не удалось открыть картинку «{name}»", "Could not open the image '{name}'", zh: "无法打开图片“{name}”", tw: "無法開啟圖片「{name}」");
    unsafe {
        let (mut token, mut input): (usize, GdiplusStartupInput) = (0, std::mem::zeroed());
        input.GdiplusVersion = 1;
        if GdiplusStartup(&mut token, &input, null_mut()) != 0 {
            return Err(failed());
        }
        let mut img: *mut GpImage = null_mut();
        let opened = GdipLoadImageFromFile(w(&name).as_ptr(), &mut img) == 0 && !img.is_null();
        let (mut iw, mut ih) = (0u32, 0u32);
        if opened {
            GdipGetImageWidth(img, &mut iw);
            GdipGetImageHeight(img, &mut ih);
        }
        let (w, h) = (iw as i32, ih as i32);
        let fits = opened && iw > 0 && ih > 0 && (iw as usize).saturating_mul(ih as usize) <= MAX_PIXELS;
        let mut bgra = if fits { vec![0u8; iw as usize * ih as usize * 4] } else { Vec::new() };
        let mut bmp: *mut GpBitmap = null_mut();
        let mut gr: *mut GpGraphics = null_mut();
        let drawn = fits
            && GdipCreateBitmapFromScan0(w, h, w * 4, ARGB32, bgra.as_mut_ptr(), &mut bmp) == 0 && !bmp.is_null()
            && GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut gr) == 0 && !gr.is_null()
            && GdipDrawImageRectI(gr, img, 0, 0, w, h) == 0;
        if !gr.is_null() {
            GdipDeleteGraphics(gr); // deleting the context flushes the drawing into our buffer
        }
        if !bmp.is_null() {
            GdipDisposeImage(bmp as *mut GpImage);
        }
        if !img.is_null() {
            GdipDisposeImage(img);
        }
        GdiplusShutdown(token);
        if drawn {
            for px in bgra.chunks_exact_mut(4) {
                px[3] = 255; // a transparent picture still has letters to read
            }
            Ok(Image { w, h, bgra })
        } else {
            Err(failed())
        }
    }
}

/// The engine's lines as one block, trailing blanks trimmed; None when there is nothing to show.
fn joined(lines: &[String]) -> Option<String> {
    let kept: Vec<&str> = lines.iter().map(|l| l.trim_end()).filter(|l| !l.trim().is_empty()).collect();
    (!kept.is_empty()).then(|| kept.join("\r\n"))
}

/// Recognizes `image` on the calling thread (the window runs it on a thread of its own: the call waits).
/// Ok(None) = no text in the picture; Err says why not, in words.
pub(super) fn recognize(image: &Image) -> Result<Option<String>, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() else {
        return Err(t!("Распознавание текста Windows недоступно: не установлен языковой пакет OCR. Добавьте язык в параметрах Windows (Время и язык → Язык и регион).", "Windows text recognition is not available: no OCR language pack is installed. Add a language in Windows Settings (Time & language → Language & region).", zh: "Windows 文本识别不可用：未安装 OCR 语言包。请在 Windows 设置中添加语言（时间和语言 → 语言和区域）。", tw: "Windows 文字辨識無法使用：未安裝 OCR 語言套件。請在 Windows 設定中新增語言（時間與語言 → 語言與地區）。").into());
    };
    read(&engine, image).map_err(|e| {
        let e = e.to_string();
        tf!("Не удалось распознать текст: {e}", "Could not read the text: {e}", zh: "无法识别文本：{e}", tw: "無法辨識文字：{e}")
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
    use super::{dib_to_bgra, joined};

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
}
