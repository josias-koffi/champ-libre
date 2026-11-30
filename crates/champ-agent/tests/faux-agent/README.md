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

## Gabarits et étapes du scénario `video`

Pour écrire dans le projet à partir de ce que renvoie un outil MCP (nom et durée d'une source, étapes gardées).
Toutes ces étapes lisent `{{mcp}}`, la dernière réponse MCP.

| Étape | Effet |
|---|---|
| `{"extraire": {"regex","defauts"}}` | applique `regex` (insensible à la casse) à `{{mcp}}` ; chaque groupe nommé devient une variable `{{nom}}`. Les groupes `mm` et `ss` donnent `{{duree}}` en secondes. `defauts` : valeurs si la regex n'a rien trouvé |
| `{"calculer": {"m2_debut": "duree / 2 - 5"}}` | variables numériques, dans l'ordre ; `+ - * /`, parenthèses, `min(a,b)`, `max(a,b)`, arrondi à 2 décimales |
| `{"si": {...}, "alors": [...], "sinon": [...]}` | conditions : `{"present": "source"}` (variable posée) ou `{"mcp_contient": "texte"}` ; `fin` dans une branche termine le tour |
| `{"moments_gardes": {"prefixe","nombre","regex"}}` | garde les moments `<prefixe>N` (variables `<prefixe>N_debut` et `<prefixe>N_duree`) dont le numéro est dans le groupe 1 de `regex` (ex. `Étapes gardées : ([\d, ]+)`). Pose `{{total}}` (durée cumulée, absent si rien n'est gardé), `{{premier_debut}}`, `{{premier_duree}}` |
| `{"ecrire": {"chemin","contenu"}}` | écrit un fichier du projet (`contenu` : texte ou tableau de lignes ; refusé hors du projet) ; `tool_call` kind `edit` |

Gabarits : `{{nom}}` partout dans `dire`, `penser` et `contenu` ; une variable inconnue reste telle quelle. Dans les
`arguments` d'un appel MCP, une chaîne qui est exactement `{{nom}}` garde le type de la variable (un nombre reste
un nombre). Dans `contenu`, `{{#moments}}…{{/moments}}` est répété pour chaque moment gardé, avec `{{n}}`,
`{{debut}}`, `{{duree}}` et `{{start}}` (début cumulé dans la composition).

Le scénario `video` s'en sert pour repérer la première vidéo de `sources/`, proposer un résumé de 30 s et écrire
`scenes/16x9/index.html` et `scenes/clips/moment-1/index.html`. `mcp-video-de-test.mjs` est le serveur MCP factice
des tests (`video.test.mjs`).

## Scénario `marque`

Deux parcours, choisis d'après la réponse de `projet_lire` (la session de marque y ajoute la clé `session`) :

- **Session de marque** : `projet_lire`, puis `marque_proposer` avec la fiche « Atelier Lumen » (graphite `#141110` en fond,
  papier `#efe7dd` en texte, tungstène `#e9a23b` en accent ; IBM Plex Sans ; un ton ; les règles « Logo toujours en haut à
  gauche » page 3 et « Jamais de rouge » page 6), puis un message qui reprend la réponse (`{{mcp}}`).
- **Session de projet** : `marque_lire`. Sans marque (« n'a pas de marque » dans la réponse), le message « Choisis une marque
  dans l'en-tête du projet pour commencer. » termine le tour. Sinon : `extraire` le chemin du logo (`../../marque/logo.<ext>`,
  vide s'il n'y en a pas), `ecrire` `scenes/16x9/index.html` (charge `../../marque/polices.css`, un titre en `#ff0000`, volontairement
  hors charte), `apercu_afficher`, `rendre` en essai (le résumé des écarts revient dans la réponse), `regle_proposer`
  « Jamais de rouge » avec une raison, puis un message final.

`mcp-video-de-test.mjs` sait aussi répondre à `marque_lire`, `marque_proposer`, `regle_proposer` et `rendre`
(`FAUX_MCP_MARQUE_LIRE`, `FAUX_MCP_MARQUE_PROPOSER`, `FAUX_MCP_REGLE_PROPOSER`, `FAUX_MCP_RENDRE`). Tests : `video.test.mjs`.

## Scénario `generer`

Le parcours d'une image générée, avec le faux agent seulement (aucune dépense tant que la carte de coût n'est pas
acceptée avec une vraie clé) : `projet_lire`, `fournisseurs_lire` (`usage` image), un message qui propose une image et
la voie gratuite, puis `generer` (`usage` image, « Bureau au lever du soleil, lumière chaude », `format` 16:9, `raison`
« Plan d'ouverture »). `extraire` cherche `sources/genere/<nom>.<png|jpg|webp>` dans la réponse ; ensuite :

- **réussite** (chemin trouvé) : `scenes/16x9/index.html` montre l'image (`../../sources/genere/…`) avec un titre,
  `apercu_afficher`, un message ;
- **sinon** (refus de la carte, « faire sans », plafond, échec) : la même composition sans image (titre seul sur fond
  uni), `apercu_afficher`, et un message qui dit « Pas d'image générée » et que l'agent passe à la voie gratuite.

La composition garde la structure de `video.json` (`window.__timelines`, `#root` avec `data-composition-id`). Le
scénario ne distingue pas les causes d'échec : toutes mènent au titre seul.

`mcp-video-de-test.mjs` répond aussi à `fournisseurs_lire` et `generer` (`FAUX_MCP_FOURNISSEURS_LIRE`,
`FAUX_MCP_GENERER`, par défaut une réussite avec `sources/genere/bureau.png`). Tests Node : `video.test.mjs` (réussite,
et refus, « faire sans », plafond, échec). Test de bout en bout côté app :
`apps/desktop/src-tauri/tests/outils_generer.rs` (`scenario_generer_*`) joue ce fichier avec le vrai serveur MCP, un
faux serveur de fournisseurs et un faux SDK, carte acceptée puis refusée.

Tests : `node --test crates/champ-agent/tests/faux-agent/`.
