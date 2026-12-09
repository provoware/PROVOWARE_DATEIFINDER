import "./styles.css";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { LazyStore } from "@tauri-apps/plugin-store";
import { addFindingsBatch, createFindingsStats, detachedFindingsSummary, insightGroups, type InsightMode } from "./findings-insights";
import { formatDate, formatResultRowDate } from "./date-format";
import { MAX_PRESETS, isSearchQueryWithinTokenLimit, isTheme, isValidPresetContent, normalizeZoom, parsePresets, presetNameKey, type SearchPreset, type Theme } from "./preferences";
import { isSearchQueryWithinByteLimit } from "./search-query";
import { validActionName } from "./file-action-names";
import { formatExportLine } from "./export-lines";
import { toggleAllResults } from "./result-selection";
import { isFolderCountSort, mergeSortedResults, sortResults, type SortMode } from "./result-sort";
import { startResourceMonitor, type ResourceSample } from "./resource-monitor";
import { installWindowResize, type ResizeDirection } from "./window-resize";
import { installPreviewSplitter } from "./preview-splitter";
import { createResultWindowState } from "./result-window-state";
import { readResultWindowPage } from "./result-window-page";
import { filterChartRows, parseSessionChartFilter, projectFolderSummary, type DetachedFolderSummary } from "./result-insight-filter";
import { resolveResultWindowSelection } from "./result-window-selection";
import { detachedActionAvailability, resolveDetachedAction, type DetachedActionContext } from "./result-window-action";

type MatchMode = "all" | "any";
type FileKind = "image" | "document" | "audio" | "text";
const builtinPresets = {
  "camera-photos": "Kamerafotos", "all-images": "Alle Bilder", pdf: "Nur PDF",
  audio: "Alle Audiodateien", documents: "Alle Dokumente",
  "large-files": "Ab 100 MB", "recently-modified": "Geändert: letzte 7 Tage",
  "long-unchanged": "Unverändert: ab 365 Tagen",
} as const;
type BuiltinPreset = keyof typeof builtinPresets;
let activeBuiltinPreset: BuiltinPreset | null = null;

interface PlatformCapabilities {
  platform: string;
  canPickFolder: boolean;
  canOpenFile: boolean;
  canRevealFile: boolean;
  canSearchRecursively: boolean;
  supportsPickedFiles: boolean;
}

interface FileEntry {
  id: string;
  displayName: string;
  path: string;
  pathKey: string;
  fileIdentity?: string | null;
  extension: string;
  sizeBytes: number;
  modifiedAt: number | null;
  createdAt?: number | null;
  ownerUid?: number | null;
  folderPath?: string;
  folderKey?: string;
  kind: string;
}

interface SearchRequest {
  sessionId: string;
  rootPathKey: string;
  query: string;
  builtinPreset?: BuiltinPreset;
  matchMode: MatchMode;
  fileTypes: FileKind[];
  searchContents: boolean;
  batchSize: number;
  maxResults: number;
}

interface PickedRoot {
  path: string;
  pathKey: string;
}

interface SearchBatchPayload {
  sessionId: string;
  items: FileEntry[];
  scannedCount: number;
}

interface SearchProgressPayload {
  sessionId: string;
  scannedCount: number;
}

interface SearchFinishedPayload {
  sessionId: string;
  scannedCount: number;
  resultCount: number;
  skippedCount: number;
  durationMs: number;
  limitReached: boolean;
}

interface SearchCancelledPayload {
  sessionId: string;
}

type FileActionKind = "copy" | "move" | "zip" | "trash";

interface FileActionRequest {
  sessionId: string;
  rootPathKey: string;
  pathKeys: string[];
  expectedIdentities: (string | null)[];
  action: FileActionKind;
  newFolderName: string | null;
  archiveName: string | null;
}

interface FileActionResult {
  completed: number;
  destination: string;
  recoveryAvailable?: boolean;
}

interface FileActionProgress {
  sessionId: string;
  completed: number;
  total: number;
  bytesCompleted: number;
  bytesTotal: number;
  bytesPerSecond: number;
  phase: string;
}

interface AppState {
  query: string;
  matchMode: MatchMode;
  fileTypes: Set<FileKind>;
  searchContents: boolean;
  sourcePath: string | null;
  sourcePathKey: string | null;
  sourceLabel: string;
  lastSearchStatus: "not-started" | "finished" | "cancelled" | "failed";
  results: FileEntry[];
  selectedIds: Set<string>;
  previewId: string | null;
  sort: SortMode;
  searching: boolean;
  fileActionBusy: boolean;
  activeSessionId: string | null;
  scannedCount: number;
  elapsedMs: number;
  searchStartedAt: number | null;
  skippedCount: number;
  limitReached: boolean;
  theme: Theme;
  platform: PlatformCapabilities;
}

const initialState: AppState = {
  query: "",
  matchMode: "all",
  fileTypes: new Set<FileKind>(),
  searchContents: false,
  sourcePath: null,
  sourcePathKey: null,
  sourceLabel: "Ordner wählen",
  lastSearchStatus: "not-started",
  results: [],
  selectedIds: new Set(),
  previewId: null,
  sort: "name-asc",
  searching: false,
  fileActionBusy: false,
  activeSessionId: null,
  scannedCount: 0,
  elapsedMs: 0,
  searchStartedAt: null,
  skippedCount: 0,
  limitReached: false,
  theme: "cyan",
  platform: {
    platform: "unknown",
    canPickFolder: false,
    canOpenFile: false,
    canRevealFile: false,
    canSearchRecursively: false,
    supportsPickedFiles: false,
  },
};

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "–";
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = "B";
  for (const candidate of units) {
    value /= 1024;
    unit = candidate;
    if (value < 1024) break;
  }
  const digits = value >= 10 ? 1 : 2;
  return `${value.toLocaleString("de-DE", { maximumFractionDigits: digits })} ${unit}`;
}


const settings = new LazyStore("settings.json");

interface SearchListeners {
  onBatch(payload: SearchBatchPayload): void;
  onProgress(payload: SearchProgressPayload): void;
  onFinished(payload: SearchFinishedPayload): void;
  onCancelled(payload: SearchCancelledPayload): void;
}

interface BrowserTestAdapter {
  openResultsWindow(): Promise<void>;
  getPlatformCapabilities(): Promise<PlatformCapabilities>;
  processResources(): Promise<ResourceSample>;
  resourceWindowVisible(): Promise<boolean>;
  startResizeDragging(direction: ResizeDirection): Promise<void>;
  pickDirectory(): Promise<PickedRoot | null>;
  startSearch(request: SearchRequest): Promise<void>;
  cancelSearch(sessionId: string): Promise<void>;
  listenSearchEvents(listeners: SearchListeners): Promise<UnlistenFn[]>;
  inspectSavedRoot(path: string): Promise<boolean>;
  restoreSavedRoot(path: string): Promise<PickedRoot>;
  previewText(rootPathKey: string, pathKey: string): Promise<string>;
  previewImage(rootPathKey: string, pathKey: string): Promise<ArrayBuffer>;
  previewMedia(rootPathKey: string, pathKey: string): Promise<ArrayBuffer>;
  importSearchPresets(): Promise<string | null>;
  exportSearchPresets(contents: string): Promise<boolean>;
  executeFileAction(request: FileActionRequest): Promise<FileActionResult | null>;
  cancelFileAction(sessionId: string): Promise<void>;
  listenFileActionProgress(listener: (payload: FileActionProgress) => void): Promise<UnlistenFn>;
  appendQuickNote(note: string, createdAt: string): Promise<string>;
}

declare global {
  interface Window {
    __DATEIFINDER_TEST_ADAPTER__?: Partial<BrowserTestAdapter>;
  }
}

const browserTestAdapter = import.meta.env.MODE === "test" ? window.__DATEIFINDER_TEST_ADAPTER__ : undefined;
let searchEventsAvailable = false;

async function getPlatformCapabilities(): Promise<PlatformCapabilities> {
  if (browserTestAdapter?.getPlatformCapabilities) return browserTestAdapter.getPlatformCapabilities();
  return invoke<PlatformCapabilities>("platform_capabilities");
}

async function pickDirectory(): Promise<PickedRoot | null> {
  if (browserTestAdapter?.pickDirectory) return browserTestAdapter.pickDirectory();
  return invoke<PickedRoot | null>("pick_search_root");
}

async function inspectSavedRoot(path: string): Promise<boolean> {
  if (browserTestAdapter?.inspectSavedRoot) return browserTestAdapter.inspectSavedRoot(path);
  return invoke<boolean>("inspect_saved_root", { path });
}

async function restoreSavedRoot(path: string): Promise<PickedRoot> {
  if (browserTestAdapter?.restoreSavedRoot) return browserTestAdapter.restoreSavedRoot(path);
  return invoke<PickedRoot>("restore_saved_root", { path });
}

async function previewText(rootPathKey: string, pathKey: string): Promise<string> {
  if (browserTestAdapter?.previewText) return browserTestAdapter.previewText(rootPathKey, pathKey);
  return invoke<string>("preview_text", { rootPathKey, pathKey });
}

async function previewImage(rootPathKey: string, pathKey: string): Promise<ArrayBuffer> {
  if (browserTestAdapter?.previewImage) return browserTestAdapter.previewImage(rootPathKey, pathKey);
  return invoke<ArrayBuffer>("preview_image", { rootPathKey, pathKey });
}

async function previewMedia(rootPathKey: string, pathKey: string): Promise<ArrayBuffer> {
  if (browserTestAdapter?.previewMedia) return browserTestAdapter.previewMedia(rootPathKey, pathKey);
  return invoke<ArrayBuffer>("preview_media", { rootPathKey, pathKey });
}

async function importSearchPresets(): Promise<string | null> {
  if (browserTestAdapter?.importSearchPresets) return browserTestAdapter.importSearchPresets();
  return invoke<string | null>("import_search_presets");
}

async function exportSearchPresets(contents: string): Promise<boolean> {
  if (browserTestAdapter?.exportSearchPresets) return browserTestAdapter.exportSearchPresets(contents);
  return invoke<boolean>("export_search_presets", { contents });
}

async function startSearch(request: SearchRequest): Promise<void> {
  if (browserTestAdapter?.startSearch) return browserTestAdapter.startSearch(request);
  await invoke("start_search", { request });
}

async function cancelSearch(sessionId: string): Promise<void> {
  if (browserTestAdapter?.cancelSearch) return browserTestAdapter.cancelSearch(sessionId);
  await invoke("cancel_search", { sessionId });
}

async function executeFileAction(request: FileActionRequest): Promise<FileActionResult | null> {
  if (browserTestAdapter?.executeFileAction) return browserTestAdapter.executeFileAction(request);
  return invoke<FileActionResult | null>("execute_file_action", { request });
}

async function cancelFileAction(sessionId: string): Promise<void> {
  if (browserTestAdapter?.cancelFileAction) return browserTestAdapter.cancelFileAction(sessionId);
  await invoke("cancel_file_action", { sessionId });
}

async function listenFileActionProgress(listener: (payload: FileActionProgress) => void): Promise<UnlistenFn> {
  if (browserTestAdapter?.listenFileActionProgress) return browserTestAdapter.listenFileActionProgress(listener);
  return listen<FileActionProgress>("file-action-progress", ({ payload }) => listener(payload), { target: { kind: "WebviewWindow", label: "main" } });
}

async function openFile(rootPathKey: string, pathKey: string): Promise<void> {
  await invoke("open_file", { rootPathKey, pathKey });
}

async function revealFile(rootPathKey: string, pathKey: string): Promise<void> {
  await invoke("reveal_file", { rootPathKey, pathKey });
}

async function exportResults(lines: string[]): Promise<boolean> {
  return invoke<boolean>("export_results", { lines });
}

async function appendQuickNote(note: string, createdAt: string): Promise<string> {
  if (browserTestAdapter?.appendQuickNote) return browserTestAdapter.appendQuickNote(note, createdAt);
  return invoke<string>("append_quick_note", { note, createdAt });
}

async function loadTheme(): Promise<Theme | null> {
  const value = await settings.get<unknown>("theme");
  return isTheme(value) ? value : null;
}

async function saveTheme(theme: Theme): Promise<void> {
  await settings.set("theme", theme);
  await settings.save();
}

async function loadMatchMode(): Promise<MatchMode | null> {
  const value = await settings.get<string>("matchMode");
  return value === "all" || value === "any" ? value : null;
}

async function saveMatchMode(mode: MatchMode): Promise<void> {
  await settings.set("matchMode", mode);
  await settings.save();
}

