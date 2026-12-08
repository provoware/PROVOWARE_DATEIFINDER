//! Read-only matching of a home-trash entry to a previously opened source.
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::Read,
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_ENTRIES: usize = 4096;
const MAX_INFO_BYTES: u64 = 32768;

pub(crate) struct Candidate {
    pub(crate) path: PathBuf,
    pub(crate) identity: String,
}

pub(crate) fn hold_source(path: &Path, expected: &str) -> Option<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    (metadata.is_file()
        && metadata.nlink() == 1
        && crate::file_actions::source_identity(&metadata).as_deref() == Some(expected))
    .then_some(file)
}

fn percent_decode(input: &[u8]) -> Option<Vec<u8>> {
    fn hex(value: u8) -> Option<u8> {
        match value {
            b'0'..=b'9' => Some(value - b'0'),
            b'a'..=b'f' => Some(value - b'a' + 10),
            b'A'..=b'F' => Some(value - b'A' + 10),
            _ => None,
        }
    }
    let mut decoded = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        let value = if input[index] == b'%' {
            let value = hex(*input.get(index + 1)?)? * 16 + hex(*input.get(index + 2)?)?;
            index += 3;
            value
        } else {
            let value = input[index];
            index += 1;
            value
        };
        if value == 0 {
            return None;
        }
        decoded.push(value);
    }
    Some(decoded)
}

fn original_path(info: &[u8]) -> Option<Vec<u8>> {
    let mut lines = info.split(|byte| *byte == b'\n');
    if lines.next()? != b"[Trash Info]" {
        return None;
    }
    let mut path = None;
    for line in lines {
        if line.starts_with(b"[") {
            return None;
        }
        if let Some(value) = line.strip_prefix(b"Path=") {
            if path.is_some() {
                return None;
            }
            path = Some(percent_decode(value)?);
        }
    }
    path.filter(|value| value.starts_with(b"/"))
}

fn same_inode(source: &Metadata, other: &Metadata) -> bool {
    other.is_file()
        && other.nlink() == 1
        && source.dev() == other.dev()
        && source.ino() == other.ino()
        && source.len() == other.len()
        && source.mtime() == other.mtime()
        && source.mtime_nsec() == other.mtime_nsec()
}

fn owned_directory(path: &Path) -> bool {
    // SAFETY: geteuid has no arguments.
    let uid = unsafe { libc::geteuid() };
    fs::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.is_dir() && metadata.uid() == uid && metadata.mode() & 0o022 == 0
    }) && path.canonicalize().ok().as_deref() == Some(path)
}

pub(crate) fn locate(trash: &Path, original: &Path, held: &File) -> Option<Candidate> {
    let files = trash.join("files");
    let info = trash.join("info");
    if !owned_directory(trash) || !owned_directory(&files) || !owned_directory(&info) {
        return None;
    }
    let source = held.metadata().ok()?;
    let started = Instant::now();
    let mut found = None;
    for (index, entry) in fs::read_dir(&files).ok()?.enumerate() {
        if index >= MAX_ENTRIES || started.elapsed() > Duration::from_secs(2) {
            return None;
        }
        let entry = entry.ok()?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).ok()?;
        if !same_inode(&source, &metadata) {
            continue;
        }
        let mut info_name = entry.file_name();
        info_name.push(".trashinfo");
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(info.join(info_name))
            .ok()?;
        let attributes = file.metadata().ok()?;
        if !attributes.is_file() || attributes.len() > MAX_INFO_BYTES {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(MAX_INFO_BYTES + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > MAX_INFO_BYTES
            || original_path(&bytes)?.as_slice() != original.as_os_str().as_bytes()
            || found.is_some()
        {
            return None;
        }
        let current = fs::symlink_metadata(&path).ok()?;
        if !same_inode(&source, &current) {
            return None;
        }
        found = Some(Candidate {
            path,
            identity: crate::file_actions::source_identity(&current)?,
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_path_preserves_bytes_and_rejects_ambiguous_metadata() {
        assert_eq!(
            original_path(b"[Trash Info]\nPath=/tmp/a%20%FF%2B\nDeletionDate=2026-01-01T00:00:00\n"),
            Some(b"/tmp/a \xff+".to_vec())
        );
        assert!(original_path(b"[Trash Info]\nPath=/a\nPath=/b\n").is_none());
        assert!(original_path(b"[Trash Info]\nPath=/a%00\n").is_none());
        assert!(original_path(b"[Trash Info]\nPath=/a%Q1\n").is_none());
        assert!(original_path(b"[Trash Info]\nPath=relative\n").is_none());
    }

    #[test]
    fn matches_held_inode_not_filename_and_rejects_wrong_original() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let trash = root.join("Trash");
        fs::create_dir(&trash).unwrap();
        fs::create_dir(trash.join("files")).unwrap();
        fs::create_dir(trash.join("info")).unwrap();
        let original = root.join("a");
        fs::write(&original, b"source").unwrap();
        let identity = crate::file_actions::source_identity(&fs::metadata(&original).unwrap())
            .unwrap();
        let held = hold_source(&original, &identity).unwrap();
        let target = trash.join("files/a.2");
        fs::rename(&original, &target).unwrap();
        fs::write(trash.join("files/a"), b"other").unwrap();
        let info = trash.join("info/a.2.trashinfo");
        fs::write(&info, b"[Trash Info]\nPath=/wrong\n").unwrap();
        assert!(locate(&trash, &original, &held).is_none());
        fs::write(
            &info,
            format!("[Trash Info]\nPath={}\n", original.display()),
        )
        .unwrap();
        let candidate = locate(&trash, &original, &held).unwrap();
        assert_eq!(candidate.path, target);
        assert_eq!(
            candidate.identity,
            crate::file_actions::source_identity(&fs::metadata(&target).unwrap()).unwrap()
        );
        fs::hard_link(&target, trash.join("files/duplicate")).unwrap();
        assert!(locate(&trash, &original, &held).is_none());
    }
}
