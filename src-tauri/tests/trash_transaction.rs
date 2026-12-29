//! RC-02.2 isolated Linux transaction laboratory. Not called by the app.
#![cfg(target_os = "linux")]

use serde::{Deserialize, Serialize};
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

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    version: u8,
    original_path_hex: String,
    boot_id: String,
    mount_id: u64,
    stage_device: u64,
    stage_inode: u64,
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
    stage: LockedDirectory,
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
        let stage = lock_stage(stage)?;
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
        let mount = mount_id(&parent)?;
        if mount_id(&source)? != mount || mount_id(&stage)? != mount {
            return Err(invalid("source or staging mount changed"));
        }
        let intent = Intent {
            version: 2,
            original_path_hex: hex(original),
            boot_id: boot_id()?,
            mount_id: mount,
            stage_device: stage_meta.dev(),
            stage_inode: stage_meta.ino(),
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

// RC-02.2b.2b: read-only restart inspection. A state is an observation,
// never authorization to move data. Original and session are supplied by
// the trusted fixture caller, not reconstructed from arbitrary journal paths.
#[derive(Debug, PartialEq, Eq)]
enum RestartState {
    OriginalObserved,
    StagedUnconfirmed,
    StagedObserved,
    PublishedObserved,
    WithdrawalObserved,
    NeedsReview,
}

fn boot_id() -> io::Result<String> {
    let value = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    let value = value.trim();
    if value.len() != 36 || !value.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return Err(invalid("unknown boot identity"));
    }
    Ok(value.to_owned())
}

fn read_record(directory: &File, name: &str, max: usize) -> io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    let path = fd_path(directory).join(name);
    let mut file = match open_source(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let before = file.metadata()?;
    // SAFETY: geteuid has no arguments.
    let uid = unsafe { libc::geteuid() };
    if !before.is_file()
        || before.uid() != uid
        || before.nlink() != 1
        || before.mode() & 0o777 != 0o600
        || before.len() > max as u64
        || mount_id(&file)? != mount_id(directory)?
    {
        return Err(invalid("unsafe recovery record"));
    }
    let mut bytes = Vec::new();
    (&mut file).take(max as u64 + 1).read_to_end(&mut bytes)?;
    let after = file.metadata()?;
    if bytes.len() > max
        || bytes.len() as u64 != before.len()
        || !same_file(&before, &after)
        || !same_file(&after, &fs::symlink_metadata(&path)?)
        || before.ctime() != after.ctime()
        || before.ctime_nsec() != after.ctime_nsec()
    {
        return Err(invalid("recovery record changed"));
    }
    Ok(Some(bytes))
}

fn read_marker(stage: &File, name: &str) -> io::Result<bool> {
    match read_record(stage, name, 3)? {
        None => Ok(false),
        Some(bytes) if bytes == b"v1\n" => Ok(true),
        Some(_) => Err(invalid("invalid recovery marker")),
    }
}

// None means absent; Some(false) means occupied but not the recorded source.
fn observed_source(directory: &File, name: &OsStr, intent: &Intent) -> io::Result<Option<bool>> {
    let path = fd_path(directory).join(name);
    let file = match open_source(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let meta = file.metadata()?;
    Ok(Some(
        same_file(&meta, &fs::symlink_metadata(&path)?)
            && meta.dev() == intent.source_device
            && meta.ino() == intent.source_inode
            && meta.len() == intent.source_bytes
            && meta.mtime() == intent.source_mtime
            && meta.mtime_nsec() == intent.source_mtime_nsec
            && mount_id(&file)? == intent.mount_id,
    ))
}

fn inspect_restart(original: &Path, session: &str) -> io::Result<RestartState> {
    use RestartState::*;
    let parent_path = original.parent().ok_or_else(|| invalid("missing parent"))?;
    let name = original
        .file_name()
        .ok_or_else(|| invalid("missing name"))?;
    if !original.is_absolute()
        || parent_path.canonicalize()? != parent_path
        || session.is_empty()
        || session.len() > 64
        || !session
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(invalid("untrusted recovery scope"));
    }
    let parent = open_directory(parent_path)?;
    let stage_path = parent_path.join(".dateifinder-transaction-fixture");
    let stage = private_trash_directory(&stage_path)?;
    let bytes = read_record(&stage, "00-intent.json", 65536)?
        .ok_or_else(|| invalid("missing recovery intent"))?;
    let intent: Intent = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    let p = parent.metadata()?;
    let st = stage.metadata()?;
    if intent.version != 2
        || intent.original_path_hex != hex(original)
        || intent.boot_id != boot_id()?
        || intent.mount_id != mount_id(&parent)?
        || intent.mount_id != mount_id(&stage)?
        || intent.parent_device != p.dev()
        || intent.parent_inode != p.ino()
        || intent.stage_device != st.dev()
        || intent.stage_inode != st.ino()
        || fs::read_link(fd_path(&parent))? != parent_path
    {
        return Err(invalid("recovery identity changed"));
    }
    let staged = read_marker(&stage, "10-staged")?;
    let rollback = read_marker(&stage, "20-rollback-intent")?;
    let rolled = read_marker(&stage, "30-rolled-back")?;
    let conflict = read_marker(&stage, "30-conflict")?;
    let publication = read_record(&stage, "40-publish-intent", 32768)?;
    let reserved = read_marker(&stage, "50-info-reserved")?;
    let published = read_marker(&stage, "60-published")?;
    let withdrawing = read_marker(&stage, "70-withdraw-intent")?;
    let withdrawn = read_marker(&stage, "80-info-withdrawn")?;
    let withdraw_conflict = read_marker(&stage, "80-withdraw-conflict")?;
    let source = observed_source(&parent, name, &intent)?;
    let payload = observed_source(&stage, OsStr::new("payload"), &intent)?;
    let retained = read_record(&stage, "withdrawn.trashinfo", 32768)?;
    for name in [
        "90-recovery-intent",
        "91-recovery-copy",
        "91-recovery-identity",
        "92-recovery-complete",
    ] {
        if fs::symlink_metadata(fd_path(&stage).join(name)).is_ok() {
            return Ok(NeedsReview);
        }
        absent(&fd_path(&stage).join(name))?;
    }
    if conflict || withdraw_conflict || source == Some(false) || payload == Some(false) {
        return Ok(NeedsReview);
    }
    if publication.is_none() {
        if reserved || published || withdrawing || withdrawn || retained.is_some() {
            return Ok(NeedsReview);
        }
        return Ok(match (source, payload, staged, rollback, rolled) {
            (Some(true), None, false, false, false) | (Some(true), None, _, true, true) => {
                OriginalObserved
            }
            (None, Some(true), false, false, false) => StagedUnconfirmed,
            (None, Some(true), true, false, false) => StagedObserved,
            _ => NeedsReview,
        });
    }
    if !staged || rollback || rolled || source.is_some() || !reserved {
        return Ok(NeedsReview);
    }
    let root = parent_path.join("fixture-trash");
    let expected_mapping = format!("{session}\n{}\n", hex(&root));
    if publication.as_deref() != Some(expected_mapping.as_bytes()) {
        return Err(invalid("publication mapping changed"));
    }
    let root_fd = private_trash_directory(&root)?;
    let files = private_trash_directory(&root.join("files"))?;
    let info = private_trash_directory(&root.join("info"))?;
    if mount_id(&root_fd)? != intent.mount_id
        || mount_id(&files)? != intent.mount_id
        || mount_id(&info)? != intent.mount_id
    {
        return Err(invalid("publication mount changed"));
    }
    let public = observed_source(&files, OsStr::new(session), &intent)?;
    let public_info = read_record(&info, &format!("{session}.trashinfo"), 32768)?;
    let expected = trash_info(original, None)?;
    if fs::read_link(fd_path(&stage))? != stage_path
        || fs::read_link(fd_path(&parent))? != parent_path
        || fs::read_link(fd_path(&files))? != root.join("files")
        || fs::read_link(fd_path(&info))? != root.join("info")
    {
        return Err(invalid("recovery directory changed"));
    }
    // Even exact bytes are not proof of reservation ownership after restart.
    // Interrupted reservations always require review; observations never
    // authorize cleanup or restoration.
    if published
        && !withdrawing
        && !withdrawn
        && payload.is_none()
        && public == Some(true)
        && retained.is_none()
        && public_info.as_deref() == Some(expected.as_bytes())
    {
        return Ok(PublishedObserved);
    }
    if withdrawing
        && withdrawn
        && !published
        && payload == Some(true)
        && public != Some(true)
        && public_info.is_none()
        && retained.as_deref() == Some(expected.as_bytes())
    {
        return Ok(WithdrawalObserved);
    }
    Ok(NeedsReview)
}

