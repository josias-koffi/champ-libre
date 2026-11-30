#!/usr/bin/env node
// Serveur MCP stdio pour les tests du scénario `video` : projet_lire, transcrire, transcription_lire,
// proposer_plan, apercu_afficher, les outils de marque (marque_lire, marque_proposer, regle_proposer, rendre) et de génération (fournisseurs_lire, generer ; FAUX_MCP_FOURNISSEURS_LIRE, FAUX_MCP_GENERER), de voix off (voix_proposer), de campagne et de templates. FAUX_MCP_PROJET : réponse de projet_lire ; FAUX_MCP_PLAN : réponse de
// proposer_plan ; FAUX_MCP_JOURNAL : fichier où chaque appel est ajouté en JSON lignes.
import { appendFileSync } from 'node:fs';
import { createInterface } from 'node:readline';

const NOMS = ['projet_lire', 'transcrire', 'transcription_lire', 'proposer_plan', 'apercu_afficher', 'marque_lire', 'marque_proposer', 'regle_proposer', 'rendre', 'fournisseurs_lire', 'generer', 'voix_proposer', 'proposer_campagne', 'template_lire', 'template_proposer'];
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
  fournisseurs_lire: () => process.env.FAUX_MCP_FOURNISSEURS_LIRE ?? 'Image : Faux (clé présente), ≈ 0,03 $/image.',
  // Voix off, campagne et templates : FAUX_MCP_VOIX_PROPOSER, FAUX_MCP_CAMPAGNE, FAUX_MCP_TEMPLATE_LIRE, FAUX_MCP_TEMPLATE_PROPOSER.
  voix_proposer: () => process.env.FAUX_MCP_VOIX_PROPOSER ?? "La personne a choisi la voix « Algieba » (Gemini). Rien n'a été généré.",
  proposer_campagne: () => process.env.FAUX_MCP_CAMPAGNE ?? "La personne garde : 1 (Vidéo d'annonce), 2 (Version verticale), 3 (Carrousel du programme), 4 (Visuel d'annonce) ; elle n'a rien retiré.",
  template_lire: () => process.env.FAUX_MCP_TEMPLATE_LIRE ?? 'Template « Épisode de l\'atelier ». Emplacements : titre (scenes/16x9/index.html, #titre).',
  template_proposer: () => process.env.FAUX_MCP_TEMPLATE_PROPOSER ?? 'La personne enregistre le template.',
  generer: (a) => process.env.FAUX_MCP_GENERER ?? (a?.usage === 'voix' ? 'Génération terminée avec Voix (0,02 $ dépensés). Le fichier est dans le projet : sources/genere/voix-1.mp3. Utilise ce chemin dans la composition.' : 'Génération terminée avec Image (0,03 $ dépensés). Le fichier est dans le projet : sources/genere/bureau.png. Utilise ce chemin dans la composition.'),
};
createInterface({ input: process.stdin }).on('line', (l) => {
  const m = JSON.parse(l);
  if (m.method === 'initialize') {
    envoyer({ id: m.id, result: { protocolVersion: '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'mcp-video-de-test', version: '0' } } });
  } else if (m.method === 'tools/list') {
    envoyer({ id: m.id, result: { tools: NOMS.map((name) => ({ name, description: name, inputSchema: { type: 'object' } })) } });
  } else if (m.method === 'tools/call') {
    if (process.env.FAUX_MCP_JOURNAL) appendFileSync(process.env.FAUX_MCP_JOURNAL, JSON.stringify({ outil: m.params.name, arguments: m.params.arguments }) + '\n');
    envoyer({ id: m.id, result: { content: [{ type: 'text', text: reponse[m.params.name](m.params.arguments) }], isError: false } });
  } else if (m.id !== undefined) {
    envoyer({ id: m.id, error: { code: -32601, message: 'inconnu' } });
  }
});
