import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import test from 'node:test'
import { cratesDepuisMetadata, licenceNpm, lireManifeste, listerPaquetsEmbarques, nomFichier, produire } from './notices.mjs'

function paquet(nm, nom, pkg, fichiers = {}) {
  const d = path.join(nm, nom)
  fs.mkdirSync(d, { recursive: true })
  fs.writeFileSync(path.join(d, 'package.json'), JSON.stringify({ name: nom, version: '1.0.0', ...pkg }))
  for (const [f, c] of Object.entries(fichiers)) fs.writeFileSync(path.join(d, f), c)
}

function factice() {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'notices-'))
  const emb = path.join(tmp, 'embarques', 'node_modules')
  paquet(emb, 'hyperframes', { license: 'Apache-2.0' }, { LICENSE: 'Apache texte' })
  paquet(emb, '@hyperframes/player', { license: 'Apache-2.0' }, { 'LICENSE.md': 'Player texte' })
  paquet(emb, '@anthropic-ai/claude-agent-sdk', { license: 'SEE LICENSE IN README.md' }, { 'README.md': 'Conditions commerciales' })
  paquet(emb, 'sans-licence', { licenses: [{ type: 'MIT' }] })
  paquet(path.join(emb, 'hyperframes/node_modules'), 'imbrique', { license: 'ISC' }, { LICENCE: 'ISC texte' })
  const ui = path.join(tmp, 'ui')
  const nmUi = path.join(ui, 'node_modules')
  fs.mkdirSync(nmUi, { recursive: true })
  fs.writeFileSync(path.join(ui, 'package.json'), JSON.stringify({ dependencies: { react: '1' }, devDependencies: { vitest: '1' } }))
  paquet(nmUi, 'react', { license: 'MIT', dependencies: { scheduler: '1' } }, { LICENSE: 'MIT react' })
  paquet(nmUi, 'scheduler', { license: 'MIT' }, { LICENSE: 'MIT sched' })
  paquet(nmUi, 'vitest', { license: 'MIT' }, { LICENSE: 'dev' })
  return { tmp, emb, nmUi, sortie: path.join(tmp, 'sortie') }
}

test('produit index, README et un fichier par paquet', () => {
  const f = factice()
  const r = produire({ sortie: f.sortie, embarques: f.emb, interface: f.nmUi, cargo: false })
  const index = JSON.parse(fs.readFileSync(path.join(f.sortie, 'index.json'), 'utf8'))
  const noms = (g) => index.filter((e) => e.groupe === g).map((e) => e.nom)
  assert.deepEqual(noms('embarque').sort(), ['@anthropic-ai/claude-agent-sdk', '@hyperframes/player', 'hyperframes', 'imbrique', 'sans-licence'])
  assert.deepEqual(noms('interface'), ['react', 'scheduler']) // pas vitest : dépendance de développement
  assert.deepEqual(noms('telecharge'), ['Node.js', 'FFmpeg', 'Chrome headless shell'])
  assert.ok(fs.existsSync(path.join(f.sortie, 'README.txt')))
  for (const e of index) assert.ok(fs.existsSync(path.join(f.sortie, e.fichier)), e.fichier)
  const hf = index.find((e) => e.nom === 'hyperframes')
  assert.equal(hf.licence, 'Apache-2.0')
  assert.match(fs.readFileSync(path.join(f.sortie, hf.fichier), 'utf8'), /Apache texte/)
  assert.equal(index.find((e) => e.nom === 'sans-licence').licence, 'MIT')
  assert.equal(r.signales.length, 1)
  fs.rmSync(f.tmp, { recursive: true, force: true })
})