#[test]
fn restart_detects_unconfirmed_staging_without_mutation() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let stage = tx.stage_path.clone();
    assert!(tx.stage(|| {}, || Err(invalid("interrupted"))).is_err());
    drop(tx);
    let intent = fs::read(stage.join("00-intent.json")).unwrap();
    assert_eq!(
        inspect_restart(&original, "session-1").unwrap(),
        RestartState::StagedUnconfirmed
    );
    assert_eq!(fs::read(stage.join("00-intent.json")).unwrap(), intent);
    assert_eq!(fs::read(stage.join("payload")).unwrap(), b"original");
    assert!(!original.exists());
}

#[test]
fn restart_detects_prepared_and_staged_states() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    assert_eq!(
        inspect_restart(&original, "session-1").unwrap(),
        RestartState::OriginalObserved
    );
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    drop(tx);
    assert_eq!(
        inspect_restart(&original, "session-1").unwrap(),
        RestartState::StagedObserved
    );
}

#[test]
fn restart_refuses_modified_or_oversized_intent() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let record = tx.stage_path.join("00-intent.json");
    let mut intent: serde_json::Value =
        serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
    intent["original_path_hex"] = serde_json::json!("2f657463");
    fs::write(&record, serde_json::to_vec(&intent).unwrap()).unwrap();
    assert!(inspect_restart(&original, "session-1").is_err());
    fs::write(&record, vec![b'x'; 65537]).unwrap();
    assert!(inspect_restart(&original, "session-1").is_err());
    assert_eq!(fs::read(&original).unwrap(), b"original");
}

#[test]
fn restart_refuses_symlink_and_inconsistent_markers() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let marker = tx.stage_path.join("60-published");
    std::os::unix::fs::symlink(&original, &marker).unwrap();
    assert!(inspect_restart(&original, "session-1").is_err());
    fs::remove_file(marker).unwrap();
    tx.marker("60-published").unwrap();
    assert_eq!(
        inspect_restart(&original, "session-1").unwrap(),
        RestartState::NeedsReview
    );
    assert_eq!(
        fs::read(tx.stage_path.join("payload")).unwrap(),
        b"original"
    );
}

#[test]
fn restart_observes_completed_publication_and_rejects_wrong_session() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let trash = FixtureTrash::new(original.parent().unwrap()).unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    publish_fixture(&tx, &trash, "session-1", || Ok(())).unwrap();
    drop(tx);
    drop(trash);
    assert_eq!(
        inspect_restart(&original, "session-1").unwrap(),
        RestartState::PublishedObserved
    );
    assert!(inspect_restart(&original, "other-session").is_err());
}

#[test]
fn restart_requires_review_of_interrupted_reservation() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let trash = FixtureTrash::new(original.parent().unwrap()).unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    assert!(publish_fixture(&tx, &trash, "session-1", || { Err(invalid("interrupted")) }).is_err());
    let payload = tx.stage_path.join("payload");
    drop(tx);
    assert_eq!(
        inspect_restart(&original, "session-1").unwrap(),
        RestartState::NeedsReview
    );
    assert_eq!(fs::read(payload).unwrap(), b"original");
}