async function listenSearchEvents(listeners: SearchListeners): Promise<UnlistenFn[]> {
  if (browserTestAdapter?.listenSearchEvents) return browserTestAdapter.listenSearchEvents(listeners);
  return Promise.all([
    listen<SearchBatchPayload>("search-batch", ({ payload }) => listeners.onBatch(payload), { target: { kind: "WebviewWindow", label: "main" } }),
    listen<SearchProgressPayload>("search-progress", ({ payload }) => listeners.onProgress(payload), { target: { kind: "WebviewWindow", label: "main" } }),
    listen<SearchFinishedPayload>("search-finished", ({ payload }) => listeners.onFinished(payload), { target: { kind: "WebviewWindow", label: "main" } }),
    listen<SearchCancelledPayload>("search-cancelled", ({ payload }) => listeners.onCancelled(payload), { target: { kind: "WebviewWindow", label: "main" } }),
  ]);
}

async function minimizeWindow(): Promise<void> {
  await getCurrentWindow().minimize();
}

async function toggleMaximizeWindow(): Promise<void> {
  await getCurrentWindow().toggleMaximize();
}

async function closeWindow(): Promise<void> {
  await getCurrentWindow().close();
}

const state: AppState = structuredClone(initialState);
state.selectedIds = new Set<string>();
state.fileTypes = new Set<FileKind>();

// A detached view reads the main state, never a cloned full result list.
const resultWindowState = createResultWindowState(() => ({
  rows: state.results, selectedIds: state.selectedIds, previewId: state.previewId,
  searching: state.searching, limitReached: state.limitReached,
}), () => crypto.randomUUID());

const SEARCH_RESULT_LIMIT = 20_000;
const VIRTUAL_OVERSCAN_ROWS = 8;
const DEFAULT_RESULT_ROW_HEIGHT = 40;
let resultRenderScheduled = false;
let virtualRenderScheduled = false;
let progressTimer: number | null = null;
let liveStatisticsEnabled = false;
let resourceMonitor: ReturnType<typeof startResourceMonitor> | null = null;
let findingsStats = createFindingsStats();
let folderSummaryCache: { session: string; revision: number; summary: DetachedFolderSummary | null } | null = null;
let insightsMode: InsightMode = "type";
let insightsOpen = false;
let searchPresets: SearchPreset[] = [];
let currentZoom = 1;
let lastPreviewRequest = "";
let previewGeneration = 0;
let imageUrl: string | null = null;
let imageFailure: { caption: string; detail: string } | null = null;
let imageWorking = false;
let pendingImage: { root: string; path: string; mime: string; generation: number } | null = null;
let previewZoom = 100;
const MAX_MEDIA_BYTES = 16 * 1024 * 1024;
const mediaTypes: Readonly<Record<string, string>> = {
  mp3: "audio/mpeg", wav: "audio/wav", flac: "audio/flac", ogg: "audio/ogg",
  m4a: "audio/mp4", aac: "audio/aac", mp4: "video/mp4", webm: "video/webm",
  ogv: "video/ogg", mov: "video/quicktime", mkv: "video/x-matroska",
};
let mediaUrl: string | null = null;
let mediaWorking = false;
let pendingMedia: { root: string; path: string; mime: string; generation: number } | null = null;
let selectedAction: FileActionKind = "copy";
let actionTarget: { root: string; files: FileEntry[]; previewOnly: boolean } | null = null;
let activeFileActionSession: string | null = null;
let recoveryTarget: { root: string; sessionId: string } | null = null;

function byId<T extends HTMLElement>(id: string): T {
  const node = document.getElementById(id);
  if (!node) throw new Error(`Missing required element #${id}`);
  return node as T;
}

const ui = {
  form: byId<HTMLFormElement>("search-form"),
  quickNoteForm: byId<HTMLFormElement>("quick-note-form"),
  quickNoteInput: byId<HTMLInputElement>("quick-note-input"),
  quickNoteSave: byId<HTMLButtonElement>("quick-note-save"),
  quickNoteStatus: byId<HTMLElement>("quick-note-status"),
  toggleSelectAll: byId<HTMLButtonElement>("toggle-select-all"),
  selectedTotal: byId<HTMLElement>("selected-total"),
  query: byId<HTMLInputElement>("query-input"),
  matchMode: byId<HTMLSelectElement>("match-mode-select"),
  searchScopeNote: byId<HTMLElement>("search-scope-note"),
  fileTypeButtons: [...document.querySelectorAll<HTMLButtonElement>("[data-file-type]")],
  sourceLabel: byId<HTMLElement>("source-label"),
  sourceNav: byId<HTMLButtonElement>("choose-source-nav"),
  mobileSource: byId<HTMLButtonElement>("mobile-source-button"),
  results: byId<HTMLElement>("results-list"),
  resultCount: byId<HTMLElement>("result-count"),
  resultLimitNotice: byId<HTMLElement>("result-limit-notice"),
  fileActionToolbar: byId<HTMLElement>("file-action-toolbar"),
  fileActionCount: byId<HTMLElement>("file-action-count"),
  actionCopy: byId<HTMLButtonElement>("action-copy"),
  actionMove: byId<HTMLButtonElement>("action-move"),
  actionZip: byId<HTMLButtonElement>("action-zip"),
  fileActionDialog: byId<HTMLDialogElement>("file-action-dialog"),
  fileActionTitle: byId<HTMLElement>("file-action-title"),
  fileActionDescription: byId<HTMLElement>("file-action-description"),
  fileActionSummary: byId<HTMLElement>("file-action-summary"),
  fileActionCreateFolder: byId<HTMLInputElement>("file-action-create-folder"),
  fileActionCreateFolderLabel: byId<HTMLElement>("file-action-create-folder-label"),
  fileActionSafety: byId<HTMLElement>("file-action-safety"),
  fileActionFolderLabel: byId<HTMLElement>("file-action-folder-label"),
  fileActionFolderName: byId<HTMLInputElement>("file-action-folder-name"),
  fileActionArchiveLabel: byId<HTMLElement>("file-action-archive-label"),
  fileActionArchiveName: byId<HTMLInputElement>("file-action-archive-name"),
  fileActionProgress: byId<HTMLElement>("file-action-progress"),
  fileActionProgressBar: byId<HTMLElement>("file-action-progress-bar"),
  fileActionByteDetail: byId<HTMLElement>("file-action-byte-detail"),
  fileActionFeedback: byId<HTMLElement>("file-action-feedback"),
  fileActionStart: byId<HTMLButtonElement>("file-action-start"),
  fileActionCancel: byId<HTMLButtonElement>("file-action-cancel"),
  fileActionRecover: byId<HTMLButtonElement>("file-action-recover"),
  insightsToggle: byId<HTMLButtonElement>("insights-toggle"),
  openResultsWindow: byId<HTMLButtonElement>("open-results-window"),
  insightsPanel: byId<HTMLElement>("insights-panel"),
  insightsMode: byId<HTMLSelectElement>("insights-mode"),
  insightsTotal: byId<HTMLElement>("insights-total"),
  insightsChart: byId<HTMLElement>("insights-chart"),
  insightsLegend: byId<HTMLElement>("insights-legend"),
  empty: byId<HTMLElement>("empty-state"),
  emptyTitle: byId<HTMLElement>("empty-title"),
  emptyDetail: byId<HTMLElement>("empty-detail"),
  emptyAction: byId<HTMLButtonElement>("empty-action"),
  statusTitle: byId<HTMLElement>("status-title"),
  statusDetail: byId<HTMLElement>("status-detail"),
  statusIcon: byId<HTMLElement>("status-icon"),
  statusProgress: byId<HTMLElement>("status-progress"),
  statusAnnouncer: byId<HTMLElement>("status-announcer"),
  metricScanned: byId<HTMLElement>("metric-scanned"),
  metricFound: byId<HTMLElement>("metric-found"),
  metricElapsed: byId<HTMLElement>("metric-elapsed"),
  metricSpeed: byId<HTMLElement>("metric-speed"),
  metricFilter: byId<HTMLElement>("metric-filter"),
  selectionSummary: byId<HTMLElement>("selection-summary"),
  cancel: byId<HTMLButtonElement>("cancel-search"),
  open: byId<HTMLButtonElement>("open-selected"),
  reveal: byId<HTMLButtonElement>("reveal-selected"),
  export: byId<HTMLButtonElement>("export-results"),
  sort: byId<HTMLSelectElement>("sort-select"),
  theme: byId<HTMLSelectElement>("theme-select"),
  settingsDialog: byId<HTMLDialogElement>("settings-dialog"),
  settingsTheme: byId<HTMLSelectElement>("settings-theme-select"),
  settingsMatch: byId<HTMLSelectElement>("settings-match-select"),
  settingsZoom: byId<HTMLSelectElement>("settings-zoom"),
  settingsContentSearch: byId<HTMLInputElement>("settings-content-search"),
  settingsLiveStatistics: byId<HTMLInputElement>("settings-live-statistics"),
  presetsQuick: byId<HTMLButtonElement>("presets-quick"),
  presetName: byId<HTMLInputElement>("preset-name"),
  presetSelect: byId<HTMLSelectElement>("preset-select"),
  presetSave: byId<HTMLButtonElement>("preset-save"),
  presetLoad: byId<HTMLButtonElement>("preset-load"),
  presetDelete: byId<HTMLButtonElement>("preset-delete"),
  presetImport: byId<HTMLButtonElement>("preset-import"),
  presetExport: byId<HTMLButtonElement>("preset-export"),
  presetFeedback: byId<HTMLElement>("preset-feedback"),
  returnDialog: byId<HTMLDialogElement>("return-dialog"),
  returnPath: byId<HTMLElement>("return-path"),
  returnDetail: byId<HTMLElement>("return-detail"),
  returnUse: byId<HTMLButtonElement>("return-use"),
  returnChange: byId<HTMLButtonElement>("return-change"),
  returnLater: byId<HTMLButtonElement>("return-later"),
  searchHelp: byId<HTMLDialogElement>("search-help-dialog"),
  previewName: byId<HTMLElement>("preview-name"),
  previewVisual: byId<HTMLElement>("preview-visual"),
  imagePreview: byId<HTMLImageElement>("image-preview"),
  imageScroll: byId<HTMLElement>("image-preview-scroll"),
  mediaPreview: byId<HTMLElement>("media-preview"),
  audioPreview: byId<HTMLAudioElement>("audio-preview"),
  videoPreview: byId<HTMLVideoElement>("video-preview"),
  videoScroll: byId<HTMLElement>("video-preview-scroll"),
  mediaStatus: byId<HTMLElement>("media-preview-status"),
  mediaOpen: byId<HTMLButtonElement>("media-preview-open"),
  textPreview: byId<HTMLElement>("text-preview"),
  previewSummary: byId<HTMLElement>("preview-summary"),
  previewPath: byId<HTMLElement>("preview-path"),
  copyPath: byId<HTMLButtonElement>("copy-path"),
  previewSize: byId<HTMLElement>("preview-size"),
  previewModified: byId<HTMLElement>("preview-modified"),
  previewCreated: byId<HTMLElement>("preview-created"),
  previewOwner: byId<HTMLElement>("preview-owner"),
  previewKind: byId<HTMLElement>("preview-kind"),
  previewActions: byId<HTMLElement>("preview-actions"),
  previewCopy: byId<HTMLButtonElement>("preview-copy"),
  previewMove: byId<HTMLButtonElement>("preview-move"),
  previewTrash: byId<HTMLButtonElement>("preview-trash"),
};

function setStatus(
  title: string,
  detail: string,
  tone: "ready" | "working" | "warning" | "error" = "ready",
  announce = true,
): void {
  ui.statusTitle.textContent = title;
  ui.statusDetail.textContent = detail;
  ui.statusIcon.textContent = tone === "error" || tone === "warning" ? "!" : tone === "working" ? "…" : "✓";
  ui.statusIcon.dataset.tone = tone;
  ui.statusIcon.closest(".status-block")?.setAttribute("data-tone", tone);
  ui.statusProgress.hidden = tone !== "working";
  ui.statusProgress.setAttribute("aria-valuetext", tone === "working" ? `${state.scannedCount} Einträge geprüft; Gesamtzahl unbekannt` : title);

  if (announce) {
    const message = `${title}. ${detail}`;
    if (ui.statusAnnouncer.textContent !== message) ui.statusAnnouncer.textContent = message;
  }
}

function formatDuration(durationMs: number): string {
  if (durationMs < 1_000) return `${durationMs} ms`;
  return `${(durationMs / 1_000).toLocaleString("de-DE", { maximumFractionDigits: 1 })} s`;
}

const kindLabels: Record<FileKind, string> = {
  image: "Bilder",
  document: "Dokumente",
  audio: "Audio",
  text: "Sonstige",
};

function showSavedPresets(): void {
  if (!ui.settingsDialog.open) ui.settingsDialog.showModal();
  ui.presetName.focus();
}

