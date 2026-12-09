//! Native Linux trash only. No unlink/delete fallback, and no retry on ambiguity.
use crate::file_actions::source_identity;
use gio::prelude::*;
use std::{
    fs,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

fn verify_source(root: &Path, path: &Path, expected: &str) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_file()
        || !path.starts_with(root)
        || root.canonicalize().ok().as_deref() != Some(root)
        || path.canonicalize().ok().as_deref() != Some(path)
        || source_identity(&metadata).as_deref() != Some(expected)
    {
        return Err("Dateiidentität oder Suchort hat sich verändert. Bitte erneut suchen.".into());
    }
    Ok(())
}

// The same open file and mount/parent anchor must survive confirmation,
// journal creation and the final preflight. This is not an atomic GIO rename.
pub(crate) struct VerifiedTrashSource {
    file: fs::File,
    anchor: String,
}

impl VerifiedTrashSource {
    pub(crate) fn open(root: &Path, path: &Path, expected: &str) -> Result<Self, String> {
        verify_source(root, path, expected)?;
        let anchor = crate::trash_lookup::recovery_anchor(path)
            .ok_or("Datenträgeridentität nicht prüfbar. Papierkorb-Aktion abgebrochen.")?;
        let file = crate::trash_lookup::hold_source(path, expected)
            .ok_or("Quelldatei nicht eindeutig geöffnet. Papierkorb-Aktion abgebrochen.")?;
        let source = Self { file, anchor };
        source.verify(root, path, expected)?;
        Ok(source)
    }

    pub(crate) fn file(&self) -> &fs::File {
        &self.file
    }

    pub(crate) fn anchor(&self) -> &str {
        &self.anchor
    }

    fn verify(&self, root: &Path, path: &Path, expected: &str) -> Result<(), String> {
        verify_source(root, path, expected)?;
        let metadata = self.file.metadata().map_err(|error| error.to_string())?;
        let fd = self.file.as_raw_fd();
        let fdinfo = fs::read_to_string(format!("/proc/self/fdinfo/{fd}"))
            .map_err(|error| error.to_string())?;
        let mount_id = fdinfo
            .lines()
            .find_map(|line| line.strip_prefix("mnt_id:"))
            .and_then(|value| value.trim().parse::<u64>().ok());
        let anchor_mount = self
            .anchor
            .split(':')
            .nth(1)
            .and_then(|value| value.parse::<u64>().ok());
        if !metadata.is_file()
            || metadata.nlink() != 1
            || source_identity(&metadata).as_deref() != Some(expected)
            || fs::read_link(format!("/proc/self/fd/{fd}")).ok().as_deref() != Some(path)
            || mount_id.is_none()
            || mount_id != anchor_mount
            || crate::trash_lookup::recovery_anchor(path).as_deref() != Some(self.anchor())
        {
            return Err(
                "Quelldatei oder Datenträger wurde verändert. Papierkorb-Aktion abgebrochen."
                    .into(),
            );
        }
        Ok(())
    }

    fn ready(
        &self,
        root: &Path,
        path: &Path,
        expected: &str,
        cancelled: &AtomicBool,
    ) -> Result<(), String> {
        self.verify(root, path, expected)?;
        if cancelled.load(Ordering::Acquire) {
            return Err("Papierkorb-Aktion vor dem Start abgebrochen.".into());
        }
        Ok(())
    }
}

fn checked_trash(
    root: &Path,
    path: &Path,
    expected: &str,
    cancelled: &AtomicBool,
    source: &VerifiedTrashSource,
    operation: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    source.ready(root, path, expected, cancelled)?;
    operation(path)?;
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err("Quellpfad ist noch vorhanden. Bitte Systempapierkorb und Quelle prüfen.".into()),
    }
}

