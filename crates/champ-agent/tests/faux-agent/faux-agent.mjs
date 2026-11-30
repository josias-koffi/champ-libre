#!/usr/bin/env node
// Faux agent ACP v1 piloté par scénario (JSON-RPC ligne par ligne sur stdio).
// Ne contacte aucun modèle, aucun réseau. Voir README.md pour le format des scénarios.
import { spawn } from 'node:child_process';
import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { dirname, relative, resolve } from 'node:path';

const MODES = [
  { id: 'default', name: 'Default' },
  { id: 'acceptEdits', name: 'Accept Edits' },
  { id: 'plan', name: 'Plan' },
  { id: 'bypassPermissions', name: 'Bypass Permissions' },
];

const iArg = process.argv.indexOf('--scenario');
if (iArg < 0 || !process.argv[iArg + 1]) {
  process.stderr.write('usage : node faux-agent.mjs --scenario <fichier.json>\n');
  process.exit(2);
}
const scenario = JSON.parse(readFileSync(process.argv[iArg + 1], 'utf8'));
const journal = process.env.FAUX_AGENT_JOURNAL;

const journaliser = (x) => {
  if (!journal) return;
  try {
    appendFileSync(journal, JSON.stringify(x) + '\n');
  } catch (e) {
    process.stderr.write(`journal illisible : ${e}\n`);
  }
};

const envoyer = (m) => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...m }) + '\n');
const update = (sessionId, u) => envoyer({ method: 'session/update', params: { sessionId, update: u } });

// Requêtes agent -> client en attente de réponse.
let prochainId = 1000;
const attentes = new Map();
const demander = (method, params) =>
  new Promise((ok) => {
    const id = prochainId++;
    attentes.set(id, ok);
    envoyer({ id, method, params });
  });

const sessions = new Map();
const pause = (ms) => new Promise((ok) => setTimeout(ok, ms));
const CANCEL = Symbol('cancel');
// Attend `p` sauf si la session est annulée avant : renvoie alors CANCEL.
const sauf_annulation = (s, p) => Promise.race([p, s.annulation.then(() => CANCEL)]);

// ---------- Client MCP minimal (stdio) ----------

