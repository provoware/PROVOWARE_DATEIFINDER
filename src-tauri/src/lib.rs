use serde::{Deserialize, Serialize};
mod file_actions;
#[cfg(any(target_os = "linux", test))]
mod image_preview;
#[cfg(target_os = "linux")]
mod media_preview;
#[cfg(target_os = "linux")]
mod preview_cache;
mod quick_notes;
#[cfg(target_os = "linux")]
mod resources;
mod results_broker;
#[cfg(target_os = "linux")]
mod system_trash;
#[cfg(target_os = "linux")]
mod trash_journal;
#[cfg(target_os = "linux")]
mod trash_lookup;
use file_actions::{
    perform_file_action, valid_name, valid_session_id, ActionKind, ActionOptions, MAX_ACTION_FILES,
};
use quick_notes::{append_quick_note, QuickNoteLock};
use std::{
    collections::{hash_map::DefaultHasher, HashMap, HashSet, VecDeque},
    ffi::OsString,
    fs,
    hash::{Hash, Hasher},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::{open_path as open_system_path, OpenerExt};

const MAX_EXPORT_LINES: usize = 250_000;
const MAX_EXPORT_LINE_BYTES: usize = 32_768;
const MAX_EXPORT_TOTAL_BYTES: usize = 64 * 1024 * 1024;
const MAX_QUERY_BYTES: usize = 4_096;
// Begrenzung für untrusted IPC-Dateischlüssel vor der Hex-Dekodierung.
// 32.768 UTF-16-Einheiten decken auch lange Windows-Pfade ab.
const MAX_PATH_KEY_UNITS: usize = 32_768;
const MAX_QUERY_TOKENS: usize = 64;
const MAX_ACTIVE_SEARCHES: usize = 4;
const PROGRESS_INTERVAL: usize = 250;
const MAX_TEXT_BYTES: u64 = 256 * 1024;

#[derive(Clone, Default)]
pub struct SearchRegistry(pub Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>);

#[derive(Clone, Default)]
pub struct AllowedRoots(pub Arc<Mutex<HashSet<PathBuf>>>);

#[derive(Clone, Default)]
pub struct FileActionRegistry(pub Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileActionRequest {
    session_id: String,
    root_path_key: String,
    path_keys: Vec<String>,
    expected_identities: Vec<Option<String>>,
    action: String,
    new_folder_name: Option<String>,
    archive_name: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FileActionResult {
    completed: usize,
    destination: String,
    recovery_available: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FileActionProgress {
    session_id: String,
    completed: usize,
    total: usize,
    bytes_completed: u64,
    bytes_total: u64,
    bytes_per_second: u64,
    phase: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest {
    pub session_id: String,
    pub root_path_key: String,
    pub query: String,
    #[serde(default)]
    pub builtin_preset: Option<BuiltinPreset>,
    #[serde(default)]
    pub match_mode: MatchMode,
    #[serde(default)]
    pub file_types: Vec<String>,
    #[serde(default)]
    pub search_contents: bool,
    pub batch_size: usize,
    pub max_results: usize,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MatchMode {
    #[default]
    All,
    Any,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub id: String,
    pub display_name: String,
    pub path: String,
    pub path_key: String,
    pub file_identity: Option<String>,
    pub extension: String,
    pub size_bytes: u64,
    pub modified_at: Option<u128>,
    pub created_at: Option<u128>,
    pub owner_uid: Option<u32>,
    pub folder_path: String,
    pub folder_key: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedRoot {
    pub path: String,
    pub path_key: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchBatchPayload {
    pub session_id: String,
    pub items: Vec<FileEntry>,
    pub scanned_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchProgressPayload {
    pub session_id: String,
    pub scanned_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchFinishedPayload {
    pub session_id: String,
    pub scanned_count: usize,
    pub result_count: usize,
    pub skipped_count: usize,
    pub duration_ms: u128,
    pub limit_reached: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchCancelledPayload {
    pub session_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformCapabilities {
    pub platform: String,
    pub can_pick_folder: bool,
    pub can_open_file: bool,
    pub can_reveal_file: bool,
    pub can_search_recursively: bool,
    pub supports_picked_files: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum BuiltinPreset {
    CameraPhotos,
    AllImages,
    Pdf,
    Audio,
    Documents,
    LargeFiles,
    RecentlyModified,
    LongUnchanged,
}

fn matches_builtin(preset: BuiltinPreset, root: &Path, path: &Path, extension: &str) -> bool {
    match preset {
        BuiltinPreset::AllImages => classify(extension) == "image",
        BuiltinPreset::Pdf => extension.eq_ignore_ascii_case("pdf"),
        BuiltinPreset::Audio => classify(extension) == "audio",
        BuiltinPreset::Documents => classify(extension) == "document",
        BuiltinPreset::LargeFiles
        | BuiltinPreset::RecentlyModified
        | BuiltinPreset::LongUnchanged => true,
        BuiltinPreset::CameraPhotos => {
            if classify(extension) != "image" || extension.eq_ignore_ascii_case("svg") {
                return false;
            }
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            let camera_name = ["img", "dsc", "dscn", "pxl", "dji", "dcim", "photo", "foto"]
                .iter()
                .any(|prefix| {
                    name.strip_prefix(prefix).is_some_and(|suffix| {
                        suffix.starts_with(['_', '-'])
                            || suffix.starts_with(|character: char| character.is_ascii_digit())
                    })
                });
            let photo_folder = |name: &std::ffi::OsStr| {
                matches!(
                    name.to_string_lossy().to_lowercase().as_str(),
                    "dcim" | "pictures" | "photos" | "bilder" | "fotos" | "camera" | "kamera"
                )
            };
            let in_photo_folder = root.file_name().is_some_and(photo_folder)
                || path
                    .parent()
                    .and_then(|parent| parent.strip_prefix(root).ok())
                    .is_some_and(|relative| {
                        relative
                            .components()
                            .any(|part| photo_folder(part.as_os_str()))
                    });
            camera_name || in_photo_folder
        }
    }
}

const LARGE_FILE_BYTES: u64 = 100_000_000;
const RECENT_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const OLD_AGE: Duration = Duration::from_secs(365 * 24 * 60 * 60);

fn matches_builtin_metadata(
    preset: BuiltinPreset,
    size: u64,
    modified: Option<SystemTime>,
    reference: SystemTime,
) -> bool {
    match preset {
        BuiltinPreset::LargeFiles => size >= LARGE_FILE_BYTES,
        BuiltinPreset::RecentlyModified => modified
            .and_then(|time| reference.duration_since(time).ok())
            .is_some_and(|age| age <= RECENT_AGE),
        BuiltinPreset::LongUnchanged => modified
            .and_then(|time| reference.duration_since(time).ok())
            .is_some_and(|age| age >= OLD_AGE),
        _ => true,
    }
}

fn normalize_query(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(|token| token.to_lowercase())
        .filter(|token| !token.is_empty())
        .collect()
}

fn validate_query(query: &str) -> Result<Vec<String>, String> {
    if query.len() > MAX_QUERY_BYTES {
        return Err("Der Suchbegriff ist zu lang.".into());
    }
    let tokens = normalize_query(query);
    if tokens.is_empty() {
        return Err("Der Suchbegriff darf nicht leer sein.".into());
    }
    if tokens.len() > MAX_QUERY_TOKENS {
        return Err("Der Suchbegriff enthält zu viele Wörter.".into());
    }
    Ok(tokens)
}

fn matches_name(name: &str, tokens: &[String], mode: MatchMode) -> bool {
    if tokens.is_empty() {
        return true;
    }
    let normalized = name.to_lowercase();
    match mode {
        MatchMode::All => tokens.iter().all(|token| normalized.contains(token)),
        MatchMode::Any => tokens.iter().any(|token| normalized.contains(token)),
    }
}

fn validate_file_types(types: &[String]) -> Result<HashSet<String>, String> {
    if types.len() > 4 {
        return Err("Zu viele Dateitypfilter ausgewählt.".into());
    }
    let mut allowed = HashSet::new();
    for kind in types {
        if !matches!(kind.as_str(), "image" | "audio" | "document" | "text") {
            return Err("Ungültiger Dateitypfilter.".into());
        }
        allowed.insert(kind.clone());
    }
    Ok(allowed)
}

fn classify(extension: &str) -> &'static str {
    match extension.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "svg" | "heic"
        | "heif" | "avif" | "dng" | "cr2" | "cr3" | "nef" | "nrw" | "arw" | "raf" | "orf"
        | "rw2" | "pef" | "srw" => "image",
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" => "audio",
        "pdf" | "doc" | "docx" | "odt" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" => "document",
        _ => "text",
    }
}

fn is_readable_text(path: &Path) -> bool {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("");
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "txt"
            | "md"
            | "csv"
            | "json"
            | "log"
            | "ini"
            | "toml"
            | "yaml"
            | "yml"
            | "xml"
            | "html"
            | "htm"
            | "css"
            | "js"
            | "ts"
            | "py"
            | "rs"
            | "sh"
            | "conf"
    )
}

fn bounded_utf8_text(path: &Path) -> Result<String, String> {
    if !is_readable_text(path) {
        return Err("Für diesen Dateityp ist keine sichere Textvorschau verfügbar.".into());
    }
    let metadata = fs::metadata(path).map_err(|error| format!("Datei nicht lesbar: {error}"))?;
    if !metadata.is_file() || metadata.len() > MAX_TEXT_BYTES {
        return Err(
            "Diese Textdatei ist für eine schnelle Vorschau zu groß (maximal 256 KB).".into(),
        );
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    fs::File::open(path)
        .map_err(|error| format!("Datei nicht lesbar: {error}"))?
        .take(MAX_TEXT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Text konnte nicht gelesen werden: {error}"))?;
    if bytes.len() as u64 > MAX_TEXT_BYTES || bytes.contains(&0) {
        return Err("Diese Datei ist zu groß oder enthält Binärdaten.".into());
    }
    String::from_utf8(bytes).map_err(|_| "Die Datei enthält keinen gültigen UTF-8-Text.".into())
}

fn stable_id(path: &Path) -> String {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn encode_units<I>(units: I, width: usize) -> String
where
    I: IntoIterator<Item = u32>,
{
    units
        .into_iter()
        .map(|unit| format!("{unit:0width$x}"))
        .collect()
}

fn decode_units(value: &str, width: usize) -> Result<Vec<u32>, String> {
    if width == 0 || !value.len().is_multiple_of(width) || value.len() / width > MAX_PATH_KEY_UNITS
    {
        return Err("Ungültiger Dateischlüssel.".into());
    }
    value
        .as_bytes()
        .chunks(width)
        .map(|chunk| {
            let text = std::str::from_utf8(chunk).map_err(|_| "Ungültiger Dateischlüssel.")?;
            u32::from_str_radix(text, 16).map_err(|_| "Ungültiger Dateischlüssel.".into())
        })
        .collect()
}

#[cfg(unix)]
fn encode_path(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    format!(
        "unix:{}",
        encode_units(path.as_os_str().as_bytes().iter().map(|v| *v as u32), 2)
    )
}

#[cfg(unix)]
fn decode_path(value: &str) -> Result<PathBuf, String> {
    use std::os::unix::ffi::OsStringExt;
    let encoded = value
        .strip_prefix("unix:")
        .ok_or_else(|| "Ungültiger Dateischlüssel.".to_string())?;
    let bytes = decode_units(encoded, 2)?
        .into_iter()
        .map(|unit| u8::try_from(unit).map_err(|_| "Ungültiger Dateischlüssel.".to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PathBuf::from(OsString::from_vec(bytes)))
}

#[cfg(windows)]
fn encode_path(path: &Path) -> String {
    use std::os::windows::ffi::OsStrExt;
    format!(
        "windows:{}",
        encode_units(path.as_os_str().encode_wide().map(u32::from), 4)
    )
}

#[cfg(windows)]
fn decode_path(value: &str) -> Result<PathBuf, String> {
    use std::os::windows::ffi::OsStringExt;
    let encoded = value
        .strip_prefix("windows:")
        .ok_or_else(|| "Ungültiger Dateischlüssel.".to_string())?;
    let units = decode_units(encoded, 4)?
        .into_iter()
        .map(|unit| u16::try_from(unit).map_err(|_| "Ungültiger Dateischlüssel.".to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PathBuf::from(OsString::from_wide(&units)))
}

#[cfg(unix)]
fn owner_uid(metadata: &fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    Some(metadata.uid())
}

#[cfg(not(unix))]
fn owner_uid(_metadata: &fs::Metadata) -> Option<u32> {
    None
}

fn file_entry(path: &Path, metadata: &fs::Metadata) -> FileEntry {
    let display_name = path
        .file_name()
        .map(|v| v.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = path
        .extension()
        .map(|v| v.to_string_lossy().into_owned())
        .unwrap_or_default();
    let modified_at = metadata
        .modified()
        .ok()
        .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis());

    let created_at = metadata
        .created()
        .ok()
        .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis());
    let folder = path.parent().unwrap_or(path);

    FileEntry {
        id: stable_id(path),
        display_name,
        path: path.to_string_lossy().into_owned(),
        path_key: encode_path(path),
        file_identity: file_actions::source_identity(metadata),
        extension: extension.clone(),
        size_bytes: metadata.len(),
        modified_at,
        created_at,
        owner_uid: owner_uid(metadata),
        folder_path: folder.to_string_lossy().into_owned(),
        folder_key: encode_path(folder),
        kind: classify(&extension).to_string(),
    }
}

fn canonical_child(root: &Path, child: &Path) -> Result<PathBuf, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("Suchort ist nicht verfügbar: {error}"))?;
    let child = child
        .canonicalize()
        .map_err(file_actions::source_access_error)?;
    if !child.starts_with(&root) {
        return Err("Die Datei liegt außerhalb des freigegebenen Suchorts.".into());
    }
    Ok(child)
}

fn canonical_scan_directory(root: &Path, directory: &Path) -> Result<PathBuf, String> {
    let directory = directory
        .canonicalize()
        .map_err(|error| format!("Suchordner ist nicht verfügbar: {error}"))?;
    if !directory.starts_with(root) || !directory.is_dir() {
        return Err("Der Suchordner liegt außerhalb des freigegebenen Suchorts.".into());
    }
    Ok(directory)
}

fn should_emit_progress(scanned_count: usize, last_progress: usize) -> bool {
    scanned_count.saturating_sub(last_progress) >= PROGRESS_INTERVAL
}

fn register_search_session(
    sessions: &mut HashMap<String, Arc<AtomicBool>>,
    id: String,
    cancelled: Arc<AtomicBool>,
) -> Result<(), String> {
    if sessions.contains_key(&id) {
        return Err("Diese Suchsitzung existiert bereits.".into());
    }
    if sessions.len() >= MAX_ACTIVE_SEARCHES {
        return Err("Zu viele Suchläufe sind gleichzeitig aktiv.".into());
    }
    sessions.insert(id, cancelled);
    Ok(())
}

fn validate_export_lines(lines: &[String]) -> Result<usize, String> {
    if lines.len() > MAX_EXPORT_LINES {
        return Err("Zu viele Zeilen für einen einzelnen Export.".into());
    }

    let mut total_bytes = 0usize;
    for line in lines {
        let line_bytes = line.len();
        if line_bytes > MAX_EXPORT_LINE_BYTES {
            return Err("Eine Exportzeile ist ungewöhnlich groß.".into());
        }
        total_bytes = total_bytes
            .checked_add(line_bytes.saturating_add(1))
            .ok_or_else(|| "Die Exportgröße ist zu groß.".to_string())?;
        if total_bytes > MAX_EXPORT_TOTAL_BYTES {
            return Err("Die Trefferliste ist für einen einzelnen Export zu groß.".into());
        }
    }

    Ok(total_bytes)
}

enum ScanEvent {
    Batch {
        items: Vec<FileEntry>,
        scanned_count: usize,
    },
    Progress {
        scanned_count: usize,
    },
}

struct ScanOutcome {
    scanned_count: usize,
    result_count: usize,
    skipped_count: usize,
    cancelled: bool,
    limit_reached: bool,
}

struct ScanFilters<'a> {
    tokens: &'a [String],
    match_mode: MatchMode,
    file_types: &'a HashSet<String>,
    search_contents: bool,
    builtin_preset: Option<BuiltinPreset>,
}

fn scan_directory<F>(
    root: PathBuf,
    filters: ScanFilters<'_>,
    batch_size: usize,
    max_results: usize,
    cancelled: &AtomicBool,
    mut on_event: F,
) -> ScanOutcome
where
    F: FnMut(ScanEvent),
{
    let canonical_root = match root.canonicalize() {
        Ok(root) if root.is_dir() => root,
        _ => {
            return ScanOutcome {
                scanned_count: 0,
                result_count: 0,
                skipped_count: 1,
                cancelled: cancelled.load(Ordering::Relaxed),
                limit_reached: false,
            };
        }
    };
    let reference_time = SystemTime::now();
    let mut queue = VecDeque::from([canonical_root.clone()]);
    let mut batch = Vec::with_capacity(batch_size);
    let mut scanned_count = 0usize;
    let mut result_count = 0usize;
    let mut skipped_count = 0usize;
    let mut last_progress = 0usize;
    let mut limit_reached = false;

    while let Some(directory) = queue.pop_front() {
        if cancelled.load(Ordering::Relaxed) {
            break;
        }

        let directory = match canonical_scan_directory(&canonical_root, &directory) {
            Ok(directory) => directory,
            Err(_) => {
                skipped_count += 1;
                continue;
            }
        };

        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => {
                skipped_count += 1;
                continue;
            }
        };

        for entry in entries {
            if cancelled.load(Ordering::Relaxed) {
                break;
            }

            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    skipped_count += 1;
                    continue;
                }
            };

            scanned_count += 1;
            if should_emit_progress(scanned_count, last_progress) {
                last_progress = scanned_count;
                on_event(ScanEvent::Progress { scanned_count });
            }

            let file_type = match entry.file_type() {
                Ok(kind) => kind,
                Err(_) => {
                    skipped_count += 1;
                    continue;
                }
            };

            if file_type.is_symlink() {
                skipped_count += 1;
                continue;
            }
            if file_type.is_dir() {
                queue.push_back(entry.path());
                continue;
            }
            if !file_type.is_file() {
                continue;
            }

            let name = entry.file_name().to_string_lossy().into_owned();
            let name_matches = matches_name(&name, filters.tokens, filters.match_mode);
            if !name_matches && !filters.search_contents {
                continue;
            }
            let extension = Path::new(&name)
                .extension()
                .map(|value| value.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !filters.file_types.is_empty() && !filters.file_types.contains(classify(&extension))
            {
                continue;
            }

            if filters.builtin_preset.is_some_and(|preset| {
                !matches_builtin(preset, &canonical_root, &entry.path(), &extension)
            }) {
                continue;
            }

            let metadata = match entry.metadata() {
                Ok(metadata) => metadata,
                Err(_) => {
                    skipped_count += 1;
                    continue;
                }
            };

            if filters.builtin_preset.is_some_and(|preset| {
                !matches_builtin_metadata(
                    preset,
                    metadata.len(),
                    metadata.modified().ok(),
                    reference_time,
                )
            }) {
                continue;
            }

            if !name_matches {
                if metadata.len() > MAX_TEXT_BYTES || !is_readable_text(&entry.path()) {
                    continue;
                }
                let safe_path = match canonical_child(&canonical_root, &entry.path()) {
                    Ok(path) => path,
                    Err(_) => {
                        skipped_count += 1;
                        continue;
                    }
                };
                match bounded_utf8_text(&safe_path) {
                    Ok(contents) if matches_name(&contents, filters.tokens, filters.match_mode) => {
                    }
                    _ => continue,
                }
            }

            batch.push(file_entry(&entry.path(), &metadata));
            result_count += 1;

            if batch.len() >= batch_size {
                on_event(ScanEvent::Batch {
                    items: std::mem::take(&mut batch),
                    scanned_count,
                });
            }

            if result_count >= max_results {
                limit_reached = true;
                queue.clear();
                break;
            }
        }
    }

    if !batch.is_empty() {
        on_event(ScanEvent::Batch {
            items: batch,
            scanned_count,
        });
    }

    ScanOutcome {
        scanned_count,
        result_count,
        skipped_count,
        cancelled: cancelled.load(Ordering::Relaxed),
        limit_reached,
    }
}

#[tauri::command]
fn platform_capabilities() -> PlatformCapabilities {
    let mobile = cfg!(any(target_os = "android", target_os = "ios"));
    PlatformCapabilities {
        platform: std::env::consts::OS.to_string(),
        can_pick_folder: !mobile,
        can_open_file: !mobile,
        can_reveal_file: !mobile,
        can_search_recursively: !mobile,
        supports_picked_files: false,
    }
}

#[tauri::command]
async fn pick_search_root(
    app: AppHandle,
    allowed_roots: State<'_, AllowedRoots>,
) -> Result<Option<PickedRoot>, String> {
    let selected = app
        .dialog()
        .file()
        .set_title("Suchordner auswählen")
        .blocking_pick_folder();

    let Some(selected) = selected else {
        return Ok(None);
    };

    let path = selected
        .into_path()
        .map_err(|error| format!("Der gewählte Suchort ist kein lokaler Pfad: {error}"))?;
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("Suchort kann nicht geöffnet werden: {error}"))?;

    if !canonical.is_dir() {
        return Err("Der gewählte Suchort ist kein Ordner.".into());
    }

    let mut roots = allowed_roots
        .0
        .lock()
        .map_err(|_| "Interner Berechtigungsstatus ist blockiert.".to_string())?;
    if roots.len() >= 64 && !roots.contains(&canonical) {
        return Err("Zu viele Suchorte in dieser Sitzung. Bitte DateiFinder neu starten.".into());
    }
    roots.insert(canonical.clone());

    Ok(Some(PickedRoot {
        path: path.to_string_lossy().into_owned(),
        path_key: encode_path(&canonical),
    }))
}

// Nur eine Lesbarkeitsprüfung. Ein gespeicherter Pfad erhält dadurch keine Berechtigung.
#[tauri::command]
fn inspect_saved_root(path: String) -> bool {
    if path.is_empty() || path.len() > 32_768 {
        return false;
    }
    let candidate = Path::new(&path);
    candidate.is_dir() && fs::read_dir(candidate).is_ok()
}

// Erst der ausdrücklich bestätigte Startassistent registriert den früheren Suchort erneut.
#[tauri::command]
fn restore_saved_root(
    allowed_roots: State<'_, AllowedRoots>,
    path: String,
) -> Result<PickedRoot, String> {
    if !inspect_saved_root(path.clone()) {
        return Err("Der gespeicherte Ordner ist nicht mehr verfügbar oder nicht lesbar.".into());
    }
    let canonical = Path::new(&path)
        .canonicalize()
        .map_err(|error| format!("Suchort konnte nicht geöffnet werden: {error}"))?;
    if !canonical.is_dir() || fs::read_dir(&canonical).is_err() {
        return Err("Der gespeicherte Ordner ist nicht lesbar.".into());
    }
    let mut roots = allowed_roots
        .0
        .lock()
        .map_err(|_| "Interner Berechtigungsstatus ist blockiert.".to_string())?;
    if roots.len() >= 64 && !roots.contains(&canonical) {
        return Err("Zu viele Suchorte in dieser Sitzung. Bitte DateiFinder neu starten.".into());
    }
    roots.insert(canonical.clone());
    Ok(PickedRoot {
        path,
        path_key: encode_path(&canonical),
    })
}

#[tauri::command]
fn start_search(
    app: AppHandle,
    registry: State<'_, SearchRegistry>,
    action_registry: State<'_, FileActionRegistry>,
    allowed_roots: State<'_, AllowedRoots>,
    request: SearchRequest,
) -> Result<(), String> {
    let root = decode_path(&request.root_path_key)?;
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("Suchort kann nicht geöffnet werden: {error}"))?;

    if !canonical_root.is_dir() {
        return Err("Der gewählte Suchort ist kein Ordner.".into());
    }

    let is_allowed = allowed_roots
        .0
        .lock()
        .map_err(|_| "Interner Berechtigungsstatus ist blockiert.".to_string())?
        .contains(&canonical_root);
    if !is_allowed {
        return Err("Der Suchort wurde in dieser Sitzung nicht freigegeben.".into());
    }

    let batch_size = request.batch_size.clamp(10, 500);
    let max_results = request.max_results.clamp(1, 250_000);
    let builtin_preset = request.builtin_preset;
    let tokens = if builtin_preset.is_some() {
        if !request.query.is_empty() || request.search_contents || !request.file_types.is_empty() {
            return Err(
                "Schnellvorlagen dürfen nicht mit anderen Suchfiltern vermischt werden.".into(),
            );
        }
        Vec::new()
    } else {
        validate_query(&request.query)?
    };
    let file_types = validate_file_types(&request.file_types)?;
    let match_mode = request.match_mode;
    let search_contents = request.search_contents;
    let id = request.session_id.trim().to_string();
    if id.is_empty() || id.len() > 128 {
        return Err("Ungültige Suchsitzung.".into());
    }

    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let actions = action_registry
            .0
            .lock()
            .map_err(|_| "Dateiaktionsstatus blockiert.")?;
        if !actions.is_empty() {
            return Err("Bitte die laufende Dateiaktion zuerst beenden.".into());
        }
        let mut sessions = registry
            .0
            .lock()
            .map_err(|_| "Interner Suchstatus ist blockiert.".to_string())?;
        register_search_session(&mut sessions, id.clone(), cancelled.clone())?;
    }

    let app_for_thread = app.clone();
    let registry_for_thread = app.state::<SearchRegistry>().inner().clone();
    let id_for_thread = id.clone();

    std::thread::spawn(move || {
        let started = Instant::now();
        let outcome = scan_directory(
            canonical_root,
            ScanFilters {
                tokens: &tokens,
                match_mode,
                file_types: &file_types,
                search_contents,
                builtin_preset,
            },
            batch_size,
            max_results,
            &cancelled,
            |event| match event {
                ScanEvent::Batch {
                    items,
                    scanned_count,
                } => {
                    let _ = app_for_thread.emit_to(
                        tauri::EventTarget::webview_window("main"),
                        "search-batch",
                        SearchBatchPayload {
                            session_id: id_for_thread.clone(),
                            items,
                            scanned_count,
                        },
                    );
                }
                ScanEvent::Progress { scanned_count } => {
                    let _ = app_for_thread.emit_to(
                        tauri::EventTarget::webview_window("main"),
                        "search-progress",
                        SearchProgressPayload {
                            session_id: id_for_thread.clone(),
                            scanned_count,
                        },
                    );
                }
            },
        );

        if outcome.cancelled {
            let _ = app_for_thread.emit_to(
                tauri::EventTarget::webview_window("main"),
                "search-cancelled",
                SearchCancelledPayload {
                    session_id: id_for_thread.clone(),
                },
            );
        } else {
            let _ = app_for_thread.emit_to(
                tauri::EventTarget::webview_window("main"),
                "search-finished",
                SearchFinishedPayload {
                    session_id: id_for_thread.clone(),
                    scanned_count: outcome.scanned_count,
                    result_count: outcome.result_count,
                    skipped_count: outcome.skipped_count,
                    duration_ms: started.elapsed().as_millis(),
                    limit_reached: outcome.limit_reached,
                },
            );
        }

        if let Ok(mut sessions) = registry_for_thread.0.lock() {
            sessions.remove(&id_for_thread);
        }
    });

    Ok(())
}

#[tauri::command]
fn preview_text(
    allowed_roots: State<'_, AllowedRoots>,
    root_path_key: String,
    path_key: String,
) -> Result<String, String> {
    let file = validated_allowed_file(&allowed_roots, &root_path_key, &path_key)?;
    bounded_utf8_text(&file)
}

// Limit expensive image reads even if a malformed client bypasses UI scheduling.
#[cfg(target_os = "linux")]
static IMAGE_PREVIEW_BUSY: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "linux")]
struct ImagePreviewGuard;

#[cfg(target_os = "linux")]
impl Drop for ImagePreviewGuard {
    fn drop(&mut self) {
        IMAGE_PREVIEW_BUSY.store(false, Ordering::Release);
    }
}

#[tauri::command]
async fn preview_image(
    app: AppHandle,
    allowed_roots: State<'_, AllowedRoots>,
    root_path_key: String,
    path_key: String,
) -> Result<tauri::ipc::Response, String> {
    #[cfg(target_os = "linux")]
    {
        if IMAGE_PREVIEW_BUSY.swap(true, Ordering::AcqRel) {
            return Err("Eine Bildvorschau wird bereits geladen.".into());
        }
        let guard = ImagePreviewGuard;
        let roots = allowed_roots.inner().clone();
        let cache_dir = app.path().app_cache_dir().ok();
        tauri::async_runtime::spawn_blocking(move || {
            let _guard = guard;
            let file = validated_allowed_file(&roots, &root_path_key, &path_key)?;
            let mut cache = cache_dir
                .as_deref()
                .and_then(preview_cache::session_cache)
                .and_then(|cache| cache.lock().ok());
            image_preview::read_raster(&file, cache.as_deref_mut()).map(tauri::ipc::Response::new)
        })
        .await
        .map_err(|error| format!("Bildvorschau konnte nicht abgeschlossen werden: {error}"))?
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (app, allowed_roots, root_path_key, path_key);
        Err("Bildvorschau wird auf dieser Plattform noch nicht unterstützt.".into())
    }
}

// A second independent request cannot allocate another media buffer.
#[cfg(target_os = "linux")]
static MEDIA_PREVIEW_BUSY: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "linux")]
struct MediaPreviewGuard;

#[cfg(target_os = "linux")]
impl Drop for MediaPreviewGuard {
    fn drop(&mut self) {
        MEDIA_PREVIEW_BUSY.store(false, Ordering::Release);
    }
}

#[tauri::command]
async fn preview_media(
    allowed_roots: State<'_, AllowedRoots>,
    root_path_key: String,
    path_key: String,
) -> Result<tauri::ipc::Response, String> {
    #[cfg(target_os = "linux")]
    {
        if MEDIA_PREVIEW_BUSY.swap(true, Ordering::AcqRel) {
            return Err("Eine Medienvorschau wird bereits geladen.".into());
        }
        let guard = MediaPreviewGuard;
        let roots = allowed_roots.inner().clone();
        tauri::async_runtime::spawn_blocking(move || {
            let _guard = guard;
            let file = validated_allowed_file(&roots, &root_path_key, &path_key)?;
            media_preview::read_media(&file).map(tauri::ipc::Response::new)
        })
        .await
        .map_err(|error| format!("Medienvorschau konnte nicht abgeschlossen werden: {error}"))?
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (allowed_roots, root_path_key, path_key);
        Err("Interne Medienvorschau wird auf dieser Plattform noch nicht unterstützt.".into())
    }
}

#[tauri::command]
async fn execute_file_action(
    app: AppHandle,
    registry: State<'_, FileActionRegistry>,
    search_registry: State<'_, SearchRegistry>,
    allowed_roots: State<'_, AllowedRoots>,
    request: FileActionRequest,
) -> Result<Option<FileActionResult>, String> {
    if !valid_session_id(&request.session_id) {
        return Err("Ungültige Aktionskennung.".into());
    }
    if request.path_keys.is_empty() || request.path_keys.len() > MAX_ACTION_FILES {
        return Err(format!("Bitte 1 bis {MAX_ACTION_FILES} Dateien auswählen."));
    }
    if !search_registry
        .0
        .lock()
        .map_err(|_| "Suchstatus blockiert.")?
        .is_empty()
    {
        return Err("Bitte die laufende Suche vor Dateiaktionen beenden.".into());
    }
    if request.action == "trash" {
        #[cfg(target_os = "linux")]
        {
            return trash_preview_file(app, &registry, &search_registry, &allowed_roots, request)
                .await;
        }
        #[cfg(not(target_os = "linux"))]
        return Err("Systempapierkorb wird derzeit nur unter Linux unterstützt.".into());
    }
    let kind = ActionKind::parse(&request.action)?;
    if let Some(name) = &request.new_folder_name {
        if !valid_name(name) {
            return Err("Ungültiger neuer Ordnername.".into());
        }
    }
    if kind == ActionKind::Zip {
        let name = request
            .archive_name
            .as_deref()
            .unwrap_or("DateiFinder-Auswahl.zip");
        if !valid_name(name) || !name.to_ascii_lowercase().ends_with(".zip") {
            return Err("Ungültiger ZIP-Archivname.".into());
        }
    }
    let root = decode_path(&request.root_path_key)?
        .canonicalize()
        .map_err(|error| format!("Suchort ist nicht verfügbar: {error}"))?;
    let is_allowed = allowed_roots
        .0
        .lock()
        .map_err(|_| "Berechtigungsstatus blockiert.")?
        .contains(&root);
    if !is_allowed {
        return Err("Der Suchort ist nicht freigegeben.".into());
    }
    let sources: Vec<PathBuf> = request
        .path_keys
        .iter()
        .map(|key| validated_allowed_file(&allowed_roots, &request.root_path_key, key))
        .collect::<Result<_, _>>()?;
    let verified = file_actions::preflight_sources(&root, &sources)?;
    file_actions::verify_expected_identities(&verified, &request.expected_identities)?;

    let selected = app
        .dialog()
        .file()
        .set_title("Zielordner für Dateiaktion auswählen")
        .blocking_pick_folder();
    let Some(selected) = selected else {
        return Ok(None);
    };
    let chosen = selected
        .into_path()
        .map_err(|error| format!("Zielordner ist kein lokaler Pfad: {error}"))?;
    let destination = chosen
        .canonicalize()
        .map_err(|error| format!("Zielordner kann nicht geöffnet werden: {error}"))?;
    if !destination.is_dir() || fs::read_dir(&destination).is_err() {
        return Err("Zielordner ist nicht lesbar.".into());
    }

    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut active = registry
            .0
            .lock()
            .map_err(|_| "Dateiaktionsstatus blockiert.")?;
        if !active.is_empty() {
            return Err("Es läuft bereits eine Dateiaktion. Bitte warten oder abbrechen.".into());
        }
        if !search_registry
            .0
            .lock()
            .map_err(|_| "Suchstatus blockiert.")?
            .is_empty()
        {
            return Err("Bitte die laufende Suche zuerst beenden.".into());
        }
        active.insert(request.session_id.clone(), flag.clone());
    }

    let session = request.session_id.clone();
    let callback_session = session.clone();
    let app_for_progress = app.clone();
    let new_folder_name = request.new_folder_name.clone();
    let archive_name = request.archive_name.clone();
    let expected_identities = request.expected_identities.clone();
    let operation = tauri::async_runtime::spawn_blocking(move || {
        let started = Instant::now();
        let verified = file_actions::preflight_sources(&root, &sources)?;
        file_actions::verify_expected_identities(&verified, &expected_identities)?;
        let actual_destination = if let Some(folder_name) = new_folder_name {
            let path = destination.join(folder_name);
            fs::create_dir(&path).map_err(|error| {
                format!("Neuer Zielordner konnte nicht angelegt werden: {error}")
            })?;
            path
        } else {
            destination.clone()
        };
        let result = perform_file_action(
            &root,
            &sources,
            &actual_destination,
            ActionOptions {
                expected_identities: Some(&expected_identities),
                kind,
                archive_name: archive_name.as_deref(),
                session_id: &session,
            },
            &flag,
            |completed, total, bytes_completed, bytes_total, phase| {
                let elapsed = started.elapsed().as_secs_f64();
                let bytes_per_second = if elapsed > 0.0 {
                    (bytes_completed as f64 / elapsed) as u64
                } else {
                    0
                };
                let _ = app_for_progress.emit_to(
                    tauri::EventTarget::webview_window("main"),
                    "file-action-progress",
                    FileActionProgress {
                        session_id: callback_session.clone(),
                        completed,
                        total,
                        bytes_completed,
                        bytes_total,
                        bytes_per_second,
                        phase: phase.into(),
                    },
                );
            },
        );
        // Ein frisch angelegter, noch leerer Unterordner wird bei Fehlern entfernt.
        // Kein rekursives Löschen: Nur wirklich leere Verzeichnisse sind betroffen.
        if result.is_err() && actual_destination != destination {
            let _ = fs::remove_dir(&actual_destination);
        }
        result
    })
    .await;
    if let Ok(mut active) = registry.0.lock() {
        active.remove(&request.session_id);
    }
    let outcome = operation
        .map_err(|error| format!("Dateiaktion konnte nicht abgeschlossen werden: {error}"))??;
    Ok(Some(FileActionResult {
        completed: outcome.completed,
        destination: outcome.destination.to_string_lossy().into_owned(),
        recovery_available: false,
    }))
}

#[cfg(target_os = "linux")]
struct TrashSession {
    registry: FileActionRegistry,
    id: String,
}

#[cfg(target_os = "linux")]
impl Drop for TrashSession {
    fn drop(&mut self) {
        if let Ok(mut active) = self.registry.0.lock() {
            active.remove(&self.id);
        }
    }
}

#[cfg(target_os = "linux")]
async fn trash_preview_file(
    app: AppHandle,
    registry: &FileActionRegistry,
    search_registry: &SearchRegistry,
    roots: &AllowedRoots,
    request: FileActionRequest,
) -> Result<Option<FileActionResult>, String> {
    if request.path_keys.len() != 1
        || request.expected_identities.len() != 1
        || request.new_folder_name.is_some()
        || request.archive_name.is_some()
    {
        return Err("Nur eine bestätigte Vorschau-Datei ist für den Papierkorb erlaubt.".into());
    }
    let expected = request.expected_identities[0]
        .clone()
        .filter(|value| !value.is_empty() && value.len() <= 256)
        .ok_or("Dateiidentität fehlt. Bitte erneut suchen.")?;
    let root = decode_path(&request.root_path_key)?
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let path = validated_allowed_file(roots, &request.root_path_key, &request.path_keys[0])?;
    let verified = file_actions::preflight_sources(&root, std::slice::from_ref(&path))?;
    file_actions::verify_expected_identities(&verified, &request.expected_identities)?;

    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut active = registry
            .0
            .lock()
            .map_err(|_| "Dateiaktionsstatus blockiert.")?;
        if !active.is_empty()
            || !search_registry
                .0
                .lock()
                .map_err(|_| "Suchstatus blockiert.")?
                .is_empty()
        {
            return Err("Bitte laufende Suche oder Dateiaktion zuerst beenden.".into());
        }
        active.insert(request.session_id.clone(), flag.clone());
    }
    let guard = TrashSession {
        registry: registry.clone(),
        id: request.session_id,
    };
    let held = system_trash::VerifiedTrashSource::open(&root, &path, &expected)?;
    let confirmed = app
        .dialog()
        .message(format!(
            "Diese einzelne Datei in den Systempapierkorb verschieben?\n\n{path:?}\n\nWiederherstellung über den Papierkorb des Dateimanagers. Kein endgültiges Löschen."
        ))
        .title("In Papierkorb verschieben")
        .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancelCustom(
            "In Papierkorb".into(),
            "Abbrechen".into(),
        ))
        .blocking_show();
    if !confirmed {
        return Ok(None);
    }
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    let recovery_available = tauri::async_runtime::spawn_blocking(move || {
        let journal = trash_journal::TrashJournal::prepare(
            &data_dir, &guard.id, &root, &path, &expected,
        )?;
        let result = if journal.matches_source_anchor(held.anchor()) {
            system_trash::trash_one(&root, &path, &expected, &flag, &held)
        } else {
            Err("Datenträgeridentität des Journals stimmt nicht überein. Datei bleibt unverändert.".into())
        };
        let candidate = if result.is_ok()
            && !flag.load(Ordering::Acquire)
            && journal.matches_source_anchor(held.anchor())
        {
            trash_lookup::locate(&gio::glib::user_data_dir().join("Trash"), &path, held.file())
                .or_else(|| trash_lookup::locate_volume(&path, held.file()))
        } else {
            None
        };
        let recovery_available = candidate.is_some() && journal.recovery_anchor_matches();
        let journal_result = journal.finish(result.is_ok(), candidate);
        let _guard = guard;
        match (result, journal_result) {
            (Ok(()), Ok(())) => Ok(recovery_available),
            (Err(error), Ok(())) => Err(error),
            (result, Err(error)) => Err(format!(
                "{}. {error}. Bitte Quelle und Systempapierkorb prüfen; nicht automatisch wiederholen.",
                if result.is_ok() { "Datei in Papierkorb verschoben" } else { "Aktion nicht bestätigt" }
            )),
        }
    })
    .await
    .map_err(|error| format!("Papierkorb-Aktion nicht abschließbar: {error}"))??;
    Ok(Some(FileActionResult {
        completed: 1,
        destination: "Systempapierkorb".into(),
        recovery_available,
    }))
}

