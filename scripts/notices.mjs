#!/usr/bin/env node
// Produit le dossier THIRD-PARTY-NOTICES de l'installeur (issue #79).
//
//   node scripts/notices.mjs [--embarques <node_modules ou dossier des ressources embarquées>] [--interface <node_modules>] [--sortie <dossier>]
//                            [--sans-cargo]
//
// Par défaut : sortie = apps/desktop/src-tauri/ressources/THIRD-PARTY-NOTICES, interface =
// apps/desktop/ui/node_modules. Sans `--embarques`, le script le dit et continue.
// Aucune dépendance : Node seul, portable sur les trois systèmes.

import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const RACINE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const SORTIE_DEFAUT = path.join(RACINE, 'apps/desktop/src-tauri/ressources/THIRD-PARTY-NOTICES')
const INTERFACE_DEFAUT = path.join(RACINE, 'apps/desktop/ui/node_modules')
const MANIFESTE = path.join(RACINE, 'crates/champ-render/src/pack/manifeste.toml')
const URL_SOURCE_FFMPEG = 'https://github.com/josias-koffi/champ-libre/releases/tag/pack-ffmpeg-9.0.2'

const GROUPES = ['app', 'embarque', 'interface', 'telecharge']
const RE_FICHIER_LICENCE = /^(licen[cs]e|licen[cs]ing|copying|notice|unlicense)([-_.].*)?$/i
const RE_LICENCE_RENVOYEE = /^SEE LICENSE|^SEE LICENCE/i

// ---------------------------------------------------------------------------------------------
// Utilitaires

const lireJson = (f) => JSON.parse(fs.readFileSync(f, 'utf8'))

function estDossier(p) {
  try {
    return fs.statSync(p).isDirectory()
  } catch {
    return false
  }
}

/** Nom de fichier sûr et lisible : `@scope/nom` devient `@scope__nom`. */
export function nomFichier(nom, version) {
  return `${nom}@${version}`.replace(/[\\/]/g, '__').replace(/[^A-Za-z0-9@._+-]/g, '_')
}

/** Concatène les fichiers de licence d'un dossier (ordre alphabétique), ou renvoie null s'il n'y en a pas. */
export function lireTextesLicence(dossier) {
  let noms
  try {
    noms = fs.readdirSync(dossier)
  } catch {
    return null
  }
  const fichiers = noms
    .filter((n) => RE_FICHIER_LICENCE.test(n) && fs.statSync(path.join(dossier, n)).isFile())
    .sort()
  if (fichiers.length === 0) return null
  return fichiers
    .map((n) => (fichiers.length > 1 ? `----- ${n} -----\n` : '') + fs.readFileSync(path.join(dossier, n), 'utf8').trim())
    .join('\n\n')
}

/** Le champ `license` d'un package.json sous toutes ses formes. */
export function licenceNpm(pkg) {
  const l = pkg.license
  if (typeof l === 'string') return l
  if (l && typeof l.type === 'string') return l.type
  if (Array.isArray(pkg.licenses) && pkg.licenses.length > 0) {
    return pkg.licenses.map((x) => (typeof x === 'string' ? x : x.type)).filter(Boolean).join(' OR ')
  }
  return 'inconnue'
}

function depotNpm(pkg) {
  const r = pkg.repository
  const url = typeof r === 'string' ? r : r?.url
  return url ? url.replace(/^git\+/, '') : pkg.homepage || ''
}

// ---------------------------------------------------------------------------------------------
// Paquets npm

/** Tous les paquets d'un dossier node_modules (imbriqués et disposition pnpm compris), sans doublon. */
export function listerPaquetsNpm(nodeModules) {
  const vus = new Set()
  const trouves = []
  const visiter = (dossierNm) => {
    let entrees
    try {
      entrees = fs.readdirSync(dossierNm)
    } catch {
      return
    }
    for (const e of entrees) {
      if (e === '.bin') continue
      const chemin = path.join(dossierNm, e)
      if (e === '.pnpm') {
        for (const s of fs.readdirSync(chemin)) visiter(path.join(chemin, s, 'node_modules'))
        continue
      }
      if (e.startsWith('.')) continue
      if (e.startsWith('@')) {
        if (estDossier(chemin)) visiter(chemin)
        continue
      }
      if (!estDossier(chemin)) continue
      const reel = fs.realpathSync(chemin)
      if (vus.has(reel)) continue
      const manif = path.join(chemin, 'package.json')
      if (!fs.existsSync(manif)) continue
      vus.add(reel)
      let pkg
      try {
        pkg = lireJson(manif)
      } catch {
        continue
      }
      if (!pkg.name) continue
      trouves.push({ dossier: reel, pkg })
      visiter(path.join(chemin, 'node_modules'))
    }
  }
  visiter(nodeModules)
  return trouves
}

