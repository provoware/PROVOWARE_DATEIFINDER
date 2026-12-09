//! Bounded, read-only raster previews. No asset protocol or arbitrary file URL.
#[cfg(target_os = "linux")]
use crate::preview_cache::{CacheKey, PreviewCache};
#[cfg(target_os = "linux")]
use std::{fs, io::Read, os::fd::AsRawFd, os::unix::fs::OpenOptionsExt, path::Path};

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_PIXELS: u64 = 16_000_000;
const MAX_SIDE: u32 = 8192;

fn dimensions_ok(width: u32, height: u32) -> bool {
    width > 0
        && height > 0
        && width <= MAX_SIDE
        && height <= MAX_SIDE
        && u64::from(width) * u64::from(height) <= MAX_PIXELS
}

fn be32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.len() < 33 {
        return None;
    }
    if be32(&bytes[8..12]) != 13 || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let dimensions = (be32(&bytes[16..20]), be32(&bytes[20..24]));
    let mut offset = 8;
    let mut has_data = false;
    while let Some(header) = bytes.get(offset..offset + 8) {
        let length = be32(&header[..4]) as usize;
        let end = offset.checked_add(12)?.checked_add(length)?;
        if end > bytes.len() || &header[4..] == b"acTL" {
            return None;
        }
        if &header[4..] == b"IDAT" {
            has_data = true;
        }
        if &header[4..] == b"IEND" {
            return (length == 0 && end == bytes.len() && has_data).then_some(dimensions);
        }
        offset = end;
    }
    None
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if !bytes.starts_with(&[0xff, 0xd8]) || !bytes.ends_with(&[0xff, 0xd9]) {
        return None;
    }
    let mut offset = 2;
    let mut dimensions = None;
    while offset < bytes.len() {
        if *bytes.get(offset)? != 0xff {
            return None;
        }
        while bytes.get(offset) == Some(&0xff) {
            offset += 1;
        }
        let marker = *bytes.get(offset)?;
        offset += 1;
        if marker == 0xda {
            // Validate the first scan header before allowing the WebView decoder.
            let length = u16::from_be_bytes([*bytes.get(offset)?, *bytes.get(offset + 1)?]);
            return (length >= 6 && offset + usize::from(length) < bytes.len())
                .then_some(dimensions)
                .flatten();
        }
        if matches!(marker, 0x00 | 0x01 | 0xd0..=0xd9) {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([
            *bytes.get(offset)?,
            *bytes.get(offset + 1)?,
        ]));
        if length < 2 {
            return None;
        }
        let segment = bytes.get(offset..offset.checked_add(length)?)?;
        if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            if !matches!(marker, 0xc0..=0xc2) || segment.len() < 8 || dimensions.is_some() {
                return None;
            }
            let height = u32::from(u16::from_be_bytes([segment[3], segment[4]]));
            let width = u32::from(u16::from_be_bytes([segment[5], segment[6]]));
            dimensions = Some((width, height));
        }
        offset += length;
    }
    None
}

