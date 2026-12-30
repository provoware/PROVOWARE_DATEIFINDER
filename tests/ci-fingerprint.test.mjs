import test from "node:test";
import assert from "node:assert/strict";
import { fingerprint, planVerification } from "./ci-fingerprint.mjs";
const base = { tree: "a".repeat(40), environment: "runner-image-digest", command: "cargo test --locked", policy: "policy-digest" };
test("deterministic fingerprint", () => {
  assert.equal(fingerprint(base), fingerprint({ ...base }));
  assert.match(fingerprint(base), /^[a-f0-9]{64}$/);
});
for (const key of Object.keys(base)) {
  test("changed " + key + " invalidates identity", () => {
    const changed = { ...base, [key]: key === "tree" ? "b".repeat(40) : base[key] + "-changed" };
    assert.notEqual(fingerprint(base), fingerprint(changed));
    assert.equal(planVerification(changed).action, "run");
  });
  test("missing " + key + " fails closed", () => {
    assert.equal(planVerification({ ...base, [key]: "" }).fingerprint, null);
    assert.equal(planVerification({ ...base, [key]: "" }).action, "run");
  });
}
test("forged PASS cannot authorize skipping", () => {
  assert.equal(planVerification({ ...base, evidence: { conclusion: "success", fingerprint: fingerprint(base) } }).action, "run");
});

import { componentFingerprint } from "./ci-fingerprint.mjs";
const entries = [
  { path: "README.md", mode: "100644", oid: "a".repeat(40) },
  { path: "src-tauri/src/lib.rs", mode: "100644", oid: "b".repeat(40) },
  { path: "src/main.ts", mode: "100644", oid: "c".repeat(40) },
];
const changedEntry = (path, changes) => entries.map(e => e.path === path ? { ...e, ...changes } : e);
for (const component of ["rust", "frontend", "ui", "documentation"]) {
  test(component + " stable ordering", () => assert.equal(componentFingerprint(entries, component, base), componentFingerprint([...entries].reverse(), component, base)));
  test(component + " README-only candidate", () => {
    const changed = changedEntry("README.md", { oid: "d".repeat(40) });
    assert.equal(componentFingerprint(entries, component, base) === componentFingerprint(changed, component, base), component !== "documentation");
  });
  test(component + " unknown path invalidates", () => assert.notEqual(componentFingerprint(entries, component, base), componentFingerprint([...entries, { path: "unknown", mode: "100644", oid: "e".repeat(40) }], component, base)));
  test(component + " executable README invalidates", () => assert.notEqual(componentFingerprint(entries, component, base), componentFingerprint(changedEntry("README.md", { mode: "100755" }), component, base)));
  test(component + " source change invalidates", () => assert.notEqual(componentFingerprint(entries, component, base), componentFingerprint(changedEntry("src/main.ts", { oid: "f".repeat(40) }), component, base)));
}
test("duplicate entries rejected", () => assert.throws(() => componentFingerprint([...entries, entries[0]], "rust", base)));
test("unknown component rejected", () => assert.throws(() => componentFingerprint(entries, "other", base)));
