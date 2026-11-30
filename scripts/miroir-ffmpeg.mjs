#!/usr/bin/env node
// Miroir FFmpeg (#75) : prépare et vérifie le contenu de la release `pack-ffmpeg-9.0.2`.
//
// Le workflow `.github/workflows/miroir-ffmpeg.yml` appelle ce script ; il se teste sans réseau
// (`node --test scripts/miroir-ffmpeg.test.mjs`).
//
//   node scripts/miroir-ffmpeg.mjs plan                    liste « nom<TAB>url<TAB>sha256 » des archives à republier
//   node scripts/miroir-ffmpeg.mjs verifier <dossier>      archives : présence, taille, SHA-256 ; fichiers de source présents
//   node scripts/miroir-ffmpeg.mjs sources <dossier>       écrit SOURCES.md dans le dossier
//   node scripts/miroir-ffmpeg.mjs sommes <dossier>        écrit SHA256SUMS (tous les fichiers sauf lui-même)
//
// Les archives sont republiées à l'identique : on ne les ouvre jamais, on ne les recompresse jamais.

import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const ICI = path.dirname(fileURLToPath(import.meta.url))
export const MANIFESTE = path.join(ICI, '..', 'crates', 'champ-render', 'src', 'pack', 'manifeste.toml')

export const VERSION = '9.0.2'
export const TAG = `pack-ffmpeg-${VERSION}`
export const BASE_MIROIR = `https://github.com/josias-koffi/champ-libre/releases/download/${TAG}/`

// Source officielle de la version nommée, signée par la clé de publication de FFmpeg.
export const SOURCE_OFFICIELLE = `ffmpeg-${VERSION}.tar.xz`
export const SIGNATURE_OFFICIELLE = `${SOURCE_OFFICIELLE}.asc`
// Empreinte de la clé « FFmpeg release signing key » (vérifiée sur ffmpeg.org/ffmpeg-devel.asc le 30/11/2026).
export const EMPREINTE_CLE_FFMPEG = 'FCF986EA15E6E293A5644F10B4322F04D67658D8'

// Le build BtbN (Linux, Windows) est « n9.0.2-39-g7adfbe40dc » : 39 commits après 9.0.2 sur la branche 9.0.
export const COMMIT_FFMPEG_BTBN = '7adfbe40dcde598f93a6963d2f7b22cd75202ccc'
export const SOURCE_BTBN = `ffmpeg-n9.0.2-39-g7adfbe40dc-source.tar.gz`
// Dernier commit de BtbN/FFmpeg-Builds avant la publication de la release autobuild-2026-10-31-12-59
// (2026-10-31T12:59Z) : les scripts qui ont construit ces binaires. Choisi par date, pas relevé dans la release.
export const COMMIT_SCRIPTS_BTBN = '5031c6f1082414e53688d39e521849905071070d'
export const SCRIPTS_BTBN = 'btbn-ffmpeg-builds-scripts.tar.gz'
// Scripts de build de ffmpeg.martin-riedl.de (macOS), état du dépôt au moment du miroir.
export const SCRIPTS_RIEDL = 'martin-riedl-build-script.tar.gz'
export const VERSIONS_RIEDL = ['versions-macos-arm64.txt', 'versions-macos-x64.txt']
export const LICENCE_GPL = 'GPL-3.0.txt'

/** Fichiers de source et de licence attendus à côté des archives (le SHA-256 est écrit dans SHA256SUMS). */
export const FICHIERS_SOURCE = [
  SOURCE_OFFICIELLE,
  SIGNATURE_OFFICIELLE,
  SOURCE_BTBN,
  SCRIPTS_BTBN,
  SCRIPTS_RIEDL,
  ...VERSIONS_RIEDL,
  LICENCE_GPL,
  'SOURCES.md',
]

/** Lit les archives de la section `[ffmpeg]` du manifeste : `{ plateforme, url, miroirs, sha256, taille }`. */
export function lireArchivesFfmpeg(texte) {
  const archives = []
  let courante = null
  for (const ligne of texte.split(/\r?\n/)) {
    const t = ligne.trim()
    const m = /^\[\[([A-Za-z0-9_.-]+)\]\]$/.exec(t)
    if (m) {
      const ffmpeg = /^ffmpeg\.plateformes\.([A-Za-z0-9_-]+)\.archives$/.exec(m[1])
      courante = ffmpeg ? { plateforme: ffmpeg[1], miroirs: [] } : null
      if (courante) archives.push(courante)
      continue
    }
    if (t.startsWith('[')) {
      courante = null
      continue
    }
    if (!courante) continue
    let kv
    if ((kv = /^url\s*=\s*"([^"]*)"$/.exec(t))) courante.url = kv[1]
    else if ((kv = /^sha256\s*=\s*"([^"]*)"$/.exec(t))) courante.sha256 = kv[1]
    else if ((kv = /^taille\s*=\s*(\d+)$/.exec(t))) courante.taille = Number(kv[1])
    else if ((kv = /^miroirs\s*=\s*\[(.*)\]$/.exec(t))) courante.miroirs = [...kv[1].matchAll(/"([^"]*)"/g)].map((x) => x[1])
  }
  return archives
}

