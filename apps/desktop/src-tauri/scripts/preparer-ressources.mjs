#!/usr/bin/env node
// Prépare les ressources embarquées dans l'installeur (lot L8, issue #74) :
// HyperFrames (+ son lecteur) et les adaptateurs ACP de Claude Code et de Codex.
//
// Les versions ne sont saisies qu'une fois, dans le code Rust, et lues ici :
//   - crates/champ-render/src/hyperframes.rs : VERSION_HYPERFRAMES
//   - crates/champ-core/src/agents.rs        : VERSION_ADAPTATEUR_CLAUDE / _CODEX et PAQUET_CLAUDE / _CODEX
//
// Arborescence produite dans `src-tauri/ressources/embarques/`, la même que l'installation au premier usage :
//   hyperframes-<version>/node_modules/…       (voir `champ_render::hyperframes`)
//   adaptateurs/claude/node_modules/…          (voir `champ_core::agents`, dossier d'un genre d'agent)
//   adaptateurs/codex/node_modules/…
//   manifeste.json                             (versions et cible, pour contrôle)
//
// Usage : node preparer-ressources.mjs [--cible <triplet Rust>] [--sortie <dossier>] [--versions]
//   --cible    triplet de la cible du paquet (défaut : celui de cette machine). Sert à choisir l'`esbuild` natif.
//   --sortie   dossier de sortie (défaut : src-tauri/ressources/embarques).
//   --versions affiche les versions lues dans le code Rust (JSON) et s'arrête, sans rien installer.
//
// Si `scripts/notices.mjs` existe, il est lancé ensuite (variable CHAMP_EMBARQUES = dossier de sortie).
// Portable : Windows, macOS et Linux (npm et tar sont sur les trois ; aucun shell).