#[test]
fn restart_observes_withdrawn_metadata_without_retry() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let trash = FixtureTrash::new(original.parent().unwrap()).unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let foreign = trash.root.join("files/session-1");
    assert!(publish_fixture(&tx, &trash, "session-1", || {
        fs::write(&foreign, b"foreign")
    })
    .is_err());
    drop(tx);
    assert_eq!(
        inspect_restart(&original, "session-1").unwrap(),
        RestartState::WithdrawalObserved
    );
    assert_eq!(fs::read(foreign).unwrap(), b"foreign");
}

// Active recovery laboratory: the caller holds an independently captured
// approval from before staging. This is intentionally not a production
// persistent trust store. No journal alone may authorize writing a file.
const RECOVERY_FIXTURE_LIMIT: u64 = 1024 * 1024;

struct LockedDirectory(File);

impl std::ops::Deref for LockedDirectory {
    type Target = File;

    fn deref(&self) -> &File {
        &self.0
    }
}

impl Drop for LockedDirectory {
    fn drop(&mut self) {
        // A fork in another test thread can temporarily inherit this open file
        // description before exec closes its CLOEXEC descriptor. Closing only
        // our handle may therefore leave the lock held. Explicitly unlock at
        // the end of the protected scope; the child never uses this handle.
        // SAFETY: the File remains owned and open throughout this syscall.
        loop {
            let result = unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
            if result == 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                break;
            }
        }
        // File drop still closes the descriptor even on unexpected errors.
    }
}

fn lock_stage(stage: File) -> io::Result<LockedDirectory> {
    // SAFETY: the live descriptor is owned here; failure closes it and
    // successful acquisition transfers it to the exclusive scope guard.
    let result = unsafe { libc::flock(stage.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if result == 0 {
        Ok(LockedDirectory(stage))
    } else {
        Err(io::Error::last_os_error())
    }
}

#[test]
fn recovery_lock_releases_while_inherited_description_remains_open() {
    let dir = tempfile::tempdir().unwrap();
    let guard = lock_stage(open_directory(dir.path()).unwrap()).unwrap();
    // Model a temporary inherited descriptor without nondeterministic fork timing.
    let inherited = guard.try_clone().unwrap();
    match lock_stage(open_directory(dir.path()).unwrap()) {
        Err(error) => assert_eq!(error.kind(), io::ErrorKind::WouldBlock),
        Ok(_) => panic!("a second owner must not acquire the protected directory"),
    }
    drop(guard);
    let next = lock_stage(open_directory(dir.path()).unwrap()).unwrap();
    drop(inherited);
    match lock_stage(open_directory(dir.path()).unwrap()) {
        Err(error) => assert_eq!(error.kind(), io::ErrorKind::WouldBlock),
        Ok(_) => panic!("the independent owner must retain its exclusive lock"),
    }
    drop(next);
    assert!(lock_stage(open_directory(dir.path()).unwrap()).is_ok());
}

struct RecoveryApproval {
    original: PathBuf,
    session: String,
    intent: Vec<u8>,
    source_bytes: Vec<u8>,
}

impl RecoveryApproval {
    fn capture(tx: &Transaction, session: &str) -> io::Result<Self> {
        if !valid_recovery_session(session) {
            return Err(invalid("invalid approval session"));
        }
        let intent = read_record(&tx.stage, "00-intent.json", 65536)?
            .ok_or_else(|| invalid("missing approval intent"))?;
        if !tx.parent_unchanged() {
            return Err(invalid("approval directory changed"));
        }
        let source_bytes = bounded_snapshot(&tx.source, &fd_path(&tx.parent).join(&tx.name))?;
        let current = tx.source.metadata()?;
        if !same_file(&tx.initial, &current)
            || current.ctime() != tx.initial.ctime()
            || current.ctime_nsec() != tx.initial.ctime_nsec()
        {
            return Err(invalid("approval source changed"));
        }
        Ok(Self {
            original: tx.original.clone(),
            session: session.to_owned(),
            intent,
            source_bytes,
        })
    }
}

fn bounded_snapshot(file: &File, path: &Path) -> io::Result<Vec<u8>> {
    use std::os::unix::fs::FileExt;
    let before = file.metadata()?;
    if before.len() > RECOVERY_FIXTURE_LIMIT || !same_file(&before, &fs::symlink_metadata(path)?) {
        return Err(invalid("unsafe recovery snapshot"));
    }
    let mut bytes = vec![0; before.len() as usize];
    file.read_exact_at(&mut bytes, 0)?;
    let after = file.metadata()?;
    if !same_file(&before, &after)
        || !same_file(&after, &fs::symlink_metadata(path)?)
        || before.ctime() != after.ctime()
        || before.ctime_nsec() != after.ctime_nsec()
    {
        return Err(invalid("recovery snapshot changed"));
    }
    Ok(bytes)
}

fn durable_recovery_record(stage: &File, name: &str, bytes: &[u8]) -> io::Result<File> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(fd_path(stage).join(name))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    stage.sync_all()?;
    Ok(file)
}

fn recover_staged_copy(
    approval: &RecoveryApproval,
    confirmed: bool,
    before_publish: impl FnOnce() -> io::Result<()>,
    after_publish: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    if !confirmed {
        return Err(invalid("recovery not confirmed"));
    }
    let original = &approval.original;
    let parent_path = original.parent().ok_or_else(|| invalid("missing parent"))?;
    let name = original
        .file_name()
        .ok_or_else(|| invalid("missing original name"))?;
    let parent = open_directory(parent_path)?;
    let stage_path = parent_path.join(".dateifinder-transaction-fixture");
    let stage = private_trash_directory(&stage_path)?;
    let stage = lock_stage(stage)?;
    if inspect_restart(original, &approval.session)? != RestartState::StagedObserved
        || read_record(&stage, "00-intent.json", 65536)?.as_deref()
            != Some(approval.intent.as_slice())
    {
        return Err(invalid("recovery state not approved"));
    }
    let intent: Intent = serde_json::from_slice(&approval.intent).map_err(io::Error::other)?;
    let parent_meta = parent.metadata()?;
    let stage_meta = stage.metadata()?;
    let directories_match = || -> io::Result<bool> {
        Ok(fs::read_link(fd_path(&parent))? == parent_path
            && fs::read_link(fd_path(&stage))? == stage_path
            && parent_meta.dev() == intent.parent_device
            && parent_meta.ino() == intent.parent_inode
            && stage_meta.dev() == intent.stage_device
            && stage_meta.ino() == intent.stage_inode
            && mount_id(&parent)? == intent.mount_id
            && mount_id(&stage)? == intent.mount_id
            && boot_id()? == intent.boot_id)
    };
    if !directories_match()? {
        return Err(invalid("recovery directories changed"));
    }
    let payload_path = fd_path(&stage).join("payload");
    let payload = open_source(&payload_path)?;
    let source_meta = payload.metadata()?;
    let source_matches = || -> io::Result<bool> {
        Ok(source_meta.dev() == intent.source_device
            && source_meta.ino() == intent.source_inode
            && source_meta.len() == intent.source_bytes
            && source_meta.mtime() == intent.source_mtime
            && source_meta.mtime_nsec() == intent.source_mtime_nsec
            && same_file(&source_meta, &payload.metadata()?)
            && mount_id(&payload)? == intent.mount_id
            && bounded_snapshot(&payload, &payload_path)? == approval.source_bytes)
    };
    if !source_matches()? {
        return Err(invalid("recovery payload changed"));
    }
    let destination = fd_path(&parent).join(name);
    absent(&destination)?;
    // Intent is durable before creating or publishing any copy. A partially
    // completed operation is deliberately blocked on subsequent invocations.
    durable_recovery_record(&stage, "90-recovery-intent", &approval.intent)?;
    let copy_path = fd_path(&stage).join("91-recovery-copy");
    let copy = durable_recovery_record(&stage, "91-recovery-copy", &approval.source_bytes)?;
    let identity = RecoveryCopyIdentity::capture(&copy, &approval.session)?;
    let identity_bytes = serde_json::to_vec(&identity).map_err(io::Error::other)?;
    durable_recovery_record(&stage, "91-recovery-identity", &identity_bytes)?;
    before_publish()?;
    if !directories_match()?
        || !source_matches()?
        || !identity.matches(&copy, &copy_path, approval)?
        || mount_id(&copy)? != intent.mount_id
    {
        return Err(invalid("recovery changed before publication"));
    }
    rename_noreplace(&stage, OsStr::new("91-recovery-copy"), &parent, name)?;
    parent.sync_all()?;
    stage.sync_all()?;
    after_publish()?;
    if !directories_match()?
        || !source_matches()?
        || !identity.matches(&copy, &destination, approval)?
    {
        return Err(invalid("recovery publication uncertain"));
    }
    durable_recovery_record(&stage, "92-recovery-complete", b"v1\n")?;
    Ok(())
}

#[test]
fn active_recovery_requires_confirmation_and_preserves_payload() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let approval = RecoveryApproval::capture(&tx, "session-1").unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let stage = tx.stage_path.clone();
    drop(tx);
    assert!(recover_staged_copy(&approval, false, || Ok(()), || Ok(())).is_err());
    assert!(!stage.join("90-recovery-intent").exists());
    recover_staged_copy(&approval, true, || Ok(()), || Ok(())).unwrap();
    assert_eq!(fs::read(&original).unwrap(), b"original");
    assert_eq!(fs::read(stage.join("payload")).unwrap(), b"original");
    assert!(stage.join("92-recovery-complete").is_file());
    assert!(recover_staged_copy(&approval, true, || Ok(()), || Ok(())).is_err());
}

