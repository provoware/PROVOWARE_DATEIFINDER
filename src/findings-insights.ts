// Kleine, inkrementelle Auswertung der tatsächlich übermittelten Suchtreffer.
// Die grafische Anzeige benötigt weder eine weitere Dateisuche noch eine Bibliothek.
export type InsightMode = "type" | "year" | "size";

export interface InsightFile {
  kind: string;
  sizeBytes: number;
  modifiedAt: number | null;
}

export interface InsightGroup {
  label: string;
  count: number;
  color: string;
}

export interface FindingsStats {
  total: number;
  totalBytes: number;
  kinds: Map<string, number>;
  years: Map<string, number>;
  sizes: Map<string, number>;
}

const KIND_GROUPS = [
  { key: "image", label: "Bilder", color: "#2da9d6" },
  { key: "document", label: "Dokumente", color: "#f25a71" },
  { key: "audio", label: "Audio", color: "#a36beb" },
  { key: "text", label: "Sonstige", color: "#69ae7e" },
] as const;

const SIZE_GROUPS = [
  { key: "empty", label: "0 Byte", color: "#83a5b4" },
  { key: "small", label: "Unter 1 MB", color: "#2da9d6" },
  { key: "medium", label: "1–10 MB", color: "#69ae7e" },
  { key: "large", label: "10–100 MB", color: "#e9bd59" },
  { key: "huge", label: "100 MB–1 GB", color: "#f08f57" },
  { key: "giant", label: "Ab 1 GB", color: "#a36beb" },
  { key: "unknown", label: "Unbekannt", color: "#9cabb5" },
] as const;

const YEAR_COLORS = ["#2da9d6", "#69ae7e", "#e9bd59", "#a36beb", "#f08f57", "#b17f9b", "#83a5b4"];
const MIB = 1024 * 1024;

export function createFindingsStats(): FindingsStats {
  return { total: 0, totalBytes: 0, kinds: new Map(), years: new Map(), sizes: new Map() };
}

function increment(map: Map<string, number>, key: string): void {
  map.set(key, (map.get(key) ?? 0) + 1);
}

export function sizeGroup(bytes: number): string {
  if (!Number.isSafeInteger(bytes) || bytes < 0) return "unknown";
  if (bytes === 0) return "empty";
  if (bytes < MIB) return "small";
  if (bytes < 10 * MIB) return "medium";
  if (bytes < 100 * MIB) return "large";
  if (bytes < 1024 * MIB) return "huge";
  return "giant";
}

export function modifiedYear(epochMs: number | null): string {
  if (epochMs === null || !Number.isFinite(epochMs)) return "unknown";
  const year = new Date(epochMs).getFullYear();
  return Number.isFinite(year) ? String(year) : "unknown";
}

export function addFindingsBatch(stats: FindingsStats, items: readonly InsightFile[]): void {
  for (const file of items) {
    stats.total += 1;
    if (Number.isSafeInteger(file.sizeBytes) && file.sizeBytes >= 0) {
      // Bei beschädigten Daten keine ungenauen Summen bilden.
      stats.totalBytes = Math.min(Number.MAX_SAFE_INTEGER, stats.totalBytes + file.sizeBytes);
    }
    increment(stats.kinds, KIND_GROUPS.some((group) => group.key === file.kind) ? file.kind : "text");
    increment(stats.years, modifiedYear(file.modifiedAt));
    increment(stats.sizes, sizeGroup(file.sizeBytes));
  }
}

export function insightGroups(stats: FindingsStats, mode: InsightMode): InsightGroup[] {
  if (mode === "type") {
    return KIND_GROUPS.filter((group) => stats.kinds.has(group.key)).map((group) => ({
      label: group.label, count: stats.kinds.get(group.key)!, color: group.color,
    }));
  }
  if (mode === "size") {
    return SIZE_GROUPS.filter((group) => stats.sizes.has(group.key)).map((group) => ({
      label: group.label, count: stats.sizes.get(group.key)!, color: group.color,
    }));
  }

  // Höchstens fünf einzelne Jahre; ältere Treffer und unbekannte Daten bleiben sichtbar.
  const years = [...stats.years.keys()].filter((key) => key !== "unknown")
    .sort((a, b) => Number(b) - Number(a));
  const groups: InsightGroup[] = years.slice(0, 5).map((year, index) => ({
    label: year, count: stats.years.get(year)!, color: YEAR_COLORS[index]!,
  }));
  const olderCount = years.slice(5).reduce((sum, year) => sum + stats.years.get(year)!, 0);
  if (olderCount > 0) groups.push({ label: "Ältere", count: olderCount, color: YEAR_COLORS[5]! });
  const unknownCount = stats.years.get("unknown") ?? 0;
  if (unknownCount > 0) groups.push({ label: "Ohne Datum", count: unknownCount, color: YEAR_COLORS[6]! });
  return groups;
}

