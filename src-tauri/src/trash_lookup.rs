//! Read-only matching of a home-trash entry to a previously opened source.
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
        },
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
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

fn original_path(info: &[u8], topdir: Option<&Path>) -> Option<Vec<u8>> {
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
    let value = path?;
    if value.is_empty() {
        return None;
    }
    let absolute = value.starts_with(b"/");
    let components = if absolute { &value[1..] } else { &value[..] };
    if components
        .split(|byte| *byte == b'/')
        .any(|part| part.is_empty() || part == b"." || part == b"..")
    {
        return None;
    }
    if absolute {
        if let Some(topdir) = topdir {
            let path = Path::new(std::ffi::OsStr::from_bytes(&value));
            if !path.starts_with(topdir) || path == topdir {
                return None;
            }
        }
        return Some(value);
    }
    let topdir = topdir?;
    if !topdir.is_absolute() {
        return None;
    }
    Some(
        topdir
            .join(std::ffi::OsStr::from_bytes(&value))
            .as_os_str()
            .as_bytes()
            .to_vec(),
    )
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

// Read Linux mountinfo rather than guessing from st_dev (bind mounts may
// share device numbers). Reject ambiguous stacked mount points.
// Bind recovery to the current boot, mount instance, and original parent.
// Linux mount IDs may be recycled; the parent device/inode adds a second
// independent check. This intentionally rejects remounts, rather than trying
// to infer a persistent physical volume identity from a path.
pub(crate) fn recovery_anchor(original: &Path) -> Option<String> {
    let parent = original.parent()?;
    if parent.canonicalize().ok().as_deref() != Some(parent) {
        return None;
    }
    let directory = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(parent)
        .ok()?;
    let metadata = directory.metadata().ok()?;
    let fd = directory.as_raw_fd();
    if fs::read_link(format!("/proc/self/fd/{fd}")).ok().as_deref() != Some(parent) {
        return None;
    }
    let fdinfo = fs::read_to_string(format!("/proc/self/fdinfo/{fd}")).ok()?;
    let mount_id = fdinfo
        .lines()
        .find_map(|line| line.strip_prefix("mnt_id:"))?
        .trim()
        .parse::<u64>()
        .ok()?;
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    let boot = boot.trim();
    if boot.len() != 36 || !boot.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return None;
    }
    let current = fs::metadata(parent).ok()?;
    if current.dev() != metadata.dev() || current.ino() != metadata.ino() {
        return None;
    }
    Some(format!(
        "{}:{mount_id}:{}:{}",
        boot,
        metadata.dev(),
        metadata.ino()
    ))
}

fn mount_topdir(original: &Path) -> Option<PathBuf> {
    let parent = original.parent()?;
    if parent.canonicalize().ok().as_deref() != Some(parent) {
        return None;
    }
    let file = File::open("/proc/self/mountinfo").ok()?;
    let mut bytes = Vec::new();
    file.take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 4 * 1024 * 1024 {
        return None;
    }
    mount_topdir_from(&bytes, parent)
}

fn mount_topdir_from(bytes: &[u8], parent: &Path) -> Option<PathBuf> {
    let mut best: Option<PathBuf> = None;
    let mut ambiguous = false;
    for line in bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let field = line.split(|byte| *byte == b' ').nth(4)?;
        let mut decoded = Vec::with_capacity(field.len());
        let mut index = 0;
        while index < field.len() {
            if field[index] == b'\\' {
                let escape = field.get(index + 1..index + 4)?;
                decoded.push(match escape {
                    b"040" => b' ',
                    b"011" => b'\t',
                    b"012" => b'\n',
                    b"134" => b'\\',
                    _ => return None,
                });
                index += 4;
            } else {
                decoded.push(field[index]);
                index += 1;
            }
        }
        let mount = PathBuf::from(std::ffi::OsStr::from_bytes(&decoded));
        if !mount.is_absolute() || !parent.starts_with(&mount) {
            continue;
        }
        let depth = mount.components().count();
        let current = best.as_ref().map_or(0, |path| path.components().count());
        if depth > current {
            best = Some(mount);
            ambiguous = false;
        } else if depth == current {
            ambiguous = true;
        }
    }
    if ambiguous {
        None
    } else {
        best
    }
}

