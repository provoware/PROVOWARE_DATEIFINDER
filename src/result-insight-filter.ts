import { modifiedYear, sizeGroup, type InsightFile, type InsightMode, type DetachedFindingsSummary } from "./findings-insights";
import { RESULT_WINDOW_MAX_RESULTS } from "./result-window-page";

const TYPES = ["image", "document", "audio", "other"] as const;
const SIZES = ["empty", "small", "medium", "large", "huge", "giant", "unknown"] as const;
type TypeKey = typeof TYPES[number];
type SizeKey = typeof SIZES[number];

export type ChartFilter =
  | { mode: "type"; key: TypeKey }
  | { mode: "size"; key: SizeKey }
  | { mode: "year"; key: "unknown" }
  | { mode: "year" | "older"; key: number };

/** No arbitrary text, paths or file identifiers are accepted by chart filters. */
export function parseChartFilter(value: unknown): ChartFilter | null {
  if (!value || typeof value !== "object" || Array.isArray(value) || Object.keys(value).length !== 2) return null;
  const { mode, key } = value as { mode?: unknown; key?: unknown };
  if (mode === "type" && TYPES.some(t => t === key)) return { mode, key: key as TypeKey };
  if (mode === "size" && SIZES.some(s => s === key)) return { mode, key: key as SizeKey };
  if (mode === "year" && key === "unknown") return { mode, key };
  if ((mode === "year" || mode === "older") && typeof key === "number" && Number.isSafeInteger(key) && Math.abs(key) <= 300_000) return { mode, key };
  return null;
}

/** Classification exactly matches the existing aggregate; older uses a fixed cutoff. */
export function matchesChartFilter(row: InsightFile, filter: ChartFilter): boolean {
  if (filter.mode === "type") {
    const kind = row.kind === "image" || row.kind === "document" || row.kind === "audio" ? row.kind : "other";
    return kind === filter.key;
  }
  if (filter.mode === "size") return sizeGroup(row.sizeBytes) === filter.key;
  const year = modifiedYear(row.modifiedAt);
  if (filter.mode === "older") return year !== "unknown" && Number(year) < filter.key;
  return filter.key === "unknown" ? year === "unknown" : year !== "unknown" && Number(year) === filter.key;
}

/** Read-only projection, same original row references and order; never action coordinates. */
export function filterChartRows<T extends InsightFile>(rows: readonly T[], request: unknown): T[] | null {
  const filter = parseChartFilter(request);
  if (!filter || rows.length > RESULT_WINDOW_MAX_RESULTS) return null;
  return rows.filter(row => matchesChartFilter(row, filter));
}

export interface FolderRow {
  folderKey?: string;
  folderPath?: string;
}

export interface FolderGroup {
  /** Internal only. Must not be serialized to the detached window. */
  folderKey: string;
  label: string;
  count: number;
}

export interface FolderGroups {
  groups: FolderGroup[];
  otherCount: number;
  unknownCount: number;
}

export const MAX_FOLDER_GROUPS = 12;

/** Exact parent-folder identity, never grouping by possibly lossy display paths. */
export function groupResultFolders(rows: readonly FolderRow[]): FolderGroups | null {
  if (rows.length > RESULT_WINDOW_MAX_RESULTS) return null;
  const groups = new Map<string, FolderGroup>();
  let unknownCount = 0;
  for (const row of rows) {
    if (!row.folderKey) {
      unknownCount++;
      continue;
    }
    const group = groups.get(row.folderKey);
    if (group) group.count++;
    else groups.set(row.folderKey, { folderKey: row.folderKey, label: row.folderPath || "Ordnername unbekannt", count: 1 });
  }
  const ranked = [...groups.values()].sort((a, b) => b.count - a.count || (a.folderKey < b.folderKey ? -1 : a.folderKey > b.folderKey ? 1 : 0));
  return {
    groups: ranked.slice(0, MAX_FOLDER_GROUPS),
    otherCount: ranked.slice(MAX_FOLDER_GROUPS).reduce((sum, group) => sum + group.count, 0),
    unknownCount,
  };
}

export function chartFilterAt(summary: DetachedFindingsSummary, mode: InsightMode, index: number): ChartFilter | null {
  if (!Number.isSafeInteger(index) || index < 0) return null;
  if (mode === "type") {
    const key = TYPES[index];
    return key ? { mode, key } : null;
  }
  if (mode === "size") {
    const key = SIZES[index];
    return key ? { mode, key } : null;
  }
  const year = summary.years[index]?.year;
  if (year !== undefined) return { mode: "year", key: year };
  if (index === summary.years.length && summary.olderYears > 0) {
    const cutoff = summary.years.at(-1)?.year;
    return cutoff === undefined ? null : { mode: "older", key: cutoff };
  }
  return index === summary.years.length + 1 ? { mode: "year", key: "unknown" } : null;
}

export interface SessionChartFilter {
  session: string;
  filter: ChartFilter;
}
export function parseSessionChartFilter(value: unknown): SessionChartFilter | null {
  if (!value || typeof value !== "object" || Array.isArray(value) || Object.keys(value).length !== 2) return null;
  const { session, filter } = value as { session?: unknown; filter?: unknown };
  const parsed = parseChartFilter(filter);
  return typeof session === "string" && session.length > 0 && session.length <= 100 && parsed
    ? { session, filter: parsed } : null;
}

/** Only bounded display labels leave the main window, never internal folder keys. */
export interface DetachedFolderSummary {
  groups: { label: string; count: number }[];
  otherCount: number;
  unknownCount: number;
}

export function projectFolderSummary(rows: readonly FolderRow[]): DetachedFolderSummary | null {
  const result = groupResultFolders(rows);
  if (!result) return null;
  const summary: DetachedFolderSummary = {
    groups: result.groups.map(group => ({ label: Array.from(group.label).slice(0, 256).join(""), count: group.count })),
    otherCount: result.otherCount,
    unknownCount: result.unknownCount,
  };
  return validFolderSummary(summary, rows.length) ? summary : null;
}

export function validFolderSummary(value: unknown, total: number): value is DetachedFolderSummary {
  if (!value || typeof value !== "object" || Array.isArray(value) || Object.keys(value).length !== 3
    || !Number.isSafeInteger(total) || total < 0 || total > RESULT_WINDOW_MAX_RESULTS) return false;
  const summary = value as DetachedFolderSummary;
  const count = (n: unknown): n is number => typeof n === "number" && Number.isSafeInteger(n) && n >= 0 && n <= total;
  if (!Array.isArray(summary.groups) || summary.groups.length > MAX_FOLDER_GROUPS
    || !count(summary.otherCount) || !count(summary.unknownCount)
    || (summary.otherCount > 0 && summary.groups.length !== MAX_FOLDER_GROUPS)) return false;
  let previous = total;
  let sum = summary.otherCount + summary.unknownCount;
  for (const group of summary.groups) {
    if (!group || typeof group !== "object" || Object.keys(group).length !== 2
      || typeof group.label !== "string" || !group.label || Array.from(group.label).length > 256
      || !count(group.count) || group.count === 0 || group.count > previous) return false;
    previous = group.count;
    sum += group.count;
  }
  return sum === total;
}
