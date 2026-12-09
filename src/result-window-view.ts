import { invoke } from "@tauri-apps/api/core";
import { formatResultRowDate } from "./date-format";
import { RESULT_WINDOW_PAGE_SIZE, RESULT_WINDOW_MAX_RESULTS, type ResultWindowPage } from "./result-window-page";

import { detachedSummaryGroups, validDetachedFindingsSummary, type DetachedFindingsSummary, type InsightMode } from "./findings-insights";
import { chartFilterAt, validFolderSummary, type DetachedFolderSummary, type SessionChartFilter } from "./result-insight-filter";
import type { ResultWindowSelection } from "./result-window-selection";
import type { DetachedAction, DetachedActionIntent, DetachedActionAvailability } from "./result-window-action";

type Page = Extract<ResultWindowPage, { status: "ok" }> & {
  theme: "cyan" | "purple" | "green" | "orange"; selectionApplied: boolean | null;
  actionApplied: boolean | null; actions: DetachedActionAvailability; summary: DetachedFindingsSummary | null;
  filtered: boolean; sourceTotal: number; folders: DetachedFolderSummary | null;
};
type Request = (offset: number, selection?: ResultWindowSelection, action?: DetachedActionIntent, chartFilter?: SessionChartFilter) => Promise<unknown>;
declare global {
  interface Window { __DATEIFINDER_RESULTS_TEST_REQUEST__?: Request }
}
const request: Request = (import.meta.env.MODE === "test" && window.__DATEIFINDER_RESULTS_TEST_REQUEST__)
  || ((offset, selection, action, chartFilter) => action
    ? invoke("request_results_action", { offset, action })
    : selection ? invoke("request_results_selection", { offset, selection })
      : chartFilter ? invoke("request_results_page", { offset, chartFilter }) : invoke("request_results_page", { offset }));
