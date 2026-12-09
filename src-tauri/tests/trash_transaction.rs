//! RC-02.2 isolated Linux transaction laboratory. Not called by the app.
#![cfg(target_os = "linux")]

use serde::Serialize;
use std::{
    ffi::{CString, OsStr, OsString},
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        },
    },
    path::{Path, PathBuf},
};

fn fd_path(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

fn open_directory(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)
}

fn open_source(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn rename_noreplace(from: &File, name: &OsStr, to: &File, target: &OsStr) -> io::Result<()> {
    let name = CString::new(name.as_bytes()).map_err(|_| invalid("invalid source name"))?;
    let target = CString::new(target.as_bytes()).map_err(|_| invalid("invalid target name"))?;
    // SAFETY: descriptors remain open and both C strings live through the syscall.
    let result = unsafe {
        libc::renameat2(
            from.as_raw_fd(),
            name.as_ptr(),
            to.as_raw_fd(),
            target.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn hex(path: &Path) -> String {
    use std::fmt::Write as _;
    let mut result = String::new();
    for byte in path.as_os_str().as_bytes() {
        let _ = write!(result, "{byte:02x}");
    }
    result
}

fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    a.is_file()
        && b.is_file()
        && a.nlink() == 1
        && b.nlink() == 1
        && a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.len() == b.len()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
}

#[derive(Serialize)]
struct Intent {
    version: u8,
    original_path_hex: String,
    parent_device: u64,
    parent_inode: u64,
    source_device: u64,
    source_inode: u64,
    source_bytes: u64,
    source_mtime: i64,
    source_mtime_nsec: i64,
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Staged,
    RolledBack,
    Conflict,
}

struct Transaction {
    parent: File,
    stage: File,
    source: File,
    original: PathBuf,
    name: OsString,
    stage_path: PathBuf,
    initial: fs::Metadata,
}

impl Transaction {
    fn prepare(original: &Path) -> io::Result<Self> {
        let parent_path = original.parent().ok_or_else(|| invalid("missing parent"))?;
        let name = original
            .file_name()
            .ok_or_else(|| invalid("missing filename"))?
            .to_os_string();
        if parent_path.canonicalize()? != parent_path {
            return Err(invalid("noncanonical parent"));
        }
        let parent = open_directory(parent_path)?;
        if fs::read_link(fd_path(&parent))? != parent_path {
            return Err(invalid("parent changed"));
        }
        let source = open_source(&fd_path(&parent).join(&name))?;
        let initial = source.metadata()?;
        if !same_file(&initial, &initial) || fs::read_link(fd_path(&source))? != original {
            return Err(invalid("ambiguous source"));
        }
        let parent_meta = parent.metadata()?;
        if parent_meta.dev() != initial.dev() {
            return Err(invalid("different source device"));
        }
        // Fixed name is deliberately exclusive in the isolated fixture. A production
        // session requires a unique, durable name and recovery discovery.
        let stage_name = ".dateifinder-transaction-fixture";
        let stage_path = parent_path.join(stage_name);
        let stage_access = fd_path(&parent).join(stage_name);
        fs::DirBuilder::new().mode(0o700).create(&stage_access)?;
        let stage = open_directory(&stage_access)?;
        let stage_meta = stage.metadata()?;
        // SAFETY: geteuid has no arguments.
        let uid = unsafe { libc::geteuid() };
        if stage_meta.uid() != uid
            || stage_meta.mode() & 0o777 != 0o700
            || stage_meta.dev() != parent_meta.dev()
            || fs::read_link(fd_path(&stage))? != stage_path
        {
            return Err(invalid("unsafe staging directory"));
        }
        let intent = Intent {
            version: 1,
            original_path_hex: hex(original),
            parent_device: parent_meta.dev(),
            parent_inode: parent_meta.ino(),
            source_device: initial.dev(),
            source_inode: initial.ino(),
            source_bytes: initial.len(),
            source_mtime: initial.mtime(),
            source_mtime_nsec: initial.mtime_nsec(),
        };
        let mut record = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(fd_path(&stage).join("00-intent.json"))?;
        serde_json::to_writer(&mut record, &intent).map_err(io::Error::other)?;
        record.write_all(b"\n")?;
        record.sync_all()?;
        stage.sync_all()?;
        parent.sync_all()?;
        Ok(Self {
            parent,
            stage,
            source,
            original: original.to_owned(),
            name,
            stage_path,
            initial,
        })
    }

    fn marker(&self, name: &str) -> io::Result<()> {
        let mut marker = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(fd_path(&self.stage).join(name))?;
        marker.write_all(b"v1\n")?;
        marker.sync_all()?;
        self.stage.sync_all()
    }

    fn parent_unchanged(&self) -> bool {
        fs::read_link(fd_path(&self.parent)).ok().as_deref() == self.original.parent()
            && fs::read_link(fd_path(&self.stage)).ok().as_deref()
                == Some(self.stage_path.as_path())
    }

    fn stage(
        &self,
        before_rename: impl FnOnce(),
        after_rename: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<Outcome> {
        if !self.parent_unchanged() {
            return Err(invalid("parent changed"));
        }
        let current = fs::symlink_metadata(fd_path(&self.parent).join(&self.name))?;
        let held = self.source.metadata()?;
        if !same_file(&self.initial, &held)
            || !same_file(&held, &current)
            || held.ctime() != self.initial.ctime()
            || held.ctime_nsec() != self.initial.ctime_nsec()
        {
            return Err(invalid("source changed"));
        }
        // Controlled test seam: replacement exactly after the final identity check.
        before_rename();
        rename_noreplace(&self.parent, &self.name, &self.stage, OsStr::new("payload"))?;
        self.stage.sync_all()?;
        self.parent.sync_all()?;
        // Controlled failure after durable move but before recording its result.
        after_rename()?;
        let staged = fs::symlink_metadata(fd_path(&self.stage).join("payload"))?;
        let held = self.source.metadata()?;
        if self.parent_unchanged() && same_file(&self.initial, &held) && same_file(&held, &staged) {
            self.marker("10-staged")?;
            Ok(Outcome::Staged)
        } else {
            self.rollback()
        }
    }

    fn rollback(&self) -> io::Result<Outcome> {
        self.marker("20-rollback-intent")?;
        if !self.parent_unchanged() {
            self.marker("30-conflict")?;
            return Ok(Outcome::Conflict);
        }
        // No overwrite, including a target created during rollback. On failure,
        // preserve the payload and journal; never unlink or retry automatically.
        match rename_noreplace(&self.stage, OsStr::new("payload"), &self.parent, &self.name) {
            Ok(()) => {
                self.parent.sync_all()?;
                self.stage.sync_all()?;
                self.marker("30-rolled-back")?;
                Ok(Outcome::RolledBack)
            }
            Err(_) => {
                self.marker("30-conflict")?;
                Ok(Outcome::Conflict)
            }
        }
    }
}

fn fixture() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().canonicalize().unwrap().join("original.txt");
    fs::write(&original, b"original").unwrap();
    (dir, original)
}

#[test]
fn correct_source_is_staged_and_reversible() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    assert!(!original.exists());
    assert_eq!(
        fs::read(tx.stage_path.join("payload")).unwrap(),
        b"original"
    );
    assert!(tx.stage_path.join("10-staged").is_file());
    assert_eq!(tx.rollback().unwrap(), Outcome::RolledBack);
    assert_eq!(fs::read(&original).unwrap(), b"original");
    assert!(tx.stage_path.join("30-rolled-back").is_file());
}

#[test]
fn replacement_after_check_is_rolled_back_without_losing_either_file() {
    let (_dir, original) = fixture();
    let displaced = original.with_file_name("displaced.txt");
    let tx = Transaction::prepare(&original).unwrap();
    let outcome = tx
        .stage(
            || {
                fs::rename(&original, &displaced).unwrap();
                fs::write(&original, b"replacement").unwrap();
            },
            || Ok(()),
        )
        .unwrap();
    assert_eq!(outcome, Outcome::RolledBack);
    assert_eq!(fs::read(&original).unwrap(), b"replacement");
    assert_eq!(fs::read(displaced).unwrap(), b"original");
    assert!(!tx.stage_path.join("10-staged").exists());
}

#[test]
fn rollback_collision_preserves_payload_and_destination() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    fs::write(&original, b"new destination").unwrap();
    assert_eq!(tx.rollback().unwrap(), Outcome::Conflict);
    assert_eq!(fs::read(&original).unwrap(), b"new destination");
    assert_eq!(
        fs::read(tx.stage_path.join("payload")).unwrap(),
        b"original"
    );
    assert!(tx.stage_path.join("30-conflict").is_file());
}

#[test]
fn interruption_before_result_marker_preserves_intent_and_payload() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let stage = tx.stage_path.clone();
    assert!(tx
        .stage(|| {}, || Err(invalid("injected interruption")))
        .is_err());
    drop(tx);
    let intent: serde_json::Value =
        serde_json::from_slice(&fs::read(stage.join("00-intent.json")).unwrap()).unwrap();
    assert_eq!(intent["original_path_hex"], hex(&original));
    assert_eq!(fs::read(stage.join("payload")).unwrap(), b"original");
    assert!(!stage.join("10-staged").exists());
    assert!(!original.exists());
}

