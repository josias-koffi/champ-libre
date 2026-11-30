// Faux `hyperframes` pour les tests : même options que `hyperframes render` (0.9.104), même format de
// progression hors terminal, aucun rendu. Zéro dépendance.
//
// Scénarios (variable FAUX_HF) : succes (défaut), echec, lent.
// FAUX_HF_LENT_SUR=<fmt> : seul le format dont la composition contient ce texte est lent.
// FAUX_HF_JOURNAL=<fichier> : une ligne JSON par lancement (arguments reçus).
// FAUX_HF_VIDEO=<mp4> : le « rendu » est une copie de ce vrai mp4 (pour tester la gravure avec le vrai FFmpeg).
// FAUX_HF_PID=<fichier> : écrit le pid d'un petit-enfant (comme Chrome) qui doit mourir avec nous.
import { appendFileSync, copyFileSync, existsSync, writeFileSync } from "node:fs";
import { spawn } from "node:child_process";
import { join, resolve } from "node:path";

const AVEC_VALEUR = new Set([
  "--composition", "--output", "--format", "--quality", "--start", "--end", "--resolution", "--fps",
  "--workers", "--crf", "--video-bitrate",
]);
const BOOLEENNES = new Set(["--quiet", "--strict", "--no-wait", "--wait"]);

const argv = process.argv.slice(2);
if (argv[0] !== "render") {
  console.error("faux-hyperframes : seule la sous-commande `render` existe");
  process.exit(2);
}
const opts = {};
let dir = ".";
for (let i = 1; i < argv.length; i++) {
  const a = argv[i];
  if (AVEC_VALEUR.has(a)) opts[a] = argv[++i];
  else if (BOOLEENNES.has(a)) opts[a] = true;
  else if (a.startsWith("--")) {
    console.error(`unknown option ${a}`);
    process.exit(2);
  } else dir = a;
}
if (opts["--format"] && opts["--format"] !== "mp4") {
  console.error("faux-hyperframes : seul mp4 est géré");
  process.exit(2);
}
if (opts["--quality"] && !["draft", "looks", "delivery", "standard", "high"].includes(opts["--quality"])) {
  console.error("Invalid quality");
  process.exit(2);
}
if (process.env.FAUX_HF_JOURNAL) {
  appendFileSync(process.env.FAUX_HF_JOURNAL, JSON.stringify({ dir, ...opts }) + "\n");
}

const sortie = opts["--output"];
const composition = opts["--composition"];
if (!sortie) {
  console.error("--output manquant");
  process.exit(2);
}
if (composition && !existsSync(resolve(dir, composition))) {
  console.error(`Composition not found: ${composition}`);
  process.exit(1);
}

const scenario = process.env.FAUX_HF ?? "succes";
const lent =
  scenario === "lent" &&
  (!process.env.FAUX_HF_LENT_SUR || (composition ?? "").includes(process.env.FAUX_HF_LENT_SUR));
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

function progres(pct, code, texte, done, total) {
  const rempli = Math.floor(pct / 4);
  console.log(`  ${"█".repeat(rempli)}${"░".repeat(25 - rempli)}  ${pct}%  ${texte}`);
  console.log(`@hf-progress ${JSON.stringify({ code, done, total, pct })}`);
}

if (lent && process.env.FAUX_HF_PID) {
  const petit = spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)"], { stdio: "ignore" });
  writeFileSync(process.env.FAUX_HF_PID, String(petit.pid));
}

progres(5, "start_browsers", "Starting browsers (1/1 ready)", 1, 1);
await pause(30);
progres(20, "capture", "Capturing frame 10/50", 10, 50);
writeFileSync(sortie, "partiel");
if (scenario === "echec") {
  console.error("Error: Chrome crashed");
  console.error("  at capture (fake.js:1:1)");
  process.exit(1);
}
if (lent) await pause(60_000);
await pause(30);
progres(60, "capture", "Capturing frame 30/50", 30, 50);
await pause(30);
progres(95, "encode", "Encoding frame 50/50", 50, 50);
if (process.env.FAUX_HF_VIDEO) copyFileSync(process.env.FAUX_HF_VIDEO, sortie);
else writeFileSync(sortie, `FAUX MP4 ${JSON.stringify(opts)}`);
console.log(`Rendered ${join(dir, sortie)}`);