#[test]
fn active_recovery_refuses_live_transaction_lock() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let approval = RecoveryApproval::capture(&tx, "session-1").unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    assert!(recover_staged_copy(&approval, true, || Ok(()), || Ok(())).is_err());
    assert!(!tx.stage_path.join("90-recovery-intent").exists());
    assert!(!original.exists());
}

#[test]
fn active_recovery_collision_preserves_all_copies() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let approval = RecoveryApproval::capture(&tx, "session-1").unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let stage = tx.stage_path.clone();
    drop(tx);
    assert!(recover_staged_copy(
        &approval,
        true,
        || fs::write(&original, b"foreign"),
        || Ok(())
    )
    .is_err());
    assert_eq!(fs::read(&original).unwrap(), b"foreign");
    assert_eq!(fs::read(stage.join("payload")).unwrap(), b"original");
    assert_eq!(
        fs::read(stage.join("91-recovery-copy")).unwrap(),
        b"original"
    );
    assert!(!stage.join("92-recovery-complete").exists());
}

#[test]
fn active_recovery_interruption_after_publish_blocks_retry() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let approval = RecoveryApproval::capture(&tx, "session-1").unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let stage = tx.stage_path.clone();
    drop(tx);
    assert!(
        recover_staged_copy(&approval, true, || Ok(()), || Err(invalid("interrupted"))).is_err()
    );
    assert_eq!(fs::read(&original).unwrap(), b"original");
    assert_eq!(fs::read(stage.join("payload")).unwrap(), b"original");
    assert!(!stage.join("92-recovery-complete").exists());
    assert!(recover_staged_copy(&approval, true, || Ok(()), || Ok(())).is_err());
    assert_eq!(
        inspect_restart(&original, "session-1").unwrap(),
        RestartState::NeedsReview
    );
}

#[test]
fn active_recovery_interruption_before_publish_blocks_retry() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let approval = RecoveryApproval::capture(&tx, "session-1").unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let stage = tx.stage_path.clone();
    drop(tx);
    assert!(
        recover_staged_copy(&approval, true, || Err(invalid("interrupted")), || Ok(())).is_err()
    );
    assert!(!original.exists());
    assert_eq!(fs::read(stage.join("payload")).unwrap(), b"original");
    assert_eq!(
        fs::read(stage.join("91-recovery-copy")).unwrap(),
        b"original"
    );
    assert!(recover_staged_copy(&approval, true, || Ok(()), || Ok(())).is_err());
}

