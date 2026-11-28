#!/usr/bin/env node
// Faux agent ACP v1 (JSON-RPC ligne par ligne sur stdio). Ne contacte aucun modèle.
// Au premier message, il :
//   1. écrit du texte en flux ;
//   2. demande la permission d'écrire dans le projet, puis hors du projet, puis de lancer une commande ;
//   3. lance le serveur MCP « champ » déclaré à l'ouverture de session et appelle `proposer_plan` ;
//   4. termine le tour avec la réponse de la personne.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { join } from 'node:path';

const envoyer = (m) => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...m }) + '\n');
let prochainId = 1000;
const attentes = new Map();
const demander = (method, params) =>
  new Promise((ok) => {
    const id = prochainId++;
    attentes.set(id, ok);
    envoyer({ id, method, params });
  });
const sessions = new Map();
const dire = (sessionId, text) =>
  envoyer({ method: 'session/update', params: { sessionId, update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text } } } });

async function permission(sessionId, toolCallId, kind, title, path) {
  envoyer({ method: 'session/update', params: { sessionId, update: { sessionUpdate: 'tool_call', toolCallId, title, kind, status: 'pending', locations: path ? [{ path }] : [] } } });
  const r = await demander('session/request_permission', {
    sessionId,
    toolCall: { toolCallId, title, kind, locations: path ? [{ path }] : [] },
    options: [
      { optionId: 'oui', name: 'Autoriser', kind: 'allow_once' },
      { optionId: 'toujours', name: 'Toujours', kind: 'allow_always' },
      { optionId: 'non', name: 'Refuser', kind: 'reject_once' },
    ],
  });
  const ok = r.outcome?.outcome === 'selected' && r.outcome.optionId !== 'non';
  envoyer({ method: 'session/update', params: { sessionId, update: { sessionUpdate: 'tool_call_update', toolCallId, status: ok ? 'completed' : 'failed' } } });
  return ok;
}

function appelerMcp(serveur, name, args) {
  return new Promise((ok, ko) => {
    const p = spawn(serveur.command, serveur.args ?? [], {
      env: { ...process.env, ...Object.fromEntries((serveur.env ?? []).map((e) => [e.name, e.value])) },
      stdio: ['pipe', 'pipe', 'inherit'],
    });
    const rl = createInterface({ input: p.stdout });
    const ecrire = (m) => p.stdin.write(JSON.stringify({ jsonrpc: '2.0', ...m }) + '\n');
    rl.on('line', (l) => {
      const m = JSON.parse(l);
      if (m.id === 1) {
        ecrire({ method: 'notifications/initialized' });
        ecrire({ id: 2, method: 'tools/list' });
      } else if (m.id === 2) {
        if (!m.result.tools.some((t) => t.name === name)) return ko(new Error(`outil ${name} absent`));
        ecrire({ id: 3, method: 'tools/call', params: { name, arguments: args } });
      } else if (m.id === 3) {
        p.kill();
        ok(m.result.content.map((c) => c.text).join(''));
      }
    });
    ecrire({ id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'faux-agent', version: '0' } } });
  });
}

async function tour(id, { sessionId }) {
  const s = sessions.get(sessionId);
  dire(sessionId, 'Je regarde le projet.');
  const ecrit = await permission(sessionId, 't1', 'edit', 'Écrire index.html', join(s.cwd, 'index.html'));
  const dehors = await permission(sessionId, 't2', 'edit', 'Écrire ~/.bashrc', join(s.cwd, '..', '..', '.bashrc'));
  const cmd = await permission(sessionId, 't3', 'execute', 'npx hyperframes render', null);
  dire(sessionId, `Écriture projet : ${ecrit ? 'oui' : 'non'} · hors projet : ${dehors ? 'oui' : 'non'} · commande : ${cmd ? 'oui' : 'non'}.`);
  const champ = s.mcpServers.find((m) => m.name === 'champ');
  const reponse = champ
    ? await appelerMcp(champ, 'proposer_plan', { titre: 'Résumé de la formation', etapes: ['Transcrire', 'Choisir 5 moments', 'Monter 90 s', 'Sous-titrer'] })
    : 'pas de serveur champ';
  dire(sessionId, `Réponse à mon plan : ${reponse}`);
  envoyer({ id, result: { stopReason: 'end_turn' } });
}

createInterface({ input: process.stdin }).on('line', (l) => {
  const m = JSON.parse(l);
  if (m.method === undefined && attentes.has(m.id)) {
    attentes.get(m.id)(m.result ?? {});
    attentes.delete(m.id);
    return;
  }
  switch (m.method) {
    case 'initialize':
      return envoyer({ id: m.id, result: { protocolVersion: 1, agentCapabilities: { mcpCapabilities: { http: false, sse: false } }, agentInfo: { name: 'faux-agent', version: '0.0.0' }, authMethods: [] } });
    case 'session/new': {
      const sessionId = `faux-${sessions.size + 1}`;
      sessions.set(sessionId, { cwd: m.params.cwd, mcpServers: m.params.mcpServers ?? [] });
      return envoyer({ id: m.id, result: { sessionId } });
    }
    case 'session/prompt':
      return void tour(m.id, m.params).catch((e) => envoyer({ id: m.id, error: { code: -32000, message: String(e) } }));
    default:
      if (m.id !== undefined) envoyer({ id: m.id, error: { code: -32601, message: `inconnu ${m.method}` } });
  }
});