class ClientMcp {
  constructor(serveur) {
    this.attentes = new Map();
    this.id = 1;
    this.proc = spawn(serveur.command, serveur.args ?? [], {
      env: { ...process.env, ...Object.fromEntries((serveur.env ?? []).map((e) => [e.name, e.value])) },
      stdio: ['pipe', 'pipe', 'inherit'],
      shell: false,
      windowsHide: true,
    });
    this.mort = new Promise((ok) => {
      this.proc.on('error', (e) => ok(e));
      this.proc.on('exit', () => ok(new Error('serveur MCP arrêté')));
    });
    this.proc.stdin.on('error', () => {});
    createInterface({ input: this.proc.stdout }).on('line', (l) => {
      let m;
      try {
        m = JSON.parse(l);
      } catch {
        return;
      }
      const a = this.attentes.get(m.id);
      if (a) {
        this.attentes.delete(m.id);
        a(m);
      }
    });
  }
  ecrire(m) {
    this.proc.stdin.write(JSON.stringify({ jsonrpc: '2.0', ...m }) + '\n');
  }
  async requete(method, params) {
    const id = this.id++;
    const rep = new Promise((ok) => this.attentes.set(id, ok));
    this.ecrire({ id, method, params });
    const m = await Promise.race([rep, this.mort.then((e) => Promise.reject(e))]);
    if (m.error) throw new Error(m.error.message ?? 'erreur MCP');
    return m.result;
  }
  async init() {
    await this.requete('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'faux-agent', version: '0' } });
    this.ecrire({ method: 'notifications/initialized' });
  }
  fermer() {
    try {
      this.proc.stdin.end();
      this.proc.kill();
    } catch {
      /* déjà arrêté */
    }
  }
}

async function clientMcp(s, nom) {
  if (s.mcp.has(nom)) return s.mcp.get(nom);
  const decl = s.mcpServers.find((m) => m.name === nom);
  if (!decl || !decl.command) throw new Error(`serveur MCP « ${nom} » absent`);
  const p = (async () => {
    const c = new ClientMcp(decl);
    try {
      await c.init();
    } catch (e) {
      c.fermer();
      throw e;
    }
    return c;
  })();
  s.mcp.set(nom, p);
  return p;
}

async function appelerMcp(s, serveur, outil, args) {
  try {
    const c = await clientMcp(s, serveur);
    const liste = await c.requete('tools/list', {});
    if (!(liste.tools ?? []).some((t) => t.name === outil)) throw new Error(`outil ${outil} absent`);
    const r = await c.requete('tools/call', { name: outil, arguments: args ?? {} });
    const texte = (r.content ?? []).map((x) => x.text ?? '').join('');
    return { ok: !r.isError, texte };
  } catch (e) {
    return { ok: false, texte: String(e?.message ?? e) };
  }
}

// ---------- Étapes ----------

// Gabarits : `{{t2}}` (issue d'une permission), `{{mcp}}` (dernière réponse MCP), puis les variables posées par
// `extraire`, `calculer` et `moments_gardes` (`{{source}}`, `{{duree}}`…). Une variable inconnue reste telle quelle.
const valeurVar = (s, k) => (k === 'mcp' ? s.dernierMcp : (s.vars.get(k) ?? s.issues[k]));
const interpoler = (s, t) => t.replace(/\{\{(\w+)\}\}/g, (_, k) => valeurVar(s, k) ?? `{{${k}}}`);

// Dans les arguments d'un appel MCP : une chaîne qui est exactement `{{x}}` garde le type de x (un nombre reste un nombre).
function interpolerArgs(s, v) {
  if (typeof v === 'string') {
    const seul = v.match(/^\{\{(\w+)\}\}$/);
    if (seul && s.vars.has(seul[1])) return s.vars.get(seul[1]);
    return interpoler(s, v);
  }
  if (Array.isArray(v)) return v.map((x) => interpolerArgs(s, x));
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, interpolerArgs(s, x)]));
  return v;
}

// Petit calculateur pour `calculer` : nombres, variables, + - * /, parenthèses, min(a,b) et max(a,b).
function calculer(s, expr) {
  const jetons = expr.match(/\d+(?:\.\d+)?|\w+|[-+*/(),]/g) ?? [];
  let i = 0;
  const suivant = () => jetons[i++];
  const facteur = () => {
    const j = suivant();
    if (j === '(') {
      const v = somme();
      suivant();
      return v;
    }
    if (j === '-') return -facteur();
    if (/^\d/.test(j ?? '')) return Number(j);
    if (jetons[i] === '(') {
      suivant();
      const a = somme();
      suivant(); // la virgule
      const b = somme();
      suivant();
      if (j === 'min') return Math.min(a, b);
      if (j === 'max') return Math.max(a, b);
      throw new Error(`fonction inconnue « ${j} » dans « ${expr} »`);
    }
    const v = Number(s.vars.get(j));
    if (!Number.isFinite(v)) throw new Error(`variable « ${j} » inconnue dans « ${expr} »`);
    return v;
  };
  const produit = () => {
    let v = facteur();
    while (jetons[i] === '*' || jetons[i] === '/') v = suivant() === '*' ? v * facteur() : v / facteur();
    return v;
  };
  const somme = () => {
    let v = produit();
    while (jetons[i] === '+' || jetons[i] === '-') v = suivant() === '+' ? v + produit() : v - produit();
    return v;
  };
  const r = somme();
  return Math.round(r * 100) / 100;
}

