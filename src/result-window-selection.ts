import { RESULT_WINDOW_MAX_RESULTS, RESULT_WINDOW_PAGE_SIZE } from "./result-window-page";

export interface ResultWindowSelection {
  session: string;
  revision: number;
  index: number;
  selected: boolean;
}

/** Resolve presentation coordinates only against the exact current snapshot.
 * This never accepts a path, identity token or direct filesystem operation.
 */
export function resolveResultWindowSelection(
  snapshot: { session: string; revision: number; total: number },
  rows: readonly { id: string }[],
  offset: number,
  value: unknown,
): { id: string; selected: boolean } | null {
  if (!value || typeof value !== "object") return null;
  const selection = value as Partial<ResultWindowSelection>;
  if (typeof selection.session !== "string" || selection.session !== snapshot.session
      || selection.session.length === 0 || selection.session.length > 128
      || !Number.isSafeInteger(selection.revision) || selection.revision !== snapshot.revision
      || typeof selection.index !== "number" || !Number.isSafeInteger(selection.index)
      || !Number.isSafeInteger(offset) || offset < 0 || offset % RESULT_WINDOW_PAGE_SIZE !== 0
      || selection.index < offset || selection.index >= offset + RESULT_WINDOW_PAGE_SIZE
      || selection.index >= snapshot.total || selection.index >= RESULT_WINDOW_MAX_RESULTS
      || typeof selection.selected !== "boolean" || rows.length !== snapshot.total) return null;
  const row = rows[selection.index];
  return row ? { id: row.id, selected: selection.selected } : null;
}
