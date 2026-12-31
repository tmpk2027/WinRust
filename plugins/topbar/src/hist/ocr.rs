//! Offline OCR index for copied images (DeskBox): Windows' own engine (`Windows.Media.Ocr`,
//! no network, no bundled model) reads each new image on a background thread; the text is kept
//! in `%APPDATA%\topbar-clip-ocr.txt` keyed by the image fingerprint, so the panel search can
//! find a picture by the words in it. No OCR language pack or a failed read is a visible state
//! on the card, never a silent success; a result that looks sensitive is masked and is neither
//! stored nor searchable (the same rule as text previews, see `classify::mask_preview`).

use super::*;
use super::classify::mask_preview;
use super::store::{dib_dims, dib_pixel_offset};

const FILE: &str = "topbar-clip-ocr.txt";
const MAX_INDEX: usize = 200;
const MAX_TEXT_BYTES: usize = 16 * 1024;
/// Windows OCR refuses pictures past its max dimension (2600 on current Windows): bigger
/// copies are shrunk to fit instead of failing outright.
const MAX_DIM: i32 = 2600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum State {
    Pending,
    Done(String),
    Empty,
    /// Text was found but looks sensitive: dropped, not stored, not searchable.
    Masked,
    /// No OCR language pack for the user's languages.
    Unavailable,
    Failed,
}

static INDEX: Mutex<Vec<(u64, State)>> = Mutex::new(Vec::new());
static LOADED: AtomicBool = AtomicBool::new(false);

/// The index key of an image card (its packed bytes + size); None for other cards.
fn fingerprint(e: &Entry) -> Option<u64> {
    match &e.content {
        Content::Image { dib, w, h, .. } => Some(dib.fingerprint() ^ ((*w as u64) << 32 | *h as u32 as u64)),
        _ => None,
    }
}

fn load_once() {
    if LOADED.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Ok(text) = std::fs::read_to_string(crate::appdata_file(FILE)) {
        if let Some(rows) = decode(&text) {
            let mut idx = INDEX.lock().unwrap_or_else(|e| e.into_inner());
            for row in rows {
                if !idx.iter().any(|(k, _)| *k == row.0) {
                    idx.push(row);
                }
            }
        }
    }
}

/// The saved index: a JSON array of `[fingerprint-hex, kind, text]`, oldest first.
/// Only Done/Empty/Masked are ever written; anything else in the file is dropped.
fn decode(text: &str) -> Option<Vec<(u64, State)>> {
    let raw: Vec<(String, String, String)> = serde_json::from_str(text.trim_start_matches('\u{feff}').trim()).ok()?;
    let mut out = Vec::new();
    for (hex, kind, body) in raw {
        let Ok(key) = u64::from_str_radix(&hex, 16) else { continue };
        let state = match kind.as_str() {
            "done" if !body.trim().is_empty() && body.len() <= MAX_TEXT_BYTES && mask_preview(&body).is_none() => State::Done(body),
            "empty" => State::Empty,
            "masked" => State::Masked,
            _ => continue,
        };
        out.retain(|(k, _)| *k != key);
        out.push((key, state));
    }
    if out.len() > MAX_INDEX {
        let excess = out.len() - MAX_INDEX;
        out.drain(..excess);
    }
    Some(out)
}

fn encode(idx: &[(u64, State)]) -> String {
    let rows: Vec<(String, &str, &str)> = idx.iter().filter_map(|(k, s)| match s {
        State::Done(t) => Some((format!("{k:016x}"), "done", t.as_str())),
        State::Empty => Some((format!("{k:016x}"), "empty", "")),
        State::Masked => Some((format!("{k:016x}"), "masked", "")),
        _ => None, // pending/unavailable/failed stay session-only: a language pack may arrive
    }).collect();
    serde_json::to_string(&rows).unwrap_or_else(|_| "[]".into())
}

fn save() {
    let text = encode(&INDEX.lock().unwrap_or_else(|e| e.into_inner()));
    let _ = winrust_common::style::write_atomic_bytes(&crate::appdata_file(FILE), (text + "\n").as_bytes());
}

pub(super) fn status(e: &Entry) -> Option<State> {
    load_once();
    let key = fingerprint(e)?;
    INDEX.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(k, _)| *k == key).map(|(_, s)| s.clone())
}

/// The searchable OCR text of a card: only a finished, non-sensitive read.
pub(super) fn search_text(e: &Entry) -> Option<String> {
    match status(e) {
        Some(State::Done(t)) => Some(t),
        _ => None,
    }
}

