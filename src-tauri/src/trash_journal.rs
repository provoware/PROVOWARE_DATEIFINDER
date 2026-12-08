//! Durable, private recovery intent records. Never authorize a restore by filename.
use serde::Serialize;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    version: u8,
    session_id: String,
    original_path_hex: String,
    root_path_hex: String,
    source_identity: String,
    created_unix_seconds: u64,
    status: &'static str,
    candidate_path_hex: Option<String>,
    candidate_identity: Option<String>,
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

impl TrashJournal {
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
            status: "pending",
            candidate_path_hex: None,
            candidate_identity: None,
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
        File::open(&self.directory)?.sync_all()
    }

    pub(crate) fn finish(
        mut self,
        succeeded: bool,
        candidate: Option<crate::trash_lookup::Candidate>,
    ) -> Result<(), String> {
        self.record.status = if succeeded {
            if let Some(candidate) = candidate {
                self.record.candidate_path_hex = Some(path_hex(&candidate.path));
                self.record.candidate_identity = Some(candidate.identity);
                "trashed_candidate"
            } else {
                "trashed_unresolved"
            }
        } else {
            "needs_review"
        };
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
    use std::os::unix::ffi::OsStringExt;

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
