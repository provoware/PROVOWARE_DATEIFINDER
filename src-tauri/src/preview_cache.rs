//! Private per-session preview cache. The temporary file is unlinked automatically.
use std::{
    fs::{self, File, Metadata},
    mem::MaybeUninit,
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, MetadataExt},
    },
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

pub(crate) const MAX_ENTRY: usize = 4 * 1024 * 1024;
const MAX_DISK_BYTES: usize = 1_000_000_000;
const SLOT_COUNT: usize = MAX_DISK_BYTES / MAX_ENTRY;
const FREE_RESERVE: u128 = 256 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CacheKey {
    path: PathBuf,
    dev: u64,
    ino: u64,
    size: u64,
    mtime: (i64, i64),
    ctime: (i64, i64),
}

impl CacheKey {
    pub(crate) fn new(path: &Path, metadata: &Metadata) -> Self {
        Self {
            path: path.to_path_buf(),
            dev: metadata.dev(),
            ino: metadata.ino(),
            size: metadata.len(),
            mtime: (metadata.mtime(), metadata.mtime_nsec()),
            ctime: (metadata.ctime(), metadata.ctime_nsec()),
        }
    }
}

struct Entry {
    key: CacheKey,
    len: usize,
    touched: u64,
}

pub(crate) struct PreviewCache {
    file: File,
    slots: Vec<Option<Entry>>,
    clock: u64,
}

impl PreviewCache {
    fn new(file: File, slots: usize) -> Self {
        Self {
            file,
            slots: std::iter::repeat_with(|| None)
                .take(slots.min(SLOT_COUNT))
                .collect(),
            clock: 0,
        }
    }

    fn open(directory: &Path) -> std::io::Result<Self> {
        fs::create_dir_all(directory)?;
        // A private anonymous file has no path another process can replace.
        // On normal exit or process crash the kernel releases its storage.
        let file = tempfile::tempfile_in(directory)?;
        Ok(Self::new(file, SLOT_COUNT))
    }

    fn tick(&mut self) -> u64 {
        self.clock = self.clock.saturating_add(1);
        self.clock
    }

    fn offset(slot: usize) -> u64 {
        (slot * MAX_ENTRY) as u64
    }

    pub(crate) fn get(&mut self, key: &CacheKey) -> Option<Vec<u8>> {
        let index = self
            .slots
            .iter()
            .position(|entry| entry.as_ref().is_some_and(|entry| &entry.key == key))?;
        let length = self.slots[index].as_ref()?.len;
        if length == 0 || length > MAX_ENTRY {
            self.slots[index] = None;
            return None;
        }
        let mut bytes = vec![0; length];
        if self
            .file
            .read_exact_at(&mut bytes, Self::offset(index))
            .is_err()
        {
            self.slots[index] = None;
            return None;
        }
        let now = self.tick();
        if let Some(entry) = &mut self.slots[index] {
            entry.touched = now;
        }
        Some(bytes)
    }

    fn enough_free_space(&self) -> bool {
        let mut stats = MaybeUninit::<libc::statvfs>::uninit();
        // SAFETY: fstatvfs receives a live descriptor and writable storage;
        // the struct is read only after the call reports success.
        if unsafe { libc::fstatvfs(self.file.as_raw_fd(), stats.as_mut_ptr()) } != 0 {
            return false;
        }
        let stats = unsafe { stats.assume_init() };
        u128::from(stats.f_bavail) * u128::from(stats.f_frsize) >= FREE_RESERVE + MAX_ENTRY as u128
    }

    pub(crate) fn put(&mut self, key: CacheKey, bytes: &[u8]) {
        if bytes.is_empty() || bytes.len() > MAX_ENTRY || !self.enough_free_space() {
            return;
        }
        let index = self
            .slots
            .iter()
            .position(|entry| entry.as_ref().is_some_and(|entry| entry.key == key))
            .or_else(|| self.slots.iter().position(Option::is_none))
            .or_else(|| {
                self.slots
                    .iter()
                    .enumerate()
                    .filter_map(|(index, entry)| Some((index, entry.as_ref()?.touched)))
                    .min_by_key(|(_, touched)| *touched)
                    .map(|(index, _)| index)
            });
        let Some(index) = index else {
            return;
        };
        // Invalidate before writing; partial writes can never become cache hits.
        self.slots[index] = None;
        if self
            .file
            .write_all_at(bytes, Self::offset(index))
            .is_err()
        {
            return;
        }
        let touched = self.tick();
        self.slots[index] = Some(Entry {
            key,
            len: bytes.len(),
            touched,
        });
    }
}

static CACHE: OnceLock<Option<Mutex<PreviewCache>>> = OnceLock::new();

pub(crate) fn session_cache(directory: &Path) -> Option<&'static Mutex<PreviewCache>> {
    CACHE
        .get_or_init(|| PreviewCache::open(directory).ok().map(Mutex::new))
        .as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> CacheKey {
        CacheKey {
            path: PathBuf::from(name),
            dev: 1,
            ino: 1,
            size: 3,
            mtime: (1, 0),
            ctime: (1, 0),
        }
    }

    #[test]
    fn least_recently_used_slot_is_replaced_and_file_stays_bounded() {
        let mut cache = PreviewCache::new(tempfile::tempfile().unwrap(), 2);
        // The real reserve may be unavailable on a full test filesystem.
        // The cache must then fail open, not silently report this test as PASS.
        assert!(cache.enough_free_space(), "cache test needs 260 MiB free");
        cache.put(key("a"), b"aaa");
        cache.put(key("b"), b"bbb");
        assert_eq!(cache.get(&key("a")).as_deref(), Some(&b"aaa"[..]));
        cache.put(key("c"), b"ccc");
        assert!(cache.get(&key("b")).is_none());
        assert_eq!(cache.get(&key("a")).as_deref(), Some(&b"aaa"[..]));
        assert_eq!(cache.get(&key("c")).as_deref(), Some(&b"ccc"[..]));
        assert!(cache.file.metadata().unwrap().len() <= (2 * MAX_ENTRY) as u64);
        assert!(SLOT_COUNT * MAX_ENTRY <= MAX_DISK_BYTES);
    }

    #[test]
    fn changed_identity_is_a_miss_and_corrupt_entry_is_not_served() {
        let mut cache = PreviewCache::new(tempfile::tempfile().unwrap(), 1);
        assert!(cache.enough_free_space(), "cache test needs 260 MiB free");
        let original = key("a");
        cache.put(original.clone(), b"aaa");
        let mut changed = original.clone();
        changed.ctime.1 += 1;
        assert!(cache.get(&changed).is_none());
        cache.file.set_len(0).unwrap();
        assert!(cache.get(&original).is_none());
        assert!(cache.slots[0].is_none());
        cache.put(original, &vec![0; MAX_ENTRY + 1]);
        assert!(cache.slots[0].is_none());
    }
}