/**
 * Les dossiers `node_modules` sous `dossier` : lui-même s'il en est un, sinon ceux trouvés jusqu'à trois niveaux
 * plus bas (les ressources embarquées en ont un par paquet installé : hyperframes, adaptateurs).
 */
export function racinesNodeModules(dossier, profondeur = 3) {
  if (path.basename(dossier) === 'node_modules') return [dossier]
  if (profondeur === 0 || !estDossier(dossier)) return []
  let entrees = []
  try {
    entrees = fs.readdirSync(dossier)
  } catch {
    return []
  }
  return entrees.filter((e) => !e.startsWith('.') || e === 'node_modules').flatMap((e) => racinesNodeModules(path.join(dossier, e), profondeur - 1))
}

/** Les paquets de plusieurs `node_modules`, sans doublon (même nom, même version). */
export function listerPaquetsEmbarques(dossier) {
  const vus = new Set()
  return racinesNodeModules(dossier)
    .flatMap((nm) => listerPaquetsNpm(nm))
    .filter(({ pkg }) => {
      const cle = `${pkg.name}@${pkg.version}`
      if (vus.has(cle)) return false
      vus.add(cle)
      return true
    })
}

/** Trouve le dossier d'une dépendance comme le fait Node : en remontant les `node_modules`. */
function resoudre(nom, depuis) {
  let d = fs.realpathSync(depuis)
  for (;;) {
    for (const c of [path.join(d, 'node_modules', nom), path.basename(d) === 'node_modules' ? path.join(d, nom) : null]) {
      if (c && fs.existsSync(path.join(c, 'package.json'))) return fs.realpathSync(c)
    }
    const parent = path.dirname(d)
    if (parent === d) return null
    d = parent
  }
}

/** Dépendances de production de `package.json` (et leur fermeture), lues dans `nodeModules`. */
export function paquetsProduction(packageJson, nodeModules) {
  const racine = lireJson(packageJson)
  const vus = new Set()
  const trouves = []
  const manquants = []
  const visiter = (nom, depuis) => {
    const dossier = resoudre(nom, depuis)
    if (!dossier) return manquants.push(nom)
    if (vus.has(dossier)) return
    vus.add(dossier)
    const pkg = lireJson(path.join(dossier, 'package.json'))
    trouves.push({ dossier, pkg })
    for (const dep of Object.keys(pkg.dependencies ?? {})) visiter(dep, dossier)
    for (const dep of Object.keys(pkg.optionalDependencies ?? {})) {
      if (resoudre(dep, dossier)) visiter(dep, dossier)
    }
  }
  // On part d'un dossier fictif dont `node_modules` est celui donné.
  const depart = path.dirname(path.resolve(nodeModules))
  for (const dep of Object.keys(racine.dependencies ?? {})) visiter(dep, depart)
  return { trouves, manquants }
}

/** Écrit un fichier par paquet npm et renvoie les entrées d'index. */
function ecrirePaquetsNpm(paquets, groupe, sortie) {
  const entrees = []
  const signales = []
  const dossierGroupe = path.join(sortie, groupe)
  fs.mkdirSync(dossierGroupe, { recursive: true })
  for (const { dossier, pkg } of paquets.sort((a, b) => a.pkg.name.localeCompare(b.pkg.name) || a.pkg.version.localeCompare(b.pkg.version))) {
    const version = pkg.version ?? '0'
    const licence = licenceNpm(pkg)
    let texte = lireTextesLicence(dossier)
    let note = ''
    if (RE_LICENCE_RENVOYEE.test(licence)) {
      signales.push(`${pkg.name} ${version} : « ${licence} » (conditions propres à l'éditeur, à lire avec soin)`)
      note = `ATTENTION : la licence de ce paquet n'est pas une licence libre standard. Le champ « license » du paquet dit : « ${licence} ».\nSes conditions sont reprises ci-dessous telles quelles.\n\n`
      if (!texte) {
        for (const r of ['README.md', 'readme.md', 'README']) {
          const f = path.join(dossier, r)
          if (fs.existsSync(f)) {
            texte = `----- ${r} -----\n` + fs.readFileSync(f, 'utf8').trim()
            break
          }
        }
      }
    }
    const depot = depotNpm(pkg)
    const entete = [`Nom : ${pkg.name}`, `Version : ${version}`, `Licence : ${licence}`, depot && `Dépôt : ${depot}`]
      .filter(Boolean)
      .join('\n')
    const fichier = `${groupe}/${nomFichier(pkg.name, version)}.txt`
    fs.writeFileSync(
      path.join(sortie, fichier),
      `${entete}\n\n${note}${texte ?? "Le paquet ne contient pas de fichier de licence ; la licence indiquée ci-dessus est celle de son package.json.\n"}\n`,
    )
    entrees.push({ nom: pkg.name, version, licence, groupe, fichier })
  }
  return { entrees, signales }
}

