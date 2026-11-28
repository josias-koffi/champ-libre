# Faux agent ACP v1

Agent ACP piloté par scénario, sans modèle ni réseau. Il sert à tester le client ACP Rust et l'app.
Node ≥ 20, zéro dépendance. Usage : `node faux-agent.mjs --scenario scenarios/bonjour.json`.

`FAUX_AGENT_JOURNAL=<fichier>` : chaque message reçu y est ajouté en JSON lignes (`{"invalide": "..."}` pour une ligne illisible).

## Scénario

```json
{ "mode_initial": "default",
  "tours": [ [ etape, etape ], [ etape ] ] }
```

Un tableau d'étapes par `session/prompt` reçu (compté par session) ; au-delà, le dernier tour est rejoué.
Modes annoncés : `default`, `acceptEdits`, `plan`, `bypassPermissions`.

| Étape | Effet |
|---|---|
| `{"dire": "..."}` / `{"penser": "..."}` | `agent_message_chunk` / `agent_thought_chunk`, découpés par mots |
| `{"outil": {"id","genre","titre","chemin"}}` | `tool_call` puis `tool_call_update` completed, sans permission |
| `{"permission": {...}}` | `tool_call` pending, `session/request_permission` (options `allow_once`, `allow_always`, `reject_once`, `reject_always`), puis update completed ou failed |
| `{"mcp": {"serveur","outil","arguments"}}` | appelle le serveur MCP stdio déclaré à `session/new` (lancé une fois par session) ; `tool_call` kind `other` |
| `{"plan": ["a","b"]}` | `session/update` `plan` (entrées priorité `medium`, statut `pending`) |
| `{"pause_ms": 200}` | pause interrompue par l'annulation |
| `{"erreur": "msg"}` | le prompt répond par une erreur JSON-RPC (-32000) |
| `{"fin": "end_turn"}` | `stopReason` (`end_turn` par défaut ; `refusal` possible) |

`chemin` : relatif au cwd de la session, absolu accepté, `..` accepté. Il devient `locations[].path` absolu.

Variables dans les `dire` / `penser` : `{{t2}}` vaut `accepte`, `refuse` ou `annule` (issue de la permission d'id `t2`) ;
`{{mcp}}` vaut le texte de la dernière réponse MCP, ou le message d'erreur si le serveur est absent ou renvoie `isError`.

`session/cancel` pendant un tour (même en pause ou en attente de permission) arrête le tour : `stopReason: "cancelled"`.

Méthodes : `initialize`, `session/new` (avec `modes`), `session/set_mode`, `session/prompt`, `session/cancel`.
Les autres répondent -32601. Une ligne JSON invalide est ignorée (journalisée sur stderr).

Tests : `node --test crates/champ-agent/tests/faux-agent/`.
