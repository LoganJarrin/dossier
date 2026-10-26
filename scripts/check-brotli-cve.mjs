#!/usr/bin/env node
// Guard for CVE-2026-111497 (Brotli decoder out-of-bounds write).
// Fails when this Node is below the fixed release for its major line, or
// when a Python lockfile or requirements file pins Brotli or brotlicffi
// below 1.2.1. Run from the repo root: `node scripts/check-brotli-cve.mjs`.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

// Fixed releases per Node major, from the 2026-10-20/21 security releases.
const FIXED_NODE = { 22: "22.23.4", 24: "24.22.1", 26: "26.12.1" };
const LATEST_FIXED_MAJOR = 26;
const FIXED_PY = "1.2.1";
const SKIP_DIRS = new Set(["node_modules", ".git", "target", ".next", "dist", ".venv", "venv"]);

const parse = (v) => v.replace(/^v/, "").split(".").map((n) => Number.parseInt(n, 10) || 0);
const below = (a, b) => {
  const [x, y] = [parse(a), parse(b)];
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) < (y[i] ?? 0);
  }
  return false;
};

function checkNode() {
  const version = process.versions.node;
  const major = parse(version)[0];
  if (major > LATEST_FIXED_MAJOR) return [];
  const fixed = FIXED_NODE[major];
  if (!fixed) {
    return [`Node ${version} has no patched release for CVE-2026-111497; move to 22.23.4, 24.22.1 or 26.12.1 or later.`];
  }
  return below(version, fixed) ? [`Node ${version} is vulnerable to CVE-2026-111497; upgrade to ${fixed} or later.`] : [];
}

// Python dependency files, a few levels deep.
function pythonFiles(dir, depth = 0, out = []) {
  if (depth > 3) return out;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.isDirectory()) {
      if (!SKIP_DIRS.has(entry.name)) pythonFiles(join(dir, entry.name), depth + 1, out);
    } else if (/^(requirements.*\.txt|uv\.lock|poetry\.lock|pylock.*\.toml)$/.test(entry.name)) {
      out.push(join(dir, entry.name));
    }
  }
  return out;
}

function checkPython(root) {
  const problems = [];
  for (const file of pythonFiles(root)) {
    const text = readFileSync(file, "utf8");
    const pins = [
      // requirements: Brotli==1.1.0, brotlicffi>=1.0
      ...text.matchAll(/^\s*(brotli|brotlicffi)\s*(?:\[[^\]]*\])?\s*[=~<>!]=?\s*([0-9][0-9.]*)/gim),
      // uv.lock / poetry.lock / pylock: name = "brotli" then version = "1.1.0"
      ...text.matchAll(/name\s*=\s*"(brotli|brotlicffi)"\s*\n\s*version\s*=\s*"([0-9][0-9.]*)"/gi),
    ];
    for (const [, name, version] of pins) {
      if (below(version, FIXED_PY)) {
        problems.push(`${file}: ${name} ${version} is vulnerable to CVE-2026-111497; require ${FIXED_PY} or later.`);
      }
    }
  }
  return problems;
}

const root = process.cwd();
const problems = [...checkNode(), ...(existsSync(root) ? checkPython(root) : [])];
if (problems.length > 0) {
  for (const p of problems) console.error(`CVE-2026-111497: ${p}`);
  process.exit(1);
}
console.log(`CVE-2026-111497 check passed (Node ${process.versions.node}).`);
