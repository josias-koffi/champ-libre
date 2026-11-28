# Essai E2 : piloter Claude Code par ACP depuis Rust

*27/11/2026 · issue #2 · code : [`spikes/e2-agent/`](../../spikes/e2-agent/)*

## Verdict

**Ça marche.** Le client Rust `agent-client-protocol` 5.6.1 pilote Claude Code par l'adaptateur
`@agentclientprotocol/claude-agent-acp` 0.113.0, avec le Claude Code déjà installé (2.1.332, Linux) :

- la session s'ouvre dans le dossier du projet ;
- le texte arrive en flux ;
- les appels d'outils sont visibles (lecture, écriture, terminal, outils MCP) ;
- l'outil Champ `proposer_plan` est appelé par l'agent, la carte s'affiche, la réponse de la personne revient
  à l'agent ;
- les permissions passent par la politique d'autonomie de Champ : écrire dans le projet passe seul, écrire
  dans `/tmp` est demandé puis refusé, et le fichier n'est pas créé.

Un tour complet prend 8 à 20 s avec Haiku. Le client fait environ 300 lignes de Rust, tests compris.

## Ce qu'on a appris

| Sujet | Constat | Décision |
|---|---|---|
| Version du protocole | L'adaptateur répond en v1. La v2 est en préversion dans la crate (`unstable_protocol_v2`). | **On fige la v1.** On regardera la v2 quand elle sera stable. |
| Serveur MCP Champ | L'adaptateur accepte stdio, HTTP et SSE. Le transport MCP par ACP est instable. | **Stdio** : l'agent lance `champ mcp`, qui relaie au cœur par une socket locale protégée par un jeton. Le stdio est accepté par tous les agents ACP. |
| Mode de la session | La session hérite des réglages Claude Code de la personne. Ici, `defaultMode: "auto"` : aucune permission n'était demandée. | **Champ force le mode `default`** juste après `session/new` (`session/set_mode`). Les écritures et commandes passent alors par `request_permission`. |
| Autorisations de la personne | Même en mode `default`, les commandes que Claude Code juge sûres (`ls`) et la liste `allow` de la personne passent sans demande. | Acceptable : ce sont les choix de la personne. Si on veut un contrôle total, lancer Claude Code avec un `CLAUDE_CONFIG_DIR` propre à Champ, au prix d'une connexion séparée. À trancher au lot L2. |
| Binaire Claude Code | L'adaptateur embarque son propre Claude Code : **381 Mo par système**. Sa licence est « All rights reserved », soumise aux conditions d'Anthropic. | **Ne pas l'embarquer.** `CLAUDE_CODE_EXECUTABLE` pointe vers le Claude Code installé par la personne. On installe l'adaptateur sans dépendances optionnelles (environ 80 Mo). |
| Connexion | `authMethods` vide : la session réutilise la connexion du Claude Code installé. Sinon, l'adaptateur propose `claude-login` dans un terminal. | Onboarding : détecter `claude`, sinon proposer de l'installer, puis la connexion. Sans changement. |
| Modèle | `ANTHROPIC_MODEL` est lu par l'adaptateur. | On garde le choix de modèle dans les réglages, avec par défaut celui de la personne. |
| Tests | Faux agent ACP en Node (`test/faux-agent.mjs`) : texte, trois permissions, appel MCP réel. Aucun modèle contacté. | **Méthode retenue** pour les tests du lot L2. Jamais de vrai Claude en test. |

## Toujours à vérifier

- **Les conditions d'Anthropic** pour un produit vendu qui lance le Claude Code de la personne avec son
  abonnement. L'essai ne tranche pas ce point juridique. Plan B : clé API.
- Codex et Gemini CLI par ACP : même client, branchés au lot L2 mais **à vérifier à la main avec un vrai agent**. La CI ne fait tourner que le faux agent.
- Windows et macOS : le client est portable (crate `process` avec `windows-sys`), à confirmer en CI au lot L1.

## Reproduire

```bash
cd spikes/e2-agent
cargo build && cargo test           # 6 tests de la politique
npm install --omit=optional          # adaptateur, sans son Claude Code embarqué
# faux agent, aucun quota :
./target/debug/e2-agent --projet /tmp/p --reponse non --agent "node test/faux-agent.mjs" "Résume"
# vrai Claude Code (dépense un peu de quota) :
CLAUDE_CODE_EXECUTABLE=$(command -v claude) ANTHROPIC_MODEL=claude-haiku-5-5 \
  ./target/debug/e2-agent --projet /tmp/p \
  --agent "node node_modules/@agentclientprotocol/claude-agent-acp/dist/index.js" "Crée note.txt"
```
