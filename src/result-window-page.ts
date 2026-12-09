/** Read-only projection for a separate results view. No filesystem authority.
 * The main window must advance its revision on every order/selection/preview
 * or search-state change; the session must change when a search is replaced.
 * Page positions are presentation coordinates, never file-action identifiers.
 */
export const RESULT_WINDOW_PAGE_SIZE = 64;
export const RESULT_WINDOW_MAX_RESULTS = 20_000;

export interface ResultWindowSourceRow {
  id: string;
  displayName: string;
  path: string;
  kind: string;
  sizeBytes: number;
  modifiedAt: number | null;
}

export interface ResultWindowSource {
  session: string;
  revision: number;
  rows: readonly ResultWindowSourceRow[];
  selectedIds: ReadonlySet<string>;
  previewId: string | null;
  searching: boolean;
  limitReached: boolean;
}

export interface ResultWindowRequest {
  session: string;
  revision: number;
  offset: number;
}

export interface ResultWindowDisplayRow {
  index: number;
  name: string;
  path: string;
  nameTruncated: boolean;
  pathTruncated: boolean;
  kind: "image" | "document" | "audio" | "text" | "other";
  sizeBytes: number | null;
  modifiedAt: number | null;
  selected: boolean;
  previewed: boolean;
}

export type ResultWindowPage =
  | { status: "invalid" | "stale" }
  | {
      status: "ok";
      session: string;
      revision: number;
      offset: number;
      total: number;
      nextOffset: number | null;
      searching: boolean;
      limitReached: boolean;
      rows: ResultWindowDisplayRow[];
    };

function validSession(value: unknown): value is string {
  return typeof value === "string" && value.length > 0 && value.length <= 128;
}

function validRevision(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

/** Bound UTF-16 length, preserving the last complete surrogate pair. */
function clipped(value: string, limit: number): string {
  if (value.length <= limit) return value;
  let end = limit;
  const last = value.charCodeAt(end - 1);
  if (last >= 0xd800 && last <= 0xdbff) end--;
  return value.slice(0, end);
}

export function readResultWindowPage(
  source: ResultWindowSource,
  request: unknown,
): ResultWindowPage {
  if (!request || typeof request !== "object") return { status: "invalid" };
  const query = request as Partial<ResultWindowRequest>;
  if (!validSession(query.session) || !validRevision(query.revision)
      || typeof query.offset !== "number" || !Number.isSafeInteger(query.offset)
      || query.offset < 0 || query.offset > RESULT_WINDOW_MAX_RESULTS
      || !validSession(source.session) || !validRevision(source.revision)
      || source.rows.length > RESULT_WINDOW_MAX_RESULTS) {
    return { status: "invalid" };
  }
  if (query.session !== source.session || query.revision !== source.revision) {
    return { status: "stale" };
  }
  const total = source.rows.length;
  const offset = query.offset;
  if (offset > total) return { status: "invalid" };
  const end = Math.min(total, offset + RESULT_WINDOW_PAGE_SIZE);
  const rows: ResultWindowDisplayRow[] = [];
  for (let index = offset; index < end; index++) {
    const row = source.rows[index];
    if (!row) return { status: "invalid" };
    const kind = row.kind === "image" || row.kind === "document"
      || row.kind === "audio" || row.kind === "text" ? row.kind : "other";
    const name = clipped(row.displayName, 256);
    const path = clipped(row.path, 1024);
    rows.push({
      index, name, path,
      nameTruncated: name.length < row.displayName.length,
      pathTruncated: path.length < row.path.length,
      kind,
      sizeBytes: Number.isSafeInteger(row.sizeBytes) && row.sizeBytes >= 0 ? row.sizeBytes : null,
      modifiedAt: typeof row.modifiedAt === "number" && Number.isFinite(row.modifiedAt)
        && Math.abs(row.modifiedAt) <= 8.64e15 ? row.modifiedAt : null,
      selected: source.selectedIds.has(row.id),
      previewed: source.previewId === row.id,
    });
  }
  return {
    status: "ok", session: source.session, revision: source.revision,
    offset, total, nextOffset: end < total ? end : null,
    searching: source.searching, limitReached: source.limitReached, rows,
  };
}
