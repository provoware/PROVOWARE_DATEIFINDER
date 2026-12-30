import { verify } from "node:crypto";

// Offline signature verification prototype. The public key and expected
// context MUST come from a protected consumer, never from a PR or artifact.
// Even a valid signature does not enable reuse until producer integration.
export function inspectEvidence(record, signature, publicKey, expected, now = Date.now()) {
  const reject = reason => ({ authenticated: false, reusable: false, action: "run", reason });
  try {
    if (!record || !expected || !Number.isSafeInteger(now)) return reject("invalid input");
    const keys = ["schema", "repository", "workflow", "revision", "component", "fingerprint", "runId", "attempt", "conclusion", "issuedAt"];
    if (Object.keys(record).sort().join(",") !== [...keys].sort().join(",")) return reject("invalid schema");
    if (record.schema !== 1 || record.conclusion !== "success") return reject("invalid outcome");
    for (const key of ["repository", "workflow", "revision", "component", "fingerprint", "runId", "attempt"]) {
      if (record[key] !== expected[key]) return reject("context mismatch");
    }
    if (!/^[a-f0-9]{64}$/.test(record.fingerprint) || !/^[a-f0-9]{40}$/.test(record.revision)) return reject("invalid identity");
    if (!Number.isSafeInteger(record.runId) || record.runId < 1 || !Number.isSafeInteger(record.attempt) || record.attempt < 1) return reject("invalid run");
    if (!Number.isSafeInteger(record.issuedAt) || record.issuedAt > now || now - record.issuedAt > 86400000) return reject("expired or future evidence");
    if (!Buffer.isBuffer(signature) || signature.length !== 64 || publicKey.asymmetricKeyType !== "ed25519") return reject("invalid signature type");
    const payload = Buffer.from(JSON.stringify(keys.map(key => record[key])));
    if (!verify(null, payload, publicKey, signature)) return reject("signature mismatch");
    return { authenticated: true, reusable: false, action: "run", reason: "shadow mode; trusted producer not integrated" };
  } catch { return reject("verification error"); }
}