/** Contrôle le manifeste et ajoute `nom` (nom du fichier sur le miroir). Lève une erreur si une entrée est incohérente. */
export function planArchives(texte) {
  const archives = lireArchivesFfmpeg(texte)
  if (archives.length === 0) throw new Error('aucune archive FFmpeg dans le manifeste')
  const vus = new Set()
  return archives.map((a) => {
    const id = `${a.plateforme} ${a.url}`
    if (!a.url?.startsWith('https://')) throw new Error(`${id} : adresse d'origine absente ou non HTTPS`)
    if (!/^[0-9a-f]{64}$/.test(a.sha256 ?? '')) throw new Error(`${id} : SHA-256 invalide`)
    if (!(a.taille > 0)) throw new Error(`${id} : taille absente`)
    if (a.miroirs.length !== 1 || !a.miroirs[0].startsWith(BASE_MIROIR)) {
      throw new Error(`${id} : il faut exactement un miroir, sous ${BASE_MIROIR}`)
    }
    const nom = a.miroirs[0].slice(BASE_MIROIR.length)
    if (!/^[A-Za-z0-9._-]+$/.test(nom)) throw new Error(`${id} : nom de miroir invalide (${nom})`)
    if (vus.has(nom)) throw new Error(`${id} : nom de miroir en double (${nom})`)
    vus.add(nom)
    return { ...a, nom }
  })
}

export function sha256Fichier(chemin) {
  const h = crypto.createHash('sha256')
  const fd = fs.openSync(chemin, 'r')
  try {
    const tampon = Buffer.alloc(1024 * 1024)
    for (let n; (n = fs.readSync(fd, tampon, 0, tampon.length, null)) > 0; ) h.update(tampon.subarray(0, n))
  } finally {
    fs.closeSync(fd)
  }
  return h.digest('hex')
}

/**
 * Vérifie le dossier avant publication. Retourne la liste des problèmes (vide : tout est bon).
 * Pour chaque archive : le fichier existe, sa taille et son SHA-256 sont ceux du manifeste.
 * Pour les sources : chaque fichier existe et n'est pas vide.
 */
export function verifierDossier(dossier, archives) {
  const problemes = []
  for (const a of archives) {
    const chemin = path.join(dossier, a.nom)
    if (!fs.existsSync(chemin)) {
      problemes.push(`${a.nom} : fichier absent`)
      continue
    }
    const taille = fs.statSync(chemin).size
    if (taille !== a.taille) problemes.push(`${a.nom} : taille ${taille} au lieu de ${a.taille}`)
    const sha = sha256Fichier(chemin)
    if (sha !== a.sha256) problemes.push(`${a.nom} : SHA-256 ${sha} au lieu de ${a.sha256}`)
  }
  for (const nom of FICHIERS_SOURCE) {
    const chemin = path.join(dossier, nom)
    if (!fs.existsSync(chemin)) problemes.push(`${nom} : fichier absent`)
    else if (fs.statSync(chemin).size === 0) problemes.push(`${nom} : fichier vide`)
  }
  if (fs.existsSync(path.join(dossier, LICENCE_GPL))) {
    const gpl = fs.readFileSync(path.join(dossier, LICENCE_GPL), 'utf8')
    if (!/GNU GENERAL PUBLIC LICENSE/.test(gpl) || !/Version 3, 29 June 2007/.test(gpl)) {
      problemes.push(`${LICENCE_GPL} : ce n'est pas le texte de la GPL version 3`)
    }
  }
  return problemes
}

/** Écrit `SHA256SUMS` (format `sha256sum`) pour tous les fichiers du dossier, sauf lui-même. */
export function ecrireSommes(dossier) {
  const noms = fs
    .readdirSync(dossier)
    .filter((n) => n !== 'SHA256SUMS' && fs.statSync(path.join(dossier, n)).isFile())
    .sort()
  const texte = noms.map((n) => `${sha256Fichier(path.join(dossier, n))}  ${n}`).join('\n') + '\n'
  fs.writeFileSync(path.join(dossier, 'SHA256SUMS'), texte)
  return noms
}

