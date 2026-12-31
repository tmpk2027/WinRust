//! WIC decode / scale / PNG encode for the collage, reusing the `windows` imaging the
//! explorer already links (details pane sizes, menu masks) — no new dependency. Pictures
//! are decoded upright (EXIF orientation, as in photoview), scaled with WIC's high-quality
//! cubic filter, and the finished canvas is written as one PNG.

use std::{path::Path, ptr};
use windows::{
    Win32::{Foundation::{E_OUTOFMEMORY, GENERIC_READ, GENERIC_WRITE}, Graphics::Imaging::*, System::Com::*},
    core::{Error, HSTRING, Interface, Result},
};

use super::plan::Bg;

const MAX_SOURCE_PIXELS: u64 = 250_000_000; // as photoview: past any camera, keeps allocations sane

/// COM (MTA) for this thread, uninitialized when the guard drops. The collage runs on its
/// own thread, which has no COM yet.
pub(super) struct ComGuard(bool);

impl Drop for ComGuard {
    fn drop(&mut self) { if self.0 { unsafe { CoUninitialize() }; } }
}

pub(super) fn com_guard() -> ComGuard {
    ComGuard(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() })
}

fn factory() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// EXIF orientation (1..8) -> the WIC transform that makes the picture upright (photoview's
/// table: WIC applies flips before rotation).
fn transform(orientation: u16) -> i32 {
    match orientation {
        2 => 8, 3 => 2, 4 => 16, 5 => 3 | 8, 6 => 1, 7 => 1 | 8, 8 => 3, _ => 0,
    }
}

fn orientation(decoder: &IWICBitmapDecoder, frame: &IWICBitmapFrameDecode) -> u16 {
    unsafe {
        frame.GetMetadataQueryReader().and_then(|q| {
            let mut v = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::default();
            let tiff = decoder.GetContainerFormat()? == GUID_ContainerFormatTiff;
            q.GetMetadataByName(if tiff { windows::core::w!("/ifd/{ushort=274}") }
                                else { windows::core::w!("/app1/ifd/{ushort=274}") }, &mut v)?;
            u16::try_from(&v)
        }).unwrap_or(1)
    }
}