/// Starts OCR for every image card that has no index entry yet (new copies, and cards the
/// panel opens on). Already-known cards — including this session's failures — are left alone.
pub(super) fn queue_all(entries: &[Entry]) {
    load_once();
    for e in entries {
        let Some(key) = fingerprint(e) else { continue };
        {
            let mut idx = INDEX.lock().unwrap_or_else(|e| e.into_inner());
            if idx.iter().any(|(k, _)| *k == key) {
                continue;
            }
            idx.push((key, State::Pending));
        }
        let Content::Image { dib, .. } = &e.content else { continue };
        let dib = dib.clone();
        let started = crate::shared::spawn(move || {
            let state = dib.unpack().and_then(|b| dib_to_bgra(&b)).map_or(State::Failed, |(w, h, bgra)| recognize(w, h, &bgra));
            let persist = matches!(state, State::Done(_) | State::Empty | State::Masked);
            {
                let mut idx = INDEX.lock().unwrap_or_else(|e| e.into_inner());
                idx.retain(|(k, _)| *k != key);
                idx.push((key, state));
                if idx.len() > MAX_INDEX {
                    let excess = idx.len() - MAX_INDEX;
                    idx.drain(..excess);
                }
            }
            if persist {
                save();
            }
            unsafe { super::invalidate() };
        });
        if !started {
            let mut idx = INDEX.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(slot) = idx.iter_mut().find(|(k, _)| *k == key) {
                slot.1 = State::Failed; // never leave a card "reading…" that will not finish
            }
        }
    }
}

/// What a finished read becomes: blank is Empty, sensitive-looking text is Masked (dropped).
fn state_of_text(text: Option<String>) -> State {
    match text {
        Some(t) if !t.trim().is_empty() => {
            if mask_preview(&t).is_some() { State::Masked } else { State::Done(t.chars().take(MAX_TEXT_BYTES).collect()) }
        }
        _ => State::Empty,
    }
}

/// The card footer line for an image: its OCR words, or honestly why there are none.
pub(super) fn footer(e: &Entry) -> Option<String> {
    let (iw, ih) = match &e.content {
        Content::Image { w, h, .. } => (*w, *h),
        _ => return None,
    };
    let tag = winrust_common::t!("Изображение", "Image", zh: "图片", tw: "圖片");
    Some(match status(e) {
        Some(State::Done(t)) => {
            let first: String = t.lines().next().unwrap_or_default().chars().take(36).collect();
            winrust_common::tf!("{tag} · {iw}×{ih} · {first}", "{tag} · {iw}×{ih} · {first}", zh: "{tag} · {iw}×{ih} · 图中文字：{first}", tw: "{tag} · {iw}×{ih} · 圖中文字：{first}")
        }
        Some(State::Masked) => winrust_common::tf!("{tag} · {iw}×{ih} · текст скрыт", "{tag} · {iw}×{ih} · text hidden", zh: "{tag} · {iw}×{ih} · 图中文字已遮罩", tw: "{tag} · {iw}×{ih} · 圖中文字已遮罩"),
        Some(State::Empty) => winrust_common::tf!("{tag} · {iw}×{ih} · текста нет", "{tag} · {iw}×{ih} · no text found", zh: "{tag} · {iw}×{ih} · 图中未找到文字", tw: "{tag} · {iw}×{ih} · 圖中找不到文字"),
        Some(State::Unavailable) => winrust_common::tf!("{tag} · {iw}×{ih} · нет языкового пакета OCR", "{tag} · {iw}×{ih} · no OCR language pack", zh: "{tag} · {iw}×{ih} · OCR 不可用：未安装语言包", tw: "{tag} · {iw}×{ih} · OCR 無法使用：未安裝語言套件"),
        Some(State::Failed) => winrust_common::tf!("{tag} · {iw}×{ih} · OCR не удалось", "{tag} · {iw}×{ih} · OCR failed", zh: "{tag} · {iw}×{ih} · 图片文字识别失败", tw: "{tag} · {iw}×{ih} · 圖片文字辨識失敗"),
        _ => winrust_common::tf!("{tag} · {iw}×{ih} · распознаётся…", "{tag} · {iw}×{ih} · reading text…", zh: "{tag} · {iw}×{ih} · 正在识别图中文字…", tw: "{tag} · {iw}×{ih} · 正在辨識圖中文字…"),
    })
}

