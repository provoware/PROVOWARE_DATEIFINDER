import test from "node:test";
import assert from "node:assert/strict";
import { generateKeyPairSync, sign } from "node:crypto";
import { inspectEvidence } from "./ci-evidence.mjs";
const {publicKey, privateKey} = generateKeyPairSync("ed25519");
const now = 1800000000000;
const record = {schema:1, repository:"provoware/PROVOWARE_DATEIFINDER", workflow:"quality", revision:"a".repeat(40), component:"rust", fingerprint:"b".repeat(64), runId:123, attempt:1, conclusion:"success", issuedAt:now};
const signature = sign(null, Buffer.from(JSON.stringify(Object.values(record))), privateKey);
test("valid signature stays shadow-only", () => {
  const result = inspectEvidence(record, signature, publicKey, record, now);
  assert.equal(result.authenticated,true);
  assert.equal(result.action,"run");
  assert.equal(result.reusable,false);
});
for (const [key,value] of Object.entries({repository:"other",workflow:"other",revision:"c".repeat(40),component:"ui",fingerprint:"d".repeat(64),runId:124,attempt:2,conclusion:"failure",issuedAt:now-1,schema:2})) {
  test("tampered "+key, () => assert.equal(inspectEvidence({...record,[key]:value},signature,publicKey,record,now).authenticated,false));
}
test("wrong key",()=>assert.equal(inspectEvidence(record,signature,generateKeyPairSync("ed25519").publicKey,record,now).authenticated,false));
test("expired",()=>assert.equal(inspectEvidence(record,signature,publicKey,record,now+86400001).authenticated,false));
test("future",()=>assert.equal(inspectEvidence(record,signature,publicKey,record,now-1).authenticated,false));
test("missing signature",()=>assert.equal(inspectEvidence(record,null,publicKey,record,now).authenticated,false));
test("extra field",()=>assert.equal(inspectEvidence({...record,trusted:true},signature,publicKey,record,now).authenticated,false));
