#!/usr/bin/env node
// Mini serveur MCP stdio pour les tests du faux agent. Outil : proposer_plan.
// Variable FAUX_MCP_REPONSE : texte renvoyé ; FAUX_MCP_ERREUR=1 : renvoie isError.
import { createInterface } from 'node:readline';

const envoyer = (m) => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...m }) + '\n');
createInterface({ input: process.stdin }).on('line', (l) => {
  const m = JSON.parse(l);
  if (m.method === 'initialize') {
    envoyer({ id: m.id, result: { protocolVersion: '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'mcp-de-test', version: '0' } } });
  } else if (m.method === 'tools/list') {
    envoyer({ id: m.id, result: { tools: [{ name: 'proposer_plan', description: 'Propose un plan', inputSchema: { type: 'object' } }] } });
  } else if (m.method === 'tools/call') {
    const etapes = m.params.arguments?.etapes ?? [];
    const texte = process.env.FAUX_MCP_ERREUR ? 'plan refusé par le serveur' : (process.env.FAUX_MCP_REPONSE ?? `plan reçu (${etapes.length} étapes)`);
    envoyer({ id: m.id, result: { content: [{ type: 'text', text: texte }], isError: Boolean(process.env.FAUX_MCP_ERREUR) } });
  } else if (m.id !== undefined) {
    envoyer({ id: m.id, error: { code: -32601, message: 'inconnu' } });
  }
});
