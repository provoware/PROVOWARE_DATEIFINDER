// Pure comparison helpers; folder statistics use lossless keys when available.
export type SortMode =
  | "name-asc" | "name-desc" | "size-asc" | "size-desc"
  | "modified-asc" | "modified-desc" | "created-asc" | "created-desc"
  | "folder-asc" | "folder-desc" | "type-asc" | "type-desc"
  | "owner-asc" | "owner-desc" | "count-asc" | "count-desc";

export interface SortableResult {
  displayName: string;
  path: string;
  pathKey: string;
  extension: string;
  sizeBytes: number;
  modifiedAt: number | null;
  createdAt?: number | null;
  ownerUid?: number | null;
  folderPath?: string;
  folderKey?: string;
}

const collator = new Intl.Collator("de", { numeric: true, sensitivity: "base" });
const lexical = (a: string, b: string): number => a < b ? -1 : a > b ? 1 : 0;
const textOrder = (a: string, b: string): number => collator.compare(a, b) || lexical(a, b);
const folderPath = (file: SortableResult): string => file.folderPath ?? file.path.slice(0, Math.max(file.path.lastIndexOf("/"), file.path.lastIndexOf("\\")));
export const folderKey = (file: SortableResult): string => file.folderKey ?? folderPath(file);

export function folderCounts(items: readonly SortableResult[]): Map<string, number> {
  const counts = new Map<string, number>();
  for (const item of items) {
    const key = folderKey(item);
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  return counts;
}

export function isFolderCountSort(mode: SortMode): boolean {
  return mode === "count-asc" || mode === "count-desc";
}

function validDate(value: number | null | undefined): number | null {
  return typeof value === "number" && Number.isFinite(value) && Math.abs(value) <= 8.64e15 ? value : null;
}

function numeric(a: number | null | undefined, b: number | null | undefined, direction: number): number {
  const aa = typeof a === "number" && Number.isFinite(a) ? a : null;
  const bb = typeof b === "number" && Number.isFinite(b) ? b : null;
  if (aa === null) return bb === null ? 0 : 1;
  if (bb === null) return -1;
  return direction * (aa - bb);
}

export function compareResults(mode: SortMode, counts?: ReadonlyMap<string, number>): (a: SortableResult, b: SortableResult) => number {
  const direction = mode.endsWith("-desc") ? -1 : 1;
  return (a, b) => {
    let order = 0;
    switch (mode) {
      case "name-asc": case "name-desc":
        order = direction * textOrder(a.displayName, b.displayName);
        break;
      case "size-asc": case "size-desc":
        order = numeric(a.sizeBytes, b.sizeBytes, direction);
        break;
      case "modified-asc": case "modified-desc":
        order = numeric(validDate(a.modifiedAt), validDate(b.modifiedAt), direction);
        break;
      case "created-asc": case "created-desc":
        order = numeric(validDate(a.createdAt), validDate(b.createdAt), direction);
        break;
      case "folder-asc": case "folder-desc":
        order = direction * (textOrder(folderPath(a), folderPath(b)) || lexical(folderKey(a), folderKey(b)));
        break;
      case "type-asc": case "type-desc":
        order = direction * collator.compare(a.extension.toLowerCase(), b.extension.toLowerCase());
        break;
      case "owner-asc": case "owner-desc":
        order = numeric(a.ownerUid, b.ownerUid, direction);
        break;
      case "count-asc": case "count-desc":
        order = numeric(counts?.get(folderKey(a)), counts?.get(folderKey(b)), direction)
          || textOrder(folderPath(a), folderPath(b)) || lexical(folderKey(a), folderKey(b));
        break;
    }
    return order || textOrder(a.displayName, b.displayName) || lexical(a.pathKey, b.pathKey);
  };
}

export function sortResults<T extends SortableResult>(items: readonly T[], mode: SortMode): T[] {
  return [...items].sort(compareResults(mode, isFolderCountSort(mode) ? folderCounts(items) : undefined));
}

export function mergeSortedResults<T extends SortableResult>(existing: T[], incoming: readonly T[], mode: SortMode): T[] {
  if (existing.length === 0) return sortResults(incoming, mode);
  if (incoming.length === 0) return existing;
  // Folder counts change with each batch; a linear merge would use obsolete ranks.
  if (isFolderCountSort(mode)) return sortResults([...existing, ...incoming], mode);

  const compare = compareResults(mode);
  const right = sortResults(incoming, mode);
  const merged = new Array<T>(existing.length + right.length);
  let leftIndex = 0;
  let rightIndex = 0;
  let targetIndex = 0;

  while (leftIndex < existing.length && rightIndex < right.length) {
    const leftItem = existing[leftIndex]!;
    const rightItem = right[rightIndex]!;
    if (compare(leftItem, rightItem) <= 0) {
      merged[targetIndex++] = leftItem;
      leftIndex += 1;
    } else {
      merged[targetIndex++] = rightItem;
      rightIndex += 1;
    }
  }
  while (leftIndex < existing.length) {
    merged[targetIndex++] = existing[leftIndex]!;
    leftIndex += 1;
  }
  while (rightIndex < right.length) {
    merged[targetIndex++] = right[rightIndex]!;
    rightIndex += 1;
  }

  return merged;
}