/// The picture upright, as a WIC source in `format`, with its pixel size.
fn upright(path: &Path, format: &windows::core::GUID) -> Result<(IWICBitmapSource, u32, u32)> {
    unsafe {
        let f = factory()?;
        let decoder = f.CreateDecoderFromFilename(&HSTRING::from(path.to_string_lossy().as_ref()),
                                                  None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let convert = f.CreateFormatConverter()?;
        convert.Initialize(&frame, format, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut source: IWICBitmapSource = convert.cast()?;
        let t = transform(orientation(&decoder, &frame));
        if t != 0 {
            let rotated = f.CreateBitmapFlipRotator()?;
            rotated.Initialize(&source, WICBitmapTransformOptions(t))?;
            source = rotated.cast()?;
        }
        let (mut w, mut h) = (0u32, 0u32);
        source.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || w as u64 * h as u64 > MAX_SOURCE_PIXELS {
            return Err(Error::from_hresult(E_OUTOFMEMORY));
        }
        Ok((source, w, h))
    }
}

/// The picture's upright pixel size, without decoding it whole.
pub(super) fn dims(path: &Path) -> std::result::Result<(u32, u32), String> {
    upright(path, &GUID_WICPixelFormat32bppBGRA)
        .map(|(_, w, h)| (w, h))
        .map_err(|e| e.to_string())
}

/// `path` rendered into exactly `cell_w` x `cell_h` BGRA, cover-style: the centre of the
/// picture with the cell's aspect is clipped first (grid cells and capped panoramas crop;
/// a row/column cell already has the picture's aspect, so nothing is lost), then scaled.
/// Clipping before scaling keeps the intermediate at cell size however extreme the source.
/// Over an opaque background the picture is premultiplied and composited onto it; over a
/// transparent one its alpha is kept.
pub(super) fn render(path: &Path, cell_w: u32, cell_h: u32, bg: Bg)
    -> std::result::Result<Vec<u8>, String>
{
    render_inner(path, cell_w, cell_h, bg).map_err(|e| e.to_string())
}

fn render_inner(path: &Path, cell_w: u32, cell_h: u32, bg: Bg) -> Result<Vec<u8>> {
    let format = if bg == Bg::Transparent { &GUID_WICPixelFormat32bppBGRA }
                 else { &GUID_WICPixelFormat32bppPBGRA };
    let (source, w, h) = upright(path, format)?;
    // the centred source rectangle with the cell's aspect
    let (crop_w, crop_h) = if w as u64 * cell_h as u64 > h as u64 * cell_w as u64 {
        (((h as u64 * cell_w as u64) / cell_h as u64).max(1) as u32, h)
    } else {
        (w, ((w as u64 * cell_h as u64) / cell_w as u64).max(1) as u32)
    };
    let mut pixels = vec![0u8; cell_w as usize * cell_h as usize * 4];
    unsafe {
        let f = factory()?;
        let mut source = source;
        if (crop_w, crop_h) != (w, h) {
            let clipper = f.CreateBitmapClipper()?;
            let rect = WICRect { X: ((w - crop_w) / 2) as i32, Y: ((h - crop_h) / 2) as i32,
                                 Width: crop_w as i32, Height: crop_h as i32 };
            clipper.Initialize(&source, &rect)?;
            source = clipper.cast()?;
        }
        if (cell_w, cell_h) == (crop_w, crop_h) {
            source.CopyPixels(ptr::null(), cell_w * 4, &mut pixels)?;
        } else {
            let scaler = f.CreateBitmapScaler()?;
            if scaler.Initialize(&source, cell_w, cell_h, WICBitmapInterpolationModeHighQualityCubic).is_err() {
                scaler.Initialize(&source, cell_w, cell_h, WICBitmapInterpolationModeFant)?;
            }
            scaler.CopyPixels(ptr::null(), cell_w * 4, &mut pixels)?;
        }
    }
    if bg != Bg::Transparent { composite_over(&mut pixels, bg.bgra()); }
    Ok(pixels)
}

/// Premultiplied BGRA made opaque over `bg` (photoview's composite).
fn composite_over(bgra: &mut [u8], bg: [u8; 4]) {
    for p in bgra.as_chunks_mut::<4>().0 {
        if p[3] == 255 { continue; }
        let inv = 255 - p[3] as u32;
        for c in 0..3 { p[c] = (p[c] as u32 + bg[c] as u32 * inv / 255).min(255) as u8; }
        p[3] = 255;
    }
}

/// The canvas as a PNG at `path` (which the caller has already chosen as a free name and
/// writes via a temporary, so an original is never overwritten).
pub(super) fn encode_png(path: &Path, width: u32, height: u32, bgra: &[u8])
    -> std::result::Result<(), String>
{
    encode_inner(path, width, height, bgra).map_err(|e| e.to_string())
}

fn encode_inner(path: &Path, width: u32, height: u32, bgra: &[u8]) -> Result<()> {
    unsafe {
        let f = factory()?;
        let stream = f.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path.to_string_lossy().as_ref()), GENERIC_WRITE.0)?;
        let encoder = f.CreateEncoder(&GUID_ContainerFormatPng, ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let frame = frame.ok_or_else(|| Error::from_hresult(E_OUTOFMEMORY))?;
        frame.Initialize(options.as_ref())?;
        frame.SetSize(width, height)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        if format != GUID_WICPixelFormat32bppBGRA {
            // the encoder would reinterpret our bytes in another layout: refuse, don't write a wrong picture
            return Err(Error::from_hresult(E_OUTOFMEMORY));
        }
        frame.WritePixels(height, width * 4, bgra)?;
        frame.Commit()?;
        encoder.Commit()
    }
}