#[test]
fn active_recovery_refuses_modified_approval_intent() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let approval = RecoveryApproval::capture(&tx, "session-1").unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let stage = tx.stage_path.clone();
    drop(tx);
    let mut changed = approval.intent.clone();
    changed.push(b' ');
    fs::write(stage.join("00-intent.json"), changed).unwrap();
    assert!(recover_staged_copy(&approval, true, || Ok(()), || Ok(())).is_err());
    assert!(!stage.join("90-recovery-intent").exists());
    assert_eq!(fs::read(stage.join("payload")).unwrap(), b"original");
}

#[test]
fn active_recovery_refuses_unconfirmed_staging() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let approval = RecoveryApproval::capture(&tx, "session-1").unwrap();
    assert!(tx.stage(|| {}, || Err(invalid("interrupted"))).is_err());
    let stage = tx.stage_path.clone();
    drop(tx);
    assert!(recover_staged_copy(&approval, true, || Ok(()), || Ok(())).is_err());
    assert!(!stage.join("90-recovery-intent").exists());
    assert_eq!(fs::read(stage.join("payload")).unwrap(), b"original");
}

// Separate private approval storage, not a record inside the staging directory.
// The caller must independently supply the trusted store, original and session.
// This is still a bounded fixture, not a production authentication mechanism.
const APPROVAL_MAGIC: &[u8] = b"DFAPP2\0";
const APPROVAL_INTENT_LIMIT: usize = 65536;

fn valid_recovery_session(session: &str) -> bool {
    !session.is_empty()
        && session.len() <= 64
        && session
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn approval_store(store: &Path, original: &Path, session: &str) -> io::Result<File> {
    let parent = original.parent().ok_or_else(|| invalid("missing parent"))?;
    if !original.is_absolute()
        || parent.canonicalize()? != parent
        || store.canonicalize()? != store
        || store.starts_with(parent)
        || parent.starts_with(store)
        || !valid_recovery_session(session)
    {
        return Err(invalid("untrusted approval scope"));
    }
    private_trash_directory(store)
}

fn persist_approval(tx: &Transaction, store: &Path, session: &str) -> io::Result<()> {
    let directory = approval_store(store, &tx.original, session)?;
    let directory = lock_stage(directory)?;
    if inspect_restart(&tx.original, session)? != RestartState::OriginalObserved {
        return Err(invalid("approval must precede staging"));
    }
    let approval = RecoveryApproval::capture(tx, session)?;
    if approval.intent.len() > APPROVAL_INTENT_LIMIT {
        return Err(invalid("approval intent too large"));
    }
    let mut record = Vec::new();
    record.extend_from_slice(APPROVAL_MAGIC);
    record.push(approval.session.len() as u8);
    record.extend_from_slice(approval.session.as_bytes());
    record.extend_from_slice(&(approval.intent.len() as u32).to_le_bytes());
    record.extend_from_slice(&approval.intent);
    record.extend_from_slice(&approval.source_bytes);
    durable_recovery_record(&directory, &format!("{session}.approval"), &record)?;
    if fs::read_link(fd_path(&directory))? != store {
        return Err(invalid("approval store changed"));
    }
    Ok(())
}

fn load_approval(store: &Path, original: &Path, session: &str) -> io::Result<RecoveryApproval> {
    let directory = approval_store(store, original, session)?;
    let directory = lock_stage(directory)?;
    let cap =
        APPROVAL_MAGIC.len() + 1 + 64 + 4 + APPROVAL_INTENT_LIMIT + RECOVERY_FIXTURE_LIMIT as usize;
    let record = read_record(&directory, &format!("{session}.approval"), cap)?
        .ok_or_else(|| invalid("missing approval"))?;
    let body = record
        .strip_prefix(APPROVAL_MAGIC)
        .ok_or_else(|| invalid("unknown approval format"))?;
    let body = body
        .strip_prefix(&[session.len() as u8])
        .and_then(|bytes| bytes.strip_prefix(session.as_bytes()))
        .ok_or_else(|| invalid("approval session mismatch"))?;
    let length = body.get(..4).ok_or_else(|| invalid("truncated approval"))?;
    let length = u32::from_le_bytes(length.try_into().map_err(io::Error::other)?) as usize;
    if length == 0 || length > APPROVAL_INTENT_LIMIT || body.len() < 4 + length {
        return Err(invalid("invalid approval intent length"));
    }
    let intent = &body[4..4 + length];
    let source_bytes = &body[4 + length..];
    let parsed: Intent = serde_json::from_slice(intent).map_err(io::Error::other)?;
    if parsed.version != 2
        || parsed.original_path_hex != hex(original)
        || parsed.boot_id != boot_id()?
        || parsed.source_bytes != source_bytes.len() as u64
        || source_bytes.len() as u64 > RECOVERY_FIXTURE_LIMIT
        || fs::read_link(fd_path(&directory))? != store
    {
        return Err(invalid("approval does not match trusted scope"));
    }
    Ok(RecoveryApproval {
        original: original.to_owned(),
        session: session.to_owned(),
        intent: intent.to_vec(),
        source_bytes: source_bytes.to_vec(),
    })
}

fn private_fixture_dir(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new().mode(0o700).create(path)?;
    open_directory(
        path.parent()
            .ok_or_else(|| invalid("missing fixture parent"))?,
    )?
    .sync_all()
}

// The child writes only newly created fixture data in exclusive directories.
// No existing source can be selected by the environment parameter.
#[test]
fn persistent_recovery_survives_process_exit() {
    const CHILD_ROOT: &str = "DATEIFINDER_TEST_APPROVAL_CHILD_ROOT";
    const SESSION: &str = "process-session";
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        let root = PathBuf::from(root);
        let source = root.join("source");
        let store = root.join("approval-store");
        private_fixture_dir(&source).unwrap();
        private_fixture_dir(&store).unwrap();
        let original = source.join("original.txt");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&original)
            .unwrap();
        file.write_all(b"original").unwrap();
        file.sync_all().unwrap();
        open_directory(&source).unwrap().sync_all().unwrap();
        let tx = Transaction::prepare(&original).unwrap();
        persist_approval(&tx, &store, SESSION).unwrap();
        assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().canonicalize().unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "persistent_recovery_survives_process_exit"])
        .env(CHILD_ROOT, &root_path)
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        if start.elapsed() >= std::time::Duration::from_secs(10) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("fixture child exceeded its time budget");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let original = root_path.join("source/original.txt");
    let store = root_path.join("approval-store");
    let stage = root_path.join("source/.dateifinder-transaction-fixture");
    assert!(!original.exists());
    let approval = load_approval(&store, &original, SESSION).unwrap();
    recover_staged_copy(&approval, true, || Ok(()), || Ok(())).unwrap();
    assert_eq!(fs::read(&original).unwrap(), b"original");
    assert_eq!(fs::read(stage.join("payload")).unwrap(), b"original");
    assert!(stage.join("92-recovery-complete").is_file());
    assert!(recover_staged_copy(&approval, true, || Ok(()), || Ok(())).is_err());
}

