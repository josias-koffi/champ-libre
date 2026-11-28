// Lance la CLI Tauri en lui indiquant où est `src-tauri`.
// La CLI cherche `tauri.conf.json` dans le dossier courant et ses sous-dossiers ;
// or ce paquet est à côté de `src-tauri`, pas au-dessus. `TAURI_APP_PATH` règle ça
// sur les trois systèmes (une affectation `VAR=x cmd` ne marcherait pas sous Windows).
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const dossierTauri = fileURLToPath(new URL("../../src-tauri", import.meta.url));
const resultat = spawnSync("tauri", process.argv.slice(2), {
  stdio: "inherit",
  shell: process.platform === "win32",
  env: { ...process.env, TAURI_APP_PATH: dossierTauri },
});
process.exit(resultat.status ?? 1);
