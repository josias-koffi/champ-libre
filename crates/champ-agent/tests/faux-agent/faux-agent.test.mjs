// Tests du faux agent : on le lance comme le ferait le client ACP.
import test from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ici = dirname(fileURLToPath(import.meta.url));
const agent = join(ici, 'faux-agent.mjs');
const scenario = (n) => join(ici, 'scenarios', `${n}.json`);
const mcpDeTest = join(ici, 'mcp-de-test.mjs');

class Client {
  constructor(nom, env = {}, repondre = () => ({ outcome: 'selected', optionId: 'allow_once' })) {
    this.proc = spawn(process.execPath, [agent, '--scenario', scenario(nom)], { env: { ...process.env, ...env }, stdio: ['pipe', 'pipe', 'pipe'] });
    this.messages = [];
    this.stderr = '';
    this.proc.stderr.on('data', (d) => (this.stderr += d));
    this.attentes = new Map();
    this.id = 1;
    this.permissions = [];
    this.repondre = repondre;
    createInterface({ input: this.proc.stdout }).on('line', (l) => {
      const m = JSON.parse(l);
      if (m.method === 'session/request_permission') {
        this.permissions.push(m.params);
        const out = this.repondre(m.params);
        if (out) this.ecrire({ id: m.id, result: { outcome: out } });
        return;
      }
      if (m.method) return void this.messages.push(m);
      this.attentes.get(m.id)?.(m);
    });
  }
  ecrire(m) {
    this.proc.stdin.write(JSON.stringify({ jsonrpc: '2.0', ...m }) + '\n');
  }
  brut(l) {
    this.proc.stdin.write(l + '\n');
  }
  requete(method, params) {
    const id = this.id++;
    const p = new Promise((ok) => this.attentes.set(id, ok));
    this.ecrire({ id, method, params });
    return p;
  }
  notifier(method, params) {
    this.ecrire({ method, params });
  }
  async ouvrir(cwd, mcpServers = []) {
    await this.requete('initialize', { protocolVersion: 1, clientCapabilities: {} });
    const r = await this.requete('session/new', { cwd, mcpServers });
    this.sessionId = r.result.sessionId;
    return r.result;
  }
  prompt(texte = 'salut') {
    return this.requete('session/prompt', { sessionId: this.sessionId, prompt: [{ type: 'text', text: texte }] });
  }
  updates(genre) {
    return this.messages.filter((m) => m.method === 'session/update' && m.params.update.sessionUpdate === genre).map((m) => m.params.update);
  }
  texte(genre = 'agent_message_chunk') {
    return this.updates(genre).map((u) => u.content.text).join('');
  }
  async fermer() {
    this.proc.stdin.end();
    await new Promise((ok) => (this.proc.exitCode !== null ? ok() : this.proc.on('exit', ok)));
  }
}

const cwd = resolve(tmpdir(), 'projet-faux');
const attendre = async (cond, ms = 5000) => {
  const t = Date.now();
  while (!cond()) {
    if (Date.now() - t > ms) throw new Error('délai dépassé');
    await new Promise((ok) => setTimeout(ok, 10));
  }
};

test('initialize et session/new annoncent les modes', async () => {
  const c = new Client('bonjour');
  const init = await c.requete('initialize', { protocolVersion: 1 });
  assert.equal(init.result.protocolVersion, 1);
  assert.equal(init.result.agentInfo.name, 'faux-agent');
  assert.deepEqual(init.result.authMethods, []);
  assert.equal(init.result.agentCapabilities.loadSession, false);
  assert.deepEqual(init.result.agentCapabilities.mcpCapabilities, { http: false, sse: false });
  const r = (await c.requete('session/new', { cwd, mcpServers: [] })).result;
  assert.ok(r.sessionId);
  assert.equal(r.modes.currentModeId, 'default');
  assert.deepEqual(r.modes.availableModes.map((m) => m.id), ['default', 'acceptEdits', 'plan', 'bypassPermissions']);
  await c.fermer();
});

