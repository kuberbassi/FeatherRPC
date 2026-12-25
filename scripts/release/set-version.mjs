#!/usr/bin/env node
// Stamps <version> into every version file: Cargo.toml and extension/manifest.json.
// Usage: node scripts/release/set-version.mjs 1.6.1
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const version = process.argv[2];
if (!/^\d+\.\d+\.\d+$/.test(version || "")) {
  console.error("Usage: set-version.mjs <X.Y.Z>");
  process.exit(1);
}
const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");

// Cargo.toml: only the [package] version line
const cargoPath = join(root, "Cargo.toml");
let cargo = readFileSync(cargoPath, "utf8");
const re = /(\[package\][\s\S]*?^version\s*=\s*")[^"]+(")/m;
if (!re.test(cargo)) throw new Error("version not found in Cargo.toml");
cargo = cargo.replace(re, `$1${version}$2`);
writeFileSync(cargoPath, cargo);

// extension/manifest.json
const manPath = join(root, "extension", "manifest.json");
let man = readFileSync(manPath, "utf8");
const mre = /("version"\s*:\s*")[^"]+(")/;
if (!mre.test(man)) throw new Error("version not found in manifest.json");
man = man.replace(mre, `$1${version}$2`);
writeFileSync(manPath, man);

console.log(`Stamped ${version}: Cargo.toml, extension/manifest.json`);
