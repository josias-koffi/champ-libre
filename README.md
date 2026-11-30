# Champ Libre

Studio vidéo de bureau (Mac, Windows, Linux) centré sur une conversation avec un agent (Claude Code, Codex,
Gemini CLI via ACP). L'agent est libre : il propose, la personne décide. Un projet est un dossier sur
l'ordinateur ; la charte graphique est un fichier ; les fournisseurs (vidéo, image, voix) se branchent avec
ses propres clés.

État : cadrage. Direction artistique en cours de choix (trois pistes : salle de montage, page blanche,
plein champ).

Pile prévue : Tauri 2 (Rust), ACP pour l'agent, HyperFrames pour le rendu.

Licence : AGPL-3.0-only.

Maquettes (Claude Design) : https://claude.ai/artifact/EvLYQFPHzDj4XpkyLcWHs1 — sources dans `design/maquettes/project/`.

## Développer

Prérequis : Rust stable (installé par `rustup`, la version est fixée par `rust-toolchain.toml`), Node 24 et pnpm.

Depuis la racine du dépôt :

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Sur une machine modeste, passer les commandes lourdes par `bash ~/.claude/bin/gate.sh <commande>`.

### Lancer l'app

```
pnpm install
pnpm --filter ui tauri dev
```

Le client parle à l'agent de la personne ; il en faut un des trois :

- **Claude Code**, installé et connecté (`claude`) ; Node pour l'adaptateur, installé au premier usage dans le
  dossier de données de l'app ;
- **Codex**, installé et connecté, avec Node pour son adaptateur ;
- **Gemini CLI**, installé et connecté (aucun Node requis).

L'agent utilise ton abonnement ou ta clé : ça consomme du quota.

### Essayer sans vrai agent

En développement (build debug seulement), `CHAMP_FAUX_AGENT` remplace la détection par le faux agent ACP
(Node, aucun modèle, aucun quota). La valeur est un nom de scénario de
`crates/champ-agent/tests/faux-agent/scenarios/` ou un chemin de fichier :

```
CHAMP_FAUX_AGENT=demo bash ~/.claude/bin/gate.sh pnpm --filter ui tauri dev
```

Le scénario `demo` montre en un tour du texte en flux, un outil, une permission hors projet, un plan à cocher
et un choix, puis un second tour. L'agent apparaît comme « Faux agent » (affiché sous le type Gemini CLI).

### Essayer l'aperçu et le rendu à la main

`crates/champ-render/tests/exemple/` est un petit projet valide : deux formats (16:9 et 9:16), 2 secondes, un
titre animé avec GSAP, recadré différemment dans chaque format. Il sert aussi au test de rendu réel.

1. Lancer l'app (voir plus haut) et créer un projet dans le dossier de travail (il démarre en 16:9).
2. Copier l'exemple dans ce projet :
   `cp -r crates/champ-render/tests/exemple/scenes/. <projet>/scenes/` (les deux dossiers `16x9/` et `9x16/`).
3. Ouvrir le projet. L'aperçu affiche le 16:9. Le 9:16 apparaît à côté comme une puce en pointillés
   (« Composition trouvée dans scenes/, pas encore dans le projet ») : tu peux déjà la sélectionner pour la voir.
   Pour l'ajouter au projet (et donc à l'export), clique sur « + » à droite des puces et coche 9:16.
4. **Première fois seulement** : l'app dit « Je prépare le rendu sur ton ordinateur (une seule fois) » et télécharge
   le pack d'exécution (Node, FFmpeg, Chrome sans interface), puis installe HyperFrames 0.9.104. Tailles à
   télécharger, d'après `crates/champ-render/src/pack/manifeste.toml` :

   | Système | Node | FFmpeg | Chrome | Total |
   |---|---|---|---|---|
   | Linux | 32 Mo | 153 Mo | 132 Mo | environ 317 Mo |
   | macOS (Apple) | 53 Mo | 57 Mo | 105 Mo | environ 215 Mo |
   | macOS (Intel) | 54 Mo | 68 Mo | 112 Mo | environ 234 Mo |
   | Windows | 38 Mo | 195 Mo | 128 Mo | environ 361 Mo |

   Après extraction, compter environ 1 Go sur le disque pour le pack, et 150 Mo pour HyperFrames (installé
   avec le npm du pack). Le tout va dans le dossier de données de l'app, et n'est fait qu'une fois.
