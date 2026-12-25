#!/usr/bin/env node
// Prints the next version (X.Y.Z) from the highest existing v* git tag.
// Usage: node scripts/release/next-version.mjs [patch|minor|major]
import { execSync } from "node:child_process";

const bump = (process.argv[2] || "patch").toLowerCase();
if (!["patch", "minor", "major"].includes(bump)) {
  console.error(`Invalid bump "${bump}" (patch|minor|major)`);
  process.exit(1);
}

let tags = [];
try {
  tags = execSync("git tag --list \"v*\"", { encoding: "utf8" }).split(/\r?\n/);
} catch {}

let best = null;
for (const t of tags) {
  const m = /^v(\d+)\.(\d+)\.(\d+)$/.exec(t.trim());
  if (!m) continue;
  const v = [Number(m[1]), Number(m[2]), Number(m[3])];
  if (!best || v[0] > best[0] || (v[0] === best[0] && (v[1] > best[1] || (v[1] === best[1] && v[2] > best[2])))) best = v;
}

let [maj, min, pat] = best || [0, 0, 0];
if (!best) [maj, min, pat] = [1, 0, 0];
else if (bump === "major") [maj, min, pat] = [maj + 1, 0, 0];
else if (bump === "minor") [min, pat] = [min + 1, 0];
else pat += 1;

console.log(`${maj}.${min}.${pat}`);
