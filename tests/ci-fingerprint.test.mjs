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
