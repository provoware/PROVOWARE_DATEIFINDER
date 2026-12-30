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
