import { readResultWindowPage, type ResultWindowSource } from "./result-window-page";

type LiveSource = Omit<ResultWindowSource, "session" | "revision">;

/** Main-window authority for read-only pages. No second result store.
 * Mutations must invalidate synchronously, before returning to the event loop.
 */
export function createResultWindowState(readLive: () => LiveSource, newSession: () => string) {
  let session = newSession();
  let revision = 0;
  const reset = () => {
    session = newSession();
    revision = 0;
  };
  const invalidate = () => {
    if (revision === Number.MAX_SAFE_INTEGER) reset();
    else revision++;
  };
  const describe = () => {
    const source = readLive();
    return { session, revision, total: source.rows.length, searching: source.searching,
      limitReached: source.limitReached };
  };
  const readPage = (request: unknown) =>
    readResultWindowPage({ ...readLive(), session, revision }, request);
  return { reset, invalidate, describe, readPage };
}