5. **Essai** : « Faire un essai de 10 s » rend le début en brouillon dans `<projet>/rendus/essais/`. Sur
   l'exemple (2 s), l'essai dure 2 s. Ce n'est pas une version.
6. **Exporter** : choisir les formats, puis « Exporter ». Chaque export crée `<projet>/rendus/vN/` avec un mp4
   par format (`16x9.mp4`, `9x16.mp4`), une copie de `scenes/` et `version.json`.
7. **Revenir à une version** : onglet « Versions », « Revenir à cette version ». L'état actuel de `scenes/` est
   d'abord sauvegardé dans une nouvelle version, rien n'est perdu.

L'agent de la discussion n'a pas besoin d'être réel : `CHAMP_FAUX_AGENT=demo` (voir « Essayer sans vrai agent »)
suffit pour tout ce qui précède.

Rendu réel de bout en bout, sans l'app (la première fois, il télécharge le pack ; mesuré ici : 82 s en tout avec un téléchargement à froid) :

```
CHAMP_DONNEES_TEST=$HOME/.cache/champ-donnees-test \
  bash ~/.claude/bin/gate.sh cargo test -p champ-render --test rendu_reel -- --ignored --nocapture
```

`CHAMP_DONNEES_TEST` garde le pack et HyperFrames d'une fois sur l'autre (sans elle, tout est téléchargé puis
jeté). La CI Linux lance ce même test dans le job « Rendu réel (Linux) », avec le dossier en cache.

### Essayer « partir d'une vidéo » à la main

Le scénario `video` du faux agent enchaîne tout le parcours, sans vrai Claude : il lit les sources, transcrit,
propose un « Résumé de 30 s » en trois moments (début, milieu, fin), écrit les compositions une fois le plan
validé, puis affiche l'aperçu.

1. Fabriquer une vidéo d'essai avec image et son, 60 s :
   `ffmpeg -f lavfi -i testsrc=size=1280x720:rate=25 -f lavfi -i sine=frequency=440 -t 60 -c:v libx264 -pix_fmt yuv420p -c:a aac essai.mp4`
2. Lancer l'app (build debug) avec la transcription factice, qui ne télécharge rien :
   `CHAMP_FAUX_AGENT=video CHAMP_FAUX_TRANSCRIPTION=1 bash ~/.claude/bin/gate.sh pnpm --filter ui tauri dev`.
   Pour la vraie transcription, retire `CHAMP_FAUX_TRANSCRIPTION` : le modèle de 182 Mo est téléchargé au premier usage.
3. Créer un projet, puis ajouter `essai.mp4` avec le bouton « + » à gauche du champ de saisie. La barre d’avancement montre
   la préparation et la transcription.
4. Écrire un message dans la discussion (n'importe lequel : le scénario ne lit pas la réponse). Sans vidéo
   dans `sources/`, l'agent répond « Dépose une vidéo avec le bouton + pour commencer. » et s'arrête.
5. Valider le plan (tout garder, ou décocher un moment) : l'agent écrit `scenes/16x9/index.html` (un `<video>` par
   moment gardé) et `scenes/clips/moment-1/index.html` (1080x1920), puis l'aperçu s'affiche.
6. Corriger un mot de la transcription depuis le tiroir Fichiers : la correction est enregistrée dans
   `transcriptions/essai.mp4.json`.

Les valeurs lues dans la réponse de `projet_lire` (source, durée) passent par les gabarits du faux agent :
voir `crates/champ-agent/tests/faux-agent/README.md`.