// `{{#moments}}…{{/moments}}` : répété pour chaque moment gardé, avec {{n}}, {{debut}}, {{duree}} et {{start}} (cumulé).
function gabarit(s, t) {
  const avecBlocs = t.replace(/\{\{#moments\}\}([\s\S]*?)\{\{\/moments\}\}/g, (_, modele) =>
    s.moments.map((m) => modele.replace(/\{\{(\w+)\}\}/g, (x, k) => (k in m ? String(m[k]) : x))).join(''),
  );
  return interpoler(s, avecBlocs);
}

const emplacements = (s, chemin) => (chemin ? [{ path: resolve(s.cwd, chemin) }] : []);

async function flux(s, genre, texte) {
  const morceaux = texte.match(/\S+\s*/g) ?? [texte];
  for (const m of morceaux) {
    if (s.annule) return;
    update(s.id, { sessionUpdate: genre, content: { type: 'text', text: m } });
    if ((await sauf_annulation(s, pause(5))) === CANCEL) return;
  }
}

async function outil(s, o) {
  update(s.id, { sessionUpdate: 'tool_call', toolCallId: o.id, title: o.titre, kind: o.genre ?? 'other', status: 'in_progress', locations: emplacements(s, o.chemin) });
  update(s.id, { sessionUpdate: 'tool_call_update', toolCallId: o.id, status: 'completed' });
}

async function permission(s, o) {
  const locations = emplacements(s, o.chemin);
  const kind = o.genre ?? 'other';
  update(s.id, { sessionUpdate: 'tool_call', toolCallId: o.id, title: o.titre, kind, status: 'pending', locations });
  const reponse = demander('session/request_permission', {
    sessionId: s.id,
    toolCall: { toolCallId: o.id, title: o.titre, kind, status: 'pending', locations },
    options: [
      { optionId: 'allow_once', name: 'Autoriser', kind: 'allow_once' },
      { optionId: 'allow_always', name: 'Toujours autoriser', kind: 'allow_always' },
      { optionId: 'reject_once', name: 'Refuser', kind: 'reject_once' },
      { optionId: 'reject_always', name: 'Toujours refuser', kind: 'reject_always' },
    ],
  });
  const r = await sauf_annulation(s, reponse);
  let issue = 'annule';
  if (r !== CANCEL && r.outcome?.outcome === 'selected') {
    issue = String(r.outcome.optionId).startsWith('allow') ? 'accepte' : 'refuse';
  }
  s.issues[o.id] = issue;
  update(s.id, { sessionUpdate: 'tool_call_update', toolCallId: o.id, status: issue === 'accepte' ? 'completed' : 'failed' });
}

async function mcp(s, o) {
  const id = `mcp-${++s.compteurMcp}`;
  update(s.id, { sessionUpdate: 'tool_call', toolCallId: id, title: `${o.serveur} : ${o.outil}`, kind: 'other', status: 'in_progress', rawInput: interpolerArgs(s, o.arguments ?? {}) });
  const r = await sauf_annulation(s, appelerMcp(s, o.serveur, o.outil, interpolerArgs(s, o.arguments ?? {})));
  if (r === CANCEL) {
    update(s.id, { sessionUpdate: 'tool_call_update', toolCallId: id, status: 'failed' });
    return;
  }
  s.dernierMcp = r.texte;
  update(s.id, { sessionUpdate: 'tool_call_update', toolCallId: id, status: r.ok ? 'completed' : 'failed', content: [{ type: 'content', content: { type: 'text', text: r.texte } }] });
}

// Écrit un fichier du projet (chemin relatif au cwd de la session, jamais en dehors).
async function ecrire(s, o) {
  const cible = resolve(s.cwd, o.chemin);
  const id = `ecrire-${++s.compteurMcp}`;
  const sort = relative(s.cwd, cible).startsWith('..');
  update(s.id, { sessionUpdate: 'tool_call', toolCallId: id, title: `Écrire ${o.chemin}`, kind: 'edit', status: 'in_progress', locations: sort ? [] : [{ path: cible }] });
  let ok = !sort;
  if (ok) {
    try {
      const contenu = Array.isArray(o.contenu) ? o.contenu.join('\n') : o.contenu;
      mkdirSync(dirname(cible), { recursive: true });
      writeFileSync(cible, gabarit(s, contenu) + '\n');
    } catch {
      ok = false;
    }
  }
  update(s.id, { sessionUpdate: 'tool_call_update', toolCallId: id, status: ok ? 'completed' : 'failed' });
}

// Lit dans la dernière réponse MCP : les groupes nommés de `regex` deviennent des variables ; les groupes `mm` et
// `ss` donnent `duree` en secondes ; `defauts` complète ce que la regex n'a pas trouvé.
function extraire(s, o) {
  const m = new RegExp(o.regex, 'i').exec(s.dernierMcp);
  for (const [k, v] of Object.entries(m?.groups ?? {})) if (v !== undefined) s.vars.set(k, v);
  if (m?.groups?.mm !== undefined && m.groups.ss !== undefined) s.vars.set('duree', Number(m.groups.mm) * 60 + Number(m.groups.ss));
  for (const [k, v] of Object.entries(o.defauts ?? {})) if (!s.vars.has(k)) s.vars.set(k, v);
}

// Retient les moments `<prefixe>1…<prefixe>N` (variables `<prefixe>N_debut`, `<prefixe>N_duree`) dont le numéro est
// dans la dernière réponse MCP (groupe 1 de `regex`, numéros séparés par des virgules, à partir de 1).
// Pose `total` (durée cumulée, seulement s'il reste un moment) et `premier_debut` / `premier_duree`.
function moments_gardes(s, o) {
  const m = new RegExp(o.regex, 'i').exec(s.dernierMcp);
  const gardes = new Set((m?.[1] ?? '').split(',').map((x) => Number(x.trim())));
  s.moments = [];
  let cumul = 0;
  for (let n = 1; n <= o.nombre; n++) {
    if (!gardes.has(n)) continue;
    const debut = s.vars.get(`${o.prefixe}${n}_debut`);
    const duree = s.vars.get(`${o.prefixe}${n}_duree`);
    s.moments.push({ n: s.moments.length + 1, debut, duree, start: cumul });
    cumul = Math.round((cumul + duree) * 100) / 100;
  }
  s.vars.delete('total');
  if (s.moments.length) {
    s.vars.set('total', cumul);
    s.vars.set('premier_debut', s.moments[0].debut);
    s.vars.set('premier_duree', s.moments[0].duree);
  }
}

const condition = (s, c) => {
  if (c.present !== undefined) return s.vars.has(c.present);
  if (c.mcp_contient !== undefined) return s.dernierMcp.includes(c.mcp_contient);
  return false;
};

// Exécute des étapes ; renvoie `{ fin }` ou `{ erreur }` si l'une d'elles termine le tour.
async function executer(s, etapes) {
  for (const e of etapes) {
    if (s.annule) break;
    if (e.erreur !== undefined) return { erreur: e.erreur };
    if (e.fin !== undefined) return { fin: e.fin };
    if (e.si) {
      const r = await executer(s, (condition(s, e.si) ? e.alors : e.sinon) ?? []);
      if (r) return r;
      continue;
    }
    await etape(s, e);
  }
  return null;
}

async function etape(s, e) {
  if (e.dire !== undefined) return flux(s, 'agent_message_chunk', gabarit(s, e.dire));
  if (e.penser !== undefined) return flux(s, 'agent_thought_chunk', gabarit(s, e.penser));
  if (e.outil) return outil(s, e.outil);
  if (e.permission) return permission(s, e.permission);
  if (e.mcp) return mcp(s, e.mcp);
  if (e.ecrire) return ecrire(s, e.ecrire);
  if (e.extraire) return extraire(s, e.extraire);
  if (e.calculer) {
    for (const [k, expr] of Object.entries(e.calculer)) s.vars.set(k, calculer(s, String(expr)));
    return;
  }
  if (e.moments_gardes) return moments_gardes(s, e.moments_gardes);
  if (e.plan) {
    return update(s.id, { sessionUpdate: 'plan', entries: e.plan.map((c) => ({ content: c, priority: 'medium', status: 'pending' })) });
  }
  if (e.pause_ms !== undefined) return void (await sauf_annulation(s, pause(e.pause_ms)));
}

async function tour(id, { sessionId }) {
  const s = sessions.get(sessionId);
  if (!s) return envoyer({ id, error: { code: -32602, message: `session inconnue ${sessionId}` } });
  s.annule = false;
  s.annulation = new Promise((ok) => (s.annuler = ok));
  const tours = scenario.tours ?? [];
  const etapes = tours.length ? tours[Math.min(s.nbPrompts, tours.length - 1)] : [];
  s.nbPrompts++;
  const r = await executer(s, etapes);
  if (r?.erreur !== undefined) return envoyer({ id, error: { code: -32000, message: r.erreur } });
  envoyer({ id, result: { stopReason: s.annule ? 'cancelled' : (r?.fin ?? 'end_turn') } });
}

// ---------- Boucle principale ----------

function traiter(m) {
  if (m.method === undefined && attentes.has(m.id)) {
    attentes.get(m.id)(m.result ?? {});
    attentes.delete(m.id);
    return;
  }
  switch (m.method) {
    case 'initialize':
      return envoyer({
        id: m.id,
        result: {
          protocolVersion: 1,
          agentCapabilities: { loadSession: false, mcpCapabilities: { http: false, sse: false } },
          agentInfo: { name: 'faux-agent', version: '0.0.0' },
          authMethods: [],
        },
      });
    case 'session/new': {
      const id = `faux-${sessions.size + 1}`;
      const s = { id, cwd: m.params?.cwd ?? process.cwd(), mcpServers: m.params?.mcpServers ?? [], mode: scenario.mode_initial ?? 'default', nbPrompts: 0, issues: {}, vars: new Map(), moments: [], dernierMcp: '', compteurMcp: 0, mcp: new Map(), annule: false, annulation: new Promise(() => {}), annuler: () => {} };
      sessions.set(id, s);
      return envoyer({ id: m.id, result: { sessionId: id, modes: { currentModeId: s.mode, availableModes: MODES } } });
    }
    case 'session/set_mode': {
      const s = sessions.get(m.params?.sessionId);
      if (!s) return envoyer({ id: m.id, error: { code: -32602, message: 'session inconnue' } });
      s.mode = m.params.modeId;
      return envoyer({ id: m.id, result: {} });
    }
    case 'session/prompt':
      return void tour(m.id, m.params ?? {}).catch((e) => envoyer({ id: m.id, error: { code: -32000, message: String(e) } }));
    case 'session/cancel': {
      const s = sessions.get(m.params?.sessionId);
      if (s) {
        s.annule = true;
        s.annuler();
      }
      return;
    }
    default:
      if (m.id !== undefined) envoyer({ id: m.id, error: { code: -32601, message: `méthode inconnue : ${m.method}` } });
  }
}

async function fermerTout() {
  for (const s of sessions.values()) {
    for (const p of s.mcp.values()) (await p.catch(() => null))?.fermer();
  }
}

const rl = createInterface({ input: process.stdin });
rl.on('line', (l) => {
  if (!l.trim()) return;
  let m;
  try {
    m = JSON.parse(l);
  } catch {
    process.stderr.write(`ligne JSON invalide ignorée : ${l}\n`);
    journaliser({ invalide: l });
    return;
  }
  journaliser(m);
  try {
    traiter(m);
  } catch (e) {
    process.stderr.write(`erreur interne : ${e}\n`);
    if (m.id !== undefined && m.method) envoyer({ id: m.id, error: { code: -32603, message: String(e) } });
  }
});
rl.on('close', async () => {
  await fermerTout();
  process.exit(0);
});
process.on('SIGTERM', async () => {
  await fermerTout();
  process.exit(0);
});