#[test]
fn renamed_parent_prevents_rollback_and_preserves_old_payload() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let parent = root.join("source");
    fs::create_dir(&parent).unwrap();
    let original = parent.join("original.txt");
    fs::write(&original, b"original").unwrap();
    let tx = Transaction::prepare(&original).unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let moved = root.join("moved");
    fs::rename(&parent, &moved).unwrap();
    fs::create_dir(&parent).unwrap();
    fs::write(&original, b"new destination").unwrap();
    assert_eq!(tx.rollback().unwrap(), Outcome::Conflict);
    assert_eq!(fs::read(&original).unwrap(), b"new destination");
    let payload = moved.join(".dateifinder-transaction-fixture/payload");
    assert_eq!(fs::read(payload).unwrap(), b"original");
}

// RC-02.2b publication laboratory. Never points at the user's system trash.
// A real release must discover trusted trash directories and support recovery
// of interrupted reservations before this protocol is activated.
fn trash_info(original: &Path, topdir: Option<&Path>) -> io::Result<String> {
    use std::fmt::Write as _;
    if !original.is_absolute() {
        return Err(invalid("original is not absolute"));
    }
    let path = match topdir {
        Some(top) if top.is_absolute() => original
            .strip_prefix(top)
            .map_err(|_| invalid("original outside volume"))?,
        Some(_) => return Err(invalid("relative volume root")),
        None => original,
    };
    let bytes = path.as_os_str().as_bytes();
    let components = bytes.strip_prefix(b"/").unwrap_or(bytes);
    if components
        .split(|byte| *byte == b'/')
        .any(|part| part.is_empty() || part == b"." || part == b".." || part.contains(&0))
    {
        return Err(invalid("invalid original path components"));
    }
    let mut encoded = String::new();
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    // Fixed local timestamp for deterministic fixture output only.
    let result = format!("[Trash Info]\nPath={encoded}\nDeletionDate=2026-12-09T12:00:00\n");
    if result.len() > 32768 {
        return Err(invalid("trash info too large"));
    }
    Ok(result)
}