#[tauri::command]
async fn recover_trashed_copy(
    app: AppHandle,
    registry: State<'_, FileActionRegistry>,
    search_registry: State<'_, SearchRegistry>,
    allowed_roots: State<'_, AllowedRoots>,
    root_path_key: String,
    session_id: String,
) -> Result<bool, String> {
    #[cfg(target_os = "linux")]
    {
        if !valid_session_id(&session_id) {
            return Err("Ungültige Wiederherstellungskennung.".into());
        }
        let root = decode_path(&root_path_key)?
            .canonicalize()
            .map_err(|error| error.to_string())?;
        if !allowed_roots
            .0
            .lock()
            .map_err(|_| "Berechtigungsstatus blockiert.")?
            .contains(&root)
        {
            return Err("Suchort ist nicht freigegeben.".into());
        }
        let flag = Arc::new(AtomicBool::new(false));
        {
            let mut active = registry
                .0
                .lock()
                .map_err(|_| "Dateiaktionsstatus blockiert.")?;
            if !active.is_empty()
                || !search_registry
                    .0
                    .lock()
                    .map_err(|_| "Suchstatus blockiert.")?
                    .is_empty()
            {
                return Err("Bitte laufende Suche oder Dateiaktion zuerst beenden.".into());
            }
            active.insert(session_id.clone(), flag.clone());
        }
        let guard = TrashSession {
            registry: registry.inner().clone(),
            id: session_id,
        };
        let confirmed = app
            .dialog()
            .message("Die zuletzt bestätigte Datei am Originalort als geprüfte Kopie wiederherstellen? Der Papierkorbeintrag bleibt erhalten. Vorhandene Dateien werden nicht überschrieben.")
            .title("Wiederherstellungskopie")
            .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancelCustom(
                "Wiederherstellen".into(),
                "Abbrechen".into(),
            ))
            .blocking_show();
        if !confirmed {
            return Ok(false);
        }
        let data_dir = app
            .path()
            .app_data_dir()
            .map_err(|error| error.to_string())?;
        tauri::async_runtime::spawn_blocking(move || {
            let guard = guard;
            trash_journal::TrashJournal::recover(
                &data_dir,
                &guard.id,
                &root,
                &gio::glib::user_data_dir().join("Trash"),
                &flag,
            )
        })
        .await
        .map_err(|error| format!("Wiederherstellung nicht abschließbar: {error}"))??;
        Ok(true)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (
            app,
            registry,
            search_registry,
            allowed_roots,
            root_path_key,
            session_id,
        );
        Err("Wiederherstellung derzeit nur unter Linux verfügbar.".into())
    }
}

