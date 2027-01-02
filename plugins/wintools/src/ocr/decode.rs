//! Decoding a picture for OCR through WIC (the codecs Windows itself has: png/jpg/bmp/gif/tiff,
//! and webp/heic/avif when their codec is installed): the picture comes out upright (EXIF
//! orientation, so a phone photo is not read sideways) as top-down BGRA. This replaces the old
//! GDI+ decode, which could not open webp at all and ignored EXIF. No new dependency: the
//! `windows` crate the OCR engine already needs carries WIC behind one more feature.
use super::engine::{Image, MAX_PIXELS};
use std::{os::windows::ffi::OsStrExt, path::Path};
use windows::{
    Win32::{Foundation::{E_OUTOFMEMORY, GENERIC_READ}, Graphics::Imaging::*, System::Com::*},
    core::{Error, HSTRING, Interface, Result},
};
use winrust_common::{t, tf};

fn factory() -> Result<IWICImagingFactory> {
    unsafe {
        // the OCR worker thread starts with no COM (recognize() initializes it only after the
        // decode); without this CoCreateInstance fails with COINIT_NOTINITIALIZED on every file
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
    }
}

/// EXIF orientation (1..8) -> the WIC transform that makes the picture upright (the same table
/// collage/photoview use: WIC applies flips before rotation).
fn transform(orientation: u16) -> i32 {
    match orientation {
        2 => 8, 3 => 2, 4 => 16, 5 => 3 | 8, 6 => 1, 7 => 1 | 8, 8 => 3, _ => 0,
    }
}

fn orientation(decoder: &IWICBitmapDecoder, frame: &IWICBitmapFrameDecode) -> u16 {
    unsafe {
        frame.GetMetadataQueryReader().and_then(|q| {
            let mut v = StructuredStorage::PROPVARIANT::default();
            let tiff = decoder.GetContainerFormat()? == GUID_ContainerFormatTiff;
            q.GetMetadataByName(if tiff { windows::core::w!("/ifd/{ushort=274}") }
                                else { windows::core::w!("/app1/ifd/{ushort=274}") }, &mut v)?;
            u16::try_from(&v)
        }).unwrap_or(1)
    }
}

/// One decoder's first frame, upright, as BGRA. A multi-frame picture (animated gif/tiff)
/// is read by its first frame only: OCR of every frame is not promised anywhere.
fn pixels(decoder: &IWICBitmapDecoder) -> Result<Image> {
    unsafe {
        let f = factory()?;
        let frame = decoder.GetFrame(0)?;
        let convert = f.CreateFormatConverter()?;
        convert.Initialize(&frame, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut source: IWICBitmapSource = convert.cast()?;
        let t = transform(orientation(decoder, &frame));
        if t != 0 {
            let rotated = f.CreateBitmapFlipRotator()?;
            rotated.Initialize(&source, WICBitmapTransformOptions(t))?;
            source = rotated.cast()?;
        }
        let (mut w, mut h) = (0u32, 0u32);
        source.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || w as usize * h as usize > MAX_PIXELS {
            return Err(Error::from_hresult(E_OUTOFMEMORY));
        }
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        source.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
        Ok(Image { w: w as i32, h: h as i32, bgra })
    }
}

/// Formats whose WIC codec is a separate Store extension on many machines: when one of these
/// fails to open, the honest next step is installing that codec, not retrying.
fn needs_codec(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| matches!(
        ext.to_ascii_lowercase().as_str(), "webp" | "heic" | "heif" | "avif"))
}

/// An image file, decoded by WIC. The path goes to WIC as UTF-16 exactly as it is (Chinese
/// names, and names that are not valid UTF-8, both survive); the error names the file and
/// Windows' own reason, plus the codec hint for the formats that may lack one.
pub(super) fn from_file(path: &Path) -> std::result::Result<Image, String> {
    let name = path.display().to_string();
    let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    let read = || -> Result<Image> {
        let decoder = unsafe {
            factory()?.CreateDecoderFromFilename(&HSTRING::from_wide(&wide), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?
        };
        pixels(&decoder)
    };
    read().map_err(|e| {
        let reason = e.to_string();
        let mut msg = tf!("Не удалось открыть картинку «{name}»: {reason}", "Could not open the image '{name}': {reason}", zh: "无法打开图片“{name}”：{reason}", tw: "無法開啟圖片「{name}」：{reason}");
        if needs_codec(&name) {
            msg.push_str(t!(" Для этого формата нужен кодек из Microsoft Store (WebP / HEIF / AVIF).", " This format needs its codec from the Microsoft Store (WebP / HEIF / AVIF).", zh: "这种格式需要从 Microsoft Store 安装对应编解码器（WebP / HEIF / AVIF）。", tw: "這種格式需要從 Microsoft Store 安裝對應編解碼器（WebP / HEIF / AVIF）。"));
        }
        msg
    })
}

/// Picture bytes (the clipboard's PNG format), decoded by WIC from memory.
pub(super) fn from_bytes(bytes: &[u8]) -> Option<Image> {
    let read = || -> Result<Image> {
        unsafe {
            let f = factory()?;
            let stream = f.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let decoder = f.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            pixels(&decoder)
        }
    };
    read().ok()
}

#[cfg(test)]
mod tests {
    use super::{needs_codec, transform};

    #[test]
    fn exif_orientations_map_to_the_upright_transform() {
        assert_eq!([1, 2, 3, 4, 5, 6, 7, 8, 0, 9].map(transform), [0, 8, 2, 16, 11, 1, 9, 3, 0, 0]);
    }

    #[test]
    fn only_store_codec_formats_get_the_codec_hint() {
        for name in ["a.webp", "照片.HEIC", "a.heif", "a.avif"] {
            assert!(needs_codec(name), "{name}");
        }
        for name in ["a.png", "a.jpg", "a.bmp", "noext", "a.webp.txt"] {
            assert!(!needs_codec(name), "{name}");
        }
    }
}