import { execFileSync } from "node:child_process";
import {
  closeSync,
  cpSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readFileSync,
  readSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const ICI = dirname(fileURLToPath(import.meta.url));
const SRC_TAURI = resolve(ICI, "..");
const RACINE = resolve(SRC_TAURI, "..", "..", "..");
const SORTIE_DEFAUT = join(SRC_TAURI, "ressources", "embarques");

/** Triplet Rust -> nom du paquet `@esbuild/<plateforme>`. */
export const ESBUILD_PAR_CIBLE = {
  "aarch64-apple-darwin": "darwin-arm64",
  "x86_64-apple-darwin": "darwin-x64",
  "x86_64-pc-windows-msvc": "win32-x64",
  "aarch64-pc-windows-msvc": "win32-arm64",
  "x86_64-unknown-linux-gnu": "linux-x64",
  "aarch64-unknown-linux-gnu": "linux-arm64",
};

/** Le triplet de cette machine. */
export function cibleDeLaMachine() {
  const cpu = { arm64: "aarch64", x64: "x86_64" }[process.arch];
  const systeme = {
    darwin: "apple-darwin",
    win32: "pc-windows-msvc",
    linux: "unknown-linux-gnu",
  }[process.platform];
  if (!cpu || !systeme) {
    throw new Error(`plateforme non prise en charge : ${process.platform} ${process.arch}`);
  }
  return `${cpu}-${systeme}`;
}

/** Lit `const NOM: &str = "valeur";` (avec ou sans `pub`) dans un source Rust. */
export function lireConstante(source, nom) {
  const m = new RegExp(`^(?:pub )?const ${nom}: &str = "([^"]+)";`, "m").exec(source);
  if (!m) throw new Error(`constante Rust introuvable : ${nom}`);
  return m[1];
}

/** Les versions et noms de paquets figés dans le code Rust (seule source de vérité). */
export function lireVersions(racine = RACINE) {
  const hyperframes = readFileSync(join(racine, "crates/champ-render/src/hyperframes.rs"), "utf8");
  const agents = readFileSync(join(racine, "crates/champ-core/src/agents.rs"), "utf8");
  return {
    hyperframes: lireConstante(hyperframes, "VERSION_HYPERFRAMES"),
    claude: {
      paquet: lireConstante(agents, "PAQUET_CLAUDE"),
      version: lireConstante(agents, "VERSION_ADAPTATEUR_CLAUDE"),
    },
    codex: {
      paquet: lireConstante(agents, "PAQUET_CODEX"),
      version: lireConstante(agents, "VERSION_ADAPTATEUR_CODEX"),
    },
  };
}

const NPM = process.platform === "win32" ? "npm.cmd" : "npm";

function lancer(programme, args, options = {}) {
  console.log(`> ${programme} ${args.join(" ")}`);
  // `shell` seulement pour `npm.cmd` sous Windows (Node refuse de lancer un .cmd sans shell).
  return execFileSync(programme, args, {
    stdio: ["ignore", "inherit", "inherit"],
    shell: process.platform === "win32" && programme === NPM,
    ...options,
  });
}

/** `npm install` dans `prefixe` : sans scripts, sans paquets optionnels (ni esbuild natif, ni sharp, ni Claude Code). */
function installer(prefixe, paquets) {
  mkdirSync(prefixe, { recursive: true });
  lancer(NPM, [
    "install",
    "--omit=optional",
    "--ignore-scripts",
    "--no-audit",
    "--no-fund",
    "--prefix",
    prefixe,
    ...paquets,
  ]);
}

/**
 * Ajoute le seul binaire `esbuild` de la cible. `npm install` refuserait un paquet d'une autre plateforme
 * (compilation croisée, par exemple macOS Intel sur une machine arm64) : on télécharge l'archive avec
 * `npm pack` et on l'extrait à la main.
 */
function ajouterEsbuild(prefixe, cible) {
  const plateforme = ESBUILD_PAR_CIBLE[cible];
  if (!plateforme) throw new Error(`cible inconnue : ${cible}`);
  const modules = join(prefixe, "node_modules");
  const version = JSON.parse(readFileSync(join(modules, "esbuild", "package.json"), "utf8")).version;
  const temp = mkdtempSync(join(tmpdir(), "champ-esbuild-"));
  try {
    lancer(NPM, ["pack", `@esbuild/${plateforme}@${version}`, "--pack-destination", temp, "--silent"]);
    const archive = readdirSync(temp).find((f) => f.endsWith(".tgz"));
    if (!archive) throw new Error("npm pack n'a rien produit pour esbuild");
    // Chemins relatifs (cwd = temp) : le `tar` de GNU lit « C: » comme un hôte distant.
    lancer("tar", ["-xzf", archive], { cwd: temp });
    const cibleDossier = join(modules, "@esbuild", plateforme);
    rmSync(cibleDossier, { recursive: true, force: true });
    mkdirSync(dirname(cibleDossier), { recursive: true });
    cpSync(join(temp, "package"), cibleDossier, { recursive: true });
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
  return { plateforme, version };
}

/**
 * Rend l'arbre signable et léger : pas de `.bin` (liens symboliques et scripts inutiles, on lance les
 * scripts par leur chemin), aucun lien symbolique restant. Renvoie les liens trouvés.
 */
function nettoyer(dossier) {
  const liens = [];
  const parcourir = (d) => {
    for (const nom of readdirSync(d)) {
      const p = join(d, nom);
      const st = lstatSync(p);
      if (st.isSymbolicLink()) liens.push(p);
      else if (st.isDirectory()) {
        if (nom === ".bin") rmSync(p, { recursive: true, force: true });
        else parcourir(p);
      }
    }
  };
  parcourir(dossier);
  return liens;
}

/** Vrai si le fichier est un exécutable natif (ELF, Mach-O, PE), d'après ses premiers octets. */
function estNatif(chemin) {
  const fd = openSync(chemin, "r");
  try {
    const tete = Buffer.alloc(4);
    readSync(fd, tete, 0, 4, 0);
    const hex = tete.toString("hex");
    return (
      hex === "7f454c46" || // ELF
      tete.subarray(0, 2).toString("latin1") === "MZ" || // PE
      ["cffaedfe", "cefaedfe", "feedface", "feedfacf", "cafebabe"].includes(hex) // Mach-O
    );
  } finally {
    closeSync(fd);
  }
}

/** Binaires natifs présents dans l'arbre (ELF, Mach-O, PE, y compris `.node`, `.so`, `.dylib`, `.dll`). */
function binairesNatifs(dossier) {
  const trouves = [];
  const parcourir = (d) => {
    for (const nom of readdirSync(d)) {
      const p = join(d, nom);
      const st = lstatSync(p);
      if (st.isDirectory()) parcourir(p);
      else if (st.isFile() && st.size >= 4 && estNatif(p)) trouves.push(p);
    }
  };
  parcourir(dossier);
  return trouves;
}

function main() {
  const args = process.argv.slice(2);
  const valeur = (nom) => {
    const i = args.indexOf(nom);
    return i >= 0 ? args[i + 1] : undefined;
  };
  const versions = lireVersions();
  if (args.includes("--versions")) {
    console.log(JSON.stringify(versions, null, 2));
    return;
  }
  const cible = valeur("--cible") ?? cibleDeLaMachine();
  const sortie = resolve(valeur("--sortie") ?? SORTIE_DEFAUT);
  console.log(`Ressources embarquées pour ${cible} -> ${sortie}`);

  // On repart de zéro, en gardant `.gitkeep` (le dossier doit exister pour que Tauri compile).
  mkdirSync(sortie, { recursive: true });
  for (const nom of readdirSync(sortie)) {
    if (nom !== ".gitkeep") rmSync(join(sortie, nom), { recursive: true, force: true });
  }

  // 1. HyperFrames et son lecteur : même dossier que l'installation au premier usage.
  const dossierHyperframes = join(sortie, `hyperframes-${versions.hyperframes}`);
  installer(dossierHyperframes, [
    `hyperframes@${versions.hyperframes}`,
    `@hyperframes/player@${versions.hyperframes}`,
  ]);
  const esbuild = ajouterEsbuild(dossierHyperframes, cible);

  // 2. Les adaptateurs ACP (sans le Claude Code ni le Codex embarqués : on lance ceux de la personne).
  const adaptateurs = {};
  for (const genre of ["claude", "codex"]) {
    const { paquet, version } = versions[genre];
    installer(join(sortie, "adaptateurs", genre), [`${paquet}@${version}`]);
    adaptateurs[genre] = { paquet, version };
  }

  // 3. Nettoyage, contrôles.
  const liens = nettoyer(sortie);
  if (liens.length > 0) {
    throw new Error(`liens symboliques restants (un .app macOS ne serait pas signable) :\n${liens.join("\n")}`);
  }
  const attendus = [
    join(dossierHyperframes, "node_modules", "hyperframes", "bin", "hyperframes.mjs"),
    join(dossierHyperframes, "node_modules", "@hyperframes", "player", "dist", "hyperframes-player.global.js"),
    join(sortie, "adaptateurs", "claude", "node_modules", ...versions.claude.paquet.split("/"), "dist", "index.js"),
    join(sortie, "adaptateurs", "codex", "node_modules", ...versions.codex.paquet.split("/"), "dist", "index.js"),
  ];
  const manquants = attendus.filter((p) => !existsSync(p));
  if (manquants.length > 0) {
    throw new Error(`fichiers attendus introuvables :\n${manquants.join("\n")}`);
  }
  const natifs = binairesNatifs(sortie).map((p) => p.slice(sortie.length + 1));
  console.log(`Binaires natifs embarqués (${natifs.length}) :\n  ${natifs.join("\n  ") || "aucun"}`);

  writeFileSync(
    join(sortie, "manifeste.json"),
    `${JSON.stringify({ cible, hyperframes: versions.hyperframes, esbuild, adaptateurs, natifs }, null, 2)}\n`,
  );

  // 4. Notices de licences, si le script existe (produit `ressources/THIRD-PARTY-NOTICES/`).
  const notices = join(RACINE, "scripts", "notices.mjs");
  if (existsSync(notices)) {
    lancer(process.execPath, [notices], { cwd: RACINE, env: { ...process.env, CHAMP_EMBARQUES: sortie } });
  } else {
    console.log("scripts/notices.mjs absent : notices de licences non générées.");
  }
  console.log("Ressources prêtes.");
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  main();
}
