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
- **Onboarding (L8)** : en 4 écrans, au premier lancement (`ecrans/Bienvenue.tsx` et `ecrans/onboarding/`). 1. Bienvenue et
  dossier de travail. 2. Ton agent : détection de Claude Code, Codex et Gemini CLI ; clé API de Claude Code au coffre
  (elle part dans `ANTHROPIC_API_KEY` au lancement de cet agent seulement) ; « Explorer le projet d'exemple, sans agent » ;
  « Passer cette étape ». 3. Ta marque, facultative (import par l'agent). 4. Ta première vidéo (une phrase, un point de
  départ, ou le projet d'exemple). Il est fait quand `reglages.json` a `onboarding_termine` ou un `dossier_travail`
  (`Reglages::onboarding_fait()`) : une installation existante n'est pas touchée. Le parcours validé est dans `parcours.html`.
- **Réglages > Licences (L8)** : la licence de Champ Libre, puis les composants tiers par groupe (app, embarqués,
  interface, téléchargés), avec recherche et lecture du texte. Le contenu vient de `THIRD-PARTY-NOTICES/`, dans les
  ressources de l'app, produit par `scripts/notices.mjs`.
- **Mise à jour (L8)** : un bandeau « Installer et relancer » (`composants/MiseAJour.tsx`), jamais pendant l'onboarding.
- Les cartes de l'agent (permission, plan à cocher, choix, coût, clé manquante et plafond atteint) sont des
  types Rust partagés avec l'interface par ts-rs, et rendues par elle. On n'utilise pas la bibliothèque A2UI,
  mais on garde son principe : un catalogue fermé de cartes, et toute demande invalide est renvoyée à l'agent
  avec un message d'erreur qu'il peut corriger.
- Communication avec le cœur par les commandes et événements Tauri.

### 2.2 Cœur Rust

Un espace de travail Cargo, une bibliothèque par sujet :

| Crate | Rôle |
|---|---|
| `champ-core` | État de l'app, projets, `projet.json`, versions, politique d'autonomie (`autonomie`), détection des agents (`agents`), budget. `sous_titres` (livré en L4) : regroupement des mots en lignes (règles de l'essai E4), `.srt`, recalage sur les clips de la composition |
| `champ-fs` | Surveillance du dossier de travail (`notify`), synchronisation de l'arborescence, conflits. `import` (livré en L4) : copie des fichiers déposés dans `sources/`, par blocs, via un fichier partiel renommé à la fin, avec des noms sans doublon |
| `champ-index` | Index SQLite (FTS5) des projets, marques et transcriptions pour la recherche. Simple cache : reconstruit depuis le disque. Depuis L4 (schéma version 2) : les transcriptions sont indexées par passages de 10 à 15 s, et `chercher_passages` retrouve un mot prononcé |
| `champ-agent` | Client ACP v1 (livré en L2) : lance l'agent, sessions, flux de messages, demandes de permission |
| `champ-mcp` | Serveur MCP local (livré en L2) qui expose les outils Champ à l'agent |
| `champ-providers` | Fournisseurs (livré en L6), voir §2.7 : fichiers TOML (`fournisseurs/` : fal, Google, OpenRouter), catalogue, devis arrondis vers le haut, durées permises, test de clé, et appels par le Vercel AI SDK (`sdk/generer.mjs`, installé au premier usage) avec avancement et arrêt |
| `champ-secrets` | Clés dans le coffre du système via `keyring` (livré en L6) : Trousseau macOS, Gestionnaire d'identification Windows, Secret Service sous Linux. Un faux coffre en mémoire sert aux tests |
| `champ-apercu` | Serveur HTTP local de l'aperçu (livré en L3) : `127.0.0.1:<port>/<jeton>/<montage>/<chemin>`, requêtes Range, fichiers lus en flux, montages ajoutés et retirés à chaud, réécriture à la volée des pages `.html` (GSAP) |
| `champ-render` | Pilotage de HyperFrames et FFmpeg (livré en L3) : `pack` (Node, FFmpeg, Chrome : manifeste, téléchargement vérifié, état), `hyperframes` (installation de la CLI et du lecteur, commande à lancer), `rendu` (essai, rendu complet, annulation, progression, estimation). Ajoutés en L4 : `sonde` (ffprobe), `proxy` (copies légères 720p), `sous_titres` et `gravure` (sous-titres incrustés), `transcriptions` (copies livrées avec une version) |
| `champ-transcribe` | Transcription locale (livrée en L4), voir §2.8. Modèle `small-q5_1` par défaut (182 Mo, environ 28 min pour 1 h sans carte graphique), `medium-q5_0` en option, `tiny` pour la CI, téléchargés au premier usage |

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
`npm install --omit=optional`. Ils utilisent le Node du pack d'exécution (§2.6), donc la personne n'a plus à installer Node ; Gemini CLI n'en a
pas besoin.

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
ACP (essai E2). Livrés au lot L2 : `projet_lire`, `proposer_plan` et `demander_choix` ; `transcrire` et `transcription_lire` sont livrés au lot L4 ; `marque_lire`, `marque_proposer` et `regle_proposer` sont livrés au lot L5 ; `fournisseurs_lire` et `generer` sont livrés au lot L6 ; `generer_lot`, `voix_proposer`, `proposer_campagne`, `template_lire` et `template_proposer` sont livrés au lot L7. `apercu_afficher` et `rendre` sont livrés au lot L3 : le rendu attend sa fin, un rendu complet est proposé d'abord sauf en `fais_et_montre`.
Outils :

| Outil | Effet |
|---|---|
| `projet_lire` | Formats, marque, autonomie, point de départ (`depart` : video, texte, campagne ou template) et `template` du projet, fichiers, versions, et (depuis L4) les sources (chemin, durée, dimensions, audio, état de la transcription) |
| `marque_lire` | La fiche de la marque du projet (couleurs, polices, logo, ton, voix, règles actives) et où trouver logo et polices dans les compositions (`../../marque/…`). « Le projet n'a pas de marque » n'est pas une erreur |
| `marque_proposer` | Carte de la fiche d'une marque (couleurs, polices, logo, ton, règles lues dans la charte avec leur page) ; si la personne valide, la fiche est écrite dans `marque.json`. Sert à la session d'import |
| `proposer_plan` | Affiche une carte de plan à cocher et rend la réponse de la personne. Pour un résumé de vidéo : `cible_s` (durée visée) et, par étape, `debut_s` et `source` ; la carte montre le total face à la cible. Depuis L7, pour un script : `voix_off` (le texte dit) et `visuel` (ce qu'on voit) par étape. Le plan validé est écrit dans `plan.md`, et la personne peut retoucher les textes sur la carte |
| `demander_choix` | Affiche des options (template ou mise en page libre, par exemple) et attend |
| `apercu_afficher` | Recharge l'aperçu, place la tête de lecture, affiche le cadre d'un format |
| `fournisseurs_lire` | Ce qu'on peut faire pour une image, une vidéo ou une voix (`usage` facultatif) : la voie gratuite d'abord, puis chaque modèle avec son prix, ses durées permises et la présence de la clé (jamais sa valeur) |
| `generer` | Image, vidéo ou voix chez un fournisseur (`usage`, `texte`, `raison`, et facultativement `fournisseur`, `modele`, `duree_s`, `format`, `voix`, `images`, `nom`). Devis, **carte de coût toujours pour une génération payante**, appel, fichier rangé dans `sources/genere/` avec sa fiche. Attend la fin, avec avancement et arrêt ; un refus, une clé manquante « faire sans », un plafond atteint ou un échec reviennent à l'agent en une phrase qui l'envoie vers la voie gratuite |
| `transcrire` | Lance la transcription locale d'une source et attend la fin |
| `transcription_lire` | Lit une transcription par plage de temps (`debut_s`, `fin_s`), limitée à 20 min ou 6000 mots par appel, avec la suite à demander |
| `rendre` | Essai court ou rendu complet, puis nouvelle version dans `rendus/`. Depuis L4 : `sous_titres` (incrustés, fichier `.srt`, ou les deux ; sans ce paramètre, rien) et `clips`. Depuis L7 : `image` et `carrousel` (PNG tirés de `scenes/image/` et `scenes/carrousel/`, rendu complet seulement) et `formats` pour une campagne entière en un seul rendu |
| `generer_lot` | Le storyboard d'un script : une image par scène (`images`, jusqu'à 12), dans la charte de la marque. **Une seule carte de coût pour le lot**, avec le total ; la personne décoche les images qu'elle ne veut pas. Les fichiers arrivent dans `sources/genere/storyboard/01.png`, `02.png`… |
| `voix_proposer` | Une carte « Quelle voix ? » : une à quelques voix (`fournisseur`, `voix`, `pourquoi`) avec un texte d'essai à écouter. Rend la voix choisie, ou « d'autres voix ». Ne génère rien : la voix off passe ensuite par `generer` (usage `voix`) et sa carte de coût |
| `proposer_campagne` | Une carte de campagne : la vidéo, ses formats réseaux, un carrousel (au plus 20 diapositives), une image (1:1 ou 4:5). La personne coche les pièces gardées. Les formats gardés sont ajoutés à `projet.json` et la campagne est notée dans `plan.md` |
| `template_lire` | La structure du template dont le projet est parti (ce qu'on garde, les emplacements et où ils sont, les notes), ou d'un autre template (`template`, nom de dossier). Sans template, la liste de ceux qui existent |
| `template_proposer` | « Enregistrer ce projet comme template ? » : une carte avec le nom, la description et les emplacements, que la personne corrige. Toujours une carte, quel que soit le niveau d'autonomie. Champ copie `scenes/` ; l'agent ne touche à aucun fichier |
| `regle_proposer` | « Je retiens ça pour la marque ? » : toujours une carte, quel que soit le niveau d'autonomie. Si la personne retient la règle, elle entre dans `marque.json` (origine « appris », avec le nom du projet) |

L'agent garde ses outils habituels (lire, écrire, lancer des commandes) dans le dossier du projet.

### 2.5 Consignes de l'agent

Champ Libre écrit à la racine du dossier de travail un fichier de consignes (`AGENTS.md`, avec un
`CLAUDE.md` qui y renvoie) et y place les skills HyperFrames :

- proposer, ne jamais imposer un template ou un bloc ;
- passer par l'outil `generer` pour toute dépense : lire `fournisseurs_lire` d'abord, proposer aussi la voie
  gratuite, ne pas insister après un refus ;
- respecter la charte et vérifier les règles avant un rendu ;
- faire un essai court avant le rendu complet ;
- partir d'une idée ou d'un texte (script, storyboard facultatif, voix, composition calée sur la voix), faire une campagne (une seule charte, un seul rendu complet), partir d'un template (garder la structure, signaler ce qui ne rentre pas au lieu de le forcer).

On reprend les règles HyperFrames de l'ancien dépôt (`workspace/`) et les leçons des vidéos déjà réalisées.

### 2.6 Aperçu et rendu

**Compositions.** Une composition HyperFrames est du HTML. Il y en a une par format, dans le projet :
`scenes/16x9/`, `scenes/9x16/`, `scenes/1x1/`, `scenes/4x5/` (chacune avec son `index.html`), et
`scenes/index.html` pour le format principal (le premier de `projet.json`). Chaque format est recadré et remis en
page, jamais étiré. Les règles d'écriture données à l'agent sont dans `.champ-libre/hyperframes.md`.

**Aperçu.** Il passe par un serveur HTTP local à jeton (`champ-apercu`), **sur les trois systèmes**, sans
`champ://` (décision du lot L3, voir `essais/E1-apercu.md`).

- Le serveur sert le lecteur `<hyperframes-player>`, GSAP et le dossier du projet entier (la composition lit
  `../../sources/…`), sous `127.0.0.1:<port>/<jeton>/…`. Il démarre au premier besoin.
- Le lecteur et l'iframe de la composition doivent avoir la même origine : une **page hôte** (`champ-hote.html`),
  servie par ce même serveur, les contient. L'interface l'affiche dans une `<iframe>` et la pilote par
  `postMessage` (lire, pause, position, format, rechargement). La page ne répond qu'à la fenêtre de l'app et ne
  charge que des compositions de sa propre origine.
- Les compositions chargent GSAP depuis le CDN (`cdn.jsdelivr.net/npm/gsap@3.15.0/…`). Le serveur **réécrit ce
  préfixe à la volée** vers la copie locale de la CLI HyperFrames (3.14.2 et 3.15.0) : l'aperçu marche hors
  ligne, et le fichier sur le disque n'est jamais modifié.
- Un fichier de `scenes/` qui change recharge l'aperçu. `apercu_afficher` (outil MCP) y place la tête de lecture
  et choisit le format affiché.

**Pack d'exécution et HyperFrames.** L'installeur reste léger. Au **premier usage**, l'app prépare le rendu
(« Je prépare le rendu sur ton ordinateur, une seule fois ») :

- le **pack d'exécution** (`<données>/pack/`) : Node 24.22.3, FFmpeg et ffprobe 9.0.2, Chrome headless shell
  158.0.8127.88. Les URL officielles, les tailles et les SHA-256 sont figés dans `champ-render/src/pack/manifeste.toml` ;
  un fichier dont l'empreinte diffère est supprimé, et un pack n'apparaît qu'une fois complet. À télécharger :
  environ 317 Mo sous Linux, 215 Mo (Apple) ou 234 Mo (Intel) sous macOS, 361 Mo sous Windows ; environ 1 Go
  une fois extrait. Chrome vient de chez Google (jamais redistribué par nous) ; FFmpeg est en GPL v3 (libx264),
  lancé comme programme séparé. Depuis L8, un **miroir FFmpeg à nous** : chaque archive FFmpeg et ffprobe est republiée
  à l'identique (mêmes octets, même SHA-256) avec sa source et le texte de la GPL v3, dans la release
  `pack-ffmpeg-9.0.2` du dépôt (workflow `miroir-ffmpeg.yml`, lancé à la main, en brouillon). Le manifeste a un champ
  `miroirs` par archive : il est essayé avant `url`, l'empreinte ne change pas, et on retombe sur l'hébergeur d'origine
  si le miroir échoue. Un 404 ou un 410 n'est pas réessayé : le fichier n'est pas là (miroir pas encore publié), on
  passe tout de suite à l'adresse suivante. Node et Chrome n'ont pas de miroir ;
- **`hyperframes` et `@hyperframes/player` 0.9.104**, et les **adaptateurs ACP** de Claude Code et de Codex : depuis L8,
  ils sont **dans l'installeur** (`bundle.resources`, dossier `embarques/`, préparé par
  `apps/desktop/src-tauri/scripts/preparer-ressources.mjs`). Environ 224 Mo décompressés sous Linux x64 (voir
  `essais/E3-embarquement.md`). L'installation au premier usage dans `<données>/hyperframes-0.9.104/` (environ
  150 Mo) reste le **repli** si la ressource manque ;
- le **Node du pack sert aussi à l'agent** (adaptateurs ACP) : plus besoin d'installer Node.

Tant qu'un composant manque, l'app utilise celui de l'ordinateur s'il existe (repli système).

**Rendu.** `champ-render` lance `node hyperframes.mjs render` avec FFmpeg et Chrome du pack (variables
`HYPERFRAMES_*`), dans son propre groupe de processus pour pouvoir annuler proprement.

- **Essai** : le début de la vidéo (10 s par défaut) en brouillon, dans `rendus/essais/<date>-<format>.mp4`. Ce
  n'est pas une version.
- **Rendu complet** (export multi-formats) : un mp4 par format demandé (16:9, 9:16, 1:1, 4:5), l'un après
  l'autre, en qualité brouillon, 1080p ou 4K (pas de 4K pour le 4:5). Il crée une **version** :
  `rendus/vN/<format>.mp4`, une copie de `scenes/` et `version.json` (origine, note, fichiers).
- **Versions.** Rien ne s'écrase. **Revenir à une version** remet sa copie de `scenes/` en place, après avoir
  sauvegardé l'état actuel dans une nouvelle version. Un rendu annulé ou en échec garde les formats déjà finis ;
  s'il n'y en a aucun, la version réservée est retirée.
- Une estimation du temps (« ≈ N min sur ton ordinateur ») est montrée avant le clic.
- Le rendu réel est testé par `crates/champ-render/tests/rendu_reel.rs` (ignoré par défaut, lancé par la CI
  Linux) sur la composition d'exemple `crates/champ-render/tests/exemple/`.

**Partir d'une vidéo (lot L4).**

- **Import.** Un fichier déposé est copié dans `sources/` (`champ_fs::import`), par blocs, sous un nom provisoire
  `.<nom>.partiel` renommé à la fin. Un nom déjà pris reçoit un suffixe : rien n'est écrasé. `champ_render::sonde`
  lit ensuite la durée, les pistes et la taille avec ffprobe.
- **Proxys.** `champ_render::proxy` écrit `proxys/<chemin sous sources>.mp4` : 720p, H.264, une image clé par
  seconde. À côté, `proxys/<chemin>.json` garde l'empreinte de la source ; si elle change, le proxy est refait.
- **Le serveur d'aperçu sert le proxy à jour à la place de l'original.** Un substitut par montage
  (`champ-apercu`) répond à `sources/<chemin>` avec `proxys/<chemin>.mp4` quand il est prêt. L'agent écrit toujours
  `../../sources/…` dans la composition : il ne connaît pas les proxys. **Le rendu repart des originaux.**
- **Transcription.** Voir §2.8. Elle se lance seule au dépôt d'une vidéo ou d'un son.
- **Sous-titres.** `champ_core::sous_titres` regroupe les mots en lignes (règles de l'essai E4) et les **recale
  sur le film monté** : chaque clip de la composition (`data-start`, `data-duration`, `data-media-start`,
  sous-compositions comprises) dit quel passage de quelle source on entend et à quel moment. Les clips muets sont
  ignorés. À l'export, au choix : rien, un `.srt` à côté de chaque mp4, les sous-titres **incrustés**, ou les deux.
  L'incrustation (`champ_render::gravure`) est un **second passage FFmpeg** sur le mp4 fini : un fichier `.ass`
  lu par libass, en IBM Plex Sans semi-gras (licence OFL, embarquée dans l'exécutable), l'audio recopié.
- **Clips.** Un clip est une composition à part : `scenes/clips/<nom>/index.html`, rendue dans
  `rendus/vN/clips/<nom>.mp4`. Elle se lance depuis l'export, comme un format.
- **Version.** `version.json` gagne `annexes` (fichiers livrés en plus des mp4 : `.srt`, clips, résumé,
  transcriptions) et `avertissements` (ce qui n'a pas pu être fait, sans bloquer la version).
- **Résumé écrit.** En option à l'export. À la fin du rendu, l'app demande le résumé à l'agent, qui l'écrit dans
  `rendus/vN/resume.md`. Les transcriptions des sources entendues sont copiées dans `rendus/vN/transcriptions/`
  (`.json` corrigé, et un `.txt` en paragraphes de 15 s environ avec timecodes).

**Dans l'app** (`apps/desktop/src-tauri/src/sources.rs`) : trois fils de travail pour la machine, chacun avec sa
file : copie et sonde, proxys, transcriptions. Un seul événement `sources` pousse l'état à l'interface ; les
commandes déposent, relancent ou annulent. À l'ouverture d'un projet, l'app reprend ce qui manque (proxy absent,
transcription incomplète). `CHAMP_FAUX_TRANSCRIPTION=1` remplace whisper par le faux moteur, pour essayer l'app et
pour la CI.

**Dans l'interface** : le bouton « + » de dépôt et la barre d'avancement ; les sources dans le tiroir Fichiers ;
l'éditeur de transcription, où la personne corrige le texte comme un document et où les horodatages sont recalés
par un alignement mot à mot (diff) ; l'export avec sous-titres, clips, résumé et transcription ; la
surimpression des sous-titres dans l'aperçu.

Linux : le paquet déclare `gstreamer1.0-libav` (H.264 et AAC). À confirmer en CI : macOS et Windows.

**À vérifier avant la vente : licence de GSAP.** GSAP est gratuit, y compris en usage commercial, mais sa licence
interdit de s'en servir dans un outil d'animation sans code qui concurrence Webflow. Champ Libre n'en est pas un
(l'agent écrit des compositions HTML), mais la frontière est floue : à faire relire avant de vendre.

**Images et carrousels (L7).** Sans génération payante : l'agent compose en 1:1 (1080×1080) ou 4:5 (1080×1350) dans
`scenes/image/` (une image) et `scenes/carrousel/` (une diapositive par seconde, 20 au plus). Le rendu complet les tire
par `hyperframes snapshot` en PNG : `rendus/vN/image.png` et `rendus/vN/carrousel/01.png`, `02.png`…, enregistrés dans
`version.json` comme les vidéos. La CLI n'accepte qu'un dossier de projet avec un `index.html` à la racine : Champ monte un
**dossier provisoire** `.champ/instantanes/<id>/`, avec la composition à la racine et `sources/`, `marque/`… liés, puis
le supprime à la fin (réussite, échec ou annulation). Les **instants** sont le milieu de chaque seconde (0,5 s, 1,5 s…) :
c'est l'état posé, après l'entrée et avant la sortie ; une image prend 0,5 s, jamais l'instant 0. La **taille** de la PNG est
celle de la composition (`data-width` × `data-height`).

**Campagne (L7).** Une campagne reste un seul projet : la vidéo et ses formats réseaux sont des compositions
`scenes/<format>/`, le carrousel et l'image ont les leurs. `proposer_campagne` ajoute les formats gardés à `projet.json` et
écrit la campagne dans `plan.md` (qui garde aussi le plan, et inversement). Un seul `rendre` complet tire tout (`formats`
plus `image` et `carrousel`) ; l'export de l'interface a un bloc « Toute la campagne » qui coche toutes les pièces.

### 2.7 Fournisseurs

Livré au lot L6. Un fournisseur est décrit par un fichier `<nom>.toml` (le nom du fichier est son identifiant) :
`nom`, `site`, `protocole = "ai-sdk"`, `paquet` (`fal`, `google` ou `openrouter`), `adresse_base`,
`prix_verifies_le`, une table `[cle]` (libellé, lien pour la créer, aide), puis des `[[modeles]]` : `id` (tel que le
SDK l'attend), `nom`, `usage` (vidéo, image, voix, transcription), `prix`, `gratuit_jusqu_a`, `parametres`
(durées, formats, voix) et `options_fournisseur`. Les fichiers livrés (`crates/champ-providers/fournisseurs/` : fal,
Google, OpenRouter) sont intégrés à l'app. La personne en ajoute ou en remplace en déposant un fichier dans
`<dossier de travail>/fournisseurs/` : ajouter un fournisseur courant revient à ajouter un fichier. Un fichier invalide
est signalé dans Réglages sans bloquer les autres.

- **Prix.** Règles `par_seconde`, `par_image`, `par_millier_caracteres`, `fixe` (par appel) et `gratuit`. **Pas de
  prix connu, pas d'appel** : un modèle sans prix rend le fichier invalide. Les prix en jetons sont convertis en
  prix par unité avec une hypothèse écrite dans le fichier. Le **devis est arrondi vers le haut** au micro-dollar : on
  n'annonce jamais moins que le vrai coût, et le prix affiché est celui du palier payant même quand une offre gratuite
  existe.
- **Durées permises.** `duree_min_s` et `duree_max_s`, ou une liste fermée `durees` (Veo : 4, 6 ou 8 s). Le devis
  refuse les autres et le dit à l'agent ; sans durée demandée, l'app prend la plus courte (5 s au plus).
- **Appels par le Vercel AI SDK**, dans un petit script Node (`crates/champ-providers/sdk/generer.mjs`) lancé par le
  cœur : une requête JSON sur une ligne, des lignes d'avancement, puis le fichier ou l'erreur ; fermer l'entrée annule.
  On évite ainsi de réécrire un client par fournisseur (adresses, formats, tâches longues) : un fournisseur de plus,
  c'est un fichier, pas du code. Le coffre, le catalogue, les prix, le devis, le budget et le test de clé restent en
  Rust.
- **Versions figées et installation au premier usage.** `sdk/package.json` et `package-lock.json` figent le SDK et ses
  paquets. À la première génération (ou écoute de voix), l'app prépare ses outils : si le pack d'exécution manque, elle
  le télécharge (même mécanisme que HyperFrames, §2.6), puis installe le SDK avec son Node (`npm ci
  --ignore-scripts`) dans `<données>/ai-sdk-<empreinte>/`. Changer une version change l'empreinte et donc de dossier ;
  l'ancien est supprimé après une installation réussie. Le message « Préparation des outils de génération » est
  montré pendant ce temps.
- **Coffre.** La clé est saisie dans une carte ou dans Réglages › Fournisseurs et clés, testée par une requête légère
  et gratuite, puis rangée dans le coffre du système (`champ-secrets`). L'agent ne la voit jamais : elle passe au
  script par son entrée standard, jamais par un argument ni un fichier.
- **Cartes.** Trois, toutes dans la discussion. La **carte de coût** (fournisseur, modèle, prix et son calcul, durée,
  raison de l'agent) s'affiche **avant toute génération payante, quel que soit le niveau d'autonomie, même en « fais et
  montre »** : seule une génération gratuite suit l'autonomie. La **carte de clé manquante** propose de saisir la clé
  (rangée au coffre, puis la génération continue) ou de « Faire sans ». La **carte de plafond** bloque : seule la
  personne peut « Relever le plafond » ou « Faire sans ». Dans les deux cas « faire sans », l'agent reçoit un texte qui
  l'envoie vers la voie gratuite sans insister. Une carte d'avancement montre la génération en cours et permet de
  l'arrêter (un arrêt est une ligne « annulée » au journal).
- **Budget.** Plafond par projet (`projet.json`) et plafond mensuel (réglages de l'app), vérifiés avant l'appel :
  dépassé, la génération est bloquée. Les montants sont en micro-dollars. Le menu « Budget » du projet montre la
  dépense et les dernières générations.
- **Journaux.** `<projet>/.champ/couts.jsonl` (une ligne par génération : devis, coût réel, statut réussie, échouée ou
  annulée) et le journal de l'app (`couts.jsonl` dans le dossier des réglages), qui compte aussi les écoutes de voix et
  sert au total du mois.
- **Fichiers.** Le résultat est rangé dans `sources/genere/` avec une fiche `<nom>.fiche.json` (demande, raison,
  fournisseur, modèle, devis, coût réel, date). L'agent l'utilise par son chemin relatif dans la composition.
- **Voie gratuite pour chaque usage** : composition locale avec les images de la personne et du texte animé, Whisper
  local, offre gratuite de Gemini TTS pour la voix. L'agent la propose toujours aussi.
- Les fournisseurs plus atypiques passent par leur serveur MCP, ajouté en mode expert (pas livré).
- Plus tard : un fournisseur « Champ Libre » (nos crédits, avec commission).

Tests : le faux serveur des fournisseurs et un faux SDK (`apps/desktop/src-tauri/tests/support/faux-generer.mjs`) ;
le scénario `generer` du faux agent (carte acceptée, carte refusée) ; le job CI « Génération par le SDK » joue le
vrai SDK contre le faux serveur, sans clé ni réseau.

### 2.8 Transcription

Le crate `champ-transcribe` transcrit en local. Rien ne part sur le réseau, sauf le téléchargement du modèle.

- **Audio.** FFmpeg extrait l'audio en 16 kHz mono.
- **Morceaux.** L'audio est coupé en morceaux de 30 à 60 s, aux silences. Chaque morceau est transcrit avec un
  contexte vierge (pas de texte précédent) : c'est ce qui évite les boucles d'hallucination vues à l'essai E4.
- **Reprise.** Chaque morceau fini est écrit dans `transcriptions/.travail/<chemin>/morceau-NNNN.json`, avec
  une empreinte (source, modèle, langue). Une transcription interrompue repart au dernier morceau.
- **Garde-fous.** Les boucles (même texte répété), les mots de durée nulle et les mots hors ordre sont écartés ou
  remis en ordre avant d'écrire le résultat.
- **Moteur.** Derrière la feature `whisper`, `whisper-rs` 0.16. whisper.cpp est compilé avec `GGML_NATIVE=OFF` et
  AVX2, FMA et F16C, réglés dans `.cargo/config.toml` : un binaire compilé pour le processeur de la machine de
  build planterait sur un processeur plus ancien. Sans la feature, il reste le faux moteur des tests.
- **Modèles.** `small-q5_1` par défaut, `medium-q5_0` en option, `tiny` pour la CI. Téléchargés au premier usage dans
  `<données>/modeles/`, avec reprise du téléchargement et vérification SHA-256.
- **Résultat.** `transcriptions/<chemin sous sources>.json` : segments et mots horodatés. Quand la personne corrige
  le texte, l'original est gardé dans `transcriptions/.brut/`, et l'index est refait.

**Reste ouvert après L4.**

- Le glisser-déposer depuis le système n'est pas fait : `dragDropEnabled` est à `false`, à cause du
  glisser-déposer interne de l'écran Projets sous Windows. On dépose avec le bouton « + ».
- Les sous-titres « derrière la personne » sont reportés.
- Metal sur Mac n'est ni activé ni mesuré.
- La vitesse du build portable (AVX2 sans AVX-512) n'est pas mesurée.
- libass est confirmé sous Linux seulement ; macOS et Windows sont à confirmer en CI.
- La priorité basse de FFmpeg pour les proxys n'est pas réglée.
- Aucune parole réelle n'a été vérifiée en local ; la CI utilise une voix de synthèse.
- Mac et Windows n'ont pas été essayés à la main.

### 2.9 Marques

**Disposition.** `marques/<dossier>/marque.json` est la seule source de vérité de la fiche : nom, couleurs
(rôle fond, texte, accent, second ou autre), polices (usage titres, texte ou autre), logo, ton, voix, règles. À côté :
`charte/` (documents d'origine : PDF, images, notes), `logo.<ext>` et `polices/`. Les règles gardent leur origine :
lue dans la charte (document et page), apprise dans un projet, ou écrite à la main ; elles s'activent et se retirent.
Les champs inconnus de `marque.json` sont conservés à la réécriture. L'index SQLite suit les marques sur le disque.

**Copie dans le projet.** Une composition ne lit que le dossier du projet : au rattachement (`projet.json.marque`,
menu de l'en-tête du projet), la marque est copiée dans `<projet>/marque/` (logo, polices, `polices.css` avec un
`@font-face` par fichier, `marque.json`). La copie se fait dans un dossier voisin puis remplace l'ancien d'un coup.
Chaque version rendue emporte aussi `marque/` avec `scenes/` : elle garde la charte de son époque. Toute écriture de
la marque (commande, fiche validée par l'agent, règle apprise) refait la copie de **tous** les projets rattachés.

**Outils.** `marque_lire`, `marque_proposer` et `regle_proposer` (§2.4). Une règle proposée n'entre jamais sans l'accord
de la personne.

**Session d'import.** « + Nouvelle marque » crée le dossier, y range les fichiers déposés et ouvre une session
d'agent dont le dossier est celui de la marque (sa discussion est dans `<marque>/.champ/discussion.jsonl`). L'agent lit
`charte/`, puis propose la fiche avec `marque_proposer` ; les outils propres au projet (`rendre`, `apercu_afficher`,
`transcrire`) répondent qu'il n'y a pas de projet. Les règles lues dans la charte arrivent avec l'origine « charte ».

**Contrôle de charte.** `champ_core::controle` relit les compositions du projet (formats et clips) et signale les
couleurs et les polices hors de la fiche. Avant un rendu complet et avant l'export, une carte « écarts » laisse la
personne corriger ou rendre quand même ; pour un essai, le résumé des écarts revient dans le résultat de `rendre`.

**Tests.** `crates/champ-agent/tests/faux-agent/scenarios/marque.json` joue les deux parcours (session de marque et
session de projet) ; `apps/desktop/src-tauri/tests/agent.rs` vérifie la fiche validée, la règle apprise et la copie
dans les projets rattachés.

### 2.10 Templates

Livré au lot L7. Un template est un dossier (règle « tout est un dossier ») : la structure d'une vidéo qui a marché, qu'on
rouvre avec un nouveau contenu. Il se propose, il ne s'impose jamais.

```
templates/<nom>/
  template.json   fiche
  scenes/         les compositions, copiées telles quelles dans chaque nouveau projet
  apercu.png      aperçu (facultatif)
  exemples/       exemples de contenu, à la main (facultatif)
```

`template.json` : `version`, `nom`, `description`, `formats`, `marque` (le nom du dossier de la marque d'origine, pas sa
copie), `emplacements` et `notes`. Un emplacement est ce qui change d'une fois à l'autre : `id` stable, `genre` (`texte`,
`media` ou `duree`), `description`, `ou` (fichier relatif au template, une virgule, puis un sélecteur ou un attribut :
`scenes/16x9/index.html, #titre`) et `exemple` (la valeur d'origine). Les champs inconnus sont gardés à la réécriture.

- **Enregistrer.** Depuis un projet, « Enregistrer comme template » ou `template_proposer` : Champ copie `scenes/` seulement
  (ni `sources/`, ni `rendus/`, ni `proxys/`, ni `transcriptions/`, ni `.champ/`) et écrit la fiche. Rien n'est écrasé : un
  nom déjà pris est refusé. L'aperçu est la PNG du rendu le plus récent du projet qui en a une.
- **Partir d'un template.** Le projet créé a une copie de `scenes/`, les formats du template et, dans `projet.json`, le champ
  `template` (nom du dossier). La personne a sa propre marque : elle est recopiée dans `marque/`, pas celle du template.
- **Lire.** `template_lire` rend la structure à l'agent, qui garde la structure et la charte, remplace le contenu des
  emplacements et signale ce qui ne rentre pas.
- **Aperçu.** Le serveur d'aperçu monte `templates/` sous le nom `templates` et sert `apercu.png` à l'écran Templates, avec
  la date de l'image dans l'URL pour que l'interface la recharge quand elle change.

**Tests.** Les scénarios `texte`, `campagne` et `template` de `crates/champ-agent/tests/faux-agent/scenarios/` se jouent
à la main (`CHAMP_FAUX_AGENT=…`, voir le `README.md` à la racine) ; `apps/desktop/src-tauri/tests/scenarios_campagne_template.rs`
joue `campagne` (sans son rendu) et `template` avec le vrai serveur MCP.

## 3. Sur le disque

```
Champ Libre/                      dossier de travail, choisi à l'onboarding
├── AGENTS.md, CLAUDE.md          consignes de l'agent, écrites par l'app
├── .champ-libre/hyperframes.md   guide de composition HyperFrames (l'app ne le réécrit plus si on le modifie)
├── .claude/skills/hyperframes/   skill qui renvoie vers ce guide (SKILL.md)
├── marques/<marque>/             marque.json (la fiche : couleurs, polices, logo, ton, voix, règles), charte/ (documents d'origine),
│                                 logo.<ext>, polices/
├── fournisseurs/                 fichiers <nom>.toml ajoutés ou remplacés par la personne (ceux de l'app sont intégrés)
├── templates/<template>/         template.json (fiche et emplacements), scenes/, apercu.png, exemples/
└── projets/                      rangés librement, sur autant de niveaux qu'on veut
    ├── Exemple/                  projet d'exemple (L8), copié une seule fois depuis les ressources de l'app
    └── <client>/<projet>/
        ├── projet.json           marque (nom du dossier), formats, autonomie, fournisseurs préférés, depart (video, texte, campagne ou
        │                         template : le point de départ choisi), template (nom du dossier du template d'origine)
        ├── marque/               copie de la marque : logo, polices/, polices.css, marque.json (les compositions la citent en ../../marque/…)
        ├── sources/              fichiers déposés, et genere/ pour les générations (<nom>.png|mp4|wav et <nom>.fiche.json)
        ├── proxys/               copies légères 720p pour l'aperçu (régénérables) : <chemin>.mp4 et <chemin>.json (empreinte)
        ├── transcriptions/       <chemin sous sources>.json ; .brut/ (original avant correction), .travail/ (reprise)
        ├── plan.md               plan validé (script avec voix off et visuel par scène) et campagne retenue
        ├── scenes/               compositions HyperFrames, modifiables à la main : index.html (format
        │                         principal), 16x9/, 9x16/, 1x1/, 4x5/ (index.html chacun), clips/<nom>/index.html,
        │                         image/ et carrousel/ (index.html chacun, 1:1 ou 4:5)
        ├── rendus/
        │   ├── essais/           essais courts (<date>-<format>.mp4), pas des versions
        │   └── v1, v2…/          une version : <format>.mp4 (+ .srt), image.png, carrousel/01.png…, scenes/ et marque/
        │                         (copies), version.json, et selon l'export clips/, resume.md, transcriptions/
        └── .champ/               discussion.jsonl (le journal de la discussion), couts.jsonl (journal des coûts du projet), état local,
                                  instantanes/ (dossiers provisoires des images et carrousels, supprimés à la fin)
```

`.champ/discussion.jsonl` : une ligne JSON par entrée (messages, cartes et réponses, accordé seul, fin de
tour). Elle sert à réafficher la discussion à l'ouverture du projet. Il n'y a pas de reprise de session ACP en
L2 : à la réouverture, la session de l'agent repart neuve, et seule l'interface retrouve l'historique.

Un dossier est un projet s'il contient `projet.json`. Le disque fait foi : l'index SQLite n'est qu'un cache.
Un renommage ou un déplacement dans le Finder ou l'Explorateur est vu par `champ-fs` et reporté dans l'app.

## 4. Sécurité et vie privée

- Les clés restent dans le coffre du système. Elles ne sont jamais écrites dans un fichier ni données à
  l'agent. Aucune génération payante ne part sans que la personne ait vu le prix (carte de coût).
- Le serveur MCP n'écoute que sur la machine, avec un jeton.
- L'agent est limité au dossier du projet par la politique de permissions.
- La transcription est locale par défaut. Rien ne part chez un fournisseur sans action de la personne.

## 5. Construction et livraison

- Dépôt unique : un espace de travail Cargo (`crates/`) et pnpm pour l'interface (`apps/desktop/ui`).
- Tests : `cargo test`, vitest pour l'interface, e2e via `tauri-driver`. **Jamais de vrai agent dans les
  tests** : un faux agent ACP rejoue des scénarios, comme `fake-claude` dans l'ancien dépôt. Les gates
  lourdes passent par `gate.sh`.
- Génération : le job CI « Génération par le SDK (faux serveur) » (Linux) installe le vrai SDK aux versions figées et
  le joue contre un faux serveur de fournisseurs (écoute d'une voix, image rangée dans un projet), sans clé ni
  réseau externe. Les tests `#[ignore]` du lot sont lancés avec `--ignored`.
- CI GitHub Actions sur macOS, Windows et Linux avec `tauri-action` : `.dmg`, `.msi`/`.exe`,
  `.AppImage`/`.deb`/`.rpm`. Mises à jour avec le module de mise à jour de Tauri, depuis les releases
  GitHub.
- **Release (L8).** `.github/workflows/release.yml` construit les paquets (macOS Apple et Intel, Windows, Linux) et dépose
  toujours une release en **brouillon** : la publication est faite à la main. Il prépare d'abord les ressources
  embarquées et les notices de licences (`preparer-ressources.mjs`, `scripts/notices.mjs`).
- **Signature seulement si les secrets existent.** Chaque groupe de secrets (Apple : signature et notarisation ; Windows :
  Azure Trusted Signing) est facultatif : sans lui, le workflow passe avec un avertissement et le paquet reste non
  signé. Sur Mac, les binaires embarqués (`embarques/`) sont signés un à un avant le bundle quand les secrets Apple sont là.
- **Mises à jour.** Le module de mise à jour de Tauri lit `latest.json` dans les releases GitHub
  (`releases/latest/download/latest.json`) : une release en brouillon est invisible aux apps installées jusqu'à sa
  publication. La clé privée de mise à jour reste **hors du dépôt** (secret `TAURI_SIGNING_PRIVATE_KEY`) ; seule la clé
  publique est dans `tauri.conf.json`. Sans cette clé, pas de `latest.json` et pas de mise à jour. L'app vérifie une fois
  au lancement et propose un bandeau ; elle **n'installe jamais pendant un rendu, une préparation d'outils ou une
  génération** (commande `travail_en_cours`).
- **Licences.** `scripts/notices.mjs` produit `THIRD-PARTY-NOTICES/` (Rust, interface, ressources embarquées, composants
  téléchargés), livré dans l'installeur et lu par Réglages > Licences.
- Le pas à pas (étiquette, brouillon, secrets, ouvrir un paquet non signé) est dans `docs/publier.md`.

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
| E1 | Aperçu | ✅ Oui, en HTTP local : sous Linux, `champ://` est refusé pour la vidéo ; le lot L3 a retenu HTTP local sur les trois systèmes. Voir [`essais/E1-apercu.md`](essais/E1-apercu.md) |
| E2 | Agent | ✅ Oui, avec MCP en stdio et le mode `default` forcé. Voir [`essais/E2-agent.md`](essais/E2-agent.md) |
| E3 | Embarquement | ✅ Installeur d'environ 40 Mo ; Node, FFmpeg et Chrome téléchargés au premier usage (versions figées en L3). Voir [`essais/E3-embarquement.md`](essais/E3-embarquement.md) |
| E4 | Transcription | ✅ `small-q5_1` par défaut, `medium-q5_0` en option ; livrée au lot L4 (§2.8). Voir [`essais/E4-transcription.md`](essais/E4-transcription.md) |

## 8. Lots

| Lot | Contenu |
|---|---|
| L0 | Essais E1 à E4 |
| L1 | Squelette : app Tauri, DA, dossier de travail, arborescence synchronisée, `projet.json`, recherche |
| L2 | Agent : client ACP, discussion en flux, permissions, autonomie, outils MCP de base, cartes |
| L3 | Aperçu et rendu : aperçu en direct, formats et cadre, plein champ, essai, versions, export |
| L4 | Partir d'une vidéo : import, proxys, transcription, sous-titres, résumé, clips. Livré ; ce qui reste ouvert est en §2.8 |
| L5 | Marques : import de charte, fiche, règles apprises, contrôle avant rendu. Livré, voir §2.9 |
| L6 | Fournisseurs : fichiers de description, coffre, devis, budget, clé demandée au bon moment. Livré, voir §2.7 |
| L7 | Créer depuis un texte, campagne (carrousel et image), templates. Livré, voir §2.4 (outils), §2.6 (images, carrousels, campagne) et §2.10 (templates) |
| L8 | Onboarding, projet d'exemple, paquets des trois systèmes, signature, mises à jour. Livré, voir §2.1 (onboarding, licences, mise à jour), §2.6 (ressources embarquées, miroir FFmpeg), §3 (projet Exemple) et §5 (release) |

Plus tard : montage complet dans la timeline, relecture client en ligne, crédits Champ Libre.