test('bonjour : pensée puis texte en plusieurs morceaux', async () => {
  const c = new Client('bonjour');
  await c.ouvrir(cwd);
  const r = await c.prompt();
  assert.equal(r.result.stopReason, 'end_turn');
  assert.equal(c.texte(), 'Bonjour, je suis le faux agent de Champ Libre.');
  assert.ok(c.updates('agent_message_chunk').length > 3);
  assert.equal(c.texte('agent_thought_chunk'), 'Je réfléchis un instant.');
  await c.fermer();
});

test('permissions : trois demandes, chemins absolus, récapitulatif', async () => {
  const c = new Client('permissions', {}, (p) => (p.toolCall.toolCallId === 't2' ? { outcome: 'selected', optionId: 'reject_once' } : { outcome: 'selected', optionId: 'allow_once' }));
  await c.ouvrir(cwd);
  const r = await c.prompt();
  assert.equal(r.result.stopReason, 'end_turn');
  assert.equal(c.permissions.length, 3);
  const p1 = c.permissions[0];
  assert.deepEqual(p1.options.map((o) => o.kind), ['allow_once', 'allow_always', 'reject_once', 'reject_always']);
  assert.equal(p1.toolCall.kind, 'edit');
  assert.equal(p1.toolCall.locations[0].path, resolve(cwd, 'index.html'));
  assert.equal(c.permissions[1].toolCall.locations[0].path, resolve(cwd, '../../.bashrc'));
  assert.deepEqual(c.permissions[2].toolCall.locations, []);
  assert.equal(c.permissions[2].toolCall.kind, 'execute');
  const statuts = c.updates('tool_call_update').map((u) => `${u.toolCallId}:${u.status}`);
  assert.deepEqual(statuts, ['t1:completed', 't2:failed', 't3:completed']);
  assert.ok(c.texte().endsWith('Écriture projet : accepte · hors projet : refuse · commande : accepte.'));
  await c.fermer();
});

test('permission annulée par le client : issue « annule »', async () => {
  const c = new Client('permissions', {}, () => ({ outcome: 'cancelled' }));
  await c.ouvrir(cwd);
  await c.prompt();
  assert.ok(c.texte().includes('projet : annule'));
  await c.fermer();
});

test('outil sans permission : tool_call puis completed, mode initial du scénario', async () => {
  const c = new Client('outil');
  const nouvelle = await c.ouvrir(cwd);
  assert.equal(nouvelle.modes.currentModeId, 'acceptEdits');
  await c.prompt();
  assert.equal(c.permissions.length, 0);
  const appel = c.updates('tool_call')[0];
  assert.equal(appel.toolCallId, 't1');
  assert.equal(appel.kind, 'edit');
  assert.equal(appel.locations[0].path, resolve(cwd, 'index.html'));
  assert.equal(c.updates('tool_call_update')[0].status, 'completed');
  await c.fermer();
});

test('erreur : le prompt répond par une erreur JSON-RPC', async () => {
  const c = new Client('erreur');
  await c.ouvrir(cwd);
  const r = await c.prompt();
  assert.equal(r.error.code, -32000);
  assert.match(r.error.message, /exprès/);
  await c.fermer();
});

test('deux tours : un tableau par prompt, dernier rejoué, stopReason refusal', async () => {
  const c = new Client('deux-tours');
  await c.ouvrir(cwd);
  assert.equal((await c.prompt()).result.stopReason, 'end_turn');
  assert.equal(c.texte(), 'Premier tour.');
  assert.equal((await c.prompt()).result.stopReason, 'refusal');
  assert.equal((await c.prompt()).result.stopReason, 'refusal');
  assert.equal(c.texte(), 'Premier tour.Second tour.Second tour.');
  await c.fermer();
});

test('long : session/cancel pendant la pause répond cancelled vite', async () => {
  const c = new Client('long');
  await c.ouvrir(cwd);
  const t0 = Date.now();
  const p = c.prompt();
  await attendre(() => c.texte().includes('long travail.'));
  c.notifier('session/cancel', { sessionId: c.sessionId });
  const r = await p;
  assert.equal(r.result.stopReason, 'cancelled');
  assert.ok(Date.now() - t0 < 5000);
  await c.fermer();
});