#[tauri::command]
fn cancel_file_action(
    registry: State<'_, FileActionRegistry>,
    session_id: String,
) -> Result<(), String> {
    let active = registry
        .0
        .lock()
        .map_err(|_| "Dateiaktionsstatus blockiert.")?;
    if let Some(flag) = active.get(&session_id) {
        flag.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[tauri::command]
fn cancel_search(registry: State<'_, SearchRegistry>, session_id: String) -> Result<(), String> {
    let sessions = registry
        .0
        .lock()
        .map_err(|_| "Interner Suchstatus ist blockiert.".to_string())?;
    if let Some(cancelled) = sessions.get(&session_id) {
        cancelled.store(true, Ordering::Relaxed);
    }
    Ok(())
}

fn validated_allowed_file(
    allowed_roots: &AllowedRoots,
    root_path_key: &str,
    path_key: &str,
) -> Result<PathBuf, String> {
    let root = decode_path(root_path_key)?
        .canonicalize()
        .map_err(|error| format!("Suchort ist nicht verfügbar: {error}"))?;

    let is_allowed = allowed_roots
        .0
        .lock()
        .map_err(|_| "Interner Berechtigungsstatus ist blockiert.".to_string())?
        .contains(&root);
    if !is_allowed {
        return Err("Der Suchort wurde in dieser Sitzung nicht freigegeben.".into());
    }

    let file = decode_path(path_key)?;
    // Die kanonische Pfadprüfung allein würde einen Link auf eine andere
    // Datei innerhalb des Suchorts als gültige Datei akzeptieren.
    if fs::symlink_metadata(&file)
        .map_err(file_actions::source_access_error)?
        .file_type()
        .is_symlink()
    {
        return Err("Symbolische Verknüpfungen können nicht als Dateien verwendet werden.".into());
    }
    let validated = canonical_child(&root, &file)?;
    if !fs::symlink_metadata(&validated)
        .map_err(file_actions::source_access_error)?
        .is_file()
    {
        return Err("Die Auswahl verweist nicht auf eine reguläre Datei.".into());
    }
    Ok(validated)
}

#[tauri::command]
fn open_file(
    allowed_roots: State<'_, AllowedRoots>,
    root_path_key: String,
    path_key: String,
) -> Result<(), String> {
    let file = validated_allowed_file(&allowed_roots, &root_path_key, &path_key)?;
    open_system_path(&file, None::<&str>)
        .map_err(|error| format!("Datei konnte nicht geöffnet werden: {error}"))
}

#[tauri::command]
fn reveal_file(
    app: AppHandle,
    allowed_roots: State<'_, AllowedRoots>,
    root_path_key: String,
    path_key: String,
) -> Result<(), String> {
    let file = validated_allowed_file(&allowed_roots, &root_path_key, &path_key)?;
    app.opener()
        .reveal_item_in_dir(&file)
        .map_err(|error| format!("Datei konnte nicht im Dateimanager angezeigt werden: {error}"))
}

// Exportziel exklusiv neu anlegen: eine bereits vorhandene Datei bleibt unangetastet.
fn write_new_export(path: &Path, text: &str) -> Result<(), String> {
    use std::io::Write;

    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| {
            format!(
                "Exportziel nicht frei (vorhandene Dateien werden nicht überschrieben): {error}"
            )
        })?;
    file.write_all(text.as_bytes())
        .map_err(|error| format!("Liste konnte nicht gespeichert werden: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("Liste konnte nicht gesichert werden: {error}"))?;
    Ok(())
}

#[tauri::command]
async fn export_results(app: AppHandle, lines: Vec<String>) -> Result<bool, String> {
    let total_bytes = validate_export_lines(&lines)?;

    let selected = app
        .dialog()
        .file()
        .set_title("Trefferliste speichern")
        .set_file_name("dateifinder-ergebnisse.txt")
        .add_filter("Textdatei", &["txt"])
        .blocking_save_file();

    let Some(selected) = selected else {
        return Ok(false);
    };

    let path = selected
        .into_path()
        .map_err(|error| format!("Exportziel ist kein lokaler Pfad: {error}"))?;

    let header = "DateiFinder Trefferliste\n======================\n";
    let mut text = String::with_capacity(header.len().saturating_add(total_bytes));
    text.push_str(header);
    for line in lines {
        text.push_str(&line);
        text.push('\n');
    }

    write_new_export(&path, &text)?;
    Ok(true)
}

#[tauri::command]
async fn import_search_presets(app: AppHandle) -> Result<Option<String>, String> {
    let selected = app
        .dialog()
        .file()
        .set_title("Suchvorlagen importieren")
        .add_filter("DateiFinder-Vorlagen", &["json"])
        .blocking_pick_file();
    let Some(selected) = selected else {
        return Ok(None);
    };
    let path = selected
        .into_path()
        .map_err(|error| format!("Vorlagendatei ist kein lokaler Pfad: {error}"))?;
    let metadata = fs::metadata(&path).map_err(|error| format!("Datei nicht lesbar: {error}"))?;
    if !metadata.is_file() || metadata.len() > 64 * 1024 {
        return Err("Die Vorlagendatei ist zu groß (maximal 64 KB).".into());
    }
    let mut contents = String::new();
    fs::File::open(&path)
        .map_err(|error| format!("Datei nicht lesbar: {error}"))?
        .take(64 * 1024 + 1)
        .read_to_string(&mut contents)
        .map_err(|_| "Die Vorlagendatei ist kein gültiger UTF-8-Text.".to_string())?;
    if contents.len() > 64 * 1024
        || serde_json::from_str::<Vec<serde_json::Value>>(&contents).is_err()
    {
        return Err("Die Vorlagendatei enthält keine gültige Vorlagenliste.".into());
    }
    Ok(Some(contents))
}

#[tauri::command]
async fn export_search_presets(app: AppHandle, contents: String) -> Result<bool, String> {
    if contents.len() > 64 * 1024
        || serde_json::from_str::<Vec<serde_json::Value>>(&contents).is_err()
    {
        return Err("Die Vorlagenliste ist ungültig oder zu groß.".into());
    }
    let selected = app
        .dialog()
        .file()
        .set_title("Suchvorlagen exportieren")
        .set_file_name("dateifinder-vorlagen.json")
        .add_filter("JSON", &["json"])
        .blocking_save_file();
    let Some(selected) = selected else {
        return Ok(false);
    };
    let path = selected
        .into_path()
        .map_err(|error| format!("Ziel ist kein lokaler Pfad: {error}"))?;
    // Die native Dateiauswahl autorisiert das Ziel; vorhandene Dateien überschreiben wir dennoch nicht.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| {
            format!("Ziel nicht frei (bestehende Dateien werden nicht überschrieben): {error}")
        })?;
    use std::io::Write;
    file.write_all(contents.as_bytes())
        .map_err(|error| format!("Vorlagen konnten nicht geschrieben werden: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("Vorlagen konnten nicht gesichert werden: {error}"))?;
    Ok(true)
}

// The only allowed secondary window is a fixed local asset. No caller-supplied URL.
#[tauri::command]
async fn open_results_window(window: tauri::WebviewWindow) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Trefferfenster darf nur aus dem Hauptfenster geöffnet werden.".into());
    }
    #[cfg(desktop)]
    {
        let app = window.app_handle();
        if let Some(existing) = app.get_webview_window("results") {
            existing.unminimize().map_err(|error| error.to_string())?;
            return existing.set_focus().map_err(|error| error.to_string());
        }
        tauri::WebviewWindowBuilder::new(
            app,
            "results",
            tauri::WebviewUrl::App("results.html".into()),
        )
        .title("DateiFinder – Treffer")
        .inner_size(1000.0, 680.0)
        .min_inner_size(480.0, 320.0)
        .resizable(true)
        .build()
        .map(|_| ())
        .map_err(|error| error.to_string())
    }
    #[cfg(not(desktop))]
    {
        Err("Ein eigenes Trefferfenster ist nur am Desktop verfügbar.".into())
    }
}

#[tauri::command]
async fn process_resources(app: AppHandle) -> Result<serde_json::Value, String> {
    #[cfg(target_os = "linux")]
    {
        if let Some(window) = app.get_webview_window("main") {
            if window.is_minimized().map_err(|error| error.to_string())? {
                return Ok(serde_json::Value::Null);
            }
        }
        tauri::async_runtime::spawn_blocking(move || {
            let sample = app.state::<resources::ResourceSampler>().sample()?;
            serde_json::to_value(sample).map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| error.to_string())?
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        Err("Ressourcenmessung derzeit nur unter Linux verfügbar.".into())
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResultsSelection {
    session: String,
    revision: u64,
    index: u32,
    selected: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResultsActionIntent {
    session: String,
    revision: u64,
    action: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(untagged)]
enum ChartFilterKey {
    Text(String),
    Year(i32),
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ResultsChartFilter {
    mode: String,
    key: ChartFilterKey,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SessionResultsChartFilter {
    session: String,
    filter: ResultsChartFilter,
}

impl SessionResultsChartFilter {
    fn valid(&self) -> bool {
        !self.session.is_empty()
            && self.session.len() <= 100
            && match (self.filter.mode.as_str(), &self.filter.key) {
                ("type", ChartFilterKey::Text(key)) => {
                    matches!(key.as_str(), "image" | "document" | "audio" | "other")
                }
                ("size", ChartFilterKey::Text(key)) => matches!(
                    key.as_str(),
                    "empty" | "small" | "medium" | "large" | "huge" | "giant" | "unknown"
                ),
                ("year", ChartFilterKey::Text(key)) => key == "unknown",
                ("year" | "older", ChartFilterKey::Year(year)) => {
                    (-300_000..=300_000).contains(year)
                }
                _ => false,
            }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ResultsPageRequest {
    request_id: u32,
    offset: u32,
    selection: Option<ResultsSelection>,
    action: Option<ResultsActionIntent>,
    chart_filter: Option<SessionResultsChartFilter>,
}

#[tauri::command]
async fn request_results_page(
    window: tauri::WebviewWindow,
    offset: u32,
    chart_filter: Option<SessionResultsChartFilter>,
) -> Result<serde_json::Value, String> {
    if chart_filter.as_ref().is_some_and(|filter| !filter.valid()) {
        return Err("Ungültiger Diagrammfilter.".into());
    }
    relay_results_request(window, offset, None, None, chart_filter).await
}

#[tauri::command]
async fn request_results_selection(
    window: tauri::WebviewWindow,
    offset: u32,
    selection: ResultsSelection,
) -> Result<serde_json::Value, String> {
    if selection.session.is_empty()
        || selection.session.len() > 128
        || selection.revision > 9_007_199_254_740_991
        || selection.index >= 20_000
        || !offset.is_multiple_of(64)
        || selection.index < offset
        || selection.index >= offset.saturating_add(64)
    {
        return Err("Ungültige Trefferauswahl.".into());
    }
    relay_results_request(window, offset, Some(selection), None, None).await
}

#[tauri::command]
async fn request_results_action(
    window: tauri::WebviewWindow,
    offset: u32,
    action: ResultsActionIntent,
) -> Result<serde_json::Value, String> {
    if action.session.is_empty()
        || action.session.len() > 128
        || action.revision > 9_007_199_254_740_991
        || !matches!(action.action.as_str(), "copy" | "move" | "zip" | "trash")
        || !offset.is_multiple_of(64)
    {
        return Err("Ungültige Aktionsanfrage.".into());
    }
    let app = window.app_handle().clone();
    let page = relay_results_request(window, offset, None, Some(action), None).await?;
    if page
        .get("actionApplied")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.unminimize();
            let _ = main.set_focus();
        }
    }
    Ok(page)
}

async fn relay_results_request(
    window: tauri::WebviewWindow,
    offset: u32,
    selection: Option<ResultsSelection>,
    action: Option<ResultsActionIntent>,
    chart_filter: Option<SessionResultsChartFilter>,
) -> Result<serde_json::Value, String> {
    if window.label() != "results" || offset > 20_000 {
        return Err("Ungültige Trefferanfrage.".into());
    }
    let app = window.app_handle().clone();
    let (id, receiver) = app.state::<results_broker::ResultsBroker>().begin()?;
    if let Err(error) = app.emit_to(
        tauri::EventTarget::webview_window("main"),
        "results-page-request",
        ResultsPageRequest {
            request_id: id,
            offset,
            selection,
            action,
            chart_filter,
        },
    ) {
        app.state::<results_broker::ResultsBroker>().clear(id);
        return Err(error.to_string());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let result = receiver
            .recv_timeout(Duration::from_secs(3))
            .map_err(|_| "Trefferfenster: Hauptfenster antwortet nicht.".to_string());
        app.state::<results_broker::ResultsBroker>().clear(id);
        result
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn respond_results_page(
    window: tauri::WebviewWindow,
    request_id: u32,
    page: serde_json::Value,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Trefferantwort nur aus dem Hauptfenster.".into());
    }
    window
        .app_handle()
        .state::<results_broker::ResultsBroker>()
        .reply(request_id, page)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "linux")]
    let builder = builder.manage(resources::ResourceSampler::default());
    builder
        .manage(SearchRegistry::default())
        .manage(AllowedRoots::default())
        .manage(FileActionRegistry::default())
        .manage(QuickNoteLock::default())
        .manage(results_broker::ResultsBroker::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .invoke_handler(tauri::generate_handler![
            start_search,
            cancel_search,
            platform_capabilities,
            process_resources,
            pick_search_root,
            inspect_saved_root,
            restore_saved_root,
            open_file,
            reveal_file,
            preview_text,
            preview_image,
            preview_media,
            export_results,
            append_quick_note,
            import_search_presets,
            export_search_presets,
            execute_file_action,
            recover_trashed_copy,
            cancel_file_action,
            open_results_window,
            request_results_page,
            request_results_selection,
            request_results_action,
            respond_results_page,
        ])
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                #[cfg(desktop)]
                if let Some(results) = window.app_handle().get_webview_window("results") {
                    let _ = results.close();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("DateiFinder konnte nicht gestartet werden");
}

#[cfg(test)]
mod tests {
    use super::{
        bounded_utf8_text, canonical_child, canonical_scan_directory, classify, decode_path,
        decode_units, encode_path, matches_name, normalize_query, register_search_session,
        scan_directory, should_emit_progress, validate_export_lines, validate_file_types,
        validate_query, write_new_export, MatchMode, ScanEvent, ScanFilters, MAX_ACTIVE_SEARCHES,
        MAX_EXPORT_TOTAL_BYTES, MAX_PATH_KEY_UNITS, MAX_QUERY_BYTES, MAX_QUERY_TOKENS,
        MAX_TEXT_BYTES,
    };
    use std::{
        collections::{HashMap, HashSet},
        fs,
        path::PathBuf,
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        time::SystemTime,
    };

    fn temp_test_dir(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("dateifinder-{name}-{nonce}"));
        fs::create_dir_all(&path).expect("create temp test dir");
        path
    }

    #[test]
    fn builtins_match_extensions_and_camera_patterns() {
        use super::{matches_builtin, BuiltinPreset};
        let root = std::path::Path::new("/chosen");
        let matches = |preset, relative: &str, extension| {
            matches_builtin(preset, root, &root.join(relative), extension)
        };
        assert!(matches(BuiltinPreset::Pdf, "rechnung.PDF", "PDF"));
        assert!(!matches(BuiltinPreset::Pdf, "pdf-notes.txt", "txt"));
        assert!(matches(BuiltinPreset::CameraPhotos, "IMG_001.JPG", "JPG"));
        assert!(matches(BuiltinPreset::CameraPhotos, "IMG_001.HEIC", "HEIC"));
        assert!(matches(
            BuiltinPreset::CameraPhotos,
            "DCIM/capture.CR3",
            "CR3"
        ));
        assert!(matches(BuiltinPreset::AllImages, "raw.NEF", "NEF"));
        assert!(matches(BuiltinPreset::CameraPhotos, "DSCN1234.jpg", "jpg"));
        assert!(matches(
            BuiltinPreset::CameraPhotos,
            "Pictures/holiday.png",
            "png"
        ));
        assert!(matches(
            BuiltinPreset::CameraPhotos,
            "DCIM/100MEDIA/a.jpg",
            "jpg"
        ));
        assert!(!matches(BuiltinPreset::CameraPhotos, "IMG_001.txt", "txt"));
        assert!(!matches(
            BuiltinPreset::CameraPhotos,
            "picturesque/a.png",
            "png"
        ));
        assert!(!matches(
            BuiltinPreset::CameraPhotos,
            "Pictures/icon.svg",
            "svg"
        ));
        assert!(matches(BuiltinPreset::AllImages, "icon.svg", "svg"));
        assert!(matches(BuiltinPreset::Audio, "sound.wav", "wav"));
        assert!(matches(BuiltinPreset::Documents, "letter.odt", "odt"));
    }

    #[test]
    fn result_metadata_uses_real_creation_owner_and_parent() {
        let root = temp_test_dir("result-metadata");
        let path = root.join("a.pdf");
        fs::write(&path, b"example").unwrap();
        let metadata = fs::metadata(&path).unwrap();
        let entry = super::file_entry(&path, &metadata);
        let expected = metadata
            .created()
            .ok()
            .and_then(|value| value.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis());
        assert_eq!(entry.created_at, expected);
        assert_eq!(entry.folder_key, encode_path(&root));
        assert_eq!(entry.folder_path, root.to_string_lossy());
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(entry.owner_uid, Some(metadata.uid()));
        }
        #[cfg(not(unix))]
        assert_eq!(entry.owner_uid, None);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn builtin_metadata_profiles_have_exact_bounds() {
        use super::{
            matches_builtin_metadata, BuiltinPreset, LARGE_FILE_BYTES, OLD_AGE, RECENT_AGE,
        };
        use std::time::Duration;

        let reference = std::time::UNIX_EPOCH + OLD_AGE + Duration::from_secs(10);
        let matches =
            |preset, size, modified| matches_builtin_metadata(preset, size, modified, reference);
        assert!(!matches(
            BuiltinPreset::LargeFiles,
            LARGE_FILE_BYTES - 1,
            None
        ));
        assert!(matches(BuiltinPreset::LargeFiles, LARGE_FILE_BYTES, None));
        assert!(matches(
            BuiltinPreset::RecentlyModified,
            0,
            Some(reference - RECENT_AGE)
        ));
        assert!(!matches(
            BuiltinPreset::RecentlyModified,
            0,
            Some(reference - RECENT_AGE - Duration::from_nanos(1))
        ));
        assert!(matches(
            BuiltinPreset::LongUnchanged,
            0,
            Some(reference - OLD_AGE)
        ));
        assert!(!matches(
            BuiltinPreset::LongUnchanged,
            0,
            Some(reference - OLD_AGE + Duration::from_nanos(1))
        ));
        for preset in [
            BuiltinPreset::RecentlyModified,
            BuiltinPreset::LongUnchanged,
        ] {
            assert!(!matches(preset, 0, None));
            assert!(!matches(
                preset,
                0,
                Some(reference + Duration::from_secs(1))
            ));
        }
    }

    #[test]
    fn builtin_large_file_scan_filters_before_result_count() {
        use super::{BuiltinPreset, LARGE_FILE_BYTES};
        let root = temp_test_dir("large-builtin");
        fs::write(root.join("small.bin"), b"a").unwrap();
        let large = fs::File::create(root.join("large.bin")).unwrap();
        large.set_len(LARGE_FILE_BYTES).unwrap();
        drop(large);
        let cancelled = AtomicBool::new(false);
        let types = HashSet::new();
        let outcome = scan_directory(
            root.clone(),
            ScanFilters {
                tokens: &[],
                match_mode: MatchMode::All,
                file_types: &types,
                search_contents: false,
                builtin_preset: Some(BuiltinPreset::LargeFiles),
            },
            2,
            10,
            &cancelled,
            |_| {},
        );
        assert_eq!(outcome.result_count, 1);
        assert!(!outcome.limit_reached);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn builtin_scan_respects_result_cap_and_cancel() {
        use super::BuiltinPreset;
        let root = temp_test_dir("builtin");
        fs::write(root.join("a.pdf"), b"a").unwrap();
        fs::write(root.join("b.PDF"), b"b").unwrap();
        fs::write(root.join("pdf.txt"), b"c").unwrap();
        let cancelled = AtomicBool::new(false);
        let types = HashSet::new();
        let filters = || ScanFilters {
            tokens: &[],
            match_mode: MatchMode::All,
            file_types: &types,
            search_contents: false,
            builtin_preset: Some(BuiltinPreset::Pdf),
        };
        let outcome = scan_directory(root.clone(), filters(), 2, 1, &cancelled, |_| {});
        assert_eq!(outcome.result_count, 1);
        assert!(outcome.limit_reached);
        cancelled.store(true, Ordering::Relaxed);
        let outcome = scan_directory(root.clone(), filters(), 2, 10, &cancelled, |_| {});
        assert!(outcome.cancelled);
        assert_eq!(outcome.result_count, 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn tokenizes_and_matches_all_terms() {
        let tokens = normalize_query("Urlaub 2025");
        assert!(matches_name(
            "Urlaub_2025_Berlin.jpg",
            &tokens,
            MatchMode::All
        ));
        assert!(!matches_name("Urlaub_Berlin.jpg", &tokens, MatchMode::All));
        assert!(matches_name("Urlaub_Berlin.jpg", &tokens, MatchMode::Any));
        assert!(!matches_name("Notiz_Berlin.txt", &tokens, MatchMode::Any));
    }

    #[test]
    fn file_type_validation_rejects_unknown_and_excess_filters() {
        assert!(validate_file_types(&["image".into(), "document".into()]).is_ok());
        assert!(validate_file_types(&["../secret".into()]).is_err());
        assert!(validate_file_types(&vec!["image".into(); 5]).is_err());
    }

    #[test]
    fn query_validation_rejects_empty_oversized_and_over_tokenized_input() {
        assert!(validate_query("  \t ").is_err());
        assert!(validate_query(&"x".repeat(MAX_QUERY_BYTES + 1)).is_err());
        assert!(validate_query(&vec!["x"; MAX_QUERY_TOKENS + 1].join(" ")).is_err());
        assert_eq!(validate_query("Urlaub 2025").expect("valid query").len(), 2);
    }

    #[test]
    fn path_key_decoder_rejects_oversized_encoded_input() {
        // Ohne Vorabgrenze würde für jeden Hex-Block ein u32 angelegt.
        assert!(decode_units(&"00".repeat(MAX_PATH_KEY_UNITS + 1), 2).is_err());
        assert!(decode_units(&"0000".repeat(MAX_PATH_KEY_UNITS + 1), 4).is_err());
        assert_eq!(decode_units("2f", 2).expect("valid byte"), vec![0x2f]);
    }

    #[test]
    fn path_key_round_trips_regular_path() {
        let path = PathBuf::from("folder").join("datei.txt");
        assert_eq!(decode_path(&encode_path(&path)).expect("decode path"), path);
        assert!(decode_path("invalid:key").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn path_key_round_trips_non_utf8_path() {
        use std::os::unix::ffi::OsStringExt;

        let path = PathBuf::from(std::ffi::OsString::from_vec(vec![b'f', b'o', 0x80]));
        assert_eq!(
            decode_path(&encode_path(&path)).expect("decode non-UTF-8 path"),
            path
        );
    }

    #[test]
    fn scanner_batches_matches_and_honors_result_limit() {
        let root = temp_test_dir("scan-batches");
        let nested = root.join("nested");
        fs::create_dir(&nested).expect("create nested directory");
        for index in 0..5 {
            fs::write(nested.join(format!("urlaub-{index}.txt")), b"match").expect("write match");
        }
        fs::write(root.join("other.txt"), b"no match").expect("write non-match");

        let cancelled = AtomicBool::new(false);
        let mut batch_sizes = Vec::new();
        let outcome = scan_directory(
            root.clone(),
            ScanFilters {
                tokens: &normalize_query("urlaub"),
                match_mode: MatchMode::All,
                file_types: &HashSet::new(),
                search_contents: false,
                builtin_preset: None,
            },
            2,
            3,
            &cancelled,
            |event| {
                if let ScanEvent::Batch { items, .. } = event {
                    batch_sizes.push(items.len());
                }
            },
        );

        assert_eq!(batch_sizes, vec![2, 1]);
        assert_eq!(outcome.result_count, 3);
        assert!(outcome.limit_reached);
        assert!(!outcome.cancelled);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn scanner_flushes_batch_when_cancelled() {
        let root = temp_test_dir("scan-cancel");
        for index in 0..300 {
            fs::write(root.join(format!("match-{index}.txt")), b"match").expect("write match");
        }

        let cancelled = AtomicBool::new(false);
        let mut emitted_items = 0usize;
        let outcome = scan_directory(
            root.clone(),
            ScanFilters {
                tokens: &normalize_query("match"),
                match_mode: MatchMode::All,
                file_types: &HashSet::new(),
                search_contents: false,
                builtin_preset: None,
            },
            500,
            1_000,
            &cancelled,
            |event| match event {
                ScanEvent::Batch { items, .. } => emitted_items += items.len(),
                ScanEvent::Progress { .. } => cancelled.store(true, Ordering::Relaxed),
            },
        );

        assert_eq!(emitted_items, 250);
        assert_eq!(outcome.result_count, 250);
        assert!(!outcome.limit_reached);
        assert!(outcome.cancelled);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn scanner_counts_missing_directory_as_skipped() {
        let root = temp_test_dir("scan-missing");
        fs::remove_dir_all(&root).expect("remove scan root");
        let cancelled = AtomicBool::new(false);
        let outcome = scan_directory(
            root,
            ScanFilters {
                tokens: &normalize_query("match"),
                match_mode: MatchMode::All,
                file_types: &HashSet::new(),
                search_contents: false,
                builtin_preset: None,
            },
            2,
            10,
            &cancelled,
            |_| {},
        );
        assert_eq!(outcome.skipped_count, 1);
        assert_eq!(outcome.result_count, 0);
    }

    #[cfg(unix)]
    #[test]
    fn scanner_skips_symlinks() {
        use std::os::unix::fs::symlink;

        let root = temp_test_dir("scan-symlink");
        let target = root.join("match.txt");
        fs::write(&target, b"match").expect("write target");
        symlink(&target, root.join("match-link.txt")).expect("create symlink");
        let cancelled = AtomicBool::new(false);
        let outcome = scan_directory(
            root.clone(),
            ScanFilters {
                tokens: &normalize_query("match"),
                match_mode: MatchMode::All,
                file_types: &HashSet::new(),
                search_contents: false,
                builtin_preset: None,
            },
            2,
            10,
            &cancelled,
            |_| {},
        );
        assert_eq!(outcome.result_count, 1);
        assert_eq!(outcome.skipped_count, 1);
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn queued_directory_is_revalidated_after_symlink_swap() {
        use std::os::unix::fs::symlink;

        let root = temp_test_dir("scan-race-root");
        let outside = temp_test_dir("scan-race-outside");
        let queued = root.join("queued");
        fs::create_dir(&queued).expect("create queued directory");
        fs::write(outside.join("secret-match.txt"), b"outside").expect("write outside file");

        let canonical_root = root.canonicalize().expect("canonical root");
        let previously_safe = canonical_scan_directory(&canonical_root, &queued)
            .expect("queued directory initially inside root");
        assert!(previously_safe.starts_with(&canonical_root));

        fs::remove_dir(&queued).expect("remove queued directory");
        symlink(&outside, &queued).expect("replace queued directory with outside symlink");

        assert!(canonical_scan_directory(&canonical_root, &queued).is_err());

        let _ = fs::remove_file(&queued);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(outside);
    }

    #[test]
    fn matcher_stays_stable_under_large_input_volume() {
        let tokens = normalize_query("urlaub 2025");
        let matches = (0..100_000)
            .filter(|index| {
                matches_name(&format!("urlaub_2025_{index}.jpg"), &tokens, MatchMode::All)
            })
            .count();
        assert_eq!(matches, 100_000);
    }

    #[test]
    fn scanner_filters_types_before_adding_results() {
        let root = temp_test_dir("scan-file-types");
        fs::write(root.join("urlaub-2025.jpg"), b"image").expect("write image");
        fs::write(root.join("urlaub-2025.pdf"), b"document").expect("write document");
        fs::write(root.join("urlaub-2024.mp3"), b"audio").expect("write audio");

        let cancelled = AtomicBool::new(false);
        let types = validate_file_types(&["image".into()]).expect("valid type");
        let mut matches = Vec::new();
        let outcome = scan_directory(
            root.clone(),
            ScanFilters {
                tokens: &normalize_query("urlaub 2025"),
                match_mode: MatchMode::Any,
                file_types: &types,
                search_contents: false,
                builtin_preset: None,
            },
            10,
            100,
            &cancelled,
            |event| {
                if let ScanEvent::Batch { items, .. } = event {
                    matches.extend(items.into_iter().map(|item| item.display_name));
                }
            },
        );
        assert_eq!(matches, vec!["urlaub-2025.jpg"]);
        assert_eq!(outcome.scanned_count, 3);
        assert_eq!(outcome.result_count, 1);
        assert!(!outcome.cancelled);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn classification_is_case_insensitive() {
        assert_eq!(classify("JPG"), "image");
        assert_eq!(classify("Pdf"), "document");
        assert_eq!(classify("MP3"), "audio");
    }

    #[test]
    fn content_search_matches_text_but_never_binary_or_outsize_files() {
        let root = temp_test_dir("content-bounded");
        fs::write(root.join("notiz.txt"), "Ein wichtiger geheimer Hinweis.").expect("write text");
        fs::write(root.join("bild.png"), b"geheimer\0binary").expect("write binary");
        fs::write(
            root.join("lang.txt"),
            vec![b'a'; (MAX_TEXT_BYTES + 1) as usize],
        )
        .expect("write oversized");
        let cancelled = AtomicBool::new(false);
        let mut matches = Vec::new();
        let outcome = scan_directory(
            root.clone(),
            ScanFilters {
                tokens: &normalize_query("geheimer"),
                match_mode: MatchMode::All,
                file_types: &HashSet::new(),
                search_contents: true,
                builtin_preset: None,
            },
            10,
            100,
            &cancelled,
            |event| {
                if let ScanEvent::Batch { items, .. } = event {
                    matches.extend(items.into_iter().map(|item| item.display_name));
                }
            },
        );
        assert_eq!(outcome.result_count, 1);
        assert_eq!(matches, vec!["notiz.txt"]);
        assert!(bounded_utf8_text(&root.join("lang.txt")).is_err());
        assert!(bounded_utf8_text(&root.join("bild.png")).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn progress_is_independent_from_match_outcome() {
        assert!(!should_emit_progress(249, 0));
        assert!(should_emit_progress(250, 0));
        assert!(should_emit_progress(500, 250));
        assert!(!should_emit_progress(499, 250));
    }

    #[test]
    fn search_registry_rejects_duplicate_and_excess_sessions() {
        let mut sessions = HashMap::new();
        for index in 0..MAX_ACTIVE_SEARCHES {
            register_search_session(
                &mut sessions,
                format!("session-{index}"),
                Arc::new(AtomicBool::new(false)),
            )
            .expect("session within limit");
        }

        assert!(register_search_session(
            &mut sessions,
            "session-0".into(),
            Arc::new(AtomicBool::new(false)),
        )
        .is_err());
        assert!(register_search_session(
            &mut sessions,
            "session-over-limit".into(),
            Arc::new(AtomicBool::new(false)),
        )
        .is_err());
        assert_eq!(sessions.len(), MAX_ACTIVE_SEARCHES);
    }

    #[test]
    fn canonical_child_accepts_real_child_and_rejects_outside_file() {
        let root = temp_test_dir("canonical-root");
        let inside = root.join("inside.txt");
        fs::write(&inside, b"ok").expect("write inside");

        let outside_dir = temp_test_dir("canonical-outside");
        let outside = outside_dir.join("outside.txt");
        fs::write(&outside, b"no").expect("write outside");

        assert_eq!(
            canonical_child(&root, &inside).expect("inside allowed"),
            inside.canonicalize().expect("canonical inside")
        );
        assert!(canonical_child(&root, &outside).is_err());

        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(outside_dir);
    }

    #[cfg(unix)]
    #[test]
    fn canonical_child_rejects_symlink_escape() {
        use std::os::unix::fs::symlink;

        let root = temp_test_dir("symlink-root");
        let outside_dir = temp_test_dir("symlink-outside");
        let outside = outside_dir.join("secret.txt");
        fs::write(&outside, b"secret").expect("write outside");
        let link = root.join("escape.txt");
        symlink(&outside, &link).expect("create symlink");

        assert!(canonical_child(&root, &link).is_err());

        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(outside_dir);
    }

    #[cfg(unix)]
    #[test]
    fn validated_allowed_file_rejects_symlink_inside_approved_root() {
        use std::os::unix::fs::symlink;

        let root = temp_test_dir("approved-file-symlink");
        let original = root.join("original.txt");
        fs::write(&original, b"Original bleibt erhalten").expect("create original");
        let link = root.join("selected.txt");
        symlink(&original, &link).expect("create internal symlink");

        let allowed = super::AllowedRoots::default();
        allowed
            .0
            .lock()
            .expect("root registry")
            .insert(root.canonicalize().expect("root"));
        let root_key = encode_path(&root);
        assert_eq!(
            super::validated_allowed_file(&allowed, &root_key, &encode_path(&original))
                .expect("regular file is permitted"),
            original
        );
        assert!(
            super::validated_allowed_file(&allowed, &root_key, &encode_path(&link)).is_err(),
            "an internal symlink must not silently select its target"
        );
        assert_eq!(
            fs::read(&original).expect("original unchanged"),
            b"Original bleibt erhalten"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn export_rejects_oversized_total_payload_before_allocation() {
        let line = "x".repeat(32_000);
        let count = (MAX_EXPORT_TOTAL_BYTES / (line.len() + 1)) + 2;
        let lines = vec![line; count];
        assert!(validate_export_lines(&lines).is_err());
    }

    #[test]
    fn export_accepts_reasonable_payload() {
        let lines = vec!["a\tb\t1".to_string(), "c\td\t2".to_string()];
        assert_eq!(validate_export_lines(&lines).expect("valid export"), 12);
    }
    #[test]
    fn export_creates_new_file_but_never_overwrites_existing_content() {
        let dir = temp_test_dir("export-no-overwrite");
        let target = dir.join("treffer.txt");

        write_new_export(&target, "erste Liste").expect("new export succeeds");
        assert_eq!(
            fs::read_to_string(&target).expect("read export"),
            "erste Liste"
        );

        let error =
            write_new_export(&target, "zweite Liste").expect_err("existing export must fail");
        assert!(error.contains("nicht überschrieben"));
        assert_eq!(
            fs::read_to_string(&target).expect("read original"),
            "erste Liste"
        );

        fs::remove_dir_all(dir).expect("clean test directory");
    }

    #[cfg(unix)]
    #[test]
    fn export_rejects_symlink_without_changing_its_target() {
        use std::os::unix::fs::symlink;

        let dir = temp_test_dir("export-symlink");
        let original = dir.join("original.txt");
        let link = dir.join("treffer.txt");
        fs::write(&original, "Unverändert").expect("create original");
        symlink(&original, &link).expect("create link");

        assert!(write_new_export(&link, "Neue Liste").is_err());
        assert_eq!(
            fs::read_to_string(&original).expect("read original"),
            "Unverändert"
        );

        fs::remove_dir_all(dir).expect("clean test directory");
    }
}