function renderPresets(selectedName?: string): void {
  const previous = selectedName ?? ui.presetSelect.value;
  ui.presetSelect.replaceChildren();
  const placeholder = new Option(searchPresets.length ? "Vorlage auswählen" : "Noch keine Vorlage", "");
  ui.presetSelect.add(placeholder);
  for (const preset of searchPresets) ui.presetSelect.add(new Option(preset.name, preset.name));
  ui.presetSelect.value = searchPresets.some((preset) => preset.name === previous) ? previous : "";
  ui.presetLoad.disabled = !ui.presetSelect.value || state.searching;
  ui.presetDelete.disabled = !ui.presetSelect.value;
  ui.presetExport.disabled = searchPresets.length === 0;
  ui.presetSave.disabled = state.searching;
  // Keep the reference empty layout; show quick access once a root is approved.
  ui.presetsQuick.hidden = !state.sourcePathKey && searchPresets.length === 0;
}

async function persistPresets(): Promise<void> {
  await settings.set("searchPresets", searchPresets);
  await settings.save();
}

function applyPreset(preset: SearchPreset): void {
  if (state.searching) return;
  ui.query.value = preset.query;
  state.query = preset.query;
  state.matchMode = preset.matchMode;
  state.fileTypes = new Set(preset.fileTypes);
  renderSearchOptions();
  renderMetrics();
  ui.settingsDialog.close();
  ui.query.focus();
  setStatus("Suchvorlage geladen", `„${preset.name}“ ist bereit. Zum Suchen auf „Suchen“ klicken.`);
}

async function changeZoom(value: number): Promise<void> {
  const next = normalizeZoom(value);
  if (next === currentZoom) return;
  try {
    if (browserTestAdapter) document.documentElement.style.zoom = String(next);
    else await getCurrentWebview().setZoom(next);
    currentZoom = next;
    ui.settingsZoom.value = String(next);
    scheduleVirtualRender();
  } catch (error) {
    ui.settingsZoom.value = String(currentZoom);
    setStatus("Zoom nicht verfügbar", safeMessage(error), "warning");
    return;
  }
  void settings.set("zoom", next).then(() => settings.save())
    .catch((error) => console.warn("Zoom konnte nicht dauerhaft gespeichert werden", error));
}

function renderSearchOptions(): void {
  ui.matchMode.value = state.matchMode;
  ui.matchMode.disabled = state.searching;
  ui.settingsMatch.value = state.matchMode;
  ui.settingsMatch.disabled = state.searching;
  ui.settingsTheme.value = state.theme;
  ui.settingsContentSearch.checked = state.searchContents;
  ui.settingsLiveStatistics.checked = liveStatisticsEnabled;
  ui.settingsContentSearch.disabled = state.searching;
  ui.searchScopeNote.textContent = state.searchContents
    ? "Dateinamen + Textdateien bis 256 KB"
    : "Dateinamen · Unterordner inklusive";
  for (const button of ui.fileTypeButtons) {
    const kind = button.dataset.fileType;
    const selected = kind === "all" ? state.fileTypes.size === 0 : state.fileTypes.has(kind as FileKind);
    button.setAttribute("aria-pressed", String(selected));
    button.disabled = state.searching;
  }
}

function renderMetrics(): void {
  ui.metricScanned.textContent = state.scannedCount.toLocaleString("de-DE");
  ui.metricFound.textContent = state.results.length.toLocaleString("de-DE");
  ui.metricElapsed.textContent = formatDuration(state.elapsedMs);
  ui.metricSpeed.textContent = state.elapsedMs >= 250
    ? Math.round(state.scannedCount / (state.elapsedMs / 1_000)).toLocaleString("de-DE")
    : "–";
  const types = [...state.fileTypes].map((kind) => kindLabels[kind]);
  ui.metricFilter.textContent = activeBuiltinPreset ? builtinPresets[activeBuiltinPreset] : types.length > 0 ? types.join(", ") : "Alle Typen";
  ui.metricFilter.title = `${ui.metricFilter.textContent} · ${state.matchMode === "all" ? "alle Wörter" : "mindestens ein Wort"}`;
  if (activeBuiltinPreset) ui.metricFilter.title = `Schnellvorlage: ${builtinPresets[activeBuiltinPreset]} · keine Inhaltssuche`;
  else if (state.searchContents) ui.metricFilter.title += " · Inhaltssuche aktiv (Text bis 256 KB)";
}

function setLiveStatistics(enabled: boolean): void {
  if (liveStatisticsEnabled === enabled) return;
  liveStatisticsEnabled = enabled;
  findingsStats = createFindingsStats();
  folderSummaryCache = null;
  insightsOpen = enabled && window.matchMedia("(min-width: 1200px)").matches;
  if (enabled) addFindingsBatch(findingsStats, state.results);
  else {
    ui.insightsChart.replaceChildren();
    ui.insightsLegend.replaceChildren();
    ui.insightsTotal.textContent = "0 Treffer";
    ui.insightsChart.setAttribute("aria-label", "Statistik deaktiviert");
  }
  resourceMonitor?.setEnabled(enabled);
  renderInsights();
  scheduleVirtualRender();
}

function renderInsights(): void {
  const hasFindings = liveStatisticsEnabled && findingsStats.total > 0;
  ui.insightsToggle.hidden = !hasFindings;
  ui.insightsToggle.setAttribute("aria-expanded", String(hasFindings && insightsOpen));
  ui.insightsPanel.hidden = !hasFindings || !insightsOpen;
  if (!hasFindings || !insightsOpen) return;

  ui.insightsMode.value = insightsMode;
  const prefix = state.searching ? "Zwischenstand" : state.limitReached ? "Begrenzt" : "Angezeigt";
  ui.insightsTotal.textContent = `${prefix}: ${findingsStats.total.toLocaleString("de-DE")} · ${formatBytes(findingsStats.totalBytes)}`;

  const groups = insightGroups(findingsStats, insightsMode);
  const segments: HTMLElement[] = [];
  const legend: HTMLLIElement[] = [];
  for (const group of groups) {
    const percent = (group.count / findingsStats.total) * 100;
    const description = `${group.label}: ${group.count.toLocaleString("de-DE")} (${percent.toLocaleString("de-DE", { maximumFractionDigits: 1 })} %)`;
    const segment = document.createElement("span");
    segment.className = "insights-chart-segment";
    segment.style.flex = `0 0 ${percent}%`;
    segment.style.backgroundColor = group.color;
    segment.title = description;
    segment.setAttribute("aria-hidden", "true");
    segments.push(segment);

    const item = document.createElement("li");
    const swatch = document.createElement("span");
    swatch.className = "insights-legend-swatch";
    swatch.style.backgroundColor = group.color;
    swatch.setAttribute("aria-hidden", "true");
    const label = document.createElement("span");
    label.textContent = `${group.label} `;
    const count = document.createElement("strong");
    count.textContent = group.count.toLocaleString("de-DE");
    item.append(swatch, label, count);
    item.title = description;
    legend.push(item);
  }
  ui.insightsChart.replaceChildren(...segments);
  ui.insightsChart.setAttribute("aria-label", `${findingsStats.total.toLocaleString("de-DE")} angezeigte Treffer: ${groups.map((group) => `${group.label} ${group.count}`).join(", ")}`);
  ui.insightsLegend.replaceChildren(...legend);
}

function stopProgressTimer(): void {
  if (progressTimer !== null) window.clearInterval(progressTimer);
  progressTimer = null;
  if (state.searchStartedAt !== null) state.elapsedMs = Date.now() - state.searchStartedAt;
  state.searchStartedAt = null;
}

function startProgressTimer(): void {
  stopProgressTimer();
  state.elapsedMs = 0;
  state.searchStartedAt = Date.now();
  progressTimer = window.setInterval(() => {
    if (state.searchStartedAt === null) return;
    state.elapsedMs = Date.now() - state.searchStartedAt;
    renderMetrics();
  }, 500);
}

function currentPreview(): FileEntry | null {
  if (!state.previewId) return null;
  return state.results.find((item) => item.id === state.previewId) ?? null;
}

function selectedFiles(): FileEntry[] {
  return state.results.filter((item) => state.selectedIds.has(item.id));
}

function clearImagePreview(): void {
  ui.imageScroll.hidden = true;
  ui.imagePreview.hidden = true;
  ui.imagePreview.onload = null;
  ui.imagePreview.onerror = null;
  ui.imagePreview.removeAttribute("src");
  if (imageUrl) URL.revokeObjectURL(imageUrl);
  imageUrl = null;
}

function setPreviewZoom(percent: number): void {
  previewZoom = Math.max(50, Math.min(300, percent));
  ui.imagePreview.style.width = `calc(${previewZoom}% - 16px)`;
  ui.imagePreview.style.height = `${previewZoom}%`;
  ui.textPreview.style.fontSize = `${11 * previewZoom / 100}px`;
  ui.videoPreview.style.width = `${previewZoom}%`;
  ui.videoPreview.style.height = `${previewZoom}%`;
  ui.imageScroll.title = ui.textPreview.title = ui.videoScroll.title =
    `Vorschau: ${previewZoom}% · Strg + Mausrad · Strg + 0 zurücksetzen`;
}

function clearMediaPreview(): void {
  pendingMedia = null;
  for (const player of [ui.audioPreview, ui.videoPreview]) {
    player.onerror = null;
    player.pause();
    player.hidden = true;
    if (player.hasAttribute("src")) {
      player.removeAttribute("src");
      player.load();
    }
  }
  if (mediaUrl) URL.revokeObjectURL(mediaUrl);
  mediaUrl = null;
  ui.videoScroll.hidden = true;
  ui.mediaPreview.hidden = true;
  ui.mediaStatus.textContent = "";
}

async function drainMediaPreview(): Promise<void> {
  if (mediaWorking) return;
  mediaWorking = true;
  try {
    while (pendingMedia) {
      const request = pendingMedia;
      pendingMedia = null;
      try {
        const bytes = await previewMedia(request.root, request.path);
        if (request.generation !== previewGeneration) continue;
        if (!(bytes instanceof ArrayBuffer) || !bytes.byteLength || bytes.byteLength > MAX_MEDIA_BYTES) {
          throw new Error("Ungültige oder zu große Mediendatei.");
        }
        const player = request.mime.startsWith("video/") ? ui.videoPreview : ui.audioPreview;
        const url = URL.createObjectURL(new Blob([bytes], { type: request.mime }));
        mediaUrl = url;
        player.onerror = () => {
          if (request.generation !== previewGeneration || mediaUrl !== url) return;
          clearMediaPreview();
          ui.mediaPreview.hidden = false;
          ui.mediaStatus.textContent = "Format oder Codec nicht abspielbar. Im Systemplayer öffnen.";
        };
        player.hidden = false;
        ui.videoScroll.hidden = player !== ui.videoPreview;
        ui.mediaStatus.textContent = "";
        player.src = url;
      } catch (error) {
        if (request.generation === previewGeneration) {
          ui.mediaStatus.textContent = "Vorschau nicht verfügbar: " + safeMessage(error);
        }
      }
    }
  } finally {
    mediaWorking = false;
  }
}

function changePreviewRequest(key: string): boolean {
  if (lastPreviewRequest === key) return false;
  lastPreviewRequest = key;
  previewGeneration += 1;
  pendingImage = null;
  imageFailure = null;
  clearImagePreview();
  clearMediaPreview();
  setPreviewZoom(100);
  return true;
}

function showImageFailure(caption: string, detail: string): void {
  imageFailure = { caption, detail };
  renderPreview();
}

async function drainImagePreview(): Promise<void> {
  if (imageWorking) return;
  imageWorking = true;
  try {
    while (pendingImage) {
      const request = pendingImage;
      pendingImage = null;
      try {
        const bytes = await previewImage(request.root, request.path);
        if (request.generation !== previewGeneration) continue;
        if (!(bytes instanceof ArrayBuffer) || bytes.byteLength === 0 || bytes.byteLength > 4 * 1024 * 1024) {
          throw new Error("Ungültige Bilddaten.");
        }
        const url = URL.createObjectURL(new Blob([bytes], { type: request.mime }));
        imageUrl = url;
        ui.imagePreview.onload = () => {
          if (request.generation !== previewGeneration || imageUrl !== url) return;
          ui.imagePreview.hidden = false;
          ui.imageScroll.hidden = false;
          ui.previewVisual.hidden = true;
        };
        ui.imagePreview.onerror = () => {
          if (request.generation !== previewGeneration || imageUrl !== url) return;
          clearImagePreview();
          showImageFailure("Bild nicht lesbar", "Bild nicht lesbar");
        };
        ui.imagePreview.src = url;
      } catch (error) {
        if (request.generation !== previewGeneration) continue;
        showImageFailure("Bildvorschau nicht verfügbar", safeMessage(error));
      }
    }
  } finally {
    imageWorking = false;
  }
}

