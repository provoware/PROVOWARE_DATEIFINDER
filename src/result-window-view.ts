import { invoke } from "@tauri-apps/api/core";
import { formatResultRowDate } from "./date-format";
import { RESULT_WINDOW_PAGE_SIZE, RESULT_WINDOW_MAX_RESULTS, type ResultWindowPage } from "./result-window-page";

import { detachedSummaryGroups, validDetachedFindingsSummary, type DetachedFindingsSummary, type InsightMode } from "./findings-insights";
import type { ResultWindowSelection } from "./result-window-selection";
import type { DetachedAction, DetachedActionIntent, DetachedActionAvailability } from "./result-window-action";

type Page = Extract<ResultWindowPage, { status: "ok" }> & {
  theme: "cyan" | "purple" | "green" | "orange"; selectionApplied: boolean | null;
  actionApplied: boolean | null; actions: DetachedActionAvailability; summary: DetachedFindingsSummary | null;
};
type Request = (offset: number, selection?: ResultWindowSelection, action?: DetachedActionIntent) => Promise<unknown>;
declare global {
  interface Window { __DATEIFINDER_RESULTS_TEST_REQUEST__?: Request }
}
const request: Request = (import.meta.env.MODE === "test" && window.__DATEIFINDER_RESULTS_TEST_REQUEST__)
  || ((offset, selection, action) => action
    ? invoke("request_results_action", { offset, action })
    : selection ? invoke("request_results_selection", { offset, selection })
      : invoke("request_results_page", { offset }));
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
const summaryText = byId("detached-summary-text");
const summaryChart = byId("detached-summary-chart");
const summaryLegend = byId("detached-summary-legend");
const summaryMode = byId<HTMLSelectElement>("detached-summary-mode");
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
    || (p.summary !== null && !validDetachedFindingsSummary(p.summary, p.total))
    || !p.actions || !integer(p.actions.selectedCount, RESULT_WINDOW_MAX_RESULTS)
    || actionKinds.some(kind => typeof p.actions[kind] !== "boolean")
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
let busy = false;
let stopped = false;
let timer: number | undefined;
function controls(): void {
  ui.prev.disabled = busy || !current || current.offset === 0;
  ui.next.disabled = busy || !current || current.nextOffset === null;
  ui.refresh.disabled = busy;
  for (const kind of actionKinds) actionButtons[kind].disabled = busy || !current?.actions[kind];
  for (const checkbox of ui.rows.querySelectorAll<HTMLInputElement>("input[type=checkbox]")) checkbox.disabled = busy;
}
function renderSummary(page: Page | null): void {
  summaryChart.replaceChildren();
  summaryLegend.replaceChildren();
  if (!page?.summary) {
    summaryText.textContent = "Statistik nicht verfügbar";
    summaryChart.setAttribute("aria-label", "Statistik nicht verfügbar");
    return;
  }
  const s = page.summary;
  const prefix = page.searching ? "Zwischenstand" : page.limitReached ? "Begrenzt" : "Alle angezeigten Treffer";
  summaryText.textContent = `${prefix}: ${number.format(page.total)} · bekannte Größe: ${s.totalBytes === Number.MAX_SAFE_INTEGER ? "mindestens " : ""}${bytes(s.totalBytes)}`;
  const mode: InsightMode = summaryMode.value === "year" ? "year" : summaryMode.value === "size" ? "size" : "type";
  const groups = detachedSummaryGroups(s, mode);
  for (const group of groups) {
    if (!group.count) continue;
    const segment = document.createElement("span");
    segment.className = "insights-chart-segment";
    segment.style.flex = `0 0 ${100 * group.count / page.total}%`;
    segment.style.backgroundColor = group.color;
    segment.setAttribute("aria-hidden", "true");
    summaryChart.append(segment);
    const item = document.createElement("li");
    item.textContent = `${group.label}: ${number.format(group.count)}`;
    summaryLegend.append(item);
  }
  summaryChart.setAttribute("aria-label", groups.map(g => `${g.label}: ${number.format(g.count)}`).join(", "));
}
summaryMode.addEventListener("change", () => renderSummary(current));
function render(page: Page): void {
  const previous = current;
  current = page;
  renderSummary(page);
  document.body.dataset.theme = page.theme;
  ui.count.textContent = number.format(page.total) + " Treffer";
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
  if (previous?.session === page.session && previous.revision === page.revision && previous.offset === page.offset && previous.theme === page.theme) return;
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
      if (busy || stopped || current?.session !== page.session || current.revision !== page.revision) return;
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
  if (busy || stopped || document.hidden) return;
  window.clearTimeout(timer);
  busy = true;
  controls();
  try {
    let result = await request(offset, selection, action);
    if (!validPage(result)) throw new Error("Ungültige Trefferantwort");
    if (current && result.session !== current.session && result.offset !== 0) {
      result = await request(0);
      if (!validPage(result)) throw new Error("Ungültige Trefferantwort");
    }
    if (!stopped) render(result);
  } catch {
    current = null;
    renderSummary(null);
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
  if (page?.actions[kind] && !busy) void refresh(page.offset, undefined, { session: page.session, revision: page.revision, action: kind });
});
ui.prev.addEventListener("click", () => { void refresh(Math.max(0, (current?.offset ?? 0) - RESULT_WINDOW_PAGE_SIZE)); });
ui.next.addEventListener("click", () => { if (current?.nextOffset != null) void refresh(current.nextOffset); });
ui.refresh.addEventListener("click", () => { void refresh(current?.offset ?? 0); });
document.addEventListener("visibilitychange", () => { if (document.hidden) window.clearTimeout(timer); else void refresh(current?.offset ?? 0); });
window.addEventListener("pagehide", () => { stopped = true; window.clearTimeout(timer); }, { once: true });
void refresh(0);
