// Tests de `preparer-ressources.mjs` : `node --test "apps/desktop/src-tauri/scripts/*.test.mjs"`.
// Aucun réseau : on contrôle seulement la lecture des versions dans le code Rust et le choix de l'esbuild.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import {
  ESBUILD_PAR_CIBLE,
  cibleDeLaMachine,
  lireConstante,
  lireVersions,
} from "./preparer-ressources.mjs";

const RACINE = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..", "..", "..");
const SEMVER = /^\d+\.\d+\.\d+$/;

test("les versions viennent du code Rust, sans double saisie", () => {
  const v = lireVersions(RACINE);
  assert.match(v.hyperframes, SEMVER);
  assert.match(v.claude.version, SEMVER);
  assert.match(v.codex.version, SEMVER);
  assert.equal(v.claude.paquet, "@agentclientprotocol/claude-agent-acp");
  assert.equal(v.codex.paquet, "@agentclientprotocol/codex-acp");
  // Elles sont bien celles du source (et pas une copie qui divergerait).
  const source = readFileSync(join(RACINE, "crates/champ-render/src/hyperframes.rs"), "utf8");
  assert.ok(source.includes(`pub const VERSION_HYPERFRAMES: &str = "${v.hyperframes}";`));
});

test("une constante absente fait échouer la lecture", () => {
  assert.throws(() => lireConstante("const AUTRE: &str = \"1.0.0\";", "VERSION_HYPERFRAMES"));
  assert.equal(lireConstante('pub const X: &str = "1.2.3";', "X"), "1.2.3");
  assert.equal(lireConstante('const X: &str = "1.2.3";', "X"), "1.2.3");
});

test("chaque cible de l'installeur a son esbuild", () => {
  for (const cible of [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
  ]) {
    assert.ok(ESBUILD_PAR_CIBLE[cible], cible);
  }
  assert.ok(ESBUILD_PAR_CIBLE[cibleDeLaMachine()]);
});