### Essayer les marques à la main

Le scénario `marque` du faux agent joue les deux parcours des marques, sans vrai Claude : dans une session de
marque, il propose la fiche « Atelier Lumen » (graphite, papier, tungstène, IBM Plex Sans, deux règles) ; dans un
projet rattaché à une marque, il écrit un titre avec une couleur hors charte, montre l'aperçu, lance un essai, puis
propose la règle « Jamais de rouge ».

1. Lancer l'app (build debug) :
   `CHAMP_FAUX_AGENT=marque bash ~/.claude/bin/gate.sh pnpm --filter ui tauri dev`.
2. Aller dans Marques, puis « + Nouvelle marque ». Déposer un fichier quelconque (le faux agent ne le lit pas).
3. La fiche proposée arrive sur une carte : la valider. Elle apparaît dans la fiche de la marque, avec ses trois
   couleurs, sa police et ses deux règles d'origine « charte » (pages 3 et 6).
4. Créer un projet, puis rattacher la marque dans le menu de l'en-tête du projet. Le dossier `marque/` du projet
   reçoit la copie (`polices.css`, `marque.json`, et le logo s'il y en a un).
   Sans marque, l'agent répond « Choisis une marque dans l'en-tête du projet pour commencer. » et s'arrête.
5. Écrire un message (n'importe lequel). L'agent écrit `scenes/16x9/index.html`, affiche l'aperçu, puis lance un
   essai : le résultat signale l'écart `#ff0000`, hors de la charte.
6. Accepter la carte « Je retiens ça pour la marque ? ». Retourner dans Marques : la règle « Jamais de rouge »
   apparaît dans la fiche, avec le nom du projet comme origine. Elle est aussi copiée dans les autres projets de
   la marque.

### Essayer la génération à la main

La génération (image, vidéo, voix) passe par des fournisseurs payants. Elle ne tourne jamais sans que la personne ait
vu le prix : une carte de coût s'affiche avant chaque appel payant, même au niveau « fais et montre ».

**Au premier usage**, l'app prépare ses outils de génération : si le pack d'exécution (Node) manque, elle le télécharge,
puis elle installe le SDK d'appel aux fournisseurs (versions figées, une seule fois). Un message « Préparation des
outils de génération » s'affiche pendant ce temps, dans la discussion comme à l'écoute d'une voix.

**Avec le faux agent, sans rien payer.** Le scénario `generer` joue le parcours d'une image : il lit le projet, appelle
`fournisseurs_lire`, propose une image d'ouverture et la voie gratuite, puis appelle `generer` (« Bureau au lever du
soleil, lumière chaude », 16:9, raison « Plan d'ouverture »). Il écrit ensuite `scenes/16x9/index.html` : avec l'image
si elle est arrivée, sinon un titre seul sur fond uni, et il le dit.

1. Lancer l'app (build debug) :
   `CHAMP_FAUX_AGENT=generer bash ~/.claude/bin/gate.sh pnpm --filter ui tauri dev`.
2. Ouvrir un projet et écrire un message (n'importe lequel).
3. Une carte de coût apparaît : fournisseur, modèle, prix, raison. **Le faux agent ne remplace pas le fournisseur** : si
   la personne accepte, l'app appelle le vrai fournisseur, donc il faut une clé et la génération est payée. Pour
   essayer sans rien payer :
   - **Refuser la carte de coût.** Rien n'est appelé ni compté ; le faux agent écrit la composition sans image et le
     dit : c'est le chemin « faire sans ».
   - **Sans clé**, une carte « clé manquante » propose de saisir la clé ou de « Faire sans » : choisir « Faire sans »
     donne le même résultat.
   - **Écouter une voix avec l'offre gratuite de Google** : Marques › fiche de la marque › « Voix et ton », fournisseur
     Google, une voix, « Écouter ». Une clé Gemini créée dans Google AI Studio suffit. L'app annonce le prix du palier
     payant et le compte dans le budget ; l'écoute n'est facturée que si la clé n'est pas dans l'offre gratuite de
     Google. Une même écoute n'est faite qu'une fois (cache).
4. Voir l'image arriver coûte un vrai appel (accepter la carte, avec une vraie clé). Sans payer, les tests (`cargo test -p champ-libre
   --test outils_generer`) jouent ce même scénario avec un faux SDK et vérifient l'image, sa fiche, le journal et la
   composition, carte acceptée puis refusée.

**Avec un vrai agent et une vraie clé** (payant) :

1. Réglages › Fournisseurs et clés : choisir un fournisseur (fal, Google, OpenRouter), coller la clé. L'app la teste
   (requête gratuite) puis la range dans le coffre du système ; l'agent ne la voit jamais.
2. Réglages › Fournisseurs et clés, bloc « Budget du mois » : régler le plafond mensuel. Le menu « Budget » de l'en-tête
   du projet règle celui du projet et liste ses dernières générations. Un plafond dépassé
   bloque la génération ; la personne peut le relever ou continuer sans générer.
3. Demander à l'agent une image, une voix ou quelques secondes de vidéo. Il propose aussi la voie gratuite et donne une
   raison. Accepter la carte de coût : seule la génération acceptée est payée, au prix annoncé (arrondi vers le haut).
   Une carte d'avancement permet d'arrêter.
4. Le fichier arrive dans `<projet>/sources/genere/`, avec sa fiche `<nom>.fiche.json` (la demande et sa raison, fournisseur,
   modèle, devis, coût réel, date). Le journal du projet est `<projet>/.champ/couts.jsonl`, une ligne par génération (réussie, échouée ou
   annulée) ; le journal de l'app, `couts.jsonl` dans le dossier des réglages, garde toutes celles de la machine, y
   compris les écoutes de voix.
5. Ajouter un fournisseur : déposer un fichier `<nom>.toml` dans `<dossier de travail>/fournisseurs/` (format dans
   `crates/champ-providers/fournisseurs/README.md`), puis Réglages › Fournisseurs et clés › « Recharger ».

### Essayer « créer depuis un texte », la campagne et les templates à la main

Trois scénarios du faux agent jouent ces parcours sans vrai Claude. Chacun se lance de la même façon, en changeant
la valeur de `CHAMP_FAUX_AGENT` :

```
CHAMP_FAUX_AGENT=texte    bash ~/.claude/bin/gate.sh pnpm --filter ui tauri dev
CHAMP_FAUX_AGENT=campagne bash ~/.claude/bin/gate.sh pnpm --filter ui tauri dev
CHAMP_FAUX_AGENT=template bash ~/.claude/bin/gate.sh pnpm --filter ui tauri dev
```

Sur l'écran Projets, quatre points de départ se cliquent : « Partir d'une vidéo », « Partir d'une idée ou d'un texte »,
« Faire une campagne » et « Partir d'un template ». Chacun crée le projet, l'ouvre et suggère quoi écrire (le choix est
gardé dans `projet.json`, champ `depart`). Le faux agent ne lit pas ce qu'on lui écrit : n'importe quel message lance
le scénario.

**`texte` (« Partir d'une idée ou d'un texte »).**

1. Une carte de plan : le script en trois scènes, chacune avec sa durée, sa voix off et son visuel. Cocher ou
   décocher, puis valider. Le plan est aussi écrit dans `plan.md`.
2. Une carte « Quelle voix ? » : deux voix proposées (Algieba, Puck), avec un texte d'essai. Choisir une voix, en
   demander d'autres, ou ne rien choisir.
3. Si une voix est choisie, une carte de coût pour la voix off de la scène 1. **Elle appelle le vrai fournisseur si on
   l'accepte** : il faut une clé, et c'est payant.
4. L'agent écrit `scenes/16x9/index.html` (une scène par titre, avec la voix si elle est arrivée), affiche l'aperçu et
   dit ce qu'il a fait.

**`campagne` (« Faire une campagne »).**

1. Une carte de campagne : la vidéo d'annonce (16:9), sa version verticale (9:16), un carrousel 1:1 de trois
   diapositives et une image 1:1. Chaque pièce se coche ou se décoche.
2. Après validation, l'agent écrit `scenes/16x9/`, `scenes/9x16/`, `scenes/carrousel/` et `scenes/image/` (le
   scénario écrit les quatre, quelles que soient les pièces cochées), puis affiche l'aperçu. Le format 9:16 est ajouté à
   `projet.json` et la campagne est notée dans `plan.md`.
3. L'agent lance un seul rendu complet : vidéo 16:9, vidéo 9:16, image et carrousel. Il demande d'abord l'accord, sauf
   au niveau « fais et montre ». Dans l'export, le bloc « Toute la campagne » coche tous les formats d'un coup.
4. Les PNG arrivent dans `rendus/vN/` : `image.png` et `carrousel/01.png`, `02.png`, `03.png`, à côté des deux vidéos.
   Au premier rendu, l'app prépare Chrome et HyperFrames (voir plus haut).

**`template` (« Partir d'un template »).** Il faut d'abord un template :

1. Créer un projet, y copier l'exemple de rendu (`cp -r crates/champ-render/tests/exemple/scenes/. <projet>/scenes/`),
   puis « Enregistrer comme template » dans l'en-tête du projet : un dialogue demande le nom, la description et des
   notes ; valider.
2. Dans l'écran Templates, le template apparaît avec son aperçu. « Partir d'un template » sur l'écran Projets crée un
   projet depuis lui (`projet.json` garde le champ `template`).
3. Écrire un message : l'agent lit le template, réécrit le titre de `scenes/16x9/index.html`, affiche l'aperçu, dit ce
   qui ne rentre pas (le texte du faux agent est fixe : c'est un exemple), puis propose d'enregistrer le résultat
   comme template. Accepter ou refuser la carte.

**Ce qui demande une clé.** Seulement la génération : le storyboard (`generer_lot`, une image par scène) et la voix off
(`generer`). Le faux agent ne remplace pas le fournisseur. Pour ne rien payer, **refuser la carte de coût** ou choisir
« Faire sans » : l'agent compose sans images ni voix générées, et le dit. Tout le reste est gratuit : le script, la
campagne, les images et carrousels (`hyperframes snapshot`, en local) et les templates.

**Avec un vrai agent.** Même parcours, sans `CHAMP_FAUX_AGENT` : le point de départ est une indication, pas un
parcours imposé. L'agent suit les sections « Partir d'une idée ou d'un texte », « Faire une campagne » et « Partir
d'un template » de `AGENTS.md`. Il reste soumis à vos accords : plan, campagne, voix, coût et template passent
toujours par une carte.

Les tests jouent les mêmes scénarios : `node --test "crates/champ-agent/tests/faux-agent/*.test.mjs"` (le faux
agent seul) et `bash ~/.claude/bin/gate.sh cargo test -p champ-libre --test scenarios_campagne_template`
(avec le vrai serveur MCP ; le `rendre` de la campagne en est retiré).

### Essayer l'onboarding et le projet d'exemple à la main

```
bash ~/.claude/bin/gate.sh pnpm --filter ui tauri dev
```

**Relancer l'onboarding.** L'app le montre tant que `reglages.json` n'a ni `onboarding_termine: true`, ni
`dossier_travail` (`Reglages::onboarding_fait()` dans `crates/champ-core/src/reglages.rs` : une installation qui a déjà
un dossier de travail compte comme faite). Ferme l'app, puis supprime `reglages.json` dans le dossier de configuration
de l'app (identifiant `fr.champlibre.app`) :

- Linux : `~/.config/fr.champlibre.app/reglages.json` ;
- macOS : `~/Library/Application Support/fr.champlibre.app/reglages.json` ;
- Windows : `%APPDATA%\fr.champlibre.app\reglages.json`.

Supprimer le fichier remet aussi à zéro le dossier de travail, l'agent et le plafond mensuel ; pour ne garder que
ceux-là, retire seulement les lignes `onboarding_termine` et `dossier_travail`. Sous Linux, pour un essai qui ne
touche pas à tes réglages : `XDG_CONFIG_HOME=/tmp/champ-essai bash ~/.claude/bin/gate.sh pnpm --filter ui tauri dev`
(le dossier de configuration devient `/tmp/champ-essai/fr.champlibre.app/`). Le projet d'exemple est copié dans le
dossier de travail choisi : prends-en un jetable. Il n'existe pas de variable d'environnement dédiée à l'onboarding.

**Les 4 étapes.**

1. **Bienvenue** : « Commencer », avec le dossier de travail proposé et « changer ».
2. **Ton agent** : l'app cherche Claude Code, Codex et Gemini CLI ; « Continuer avec … » si l'agent est trouvé,
   sinon un guide d'installation et « Relancer la recherche ». Trois sorties : « Utiliser une clé API à la place »,
   « Explorer le projet d'exemple, sans agent » et « Passer cette étape ».
3. **Ta marque** (facultative) : une charte ou l'adresse d'un site, importés par l'agent comme dans l'écran Marques.
4. **Ta première vidéo** : une phrase, un des quatre points de départ, ou le projet d'exemple.

**La clé API de l'agent.** À l'étape 2, « Utiliser une clé API à la place » ouvre un champ « Clé API de Claude Code ».
La clé va dans le coffre du système (jamais dans un fichier) et n'est lue qu'au lancement de Claude Code, qui la reçoit
dans `ANTHROPIC_API_KEY`. Elle ne sert qu'à Claude Code, pas à Codex ni à Gemini CLI. « Retirer la clé rangée »
l'efface.

**Le projet d'exemple.** Il vient de `apps/desktop/src-tauri/exemple/` (une vidéo écrite, avec sa marque, son plan
et un rendu). « Explorer le projet d'exemple, sans agent » (étape 2) ou le point de départ de l'étape 4 le copie dans
`projets/Exemple/` du dossier de travail, une seule fois : s'il existe déjà, il n'est pas touché ; si le nom est pris
par autre chose, il s'appelle « Exemple 2 ». On peut y lire le plan, les scènes et le rendu sans agent.

**Les licences.** Réglages, onglet « Licences » : les composants tiers livrés avec l'app. Ces notices sont produites par `node scripts/notices.mjs` (voir plus bas).

**Mises à jour.** Un bandeau « Installer et relancer » apparaît après l'onboarding, jamais pendant un rendu, une
préparation d'outils ou une génération.

**Paquets et ressources embarquées.** Les paquets (macOS, Windows, Linux), la signature, les mises à jour et le
miroir FFmpeg sont décrits dans [`docs/publier.md`](docs/publier.md). En développement, on n'a pas besoin des
ressources embarquées : l'app installe HyperFrames et l'adaptateur de l'agent au premier usage, comme avant. Pour
les préparer à la main, comme le fait le workflow de release :

```
node apps/desktop/src-tauri/scripts/preparer-ressources.mjs
node scripts/notices.mjs
```

Le premier script écrit dans `apps/desktop/src-tauri/ressources/embarques/` (HyperFrames et son lecteur, adaptateurs
de Claude Code et de Codex), le second dans `ressources/THIRD-PARTY-NOTICES/`. **Compte environ 224 Mo sur disque**
(Linux x64) et un téléchargement npm : ne le fais que pour tester un paquet.

### Journal de la discussion

Chaque projet garde sa discussion dans `<projet>/.champ/discussion.jsonl`, une ligne JSON par entrée. La session
de l'agent, elle, repart neuve à chaque ouverture.