function renderPreview(): void {
  const file = currentPreview();
  ui.previewActions.hidden = !file;
  const canAct = Boolean(file && state.sourcePathKey && state.platform.canPickFolder && !state.searching && !state.fileActionBusy);
  ui.previewCopy.disabled = !canAct;
  ui.previewMove.disabled = !canAct;
  ui.previewTrash.hidden = state.platform.platform !== "linux";
  ui.previewTrash.disabled = !canAct || !file?.fileIdentity;
  if (!file) {
    changePreviewRequest("");
    ui.previewVisual.hidden = false;
    ui.textPreview.hidden = true;
    ui.textPreview.textContent = "";
    ui.previewVisual.dataset.kind = "empty";
    ui.previewVisual.dataset.symbol = "⌕";
    ui.previewVisual.dataset.caption = "Datei auswählen";
    ui.previewName.textContent = "Keine Datei ausgewählt";
    ui.previewSummary.textContent = "Wähle einen Treffer aus, um Dateidetails zu sehen.";
    ui.previewPath.textContent = "–";
    ui.copyPath.hidden = true;
    ui.previewSize.textContent = "–";
    ui.previewModified.textContent = "–";
    ui.previewCreated.parentElement!.hidden = true;
    ui.previewOwner.parentElement!.hidden = true;
    ui.previewKind.textContent = "–";
    return;
  }

  const kindName = kindLabels[file.kind as FileKind] ?? "Datei";
  ui.previewVisual.dataset.kind = file.kind;
  ui.previewVisual.dataset.symbol = file.kind === "image" ? "▧"
    : file.kind === "audio" ? "♫"
      : (file.extension || "DAT").slice(0, 5).toUpperCase();
  ui.previewVisual.dataset.caption = kindName;
  ui.previewName.textContent = file.displayName;
  ui.previewSummary.textContent = `${kindName} · ${formatBytes(file.sizeBytes)}`;
  ui.previewPath.textContent = file.path;
  ui.copyPath.hidden = false;
  ui.previewSize.textContent = formatBytes(file.sizeBytes);
  ui.previewModified.textContent = formatDate(file.modifiedAt);
  ui.previewCreated.parentElement!.hidden = false;
  ui.previewOwner.parentElement!.hidden = false;
  ui.previewCreated.textContent = formatDate(file.createdAt ?? null);
  ui.previewOwner.textContent = file.ownerUid == null ? "Unbekannt" : `UID ${file.ownerUid}`;
  ui.previewKind.textContent = file.extension ? file.extension.toUpperCase() : file.kind;

  const previewable = new Set(["txt", "md", "csv", "json", "log", "ini", "toml", "yaml", "yml", "xml", "html", "htm", "css", "js", "ts", "py", "rs", "sh", "conf"])
    .has(file.extension.toLowerCase());
  const extension = file.extension.toLowerCase();
  const mediaMime = Object.hasOwn(mediaTypes, extension) ? mediaTypes[extension] : null;
  const imageMime = extension === "png" ? "image/png" : ["jpg", "jpeg"].includes(extension) ? "image/jpeg" : null;
  const rootKey = state.sourcePathKey;
  const requestKey = rootKey ? JSON.stringify([rootKey, file.pathKey, file.sizeBytes, file.modifiedAt, extension]) : "";
  const changed = changePreviewRequest(requestKey);
  ui.previewVisual.hidden = previewable || Boolean(mediaMime) || !ui.imagePreview.hidden;
  ui.textPreview.hidden = !previewable;
  if (imageFailure) {
    ui.previewVisual.dataset.caption = imageFailure.caption;
    ui.previewSummary.textContent += " · " + imageFailure.detail;
  }
  if (mediaMime && rootKey) {
    ui.mediaPreview.hidden = false;
    ui.mediaOpen.disabled = !state.platform.canOpenFile || state.fileActionBusy;
    if (changed) {
      if (file.sizeBytes > MAX_MEDIA_BYTES || file.sizeBytes <= 0) {
        ui.mediaStatus.textContent = "Interne Vorschau bis 16 MiB. Im Systemplayer öffnen.";
      } else {
        ui.mediaStatus.textContent = "Medienvorschau wird geladen …";
        pendingMedia = { root: rootKey, path: file.pathKey, mime: mediaMime, generation: previewGeneration };
        void drainMediaPreview();
      }
    }
  } else if (previewable && rootKey) {
    if (changed) {
      const generation = previewGeneration;
      ui.textPreview.textContent = "Textvorschau wird geladen …";
      void previewText(rootKey, file.pathKey).then((content) => {
        if (generation !== previewGeneration) return;
        ui.textPreview.textContent = content.length > 20_000
          ? content.slice(0, 20_000) + "\n\n… Vorschau auf 20.000 Zeichen gekürzt."
          : content || "Diese Datei ist leer.";
      }).catch((error) => {
        if (generation === previewGeneration) ui.textPreview.textContent = "Textvorschau nicht verfügbar: " + safeMessage(error);
      });
    }
  } else {
    ui.textPreview.textContent = "";
    if (imageMime && rootKey && changed) {
      pendingImage = { root: rootKey, path: file.pathKey, mime: imageMime, generation: previewGeneration };
      void drainImagePreview();
    }
  }
}

function renderEmptyState(): void {
  if (!state.sourcePathKey) {
    ui.emptyTitle.textContent = "Noch kein Suchort gewählt.";
    ui.emptyDetail.textContent = "Wähle zuerst einen Ordner aus, den du durchsuchen möchtest.";
    ui.emptyAction.textContent = "📁 Ordner wählen";
  } else if (state.lastSearchStatus === "finished") {
    ui.emptyTitle.textContent = "Keine passenden Dateien gefunden.";
    ui.emptyDetail.textContent = "Versuche andere Suchwörter oder lockere die Dateitypfilter.";
    ui.emptyAction.textContent = "⌕ Suchbegriff ändern";
  } else if (state.lastSearchStatus === "cancelled") {
    ui.emptyTitle.textContent = "Suche abgebrochen.";
    ui.emptyDetail.textContent = "Starte mit einem neuen Suchbegriff, wenn du weitersuchen möchtest.";
    ui.emptyAction.textContent = "⌕ Erneut suchen";
  } else if (state.lastSearchStatus === "failed") {
    ui.emptyTitle.textContent = "Suche konnte nicht abgeschlossen werden.";
    ui.emptyDetail.textContent = "Prüfe den Hinweis unten und versuche es erneut.";
    ui.emptyAction.textContent = "⌕ Suchbegriff prüfen";
  } else {
    ui.emptyTitle.textContent = "Suchort bereit: " + state.sourceLabel;
    ui.emptyDetail.textContent = "Gib oben einen oder mehrere Suchbegriffe ein und starte die Suche.";
    ui.emptyAction.textContent = "⌕ Suchbegriff eingeben";
  }
}

function resultRowHeight(): number {
  const configured = Number.parseFloat(getComputedStyle(ui.results).getPropertyValue("--result-row-height"));
  return Number.isFinite(configured) && configured > 0 ? configured : DEFAULT_RESULT_ROW_HEIGHT;
}

function visibleResultRange(): { start: number; end: number; rowHeight: number } {
  const rowHeight = resultRowHeight();
  const viewportRows = Math.max(1, Math.ceil(ui.results.clientHeight / rowHeight));
  const firstVisible = Math.floor(ui.results.scrollTop / rowHeight);
  const start = Math.max(0, firstVisible - VIRTUAL_OVERSCAN_ROWS);
  const end = Math.min(state.results.length, firstVisible + viewportRows + VIRTUAL_OVERSCAN_ROWS);
  return { start, end, rowHeight };
}

function focusResultAt(index: number): void {
  if (index < 0 || index >= state.results.length) return;
  const rowHeight = resultRowHeight();
  const top = index * rowHeight;
  const bottom = top + rowHeight;
  if (top < ui.results.scrollTop) ui.results.scrollTop = top;
  if (bottom > ui.results.scrollTop + ui.results.clientHeight) {
    ui.results.scrollTop = Math.max(0, bottom - ui.results.clientHeight);
  }
  renderVisibleResultRows();
  const targetId = state.results[index]?.id;
  const target = [...ui.results.querySelectorAll<HTMLButtonElement>(".result-row")]
    .find((row) => row.dataset.fileId === targetId);
  target?.focus({ preventScroll: true });
}

function renderVisibleResultRows(): void {
  const focusedRow = document.activeElement instanceof HTMLElement
    ? document.activeElement.closest<HTMLButtonElement>(".result-row")
    : null;
  const focusedFileId = focusedRow?.dataset.fileId ?? null;
  const { start, end, rowHeight } = visibleResultRange();
  const canvas = document.createElement("div");
  canvas.className = "results-virtual-canvas";
  canvas.style.height = `${state.results.length * rowHeight}px`;

  for (let index = start; index < end; index += 1) {
    const file = state.results[index];
    if (!file) continue;
    const row = document.createElement("button");
    row.type = "button";
    row.className = "result-row";
    row.dataset.kind = file.kind === "image" || file.kind === "document" || file.kind === "audio" || file.kind === "text"
      ? file.kind : "other";
    row.dataset.fileId = file.id;
    row.style.transform = `translateY(${index * rowHeight}px)`;
    row.setAttribute("aria-pressed", String(state.selectedIds.has(file.id)));
    if (state.previewId === file.id) row.setAttribute("aria-current", "true");
    row.setAttribute("aria-description", "Enter: Vorschau. Leertaste: Häkchen umschalten.");
    row.setAttribute("aria-label", `${file.displayName}, Treffer ${index + 1} von ${state.results.length}`);

    const checkbox = document.createElement("span");
    checkbox.className = "row-check";
    checkbox.title = "Häkchen für die Sammelauswahl umschalten";
    checkbox.textContent = state.selectedIds.has(file.id) ? "✓" : "";
    checkbox.setAttribute("aria-hidden", "true");

    const icon = document.createElement("span");
    icon.className = `file-icon file-${file.kind}`;
    icon.setAttribute("aria-hidden", "true");
    icon.textContent = file.kind === "image" ? "▧" : file.kind === "audio" ? "♫" : file.kind === "document" ? "PDF" : "txt";

    const name = document.createElement("span");
    name.className = "file-name";
    name.textContent = file.displayName;

    const path = document.createElement("span");
    path.className = "file-path";
    path.textContent = file.path;

    const size = document.createElement("span");
    size.className = "file-size";
    size.textContent = formatBytes(file.sizeBytes);

    const date = document.createElement("span");
    date.className = "file-date";
    date.textContent = formatResultRowDate(file.modifiedAt);

    row.append(checkbox, icon, name, path, size, date);
    const toggleChecked = () => {
      if (state.fileActionBusy) return;
      if (state.selectedIds.has(file.id)) state.selectedIds.delete(file.id);
      else state.selectedIds.add(file.id);
    };
    row.addEventListener("click", (event) => {
      if (event.target instanceof Node && checkbox.contains(event.target)) toggleChecked();
      state.previewId = file.id;
      render();
    });
    row.addEventListener("keydown", (event) => {
      if (event.key === " ") {
        event.preventDefault();
        if (event.repeat) return;
        toggleChecked();
        state.previewId = file.id;
        render();
        return;
      }
      const targetIndex = event.key === "ArrowDown"
        ? index + 1
        : event.key === "ArrowUp"
          ? index - 1
          : event.key === "Home"
            ? 0
            : event.key === "End"
              ? state.results.length - 1
              : null;
      if (targetIndex === null) return;
      event.preventDefault();
      state.previewId = state.results[targetIndex]?.id ?? state.previewId;
      resultWindowState.invalidate();
      focusResultAt(targetIndex);
      renderPreview();
    });

    canvas.append(row);
  }

  ui.results.replaceChildren(canvas);
  if (focusedFileId) {
    const replacementRow = [...ui.results.querySelectorAll<HTMLButtonElement>(".result-row")]
      .find((row) => row.dataset.fileId === focusedFileId);
    replacementRow?.focus({ preventScroll: true });
  }
}

let openingResultsWindow = false;

function canOpenResultsWindow(): boolean {
  return ["linux", "windows", "macos"].includes(state.platform.platform.toLowerCase())
    && (!browserTestAdapter || Boolean(browserTestAdapter.openResultsWindow))
    && state.results.length > 0;
}

function renderResultsWindowButton(): void {
  const available = canOpenResultsWindow();
  ui.openResultsWindow.hidden = !available;
  ui.openResultsWindow.disabled = !available || openingResultsWindow;
}

async function openDetachedResults(): Promise<void> {
  if (!canOpenResultsWindow() || openingResultsWindow) return;
  openingResultsWindow = true;
  renderResultsWindowButton();
  try {
    if (browserTestAdapter?.openResultsWindow) await browserTestAdapter.openResultsWindow();
    else await invoke("open_results_window");
  } catch (error) {
    setStatus("Trefferfenster nicht geöffnet", safeMessage(error), "warning");
  } finally {
    openingResultsWindow = false;
    renderResultsWindowButton();
  }
}