fn approval_fixture() -> (tempfile::TempDir, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().canonicalize().unwrap().join("approval-store");
    private_fixture_dir(&path).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o700);
    (root, path)
}

#[test]
fn persistent_approval_refuses_public_store() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, original) = fixture();
    let (_store, store_path) = approval_fixture();
    let tx = Transaction::prepare(&original).unwrap();
    fs::set_permissions(&store_path, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(persist_approval(&tx, &store_path, "one").is_err());
    assert!(load_approval(&store_path, &original, "one").is_err());
    assert!(!store_path.join("one.approval").exists());
    assert_eq!(fs::read(&original).unwrap(), b"original");
}

#[test]
fn persistent_approval_refuses_duplicate_session() {
    let (_dir, original) = fixture();
    let (_store, store_path) = approval_fixture();
    let tx = Transaction::prepare(&original).unwrap();
    persist_approval(&tx, &store_path, "one").unwrap();
    let record = store_path.join("one.approval");
    let before = fs::read(&record).unwrap();
    assert!(persist_approval(&tx, &store_path, "one").is_err());
    assert_eq!(fs::read(record).unwrap(), before);
    assert!(persist_approval(&tx, &store_path, "../escape").is_err());
    assert!(persist_approval(&tx, &tx.stage_path, "one").is_err());
}

#[test]
fn persistent_approval_refuses_missing_and_wrong_scope() {
    let (_dir, original) = fixture();
    let (_other_dir, other) = fixture();
    let (_store, store_path) = approval_fixture();
    let tx = Transaction::prepare(&original).unwrap();
    persist_approval(&tx, &store_path, "one").unwrap();
    assert!(load_approval(&store_path, &other, "one").is_err());
    assert!(load_approval(&store_path, &original, "missing").is_err());
    assert!(load_approval(&store_path, &original, "../one").is_err());
    assert_eq!(fs::read(&other).unwrap(), b"original");
}

#[test]
fn persistent_approval_refuses_symlink_hardlink_and_oversized_record() {
    let (_dir, original) = fixture();
    let (_store, store_path) = approval_fixture();
    let tx = Transaction::prepare(&original).unwrap();
    persist_approval(&tx, &store_path, "one").unwrap();
    let record = store_path.join("one.approval");
    let symlink = store_path.join("link.approval");
    std::os::unix::fs::symlink(&record, symlink).unwrap();
    assert!(load_approval(&store_path, &original, "link").is_err());
    let hardlink = store_path.join("hard.approval");
    fs::hard_link(&record, &hardlink).unwrap();
    assert!(load_approval(&store_path, &original, "one").is_err());
    fs::remove_file(hardlink).unwrap();
    fs::write(
        &record,
        vec![0; RECOVERY_FIXTURE_LIMIT as usize + APPROVAL_INTENT_LIMIT + 128],
    )
    .unwrap();
    assert!(load_approval(&store_path, &original, "one").is_err());
    fs::write(&record, APPROVAL_MAGIC).unwrap();
    assert!(load_approval(&store_path, &original, "one").is_err());
}

#[test]
fn persistent_approval_detects_changed_payload_bytes() {
    let (_dir, original) = fixture();
    let (_store, store_path) = approval_fixture();
    let tx = Transaction::prepare(&original).unwrap();
    persist_approval(&tx, &store_path, "one").unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let stage = tx.stage_path.clone();
    let metadata = tx.source.metadata().unwrap();
    let payload = stage.join("payload");
    drop(tx);
    fs::write(&payload, b"modified").unwrap();
    // Restore the original mtime to exercise the independently stored bytes.
    let times = [
        libc::timespec {
            tv_sec: metadata.atime(),
            tv_nsec: metadata.atime_nsec(),
        },
        libc::timespec {
            tv_sec: metadata.mtime(),
            tv_nsec: metadata.mtime_nsec(),
        },
    ];
    let name = CString::new(payload.as_os_str().as_bytes()).unwrap();
    // SAFETY: name and times remain valid for this syscall on a fixture file.
    assert_eq!(
        unsafe { libc::utimensat(libc::AT_FDCWD, name.as_ptr(), times.as_ptr(), 0) },
        0
    );
    let approval = load_approval(&store_path, &original, "one").unwrap();
    assert_eq!(
        inspect_restart(&original, "one").unwrap(),
        RestartState::StagedObserved
    );
    assert!(recover_staged_copy(&approval, true, || Ok(()), || Ok(())).is_err());
    assert!(!original.exists());
    assert!(!stage.join("90-recovery-intent").exists());
    assert_eq!(fs::read(payload).unwrap(), b"modified");
}