// ---------------------------------------------------------------------------------------------
// Crates Rust

/** Crates du graphe de l'app (dépendances normales seulement), d'après `cargo metadata`. */
export function cratesDepuisMetadata(meta, nomApp = 'champ-libre') {
  const parId = new Map(meta.packages.map((p) => [p.id, p]))
  const noeuds = new Map(meta.resolve.nodes.map((n) => [n.id, n]))
  const racine = meta.packages.find((p) => p.name === nomApp && !p.source)
  if (!racine) throw new Error(`crate « ${nomApp} » introuvable dans cargo metadata`)
  const vus = new Set()
  const pile = [racine.id]
  while (pile.length > 0) {
    const id = pile.pop()
    if (vus.has(id)) continue
    vus.add(id)
    for (const d of noeuds.get(id)?.deps ?? []) {
      if ((d.dep_kinds ?? []).some((k) => k.kind === null)) pile.push(d.pkg)
    }
  }
  return [...vus].map((id) => parId.get(id)).filter(Boolean)
}

function ecrireCrates(crates, sortie, licenceApp) {
  const entrees = []
  const dossierGroupe = path.join(sortie, 'app')
  fs.mkdirSync(dossierGroupe, { recursive: true })
  for (const c of crates.sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version))) {
    const licence = c.license || (c.license_file ? `voir ${c.license_file}` : 'inconnue')
    let texte = lireTextesLicence(path.dirname(c.manifest_path))
    if (!texte && !c.source) texte = licenceApp // crate du dépôt : même licence que Champ Libre
    const entete = [`Nom : ${c.name}`, `Version : ${c.version}`, `Licence : ${licence}`, c.repository && `Dépôt : ${c.repository}`]
      .filter(Boolean)
      .join('\n')
    const fichier = `app/${nomFichier(c.name, c.version)}.txt`
    fs.writeFileSync(
      path.join(sortie, fichier),
      `${entete}\n\n${texte ?? "Le crate ne contient pas de fichier de licence dans le registre local ; la licence indiquée ci-dessus est celle de son Cargo.toml.\n"}\n`,
    )
    entrees.push({ nom: c.name, version: c.version, licence, groupe: 'app', fichier })
  }
  return entrees
}

function lireCrates(racine) {
  const sortie = execFileSync(
    'cargo',
    ['metadata', '--format-version', '1', '--offline', '--manifest-path', path.join(racine, 'apps/desktop/src-tauri/Cargo.toml')],
    { encoding: 'utf8', maxBuffer: 512 * 1024 * 1024, cwd: racine },
  )
  return cratesDepuisMetadata(JSON.parse(sortie))
}

// ---------------------------------------------------------------------------------------------
// Composants téléchargés au premier usage

/** Lit `version` et `licence` des sections [node], [ffmpeg], [chrome] du manifeste du pack. */
export function lireManifeste(texte) {
  const res = {}
  let section = null
  for (const ligne of texte.split(/\r?\n/)) {
    const t = ligne.trim()
    const m = /^\[([A-Za-z0-9_.-]+)\]$/.exec(t)
    if (m) {
      section = m[1].includes('.') ? null : m[1]
      if (section) res[section] ??= {}
      continue
    }
    if (t.startsWith('[')) {
      section = null
      continue
    }
    const kv = /^(version|licence|source)\s*=\s*"(.*)"\s*$/.exec(t)
    if (kv && section) res[section][kv[1]] = kv[2]
  }
  return res
}