function renderResults(): void {
  renderResultsWindowButton();

  // Synchronous selection/sort/action changes are published at render.
  resultWindowState.invalidate();
  const limitSuffix = state.limitReached ? " · begrenzt" : "";
  ui.resultCount.textContent = `(${state.results.length} ${state.results.length === 1 ? "Datei" : "Dateien"}${limitSuffix})`;
  renderVisibleResultRows();

  ui.results.setAttribute("aria-busy", String(state.searching));
  ui.resultLimitNotice.hidden = !state.limitReached;
  ui.empty.hidden = state.results.length > 0 || state.searching;
  renderEmptyState();
  const selected = selectedFiles();
  const allSelected = state.results.length > 0 && selected.length === state.results.length;
  ui.toggleSelectAll.disabled = state.results.length === 0 || state.fileActionBusy;
  ui.toggleSelectAll.setAttribute("aria-pressed", String(allSelected));
  ui.toggleSelectAll.textContent = allSelected ? "☐ Alle abwählen" : "☑ Alle auswählen";
  ui.selectedTotal.textContent = `${selected.length.toLocaleString("de-DE")} von ${state.results.length.toLocaleString("de-DE")} ausgewählt`;
  const canAct = selected.length > 0 && !state.searching && !state.fileActionBusy && Boolean(state.sourcePathKey)
    && selected.length <= 100 && state.platform.canPickFolder;
  ui.fileActionToolbar.hidden = selected.length === 0;
  ui.fileActionCount.textContent = `${selected.length.toLocaleString("de-DE")} ausgewählt`;
  for (const button of [ui.actionCopy, ui.actionMove, ui.actionZip]) {
    button.disabled = !canAct;
    button.title = selected.length > 100 ? "Pro Aktion sind höchstens 100 Dateien erlaubt." : "";
  }
  const selectionText = selected.length === 0
    ? "Keine Datei ausgewählt."
    : selected.length === 1
      ? "1 Datei ausgewählt."
      : `${selected.length} Dateien ausgewählt.${selected.length > 10 ? " Beim Öffnen werden die ersten 10 verwendet." : ""}`;
  if (ui.selectionSummary.textContent !== selectionText) ui.selectionSummary.textContent = selectionText;

  ui.open.disabled = selected.length === 0 || !state.platform.canOpenFile;
  ui.open.textContent = selected.length > 10 ? "📂 Erste 10 öffnen" : selected.length === 1 ? "📂 Datei öffnen" : "📂 Ausgewählte öffnen";
  ui.open.title = selected.length > 10 ? `${selected.length} Dateien ausgewählt; geöffnet werden höchstens 10.` : "";
  ui.reveal.disabled = selected.length !== 1 || !state.platform.canRevealFile;
  ui.export.disabled = state.results.length === 0;
  ui.export.title = state.limitReached ? "Die gespeicherte Liste ist unvollständig, weil die Treffergrenze erreicht wurde." : "";
  renderPreview();
  renderMetrics();
  renderInsights();
}

function scheduleRenderResults(): void {
  if (resultRenderScheduled) return;
  resultRenderScheduled = true;
  requestAnimationFrame(() => {
    resultRenderScheduled = false;
    renderResults();
  });
}

function scheduleVirtualRender(): void {
  if (virtualRenderScheduled) return;
  virtualRenderScheduled = true;
  requestAnimationFrame(() => {
    virtualRenderScheduled = false;
    renderVisibleResultRows();
  });
}

function render(): void {
  ui.presetsQuick.hidden = !state.sourcePathKey && searchPresets.length === 0;
  ui.presetsQuick.disabled = state.searching || state.fileActionBusy;
  document.body.dataset.theme = state.theme;
  ui.theme.value = state.theme;
  ui.sourceLabel.textContent = state.sourceLabel;
  ui.cancel.disabled = !state.searching;
  renderSearchOptions();
  renderPresets();
  renderResults();
}

function detachedActionContext(): DetachedActionContext {
  const snapshot = resultWindowState.describe();
  const preview = currentPreview();
  return {
    session: snapshot.session, revision: snapshot.revision,
    searching: state.searching, fileActionBusy: state.fileActionBusy,
    dialogOpen: ui.fileActionDialog.open || ui.settingsDialog.open,
    hasRoot: Boolean(state.sourcePathKey), canPickFolder: state.platform.canPickFolder,
    platform: state.platform.platform, selectedCount: selectedFiles().length,
    previewIsSelected: Boolean(preview && state.selectedIds.has(preview.id)),
    previewHasIdentity: Boolean(preview?.fileIdentity),
  };
}

function showFileAction(kind: FileActionKind, previewOnly = false): void {
  const preview = previewOnly ? currentPreview() : null;
  const selected = previewOnly ? (preview ? [preview] : []) : selectedFiles();
  if (!selected.length || selected.length > 100 || state.searching || state.fileActionBusy || !state.sourcePathKey || !state.platform.canPickFolder || ui.fileActionDialog.open) return;
  if (kind === "trash" && (!previewOnly || !preview?.fileIdentity || state.platform.platform !== "linux")) return;
  recoveryTarget = null;
  ui.fileActionRecover.hidden = true;
  selectedAction = kind;
  actionTarget = { root: state.sourcePathKey, files: [...selected], previewOnly };
  ui.fileActionTitle.textContent = kind === "trash" ? "In Papierkorb verschieben" : kind === "copy" ? "Dateien kopieren" : kind === "move" ? "Dateien verschieben" : "ZIP-Archiv erstellen";
  ui.fileActionDescription.textContent = kind === "trash"
    ? "Nur die angezeigte Datei wird in den Systempapierkorb verschoben."
    : kind === "move" ? "Quellen werden erst nach erfolgreicher Kopie und Nachprüfung entfernt."
    : "Die Originaldateien bleiben erhalten.";
  ui.fileActionCreateFolderLabel.hidden = kind === "trash";
  ui.fileActionSafety.textContent = kind === "trash"
    ? "Kein endgültiges Löschen. Wiederherstellung im Papierkorb des Dateimanagers. Wenn der Datenträger keinen Papierkorb unterstützt, wird abgebrochen."
    : "✓ Prüfung vor und nach dem Kopieren · Keine vorhandene Datei wird überschrieben · Temporäre Daten werden bei Fehlern entfernt. Bei Verschieben wird die Quelle erst nach erfolgreicher Prüfung gelöscht.";
  const totalBytes = selected.reduce((sum, file) => sum + file.sizeBytes, 0);
  ui.fileActionSummary.textContent = previewOnly && preview
    ? `Nur Vorschau-Datei: ${preview.displayName} · ${formatBytes(totalBytes)} · max. 8 GB je Aktion`
    : `${selected.length.toLocaleString("de-DE")} Dateien · ${formatBytes(totalBytes)} · max. 8 GB je Aktion`;
  ui.fileActionCreateFolder.checked = false;
  ui.fileActionFolderLabel.hidden = true;
  ui.fileActionFolderName.value = "";
  ui.fileActionArchiveLabel.hidden = kind !== "zip";
  ui.fileActionArchiveName.value = "DateiFinder-Auswahl.zip";
  ui.fileActionProgress.hidden = true;
  ui.fileActionByteDetail.hidden = true;
  ui.fileActionFeedback.textContent = kind === "trash" ? "Native Bestätigung erforderlich." : "Zielordner wird vor dem Start von dir ausgewählt.";
  ui.fileActionStart.disabled = false;
  ui.fileActionStart.textContent = kind === "trash" ? "Papierkorb bestätigen …" : "Zielordner wählen und starten";
  ui.fileActionCancel.textContent = "Schließen";
  ui.fileActionDialog.showModal();
}

function showFileActionProgress({ completed, total, bytesCompleted, bytesTotal, bytesPerSecond, phase }: FileActionProgress): void {
  const byteFraction = bytesTotal > 0 ? Math.min(1, bytesCompleted / bytesTotal)
    : Math.min(1, completed / Math.max(1, total));
  const percent = phase === "ZIP: Archiv wird geprüft" ? 95
    : phase === "ZIP: Archiv wird erstellt" ? 85
      : phase === "ZIP: Dateien vorbereitet" ? Math.min(80, Math.round(80 * byteFraction))
        : completed < total ? Math.min(99, Math.round(100 * byteFraction)) : Math.round(100 * byteFraction);
  const speed = Number.isFinite(bytesPerSecond) && bytesPerSecond >= 0 ? bytesPerSecond : 0;
  const remaining = Math.max(0, bytesTotal - bytesCompleted);
  const eta = speed > 0 && remaining > 0 && !phase.startsWith("ZIP: Archiv")
    ? ` · Rest ca. ${Math.ceil(remaining / speed).toLocaleString("de-DE")} s` : "";
  const detail = `${formatBytes(bytesCompleted)} von ${formatBytes(bytesTotal)} · Ø ${formatBytes(speed)}/s${eta}`;
  ui.fileActionProgress.hidden = false;
  ui.fileActionProgress.setAttribute("aria-valuenow", String(percent));
  ui.fileActionProgress.setAttribute("aria-valuetext", `${completed} von ${total} Dateien · ${detail} · ${phase}`);
  ui.fileActionProgressBar.style.width = `${percent}%`;
  ui.fileActionByteDetail.hidden = false;
  ui.fileActionByteDetail.textContent = detail;
  ui.fileActionFeedback.textContent = `${phase}: ${completed} von ${total} Dateien.`;
  setStatus("Dateiaktion läuft", `${phase} · ${detail}`, "working", false);
}

async function requestFileActionCancel(): Promise<void> {
  if (!activeFileActionSession) return;
  ui.fileActionCancel.disabled = true;
  ui.fileActionFeedback.textContent = "Abbruch angefordert. Die aktuelle Datei wird sicher beendet …";
  try {
    await cancelFileAction(activeFileActionSession);
  } catch (error) {
    ui.fileActionFeedback.textContent = `Abbruch konnte nicht angefordert werden: ${safeMessage(error)}`;
  } finally {
    ui.fileActionCancel.disabled = false;
  }
}