fn validate_raster(bytes: &[u8], extension: &str) -> Result<(), String> {
    if bytes.len() > MAX_BYTES {
        return Err("Bild ist für die Vorschau zu groß (maximal 4 MiB).".into());
    }
    let dimensions = match extension {
        "png" => png_dimensions(bytes),
        "jpg" | "jpeg" => jpeg_dimensions(bytes),
        _ => None,
    };
    match dimensions {
        Some((width, height)) if dimensions_ok(width, height) => Ok(()),
        _ => Err("Bildformat, Bildgröße oder Bildstruktur wird nicht unterstützt.".into()),
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn read_raster(
    path: &Path,
    mut cache: Option<&mut PreviewCache>,
) -> Result<Vec<u8>, String> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg") {
        return Err("Diese Bildvorschau unterstützt derzeit PNG und JPEG.".into());
    }
    // Never follow a final symlink or block on a substituted FIFO. Check the
    // actual opened descriptor BEFORE reading (including parent-directory swaps).
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|error| format!("Bild nicht lesbar: {error}"))?;
    let actual = fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
        .map_err(|error| format!("Dateiidentität nicht prüfbar: {error}"))?;
    if actual != path {
        return Err("Dateipfad wurde verändert. Vorschau sicher abgebrochen.".into());
    }
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX_BYTES as u64 {
        return Err("Keine reguläre Bilddatei oder Bild größer als 4 MiB.".into());
    }
    let key = CacheKey::new(path, &metadata);
    if let Some(bytes) = cache.as_mut().and_then(|cache| cache.get(&key)) {
        let current = file.metadata().map_err(|error| error.to_string())?;
        if CacheKey::new(path, &current) == key && validate_raster(&bytes, &extension).is_ok() {
            return Ok(bytes);
        }
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.by_ref()
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Bild konnte nicht gelesen werden: {error}"))?;
    let current = file.metadata().map_err(|error| error.to_string())?;
    if CacheKey::new(path, &current) != key {
        return Err("Bild wurde während der Vorschau verändert.".into());
    }
    validate_raster(&bytes, &extension)?;
    if let Some(cache) = cache {
        cache.put(key, &bytes);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, animated: bool) -> Vec<u8> {
        fn chunk(bytes: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
            bytes.extend_from_slice(&(body.len() as u32).to_be_bytes());
            bytes.extend_from_slice(kind);
            bytes.extend_from_slice(body);
            bytes.extend_from_slice(&[0; 4]); // Structural fixture, not a decoded image.
        }
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = width.to_be_bytes().to_vec();
        header.extend_from_slice(&height.to_be_bytes());
        header.extend_from_slice(&[8, 2, 0, 0, 0]);
        chunk(&mut bytes, b"IHDR", &header);
        if animated {
            chunk(&mut bytes, b"acTL", &[0; 8]);
        }
        chunk(&mut bytes, b"IDAT", &[1]);
        chunk(&mut bytes, b"IEND", &[]);
        bytes
    }

    #[test]
    fn raster_bounds_and_format_are_checked() {
        assert!(validate_raster(&png(100, 100, false), "png").is_ok());
        assert!(validate_raster(&png(0, 1, false), "png").is_err());
        assert!(validate_raster(&png(8192, 8192, false), "png").is_err());
        assert!(validate_raster(&png(100, 100, true), "png").is_err());
        assert!(validate_raster(&png(100, 100, false), "jpg").is_err());
        assert!(validate_raster(b"<svg onload='alert(1)'/>", "png").is_err());
        assert!(validate_raster(&vec![0; MAX_BYTES + 1], "png").is_err());
        let mut truncated = png(10, 10, false);
        truncated.pop();
        assert!(validate_raster(&truncated, "png").is_err());
    }

    #[test]
    fn jpeg_frame_header_is_bounded() {
        let mut jpeg = vec![
            0xff, 0xd8, 0xff, 0xc0, 0, 11, 8, 0, 100, 0, 100, 1, 1, 0x11, 0, 0xff, 0xda, 0, 8, 1,
            1, 0, 0, 63, 0, 1, 0xff, 0xd9,
        ];
        assert!(validate_raster(&jpeg, "jpeg").is_ok());
        jpeg[7] = 0xff;
        assert!(validate_raster(&jpeg, "jpeg").is_err());
        assert!(validate_raster(&[0xff, 0xd8, 0xff, 0xd9], "jpeg").is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn read_rejects_symlink_and_non_regular_file() {
        use std::{os::unix::fs::symlink, time::SystemTime};
        let directory = std::env::temp_dir().join(format!(
            "dateifinder-preview-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let directory = directory.canonicalize().unwrap();
        let regular = directory.join("real.png");
        let link = directory.join("link.png");
        let not_file = directory.join("folder.png");
        fs::write(&regular, png(2, 2, false)).unwrap();
        symlink(&regular, &link).unwrap();
        fs::create_dir(&not_file).unwrap();
        let good = read_raster(&regular, None).is_ok();
        let rejected_link = read_raster(&link, None).is_err();
        let rejected_directory = read_raster(&not_file, None).is_err();
        fs::remove_dir_all(&directory).unwrap();
        assert!(good && rejected_link && rejected_directory);
    }
}