fn volume_trash_roots(topdir: &Path) -> Vec<PathBuf> {
    // SAFETY: geteuid has no arguments.
    let uid = unsafe { libc::geteuid() };
    let mut roots = Vec::new();
    if topdir.canonicalize().ok().as_deref() != Some(topdir) {
        return roots;
    }
    let shared = topdir.join(".Trash");
    if fs::symlink_metadata(&shared)
        .is_ok_and(|metadata| metadata.is_dir() && metadata.mode() & 0o1000 != 0)
        && shared.canonicalize().ok().as_deref() == Some(&shared)
    {
        let user = shared.join(uid.to_string());
        if owned_directory(&user) {
            roots.push(user);
        }
    }
    let user = topdir.join(format!(".Trash-{uid}"));
    if owned_directory(&user) {
        roots.push(user);
    }
    roots
}

pub(crate) fn locate(trash: &Path, original: &Path, held: &File) -> Option<Candidate> {
    locate_at(trash, original, held, None)
}

fn locate_at(
    trash: &Path,
    original: &Path,
    held: &File,
    topdir: Option<&Path>,
) -> Option<Candidate> {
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
            || original_path(&bytes, topdir)?.as_slice() != original.as_os_str().as_bytes()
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

// Return a candidate only when the original volume can still be established.
// Existing callers retain the home-only lookup until journal integration.
pub(crate) fn locate_volume(original: &Path, held: &File) -> Option<Candidate> {
    let topdir = mount_topdir(original)?;
    let source = held.metadata().ok()?;
    if fs::metadata(&topdir).ok()?.dev() != source.dev() {
        return None;
    }
    let mut found = None;
    for trash in volume_trash_roots(&topdir) {
        if let Some(candidate) = locate_at(&trash, original, held, Some(&topdir)) {
            if found.is_some() {
                return None;
            }
            found = Some(candidate);
        }
    }
    found
}

// Deliberately retain the trash entry: the first restore implementation is
// a verified recovery copy, not a destructive removal from the trash.
pub(crate) fn recover_copy(
    trash: &Path,
    root: &Path,
    original: &Path,
    candidate: &Candidate,
    cancelled: &AtomicBool,
) -> Result<(), String> {
    let original_anchor = recovery_anchor(original).ok_or("Datenträgeridentität nicht prüfbar.")?;
    let volume_topdir = mount_topdir(original);
    let volume_roots = volume_topdir
        .as_deref()
        .map_or_else(Vec::new, volume_trash_roots);
    let candidate_trash = candidate.path.parent().and_then(Path::parent);
    let (trash, topdir) = if candidate_trash == Some(trash) {
        (trash, None)
    } else {
        let selected = volume_roots
            .iter()
            .find(|path| Some(path.as_path()) == candidate_trash)
            .ok_or("Datenträgerpapierkorb nicht sicher zugeordnet.")?;
        (selected.as_path(), volume_topdir.as_deref())
    };
    let parent = original.parent().ok_or("Originalordner fehlt.")?;
    let name = original.file_name().ok_or("Originalname fehlt.")?;
    if !original.starts_with(root)
        || root.canonicalize().ok().as_deref() != Some(root)
        || parent.canonicalize().ok().as_deref() != Some(parent)
        || candidate.path.parent() != Some(trash.join("files").as_path())
    {
        return Err("Wiederherstellungsort ist nicht eindeutig freigegeben.".into());
    }
    let mut source = hold_source(&candidate.path, &candidate.identity)
        .ok_or("Papierkorbeintrag wurde verändert oder entfernt.")?;
    let found =
        locate_at(trash, original, &source, topdir).ok_or("Papierkorbeintrag nicht eindeutig.")?;
    if found.path != candidate.path || found.identity != candidate.identity {
        return Err("Papierkorbeintrag stimmt nicht mehr überein.".into());
    }
    let metadata = source.metadata().map_err(|error| error.to_string())?;
    if metadata.len() > crate::file_actions::MAX_ACTION_BYTES {
        return Err("Datei überschreitet die Wiederherstellungsgrenze von 8 GB.".into());
    }
    let directory = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(parent)
        .map_err(|error| error.to_string())?;
    let anchor = PathBuf::from(format!("/proc/self/fd/{}", directory.as_raw_fd()));
    let destination = anchor.join(name);
    let directory_metadata = directory.metadata().map_err(|error| error.to_string())?;
    let unchanged = || {
        fs::read_link(&anchor).ok().as_deref() == Some(parent)
            && recovery_anchor(original).as_deref() == Some(original_anchor.as_str())
            && fs::metadata(parent).is_ok_and(|metadata| {
                metadata.dev() == directory_metadata.dev()
                    && metadata.ino() == directory_metadata.ino()
            })
            && root.canonicalize().ok().as_deref() == Some(root)
            && parent.canonicalize().ok().as_deref() == Some(parent)
    };
    if !unchanged() {
        return Err("Originalordner wurde verändert.".into());
    }
    match fs::symlink_metadata(&destination) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        _ => return Err("Originalpfad ist belegt; keine Datei wird überschrieben.".into()),
    }
    let mut temporary = tempfile::NamedTempFile::new_in(&anchor)
        .map_err(|error| format!("Wiederherstellungskopie nicht anlegbar: {error}"))?;
    let mut buffer = vec![0_u8; 65536];
    let mut copied = 0_u64;
    let check_cancel = || {
        if cancelled.load(Ordering::Acquire) {
            Err("Wiederherstellung abgebrochen; Papierkorbeintrag bleibt erhalten.".to_string())
        } else {
            Ok(())
        }
    };
    loop {
        check_cancel()?;
        let count = source
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        copied += count as u64;
        if copied > metadata.len() {
            return Err("Papierkorbeintrag wurde während des Lesens verändert.".into());
        }
        temporary
            .write_all(&buffer[..count])
            .map_err(|error| error.to_string())?;
    }
    if copied != metadata.len() {
        return Err("Wiederherstellungskopie ist unvollständig.".into());
    }
    source
        .seek(SeekFrom::Start(0))
        .map_err(|error| error.to_string())?;
    temporary
        .seek(SeekFrom::Start(0))
        .map_err(|error| error.to_string())?;
    let mut verification = vec![0_u8; buffer.len()];
    let mut remaining = copied;
    while remaining > 0 {
        check_cancel()?;
        let count = remaining.min(buffer.len() as u64) as usize;
        source
            .read_exact(&mut buffer[..count])
            .map_err(|error| error.to_string())?;
        temporary
            .read_exact(&mut verification[..count])
            .map_err(|error| error.to_string())?;
        if buffer[..count] != verification[..count] {
            return Err("Inhaltsprüfung der Wiederherstellungskopie fehlgeschlagen.".into());
        }
        remaining -= count as u64;
    }
    let current = source.metadata().map_err(|error| error.to_string())?;
    if crate::file_actions::source_identity(&current).as_deref()
        != Some(candidate.identity.as_str())
        || !unchanged()
    {
        return Err("Datei oder Originalordner wurde während der Aktion verändert.".into());
    }
    temporary
        .as_file()
        .set_permissions(fs::Permissions::from_mode(metadata.mode() & 0o777))
        .map_err(|error| error.to_string())?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    check_cancel()?;
    if !unchanged() {
        return Err("Datenträger oder Originalordner wurde verändert.".into());
    }
    // Atomic no-clobber publication, including a target created during the copy.
    temporary.persist_noclobber(&destination).map_err(|error| {
        format!(
            "Originalpfad nicht sicher belegbar: {}. Papierkorbeintrag bleibt erhalten.",
            error.error
        )
    })?;
    directory.sync_all().map_err(|error| {
        format!("Kopie angelegt, Verzeichnissicherung nicht bestätigt: {error}. Bitte Originalpfad prüfen.")
    })?;
    if !unchanged() {
        return Err("Kopie angelegt, Originalordner hat sich verändert. Bitte prüfen.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_anchor_rejects_replaced_parent() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let parent = root.join("source");
        fs::create_dir(&parent).unwrap();
        let original = parent.join("file");
        let before = recovery_anchor(&original).unwrap();
        assert_eq!(recovery_anchor(&original).as_deref(), Some(before.as_str()));
        fs::rename(&parent, root.join("old")).unwrap();
        fs::create_dir(&parent).unwrap();
        assert_ne!(recovery_anchor(&original).as_deref(), Some(before.as_str()));
        fs::remove_dir(&parent).unwrap();
        assert!(recovery_anchor(&original).is_none());
    }

    #[test]
    fn mountinfo_uses_deepest_component_and_rejects_stacked_mounts() {
        let data =
            b"1 0 8:1 / / rw - ext4 /dev/a rw\n2 1 8:2 / /media/a\\040b rw - ext4 /dev/b rw\n";
        assert_eq!(
            mount_topdir_from(data, Path::new("/media/a b/folder")),
            Some(PathBuf::from("/media/a b"))
        );
        assert_eq!(
            mount_topdir_from(data, Path::new("/media/a b-other")),
            Some(PathBuf::from("/"))
        );
        let mut stacked = data.to_vec();
        stacked.extend_from_slice(b"3 2 8:3 / /media/a\\040b rw - ext4 /dev/c rw\n");
        assert!(mount_topdir_from(&stacked, Path::new("/media/a b")).is_none());
    }

    #[test]
    fn volume_roots_reject_symlinks_and_nonsticky_shared_directory() {
        let temp = tempfile::tempdir().unwrap();
        let top = temp.path().canonicalize().unwrap();
        let shared = top.join(".Trash");
        fs::create_dir(&shared).unwrap();
        // SAFETY: geteuid has no arguments.
        let uid = unsafe { libc::geteuid() };
        let user = shared.join(uid.to_string());
        fs::create_dir(&user).unwrap();
        assert!(volume_trash_roots(&top).is_empty());
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o1777)).unwrap();
        assert_eq!(volume_trash_roots(&top), vec![user.clone()]);
        let fallback = top.join(format!(".Trash-{uid}"));
        std::os::unix::fs::symlink(&user, &fallback).unwrap();
        assert_eq!(volume_trash_roots(&top), vec![user]);
    }

    #[test]
    fn original_path_preserves_bytes_and_rejects_ambiguous_metadata() {
        assert_eq!(
            original_path(
                b"[Trash Info]\nPath=/tmp/a%20%FF%2B\nDeletionDate=2026-01-01T00:00:00\n",
                None,
            ),
            Some(b"/tmp/a \xff+".to_vec())
        );
        assert!(original_path(b"[Trash Info]\nPath=/a\nPath=/b\n", None).is_none());
        assert!(original_path(b"[Trash Info]\nPath=/a%00\n", None).is_none());
        assert!(original_path(b"[Trash Info]\nPath=/a%Q1\n", None).is_none());
        assert!(original_path(b"[Trash Info]\nPath=relative\n", None).is_none());
    }

    #[test]
    fn volume_metadata_rejects_escape_and_preserves_non_utf8() {
        let top = Path::new("/media/volume");
        assert_eq!(
            original_path(b"[Trash Info]\nPath=folder/a%FF\n", Some(top)),
            Some(b"/media/volume/folder/a\xff".to_vec())
        );
        assert_eq!(
            original_path(b"[Trash Info]\nPath=/media/volume/a\n", Some(top)),
            Some(b"/media/volume/a".to_vec())
        );
        for value in [
            "folder/%2e%2e/a",
            "../outside",
            "/media/volume-other/a",
            "/media/volume/../a",
            "folder//a",
            "%2Fetc/passwd",
            "",
        ] {
            let info = format!("[Trash Info]\nPath={value}\n");
            assert!(original_path(info.as_bytes(), Some(top)).is_none());
        }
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
        let identity =
            crate::file_actions::source_identity(&fs::metadata(&original).unwrap()).unwrap();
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

    #[test]
    fn recovery_copy_keeps_trash_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let trash = root.join("Trash");
        fs::create_dir(&trash).unwrap();
        fs::create_dir(trash.join("files")).unwrap();
        fs::create_dir(trash.join("info")).unwrap();
        let original = root.join("original");
        let path = trash.join("files/renamed");
        fs::write(&path, b"recover me").unwrap();
        fs::write(
            trash.join("info/renamed.trashinfo"),
            format!("[Trash Info]\nPath={}\n", original.display()),
        )
        .unwrap();
        let candidate = Candidate {
            identity: crate::file_actions::source_identity(&fs::metadata(&path).unwrap()).unwrap(),
            path,
        };
        let cancelled = AtomicBool::new(true);
        assert!(recover_copy(&trash, &root, &original, &candidate, &cancelled).is_err());
        assert!(!original.exists());
        cancelled.store(false, Ordering::Release);
        fs::write(&original, b"do not overwrite").unwrap();
        assert!(recover_copy(&trash, &root, &original, &candidate, &cancelled).is_err());
        assert_eq!(fs::read(&original).unwrap(), b"do not overwrite");
        fs::remove_file(&original).unwrap();
        recover_copy(&trash, &root, &original, &candidate, &cancelled).unwrap();
        assert_eq!(fs::read(&original).unwrap(), b"recover me");
        assert_eq!(fs::read(&candidate.path).unwrap(), b"recover me");
        assert!(recover_copy(&trash, &root, &original, &candidate, &cancelled).is_err());
    }
}