function byId<T extends HTMLElement>(id: string): T {
  const node = document.getElementById(id);
  if (!node) throw new Error("Missing results element: " + id);
  return node as T;
}
const ui = {
  count: byId("detached-count"), range: byId("detached-range"), status: byId("detached-status"),
  rows: byId("detached-rows"), prev: byId<HTMLButtonElement>("detached-prev"),
  next: byId<HTMLButtonElement>("detached-next"), refresh: byId<HTMLButtonElement>("detached-refresh"),
};
const actionButtons = { copy: byId<HTMLButtonElement>("detached-copy"), move: byId<HTMLButtonElement>("detached-move"), zip: byId<HTMLButtonElement>("detached-zip"), trash: byId<HTMLButtonElement>("detached-trash") };
const actionKinds: DetachedAction[] = ["copy", "move", "zip", "trash"];
const selectedCount = byId("detached-selected");
const summaryPanel = byId<HTMLDetailsElement>("detached-statistics");
const summaryText = byId("detached-summary-text");
const summaryChart = byId("detached-summary-chart");
const summaryLegend = byId("detached-summary-legend");
const summaryMode = byId<HTMLSelectElement>("detached-summary-mode");
const clearFilter = byId<HTMLButtonElement>("detached-filter-clear");
const filterStatus = byId("detached-filter-status");
const folderPanel = byId<HTMLDetailsElement>("detached-folders");
const folderText = byId("detached-folder-text");
const folderList = byId("detached-folder-list");
function validPage(value: unknown): value is Page {
  if (!value || typeof value !== "object") return false;
  const p = value as Page;
  const integer = (n: unknown, max: number) => typeof n === "number" && Number.isSafeInteger(n) && n >= 0 && n <= max;
  if (p.status !== "ok" || typeof p.session !== "string" || !p.session.length || p.session.length > 128
    || !integer(p.revision, Number.MAX_SAFE_INTEGER) || !integer(p.offset, RESULT_WINDOW_MAX_RESULTS)
    || !integer(p.total, RESULT_WINDOW_MAX_RESULTS) || p.offset > p.total || p.offset % RESULT_WINDOW_PAGE_SIZE !== 0
    || !Array.isArray(p.rows) || p.rows.length !== Math.min(RESULT_WINDOW_PAGE_SIZE, p.total - p.offset)
    || p.nextOffset !== (p.offset + p.rows.length < p.total ? p.offset + p.rows.length : null)
    || typeof p.searching !== "boolean" || typeof p.limitReached !== "boolean"
    || (p.selectionApplied !== null && typeof p.selectionApplied !== "boolean")
    || (p.actionApplied !== null && typeof p.actionApplied !== "boolean")
    || typeof p.filtered !== "boolean" || !integer(p.sourceTotal, RESULT_WINDOW_MAX_RESULTS)
    || p.sourceTotal < p.total || (!p.filtered && p.sourceTotal !== p.total)
    || (p.filtered && (!p.session.startsWith("filter:") || p.selectionApplied !== null || p.actionApplied !== null))
    || (!p.filtered && p.session.startsWith("filter:"))
    || (p.summary !== null && !validDetachedFindingsSummary(p.summary, p.sourceTotal))
    || (p.folders !== null && !validFolderSummary(p.folders, p.sourceTotal))
    || !p.actions || !integer(p.actions.selectedCount, RESULT_WINDOW_MAX_RESULTS)
    || actionKinds.some(kind => typeof p.actions[kind] !== "boolean" || (p.filtered && p.actions[kind]))
    || !["cyan", "purple", "green", "orange"].includes(p.theme)) return false;
  return p.rows.every((row, i) => row && row.index === p.offset + i
    && typeof row.name === "string" && row.name.length <= 256
    && typeof row.path === "string" && row.path.length <= 1024
    && ["image", "document", "audio", "text", "other"].includes(row.kind)
    && [row.nameTruncated, row.pathTruncated, row.selected, row.previewed].every(v => typeof v === "boolean")
    && (row.sizeBytes === null || integer(row.sizeBytes, Number.MAX_SAFE_INTEGER))
    && (row.modifiedAt === null || (typeof row.modifiedAt === "number" && Number.isFinite(row.modifiedAt) && Math.abs(row.modifiedAt) <= 8.64e15)));
}
const kindLabel = { image: "Bild", document: "Dokument", audio: "Audio", text: "Text", other: "Sonstige" };
const number = new Intl.NumberFormat("de-DE");
function bytes(value: number | null): string {
  if (value === null) return "–";
  const units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) { value /= 1024; unit++; }
  return value.toLocaleString("de-DE", { maximumFractionDigits: 1 }) + " " + units[unit];
}
function cell(text: string): HTMLTableCellElement {
  const td = document.createElement("td");
  td.textContent = text;
  return td;
}
let current: Page | null = null;
let activeFilter: SessionChartFilter | undefined;
let activeLabel = "";
let busy = false;
let stopped = false;
let timer: number | undefined;
function controls(): void {
  ui.prev.disabled = busy || !current || current.offset === 0;
  ui.next.disabled = busy || !current || current.nextOffset === null;
  ui.refresh.disabled = busy;
  for (const kind of actionKinds) actionButtons[kind].disabled = busy || !!activeFilter || !current?.actions[kind];
  for (const checkbox of ui.rows.querySelectorAll<HTMLInputElement>("input[type=checkbox]")) checkbox.disabled = busy || !!activeFilter || !!current?.filtered;
  clearFilter.disabled = busy || !activeFilter;
  for (const button of summaryLegend.querySelectorAll<HTMLButtonElement>("button")) {
    button.disabled = !current;
    button.setAttribute("aria-disabled", String(busy || !current));
  }
  filterStatus.textContent = activeFilter ? `Filter: ${activeLabel} · Nur Ansicht; Dateiaktionen nach Zurücksetzen.` : "Kein Diagrammfilter";
}
function renderFolders(page: Page | null): void {
  folderPanel.hidden = !page?.folders;
  if (folderPanel.hidden) folderPanel.open = false;
  folderList.replaceChildren();
  if (!page?.folders) { folderText.textContent = "Ordnerstatistik nicht verfügbar"; return; }
  const { groups, otherCount, unknownCount } = page.folders;
  folderText.textContent = `${number.format(page.sourceTotal)} Treffer · direkte Elternordner · Gesamtansicht`;
  if (!folderPanel.open) return;
  for (const group of groups) {
    const item = document.createElement("li");
    const label = document.createElement("span");
    label.textContent = group.label;
    label.title = group.label;
    const count = document.createElement("strong");
    count.textContent = number.format(group.count);
    item.append(label, count);
    folderList.append(item);
  }
  for (const [label, count] of [["Weitere Ordner", otherCount], ["Unbekannter Ordner", unknownCount]] as const) {
    if (!count) continue;
    const item = document.createElement("li");
    item.textContent = `${label}: ${number.format(count)}`;
    folderList.append(item);
  }
}
let renderedSummaryKey = "";
function renderSummary(page: Page | null): void {
  summaryPanel.hidden = !page?.summary;
  if (summaryPanel.hidden) summaryPanel.open = false;
  const key = JSON.stringify([page?.filtered ? page.session.slice(7) : page?.session, page?.summary, page?.sourceTotal, page?.searching, page?.limitReached, summaryMode.value]);
  if (key === renderedSummaryKey) return;
  renderedSummaryKey = key;
  summaryChart.replaceChildren();
  summaryLegend.replaceChildren();
  if (!page?.summary) {
    summaryText.textContent = "Statistik nicht verfügbar";
    summaryChart.setAttribute("aria-label", "Statistik nicht verfügbar");
    return;
  }
  const s = page.summary;
  const prefix = page.searching ? "Zwischenstand" : page.limitReached ? "Begrenzt" : "Alle angezeigten Treffer";
  summaryText.textContent = `${prefix}: ${number.format(page.sourceTotal)} · bekannte Größe: ${s.totalBytes === Number.MAX_SAFE_INTEGER ? "mindestens " : ""}${bytes(s.totalBytes)}`;
  const mode: InsightMode = summaryMode.value === "year" ? "year" : summaryMode.value === "size" ? "size" : "type";
  const groups = detachedSummaryGroups(s, mode);
  for (const [index, group] of groups.entries()) {
    if (!group.count) continue;
    const segment = document.createElement("span");
    segment.className = "insights-chart-segment";
    segment.style.flex = `0 0 ${100 * group.count / page.sourceTotal}%`;
    segment.style.backgroundColor = group.color;
    segment.setAttribute("aria-hidden", "true");
    summaryChart.append(segment);
    const item = document.createElement("li");
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = `${group.label}: ${number.format(group.count)}`;
    const filter = chartFilterAt(s, mode, index);
    button.disabled = busy || !filter;
    const applyFilter = () => {
      if (!filter || busy || stopped || document.hidden || !current) return;
      const session = current.filtered ? activeFilter?.session : current.session;
      const renderedSession = page.filtered ? page.session.slice(7) : page.session;
      if (!session || session !== renderedSession) return;
      activeFilter = { session, filter };
      activeLabel = group.label;
      void refresh(0);
    };
    button.addEventListener("click", applyFilter);
    segment.title = button.textContent;
    segment.classList.add("detached-filter-segment");
    segment.addEventListener("click", applyFilter);
    item.append(button);
    summaryLegend.append(item);
  }
  summaryChart.setAttribute("aria-label", groups.map(g => `${g.label}: ${number.format(g.count)}`).join(", "));
}
folderPanel.addEventListener("toggle", () => renderFolders(current));
summaryMode.addEventListener("change", () => { renderSummary(current); controls(); });
clearFilter.addEventListener("click", () => {
  if (busy || stopped || document.hidden || !activeFilter) return;
  activeFilter = undefined;
  activeLabel = "";
  void refresh(0);
});
function render(page: Page): void {
  const previous = current;
  current = page;
  if (!page.filtered) { activeFilter = undefined; activeLabel = ""; }
  renderSummary(page);
  renderFolders(page);
  document.body.dataset.theme = page.theme;
  ui.count.textContent = number.format(page.total) + (page.filtered ? " von " + number.format(page.sourceTotal) : "") + " Treffer";
  selectedCount.textContent = number.format(page.actions.selectedCount) + " ausgewählt";
  ui.range.textContent = page.rows.length ? number.format(page.offset + 1) + "–" + number.format(page.offset + page.rows.length) : "Keine Treffer";
  ui.status.dataset.error = "false";
  ui.status.textContent = page.searching ? "Suche läuft · Teilergebnisse" : page.limitReached ? "Treffergrenze erreicht · Liste unvollständig" : "Verbunden · Auswahl synchronisiert";
  if (page.selectionApplied === false) {
    ui.status.dataset.error = "true";
    ui.status.textContent = "Auswahl nicht übernommen · Trefferliste wurde geändert oder ist beschäftigt. Bitte erneut wählen.";
  }
  if (page.actionApplied !== null) {
    ui.status.dataset.error = String(!page.actionApplied);
    ui.status.textContent = page.actionApplied ? "Bestätigung im Hauptfenster geöffnet" : "Aktion nicht verfügbar · Auswahl oder Hauptfenster prüfen";
  }
  if (previous?.session === page.session && previous.revision === page.revision && previous.offset === page.offset && previous.theme === page.theme && !page.filtered && !previous.filtered) return;
  const fragment = document.createDocumentFragment();
  for (const row of page.rows) {
    const tr = document.createElement("tr");
    tr.dataset.selected = String(row.selected);
    tr.dataset.previewed = String(row.previewed);
    const file = cell(row.name + (row.nameTruncated ? "…" : ""));
    const path = document.createElement("span");
    path.className = "detached-path";
    path.textContent = row.path + (row.pathTruncated ? "…" : "");
    file.append(path);
    const choice = document.createElement("input");
    choice.type = "checkbox";
    choice.checked = row.selected;
    choice.setAttribute("aria-label", "Auswählen: " + row.name);
    choice.addEventListener("click", (event) => {
      event.preventDefault();
      if (busy || stopped || activeFilter || page.filtered || current?.session !== page.session || current.revision !== page.revision) return;
      void refresh(page.offset, { session: page.session, revision: page.revision, index: row.index, selected: !row.selected });
    });
    const selectionCell = cell("");
    selectionCell.append(choice);
    tr.append(selectionCell, file, cell(kindLabel[row.kind]), cell(bytes(row.sizeBytes)), cell(formatResultRowDate(row.modifiedAt)));
    fragment.append(tr);
  }
  ui.rows.replaceChildren(fragment);
}
function schedule(): void {
  window.clearTimeout(timer);
  if (!stopped && !document.hidden) timer = window.setTimeout(() => { void refresh(current?.offset ?? 0); }, current?.searching ? 1000 : 2500);
}
async function refresh(offset: number, selection?: ResultWindowSelection, action?: DetachedActionIntent): Promise<void> {
  if (busy || stopped || document.hidden || (activeFilter && (selection || action))) return;
  window.clearTimeout(timer);
  busy = true;
  controls();
  try {
    let result = await request(offset, selection, action, activeFilter);
    if (!validPage(result)) throw new Error("Ungültige Trefferantwort");
    if (current && result.session !== current.session && result.offset !== 0) {
      result = await request(0, undefined, undefined, activeFilter);
      if (!validPage(result)) throw new Error("Ungültige Trefferantwort");
    }
    if (result.filtered && (!activeFilter || result.session !== "filter:" + activeFilter.session)) throw new Error("Ungültige Filterantwort");
    if (!stopped) render(result);
  } catch {
    current = null;
    activeFilter = undefined;
    activeLabel = "";
    renderSummary(null);
    renderFolders(null);
    ui.rows.replaceChildren();
    ui.count.textContent = "–";
    selectedCount.textContent = "– ausgewählt";
    ui.range.textContent = "Keine Seite";
    ui.status.dataset.error = "true";
    ui.status.textContent = "Verbindung unterbrochen · Hauptfenster prüfen";
  } finally {
    busy = false;
    controls();
    schedule();
  }
}
for (const kind of actionKinds) actionButtons[kind].addEventListener("click", () => {
  const page = current;
  if (page?.actions[kind] && !busy && !activeFilter && !page.filtered) void refresh(page.offset, undefined, { session: page.session, revision: page.revision, action: kind });
});
ui.prev.addEventListener("click", () => { void refresh(Math.max(0, (current?.offset ?? 0) - RESULT_WINDOW_PAGE_SIZE)); });
ui.next.addEventListener("click", () => { if (current?.nextOffset != null) void refresh(current.nextOffset); });
ui.refresh.addEventListener("click", () => { void refresh(current?.offset ?? 0); });
document.addEventListener("visibilitychange", () => { if (document.hidden) window.clearTimeout(timer); else void refresh(current?.offset ?? 0); });
window.addEventListener("pagehide", () => { stopped = true; window.clearTimeout(timer); }, { once: true });
void refresh(0);
