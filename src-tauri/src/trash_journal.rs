//! Durable, private recovery intent records. Never authorize a restore by filename.
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    version: u8,
    session_id: String,
    original_path_hex: String,
    root_path_hex: String,
    source_identity: String,
    created_unix_seconds: u64,
    status: String,
    candidate_path_hex: Option<String>,
    candidate_identity: Option<String>,
    #[serde(default)]
    recovery_anchor: Option<String>,
}

pub(crate) struct TrashJournal {
    directory: PathBuf,
    record_path: PathBuf,
    record: Record,
}

fn path_hex(path: &Path) -> String {
    use std::fmt::Write as _;
    let mut encoded = String::new();
    for byte in path.as_os_str().as_bytes() {
        let _ = write!(encoded, "{byte:02x}");
    }
    encoded
}

fn private_directory(directory: &Path) -> io::Result<()> {
    match fs::DirBuilder::new().mode(0o700).create(directory) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let metadata = fs::symlink_metadata(directory)?;
    // SAFETY: geteuid has no arguments or memory access requirements.
    let uid = unsafe { libc::geteuid() };
    if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Unsicheres Wiederherstellungsverzeichnis",
        ));
    }
    Ok(())
}

fn decode_hex(value: &str) -> Option<PathBuf> {
    if value.len() > 32768 || !value.len().is_multiple_of(2) || !value.is_ascii() {
        return None;
    }
    let bytes = (0..value.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&value[index..index + 2], 16).ok())
        .collect::<Option<Vec<_>>>()?;
    if bytes.contains(&0) {
        return None;
    }
    let path = PathBuf::from(std::ffi::OsString::from_vec(bytes));
    path.is_absolute().then_some(path)
}