pub(crate) fn trash_one(
    root: &Path,
    path: &Path,
    expected: &str,
    cancelled: &AtomicBool,
    source: &VerifiedTrashSource,
) -> Result<(), String> {
    checked_trash(root, path, expected, cancelled, source, |path| {
        let cancellable = gio::Cancellable::new();
        let monitor = cancellable.clone();
        let (done, receiver) = mpsc::channel::<()>();
        thread::scope(|scope| {
            let watcher = scope.spawn(move || {
                let started = Instant::now();
                loop {
                    match receiver.recv_timeout(Duration::from_millis(100)) {
                        Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    if cancelled.load(Ordering::Acquire)
                        || started.elapsed() >= Duration::from_secs(120)
                    {
                        monitor.cancel();
                        return;
                    }
                }
            });
            // Revalidate after starting the monitor, as close to GIO as possible.
            let result = source.ready(root, path, expected, cancelled).and_then(|()| {
                gio::File::for_path(path).trash(Some(&cancellable)).map_err(|error| {
                    format!(
                        "Systempapierkorb nicht erfolgreich: {error}. Kein endgültiges Löschen. Bitte Quelle und Papierkorb prüfen."
                    )
                })
            });
            let _ = done.send(());
            let _ = watcher.join();
            result
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn native_trash_and_journal_roundtrip() {
        use crate::{trash_journal::TrashJournal, trash_lookup};
        use std::{env, path::PathBuf, process::Command};

        const FIXTURE: &str = "DATEIFINDER_NATIVE_TRASH_FIXTURE";
        const TEST_NAME: &str = "system_trash::tests::native_trash_and_journal_roundtrip";
        let Some(fixture) = env::var_os(FIXTURE) else {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().canonicalize().unwrap();
            let result = Command::new("timeout")
                .args(["--kill-after=5s", "120s"])
                .arg(env::current_exe().unwrap())
                .args(["--exact", TEST_NAME])
                .env(FIXTURE, &root)
                .env("XDG_DATA_HOME", root.join("data"))
                .env("GIO_USE_VFS", "local")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&result.stdout);
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(
                result.status.success() && stdout.contains("1 passed"),
                "{stdout}\n{stderr}"
            );
            return;
        };

        let fixture = PathBuf::from(fixture);
        let data = fixture.join("data");
        let root = fixture.join("source");
        let app_data = fixture.join("app-data");
        assert_eq!(gio::glib::user_data_dir(), data);
        fs::create_dir(&data).unwrap();
        fs::create_dir(&root).unwrap();
        fs::create_dir(&app_data).unwrap();
        let trash = data.join("Trash");
        let file = root.join("datei.txt");
        let cancelled = AtomicBool::new(false);
        fs::write(&file, b"other trash entry").unwrap();
        let identity = source_identity(&fs::metadata(&file).unwrap()).unwrap();
        let held = VerifiedTrashSource::open(&root, &file, &identity).unwrap();
        trash_one(&root, &file, &identity, &cancelled, &held).unwrap();

        fs::write(&file, b"verified contents").unwrap();
        let identity = source_identity(&fs::metadata(&file).unwrap()).unwrap();
        let held = VerifiedTrashSource::open(&root, &file, &identity).unwrap();
        let session = "native-trash-roundtrip";
        let journal = TrashJournal::prepare(&app_data, session, &root, &file, &identity).unwrap();
        assert!(journal.matches_source_anchor(held.anchor()));
        assert!(!journal.matches_source_anchor("invalid-anchor"));
        trash_one(&root, &file, &identity, &cancelled, &held).unwrap();
        let candidate = trash_lookup::locate(&trash, &file, held.file()).unwrap();
        let trashed_file = candidate.path.clone();
        journal.finish(true, Some(candidate)).unwrap();

        fs::write(&file, b"keep existing destination").unwrap();
        assert!(TrashJournal::recover(&app_data, session, &root, &trash, &cancelled).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"keep existing destination");
        fs::remove_file(&file).unwrap();
        TrashJournal::recover(&app_data, session, &root, &trash, &cancelled).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"verified contents");
        assert_eq!(fs::read(&trashed_file).unwrap(), b"verified contents");
        assert_eq!(fs::read_dir(trash.join("files")).unwrap().count(), 2);
    }

    #[test]
    fn native_failure_and_cancel_do_not_delete_source() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let path = root.join("original.txt");
        fs::write(&path, b"original").unwrap();
        let identity = source_identity(&fs::metadata(&path).unwrap()).unwrap();
        let cancelled = AtomicBool::new(false);
        let held = VerifiedTrashSource::open(&root, &path, &identity).unwrap();
        let result = checked_trash(&root, &path, &identity, &cancelled, &held, |_| {
            Err("Systempapierkorb nicht verfügbar".into())
        });
        assert!(result.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
        cancelled.store(true, Ordering::Release);
        let called = Cell::new(false);
        assert!(
            checked_trash(&root, &path, &identity, &cancelled, &held, |_| {
                called.set(true);
                Ok(())
            })
            .is_err()
        );
        assert!(!called.get());
        assert_eq!(fs::read(&path).unwrap(), b"original");
    }

    #[test]
    fn replaced_or_symlink_source_never_reaches_native_operation() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let path = root.join("original.txt");
        fs::write(&path, b"original").unwrap();
        let identity = source_identity(&fs::metadata(&path).unwrap()).unwrap();
        let held = VerifiedTrashSource::open(&root, &path, &identity).unwrap();
        let replacement = root.join("replacement.txt");
        fs::write(&replacement, b"replacement").unwrap();
        fs::rename(&replacement, &path).unwrap();
        let called = Cell::new(false);
        let cancelled = AtomicBool::new(false);
        let result = checked_trash(&root, &path, &identity, &cancelled, &held, |_| {
            called.set(true);
            Ok(())
        });
        assert!(result.is_err());
        assert!(!called.get());
        let link = root.join("link.txt");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(
            checked_trash(&root, &link, &identity, &cancelled, &held, |_| {
                called.set(true);
                Ok(())
            })
            .is_err()
        );
        assert!(!called.get());
        assert_eq!(fs::read(&path).unwrap(), b"replacement");
    }

    #[test]
    fn hardlinked_source_cannot_be_authorized() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let path = root.join("original.txt");
        let alias = root.join("alias.txt");
        fs::write(&path, b"original").unwrap();
        fs::hard_link(&path, &alias).unwrap();
        let identity = source_identity(&fs::metadata(&path).unwrap()).unwrap();
        assert!(VerifiedTrashSource::open(&root, &path, &identity).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(fs::read(&alias).unwrap(), b"original");
    }

    #[test]
    fn invalid_mount_anchor_or_replaced_parent_never_reaches_operation() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let parent = root.join("source");
        fs::create_dir(&parent).unwrap();
        let path = parent.join("original.txt");
        fs::write(&path, b"original").unwrap();
        let identity = source_identity(&fs::metadata(&path).unwrap()).unwrap();
        let mut held = VerifiedTrashSource::open(&root, &path, &identity).unwrap();
        let saved = std::mem::take(&mut held.anchor);
        let called = Cell::new(false);
        let cancelled = AtomicBool::new(false);
        assert!(
            checked_trash(&root, &path, &identity, &cancelled, &held, |_| {
                called.set(true);
                Ok(())
            })
            .is_err()
        );
        assert!(!called.get());
        held.anchor = saved;
        fs::rename(&parent, root.join("old")).unwrap();
        fs::create_dir(&parent).unwrap();
        fs::write(&path, b"replacement").unwrap();
        assert!(
            checked_trash(&root, &path, &identity, &cancelled, &held, |_| {
                called.set(true);
                Ok(())
            })
            .is_err()
        );
        assert!(!called.get());
        assert_eq!(fs::read(&path).unwrap(), b"replacement");
        assert_eq!(
            fs::read(root.join("old/original.txt")).unwrap(),
            b"original"
        );
    }
}