/** Texte de `SOURCES.md` : d'où vient chaque build et où trouver sa source exacte. */
export function texteSources(archives) {
  const ligne = (a) => `| \`${a.nom}\` | ${a.plateforme} | \`${a.sha256}\` | ${a.url} |`
  return `# Source correspondante de FFmpeg ${VERSION} (miroir de Champ Libre)

Cette release (\`${TAG}\`) republie, **sans les modifier** (mêmes octets, mêmes SHA-256), les builds statiques de
FFmpeg et ffprobe que Champ Libre télécharge au premier lancement. Elle n'est pas installée avec l'application :
Champ Libre la télécharge seulement si l'hébergeur d'origine ne répond pas.

Ces builds sont sous **GNU General Public License version 3** (\`--enable-gpl --enable-version3\`, avec libx264 et
libx265). Le texte de la licence est dans \`${LICENCE_GPL}\`. Champ Libre lance FFmpeg comme un programme séparé,
par son chemin, sans liaison.

## Archives republiées

| Fichier | Plateforme | SHA-256 | Adresse d'origine |
|---|---|---|---|
${archives.map(ligne).join('\n')}

\`SHA256SUMS\` donne l'empreinte de chaque fichier de cette release : \`sha256sum -c SHA256SUMS\`.

## D'où vient chaque build, et sa source

### Linux x64 et Windows x64 : BtbN/FFmpeg-Builds

- Build : release \`autobuild-2026-10-31-12-59\` de https://github.com/BtbN/FFmpeg-Builds, variante « GPL, static »,
  branche 9.0 de FFmpeg, version \`n9.0.2-39-g7adfbe40dc\` (39 commits après la 9.0.2).
- Source de FFmpeg : \`${SOURCE_BTBN}\`, l'arbre exact du commit \`${COMMIT_FFMPEG_BTBN}\`
  (https://github.com/FFmpeg/FFmpeg/commit/${COMMIT_FFMPEG_BTBN}).
- Scripts de build : \`${SCRIPTS_BTBN}\`, état de https://github.com/BtbN/FFmpeg-Builds au commit
  \`${COMMIT_SCRIPTS_BTBN}\`, le dernier avant la publication de la release. Ils récupèrent et compilent
  eux-mêmes les bibliothèques liées (x264, x265, etc.) ; leurs versions sont celles que ces scripts désignent.

### macOS arm64 et x64 : ffmpeg.martin-riedl.de

- Build : release datée \`9.0.2\` de https://ffmpeg.martin-riedl.de (builds statiques GPL v3, ffmpeg et ffprobe en
  deux zips séparés).
- Source de FFmpeg : \`${SOURCE_OFFICIELLE}\`, l'archive officielle de la version 9.0.2
  (https://ffmpeg.org/releases/), avec sa signature \`${SIGNATURE_OFFICIELLE}\` (clé de publication de FFmpeg,
  empreinte \`${EMPREINTE_CLE_FFMPEG}\`). La signature a été vérifiée avant la publication de cette release.
- Scripts de build : \`${SCRIPTS_RIEDL}\`, copie du dépôt https://git.martin-riedl.de/ffmpeg/build-script au moment
  où ce miroir a été fait. Ce dépôt n'étiquette pas ses états : les scripts exacts de ces deux builds ne sont pas
  désignés par l'hébergeur.
- Versions des bibliothèques liées : \`${VERSIONS_RIEDL.join('\`, \`')}\`, publiées par l'hébergeur à côté de chaque
  build (aom, x264, x265, openssl, etc.).

## Ce que cette release ne contient pas

Les sources des bibliothèques liées dans les builds (x264, x265, libvpx, etc.) ne sont pas copiées ici : elles sont
retrouvées par les scripts de build ci-dessus, aux versions indiquées. Pour toute source dont vous auriez besoin et
que vous ne parvenez pas à obtenir de cette façon, ouvrez une demande sur https://github.com/josias-koffi/champ-libre/issues :
nous la fournirons.

Les brevets liés à H.264 et H.265 sont indépendants du droit d'auteur et ne sont pas couverts par la GPL.
`
}

function lireArgs(argv) {
  const [cmd, dossier] = argv
  if (!['plan', 'verifier', 'sources', 'sommes'].includes(cmd ?? '')) {
    throw new Error('usage : miroir-ffmpeg.mjs plan | verifier <dossier> | sources <dossier> | sommes <dossier>')
  }
  if (cmd !== 'plan' && !dossier) throw new Error(`${cmd} : dossier manquant`)
  return { cmd, dossier: dossier && path.resolve(dossier) }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const { cmd, dossier } = lireArgs(process.argv.slice(2))
    const archives = planArchives(fs.readFileSync(MANIFESTE, 'utf8'))
    if (cmd === 'plan') {
      for (const a of archives) console.log(`${a.nom}\t${a.url}\t${a.sha256}`)
    } else if (cmd === 'sources') {
      fs.writeFileSync(path.join(dossier, 'SOURCES.md'), texteSources(archives))
    } else if (cmd === 'sommes') {
      console.log(`SHA256SUMS : ${ecrireSommes(dossier).length} fichiers`)
    } else {
      const problemes = verifierDossier(dossier, archives)
      if (problemes.length) {
        for (const p of problemes) console.error(`ÉCHEC ${p}`)
        process.exit(1)
      }
      console.log(`Vérifié : ${archives.length} archives identiques au manifeste, ${FICHIERS_SOURCE.length} fichiers de source.`)
    }
  } catch (e) {
    console.error(e.message)
    process.exit(2)
  }
}
