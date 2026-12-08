/** Detached windows may propose an action, never perform it or supply file paths. */
export type DetachedAction = "copy" | "move" | "zip" | "trash";

export interface DetachedActionIntent {
  session: string;
  revision: number;
  action: DetachedAction;
}

export interface DetachedActionContext {
  session: string;
  revision: number;
  searching: boolean;
  fileActionBusy: boolean;
  dialogOpen: boolean;
  hasRoot: boolean;
  canPickFolder: boolean;
  platform: string;
  selectedCount: number;
  previewIsSelected: boolean;
  previewHasIdentity: boolean;
}

export interface DetachedActionAvailability {
  selectedCount: number;
  copy: boolean;
  move: boolean;
  zip: boolean;
  trash: boolean;
}

export function detachedActionAvailability(context: DetachedActionContext): DetachedActionAvailability {
  const count = context.selectedCount;
  const validCount = Number.isSafeInteger(count) && count >= 0 && count <= 20_000;
  const ready = validCount && count > 0 && count <= 100 && !context.searching
    && !context.fileActionBusy && !context.dialogOpen && context.hasRoot && context.canPickFolder
    && ["linux", "windows", "macos"].includes(context.platform.toLowerCase());
  return {
    selectedCount: validCount ? count : 0,
    copy: ready, move: ready, zip: ready,
    trash: ready && count === 1 && context.previewIsSelected && context.previewHasIdentity
      && context.platform.toLowerCase() === "linux",
  };
}

/** Return a confirmation-dialog request, not an execution command.
 * Reject old revisions even if the same number of files remains selected.
 */
export function resolveDetachedAction(
  context: DetachedActionContext, value: unknown,
): { kind: DetachedAction; previewOnly: boolean } | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const intent = value as Partial<DetachedActionIntent>;
  const keys = Object.keys(value);
  if (keys.length !== 3 || !keys.every(key => ["session", "revision", "action"].includes(key))
    || typeof intent.session !== "string" || !intent.session || intent.session.length > 128
    || intent.session !== context.session
    || typeof intent.revision !== "number" || !Number.isSafeInteger(intent.revision)
    || intent.revision < 0 || intent.revision !== context.revision
    || (intent.action !== "copy" && intent.action !== "move" && intent.action !== "zip" && intent.action !== "trash")) return null;
  if (!detachedActionAvailability(context)[intent.action]) return null;
  return { kind: intent.action, previewOnly: intent.action === "trash" };
}
