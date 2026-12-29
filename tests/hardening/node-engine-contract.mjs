import { readFile } from "node:fs/promises";
import test from "node:test";
import assert from "node:assert/strict";

test("Node engine metadata follows locked Vite and Rolldown contract", async () => {
  const pkg = JSON.parse(await readFile("package.json", "utf8"));
  const lock = JSON.parse(await readFile("package-lock.json", "utf8"));
  const range = pkg.engines.node;
  assert.equal(range, lock.packages[""].engines.node);
  assert.equal(range, lock.packages["node_modules/vite"].engines.node);
  assert.equal(range, lock.packages["node_modules/rolldown"].engines.node);
  assert.equal(range, "^20.19.0 || >=22.12.0");
});
