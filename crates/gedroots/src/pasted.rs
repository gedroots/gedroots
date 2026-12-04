//! Images brought in from elsewhere for Record Entry: a screenshot or an image copied in a browser
//! (pasted), image files copied in the file manager, or files dropped on the window.
//!
//! The clipboard is read only when the user pastes (Edit › Paste, ⌘V / Ctrl+V): macOS warns about
//! any other read. An image copied as data is written to the app's cache as a JPEG and becomes a
//! file like any other; on save it is named and placed according to File Settings › Media, or
//! moved beside the `.ged` when the file has no naming rule (see [`relocate`]).

use gpui_kit::{App, ClipboardEntry, ImageFormat};
use std::path::{Path, PathBuf};

/// Folder of the pasted images until the record is saved.
pub fn cache_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("GEDRoots").join("pasted")
}

/// Can this file be a record's image?
pub fn is_record_file(p: &Path) -> bool {
    let mime = gedcom::mime_for(&p.to_string_lossy());
    p.is_file() && (mime.starts_with("image/") || mime == "application/pdf")
}

/// The images (or PDFs) that the clipboard holds, as files; empty when it holds none (text: the
/// paste goes on to the focused field). `Err`: an image that could not be read or written.
pub fn read_clipboard(cx: &App) -> Result<Vec<PathBuf>, String> {
    // macOS: GPUI returns the text alone when there is text, and Safari or Firefox put the
    // image's address as text beside the image: the image types are read first.
    #[cfg(target_os = "macos")]
    if let Some((bytes, format)) = macos::image() {
        return store(&bytes, format).map(|p| vec![p]);
    }
    let Some(item) = cx.read_from_clipboard() else { return Ok(vec![]) };
    let mut files = Vec::new();
    for entry in item.entries() {
        match entry {
            ClipboardEntry::Image(img) => return store(&img.bytes, img.format).map(|p| vec![p]),
            ClipboardEntry::ExternalPaths(paths) => files.extend(paths.paths().iter().cloned()),
            // Files copied in a Linux file manager arrive as `file://` addresses, one per line.
            ClipboardEntry::String(s) => files.extend(file_urls(s.text())),
        }
    }
    files.retain(|p| is_record_file(p));
    Ok(files)
}

/// `file://` addresses (or absolute paths) of a copied file list.
fn file_urls(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map_while(|l| match l.strip_prefix("file://") {
            Some(rest) => Some(PathBuf::from(percent_decode(rest))),
            None if Path::new(l).is_absolute() => Some(PathBuf::from(l)),
            None => None,
        })
        .collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Writes a pasted image to the cache: a JPEG is kept as it is, any other format (PNG screenshot,
/// TIFF from macOS, BMP from Windows) becomes a JPEG at quality 90, like the pages extracted from
/// PDFs: an archive scan is a photograph.
pub fn store(bytes: &[u8], format: ImageFormat) -> Result<PathBuf, String> {
    let dir = cache_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = chrono::Local::now().format("%Y-%m-%d %H.%M.%S");
    let mut path = dir.join(format!("{} {stamp}.jpg", crate::t!("paste.file_name")));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{} {stamp} ({n}).jpg", crate::t!("paste.file_name")));
        n += 1;
    }
    if format == ImageFormat::Jpeg {
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        return Ok(path);
    }
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    // Transparency (a PNG cut from a page) on white, as on paper.
    let rgba = img.to_rgba8();
    let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
    for (d, s) in rgb.pixels_mut().zip(rgba.pixels()) {
        let a = u16::from(s[3]);
        for c in 0..3 {
            d[c] = ((u16::from(s[c]) * a + 255 * (255 - a)) / 255) as u8;
        }
    }
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode_image(&rgb).map_err(|e| e.to_string())?;
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(path)
}

/// A file with no naming rule keeps its path: a pasted image, still in the cache, moves beside the
/// `.ged` instead (`base`), under the same name. Returns the new value of the file.
pub fn relocate(file: &str, base: &Path) -> Option<String> {
    let p = Path::new(file);
    if !p.starts_with(cache_dir()) {
        return None;
    }
    let name = p.file_name()?;
    let mut dest = base.join(name);
    let mut n = 2;
    while dest.exists() {
        let stem = p.file_stem()?.to_string_lossy();
        dest = base.join(format!("{stem} ({n}).jpg"));
        n += 1;
    }
    if std::fs::rename(p, &dest).is_err() {
        std::fs::copy(p, &dest).ok()?;
        let _ = std::fs::remove_file(p);
    }
    Some(dest.strip_prefix(base).ok()?.to_string_lossy().replace('\\', "/"))
}

#[cfg(target_os = "macos")]
mod macos {
    use gpui_kit::ImageFormat;
    use objc2_app_kit::NSPasteboard;
    use objc2_foundation::NSString;

    /// The image data of the general pasteboard, whatever text sits beside it.
    pub fn image() -> Option<(Vec<u8>, ImageFormat)> {
        let pb = NSPasteboard::generalPasteboard();
        let types = pb.types()?;
        for (uti, format) in
            [("public.jpeg", ImageFormat::Jpeg), ("public.png", ImageFormat::Png), ("public.tiff", ImageFormat::Tiff)]
        {
            let t = NSString::from_str(uti);
            if types.containsObject(&t)
                && let Some(data) = pb.dataForType(&t)
            {
                return Some((data.to_vec(), format));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_file_lists() {
        let files = file_urls("file:///home/a/Acte%20n%C2%B012.jpg\r\nfile:///home/a/b.png\n");
        assert_eq!(files, [PathBuf::from("/home/a/Acte n°12.jpg"), PathBuf::from("/home/a/b.png")]);
        // Ordinary text is not a file list.
        assert!(file_urls("Jean GUYOT").is_empty());
        assert!(file_urls("https://archives.example.org/ark:/1/v2").is_empty());
    }

    #[test]
    fn pasted_png_becomes_jpeg() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(4, 3, image::Rgba([10, 20, 30, 0]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let p = store(&png, ImageFormat::Png).unwrap();
        assert_eq!(p.extension().unwrap(), "jpg");
        let back = image::open(&p).unwrap().to_rgb8();
        assert_eq!((back.width(), back.height()), (4, 3));
        // Transparent pixels land on white.
        assert!(back.pixels().all(|px| px[0] > 240));
        let base = tempdir();
        let v = relocate(&p.to_string_lossy(), &base).unwrap();
        assert!(base.join(&v).is_file() && !p.exists());
        // A file chosen elsewhere is left alone.
        assert!(relocate("/elsewhere/a.jpg", &base).is_none());
    }

    fn tempdir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("gr-pasted-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}
