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