function ecrireTelecharges(manifeste, sortie) {
  const dossier = path.join(sortie, 'telecharge')
  fs.mkdirSync(dossier, { recursive: true })
  const defs = [
    {
      cle: 'node',
      nom: 'Node.js',
      licence: 'MIT',
      texte: (v) =>
        `Node.js ${v} est téléchargé depuis nodejs.org au premier lancement. Il n'est pas inclus dans l'installeur.\nLicence MIT, avec les notices des composants tiers : le fichier LICENSE est dans l'archive téléchargée (dossier de données de Champ Libre).\nSource : https://github.com/nodejs/node`,
    },
    {
      cle: 'ffmpeg',
      nom: 'FFmpeg',
      licence: 'GPL-3.0-or-later (programme séparé)',
      texte: (v) =>
        `FFmpeg ${v} (avec ffprobe), build statique GPL v3 (--enable-gpl --enable-version3, libx264, libx265), est téléchargé au premier lancement. Il n'est pas inclus dans l'installeur.\nChamp Libre le lance comme un programme séparé, sans liaison : il n'en est pas une œuvre dérivée.\nLicence : GNU General Public License version 3, https://www.gnu.org/licenses/gpl-3.0.html\nSource correspondante : ${URL_SOURCE_FFMPEG}\n(miroir de la source à venir ; en attendant, la source est celle du projet FFmpeg, https://ffmpeg.org/download.html, et des builds de BtbN : https://github.com/BtbN/FFmpeg-Builds).`,
    },
    {
      cle: 'chrome',
      nom: 'Chrome headless shell',
      licence: 'Google Chrome, tous droits réservés',
      texte: (v) =>
        `Chrome headless shell ${v} (Chrome for Testing) est téléchargé directement depuis Google au premier rendu. Champ Libre ne le redistribue jamais.\nSes conditions sont celles de Google Chrome (chrome://terms). Le fichier LICENSE.headless_shell, livré avec ce téléchargement, rassemble les licences de Chromium et de ses composants tiers (BSD pour l'essentiel).`,
    },
  ]
  return defs.map((d) => {
    const version = manifeste[d.cle]?.version ?? 'inconnue'
    const fichier = `telecharge/${nomFichier(d.nom.replace(/\s+/g, '-'), version)}.txt`
    fs.writeFileSync(
      path.join(sortie, fichier),
      `Nom : ${d.nom}\nVersion : ${version}\nLicence : ${d.licence}\n\n${d.texte(version)}\n`,
    )
    return { nom: d.nom, version, licence: d.licence, groupe: 'telecharge', fichier }
  })
}

// ---------------------------------------------------------------------------------------------
// Assemblage

function ecrireReadme(sortie, { embarques, signales, nombres }) {
  const lignes = [
    'LICENCES DES COMPOSANTS TIERS DE CHAMP LIBRE',
    '============================================',
    '',
    'Champ Libre est distribué sous la licence GNU Affero General Public License version 3 (fichier LICENSE).',
    "Il s'appuie sur des logiciels libres dont les licences sont reproduites ici.",
    '',
    'Contenu de ce dossier',
    '---------------------',
    `app/        ${nombres.app} crates Rust compilés dans l'application (nom, version, licence, texte).`,
    `interface/  ${nombres.interface} paquets npm de l'interface (dépendances de production).`,
    embarques
      ? `embarque/   ${nombres.embarque} paquets npm joints à l'installeur : hyperframes, @hyperframes/player, les adaptateurs ACP de Claude Code et de Codex, et toutes leurs dépendances.`
      : "embarque/   absent : les paquets embarqués n'ont pas été fournis lors de la génération de ce dossier.",
    "telecharge/ composants téléchargés au premier usage (Node.js, FFmpeg, Chrome headless shell) : ils ne sont PAS dans l'installeur.",
    "index.json  la liste de tout cela, lue par l'écran Licences (Réglages).",
    '',
    "Ce que contient l'installeur",
    '----------------------------',
    "L'application, l'interface, hyperframes et les adaptateurs ACP avec leurs dépendances.",
    '',
    'Ce qui est téléchargé au premier usage',
    '--------------------------------------',
    '- Node.js (MIT), depuis nodejs.org.',
    `- FFmpeg et ffprobe (GPL v3), programme séparé. Source correspondante : ${URL_SOURCE_FFMPEG} (miroir à venir).`,
    '- Chrome headless shell, depuis Google. Champ Libre ne le redistribue jamais.',
  ]
  if (signales.length > 0) {
    lignes.push('', 'À signaler', '-----------')
    for (const s of signales) lignes.push(`- ${s}`)
  }
  lignes.push('', 'Ce dossier est produit par scripts/notices.mjs ; ce n\'est pas un avis juridique.', '')
  fs.writeFileSync(path.join(sortie, 'README.txt'), lignes.join('\n'))
}