impl TrashJournal {
    pub(crate) fn recover(
        app_data: &Path,
        session_id: &str,
        root: &Path,
        trash: &Path,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        if !crate::file_actions::valid_session_id(session_id) {
            return Err("Ungültige Wiederherstellungskennung.".into());
        }
        let directory = app_data.join("trash-recovery-v1");
        private_directory(&directory).map_err(|error| error.to_string())?;
        let record_path = directory.join(format!("{session_id}.json"));
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&record_path)
            .map_err(|error| error.to_string())?;
        let metadata = file.metadata().map_err(|error| error.to_string())?;
        // SAFETY: geteuid has no arguments or memory access requirements.
        let uid = unsafe { libc::geteuid() };
        if !metadata.is_file()
            || metadata.uid() != uid
            || metadata.nlink() != 1
            || metadata.mode() & 0o077 != 0
            || metadata.len() > 65536
        {
            return Err("Wiederherstellungsjournal ist nicht vertrauenswürdig.".into());
        }
        let mut bytes = Vec::new();
        file.take(65537)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() > 65536 {
            return Err("Wiederherstellungsjournal ist zu groß.".into());
        }
        let record: Record = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
        if record.version != 1
            || record.session_id != session_id
            || record.status != "trashed_candidate"
            || decode_hex(&record.root_path_hex).as_deref() != Some(root)
        {
            return Err("Keine eindeutig zugeordnete Datei im freigegebenen Suchort. Bitte Systempapierkorb verwenden.".into());
        }
        let original = decode_hex(&record.original_path_hex).ok_or("Originalpfad ungültig.")?;
        let anchor = record
            .recovery_anchor
            .as_deref()
            .ok_or("Datenträgeridentität fehlt. Bitte Systempapierkorb verwenden.")?;
        if crate::trash_lookup::recovery_anchor(&original).as_deref() != Some(anchor) {
            return Err("Datenträger oder Originalordner wurde verändert.".into());
        }
        let candidate = crate::trash_lookup::Candidate {
            path: record
                .candidate_path_hex
                .as_deref()
                .and_then(decode_hex)
                .ok_or("Papierkorbpfad fehlt.")?,
            identity: record
                .candidate_identity
                .clone()
                .ok_or("Papierkorbidentität fehlt.")?,
        };
        crate::trash_lookup::recover_copy(trash, root, &original, &candidate, cancelled)?;
        let mut journal = Self {
            directory,
            record_path,
            record,
        };
        journal.record.status = "recovered_copy".into();
        journal.persist_status().map_err(|error| {
            format!("Datei wiederhergestellt, Journalstatus nicht gesichert: {error}. Bitte Originalpfad prüfen.")
        })
    }

    pub(crate) fn prepare(
        app_data: &Path,
        session_id: &str,
        root: &Path,
        path: &Path,
        identity: &str,
    ) -> Result<Self, String> {
        if !crate::file_actions::valid_session_id(session_id)
            || !root.is_absolute()
            || !path.starts_with(root)
            || identity.is_empty()
            || identity.len() > 256
        {
            return Err("Ungültige Wiederherstellungsdaten.".into());
        }
        let directory = app_data.join("trash-recovery-v1");
        fs::create_dir_all(app_data).map_err(|error| error.to_string())?;
        private_directory(&directory).map_err(|error| error.to_string())?;
        let record_path = directory.join(format!("{session_id}.json"));
        let record = Record {
            version: 1,
            session_id: session_id.into(),
            original_path_hex: path_hex(path),
            root_path_hex: path_hex(root),
            source_identity: identity.into(),
            created_unix_seconds: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            status: "pending".into(),
            candidate_path_hex: None,
            candidate_identity: None,
            recovery_anchor: crate::trash_lookup::recovery_anchor(path),
        };
        let journal = Self {
            directory,
            record_path,
            record,
        };
        journal.write_intent().map_err(|error| {
            format!("Papierkorb-Journal nicht verfügbar; Datei bleibt unverändert: {error}")
        })?;
        Ok(journal)
    }

    fn write_intent(&self) -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&self.record_path)?;
        serde_json::to_writer(&mut file, &self.record)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        File::open(&self.directory)?.sync_all()?;
        // Persist the journal directory entry as well as the intent itself.
        // Otherwise a newly created journal directory can disappear after a crash.
        let parent = self.directory.parent().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "Journal-Elternordner fehlt")
        })?;
        File::open(parent)?.sync_all()
    }

    pub(crate) fn matches_source_anchor(&self, anchor: &str) -> bool {
        self.record.recovery_anchor.as_deref() == Some(anchor) && self.recovery_anchor_matches()
    }

    pub(crate) fn recovery_anchor_matches(&self) -> bool {
        let Some(original) = decode_hex(&self.record.original_path_hex) else {
            return false;
        };
        self.record.recovery_anchor.is_some()
            && crate::trash_lookup::recovery_anchor(&original) == self.record.recovery_anchor
    }

    pub(crate) fn finish(
        mut self,
        succeeded: bool,
        candidate: Option<crate::trash_lookup::Candidate>,
    ) -> Result<(), String> {
        self.record.status = if succeeded {
            if let Some(candidate) = candidate.filter(|_| self.recovery_anchor_matches()) {
                self.record.candidate_path_hex = Some(path_hex(&candidate.path));
                self.record.candidate_identity = Some(candidate.identity);
                "trashed_candidate"
            } else {
                "trashed_unresolved"
            }
        } else {
            "needs_review"
        }
        .into();
        self.persist_status()
    }

    fn persist_status(&self) -> Result<(), String> {
        // Keep the durable intent intact until the replacement is fully written.
        let result = (|| -> io::Result<()> {
            let mut temporary = tempfile::NamedTempFile::new_in(&self.directory)?;
            serde_json::to_writer(&mut temporary, &self.record)?;
            temporary.write_all(b"\n")?;
            temporary.as_file().sync_all()?;
            temporary
                .persist(&self.record_path)
                .map_err(|error| error.error)?;
            File::open(&self.directory)?.sync_all()
        })();
        result.map_err(|error| format!("Papierkorb-Journal nicht abschließbar: {error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intent_is_private_durable_and_duplicate_id_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let path = root.join(std::ffi::OsString::from_vec(vec![b'a', 0xff]));
        let journal = TrashJournal::prepare(root, "action-1", root, &path, "identity").unwrap();
        let record_path = journal.record_path.clone();
        let before: serde_json::Value =
            serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
        assert_eq!(before["status"], "pending");
        assert!(before["originalPathHex"]
            .as_str()
            .unwrap()
            .ends_with("61ff"));
        assert_eq!(fs::metadata(&record_path).unwrap().mode() & 0o077, 0);
        assert!(TrashJournal::prepare(root, "action-1", root, &path, "identity").is_err());
        journal.finish(true, None).unwrap();
        let after: serde_json::Value =
            serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
        assert_eq!(after["status"], "trashed_unresolved");
        assert_eq!(after["sourceIdentity"], "identity");
    }

    #[test]
    fn pending_intent_after_interruption_never_authorizes_restore() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let path = root.join("source");
        fs::write(&path, b"original").unwrap();
        let journal = TrashJournal::prepare(root, "action-crash", root, &path, "id").unwrap();
        let record_path = journal.record_path.clone();
        drop(journal);
        let before = fs::read(&record_path).unwrap();
        let cancelled = std::sync::atomic::AtomicBool::new(false);
        assert!(
            TrashJournal::recover(root, "action-crash", root, &root.join("Trash"), &cancelled,)
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(fs::read(&record_path).unwrap(), before);
        assert!(TrashJournal::prepare(root, "action-crash", root, &path, "id").is_err());
    }

    #[test]
    fn changed_parent_never_authorizes_journal_candidate() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let parent = root.join("source");
        fs::create_dir(&parent).unwrap();
        let original = parent.join("file");
        let journal = TrashJournal::prepare(&root, "action-swap", &root, &original, "id").unwrap();
        assert!(journal.recovery_anchor_matches());
        let record_path = journal.record_path.clone();
        fs::rename(&parent, root.join("old")).unwrap();
        fs::create_dir(&parent).unwrap();
        assert!(!journal.recovery_anchor_matches());
        let candidate = crate::trash_lookup::Candidate {
            path: root.join("Trash/files/file"),
            identity: "id".into(),
        };
        journal.finish(true, Some(candidate)).unwrap();
        let record: Record = serde_json::from_slice(&fs::read(record_path).unwrap()).unwrap();
        assert_eq!(record.status, "trashed_unresolved");
        assert!(record.candidate_path_hex.is_none());
        assert!(!original.exists());
    }

    #[test]
    fn hardlinked_journal_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let path = root.join("source");
        let journal = TrashJournal::prepare(root, "action-linked", root, &path, "id").unwrap();
        fs::hard_link(&journal.record_path, root.join("alias")).unwrap();
        let cancelled = std::sync::atomic::AtomicBool::new(false);
        let error =
            TrashJournal::recover(root, "action-linked", root, &root.join("Trash"), &cancelled)
                .unwrap_err();
        assert!(error.contains("nicht vertrauenswürdig"));
    }

    #[test]
    fn failed_operation_requires_review_and_symlink_directory_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let path = root.join("source");
        let journal = TrashJournal::prepare(root, "action-2", root, &path, "id").unwrap();
        let record_path = journal.record_path.clone();
        journal.finish(false, None).unwrap();
        let after: serde_json::Value =
            serde_json::from_slice(&fs::read(record_path).unwrap()).unwrap();
        assert_eq!(after["status"], "needs_review");
        let other = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(root, other.path().join("trash-recovery-v1")).unwrap();
        assert!(TrashJournal::prepare(other.path(), "action-3", root, &path, "id").is_err());
    }
}