test('annulation pendant l’attente d’une permission', async () => {
  const c = new Client('permissions', {}, () => null); // ne répond jamais
  await c.ouvrir(cwd);
  const p = c.prompt();
  await attendre(() => c.permissions.length === 1);
  c.notifier('session/cancel', { sessionId: c.sessionId });
  assert.equal((await p).result.stopReason, 'cancelled');
  assert.equal(c.permissions.length, 1);
  await c.fermer();
});

test('set_mode, journal et ligne invalide', async () => {
  const dossier = mkdtempSync(join(tmpdir(), 'faux-journal-'));
  const fichier = join(dossier, 'journal.jsonl');
  try {
    const c = new Client('bonjour', { FAUX_AGENT_JOURNAL: fichier });
    await c.ouvrir(cwd);
    c.brut('ceci n’est pas du JSON');
    const m = await c.requete('session/set_mode', { sessionId: c.sessionId, modeId: 'default' });
    assert.deepEqual(m.result, {});
    const inconnue = await c.requete('session/truc', {});
    assert.equal(inconnue.error.code, -32601);
    assert.equal((await c.prompt()).result.stopReason, 'end_turn'); // vivant après la ligne invalide
    await c.fermer();
    assert.match(c.stderr, /invalide/);
    const lignes = readFileSync(fichier, 'utf8').trim().split('\n').map((l) => JSON.parse(l));
    const mode = lignes.find((l) => l.method === 'session/set_mode');
    assert.equal(mode.params.modeId, 'default');
    assert.ok(lignes.some((l) => l.invalide));
    assert.ok(lignes.some((l) => l.method === 'session/new'));
  } finally {
    rmSync(dossier, { recursive: true, force: true });
  }
});

const serveurChamp = (env = []) => [{ name: 'champ', command: process.execPath, args: [mcpDeTest], env }];

test('plan : appel MCP, update plan, réponse citée', async () => {
  const c = new Client('plan');
  await c.ouvrir(cwd, serveurChamp([{ name: 'FAUX_MCP_REPONSE', value: 'Plan accepté par la personne' }]));
  const r = await c.prompt();
  assert.equal(r.result.stopReason, 'end_turn');
  const appel = c.updates('tool_call')[0];
  assert.equal(appel.kind, 'other');
  const fin = c.updates('tool_call_update')[0];
  assert.equal(fin.status, 'completed');
  assert.equal(fin.content[0].content.text, 'Plan accepté par la personne');
  const plan = c.updates('plan')[0];
  assert.deepEqual(plan.entries.map((e) => e.content), ['Transcrire', 'Monter']);
  assert.ok(c.texte().endsWith('Réponse à mon plan : Plan accepté par la personne'));
  await c.fermer();
});

test('plan : deux prompts réutilisent le serveur MCP de la session', async () => {
  const c = new Client('plan');
  await c.ouvrir(cwd, serveurChamp());
  await c.prompt();
  await c.prompt();
  assert.equal(c.updates('tool_call').length, 2);
  assert.match(c.texte(), /plan reçu \(4 étapes\)/);
  await c.fermer();
});

test('plan : serveur absent, l’étape continue avec le message d’erreur', async () => {
  const c = new Client('plan');
  await c.ouvrir(cwd, []);
  const r = await c.prompt();
  assert.equal(r.result.stopReason, 'end_turn');
  assert.equal(c.updates('tool_call_update')[0].status, 'failed');
  assert.match(c.texte(), /Réponse à mon plan : .*absent/);
  await c.fermer();
});

test('plan : isError du serveur MCP', async () => {
  const c = new Client('plan');
  await c.ouvrir(cwd, serveurChamp([{ name: 'FAUX_MCP_ERREUR', value: '1' }]));
  await c.prompt();
  assert.equal(c.updates('tool_call_update')[0].status, 'failed');
  assert.ok(c.texte().endsWith('Réponse à mon plan : plan refusé par le serveur'));
  await c.fermer();
});