#[test]
fn persistent_approval_refuses_renamed_session_record() {
    let (_dir, original) = fixture();
    let (_store, store_path) = approval_fixture();
    let tx = Transaction::prepare(&original).unwrap();
    persist_approval(&tx, &store_path, "one").unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let stage = tx.stage_path.clone();
    drop(tx);
    fs::copy(
        store_path.join("one.approval"),
        store_path.join("two.approval"),
    )
    .unwrap();
    assert!(load_approval(&store_path, &original, "two").is_err());
    let approval = load_approval(&store_path, &original, "one").unwrap();
    assert_eq!(approval.session, "one");
    assert!(!stage.join("90-recovery-intent").exists());
    assert!(!original.exists());
    recover_staged_copy(&approval, true, || Ok(()), || Ok(())).unwrap();
    assert_eq!(fs::read(&original).unwrap(), b"original");
    assert_eq!(fs::read(stage.join("payload")).unwrap(), b"original");
}

// The identity record is durable before publication. Inode and exact bytes
// are observational evidence, not authentication against a same-UID attacker.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RecoveryCopyIdentity {
    version: u8,
    session: String,
    device: u64,
    inode: u64,
    length: u64,
    mtime: i64,
    mtime_nsec: i64,
    mount: u64,
}

impl RecoveryCopyIdentity {
    fn capture(file: &File, session: &str) -> io::Result<Self> {
        let meta = file.metadata()?;
        Ok(Self {
            version: 1,
            session: session.to_owned(),
            device: meta.dev(),
            inode: meta.ino(),
            length: meta.len(),
            mtime: meta.mtime(),
            mtime_nsec: meta.mtime_nsec(),
            mount: mount_id(file)?,
        })
    }

    fn matches(&self, file: &File, path: &Path, approval: &RecoveryApproval) -> io::Result<bool> {
        let meta = file.metadata()?;
        // SAFETY: geteuid has no arguments.
        let uid = unsafe { libc::geteuid() };
        Ok(self.version == 1
            && self.session == approval.session
            && meta.is_file()
            && meta.nlink() == 1
            && meta.uid() == uid
            && meta.mode() & 0o777 == 0o600
            && meta.dev() == self.device
            && meta.ino() == self.inode
            && meta.len() == self.length
            && meta.mtime() == self.mtime
            && meta.mtime_nsec() == self.mtime_nsec
            && mount_id(file)? == self.mount
            && bounded_snapshot(file, path)? == approval.source_bytes
            && same_file(&meta, &file.metadata()?))
    }

