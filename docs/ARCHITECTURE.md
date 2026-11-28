# Champ Libre : architecture

*Proposition du 27/11/2026. Les points marqués **À vérifier** passent par un essai avant d'être figés.*

## 1. Vue d'ensemble

Une application de bureau Tauri 2 : un cœur en Rust et une interface web (React, TypeScript, Vite) dans la
vue web du système. Tout tourne sur l'ordinateur. Le cœur pilote quatre choses autour de lui.

```
                    ┌──────────────────────────────────────────────┐
                    │  Interface (vue web)                         │
                    │  discussion · image · cadrage · arborescence │
                    └───────────────▲──────────────┬───────────────┘
                     événements     │              │ commandes
                    ┌───────────────┴──────────────▼───────────────┐
                    │  Cœur Rust (champ-core)                      │
                    │  projets · surveillance des dossiers · index │
                    │  politique d'autonomie · budget · clés       │
                    └──┬─────────────┬──────────────┬───────────┬──┘
           ACP (stdio) │   MCP local │   processus  │   HTTPS   │
       ┌───────────────▼──┐  ┌───────▼───────┐ ┌────▼──────┐ ┌──▼─────────────┐
       │ Agent            │  │ Outils Champ  │ │ Rendu     │ │ Fournisseurs   │
       │ Claude Code,     │──▶ plan, aperçu, │ │ HyperFrames│ │ fal, Google,   │
       │ Codex, Gemini CLI│  │ coût, rendu…  │ │ FFmpeg    │ │ Sand.ai…       │
       └──────────────────┘  └───────────────┘ └───────────┘ └────────────────┘
```

Le principe : **l'agent travaille dans le dossier du projet comme au terminal**, et Champ Libre lui donne en
plus des outils pour parler à l'interface (proposer un plan, demander un choix, afficher un coût, lancer un
rendu). Les clés des fournisseurs ne sont jamais données à l'agent : c'est le cœur qui appelle les
fournisseurs.

## 2. Les briques

### 2.1 Interface

- React, TypeScript et Vite, dans la DA validée (Syne, IBM Plex, graphite et tungstène).
- Écrans : Projets, Projet (discussion et image, plein champ), Marques, Templates, Réglages, onboarding.
- Les cartes de l'agent (permission, plan à cocher, choix ; coût et clé manquante viendront avec L6) sont des
  types Rust partagés avec l'interface par ts-rs, et rendues par elle. On n'utilise pas la bibliothèque A2UI,
  mais on garde son principe : un catalogue fermé de cartes, et toute demande invalide est renvoyée à l'agent
  avec un message d'erreur qu'il peut corriger.
- Communication avec le cœur par les commandes et événements Tauri.

### 2.2 Cœur Rust

Un espace de travail Cargo, une bibliothèque par sujet :

| Crate | Rôle |
|---|---|
| `champ-core` | État de l'app, projets, `projet.json`, versions, politique d'autonomie (`autonomie`), détection des agents (`agents`), budget |
| `champ-fs` | Surveillance du dossier de travail (`notify`), synchronisation de l'arborescence, conflits |
| `champ-index` | Index SQLite (FTS5) des projets, marques et transcriptions pour la recherche. Simple cache : reconstruit depuis le disque |
| `champ-agent` | Client ACP v1 (livré en L2) : lance l'agent, sessions, flux de messages, demandes de permission |
| `champ-mcp` | Serveur MCP local (livré en L2) qui expose les outils Champ à l'agent |
| `champ-providers` | Fournisseurs décrits par fichiers, devis, appels, suivi des tâches longues |
| `champ-secrets` | Clés dans le coffre du système via `keyring` : Trousseau macOS, Gestionnaire d'identification Windows, Secret Service sous Linux |
| `champ-render` | Pilotage de HyperFrames et FFmpeg : aperçu, rendu, proxys, export multi-formats |
| `champ-transcribe` | Transcription locale avec whisper.cpp (`whisper-rs`). Modèle `small-q5_1` par défaut (182 Mo, environ 28 min pour 1 h sans carte graphique), `medium-q5_0` en option, téléchargés au premier usage |

### 2.3 Agent, par ACP

