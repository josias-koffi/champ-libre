// Tests du mécanisme de gabarits du faux agent (extraire, calculer, si, ecrire, moments_gardes) et du scénario `video`.
import test from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ici = dirname(fileURLToPath(import.meta.url));
const agent = join(ici, 'faux-agent.mjs');
const mcpVideo = join(ici, 'mcp-video-de-test.mjs');

// Faux client ACP : lance l'agent sur un scénario (fichier), ouvre une session dans `cwd`, joue un prompt.
async function jouer(fichierScenario, cwd, env = []) {
  const proc = spawn(process.execPath, [agent, '--scenario', fichierScenario], { stdio: ['pipe', 'pipe', 'inherit'] });
  const attentes = new Map();
  const messages = [];
  createInterface({ input: proc.stdout }).on('line', (l) => {
    const m = JSON.parse(l);
    if (m.method) messages.push(m);
    else attentes.get(m.id)?.(m);
  });
  let id = 1;
  const requete = (method, params) => {
    const i = id++;
    const p = new Promise((ok) => attentes.set(i, ok));
    proc.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: i, method, params }) + '\n');
    return p;
  };
  await requete('initialize', { protocolVersion: 1, clientCapabilities: {} });
  const mcpServers = [{ name: 'champ', command: process.execPath, args: [mcpVideo], env }];
  const { result } = await requete('session/new', { cwd, mcpServers });
  const r = await requete('session/prompt', { sessionId: result.sessionId, prompt: [{ type: 'text', text: 'go' }] });
  proc.stdin.end();
  await new Promise((ok) => (proc.exitCode !== null ? ok() : proc.on('exit', ok)));
  const updates = messages.filter((m) => m.method === 'session/update').map((m) => m.params.update);
  return {
    reponse: r,
    updates,
    texte: updates.filter((u) => u.sessionUpdate === 'agent_message_chunk').map((u) => u.content.text).join(''),
  };
}

const dossierTemp = () => mkdtempSync(join(tmpdir(), 'faux-video-'));
const lireJournal = (f) => (existsSync(f) ? readFileSync(f, 'utf8').trim().split('\n').filter(Boolean).map((l) => JSON.parse(l)) : []);

const projetAvec = (...lignes) => JSON.stringify({ nom: 'essai', sources: lignes }, null, 2);
const LIGNE = 'sources/prise/entretien.mp4, 01:30, 1920x1080, audio, transcription faite';

// ---------- Mécanisme ----------

