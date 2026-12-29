//! Files and pictures on the clipboard. Text is left to the text box.
use std::{path::PathBuf, time::Duration};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW,
};
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::UI::Shell::DragQueryFileW;
use windows_sys::core::w;

const DIB: u32 = 8;
const TEXT: u32 = 13;
const FILES: u32 = 15;

pub enum Pasted {
    Files(Vec<PathBuf>),
    Png(Vec<u8>),
}

fn png_format() -> u32 {
    // SAFETY: a static null-terminated name.
    unsafe { RegisterClipboardFormatW(w!("PNG")) }
}
fn has(format: u32) -> bool {
    // SAFETY: a query that takes no pointers.
    unsafe { IsClipboardFormatAvailable(format) != 0 }
}

/// Spreadsheets and documents copy a picture next to their text. Text wins.
pub fn has_attachment() -> bool {
    has(FILES) || !has(TEXT) && (has(DIB) || has(png_format()))
}

struct Open;
impl Open {
    fn new() -> Option<Self> {
        // Another app can hold the clipboard for a moment.
        for _ in 0..12 {
            // SAFETY: no owner window. Closed by Drop on this thread.
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                return Some(Self);
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        None
    }
    fn bytes(&self, format: u32) -> Option<Vec<u8>> {
        // SAFETY: the clipboard owns the memory, which stays valid while it is
        // open and locked. It is copied before unlocking.
        unsafe {
            let handle = GetClipboardData(format);
            if handle.is_null() {
                return None;
            }
            let start = GlobalLock(handle) as *const u8;
            if start.is_null() {
                return None;
            }
            let copy = std::slice::from_raw_parts(start, GlobalSize(handle)).to_vec();
            GlobalUnlock(handle);
            Some(copy)
        }
    }
    fn files(&self) -> Vec<PathBuf> {
        use std::os::windows::ffi::OsStringExt;
        // SAFETY: the drop handle belongs to the open clipboard, and each
        // buffer is sized by the preceding length query.
        unsafe {
            let drop = GetClipboardData(FILES);
            if drop.is_null() {
                return Vec::new();
            }
            let count = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
            (0..count)
                .map(|i| {
                    let length = DragQueryFileW(drop, i, std::ptr::null_mut(), 0);
                    let mut name = vec![0u16; length as usize + 1];
                    let length = DragQueryFileW(drop, i, name.as_mut_ptr(), name.len() as u32);
                    std::ffi::OsString::from_wide(&name[..length as usize]).into()
                })
                .collect()
        }
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: paired with OpenClipboard on this thread.
        unsafe { CloseClipboard() };
    }
}

/// Converts pictures, so call it off the UI thread.
pub fn read() -> Option<Pasted> {
    let (png, dib) = {
        let clipboard = Open::new()?;
        let files = clipboard.files();
        if !files.is_empty() {
            return Some(Pasted::Files(files));
        }
        match clipboard.bytes(png_format()) {
            Some(png) => (Some(png), None),
            None => (None, clipboard.bytes(DIB)),
        }
    };
    png.or_else(|| to_png(&dib?)).map(Pasted::Png)
}

fn to_png(dib: &[u8]) -> Option<Vec<u8>> {
    let cursor = std::io::Cursor::new(dib);
    let decoder = image::codecs::bmp::BmpDecoder::new_without_file_header(cursor).ok()?;
    let picture = image::DynamicImage::from_decoder(decoder).ok()?;
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipboard_bitmaps_become_png() {
        // A 2 by 1 bitmap at 32 bits per pixel, with rows padded as Windows does.
        let mut dib = Vec::new();
        for value in [40u32, 2, 1, 1 | 32 << 16, 0, 8, 0, 0, 0, 0] {
            dib.extend(value.to_le_bytes());
        }
        dib.extend([1, 2, 3, 0, 4, 5, 6, 0]);
        let png = to_png(&dib).unwrap();
        let picture = image::load_from_memory(&png).unwrap().into_rgb8();
        assert_eq!(picture.into_raw(), [3, 2, 1, 6, 5, 4]);
        assert!(to_png(&dib[..20]).is_none());
    }
}