fn mount_id(file: &File) -> io::Result<u64> {
    let fd = file.as_raw_fd();
    let info = fs::read_to_string(format!("/proc/self/fdinfo/{fd}"))?;
    info.lines()
        .find_map(|line| line.strip_prefix("mnt_id:"))
        .and_then(|value| value.trim().parse().ok())
        .ok_or_else(|| invalid("unknown mount identity"))
}

fn private_trash_directory(path: &Path) -> io::Result<File> {
    let file = open_directory(path)?;
    let meta = file.metadata()?;
    // SAFETY: geteuid has no arguments.
    let uid = unsafe { libc::geteuid() };
    if meta.uid() != uid || meta.mode() & 0o777 != 0o700 || fs::read_link(fd_path(&file))? != path {
        return Err(invalid("unsafe fixture trash directory"));
    }
    Ok(file)
}

struct FixtureTrash {
    root: PathBuf,
    files: File,
    info: File,
}

impl FixtureTrash {
    fn new(root: &Path) -> io::Result<Self> {
        let root = root.join("fixture-trash");
        fs::DirBuilder::new().mode(0o700).create(&root)?;
        for name in ["files", "info"] {
            fs::DirBuilder::new().mode(0o700).create(root.join(name))?;
        }
        let files = private_trash_directory(&root.join("files"))?;
        let info = private_trash_directory(&root.join("info"))?;
        open_directory(&root)?.sync_all()?;
        open_directory(root.parent().ok_or_else(|| invalid("missing root"))?)?.sync_all()?;
        Ok(Self { root, files, info })
    }