test('mécanisme : extraire, calculer, si, ecrire, moments_gardes', async () => {
  const d = dossierTemp();
  try {
    const scenario = join(d, 's.json');
    writeFileSync(scenario, JSON.stringify({ tours: [[
      { mcp: { serveur: 'champ', outil: 'projet_lire', arguments: {} } },
      { extraire: { regex: '"sources/(?<source>[^",]+),(?: (?<mm>\\d+):(?<ss>\\d{2}),)?', defauts: { duree: 7 } } },
      { calculer: { demi: 'duree / 2', m1_debut: '1 + 2 * 3', m1_duree: 'min(4, demi)', m2_debut: '(1 + 2) * 3', m2_duree: 'max(2, 1)' } },
      { mcp: { serveur: 'champ', outil: 'proposer_plan', arguments: { cible_s: '{{demi}}', texte: 'src={{source}}', inconnu: '{{rien}}' } } },
      { moments_gardes: { prefixe: 'm', nombre: 2, regex: 'gardées : ([\\d, ]+)' } },
      { ecrire: { chemin: 'a/b/c.txt', contenu: ['{{source}}|{{duree}}|{{total}}', '{{#moments}}[{{n}}:{{debut}}+{{duree}}@{{start}}:{{source}}]{{/moments}}'] } },
      { ecrire: { chemin: '../dehors.txt', contenu: 'non' } },
      { si: { present: 'total' }, alors: [{ dire: 'avec total ' }], sinon: [{ dire: 'sans total' }] },
      { si: { present: 'absent' }, alors: [{ dire: 'ne doit pas sortir' }, { fin: 'refusal' }] },
      { dire: 'fin' },
    ]] }));
    const journal = join(d, 'j.jsonl');
    const env = [
      { name: 'FAUX_MCP_PROJET', value: projetAvec(LIGNE) },
      { name: 'FAUX_MCP_PLAN', value: 'La personne valide le plan. Étapes gardées : 2' },
      { name: 'FAUX_MCP_JOURNAL', value: journal },
    ];
    const r = await jouer(scenario, d, env);
    assert.equal(r.reponse.result.stopReason, 'end_turn');
    assert.equal(r.texte, 'avec total fin');
    // La durée vient de la regex (90 s), les nombres gardent leur type dans les arguments, l'inconnu reste tel quel.
    const plan = lireJournal(journal).find((x) => x.outil === 'proposer_plan');
    assert.deepEqual(plan.arguments, { cible_s: 45, texte: 'src=prise/entretien.mp4', inconnu: '{{rien}}' });
    // Seul le moment 2 est gardé : (1+2)*3 = 9, durée 2, cumulé 0, total 2.
    assert.equal(readFileSync(join(d, 'a/b/c.txt'), 'utf8'), 'prise/entretien.mp4|90|2\n[1:9+2@0:prise/entretien.mp4]\n');
    assert.equal(existsSync(join(d, '..', 'dehors.txt')), false);
    const ecritures = r.updates.filter((u) => u.sessionUpdate === 'tool_call' && u.kind === 'edit');
    assert.equal(ecritures.length, 2);
    assert.equal(r.updates.filter((u) => u.sessionUpdate === 'tool_call_update' && u.status === 'failed').length, 1);
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});

test('mécanisme : durée par défaut si la source n’a pas été sondée', async () => {
  const d = dossierTemp();
  try {
    const scenario = join(d, 's.json');
    writeFileSync(scenario, JSON.stringify({ tours: [[
      { mcp: { serveur: 'champ', outil: 'projet_lire', arguments: {} } },
      { extraire: { regex: '"sources/(?<source>[^",]+\\.mp4),(?: (?<mm>\\d+):(?<ss>\\d{2}),)?', defauts: { duree: 60 } } },
      { dire: '{{source}}={{duree}}' },
    ]] }));
    const r = await jouer(scenario, d, [{ name: 'FAUX_MCP_PROJET', value: projetAvec('sources/x.mp4, transcription en attente') }]);
    assert.equal(r.texte, 'x.mp4=60');
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});

// ---------- Scénario video ----------

const VIDEO = join(ici, 'scenarios', 'video.json');

test('video : sans source, invite à déposer une vidéo et s’arrête', async () => {
  const d = dossierTemp();
  try {
    const journal = join(d, 'j.jsonl');
    const env = [
      { name: 'FAUX_MCP_PROJET', value: JSON.stringify({ nom: 'essai', fichiers: ['sources/', 'sources/notes.txt'], sources: ['sources/notes.txt, rien à transcrire'] }) },
      { name: 'FAUX_MCP_JOURNAL', value: journal },
    ];
    const r = await jouer(VIDEO, d, env);
    assert.equal(r.reponse.result.stopReason, 'end_turn');
    assert.ok(r.texte.endsWith('Dépose une vidéo avec le bouton + pour commencer.'));
    assert.deepEqual(lireJournal(journal).map((x) => x.outil), ['projet_lire']);
    assert.equal(existsSync(join(d, 'scenes')), false);
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});

test('video : parcours complet, plan validé, compositions écrites', async () => {
  const d = dossierTemp();
  try {
    const journal = join(d, 'j.jsonl');
    const env = [
      // `fichiers` cite aussi la source (sans durée) : seule la ligne de `sources` compte.
      { name: 'FAUX_MCP_PROJET', value: JSON.stringify({ nom: 'essai', fichiers: ['sources/', 'sources/prise/'], sources: [LIGNE] }, null, 2) },
      { name: 'FAUX_MCP_PLAN', value: 'La personne valide le plan. Étapes gardées : 1, 3' },
      { name: 'FAUX_MCP_JOURNAL', value: journal },
    ];
    const r = await jouer(VIDEO, d, env);
    assert.equal(r.reponse.result.stopReason, 'end_turn');
    const appels = lireJournal(journal);
    assert.deepEqual(appels.map((x) => x.outil), ['projet_lire', 'transcrire', 'transcription_lire', 'proposer_plan', 'apercu_afficher']);
    assert.deepEqual(appels[1].arguments, { source: 'sources/prise/entretien.mp4' });
    assert.deepEqual(appels[2].arguments, { source: 'sources/prise/entretien.mp4' });
    assert.match(r.texte, /J'ai lu la transcription\. Je peux la résumer, la sous-titrer ou la découper en clips 9:16\./);

    const plan = appels[3].arguments;
    assert.equal(plan.titre, 'Résumé de 30 s');
    assert.equal(plan.cible_s, 30);
    // Durée 90 s : trois moments de 10 s au début, au milieu et à la fin.
    assert.deepEqual(plan.etapes.map((e) => [e.debut_s, e.duree_s, e.source]), [
      [0, 10, 'sources/prise/entretien.mp4'],
      [40, 10, 'sources/prise/entretien.mp4'],
      [80, 10, 'sources/prise/entretien.mp4'],
    ]);

    // Moments 1 et 3 gardés : deux <video> aux départs cumulés 0 et 10.
    const principal = readFileSync(join(d, 'scenes/16x9/index.html'), 'utf8');
    assert.match(principal, /data-composition-id="principal"[^>]*data-width="1920" data-height="1080" data-duration="20"/);
    const videos = [...principal.matchAll(/<video [^>]*>/g)].map((m) => m[0]);
    assert.equal(videos.length, 2);
    assert.match(videos[0], /src="\.\.\/\.\.\/sources\/prise\/entretien\.mp4"[^>]*data-start="0" data-duration="10" data-media-start="0"/);
    assert.match(videos[1], /data-start="10" data-duration="10" data-media-start="80"/);
    assert.doesNotMatch(principal, /\{\{|\}\}/);
    assert.match(principal, /window\.__timelines\["principal"\] = tl;/);

    const clip = readFileSync(join(d, 'scenes/clips/moment-1/index.html'), 'utf8');
    assert.match(clip, /data-composition-id="moment-1"[^>]*data-width="1080" data-height="1920" data-duration="10"/);
    assert.match(clip, /src="\.\.\/\.\.\/\.\.\/sources\/prise\/entretien\.mp4"[^>]*data-media-start="0"/);
    assert.doesNotMatch(clip, /\{\{|\}\}/);
    assert.match(r.texte, /l'aperçu est prêt/);
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});

test('video : plan refusé, rien n’est écrit', async () => {
  const d = dossierTemp();
  try {
    const journal = join(d, 'j.jsonl');
    const env = [
      { name: 'FAUX_MCP_PROJET', value: projetAvec(LIGNE) },
      { name: 'FAUX_MCP_PLAN', value: 'La personne refuse ce plan : propose autre chose.' },
      { name: 'FAUX_MCP_JOURNAL', value: journal },
    ];
    const r = await jouer(VIDEO, d, env);
    assert.equal(r.reponse.result.stopReason, 'end_turn');
    assert.equal(existsSync(join(d, 'scenes')), false);
    assert.equal(lireJournal(journal).some((x) => x.outil === 'apercu_afficher'), false);
    assert.match(r.texte, /je ne touche à rien/);
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});

// ---------- Scénario marque ----------

const MARQUE = join(ici, 'scenarios', 'marque.json');
const SESSION_MARQUE = JSON.stringify({ marque: 'Atelier Lumen', session: 'marque : lis les documents de charte/ et propose la fiche avec marque_proposer' }, null, 2);

test('marque : session de marque, la fiche est proposée avec les couleurs, la police et les deux règles', async () => {
  const d = dossierTemp();
  try {
    const journal = join(d, 'j.jsonl');
    const env = [
      { name: 'FAUX_MCP_PROJET', value: SESSION_MARQUE },
      { name: 'FAUX_MCP_MARQUE_PROPOSER', value: 'La personne valide la fiche.' },
      { name: 'FAUX_MCP_JOURNAL', value: journal },
    ];
    const r = await jouer(MARQUE, d, env);
    assert.equal(r.reponse.result.stopReason, 'end_turn');
    const appels = lireJournal(journal);
    assert.deepEqual(appels.map((x) => x.outil), ['projet_lire', 'marque_proposer']);
    const fiche = appels[1].arguments;
    assert.equal(fiche.nom, 'Atelier Lumen');
    assert.deepEqual(fiche.couleurs.map((c) => [c.hex, c.role]), [['#141110', 'fond'], ['#efe7dd', 'texte'], ['#e9a23b', 'accent']]);
    assert.equal(fiche.polices[0].famille, 'IBM Plex Sans');
    assert.deepEqual(fiche.regles.map((x) => [x.texte, x.page]), [['Logo toujours en haut à gauche', 3], ['Jamais de rouge', 6]]);
    assert.ok(fiche.ton.length > 0);
    assert.match(r.texte, /La personne valide la fiche\./);
    assert.equal(existsSync(join(d, 'scenes')), false);
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});

test('marque : projet sans marque, invite à en choisir une et s’arrête', async () => {
  const d = dossierTemp();
  try {
    const journal = join(d, 'j.jsonl');
    const env = [
      { name: 'FAUX_MCP_PROJET', value: JSON.stringify({ nom: 'essai', marque: null, marque_note: 'aucune marque' }) },
      { name: 'FAUX_MCP_MARQUE_LIRE', value: "Le projet n'a pas de marque." },
      { name: 'FAUX_MCP_JOURNAL', value: journal },
    ];
    const r = await jouer(MARQUE, d, env);
    assert.equal(r.reponse.result.stopReason, 'end_turn');
    assert.ok(r.texte.endsWith("Choisis une marque dans l'en-tête du projet pour commencer."));
    assert.deepEqual(lireJournal(journal).map((x) => x.outil), ['projet_lire', 'marque_lire']);
    assert.equal(existsSync(join(d, 'scenes')), false);
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});

test('marque : projet rattaché, composition avec #ff0000, essai puis règle proposée', async () => {
  const d = dossierTemp();
  try {
    const journal = join(d, 'j.jsonl');
    const env = [
      { name: 'FAUX_MCP_PROJET', value: JSON.stringify({ nom: 'essai', marque: 'atelier-lumen', marque_note: 'Marque « Atelier Lumen » : appelle marque_lire.' }) },
      { name: 'FAUX_MCP_MARQUE_LIRE', value: 'Marque : Atelier Lumen. Logo : ../../marque/logo.svg ; polices : ../../marque/polices.css' },
      { name: 'FAUX_MCP_RENDRE', value: 'Essai prêt. Écarts à la charte : #ff0000 hors charte.' },
      { name: 'FAUX_MCP_REGLE_PROPOSER', value: 'La personne retient la règle « Jamais de rouge ».' },
      { name: 'FAUX_MCP_JOURNAL', value: journal },
    ];
    const r = await jouer(MARQUE, d, env);
    assert.equal(r.reponse.result.stopReason, 'end_turn');
    const appels = lireJournal(journal);
    assert.deepEqual(appels.map((x) => x.outil), ['projet_lire', 'marque_lire', 'apercu_afficher', 'rendre', 'regle_proposer']);
    assert.deepEqual(appels[3].arguments, { genre: 'essai', secondes: 3 });
    assert.equal(appels[4].arguments.texte, 'Jamais de rouge');
    assert.ok(appels[4].arguments.raison.length > 0);
    const html = readFileSync(join(d, 'scenes/16x9/index.html'), 'utf8');
    assert.match(html, /href="\.\.\/\.\.\/marque\/polices\.css"/);
    assert.match(html, /url\(\.\.\/\.\.\/marque\/logo\.svg\)/);
    assert.match(html, /#ff0000/);
    assert.match(html, /data-composition-id="principal"[^>]*data-width="1920" data-height="1080"/);
    assert.match(html, /window\.__timelines = window\.__timelines \|\| \{\};/);
    assert.match(html, /window\.__timelines\["principal"\] = tl;/);
    assert.doesNotMatch(html, /\{\{|\}\}/);
    assert.match(r.texte, /Écarts à la charte : #ff0000/);
    assert.match(r.texte, /retient la règle/);
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});

// ---------- Scénario `generer` ----------

const GENERER = join(ici, 'scenarios', 'generer.json');

test('generer : réussite, l’image générée est dans la composition', async () => {
  const d = dossierTemp();
  try {
    const journal = join(d, 'j.jsonl');
    const env = [{ name: 'FAUX_MCP_JOURNAL', value: journal }];
    const r = await jouer(GENERER, d, env);
    assert.equal(r.reponse.result.stopReason, 'end_turn');
    const appels = lireJournal(journal);
    assert.deepEqual(appels.map((x) => x.outil), ['projet_lire', 'fournisseurs_lire', 'generer', 'apercu_afficher']);
    assert.deepEqual(appels[1].arguments, { usage: 'image' });
    assert.deepEqual(appels[2].arguments, {
      usage: 'image',
      texte: 'Bureau au lever du soleil, lumière chaude',
      format: '16:9',
      raison: "Plan d'ouverture",
    });
    const html = readFileSync(join(d, 'scenes/16x9/index.html'), 'utf8');
    assert.match(html, /<img id="image" class="clip" src="\.\.\/\.\.\/sources\/genere\/bureau\.png"/);
    assert.match(html, /Bureau au lever du soleil/);
    assert.match(html, /data-composition-id="principal"[^>]*data-width="1920" data-height="1080"/);
    assert.match(html, /window\.__timelines = window\.__timelines \|\| \{\};/);
    assert.match(html, /window\.__timelines\["principal"\] = tl;/);
    assert.doesNotMatch(html, /\{\{|\}\}/);
    assert.match(r.texte, /voie gratuite|sans rien payer/);
    assert.match(r.texte, /L'image est dans la composition/);
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});

test('generer : refus, plafond ou échec, titre seul sur fond uni et le dit', async () => {
  const reponses = [
    'La personne a vu le prix (0,03 $, 1 image à 0,03 $) et a préféré ne pas payer : rien n\'a été généré ni dépensé.',
    'Aucune clé n\'est enregistrée pour ce fournisseur et la personne a choisi de faire sans : rien n\'a été généré ni dépensé.',
    'Génération bloquée : le plafond mensuel est atteint. Rien n\'a été dépensé.',
    'La génération a échoué : modèle indisponible. Aucun fichier n\'a été ajouté.',
  ];
  for (const reponse of reponses) {
    const d = dossierTemp();
    try {
      const env = [{ name: 'FAUX_MCP_GENERER', value: reponse }];
      const r = await jouer(GENERER, d, env);
      assert.equal(r.reponse.result.stopReason, 'end_turn');
      const html = readFileSync(join(d, 'scenes/16x9/index.html'), 'utf8');
      assert.doesNotMatch(html, /<img|sources\/genere/);
      assert.match(html, /<div id="titre" class="clip"/);
      assert.match(html, /window\.__timelines\["principal"\] = tl;/);
      assert.doesNotMatch(html, /\{\{|\}\}/);
      assert.match(r.texte, /Pas d'image générée : je suis passé à la voie gratuite/);
      assert.doesNotMatch(r.texte, /L'image est dans la composition/);
    } finally {
      rmSync(d, { recursive: true, force: true });
    }
  }
});

// ---------- Scénarios `texte`, `campagne` et `template` ----------

const TEXTE = join(ici, 'scenarios', 'texte.json');
const CAMPAGNE = join(ici, 'scenarios', 'campagne.json');
const TEMPLATE = join(ici, 'scenarios', 'template.json');
const sansGabarit = (html) => assert.doesNotMatch(html, /\{\{|\}\}/);

test('texte : script, voix choisie, voix off générée, composition avec la voix', async () => {
  const d = dossierTemp();
  try {
    const journal = join(d, 'j.jsonl');
    const r = await jouer(TEXTE, d, [{ name: 'FAUX_MCP_JOURNAL', value: journal }]);
    assert.equal(r.reponse.result.stopReason, 'end_turn');
    const appels = lireJournal(journal);
    assert.deepEqual(appels.map((x) => x.outil), ['projet_lire', 'proposer_plan', 'voix_proposer', 'generer', 'apercu_afficher']);
    const etapes = appels[1].arguments.etapes;
    assert.equal(etapes.length, 3);
    for (const e of etapes) {
      assert.ok(e.voix_off.length > 0 && e.visuel.length > 0 && e.duree_s > 0);
    }
    assert.equal(appels[2].arguments.voix.length, 2);
    assert.deepEqual(appels[3].arguments, { usage: 'voix', texte: etapes[0].voix_off, raison: 'Voix off de la scène 1' });
    const html = readFileSync(join(d, 'scenes/16x9/index.html'), 'utf8');
    assert.match(html, /<audio id="voix" src="\.\.\/\.\.\/sources\/genere\/voix-1\.mp3"/);
    for (const e of etapes) assert.match(html, new RegExp(e.libelle));
    assert.match(html, /data-composition-id="principal"[^>]*data-width="1920" data-height="1080" data-duration="12"/);
    assert.match(html, /window\.__timelines\["principal"\] = tl;/);
    sansGabarit(html);
    assert.match(r.texte, /avec la voix off/);
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});

test('texte : voix refusée ou « faire sans », composition sans voix', async () => {
  const cas = [
    [{ name: 'FAUX_MCP_VOIX_PROPOSER', value: 'La personne ne retient aucune de ces voix et demande d\'autres propositions.' }],
    [{ name: 'FAUX_MCP_GENERER', value: 'Aucune clé n\'est enregistrée pour ce fournisseur et la personne a choisi de faire sans : rien n\'a été généré ni dépensé.' }],
  ];
  for (const env of cas) {
    const d = dossierTemp();
    try {
      const journal = join(d, 'j.jsonl');
      const r = await jouer(TEXTE, d, [...env, { name: 'FAUX_MCP_JOURNAL', value: journal }]);
      assert.equal(r.reponse.result.stopReason, 'end_turn');
      const html = readFileSync(join(d, 'scenes/16x9/index.html'), 'utf8');
      assert.doesNotMatch(html, /<audio/);
      assert.match(html, /id="scene-3"/);
      sansGabarit(html);
      assert.match(r.texte, /Pas de voix générée/);
      assert.equal(lireJournal(journal).at(-1).outil, 'apercu_afficher');
    } finally {
      rmSync(d, { recursive: true, force: true });
    }
  }
});

test('texte : script refusé, rien n\'est écrit', async () => {
  const d = dossierTemp();
  try {
    const journal = join(d, 'j.jsonl');
    const env = [{ name: 'FAUX_MCP_PLAN', value: 'La personne refuse ce plan.' }, { name: 'FAUX_MCP_JOURNAL', value: journal }];
    const r = await jouer(TEXTE, d, env);
    assert.equal(r.reponse.result.stopReason, 'end_turn');
    assert.deepEqual(lireJournal(journal).map((x) => x.outil), ['projet_lire', 'proposer_plan']);
    assert.equal(existsSync(join(d, 'scenes')), false);
    assert.match(r.texte, /je ne touche à rien/);
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});

test('campagne : quatre pièces composées, un seul rendu complet', async () => {
  const d = dossierTemp();
  try {
    const journal = join(d, 'j.jsonl');
    const r = await jouer(CAMPAGNE, d, [{ name: 'FAUX_MCP_JOURNAL', value: journal }]);
    assert.equal(r.reponse.result.stopReason, 'end_turn');
    const appels = lireJournal(journal);
    assert.deepEqual(appels.map((x) => x.outil), ['projet_lire', 'proposer_campagne', 'apercu_afficher', 'rendre']);
    const genres = appels[1].arguments.pieces.map((p) => p.genre);
    assert.deepEqual(genres, ['video', 'format', 'carrousel', 'image']);
    assert.equal(appels[1].arguments.pieces[2].diapositives, 3);
    assert.deepEqual(appels[3].arguments, { genre: 'complet', formats: ['16:9', '9:16'], image: true, carrousel: true, note: 'Campagne complète' });
    const lire = (c) => readFileSync(join(d, c, 'index.html'), 'utf8');
    const tailles = { 'scenes/16x9': [1920, 1080], 'scenes/9x16': [1080, 1920], 'scenes/carrousel': [1080, 1080], 'scenes/image': [1080, 1080] };
    for (const [c, [w, h]] of Object.entries(tailles)) {
      const html = lire(c);
      assert.match(html, new RegExp(`data-composition-id="principal"[^>]*data-width="${w}" data-height="${h}"`));
      assert.match(html, /window\.__timelines\["principal"\] = tl;/);
      sansGabarit(html);
    }
    const carrousel = lire('scenes/carrousel');
    assert.equal(carrousel.match(/class="clip" data-start="\d" data-duration="1"/g).length, 3);
    assert.match(carrousel, /data-duration="3">/);
    assert.match(r.texte, /rendues d'un coup/);
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});

test('campagne : refusée, rien n\'est écrit ni rendu', async () => {
  const d = dossierTemp();
  try {
    const journal = join(d, 'j.jsonl');
    const env = [{ name: 'FAUX_MCP_CAMPAGNE', value: 'La personne refuse cette campagne : propose autre chose.' }, { name: 'FAUX_MCP_JOURNAL', value: journal }];
    const r = await jouer(CAMPAGNE, d, env);
    assert.equal(r.reponse.result.stopReason, 'end_turn');
    assert.deepEqual(lireJournal(journal).map((x) => x.outil), ['projet_lire', 'proposer_campagne']);
    assert.equal(existsSync(join(d, 'scenes')), false);
    assert.match(r.texte, /je ne compose rien/);
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});

test('template : lit, réécrit le titre, signale ce qui ne rentre pas, propose le template', async () => {
  const d = dossierTemp();
  try {
    const journal = join(d, 'j.jsonl');
    const r = await jouer(TEMPLATE, d, [{ name: 'FAUX_MCP_JOURNAL', value: journal }]);
    assert.equal(r.reponse.result.stopReason, 'end_turn');
    const appels = lireJournal(journal);
    assert.deepEqual(appels.map((x) => x.outil), ['projet_lire', 'template_lire', 'apercu_afficher', 'template_proposer']);
    const html = readFileSync(join(d, 'scenes/16x9/index.html'), 'utf8');
    assert.match(html, /<div id="titre" class="clip"[^>]*>Nouvel épisode : l'atelier du printemps<\/div>/);
    sansGabarit(html);
    assert.match(r.texte, /Ce qui ne rentre pas/);
    assert.match(r.texte, /je ne l'ai pas forcé/);
    // Le signalement vient avant la proposition de template.
    assert.equal(appels[3].arguments.emplacements[0].id, 'titre');
    assert.equal(appels[3].arguments.emplacements[0].ou, 'scenes/16x9/index.html, #titre');
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});

test('template : proposition refusée, le tour se termine proprement', async () => {
  const d = dossierTemp();
  try {
    const env = [{ name: 'FAUX_MCP_TEMPLATE_PROPOSER', value: 'La personne refuse d\'enregistrer ce template.' }];
    const r = await jouer(TEMPLATE, d, env);
    assert.equal(r.reponse.result.stopReason, 'end_turn');
    assert.ok(existsSync(join(d, 'scenes/16x9/index.html')));
    assert.match(r.texte, /tu décides/);
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});