/** Produit tout le dossier. `options` : racine, sortie, embarques, interface, cargo (booléen), log. */
export function produire(options = {}) {
  const racine = options.racine ?? RACINE
  const sortie = options.sortie ?? SORTIE_DEFAUT
  const log = options.log ?? (() => {})
  const nodeInterface = options.interface ?? INTERFACE_DEFAUT
  fs.rmSync(sortie, { recursive: true, force: true })
  fs.mkdirSync(sortie, { recursive: true })

  const index = []
  const signales = []
  const nombres = { app: 0, embarque: 0, interface: 0, telecharge: 0 }
  const texteApp = fs.existsSync(path.join(racine, 'LICENSE')) ? fs.readFileSync(path.join(racine, 'LICENSE'), 'utf8') : null

  // Champ Libre lui-même et ses crates.
  if (options.cargo !== false) {
    const crates = lireCrates(racine)
    index.push(...ecrireCrates(crates, sortie, texteApp))
  } else {
    log('Crates Rust ignorés (--sans-cargo).')
  }
  if (texteApp) {
    fs.mkdirSync(path.join(sortie, 'app'), { recursive: true })
    fs.writeFileSync(path.join(sortie, 'app/champ-libre-LICENSE.txt'), texteApp)
    index.unshift({ nom: 'Champ Libre', version: '', licence: 'AGPL-3.0', groupe: 'app', fichier: 'app/champ-libre-LICENSE.txt' })
  }

  // Interface.
  const pkgInterface = path.join(path.dirname(path.resolve(nodeInterface)), 'package.json')
  if (estDossier(nodeInterface) && fs.existsSync(pkgInterface)) {
    const { trouves, manquants } = paquetsProduction(pkgInterface, nodeInterface)
    if (manquants.length > 0) log(`Interface : dépendances introuvables : ${manquants.join(', ')}`)
    const r = ecrirePaquetsNpm(trouves, 'interface', sortie)
    index.push(...r.entrees)
    signales.push(...r.signales)
  } else {
    log(`Interface : ${nodeInterface} introuvable (pnpm install), groupe ignoré.`)
  }

  // Embarqués.
  const embarques = Boolean(options.embarques) && estDossier(options.embarques)
  if (embarques) {
    const r = ecrirePaquetsNpm(listerPaquetsEmbarques(options.embarques), 'embarque', sortie)
    index.push(...r.entrees)
    signales.push(...r.signales)
  } else {
    log(options.embarques ? `Embarqués : ${options.embarques} introuvable, groupe ignoré.` : 'Embarqués : --embarques absent, groupe ignoré.')
  }

  // Téléchargés.
  const manifeste = fs.existsSync(MANIFESTE) && racine === RACINE ? lireManifeste(fs.readFileSync(MANIFESTE, 'utf8')) : {}
  index.push(...ecrireTelecharges(manifeste, sortie))

  for (const e of index) nombres[e.groupe]++
  index.sort((a, b) => GROUPES.indexOf(a.groupe) - GROUPES.indexOf(b.groupe))
  fs.writeFileSync(path.join(sortie, 'index.json'), JSON.stringify(index, null, 2) + '\n')
  ecrireReadme(sortie, { embarques, signales, nombres })
  return { index, signales, nombres }
}

function lireArgs(argv) {
  // Le script de préparation des ressources donne le dossier embarqué par la variable CHAMP_EMBARQUES.
  const o = { cargo: true, embarques: process.env.CHAMP_EMBARQUES ? path.resolve(process.env.CHAMP_EMBARQUES) : undefined }
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i]
    if (a === '--embarques') o.embarques = path.resolve(argv[++i] ?? '')
    else if (a === '--interface') o.interface = path.resolve(argv[++i] ?? '')
    else if (a === '--sortie') o.sortie = path.resolve(argv[++i] ?? '')
    else if (a === '--sans-cargo') o.cargo = false
    else throw new Error(`Option inconnue : ${a}`)
  }
  return o
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const r = produire({ ...lireArgs(process.argv.slice(2)), log: (m) => console.log(m) })
    console.log(`Licences : ${r.index.length} entrées (${Object.entries(r.nombres).map(([g, n]) => `${g} ${n}`).join(', ')}).`)
    for (const s of r.signales) console.log(`À signaler : ${s}`)
  } catch (e) {
    console.error(`notices.mjs : ${e.message}`)
    process.exit(1)
  }
}
