import assert from 'node:assert/strict'
import crypto from 'node:crypto'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import test from 'node:test'
import {
  BASE_MIROIR,
  FICHIERS_SOURCE,
  LICENCE_GPL,
  MANIFESTE,
  ecrireSommes,
  planArchives,
  texteSources,
  verifierDossier,
} from './miroir-ffmpeg.mjs'

const sha = (o) => crypto.createHash('sha256').update(o).digest('hex')
const GPL = 'GNU GENERAL PUBLIC LICENSE\n Version 3, 29 June 2007\n'

function manifeste(entrees) {
  return entrees
    .map(
      (e) => `[[ffmpeg.plateformes.${e.plat}.archives]]
miroirs = ["${BASE_MIROIR}${e.nom}"]
url = "https://exemple.test/${e.nom}"
sha256 = "${e.sha256}"
format = "zip"
taille = ${e.taille}
`,
    )
    .join('\n')
}

function factice() {
  const dossier = fs.mkdtempSync(path.join(os.tmpdir(), 'miroir-'))
  const contenus = { 'a.zip': Buffer.from('archive A'), 'b.zip': Buffer.from('archive B, plus longue') }
  const entrees = Object.entries(contenus).map(([nom, o], i) => ({ plat: `p${i}`, nom, sha256: sha(o), taille: o.length }))
  for (const [nom, o] of Object.entries(contenus)) fs.writeFileSync(path.join(dossier, nom), o)
  for (const nom of FICHIERS_SOURCE) fs.writeFileSync(path.join(dossier, nom), nom === LICENCE_GPL ? GPL : `contenu de ${nom}`)
  return { dossier, entrees, archives: planArchives(manifeste(entrees)) }
}

test('le manifeste réel est cohérent : 6 archives, un miroir chacune, noms uniques', () => {
  const archives = planArchives(fs.readFileSync(MANIFESTE, 'utf8'))
  assert.equal(archives.length, 6)
  assert.deepEqual(archives.map((a) => a.plateforme).sort(), ['linux-x64', 'macos-arm64', 'macos-arm64', 'macos-x64', 'macos-x64', 'windows-x64'])
  assert.equal(new Set(archives.map((a) => a.nom)).size, 6)
})

test('un dossier conforme passe, SHA256SUMS liste tout', () => {
  const f = factice()
  assert.deepEqual(verifierDossier(f.dossier, f.archives), [])
  ecrireSommes(f.dossier)
  const sommes = fs.readFileSync(path.join(f.dossier, 'SHA256SUMS'), 'utf8').trim().split('\n')
  assert.equal(sommes.length, 2 + FICHIERS_SOURCE.length)
  assert.ok(sommes.includes(`${sha(Buffer.from('archive A'))}  a.zip`))
})

test('une archive modifiée d\'un octet échoue (SHA-256)', () => {
  const f = factice()
  fs.writeFileSync(path.join(f.dossier, 'a.zip'), Buffer.from('archive X'))
  const p = verifierDossier(f.dossier, f.archives)
  assert.equal(p.length, 1)
  assert.match(p[0], /^a\.zip : SHA-256/)
})

test('une archive tronquée ou absente échoue', () => {
  const f = factice()
  fs.writeFileSync(path.join(f.dossier, 'b.zip'), Buffer.from('archive B'))
  fs.rmSync(path.join(f.dossier, 'a.zip'))
  const p = verifierDossier(f.dossier, f.archives)
  assert.ok(p.some((x) => x === 'a.zip : fichier absent'))
  assert.ok(p.some((x) => x.startsWith('b.zip : taille')))
})

test('source ou licence manquante, vide ou fausse : échec', () => {
  const f = factice()
  fs.rmSync(path.join(f.dossier, 'SOURCES.md'))
  fs.writeFileSync(path.join(f.dossier, 'ffmpeg-9.0.2.tar.xz'), '')
  fs.writeFileSync(path.join(f.dossier, LICENCE_GPL), 'MIT')
  const p = verifierDossier(f.dossier, f.archives)
  assert.ok(p.includes('SOURCES.md : fichier absent'))
  assert.ok(p.includes('ffmpeg-9.0.2.tar.xz : fichier vide'))
  assert.ok(p.some((x) => x.includes('GPL version 3')))
})

test('un manifeste incohérent est refusé', () => {
  const e = { plat: 'p', nom: 'a.zip', sha256: 'a'.repeat(64), taille: 1 }
  assert.throws(() => planArchives(manifeste([{ ...e, sha256: 'xyz' }])), /SHA-256 invalide/)
  assert.throws(() => planArchives(manifeste([e, { ...e, plat: 'q' }])), /en double/)
  assert.throws(() => planArchives(manifeste([{ ...e, taille: 0 }])), /taille/)
  assert.throws(() => planArchives(manifeste([e]).replace(BASE_MIROIR, 'https://autre.test/')), /exactement un miroir/)
  assert.throws(() => planArchives('[node]\nversion = "1"\n'), /aucune archive/)
})

test('SOURCES.md cite chaque archive, ses empreintes et les sources', () => {
  const f = factice()
  const t = texteSources(f.archives)
  for (const a of f.archives) assert.ok(t.includes(a.nom) && t.includes(a.sha256))
  for (const mot of ['7adfbe40dc', 'ffmpeg.org/releases', 'git.martin-riedl.de', 'GPL-3.0.txt', 'FCF986EA15E6E293A5644F10B4322F04D67658D8']) {
    assert.ok(t.includes(mot), mot)
  }
})