/// A copied DIB (24/32 bpp, uncompressed or bitfields) as top-down BGRA for the OCR engine,
/// shrunk to the engine's size limit. Pure: tested below.
fn dib_to_bgra(dib: &[u8]) -> Option<(i32, i32, Vec<u8>)> {
    let (w, h) = dib_dims(dib)?;
    let off = dib_pixel_offset(dib)?;
    let bpp = u16::from_le_bytes([dib[14], dib[15]]) as usize;
    if !matches!(bpp, 24 | 32) || w.checked_mul(h).is_none_or(|n| n > 64 << 20) {
        return None;
    }
    let signed_h = i32::from_le_bytes(dib[8..12].try_into().ok()?);
    let stride = (bpp * w as usize).div_ceil(32) * 4;
    if dib.len() < off + stride * h as usize {
        return None;
    }
    let scale = (MAX_DIM as f32 / w.max(h) as f32).min(1.0);
    let (ow, oh) = (((w as f32 * scale) as i32).max(1), ((h as f32 * scale) as i32).max(1));
    let bytes = bpp / 8;
    let mut bgra = vec![0u8; ow as usize * oh as usize * 4];
    for y in 0..oh as usize {
        let sy = y * h as usize / oh as usize;
        let from = if signed_h < 0 { sy } else { h as usize - 1 - sy };
        let row = &dib[off + from * stride..];
        for x in 0..ow as usize {
            let sx = x * w as usize / ow as usize;
            let (src, dst) = (&row[sx * bytes..sx * bytes + 3], (y * ow as usize + x) * 4);
            bgra[dst..dst + 3].copy_from_slice(src);
            bgra[dst + 3] = 255;
        }
    }
    Some((ow, oh, bgra))
}

/// Windows' own offline OCR. Unavailable = no language pack; Failed = the engine errored.
fn recognize(w: i32, h: i32, bgra: &[u8]) -> State {
    use windows::{
        Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Storage::Streams::DataWriter,
        Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() else {
        return State::Unavailable;
    };
    let read = || -> windows::core::Result<Option<String>> {
        let bitmap = SoftwareBitmap::CreateWithAlpha(BitmapPixelFormat::Bgra8, w, h, BitmapAlphaMode::Ignore)?;
        let writer = DataWriter::new()?;
        writer.WriteBytes(bgra)?;
        bitmap.CopyFromBuffer(&writer.DetachBuffer()?)?;
        let result = engine.RecognizeAsync(&bitmap)?.join()?;
        let lines: Vec<String> = result.Lines()?.into_iter().filter_map(|l| l.Text().ok().map(|t| t.to_string())).collect();
        let kept: Vec<&str> = lines.iter().map(|l| l.trim_end()).filter(|l| !l.trim().is_empty()).collect();
        Ok((!kept.is_empty()).then(|| kept.join("\n")))
    };
    match read() {
        Ok(text) => state_of_text(text),
        Err(_) => State::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dib(width: i32, height: i32, bpp: u16, rows: &[u8]) -> Vec<u8> {
        let mut d = vec![0u8; 40];
        d[0..4].copy_from_slice(&40u32.to_le_bytes());
        d[4..8].copy_from_slice(&width.to_le_bytes());
        d[8..12].copy_from_slice(&height.to_le_bytes());
        d[14..16].copy_from_slice(&bpp.to_le_bytes());
        d.extend_from_slice(rows);
        d
    }

    #[test]
    fn dib_becomes_top_down_bgra_and_shrinks_to_the_engine_limit() {
        let (w, h, bgra) = dib_to_bgra(&dib(1, 2, 32, &[0, 0, 255, 0, 255, 0, 0, 0])).unwrap();
        assert_eq!((w, h), (1, 2));
        assert_eq!(bgra, [255, 0, 0, 255, 0, 0, 255, 255], "bottom-up flips");
        assert_eq!(dib_to_bgra(&dib(1, -1, 24, &[0, 255, 0, 0])).unwrap().2, [0, 255, 0, 255]);
        assert!(dib_to_bgra(&dib(1, -1, 8, &[0, 0, 0, 0])).is_none(), "paletted: not read");
        let big = dib(5200, -100, 32, &vec![7u8; 5200 * 100 * 4]);
        let (w, h, _) = dib_to_bgra(&big).unwrap();
        assert_eq!((w, h), (2600, 50), "shrunk to the OCR size limit");
    }

    #[test]
    fn index_round_trips_and_never_stores_a_failure_or_a_secret() {
        let idx = vec![(1u64, State::Done("hello 世界".into())), (2, State::Empty), (3, State::Masked), (4, State::Unavailable), (5, State::Failed)];
        let back = decode(&encode(&idx)).unwrap();
        assert_eq!(back, idx[..3].to_vec(), "unavailable/failed are session-only");
        assert_eq!(decode("not json"), None);
        let smuggled = decode(r#"[["0000000000000009","done","password: hunter2"],["zz","done","x"],["000000000000000a","failed",""]]"#).unwrap();
        assert!(smuggled.is_empty(), "a sensitive or unknown row in the file is dropped");
    }

    #[test]
    fn a_sensitive_read_is_masked_and_dropped() {
        assert_eq!(state_of_text(Some("meeting at noon".into())), State::Done("meeting at noon".into()));
        assert_eq!(state_of_text(Some("验证码 123456".into())), State::Masked);
        assert_eq!(state_of_text(Some("  \n".into())), State::Empty);
        assert_eq!(state_of_text(None), State::Empty);
    }
}