    fn unchanged(&self) -> bool {
        fs::read_link(fd_path(&self.files)).ok() == Some(self.root.join("files"))
            && fs::read_link(fd_path(&self.info)).ok() == Some(self.root.join("info"))
    }
}

fn absent(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "trash name occupied",
        )),
        Err(error) => Err(error),
    }
}

// Match both the held inode and its exact expected contents. The post-move
// check deliberately ignores ctime, which rename itself changes.
fn reservation_matches(info: &File, path: &Path, expected: &[u8]) -> io::Result<bool> {
    use std::os::unix::fs::FileExt;
    let before = info.metadata()?;
    let named = fs::symlink_metadata(path)?;
    if !same_file(&before, &named) || before.len() != expected.len() as u64 {
        return Ok(false);
    }
    let mut bytes = vec![0; expected.len()];
    info.read_exact_at(&mut bytes, 0)?;
    let after = info.metadata()?;
    let named_after = fs::symlink_metadata(path)?;
    Ok(bytes == expected
        && same_file(&before, &after)
        && same_file(&after, &named_after)
        && before.ctime() == after.ctime()
        && before.ctime_nsec() == after.ctime_nsec())
}

// Only after a confirmed no-replace collision, while the original payload
// is still staged. Retain the reserved metadata privately, never unlink it.
// This fixture does not authorize restart recovery from an untrusted journal.
fn withdraw_reservation(
    tx: &Transaction,
    trash: &FixtureTrash,
    info: &File,
    info_name: &str,
    expected: &[u8],
) -> io::Result<()> {
    let source = fd_path(&trash.info).join(info_name);
    let retained_name = OsStr::new("withdrawn.trashinfo");
    let retained = fd_path(&tx.stage).join(retained_name);
    if !tx.parent_unchanged() || !trash.unchanged() {
        return Err(invalid("directory changed before withdrawal"));
    }
    if mount_id(info)? != mount_id(&tx.stage)? || !reservation_matches(info, &source, expected)? {
        return Err(invalid("reservation changed before withdrawal"));
    }
    let payload = fd_path(&tx.stage).join("payload");
    if !same_file(&tx.initial, &fs::symlink_metadata(&payload)?) {
        return Err(invalid("payload no longer staged"));
    }
    tx.marker("70-withdraw-intent")?;
    rename_noreplace(&trash.info, OsStr::new(info_name), &tx.stage, retained_name)?;
    trash.info.sync_all()?;
    tx.stage.sync_all()?;
    if !reservation_matches(info, &retained, expected).unwrap_or(false) {
        // A concurrent replacement may have been moved instead. Never
        // overwrite either name or discard any entry to repair the conflict.
        if tx.parent_unchanged()
            && trash.unchanged()
            && rename_noreplace(&tx.stage, retained_name, &trash.info, OsStr::new(info_name))
                .is_ok()
        {
            trash.info.sync_all()?;
            tx.stage.sync_all()?;
        }
        tx.marker("80-withdraw-conflict")?;
        return Err(invalid("withdrawn reservation identity uncertain"));
    }
    tx.marker("80-info-withdrawn")
}

