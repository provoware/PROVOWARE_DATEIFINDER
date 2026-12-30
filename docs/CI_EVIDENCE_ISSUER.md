# Protected evidence issuer: deployment contract (not enabled)

No PR job may access signing credentials. No workflow_run consumer may execute
PR-controlled scripts, restore PR caches, or trust PR-generated evidence.

## Producer requirements
- Dedicated protected environment with deployment restricted to protected main.
- Independently verified workflow identity, immutable workflow revision and repository ID.
- Read authenticated GitHub API data for the exact run and attempt.
- Require completed/success for the run and every mandatory job; reject missing,
  skipped, cancelled, ambiguous or duplicate jobs.
- Compute fingerprints in the trusted execution context; never sign a digest
  supplied by an untrusted artifact.
- Prefer GitHub OIDC and an external non-exportable signing key, with policy
  binding repository ID, protected ref, workflow identity and environment.
- Do not expose signing credentials to source build or test processes.
- Store signed records in a separate write-restricted store; consumers read only.
- Require full security and release checks regardless of previous evidence.

## Activation gate
No issuer deployment, secret creation or PASS reuse until branch/environment
protection, signing identity, immutable provenance, replay handling, expiry,
revocation and negative integration tests have been verified.
The existing verifier remains shadow-only.
