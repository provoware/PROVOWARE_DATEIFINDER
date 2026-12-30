import { createHash } from "node:crypto";

// Conservative prototype: all tracked inputs are included until dependency
// boundaries have been independently validated. No test skipping is enabled.
export function fingerprint({ tree, environment, command, policy }) {
  for (const value of [tree, environment, command, policy]) {
    if (typeof value !== "string" || !value.trim()) throw new Error("Missing fingerprint input");
  }
  if (!/^[a-f0-9]{40}$|^[a-f0-9]{64}$/.test(tree)) throw new Error("Invalid Git tree identity");
  return createHash("sha256").update(JSON.stringify([
    "provoware-ci-fingerprint-v1", tree, environment, command, policy
  ])).digest("hex");
}

// No persisted result is trusted by this prototype. The future verifier must
// independently authenticate producer identity, revision and execution outcome.
export function planVerification(inputs) {
  try {
    return { fingerprint: fingerprint(inputs), action: "run", reason: "trusted evidence verifier not enabled" };
  } catch {
    return { fingerprint: null, action: "run", reason: "invalid or incomplete inputs" };
  }
}

// Shadow-mode classification: only the exact root README is excluded from
// candidate code fingerprints. Unknown paths and all other docs remain inputs.
export function componentFingerprint(entries, component, context) {
  if (!["rust", "frontend", "ui", "documentation"].includes(component)) throw new Error("Unknown component");
  if (!Array.isArray(entries) || entries.length === 0) throw new Error("Missing tree entries");
  const seen = new Set();
  const normalized = entries.map(({ path, mode, oid }) => {
    if (typeof path !== "string" || !path || path.startsWith("/") || path.split("/").some(p => !p || p === "." || p === "..") || seen.has(path)) throw new Error("Invalid or duplicate path");
    if (!["100644", "100755", "120000", "160000"].includes(mode) || typeof oid !== "string" || !/^(?:[a-f0-9]{40}|[a-f0-9]{64})$/.test(oid)) throw new Error("Invalid Git entry");
    seen.add(path);
    return [path, mode, oid];
  });
  const selected = normalized.filter(([path, mode]) => component === "documentation" || path !== "README.md" || mode !== "100644");
  selected.sort((a, b) => a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0);
  const tree = createHash("sha256").update(JSON.stringify([component, selected])).digest("hex");
  return fingerprint({ ...context, tree });
}