/** Compact all-results summary; never scan again or expose file identities. */
export interface DetachedFindingsSummary {
  image: number;
  document: number;
  audio: number;
  other: number;
  totalBytes: number;
  years: { year: number; count: number }[];
  olderYears: number;
  undated: number;
  sizes: number[];
}

export function detachedFindingsSummary(stats: FindingsStats, expectedTotal: number): DetachedFindingsSummary | null {
  const years = insightGroups(stats, "year");
  const summary: DetachedFindingsSummary = {
    image: stats.kinds.get("image") ?? 0, document: stats.kinds.get("document") ?? 0,
    audio: stats.kinds.get("audio") ?? 0, other: stats.kinds.get("text") ?? 0,
    totalBytes: stats.totalBytes,
    years: years.filter(g => g.label !== "Ältere" && g.label !== "Ohne Datum").map(g => ({ year: Number(g.label), count: g.count })),
    olderYears: years.find(g => g.label === "Ältere")?.count ?? 0,
    undated: years.find(g => g.label === "Ohne Datum")?.count ?? 0,
    sizes: SIZE_GROUPS.map(g => stats.sizes.get(g.key) ?? 0),
  };
  return stats.total === expectedTotal && validDetachedFindingsSummary(summary, expectedTotal) ? summary : null;
}

export function validDetachedFindingsSummary(value: unknown, total: number): value is DetachedFindingsSummary {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const s = value as DetachedFindingsSummary;
  const counts = [s.image, s.document, s.audio, s.other];
  const count = (n: unknown): n is number => typeof n === "number" && Number.isSafeInteger(n) && n >= 0 && n <= total;
  if (!Number.isSafeInteger(total) || total < 0 || total > 20_000
    || Object.keys(value).length !== 9 || !counts.every(count) || counts.reduce((sum, n) => sum + n, 0) !== total
    || !Number.isSafeInteger(s.totalBytes) || s.totalBytes < 0
    || !Array.isArray(s.years) || s.years.length > 5 || !count(s.olderYears) || !count(s.undated)
    || (s.olderYears > 0 && s.years.length !== 5)
    || !Array.isArray(s.sizes) || s.sizes.length !== SIZE_GROUPS.length || !s.sizes.every(count)) return false;
  let previous = Infinity;
  let yearTotal = s.olderYears + s.undated;
  for (const entry of s.years) {
    if (!entry || typeof entry !== "object" || Object.keys(entry).length !== 2
      || !Number.isSafeInteger(entry.year) || Math.abs(entry.year) > 300_000 || entry.year >= previous
      || !count(entry.count) || entry.count === 0) return false;
    previous = entry.year;
    yearTotal += entry.count;
  }
  return yearTotal === total && s.sizes.reduce((sum, n) => sum + n, 0) === total;
}

/** Labels and colors are local constants, never supplied through IPC. */
export function detachedSummaryGroups(s: DetachedFindingsSummary, mode: InsightMode): InsightGroup[] {
  if (mode === "type") {
    return KIND_GROUPS.map(g => ({ label: g.label, count: s[g.key === "text" ? "other" : g.key], color: g.color }));
  }
  if (mode === "size") {
    const labels = ["0 Byte", "Unter 1 MiB", "1–10 MiB", "10–100 MiB", "100 MiB–1 GiB", "Ab 1 GiB", "Unbekannt"];
    return SIZE_GROUPS.map((g, i) => ({ label: labels[i]!, count: s.sizes[i]!, color: g.color }));
  }
  return [
    ...s.years.map((g, i) => ({ label: String(g.year), count: g.count, color: YEAR_COLORS[i]! })),
    { label: "Ältere", count: s.olderYears, color: YEAR_COLORS[5]! },
    { label: "Ohne Datum", count: s.undated, color: YEAR_COLORS[6]! },
  ];
}