[Agent Client Protocol](https://agentclientprotocol.com) est le protocole ouvert de Zed entre un éditeur et
un agent de code. Le cœur est un **client ACP**, avec la bibliothèque Rust officielle `agent-client-protocol`.

| Agent | Comment on le lance |
|---|---|
| Claude Code | adaptateur officiel `@agentclientprotocol/claude-agent-acp` |
| Codex | adaptateur officiel `@agentclientprotocol/codex-acp` |
| Gemini CLI | mode ACP intégré à Gemini CLI (`--experimental-acp`) |

Les adaptateurs (`claude-agent-acp` 0.113.0, `codex-acp` 2.12.1 ; versions figées dans
`crates/champ-core/src/agents.rs`) sont installés au premier usage dans le dossier de données de l'app, avec
`npm install --omit=optional`. Node est donc requis jusqu'au pack d'exécution (E3) ; Gemini CLI n'en a pas
besoin.

- Une session par projet, avec le dossier du projet comme dossier de travail.
- Les demandes de permission de l'agent (`session/request_permission`) passent par la **politique
  d'autonomie** (`champ-core::autonomie`, relue à chaque demande). Tout chemin hors du projet est demandé,
  quel que soit le niveau, et une action de genre « autre » aussi. Dans le projet :

  | Niveau (`projet.json`) | Passe seul | Demandé |
  |---|---|---|
  | `demande_tout` | lire, chercher, réfléchir | modifier, déplacer, supprimer, exécuter, récupérer |
  | `propose_et_attends` | + modifier ou créer un fichier | déplacer, supprimer, exécuter, récupérer |
  | `fais_et_montre` | tout, sauf « autre » | « autre » |

  Ce qui passe seul est tout de même montré dans la discussion (« accordé seul »).
- Le serveur MCP de Champ est déclaré à l'ouverture de la session.
- Protocole **v1**, figé (essai E2). Juste après `session/new`, Champ force le mode `default` : sinon la
  session hérite du mode de la personne (`auto`, par exemple) et ne demande plus rien.
- Claude Code : l'adaptateur lance le Claude Code installé par la personne (`CLAUDE_CODE_EXECUTABLE`). On
  n'embarque pas le sien (381 Mo par système, licence Anthropic). Claude Code garde la configuration de la
  personne : pas de `CLAUDE_CONFIG_DIR` propre à Champ (décision du lot L2).
- Pour essayer l'app sans agent réel, le faux agent ACP (`crates/champ-agent/tests/faux-agent/`) sert aussi en
  développement (`CHAMP_FAUX_AGENT`, build debug seulement) ; la CI ne fait tourner que lui.
- **À vérifier :** l'usage de l'abonnement Claude par un
  produit distribué. Anthropic interdit, sauf accord, qu'un produit tiers propose la connexion claude.ai.
  Lancer le Claude Code déjà installé par la personne doit être validé dans les conditions d'Anthropic avant
  la vente. Sinon, on passe par la clé API.

### 2.4 Outils Champ (MCP local)

Le serveur MCP est déclaré en **stdio** : l'agent lance `champ mcp`, qui relaie chaque appel au cœur par une
socket sur `127.0.0.1`, protégée par un jeton propre à la session. Le stdio est accepté par tous les agents
ACP (essai E2). Livrés au lot L2 : `projet_lire`, `proposer_plan` et `demander_choix` ; les autres arrivent
avec leurs lots (`marque_lire` en L5, `generer` en L6, `apercu_afficher`, `transcrire` et `rendre` en L3 et L4).
Outils prévus :

| Outil | Effet |
|---|---|
| `projet_lire` | Formats, marque, autonomie, fichiers, versions |
| `marque_lire` | Charte, règles actives, voix |
| `proposer_plan` | Affiche une carte de plan à cocher et rend la réponse de la personne |
| `demander_choix` | Affiche des options (template ou mise en page libre, par exemple) et attend |
| `apercu_afficher` | Recharge l'aperçu, place la tête de lecture, affiche le cadre d'un format |
| `generer` | Image, vidéo ou voix chez un fournisseur. Devis, confirmation selon l'autonomie, appel, fichier rangé dans `sources/genere/` |
| `transcrire` | Transcription locale d'une source |
| `rendre` | Essai court ou rendu complet, puis nouvelle version dans `rendus/` |
| `regle_proposer` | « Je retiens ça pour la marque ? » |

L'agent garde ses outils habituels (lire, écrire, lancer des commandes) dans le dossier du projet.

### 2.5 Consignes de l'agent

Champ Libre écrit à la racine du dossier de travail un fichier de consignes (`AGENTS.md`, avec un
`CLAUDE.md` qui y renvoie) et y place les skills HyperFrames :

- proposer, ne jamais imposer un template ou un bloc ;
- passer par l'outil `generer` pour toute dépense ;
- respecter la charte et vérifier les règles avant un rendu ;
- faire un essai court avant le rendu complet.

On reprend les règles HyperFrames de l'ancien dépôt (`workspace/`) et les leçons des vidéos déjà réalisées.

### 2.6 Aperçu et rendu

- Une composition HyperFrames est du HTML. **L'aperçu affiche directement la composition** dans un cadre de
  la vue web, avec le lecteur HyperFrames. La page, la composition et les scripts passent par un protocole
  propre (`champ://`). **Les médias passent par un petit serveur HTTP local** (`127.0.0.1:<port>/<jeton>`,
  requêtes Range) : sous Linux, WebKitGTK refuse de lire une vidéo servie par un protocole propre (essai E1). On parcourt la vidéo sans la
  rendre.
- Les vidéos sources passent par des **proxys** légers (FFmpeg) pour l'aperçu. Le rendu final repart des
  originaux.
- Le rendu MP4 lance la ligne de commande HyperFrames avec Node, FFmpeg et Chrome sans interface.
  **L'installeur reste léger** (app, `hyperframes`, adaptateur ACP : environ 40 Mo). Node, FFmpeg et Chrome
  arrivent au premier lancement dans un « pack d'exécution » versionné et vérifié (SHA-256), hors de
  l'updater Tauri, qui retélécharge l'installeur entier (essai E3). Chrome est téléchargé chez Google, pas
  redistribué ; FFmpeg est en GPL v3 (libx264).
- L'export multi-formats rend chaque format demandé (16:9, 9:16, 1:1) dans `rendus/vN/`, avec le .srt et le
  résumé écrit en option.
- Linux : le paquet déclare `gstreamer1.0-libav` (H.264 et AAC). À confirmer en CI : macOS et Windows.

### 2.7 Fournisseurs

Un fournisseur est décrit par un fichier `providers/<nom>.toml` : usages (vidéo, image, voix,
transcription), modèles, adresse, type de clé, règle de prix, forme de la réponse (directe ou tâche à
interroger). Ajouter un fournisseur courant revient à ajouter un fichier.

- Premiers fichiers : fal, Google (Gemini TTS, Gemini Flash Image, Veo), Sand.ai (MAGI-2), Higgsfield,
  OpenRouter, Replicate.
- Chaque usage a sa voie gratuite : composition locale, Whisper local, offre gratuite Gemini TTS.
- Devis avant appel, plafond par projet et par mois, total dépensé suivi dans le cœur.
- Les fournisseurs plus atypiques passent par leur serveur MCP, ajouté en mode expert.
- Plus tard : un fournisseur « Champ Libre » (nos crédits, avec commission).

## 3. Sur le disque

```
Champ Libre/                      dossier de travail, choisi à l'onboarding
├── AGENTS.md, CLAUDE.md          consignes de l'agent, écrites par l'app
├── marques/<marque>/             charte.md, logo, polices/, regles.md, voix
├── templates/<template>/         structure, exemples, notes
└── projets/                      rangés librement, sur autant de niveaux qu'on veut
    └── <client>/<projet>/
        ├── projet.json           marque, formats, autonomie, fournisseurs préférés
        ├── sources/              fichiers déposés, et genere/ pour les générations
        ├── proxys/               copies légères pour l'aperçu (régénérables)
        ├── transcriptions/
        ├── plan.md               plan proposé et validé
        ├── scenes/               composition HyperFrames, modifiable à la main
        ├── rendus/v1, v2…        exports par version et par format
        └── .champ/               discussion.jsonl (le journal de la discussion), journal des coûts, état local
```

`.champ/discussion.jsonl` : une ligne JSON par entrée (messages, cartes et réponses, accordé seul, fin de
tour). Elle sert à réafficher la discussion à l'ouverture du projet. Il n'y a pas de reprise de session ACP en
L2 : à la réouverture, la session de l'agent repart neuve, et seule l'interface retrouve l'historique.

Un dossier est un projet s'il contient `projet.json`. Le disque fait foi : l'index SQLite n'est qu'un cache.
Un renommage ou un déplacement dans le Finder ou l'Explorateur est vu par `champ-fs` et reporté dans l'app.

## 4. Sécurité et vie privée

- Les clés restent dans le coffre du système. Elles ne sont jamais écrites dans un fichier ni données à
  l'agent.
- Le serveur MCP n'écoute que sur la machine, avec un jeton.
- L'agent est limité au dossier du projet par la politique de permissions.
- La transcription est locale par défaut. Rien ne part chez un fournisseur sans action de la personne.

## 5. Construction et livraison

- Dépôt unique : un espace de travail Cargo (`crates/`) et pnpm pour l'interface (`apps/desktop/ui`).
- Tests : `cargo test`, vitest pour l'interface, e2e via `tauri-driver`. **Jamais de vrai agent dans les
  tests** : un faux agent ACP rejoue des scénarios, comme `fake-claude` dans l'ancien dépôt. Les gates
  lourdes passent par `gate.sh`.
- CI GitHub Actions sur macOS, Windows et Linux avec `tauri-action` : `.dmg`, `.msi`/`.exe`,
  `.AppImage`/`.deb`/`.rpm`. Mises à jour avec le module de mise à jour de Tauri, depuis les releases
  GitHub.
- Signature : un compte Apple Developer (99 $ par an) pour notariser sur Mac, et un certificat de signature
  pour Windows. À prévoir avant la première diffusion publique.

## 6. Ce qu'on reprend de HyperFrames Studio

- Les règles HyperFrames pour les agents (`workspace/`) et les leçons des vidéos déjà réalisées (`LECONS.md`).
- La logique d'import de charte et des règles apprises (commits `5caf96c` à `ec864ab`).
- Le format de cartes A2UI (`refonte/spike-a2ui/`).
- L'embarquement de HyperFrames dans l'app de bureau.
- La méthode du faux agent pour les tests.
- Le kit voix Gemini TTS (`tts_gemini.py`), à porter en Rust ou à garder en outil.

Le reste (NestJS, PGlite, file de jobs, étapes imposées) n'est pas repris.

## 7. Essais avant de coder

| # | Essai | Question |
|---|---|---|
| E1 | Aperçu | ✅ Oui, avec les médias en HTTP local : sous Linux, `champ://` est refusé pour la vidéo. Voir [`essais/E1-apercu.md`](essais/E1-apercu.md) |
| E2 | Agent | ✅ Oui, avec MCP en stdio et le mode `default` forcé. Voir [`essais/E2-agent.md`](essais/E2-agent.md) |
| E3 | Embarquement | ✅ Installeur d'environ 40 Mo ; Node, FFmpeg et Chrome téléchargés au premier lancement. Voir [`essais/E3-embarquement.md`](essais/E3-embarquement.md) |
| E4 | Transcription | ✅ `small-q5_1` par défaut, `medium-q5_0` en option. Voir [`essais/E4-transcription.md`](essais/E4-transcription.md) |

## 8. Lots

| Lot | Contenu |
|---|---|
| L0 | Essais E1 à E4 |
| L1 | Squelette : app Tauri, DA, dossier de travail, arborescence synchronisée, `projet.json`, recherche |
| L2 | Agent : client ACP, discussion en flux, permissions, autonomie, outils MCP de base, cartes |
| L3 | Aperçu et rendu : aperçu en direct, formats et cadre, plein champ, essai, versions, export |
| L4 | Partir d'une vidéo : import, proxys, transcription, sous-titres, résumé, clips |
| L5 | Marques : import de charte, fiche, règles apprises, contrôle avant rendu |
| L6 | Fournisseurs : fichiers de description, coffre, devis, budget, clé demandée au bon moment |
| L7 | Créer depuis un texte, campagne (carrousel et image), templates |
| L8 | Onboarding, projet d'exemple, paquets des trois systèmes, signature, mises à jour |

Plus tard : montage complet dans la timeline, relecture client en ligne, crédits Champ Libre.