async function startFileAction(): Promise<void> {
  if (state.fileActionBusy || state.searching || !state.sourcePathKey || !actionTarget || !ui.fileActionDialog.open) return;
  const { root, files, previewOnly } = actionTarget;
  const live = new Map(state.results.map((file) => [file.id, file]));
  if (root !== state.sourcePathKey || !files.length || files.length > 100
    || (previewOnly && (files.length !== 1 || currentPreview()?.id !== files[0]?.id))
    || (!previewOnly && (state.selectedIds.size !== files.length || files.some((file) => !state.selectedIds.has(file.id))))
    || files.some((file) => {
    const current = live.get(file.id);
    return !current || current.pathKey !== file.pathKey || current.fileIdentity !== file.fileIdentity || current.modifiedAt !== file.modifiedAt || current.sizeBytes !== file.sizeBytes;
  })) {
    ui.fileActionFeedback.textContent = "Die bestätigte Dateiauswahl hat sich verändert. Bitte Dialog schließen und erneut auswählen.";
    ui.fileActionStart.disabled = true;
    return;
  }
  const newFolderName = selectedAction !== "trash" && ui.fileActionCreateFolder.checked ? ui.fileActionFolderName.value : null;
  const archiveName = selectedAction === "zip" ? ui.fileActionArchiveName.value : null;
  if ((newFolderName !== null && !validActionName(newFolderName))
    || (archiveName !== null && (!validActionName(archiveName) || !archiveName.toLowerCase().endsWith(".zip")))) {
    ui.fileActionFeedback.textContent = "Bitte einen gültigen Namen ohne Schrägstrich oder Sonderzeichen eingeben.";
    return;
  }
  const request: FileActionRequest = {
    sessionId: crypto.randomUUID(), rootPathKey: root,
    pathKeys: files.map((file) => file.pathKey),
    expectedIdentities: files.map((file) => file.fileIdentity ?? null),
    action: selectedAction, newFolderName, archiveName,
  };
  ui.audioPreview.pause();
  ui.videoPreview.pause();
  state.fileActionBusy = true;
  activeFileActionSession = request.sessionId;
  ui.fileActionStart.disabled = true;
  ui.fileActionCancel.textContent = "■ Abbrechen";
  ui.fileActionCreateFolder.disabled = true;
  ui.fileActionFolderName.disabled = true;
  ui.fileActionArchiveName.disabled = true;
  ui.fileActionFeedback.textContent = selectedAction === "trash" ? "Bitte die native Papierkorb-Bestätigung prüfen." : "Bitte im Systemdialog den Zielordner auswählen. Abbrechen ist möglich.";
  render();
  try {
    const result = await executeFileAction(request);
    if (result === null) {
      ui.fileActionFeedback.textContent = selectedAction === "trash" ? "Papierkorb nicht bestätigt. Keine Datei verändert." : "Zielauswahl abgebrochen. Keine Datei verändert.";
      setStatus("Dateiaktion nicht gestartet", selectedAction === "trash" ? "Keine Papierkorb-Bestätigung." : "Es wurde kein Zielordner gewählt.");
    } else {
      ui.fileActionProgress.hidden = false;
      ui.fileActionProgress.setAttribute("aria-valuenow", "100");
      ui.fileActionProgress.setAttribute("aria-valuetext", "Erfolgreich abgeschlossen und geprüft");
      ui.fileActionProgressBar.style.width = "100%";
      ui.fileActionFeedback.textContent = selectedAction === "trash" ? "✓ Datei im Systempapierkorb. Wiederherstellen im Dateimanager möglich." : `✓ ${result.completed} Datei(en) erfolgreich geprüft und gespeichert: ${result.destination}`;
      setStatus("Dateiaktion abgeschlossen", `${result.completed} Datei(en) · ${result.destination}`);
      if (selectedAction === "move" || selectedAction === "trash") {
        // Nach dem Verschieben wären die alten Trefferpfade ungültig.
        const movedIds = new Set(files.map((file) => file.id));
        state.results = state.results.filter((file) => !movedIds.has(file.id));
        if (isFolderCountSort(state.sort)) state.results = sortResults(state.results, state.sort);
        findingsStats = createFindingsStats();
        if (liveStatisticsEnabled) addFindingsBatch(findingsStats, state.results);
        if (state.previewId && movedIds.has(state.previewId)) state.previewId = null;
      }
      if (!previewOnly || selectedAction !== "copy") {
        for (const file of files) state.selectedIds.delete(file.id);
      }
      if (selectedAction === "trash" && result.recoveryAvailable === true) {
        recoveryTarget = { root, sessionId: request.sessionId };
        ui.fileActionRecover.hidden = false;
      }
      actionTarget = null;
    }
  } catch (error) {
    const message = safeMessage(error);
    const partial = selectedAction === "move" ? /^(\d+) von \d+ Dateien abgeschlossen\./.exec(message) : null;
    const completed = partial ? Number(partial[1]) : 0;
    if (completed > 0 && completed <= files.length) {
      // Nur bestätigte Teilabschlüsse ausblenden, damit keine ungültigen
      // Originalpfade in der Trefferliste stehen bleiben.
      const completedIds = new Set(files.slice(0, completed).map((file) => file.id));
      state.results = state.results.filter((file) => !completedIds.has(file.id));
      if (isFolderCountSort(state.sort)) state.results = sortResults(state.results, state.sort);
      for (const id of completedIds) state.selectedIds.delete(id);
      findingsStats = createFindingsStats();
      if (liveStatisticsEnabled) addFindingsBatch(findingsStats, state.results);
      if (state.previewId && completedIds.has(state.previewId)) state.previewId = null;
    }
    ui.fileActionFeedback.textContent = `⚠ ${message} Originale und Ziel bitte prüfen.${completed > 0 ? " Bereits verschobene Treffer wurden aus der Liste genommen." : ""} Suche anschließend erneut starten.`;
    setStatus("Dateiaktion nicht vollständig", message, "warning");
  } finally {
    activeFileActionSession = null;
    state.fileActionBusy = false;
    ui.fileActionStart.disabled = !actionTarget;
    ui.fileActionCreateFolder.disabled = false;
    ui.fileActionFolderName.disabled = false;
    ui.fileActionArchiveName.disabled = false;
    ui.fileActionCancel.textContent = "Schließen";
    render();
  }
}

async function recoverLastTrash(): Promise<void> {
  const target = recoveryTarget;
  if (!target || state.fileActionBusy || state.searching || target.root !== state.sourcePathKey || !ui.fileActionDialog.open) return;
  state.fileActionBusy = true;
  activeFileActionSession = target.sessionId;
  ui.fileActionRecover.disabled = true;
  ui.fileActionCancel.textContent = "■ Abbrechen";
  ui.fileActionFeedback.textContent = "Wiederherstellungskopie wird geprüft …";
  render();
  try {
    const restored = await invoke<boolean>("recover_trashed_copy", { rootPathKey: target.root, sessionId: target.sessionId });
    if (restored) {
      recoveryTarget = null;
      ui.fileActionRecover.hidden = true;
      ui.fileActionFeedback.textContent = "✓ Wiederhergestellt. Papierkorbeintrag bleibt erhalten. Suche bitte erneut starten.";
      setStatus("Datei wiederhergestellt", "Geprüfte Kopie am Originalort.");
    } else {
      ui.fileActionFeedback.textContent = "Wiederherstellung nicht bestätigt.";
    }
  } catch (error) {
    ui.fileActionFeedback.textContent = "⚠ " + safeMessage(error);
  } finally {
    activeFileActionSession = null;
    state.fileActionBusy = false;
    ui.fileActionRecover.disabled = false;
    ui.fileActionCancel.textContent = "Schließen";
    render();
  }
}

function focusSourcePicker(): void {
  const target = [ui.sourceNav, ui.mobileSource].find((button) => button.offsetParent !== null && !button.disabled);
  target?.focus();
}

async function chooseSource(): Promise<void> {
  try {
    if (state.fileActionBusy) {
      setStatus("Dateiaktion läuft", "Bitte die Dateiaktion erst beenden oder abbrechen.", "warning");
      return;
    }
    if (state.searching) {
      setStatus("Suche läuft", "Bitte laufende Suche zuerst abbrechen, bevor du den Suchordner wechselst.", "warning");
      return;
    }
    if (state.platform.canPickFolder) {
      const root = await pickDirectory();
      if (!root) return;
      useSourceRoot(root);
      return;
    }

    setStatus("Nicht verfügbar", "Diese Plattform bietet aktuell keinen unterstützten Suchort.", "error");
  } catch (error) {
    setStatus("Quelle konnte nicht geöffnet werden", safeMessage(error), "error");
  }
}

function useSourceRoot(root: PickedRoot): void {
  resultWindowState.reset();
  state.results = [];
  findingsStats = createFindingsStats();
  state.selectedIds.clear();
  state.previewId = null;
  state.scannedCount = 0;
  state.elapsedMs = 0;
  state.skippedCount = 0;
  state.limitReached = false;
  state.lastSearchStatus = "not-started";
  ui.results.scrollTop = 0;
  state.sourcePath = root.path;
  state.sourcePathKey = root.pathKey;
  state.sourceLabel = root.path.split(/[\\/]/).filter(Boolean).at(-1) ?? root.path;
  void settings.set("lastRoot", root.path).then(() => settings.save())
    .catch((error) => console.warn("Letzter Suchort konnte nicht gespeichert werden", error));
  setStatus("Suchort gewählt", state.sourceLabel);
  render();
  ui.query.focus();
}

let searchStartPending = false;

async function runSearch(builtinPreset?: BuiltinPreset): Promise<void> {
  if (searchStartPending) return;
  searchStartPending = true;
  try {
    await runSearchUnlocked(builtinPreset);
  } finally {
    searchStartPending = false;
  }
}

async function runSearchUnlocked(builtinPreset?: BuiltinPreset): Promise<void> {
  if (state.fileActionBusy) {
    setStatus("Dateiaktion läuft", "Bitte vor der nächsten Suche die Dateiaktion abschließen.", "warning");
    return;
  }
  const query = builtinPreset ? "" : ui.query.value.trim();
  if (!builtinPreset) state.query = query;

  if (!searchEventsAvailable) {
    setStatus("Suche nicht verfügbar", "Die erforderlichen Suchereignisse konnten nicht registriert werden.", "error");
    return;
  }

  if (!query && !builtinPreset) {
    setStatus("Suchbegriff fehlt", "Bitte mindestens ein Wort eingeben.", "error");
    ui.query.focus();
    return;
  }

  if (!isSearchQueryWithinByteLimit(query)) {
    setStatus("Suchbegriff zu lang", "Maximal 4.096 Byte in UTF-8 erlaubt. Bitte den Suchbegriff kürzen.", "error");
    ui.query.focus();
    return;
  }

  if (!isSearchQueryWithinTokenLimit(query)) {
    setStatus("Zu viele Suchwörter", "Maximal 64 Wörter pro Suche erlaubt.", "error");
    ui.query.focus();
    return;
  }

  if (!state.sourcePathKey) {
    setStatus("Suchort fehlt", "Bitte zuerst unter „Orte“ einen Ordner auswählen.", "error");
    focusSourcePicker();
    return;
  }

  if (state.activeSessionId) {
    await cancelSearch(state.activeSessionId).catch(() => undefined);
  }

  if (!builtinPreset) {
    void settings.set("lastQuery", query).then(() => settings.save())
      .catch((error) => console.warn("Letzte Suche konnte nicht gespeichert werden", error));
  }
  activeBuiltinPreset = builtinPreset ?? null;

  resultWindowState.reset();
  state.results = [];
  findingsStats = createFindingsStats();
  insightsOpen = liveStatisticsEnabled && window.matchMedia("(min-width: 1200px)").matches;
  state.selectedIds.clear();
  state.previewId = null;
  state.scannedCount = 0;
  state.elapsedMs = 0;
  state.skippedCount = 0;
  state.limitReached = false;
  state.lastSearchStatus = "not-started";
  ui.results.scrollTop = 0;
  state.searching = true;
  startProgressTimer();
  render();
  setStatus("Suche läuft", builtinPreset ? `Schnellvorlage: ${builtinPresets[builtinPreset]} …` : state.searchContents
    ? "Dateinamen und Inhalte lesbarer Textdateien werden geprüft …"
    : "Dateinamen werden geprüft …", "working");

  const sessionId = crypto.randomUUID();
  state.activeSessionId = sessionId;

  try {
    await startSearch({
      sessionId,
      rootPathKey: state.sourcePathKey,
      query,
      ...(builtinPreset ? { builtinPreset } : {}),
      matchMode: builtinPreset ? "all" : state.matchMode,
      fileTypes: builtinPreset ? [] : [...state.fileTypes],
      searchContents: builtinPreset ? false : state.searchContents,
      batchSize: 250,
      maxResults: SEARCH_RESULT_LIMIT,
    });
  } catch (error) {
    stopProgressTimer();
    state.searching = false;
    state.activeSessionId = null;
    state.lastSearchStatus = "failed";
    setStatus("Suche konnte nicht starten", safeMessage(error), "error");
    render();
  }
}

function safeMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === "string") return error;
  return "Unbekannter Fehler";
}