fn publish_fixture(
    tx: &Transaction,
    trash: &FixtureTrash,
    name: &str,
    after_info: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    if name.is_empty()
        || name.len() > 64
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(invalid("invalid session name"));
    }
    if !tx.parent_unchanged() || !trash.unchanged() {
        return Err(invalid("directory changed"));
    }
    let mount = mount_id(&tx.stage)?;
    if mount_id(&tx.parent)? != mount
        || mount_id(&tx.source)? != mount
        || mount_id(&trash.files)? != mount
        || mount_id(&trash.info)? != mount
    {
        return Err(invalid("mount changed"));
    }
    if !tx.stage_path.join("10-staged").is_file() {
        return Err(invalid("staging not confirmed"));
    }
    let payload = fd_path(&tx.stage).join("payload");
    let held = tx.source.metadata()?;
    if !same_file(&tx.initial, &held) || !same_file(&held, &fs::symlink_metadata(&payload)?) {
        return Err(invalid("payload identity changed"));
    }
    let target = fd_path(&trash.files).join(name);
    let info_name = format!("{name}.trashinfo");
    let info_path = fd_path(&trash.info).join(&info_name);
    absent(&target)?;
    absent(&info_path)?;
    // Durable mapping before reserving either public name.
    let mut intent = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(fd_path(&tx.stage).join("40-publish-intent"))?;
    writeln!(intent, "{name}")?;
    writeln!(intent, "{}", hex(&trash.root))?;
    intent.sync_all()?;
    tx.stage.sync_all()?;
    let mut info = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&info_path)?;
    let expected_info = trash_info(&tx.original, None)?;
    info.write_all(expected_info.as_bytes())?;
    info.sync_all()?;
    trash.info.sync_all()?;
    tx.marker("50-info-reserved")?;
    after_info()?;
    if !tx.parent_unchanged() || !trash.unchanged() {
        return Err(invalid("directory changed after reservation"));
    }
    let held = tx.source.metadata()?;
    if !same_file(&tx.initial, &held) || !same_file(&held, &fs::symlink_metadata(&payload)?) {
        return Err(invalid("payload changed after reservation"));
    }
    if !reservation_matches(&info, &info_path, expected_info.as_bytes())? {
        return Err(invalid("reservation changed before publication"));
    }
    // A confirmed destination collision leaves the payload staged. Withdraw
    // only the reservation we still own; preserve all other error states.
    if let Err(error) = rename_noreplace(
        &tx.stage,
        OsStr::new("payload"),
        &trash.files,
        OsStr::new(name),
    ) {
        if error.kind() == io::ErrorKind::AlreadyExists {
            withdraw_reservation(tx, trash, &info, &info_name, expected_info.as_bytes())?;
        }
        return Err(error);
    }
    trash.files.sync_all()?;
    tx.stage.sync_all()?;
    if !trash.unchanged()
        || !same_file(&held, &fs::symlink_metadata(&target)?)
        || !reservation_matches(&info, &info_path, expected_info.as_bytes())?
    {
        return Err(invalid("published identity not confirmed"));
    }
    tx.marker("60-published")
}

#[test]
fn trash_info_preserves_original_bytes_and_volume_relative_path() {
    use std::os::unix::ffi::OsStringExt;
    let original = PathBuf::from(OsString::from_vec(b"/volume/a %\n\xff.txt".to_vec()));
    let home = trash_info(&original, None).unwrap();
    assert!(home.contains("Path=/volume/a%20%25%0A%FF.txt\n"));
    let volume = trash_info(&original, Some(Path::new("/volume"))).unwrap();
    assert!(volume.contains("Path=a%20%25%0A%FF.txt\n"));
    assert!(trash_info(&original, Some(Path::new("/other"))).is_err());
    assert!(trash_info(Path::new("/volume/../other"), None).is_err());
}

#[test]
fn publication_uses_original_not_staging_path() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let trash = FixtureTrash::new(original.parent().unwrap()).unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    publish_fixture(&tx, &trash, "session-1", || Ok(())).unwrap();
    assert_eq!(
        fs::read(trash.root.join("files/session-1")).unwrap(),
        b"original"
    );
    let info = fs::read_to_string(trash.root.join("info/session-1.trashinfo")).unwrap();
    assert_eq!(info, trash_info(&original, None).unwrap());
    assert!(!info.contains(".dateifinder-transaction-fixture"));
    assert!(tx.stage_path.join("60-published").is_file());
    assert!(!tx.stage_path.join("payload").exists());
}

#[test]
fn publication_refuses_existing_names_without_changes() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let trash = FixtureTrash::new(original.parent().unwrap()).unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let existing = trash.root.join("files/session-1");
    fs::write(&existing, b"existing").unwrap();
    assert!(publish_fixture(&tx, &trash, "session-1", || Ok(())).is_err());
    assert_eq!(fs::read(&existing).unwrap(), b"existing");
    assert!(!trash.root.join("info/session-1.trashinfo").exists());
    let info = trash.root.join("info/session-2.trashinfo");
    fs::write(&info, b"existing metadata").unwrap();
    assert!(publish_fixture(&tx, &trash, "session-2", || Ok(())).is_err());
    assert_eq!(fs::read(info).unwrap(), b"existing metadata");
    assert_eq!(
        fs::read(tx.stage_path.join("payload")).unwrap(),
        b"original"
    );
}