test('le SDK Anthropic est signalé et recopié tel quel', () => {
  const f = factice()
  produire({ sortie: f.sortie, embarques: f.emb, interface: f.nmUi, cargo: false })
  const index = JSON.parse(fs.readFileSync(path.join(f.sortie, 'index.json'), 'utf8'))
  const sdk = index.find((e) => e.nom === '@anthropic-ai/claude-agent-sdk')
  assert.equal(sdk.licence, 'SEE LICENSE IN README.md')
  const texte = fs.readFileSync(path.join(f.sortie, sdk.fichier), 'utf8')
  assert.match(texte, /ATTENTION/)
  assert.match(texte, /Conditions commerciales/)
  assert.match(fs.readFileSync(path.join(f.sortie, 'README.txt'), 'utf8'), /À signaler[\s\S]*claude-agent-sdk/)
  fs.rmSync(f.tmp, { recursive: true, force: true })
})

test('marche sans --embarques et le dit', () => {
  const f = factice()
  const messages = []
  produire({ sortie: f.sortie, interface: f.nmUi, cargo: false, log: (m) => messages.push(m) })
  const index = JSON.parse(fs.readFileSync(path.join(f.sortie, 'index.json'), 'utf8'))
  assert.equal(index.filter((e) => e.groupe === 'embarque').length, 0)
  assert.ok(messages.some((m) => m.includes('--embarques absent')))
  assert.match(fs.readFileSync(path.join(f.sortie, 'README.txt'), 'utf8'), /embarque\/\s+absent/)
  fs.rmSync(f.tmp, { recursive: true, force: true })
})

test('licenceNpm, nomFichier, lireManifeste', () => {
  assert.equal(licenceNpm({ license: { type: 'ISC' } }), 'ISC')
  assert.equal(licenceNpm({}), 'inconnue')
  assert.equal(nomFichier('@a/b', '1.0.0'), '@a__b@1.0.0')
  const m = lireManifeste('[node]\nversion = "24.1.0"\nlicence = "MIT"\n[[node.plateformes.x.archives]]\nversion = "no"\n[ffmpeg]\nversion = "9.0.2"\n')
  assert.equal(m.node.version, '24.1.0')
  assert.equal(m.ffmpeg.version, '9.0.2')
})

test('cratesDepuisMetadata ne garde que le graphe normal de l\'app', () => {
  const p = (name, source) => ({ id: name, name, version: '1.0.0', source, manifest_path: `/x/${name}/Cargo.toml` })
  const meta = {
    packages: [p('champ-libre', null), p('serde', 'registry'), p('tempfile', 'registry'), p('cc', 'registry')],
    resolve: {
      nodes: [
        { id: 'champ-libre', deps: [{ pkg: 'serde', dep_kinds: [{ kind: null }] }, { pkg: 'tempfile', dep_kinds: [{ kind: 'dev' }] }, { pkg: 'cc', dep_kinds: [{ kind: 'build' }] }] },
        { id: 'serde', deps: [] },
      ],
    },
  }
  assert.deepEqual(cratesDepuisMetadata(meta).map((c) => c.name).sort(), ['champ-libre', 'serde'])
})

test('les ressources embarquées : un node_modules par paquet installé, sans doublon', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'notices-emb-'))
  paquet(path.join(tmp, 'hyperframes-0.9.104', 'node_modules'), 'hyperframes', { license: 'Apache-2.0' })
  paquet(path.join(tmp, 'hyperframes-0.9.104', 'node_modules'), 'commun', { license: 'MIT' })
  paquet(path.join(tmp, 'adaptateurs', 'claude', 'node_modules'), 'claude-acp', { license: 'Apache-2.0' })
  paquet(path.join(tmp, 'adaptateurs', 'claude', 'node_modules'), 'commun', { license: 'MIT' })
  paquet(path.join(tmp, 'adaptateurs', 'codex', 'node_modules'), 'codex-acp', { license: 'Apache-2.0' })
  const noms = listerPaquetsEmbarques(tmp).map(({ pkg }) => pkg.name).sort()
  assert.deepEqual(noms, ['claude-acp', 'codex-acp', 'commun', 'hyperframes'])
})