async function initialize(): Promise<void> {
  const stopSplitter = installPreviewSplitter(byId<HTMLElement>("preview-splitter"), byId<HTMLElement>("preview-pane"));
  window.addEventListener("pagehide", stopSplitter, { once: true });
  const stopHeightSplitter = installPreviewSplitter(byId<HTMLElement>("preview-height-splitter"), byId<HTMLElement>("preview-media"), "height");
  window.addEventListener("pagehide", stopHeightSplitter, { once: true });
  try {
    state.platform = await getPlatformCapabilities();
  } catch (error) {
    console.error("Platform capabilities unavailable", error);
    setStatus("Systemfunktionen nicht verfügbar", "Dateizugriffe bleiben aus Sicherheitsgründen deaktiviert.", "error");
  }

  if (state.platform.platform === "linux" && (!browserTestAdapter || browserTestAdapter.processResources)) {
    resourceMonitor = startResourceMonitor(
      byId<HTMLElement>("resource-monitor"),
      () => browserTestAdapter?.processResources?.() ?? invoke<ResourceSample | null>("process_resources"),
      async () => browserTestAdapter?.resourceWindowVisible?.() ?? true,
      false,
    );
    window.addEventListener("pagehide", () => resourceMonitor?.dispose(), { once: true });
  }

  if (["linux", "windows", "macos"].includes(state.platform.platform.toLowerCase())
      && (!browserTestAdapter || browserTestAdapter.startResizeDragging)) {
    const stopResize = installWindowResize(
      byId<HTMLElement>("window-resize-handles"),
      (direction) => browserTestAdapter?.startResizeDragging?.(direction)
        ?? getCurrentWindow().startResizeDragging(direction),
      (error) => setStatus("Fenstergröße nicht geändert", safeMessage(error), "warning"),
    );
    window.addEventListener("pagehide", stopResize, { once: true });
  }

  if (!browserTestAdapter && ["linux", "windows", "macos"].includes(state.platform.platform.toLowerCase())) {
    try {
      const unlistenResults = await listen<{ requestId: number; offset: number; selection: unknown; action: unknown; chartFilter: unknown }>("results-page-request", ({ payload }) => {
        if (!Number.isSafeInteger(payload.requestId) || !Number.isSafeInteger(payload.offset)
            || payload.offset < 0 || payload.offset > 20_000) return;
        if (payload.chartFilter != null && (payload.selection != null || payload.action != null)) return;
        const filter = payload.chartFilter == null ? null : parseSessionChartFilter(payload.chartFilter);
        if (payload.chartFilter != null && !filter) return;
        let selectionApplied: boolean | null = null;
        if (payload.selection != null) {
          const selection = state.fileActionBusy || ui.fileActionDialog.open || ui.settingsDialog.open ? null : resolveResultWindowSelection(
            resultWindowState.describe(), state.results, payload.offset, payload.selection,
          );
          selectionApplied = selection !== null;
          if (selection) {
            if (selection.selected) state.selectedIds.add(selection.id);
            else state.selectedIds.delete(selection.id);
            state.previewId = selection.id;
            renderResults();
          }
        }
        let actionApplied: boolean | null = null;
        if (payload.action != null) {
          const action = payload.selection == null ? resolveDetachedAction(detachedActionContext(), payload.action) : null;
          actionApplied = false;
          if (action) {
            showFileAction(action.kind, action.previewOnly);
            actionApplied = ui.fileActionDialog.open;
          }
        }
        const description = resultWindowState.describe();
        if (liveStatisticsEnabled && (!folderSummaryCache || folderSummaryCache.session !== description.session || folderSummaryCache.revision !== description.revision)) {
          folderSummaryCache = { session: description.session, revision: description.revision, summary: projectFolderSummary(state.results) };
        }
        const filteredRows = liveStatisticsEnabled && filter?.session === description.session ? filterChartRows(state.results, filter.filter) : null;
        const filtered = filteredRows !== null;
        const total = filteredRows?.length ?? description.total;
        const offset = Math.min(filter && !filtered ? 0 : payload.offset, Math.max(0, Math.floor((total - 1) / 64) * 64));
        const filteredSession = "filter:" + description.session;
        const page = filteredRows ? readResultWindowPage({ ...description, session: filteredSession, rows: filteredRows,
          selectedIds: state.selectedIds, previewId: state.previewId }, { session: filteredSession, revision: description.revision, offset })
          : resultWindowState.readPage({ ...description, offset });
        if (page.status === "ok") {
          void invoke("respond_results_page", { requestId: payload.requestId, page: { ...page, theme: state.theme, selectionApplied, actionApplied, actions: filtered ? { selectedCount: state.selectedIds.size, copy: false, move: false, zip: false, trash: false } : detachedActionAvailability(detachedActionContext()), summary: liveStatisticsEnabled ? detachedFindingsSummary(findingsStats, description.total) : null, filtered, sourceTotal: description.total, folders: liveStatisticsEnabled ? folderSummaryCache?.summary ?? null : null } })
            .catch(() => undefined); // A closed/expired secondary window is normal.
        }
      }, { target: { kind: "WebviewWindow", label: "main" } });
      window.addEventListener("pagehide", unlistenResults, { once: true });
    } catch {
      setStatus("Trefferfenster nicht verfügbar", "Der lokale Datenkanal konnte nicht verbunden werden.", "warning");
    }
  }

  const storedTheme = await loadTheme().catch(() => null);
  if (storedTheme) state.theme = storedTheme;
  const storedMatchMode = await loadMatchMode().catch(() => null);
  if (storedMatchMode) state.matchMode = storedMatchMode;

  const [storedPresets, storedZoom, storedRoot, storedQuery, storedContentSearch, storedLiveStatistics] = await Promise.all([
    settings.get<unknown>("searchPresets").catch(() => null),
    settings.get<unknown>("zoom").catch(() => null),
    settings.get<unknown>("lastRoot").catch(() => null),
    settings.get<unknown>("lastQuery").catch(() => null),
    settings.get<unknown>("searchContents").catch(() => null),
    settings.get<unknown>("liveStatistics").catch(() => null),
  ]);
  searchPresets = parsePresets(storedPresets);
  state.searchContents = storedContentSearch === true;
  setLiveStatistics(storedLiveStatistics === true);
  renderPresets();
  if (typeof storedQuery === "string" && storedQuery.length <= 4096) ui.query.value = storedQuery;
  const preferredZoom = normalizeZoom(storedZoom);
  if (preferredZoom !== 1) await changeZoom(preferredZoom);

  await listenSearchEvents({
    onBatch(payload) {
      if (payload.sessionId !== state.activeSessionId) return;
      if (liveStatisticsEnabled) addFindingsBatch(findingsStats, payload.items);
      state.results = mergeSortedResults(state.results, payload.items, state.sort);
      // Do not defer revision changes to requestAnimationFrame: minimized
      // windows may not render while the scan still receives batches.
      resultWindowState.invalidate();
      state.scannedCount = payload.scannedCount;
      scheduleRenderResults();
    },
    onProgress(payload) {
      if (payload.sessionId !== state.activeSessionId) return;
      state.scannedCount = payload.scannedCount;
      renderMetrics();
      setStatus(
        "Suche läuft",
        `${payload.scannedCount.toLocaleString("de-DE")} geprüft · ${state.results.length.toLocaleString("de-DE")} Treffer`,
        "working",
        false,
      );
    },
    onFinished(payload) {
      if (payload.sessionId !== state.activeSessionId) return;
      state.searching = false;
      stopProgressTimer();
      state.activeSessionId = null;
      state.scannedCount = payload.scannedCount;
      state.elapsedMs = payload.durationMs;
      state.skippedCount = payload.skippedCount;
      state.limitReached = payload.limitReached;
      state.lastSearchStatus = "finished";
      const skipped = payload.skippedCount > 0 ? ` · ${payload.skippedCount} übersprungen` : "";
      if (payload.limitReached) {
        ui.resultLimitNotice.textContent =
          `Treffergrenze erreicht: ${SEARCH_RESULT_LIMIT.toLocaleString("de-DE")} Dateien werden angezeigt. Weitere passende Dateien können vorhanden sein; Anzeige und Export sind unvollständig.`;
        setStatus(
          "Treffergrenze erreicht",
          `${payload.resultCount.toLocaleString("de-DE")} Treffer · Suche bewusst begrenzt · ${formatDuration(payload.durationMs)}${skipped}`,
          "warning",
        );
      } else {
        setStatus(
          `${payload.resultCount} ${payload.resultCount === 1 ? "Datei" : "Dateien"} gefunden`,
          `${payload.scannedCount.toLocaleString("de-DE")} geprüft · ${formatDuration(payload.durationMs)}${skipped}`,
        );
      }
      render();
    },
    onCancelled(payload) {
      if (payload.sessionId !== state.activeSessionId) return;
      state.searching = false;
      stopProgressTimer();
      state.activeSessionId = null;
      state.lastSearchStatus = "cancelled";
      setStatus("Suche abgebrochen", `${state.results.length} bisherige Treffer bleiben sichtbar.`);
      render();
    },
  }).then(() => {
    searchEventsAvailable = true;
  }).catch((error) => {
    console.error("Search events unavailable", error);
    setStatus("Suchereignisse nicht verfügbar", "Die Oberfläche bleibt bedienbar; Suchen ist derzeit nicht möglich.", "error");
  });

  void listenFileActionProgress((payload) => {
    if (payload.sessionId !== activeFileActionSession) return;
    showFileActionProgress(payload);
  }).catch((error) => {
    console.error("File action progress unavailable", error);
    setStatus("Dateiaktionen nicht verfügbar", "Fortschrittsanzeige konnte nicht verbunden werden. Bitte neu starten.", "error");
  });

  ui.toggleSelectAll.addEventListener("click", () => {
    if (state.fileActionBusy || state.results.length === 0) return;
    state.selectedIds = toggleAllResults(state.results.map((file) => file.id), state.selectedIds);
    renderResults();
  });

  ui.quickNoteForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (ui.quickNoteSave.disabled) return;
    const note = ui.quickNoteInput.value.trim();
    if (!note) {
      ui.quickNoteStatus.textContent = "Bitte zuerst eine Notiz eingeben.";
      ui.quickNoteInput.focus();
      return;
    }
    if (new TextEncoder().encode(note).byteLength > 1024) {
      ui.quickNoteStatus.textContent = "Notiz zu lang: höchstens 1.024 Byte.";
      setStatus("Notiz zu lang", "Bitte den Text kürzen.", "warning");
      return;
    }
    ui.quickNoteSave.disabled = true;
    try {
      const savedPath = await appendQuickNote(note, new Date().toISOString());
      ui.quickNoteInput.value = "";
      ui.quickNoteStatus.textContent = "Notiz dauerhaft gespeichert.";
      setStatus("Schnellnotiz gespeichert", `Angefügt an: ${savedPath}`);
      ui.quickNoteInput.focus();
    } catch (error) {
      ui.quickNoteStatus.textContent = "Speichern fehlgeschlagen. Eingabe bleibt erhalten.";
      setStatus("Schnellspeichern fehlgeschlagen", safeMessage(error), "error");
    } finally {
      ui.quickNoteSave.disabled = false;
    }
  });

  ui.mediaOpen.addEventListener("click", () => {
    const file = currentPreview();
    const root = state.sourcePathKey;
    if (!file || !root || state.fileActionBusy || !state.platform.canOpenFile) return;
    ui.audioPreview.pause();
    ui.videoPreview.pause();
    void openFile(root, file.pathKey).catch((error) => {
      setStatus("Datei konnte nicht geöffnet werden", safeMessage(error), "error");
    });
  });
  ui.previewCopy.addEventListener("click", () => showFileAction("copy", true));
  ui.previewMove.addEventListener("click", () => showFileAction("move", true));
  ui.previewTrash.addEventListener("click", () => showFileAction("trash", true));
  ui.actionCopy.addEventListener("click", () => showFileAction("copy"));
  ui.actionMove.addEventListener("click", () => showFileAction("move"));
  ui.actionZip.addEventListener("click", () => showFileAction("zip"));
  ui.fileActionCreateFolder.addEventListener("change", () => {
    ui.fileActionFolderLabel.hidden = !ui.fileActionCreateFolder.checked;
  });
  ui.fileActionStart.addEventListener("click", () => void startFileAction());
  ui.fileActionCancel.addEventListener("click", () => {
    if (state.fileActionBusy) void requestFileActionCancel();
    else ui.fileActionDialog.close();
  });
  ui.fileActionRecover.addEventListener("click", () => void recoverLastTrash());
  ui.fileActionDialog.addEventListener("close", () => {
    actionTarget = null;
    recoveryTarget = null;
    ui.fileActionRecover.hidden = true;
  });
  ui.fileActionDialog.addEventListener("cancel", (event) => {
    if (!state.fileActionBusy) return;
    event.preventDefault();
    void requestFileActionCancel();
  });

  ui.sourceNav.addEventListener("click", chooseSource);
  ui.mobileSource.addEventListener("click", chooseSource);
  ui.returnUse.addEventListener("click", async () => {
    const path = ui.returnPath.textContent?.trim() ?? "";
    ui.returnUse.disabled = true;
    try {
      const root = await restoreSavedRoot(path);
      ui.returnDialog.close();
      useSourceRoot(root);
    } catch (error) {
      ui.returnDetail.textContent = `Der alte Suchort konnte nicht übernommen werden: ${safeMessage(error)} Bitte anderen Ordner wählen.`;
      ui.returnUse.disabled = true;
    }
  });
  ui.returnChange.addEventListener("click", () => {
    ui.returnDialog.close();
    void chooseSource();
  });
  ui.returnLater.addEventListener("click", () => ui.returnDialog.close());
  ui.emptyAction.addEventListener("click", () => {
    if (!state.sourcePathKey) void chooseSource();
    else ui.query.focus();
  });
  byId<HTMLButtonElement>("search-help-button").addEventListener("click", () => ui.searchHelp.showModal());
  ui.form.addEventListener("submit", (event) => {
    event.preventDefault();
    void runSearch();
  });
  ui.cancel.addEventListener("click", () => {
    if (!state.activeSessionId) return;
    const sessionId = state.activeSessionId;
    ui.cancel.disabled = true;
    setStatus("Suche wird abgebrochen", `${state.scannedCount.toLocaleString("de-DE")} Einträge geprüft …`, "working");
    void cancelSearch(sessionId).catch((error) => {
      ui.cancel.disabled = false;
      setStatus("Abbruch fehlgeschlagen", `${safeMessage(error)} Bitte erneut versuchen.`, "error");
    });
  });
  ui.sort.addEventListener("change", () => {
    state.sort = ui.sort.value as SortMode;
    state.results = sortResults(state.results, state.sort);
    ui.results.scrollTop = 0;
    renderResults();
  });
  ui.openResultsWindow.addEventListener("click", () => { void openDetachedResults(); });
  ui.insightsToggle.addEventListener("click", () => {
    if (!liveStatisticsEnabled) return;
    insightsOpen = !insightsOpen;
    renderInsights();
    scheduleVirtualRender();
  });
  ui.insightsMode.addEventListener("change", () => {
    const next = ui.insightsMode.value;
    if (next !== "type" && next !== "year" && next !== "size") return;
    insightsMode = next;
    renderInsights();
    scheduleVirtualRender();
  });
  ui.results.addEventListener("scroll", scheduleVirtualRender, { passive: true });
  new ResizeObserver(scheduleVirtualRender).observe(ui.results);
  function changeMatchMode(mode: string): void {
    if (mode !== "all" && mode !== "any") return;
    state.matchMode = mode;
    renderSearchOptions();
    renderMetrics();
    void saveMatchMode(mode).catch((error) => console.warn("Suchmodus konnte nicht gespeichert werden", error));
  }
  ui.matchMode.addEventListener("change", () => changeMatchMode(ui.matchMode.value));
  ui.settingsMatch.addEventListener("change", () => changeMatchMode(ui.settingsMatch.value));
  ui.fileTypeButtons.forEach((button) => button.addEventListener("click", () => {
    if (state.searching) return;
    const kind = button.dataset.fileType;
    if (kind === "all") state.fileTypes.clear();
    else if (kind === "image" || kind === "document" || kind === "audio" || kind === "text") {
      if (state.fileTypes.has(kind)) state.fileTypes.delete(kind);
      else state.fileTypes.add(kind);
    }
    renderSearchOptions();
    renderMetrics();
  }));

  byId<HTMLButtonElement>("nav-file-types").addEventListener("click", () => {
    const first = ui.fileTypeButtons[0];
    first?.scrollIntoView({ block: "nearest", inline: "nearest" });
    first?.focus();
  });
  const showSettings = () => ui.settingsDialog.showModal();
  byId<HTMLButtonElement>("settings-button").addEventListener("click", showSettings);
  byId<HTMLButtonElement>("nav-settings").addEventListener("click", showSettings);
  ui.presetsQuick.addEventListener("click", () => {
    if (!ui.settingsDialog.open) ui.settingsDialog.showModal();
    document.querySelector<HTMLButtonElement>("[data-builtin-preset]")?.focus();
  });
  document.querySelectorAll<HTMLButtonElement>("[data-builtin-preset]").forEach((button) => {
    button.addEventListener("click", () => {
      const key = button.dataset.builtinPreset;
      if (!key || !Object.hasOwn(builtinPresets, key) || state.searching || state.fileActionBusy) return;
      ui.settingsDialog.close();
      void runSearch(key as BuiltinPreset);
    });
  });
  ui.presetSelect.addEventListener("change", () => renderPresets());
  ui.presetSave.addEventListener("click", async () => {
    const name = (ui.presetName.value.trim() || ui.query.value.trim().slice(0, 48)).trim();
    const query = ui.query.value.trim();
    if (!isValidPresetContent(name, query) || !isSearchQueryWithinByteLimit(query) || !isSearchQueryWithinTokenLimit(query)) {
      ui.presetFeedback.textContent = "Bitte gültige Suchwörter (maximal 64) und einen Namen ohne Steuerzeichen (maximal 48 Zeichen) eingeben.";
      return;
    }
    const existing = searchPresets.findIndex((preset) => presetNameKey(preset.name) === presetNameKey(name));
    if (existing < 0 && searchPresets.length >= MAX_PRESETS) {
      ui.presetFeedback.textContent = `Maximal ${MAX_PRESETS} Vorlagen. Bitte eine alte Vorlage entfernen.`;
      return;
    }
    if (existing >= 0 && !window.confirm(`Suchvorlage „${name}“ durch die aktuelle Suche ersetzen?`)) return;
    const preset: SearchPreset = { name, query, matchMode: state.matchMode, fileTypes: [...state.fileTypes] };
    const former = [...searchPresets];
    if (existing >= 0) searchPresets[existing] = preset;
    else searchPresets.push(preset);
    try {
      await persistPresets();
      renderPresets(name);
      ui.presetFeedback.textContent = `„${name}“ wurde gespeichert.`;
    } catch (error) {
      searchPresets = former;
      renderPresets();
      ui.presetFeedback.textContent = `Speichern fehlgeschlagen: ${safeMessage(error)}`;
    }
  });
  ui.presetLoad.addEventListener("click", () => {
    const preset = searchPresets.find((item) => item.name === ui.presetSelect.value);
    if (preset) applyPreset(preset);
  });
  ui.presetDelete.addEventListener("click", async () => {
    const name = ui.presetSelect.value;
    if (!name || !window.confirm(`Suchvorlage „${name}“ wirklich entfernen?`)) return;
    const former = searchPresets;
    searchPresets = former.filter((preset) => preset.name !== name);
    try {
      await persistPresets();
      renderPresets();
      ui.presetFeedback.textContent = `„${name}“ wurde entfernt.`;
    } catch (error) {
      searchPresets = former;
      renderPresets(name);
      ui.presetFeedback.textContent = `Entfernen fehlgeschlagen: ${safeMessage(error)}`;
    }
  });
  ui.presetImport.addEventListener("click", async () => {
    try {
      const contents = await importSearchPresets();
      if (contents === null) return;
      const parsed = parsePresets(JSON.parse(contents) as unknown);
      if (parsed.length === 0) {
        ui.presetFeedback.textContent = "Diese Datei enthält keine gültigen Suchvorlagen.";
        return;
      }
      const existing = new Set(searchPresets.map((preset) => presetNameKey(preset.name)));
      const additions = parsed.filter((preset) => !existing.has(presetNameKey(preset.name)))
        .slice(0, MAX_PRESETS - searchPresets.length);
      if (!additions.length) {
        ui.presetFeedback.textContent = "Keine neuen Vorlagen. Gleiche Namen werden nicht überschrieben.";
        return;
      }
      const former = searchPresets;
      searchPresets = [...former, ...additions];
      try {
        await persistPresets();
        renderPresets();
        ui.presetFeedback.textContent = `${additions.length} Vorlage(n) importiert. Vorhandene blieben unverändert.`;
      } catch (error) {
        searchPresets = former;
        throw error;
      }
    } catch (error) {
      ui.presetFeedback.textContent = `Import fehlgeschlagen: ${safeMessage(error)}`;
    }
  });
  ui.presetExport.addEventListener("click", async () => {
    try {
      const saved = await exportSearchPresets(JSON.stringify(searchPresets, null, 2));
      if (saved) ui.presetFeedback.textContent = `${searchPresets.length} Vorlage(n) exportiert.`;
    } catch (error) {
      ui.presetFeedback.textContent = `Export fehlgeschlagen: ${safeMessage(error)}`;
    }
  });
  ui.settingsZoom.addEventListener("change", () => void changeZoom(Number(ui.settingsZoom.value)));
  ui.settingsLiveStatistics.addEventListener("change", () => {
    setLiveStatistics(ui.settingsLiveStatistics.checked);
    void settings.set("liveStatistics", liveStatisticsEnabled).then(() => settings.save())
      .catch((error) => console.warn("Live-Statistik konnte nicht gespeichert werden", error));
  });
  ui.settingsContentSearch.addEventListener("change", () => {
    if (state.searching) return;
    state.searchContents = ui.settingsContentSearch.checked;
    void settings.set("searchContents", state.searchContents).then(() => settings.save())
      .catch((error) => console.warn("Inhaltssucheinstellung konnte nicht gespeichert werden", error));
    setStatus(state.searchContents ? "Inhaltssuche eingeschaltet" : "Nur Dateinamen", state.searchContents
      ? "Die nächste Suche prüft zusätzlich lesbare Textdateien bis 256 KB. Das kann länger dauern."
      : "Die nächste Suche prüft nur Dateinamen.");
  });
  window.addEventListener("wheel", (event) => {
    if (!event.ctrlKey || event.deltaY === 0) return;
    event.preventDefault();
    if (event.target instanceof Node && byId<HTMLElement>("preview-pane").contains(event.target)) {
      if (!ui.imagePreview.hidden || !ui.textPreview.hidden || !ui.videoPreview.hidden) {
        setPreviewZoom(previewZoom + (event.deltaY < 0 ? 10 : -10));
      }
      return;
    }
    void changeZoom(currentZoom + (event.deltaY < 0 ? 0.1 : -0.1));
  }, { passive: false });
  window.addEventListener("keydown", (event) => {
    if (!event.ctrlKey || event.altKey) return;
    if (event.key === "0") {
      event.preventDefault();
      if (event.target instanceof Node && byId<HTMLElement>("preview-pane").contains(event.target)) setPreviewZoom(100);
      else void changeZoom(1);
    }
    if (event.shiftKey && event.key.toLowerCase() === "s") { event.preventDefault(); showSavedPresets(); }
  });
  function changeTheme(value: string): void {
    if (!isTheme(value)) return;
    state.theme = value;
    void saveTheme(state.theme).catch((error) => console.warn("Farbschema konnte nicht gespeichert werden", error));
    render();
  }
  ui.theme.addEventListener("change", () => {
    changeTheme(ui.theme.value);
  });
  ui.settingsTheme.addEventListener("change", () => changeTheme(ui.settingsTheme.value));

  document.querySelectorAll<HTMLButtonElement>("[data-query-chip]").forEach((button) => {
    button.addEventListener("click", () => {
      const value = button.dataset.queryChip;
      if (!value) return;
      const parts = new Set(ui.query.value.trim().split(/\s+/).filter(Boolean));
      parts.add(value);
      ui.query.value = [...parts].join(" ");
      ui.query.focus();
    });
  });

  ui.open.addEventListener("click", async () => {
    if (!state.sourcePathKey) return;
    const files = selectedFiles().slice(0, 10);
    for (const file of files) {
      await openFile(state.sourcePathKey, file.pathKey).catch((error) =>
        setStatus("Datei konnte nicht geöffnet werden", safeMessage(error), "error"),
      );
    }
  });

  ui.reveal.addEventListener("click", async () => {
    if (!state.sourcePathKey) return;
    const file = selectedFiles()[0];
    if (!file) return;
    await revealFile(state.sourcePathKey, file.pathKey).catch((error) =>
      setStatus("Datei konnte nicht angezeigt werden", safeMessage(error), "error"),
    );
  });

  ui.copyPath.addEventListener("click", async () => {
    const file = currentPreview();
    if (!file) return;
    try {
      await navigator.clipboard.writeText(file.path);
      setStatus("Pfad kopiert", "Der vollständige Dateipfad ist in der Zwischenablage.");
    } catch {
      const selection = window.getSelection();
      const range = document.createRange();
      range.selectNodeContents(ui.previewPath);
      selection?.removeAllRanges();
      selection?.addRange(range);
      setStatus("Dateipfad markiert", "Drücke Strg + C, um den ausgewählten Pfad zu kopieren.", "warning");
    }
  });

  ui.export.addEventListener("click", async () => {
    const lines = state.results.map(formatExportLine);
    const saved = await exportResults(lines).catch((error) => {
      setStatus("Liste konnte nicht gespeichert werden", safeMessage(error), "error");
      return false;
    });
    if (saved) {
      if (state.limitReached) {
        setStatus(
          "Unvollständige Liste gespeichert",
          `${state.results.length} Treffer exportiert; die Suche hatte die Treffergrenze erreicht.`,
          "warning",
        );
      } else {
        setStatus("Liste gespeichert", `${state.results.length} Treffer exportiert.`);
      }
    }
  });

  byId<HTMLButtonElement>("window-minimize").addEventListener("click", () => void minimizeWindow());
  byId<HTMLButtonElement>("window-maximize").addEventListener("click", () => void toggleMaximizeWindow());
  byId<HTMLButtonElement>("window-close").addEventListener("click", () => void closeWindow());

  render();
  if (typeof storedRoot === "string" && storedRoot.length > 0 && storedRoot.length <= 32_768 && state.platform.canPickFolder) {
    ui.returnPath.textContent = storedRoot;
    ui.returnDetail.textContent = "Prüfung läuft: Ist der Ordner noch vorhanden und lesbar?";
    ui.returnUse.disabled = true;
    ui.returnDialog.showModal();
    void inspectSavedRoot(storedRoot).then((valid) => {
      if (!ui.returnDialog.open || ui.returnPath.textContent !== storedRoot) return;
      ui.returnUse.disabled = !valid;
      ui.returnDetail.textContent = valid
        ? "Der Ordner ist erreichbar. Du kannst ihn für diese Sitzung erneut freigeben oder einen anderen wählen."
        : "Der Ordner fehlt oder ist nicht lesbar. Bitte einen anderen Ordner wählen.";
    }).catch(() => {
      ui.returnDetail.textContent = "Der Ordner konnte nicht geprüft werden. Bitte einen anderen wählen.";
    });
  }
}

void initialize();