#[test]
fn interruption_after_metadata_reservation_retains_payload_and_intent() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let trash = FixtureTrash::new(original.parent().unwrap()).unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    assert!(publish_fixture(&tx, &trash, "session-1", || {
        Err(invalid("injected interruption"))
    })
    .is_err());
    assert!(tx.stage_path.join("40-publish-intent").is_file());
    assert!(tx.stage_path.join("50-info-reserved").is_file());
    assert!(!tx.stage_path.join("60-published").exists());
    assert!(!trash.root.join("files/session-1").exists());
    assert_eq!(
        fs::read(tx.stage_path.join("payload")).unwrap(),
        b"original"
    );
    assert_eq!(
        fs::read_to_string(trash.root.join("info/session-1.trashinfo")).unwrap(),
        trash_info(&original, None).unwrap()
    );
}

#[test]
fn late_publication_collision_never_overwrites_payload() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let trash = FixtureTrash::new(original.parent().unwrap()).unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let existing = trash.root.join("files/session-1");
    assert!(publish_fixture(&tx, &trash, "session-1", || {
        fs::write(&existing, b"late collision")
    })
    .is_err());
    assert_eq!(fs::read(&existing).unwrap(), b"late collision");
    assert_eq!(
        fs::read(tx.stage_path.join("payload")).unwrap(),
        b"original"
    );
    assert!(!tx.stage_path.join("60-published").exists());
    assert!(!trash.root.join("info/session-1.trashinfo").exists());
    assert!(tx.stage_path.join("70-withdraw-intent").is_file());
    assert!(tx.stage_path.join("80-info-withdrawn").is_file());
    assert_eq!(
        fs::read_to_string(tx.stage_path.join("withdrawn.trashinfo")).unwrap(),
        trash_info(&original, None).unwrap()
    );
}

#[test]
fn replaced_reservation_is_not_published_or_withdrawn() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let trash = FixtureTrash::new(original.parent().unwrap()).unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let info = trash.root.join("info/session-1.trashinfo");
    let displaced = trash.root.join("info/displaced.trashinfo");
    assert!(publish_fixture(&tx, &trash, "session-1", || {
        fs::rename(&info, &displaced)?;
        fs::write(&info, b"foreign metadata")
    })
    .is_err());
    assert_eq!(fs::read(info).unwrap(), b"foreign metadata");
    assert_eq!(
        fs::read_to_string(displaced).unwrap(),
        trash_info(&original, None).unwrap()
    );
    assert!(!trash.root.join("files/session-1").exists());
    assert!(!tx.stage_path.join("70-withdraw-intent").exists());
    assert_eq!(
        fs::read(tx.stage_path.join("payload")).unwrap(),
        b"original"
    );
}

#[test]
fn modified_reservation_is_not_published() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let trash = FixtureTrash::new(original.parent().unwrap()).unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let info = trash.root.join("info/session-1.trashinfo");
    let altered = trash_info(&original, None)
        .unwrap()
        .replace("Path=", "Poth=");
    assert!(publish_fixture(&tx, &trash, "session-1", || {
        fs::write(&info, altered.as_bytes())
    })
    .is_err());
    assert_eq!(fs::read_to_string(info).unwrap(), altered);
    assert!(!trash.root.join("files/session-1").exists());
    assert_eq!(
        fs::read(tx.stage_path.join("payload")).unwrap(),
        b"original"
    );
}

#[test]
fn occupied_withdrawal_name_preserves_all_entries() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let trash = FixtureTrash::new(original.parent().unwrap()).unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let existing = trash.root.join("files/session-1");
    let retained = tx.stage_path.join("withdrawn.trashinfo");
    assert!(publish_fixture(&tx, &trash, "session-1", || {
        fs::write(&retained, b"previous reservation")?;
        fs::write(&existing, b"late collision")
    })
    .is_err());
    assert_eq!(fs::read(retained).unwrap(), b"previous reservation");
    assert_eq!(fs::read(existing).unwrap(), b"late collision");
    assert_eq!(
        fs::read_to_string(trash.root.join("info/session-1.trashinfo")).unwrap(),
        trash_info(&original, None).unwrap()
    );
    assert_eq!(
        fs::read(tx.stage_path.join("payload")).unwrap(),
        b"original"
    );
    assert!(tx.stage_path.join("70-withdraw-intent").is_file());
    assert!(!tx.stage_path.join("80-info-withdrawn").exists());
}
