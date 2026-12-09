//! Bounded local media preview; no filesystem URL, cache, or external process.
use std::{
    fs,
    io::Read,
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::Path,
};

const MAX_BYTES: u64 = 16 * 1024 * 1024;

pub(crate) fn read_media(path: &Path) -> Result<Vec<u8>, String> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(
        extension.as_str(),
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "mp4" | "webm" | "ogv" | "mov" | "mkv"
    ) {
        return Err("Dieses Medienformat wird nicht unterstützt.".into());
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|error| format!("Medium nicht lesbar: {error}"))?;
    let actual = fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
        .map_err(|error| format!("Dateiidentität nicht prüfbar: {error}"))?;
    if actual != path {
        return Err("Dateipfad wurde verändert. Vorschau sicher abgebrochen.".into());
    }
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_BYTES {
        return Err("Keine reguläre Mediendatei oder außerhalb des 16-MiB-Limits.".into());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    (&file)
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Medium konnte nicht gelesen werden: {error}"))?;
    let current = file.metadata().map_err(|error| error.to_string())?;
    if bytes.len() as u64 != metadata.len()
        || current.len() != metadata.len()
        || current.modified().map_err(|error| error.to_string())?
            != metadata.modified().map_err(|error| error.to_string())?
    {
        return Err("Medium wurde während der Vorschau verändert.".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn bounded_read_rejects_symlinks_oversize_empty_and_other_extensions() {
        let dir = tempfile::tempdir().expect("temporary test directory");
        let root = dir.path().canonicalize().expect("canonical path");
        let path = root.join("sample.wav");
        fs::write(&path, b"RIFF-test").expect("fixture");
        assert_eq!(read_media(&path).expect("bounded read"), b"RIFF-test");
        let link = root.join("link.wav");
        symlink(&path, &link).expect("symlink");
        assert!(read_media(&link).is_err());
        let other = root.join("secret.txt");
        fs::write(&other, b"not media").expect("fixture");
        assert!(read_media(&other).is_err());
        let large = root.join("large.mp4");
        fs::File::create(&large)
            .expect("fixture")
            .set_len(MAX_BYTES + 1)
            .expect("sparse oversized file");
        assert!(read_media(&large).is_err());
        let empty = root.join("empty.ogg");
        fs::File::create(&empty).expect("fixture");
        assert!(read_media(&empty).is_err());
        assert_eq!(fs::read(&path).expect("unchanged original"), b"RIFF-test");
    }
}
