import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { componentFingerprint } from "./ci-fingerprint.mjs";

const digest = value => createHash("sha256").update(value).digest("hex");
export function collectInputs(cwd, component, command) {
  const run = (exe, args) => execFileSync(exe, args, { cwd, encoding: "utf8", timeout: 15000, maxBuffer: 16 * 1024 * 1024 });
  const git = (...args) => run("git", args);
  if (git("status", "--porcelain=v1", "--untracked-files=all").trim()) throw new Error("Dirty checkout");
  const revision = git("rev-parse", "HEAD").trim();
  const entries = git("ls-tree", "-r", "-z", "HEAD").split("\0").filter(Boolean).map(line => {
    const match = /^(\d+) (blob|commit) ([a-f0-9]+)\t([\s\S]+)$/.exec(line);
    if (!match || match[1] === "160000" || match[2] !== "blob") throw new Error("Unsupported tree entry");
    return { mode: match[1], oid: match[3], path: match[4] };
  });
  const environment = digest(JSON.stringify([
    process.platform, process.arch, process.version,
    readFileSync("/etc/os-release", "utf8"),
    run("uname", ["-sr"]),
    run("dpkg-query", ["-W", "-f=${Package}=${Version}\\n"]).split("\n").sort(),
    run("rustc", ["-vV"]), run("cargo", ["-V"]), run("npm", ["-v"]),
    process.env.ImageOS || "", process.env.ImageVersion || ""
  ]));
  const policy = digest(JSON.stringify(entries.filter(e => e.path.startsWith(".github/") || e.path === "AGENTS.md" || e.path === "verify.sh" || e.path.startsWith("tests/"))));
  if (git("rev-parse", "HEAD").trim() !== revision || git("status", "--porcelain=v1", "--untracked-files=all").trim()) throw new Error("Checkout changed during collection");
  return { revision, component, fingerprint: componentFingerprint(entries, component, { environment, command, policy }), environment, policy, action: "run" };
}

// This is an untrusted observation record, not an authenticated PASS.
export function observation(inputs, run) {
  return { schema: 1, inputs, run, trusted: false, reusable: false };
}
