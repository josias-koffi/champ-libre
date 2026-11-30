#!/usr/bin/env node
// Serveur MCP stdio pour les tests du scénario `video` : projet_lire, transcrire, transcription_lire,
// proposer_plan, apercu_afficher, et les outils de marque (marque_lire, marque_proposer, regle_proposer, rendre). FAUX_MCP_PROJET : réponse de projet_lire ; FAUX_MCP_PLAN : réponse de
// proposer_plan ; FAUX_MCP_JOURNAL : fichier où chaque appel est ajouté en JSON lignes.
import { appendFileSync } from 'node:fs';
import { createInterface } from 'node:readline';

const NOMS = ['projet_lire', 'transcrire', 'transcription_lire', 'proposer_plan', 'apercu_afficher', 'marque_lire', 'marque_proposer', 'regle_proposer', 'rendre'];
const envoyer = (m) => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...m }) + '\n');
const reponse = {
  projet_lire: () => process.env.FAUX_MCP_PROJET ?? '{}',
  transcrire: () => 'transcription faite',
  transcription_lire: () => '[00:00] Bonjour.',
  proposer_plan: () => process.env.FAUX_MCP_PLAN ?? 'La personne valide le plan. Étapes gardées : 1, 2, 3',
  apercu_afficher: () => 'aperçu affiché',
  // Outils de marque : FAUX_MCP_MARQUE_LIRE, FAUX_MCP_MARQUE_PROPOSER, FAUX_MCP_REGLE_PROPOSER, FAUX_MCP_RENDRE.
  marque_lire: () => process.env.FAUX_MCP_MARQUE_LIRE ?? 'Marque : Atelier Lumen',
  marque_proposer: () => process.env.FAUX_MCP_MARQUE_PROPOSER ?? 'La personne valide la fiche.',
  regle_proposer: () => process.env.FAUX_MCP_REGLE_PROPOSER ?? 'La personne retient la règle.',
  rendre: () => process.env.FAUX_MCP_RENDRE ?? 'Essai prêt.',
};
createInterface({ input: process.stdin }).on('line', (l) => {
  const m = JSON.parse(l);
  if (m.method === 'initialize') {
    envoyer({ id: m.id, result: { protocolVersion: '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'mcp-video-de-test', version: '0' } } });
  } else if (m.method === 'tools/list') {
    envoyer({ id: m.id, result: { tools: NOMS.map((name) => ({ name, description: name, inputSchema: { type: 'object' } })) } });
  } else if (m.method === 'tools/call') {
    if (process.env.FAUX_MCP_JOURNAL) appendFileSync(process.env.FAUX_MCP_JOURNAL, JSON.stringify({ outil: m.params.name, arguments: m.params.arguments }) + '\n');
    envoyer({ id: m.id, result: { content: [{ type: 'text', text: reponse[m.params.name]() }], isError: false } });
  } else if (m.id !== undefined) {
    envoyer({ id: m.id, error: { code: -32601, message: 'inconnu' } });
  }
});
