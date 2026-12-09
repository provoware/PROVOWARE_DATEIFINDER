import { expect, test } from "@playwright/test";
import { detachedActionAvailability, resolveDetachedAction, type DetachedActionContext } from "../../../src/result-window-action";

const context: DetachedActionContext = {
  session: "session-a", revision: 12, searching: false, fileActionBusy: false,
  dialogOpen: false, hasRoot: true, canPickFolder: true, platform: "linux",
  selectedCount: 1, previewIsSelected: true, previewHasIdentity: true,
};
const request = { session: "session-a", revision: 12, action: "copy" };

test("detached actions resolve only to existing confirmation dialogs", () => {
  for (const action of ["copy", "move", "zip"] as const) {
    expect(resolveDetachedAction(context, { ...request, action })).toEqual({ kind: action, previewOnly: false });
  }
  expect(resolveDetachedAction(context, { ...request, action: "trash" })).toEqual({ kind: "trash", previewOnly: true });
});

test("detached action guard rejects stale selection, foreign sessions and injected parameters", () => {
  for (const invalid of [
    null, [], {}, { ...request, revision: 11 }, { ...request, revision: 12.5 },
    { ...request, session: "session-b" }, { ...request, action: "delete" },
    { ...request, path: "/tmp/test" }, { ...request, destination: "/tmp/test" },
    { ...request, execute: true },
  ]) expect(resolveDetachedAction(context, invalid)).toBeNull();
});

test("detached actions refuse unavailable or unsafe application state", () => {
  for (const change of [
    { searching: true }, { fileActionBusy: true }, { dialogOpen: true },
    { hasRoot: false }, { canPickFolder: false }, { selectedCount: 0 },
    { selectedCount: 101 }, { selectedCount: -1 }, { selectedCount: 1.5 },
    { platform: "android" },
  ]) {
    const blocked = { ...context, ...change };
    expect(resolveDetachedAction(blocked, request)).toBeNull();
    expect(detachedActionAvailability(blocked).trash).toBe(false);
  }
  expect(resolveDetachedAction({ ...context, selectedCount: 100 }, request)).not.toBeNull();
  for (const change of [{ selectedCount: 2 }, { previewIsSelected: false }, { previewHasIdentity: false }, { platform: "windows" }]) {
    expect(resolveDetachedAction({ ...context, ...change }, { ...request, action: "trash" })).toBeNull();
  }
});