    fn observed(&self, path: &Path, approval: &RecoveryApproval) -> io::Result<Option<bool>> {
        match open_source(path) {
            Ok(file) => Ok(Some(self.matches(&file, path, approval)?)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum RecoveryObservation {
    PrivateCopyObserved,
    PublishedCopyObserved,
    CompletedCopyObserved,
    NeedsReview,
}

// No cleanup, rename, retry or completion marker is written by this function.
// An independent, already-loaded approval is required; any ambiguity blocks.
fn inspect_recovery_copy(approval: &RecoveryApproval) -> io::Result<RecoveryObservation> {
    use RecoveryObservation::*;
    let original = &approval.original;
    let parent_path = original.parent().ok_or_else(|| invalid("missing parent"))?;
    let name = original
        .file_name()
        .ok_or_else(|| invalid("missing original name"))?;
    let parent = open_directory(parent_path)?;
    let stage_path = parent_path.join(".dateifinder-transaction-fixture");
    let stage = private_trash_directory(&stage_path)?;
    let stage = lock_stage(stage)?;
    let intent: Intent = serde_json::from_slice(&approval.intent).map_err(io::Error::other)?;
    let p = parent.metadata()?;
    let st = stage.metadata()?;
    let directories_match = || -> io::Result<bool> {
        Ok(intent.version == 2
            && intent.original_path_hex == hex(original)
            && intent.boot_id == boot_id()?
            && intent.mount_id == mount_id(&parent)?
            && intent.mount_id == mount_id(&stage)?
            && intent.parent_device == p.dev()
            && intent.parent_inode == p.ino()
            && intent.stage_device == st.dev()
            && intent.stage_inode == st.ino()
            && fs::read_link(fd_path(&parent))? == parent_path
            && fs::read_link(fd_path(&stage))? == stage_path)
    };
    if !directories_match()?
        || read_record(&stage, "00-intent.json", 65536)?.as_deref()
            != Some(approval.intent.as_slice())
        || read_record(&stage, "90-recovery-intent", 65536)?.as_deref()
            != Some(approval.intent.as_slice())
        || !read_marker(&stage, "10-staged")?
    {
        return Ok(NeedsReview);
    }
    for marker in [
        "20-rollback-intent",
        "30-rolled-back",
        "30-conflict",
        "40-publish-intent",
        "50-info-reserved",
        "60-published",
        "70-withdraw-intent",
        "80-info-withdrawn",
        "80-withdraw-conflict",
        "withdrawn.trashinfo",
    ] {
        if read_record(&stage, marker, 32768)?.is_some() {
            return Ok(NeedsReview);
        }
    }
    let payload_path = fd_path(&stage).join("payload");
    let payload = open_source(&payload_path)?;
    if observed_source(&stage, OsStr::new("payload"), &intent)? != Some(true)
        || bounded_snapshot(&payload, &payload_path)? != approval.source_bytes
    {
        return Ok(NeedsReview);
    }
    let Some(bytes) = read_record(&stage, "91-recovery-identity", 4096)? else {
        return Ok(NeedsReview);
    };
    let identity: RecoveryCopyIdentity =
        serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    if identity.mount != intent.mount_id || identity.device != intent.stage_device {
        return Ok(NeedsReview);
    }
    let private = identity.observed(&fd_path(&stage).join("91-recovery-copy"), approval)?;
    let public = identity.observed(&fd_path(&parent).join(name), approval)?;
    let complete = read_marker(&stage, "92-recovery-complete")?;
    if !directories_match()? {
        return Ok(NeedsReview);
    }
    Ok(match (private, public, complete) {
        (Some(true), None, false) => PrivateCopyObserved,
        (None, Some(true), false) => PublishedCopyObserved,
        (None, Some(true), true) => CompletedCopyObserved,
        _ => NeedsReview,
    })
}

#[test]
fn recovery_observation_refuses_replaced_public_copy() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let approval = RecoveryApproval::capture(&tx, "session-1").unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let stage = tx.stage_path.clone();
    drop(tx);
    recover_staged_copy(&approval, true, || Ok(()), || Ok(())).unwrap();
    assert_eq!(
        inspect_recovery_copy(&approval).unwrap(),
        RecoveryObservation::CompletedCopyObserved
    );
    let retained = stage.join("retained-copy");
    fs::rename(&original, &retained).unwrap();
    fs::copy(&retained, &original).unwrap();
    assert_eq!(
        inspect_recovery_copy(&approval).unwrap(),
        RecoveryObservation::NeedsReview
    );
    assert_eq!(fs::read(&original).unwrap(), b"original");
    assert_eq!(fs::read(retained).unwrap(), b"original");
    assert_eq!(fs::read(stage.join("payload")).unwrap(), b"original");
}

#[test]
fn recovery_observation_refuses_collision_and_missing_identity() {
    let (_dir, original) = fixture();
    let tx = Transaction::prepare(&original).unwrap();
    let approval = RecoveryApproval::capture(&tx, "session-1").unwrap();
    assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
    let stage = tx.stage_path.clone();
    drop(tx);
    assert!(
        recover_staged_copy(&approval, true, || Err(invalid("interrupted")), || Ok(())).is_err()
    );
    assert_eq!(
        inspect_recovery_copy(&approval).unwrap(),
        RecoveryObservation::PrivateCopyObserved
    );
    fs::write(&original, b"foreign").unwrap();
    assert_eq!(
        inspect_recovery_copy(&approval).unwrap(),
        RecoveryObservation::NeedsReview
    );
    fs::rename(
        stage.join("91-recovery-identity"),
        stage.join("retained-identity"),
    )
    .unwrap();
    assert_eq!(
        inspect_recovery_copy(&approval).unwrap(),
        RecoveryObservation::NeedsReview
    );
    assert_eq!(fs::read(&original).unwrap(), b"foreign");
    assert_eq!(
        fs::read(stage.join("91-recovery-copy")).unwrap(),
        b"original"
    );
    assert_eq!(fs::read(stage.join("payload")).unwrap(), b"original");
}

#[test]
fn recovery_observation_survives_sigkill_at_publication_boundaries() {
    use std::os::unix::process::ExitStatusExt;
    const CHILD_ROOT: &str = "DATEIFINDER_TEST_KILL_ROOT";
    const CHILD_PHASE: &str = "DATEIFINDER_TEST_KILL_PHASE";
    const SESSION: &str = "kill-session";
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        let root = PathBuf::from(root);
        let phase = std::env::var(CHILD_PHASE).unwrap();
        assert!(phase == "before" || phase == "after");
        let source = root.join("source");
        let store = root.join("approval-store");
        private_fixture_dir(&source).unwrap();
        private_fixture_dir(&store).unwrap();
        let original = source.join("original.txt");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&original)
            .unwrap();
        file.write_all(b"original").unwrap();
        file.sync_all().unwrap();
        open_directory(&source).unwrap().sync_all().unwrap();
        let tx = Transaction::prepare(&original).unwrap();
        persist_approval(&tx, &store, SESSION).unwrap();
        assert_eq!(tx.stage(|| {}, || Ok(())).unwrap(), Outcome::Staged);
        drop(tx);
        let approval = load_approval(&store, &original, SESSION).unwrap();
        let kill_at = |boundary: &str| -> io::Result<()> {
            if phase == boundary {
                // SAFETY: this is the dedicated isolated test child, not the
                // parent test runner or any unrelated process.
                unsafe { libc::raise(libc::SIGKILL) };
                return Err(invalid("SIGKILL unexpectedly returned"));
            }
            Ok(())
        };
        recover_staged_copy(&approval, true, || kill_at("before"), || kill_at("after")).unwrap();
        panic!("child must be killed at the selected boundary");
    }
    for (phase, expected) in [
        ("before", RecoveryObservation::PrivateCopyObserved),
        ("after", RecoveryObservation::PublishedCopyObserved),
    ] {
        let root = tempfile::tempdir().unwrap();
        let root_path = root.path().canonicalize().unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "recovery_observation_survives_sigkill_at_publication_boundaries",
            ])
            .env(CHILD_ROOT, &root_path)
            .env(CHILD_PHASE, phase)
            .spawn()
            .unwrap();
        let start = std::time::Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert_eq!(status.signal(), Some(libc::SIGKILL));
                break;
            }
            if start.elapsed() >= std::time::Duration::from_secs(10) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("fixture child exceeded its time budget");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let original = root_path.join("source/original.txt");
        let store = root_path.join("approval-store");
        let stage = root_path.join("source/.dateifinder-transaction-fixture");
        let approval = load_approval(&store, &original, SESSION).unwrap();
        assert_eq!(inspect_recovery_copy(&approval).unwrap(), expected);
        assert_eq!(fs::read(stage.join("payload")).unwrap(), b"original");
        assert!(!stage.join("92-recovery-complete").exists());
        assert!(recover_staged_copy(&approval, true, || Ok(()), || Ok(())).is_err());
        if phase == "before" {
            assert!(!original.exists());
            assert_eq!(
                fs::read(stage.join("91-recovery-copy")).unwrap(),
                b"original"
            );
        } else {
            assert_eq!(fs::read(&original).unwrap(), b"original");
            assert!(!stage.join("91-recovery-copy").exists());
        }
    }
}
