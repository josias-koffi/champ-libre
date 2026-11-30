# Essai E3 : embarquer ou télécharger Node, Chrome, FFmpeg

> **Versions figées au lot L3 (28/11/2026)**, dans `crates/champ-render/src/pack/manifeste.toml`, avec SHA-256
> vérifiés au téléchargement. Elles remplacent celles mesurées ci-dessous :
>
> - **Node 24.22.3** (LTS « Krypton », et non 26.13.1) ;
> - **FFmpeg et ffprobe 9.0.2**, builds GPL v3 : BtbN pour Linux et Windows (tag figé `autobuild-2026-10-31-12-59`),
>   martin-riedl.de pour macOS. La même version partout règle le point « FFmpeg Linux en retard » ;
> - **Chrome headless shell 158.0.8127.88**, la version que `hyperframes` 0.9.104 fige, téléchargé chez Google.
>
> Le pack et HyperFrames 0.9.104 (installé avec le npm du pack) sont téléchargés **dès L3**, au premier usage ; le
> Node du pack sert aussi à l'agent (plus besoin d'installer Node). Le **miroir FFmpeg à nous est reporté au
> lot L8** : tant que les builds viennent des hébergeurs tiers, c'est à eux de fournir licence et source ; si on
> redistribue, on devra le faire. Un rendu réel Linux (essai 1 s, puis deux formats en brouillon) est testé par
> `crates/champ-render/tests/rendu_reel.rs`. Windows et macOS restent à valider.

*27/11/2026 · issue #3 · aucun code : mesures sur les archives officielles et sur les paquets npm*

## Verdict

**Ne pas tout embarquer.** Tout embarqué donne un installeur de **160 à 200 Mo** (compression xz, le meilleur
cas) ou **230 à 280 Mo** (gzip, ce que font les `.dmg` et les mises à jour `.tar.gz`), soit **660 à 780 Mo
sur le disque**. Et surtout, l'updater Tauri retélécharge **l'installeur entier** à chaque mise à jour : on
referait télécharger 230 à 280 Mo pour corriger une ligne.

**Recommandé : l'installeur ne contient que l'app Tauri, `hyperframes` et l'adaptateur ACP (environ 30 à 40 Mo).
Node, FFmpeg et Chrome sans interface sont téléchargés au premier lancement** dans un « pack d'exécution »
(dossier de données de l'app), aux versions figées et vérifiées par SHA-256, mis à jour séparément de l'updater.
Détail et variante hors ligne plus bas.

Trois faits qui pèsent dans la décision :

1. **Chrome est la moitié du poids** (206 à 286 Mo décompressé) et **n'est pas libre de redistribution sans
   doute** : le binaire de Chrome for Testing porte « Google Chrome. Copyright Google LLC. All rights reserved »
   et renvoie aux conditions de Chrome. Le télécharger depuis Google, comme le fait déjà HyperFrames lui-même, nous
   évite de le redistribuer.
2. **FFmpeg est en GPL v3 sur les quatre systèmes** (les quatre builds statiques mesurés contiennent
   `--enable-gpl` et x264/x265), et **HyperFrames appelle `libx264` par défaut**. Un build LGPL n'est pas un
   remplacement direct.
3. **L'ancien dépôt n'embarquait déjà pas Chrome** : il embarquait Node et FFmpeg, et HyperFrames téléchargeait
   Chrome (261 Mo) au premier rendu dans `~/.cache/hyperframes/chrome`.

## Ce que faisait l'ancien dépôt (lecture seule)

`apps/desktop/scripts/stage.mjs` + `electron-builder.config.mjs`, copiés à côté de l'app dans `resources/` :

| Élément | Taille mesurée (Linux) | Source |
|---|---|---|
| Node 24.16.0 officiel (node, npm, npx, avec SHA-256 vérifié) | 136 Mo | nodejs.org/dist |
| FFmpeg + ffprobe | 138 Mo | paquets npm `ffmpeg-static`, `ffprobe-static` |
| `runtime/` (cœur NestJS, `hyperframes` 33 Mo, `puppeteer-core`, OpenCode) | 408 Mo | `pnpm deploy --prod` |
| Web Next.js standalone | 39 Mo | |
| Electron lui-même | ~280 Mo | |
| **Installé** | **1 002 Mo** | `release/linux-unpacked` |
| **`.deb` / `.AppImage`** | **273 Mo / 347 Mo** | `release/` |

Chrome : absent. `PRODUCER_BROWSER_GPU_MODE=software` est posé dans `defaults.env`. Le cache de HyperFrames sur le
poste montre ce qu'il télécharge à la demande : `chrome` 261 Mo, mais aussi `whisper` 2,6 Go, `background-removal`
168 Mo, `optional` 215 Mo, `fonts` 15 Mo. **Ces derniers ne sont pas dans le périmètre de l'essai** (ils
relèvent de E4 pour la transcription) et ne doivent surtout pas être embarqués.

Avec Tauri, l'enveloppe de l'app tombe à une dizaine de Mo (webview du système, pas d'Electron) : **ce chiffre
est une hypothèse, non mesurée** (je n'ai pas construit d'installeur Tauri, par consigne).

## Tailles par composant et par système

Mesurées sur les archives officielles téléchargées le 27/11/2026. « Décompressé » = taille sur le disque des
fichiers utiles (binaire seul pour Node, sans npm ni en-têtes). « xz » et « gzip » = ce que donne la compression
de ces fichiers (`tar | xz -6`, `tar | gzip -6`), un ordre de grandeur de ce que produiront les installeurs
(`.dmg` zlib, `.deb` et AppImage xz/zstd, NSIS LZMA). Mo = 1 048 576 octets.

### Node.js 26.13.1 (LTS « Lithium »)

Archives : `https://nodejs.org/dist/v26.13.1/` (SHA-256 vérifiables dans `SHASUMS256.txt`).

| Système | Archive officielle | Binaire `node` | xz | gzip |
|---|---|---|---|---|
| Linux x64 | 32,5 Mo (`linux-x64.tar.xz`) | 143 Mo (112 Mo après `strip`) | 31 Mo | 47 Mo |
| macOS arm64 | 55,6 Mo (`darwin-arm64.tar.gz`) | 141 Mo | 27 Mo | 43 Mo |
| macOS x64 | 57,0 Mo (`darwin-x64.tar.gz`) | 144 Mo | 30 Mo | 44 Mo |
| Windows x64 | 39,3 Mo (`win-x64.zip`) | 96 Mo | 25 Mo | 37 Mo |

Le `node` Linux officiel n'est pas strippé : `strip -s` fait passer 143 à 112 Mo (mesuré, 32 Mo de gagnés).
L'archive complète (avec npm et en-têtes) fait 211 à 214 Mo décompressée ; on n'a besoin que du binaire.
Version à choisir : HyperFrames demande Node >= 22, l'ancien dépôt était en 24.16.0. Prendre la LTS en cours au
moment de la publication.

### Chrome sans interface (chrome-headless-shell) 158.0.8127.88

Source : `https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json`
(canal Stable), archives sur `storage.googleapis.com/chrome-for-testing-public/158.0.8127.88/<plateforme>/`.
**C'est exactement la version que `hyperframes` 0.9.104 fige** (`CHROME_VERSION = "158.0.8127.88"`).

| Système | Archive officielle | Décompressé | xz | gzip |
|---|---|---|---|---|
| Linux x64 (`linux64`) | 126,0 Mo | 283 Mo | 84 Mo | 115 Mo |
| macOS arm64 (`mac-arm64`) | 100,2 Mo | 206 Mo | 64 Mo | 94 Mo |
| macOS x64 (`mac-x64`) | 107,1 Mo | 211 Mo | 74 Mo | 100 Mo |
| Windows x64 (`win64`) | 122,0 Mo | 286 Mo | 89 Mo | 122 Mo |

Remarque : sur macOS 12, HyperFrames installe Chrome 150 (le 158 demande macOS 13 et plus).

### FFmpeg + ffprobe (statiques)

| Système | Source | Version | Archive officielle | Décompressé | xz | gzip |
|---|---|---|---|---|---|---|
| Linux x64 | johnvansickle.com, `ffmpeg-release-amd64-static.tar.xz` | 7.0.2 | 39,9 Mo | 153 Mo | 40 Mo | 56 Mo |
| macOS arm64 | ffmpeg.martin-riedl.de, `…/macos/arm64/1795207104_9.1/ffmpeg.zip` + `ffprobe.zip` | 9.1 | 54,5 Mo (2 zips) | 128 Mo | 37 Mo | 55 Mo |
| macOS x64 | ffmpeg.martin-riedl.de, `…/macos/amd64/1795212433_9.1/…` | 9.1 | 64,9 Mo (2 zips) | 182 Mo | 47 Mo | 65 Mo |
| Windows x64 | gyan.dev, `ffmpeg-release-essentials.zip` | 9.1 | 113,9 Mo (contient aussi ffplay) | 211 Mo (ffmpeg + ffprobe) | 57 Mo | 77 Mo |

Les écarts viennent des builds, pas du système : le build Linux est ancien (7.0.2), les autres sont en 9.1. BtbN
(`github.com/BtbN/FFmpeg-Builds`, taille mesurée par `curl -sI`, non téléchargé) : `win64-gpl.zip` 196 Mo,
`win64-lgpl.zip` 171 Mo, `linux64-lgpl.tar.xz` 56 Mo : plus lourds que gyan pour Windows.

### Paquets npm (mesurés par `npm install` dans le dossier tmp)

| Paquet | Version | Décompressé | xz | Remarque |
|---|---|---|---|---|
| `hyperframes` + 67 dépendances, `--omit=optional` | 0.9.104 | 84 Mo (28 Mo le paquet seul, 10 Mo `chromium-bidi`, 9 Mo `puppeteer-core`) | 11 Mo | Apache-2.0, Node >= 22 |
| + binaire `esbuild` de la plateforme | 0.28.x | +11 Mo par système | +3,5 Mo | **À garder** : `hyperframes` appelle `esbuild` (compilation de scripts de composition). C'est une dépendance optionnelle d'`esbuild`, donc `--omit=optional` la retire. |
| `sharp` (+ libvips, LGPL-3.0) | 0.35.x | +19 Mo | | Chargé à la demande par `import("sharp")` : **à ne pas embarquer**, hors du chemin de rendu. |
| `@agentclientprotocol/claude-agent-acp`, `--omit=optional` | 0.113.0 | 78 Mo | 5 Mo | Sans le Claude Code de 381 Mo (voir E2) |

`hyperframes` + `esbuild` + l'adaptateur : environ **173 Mo décompressés, 20 Mo en xz**, identiques sur tous les
systèmes sauf le binaire d'`esbuild`.

`hyperframes` lit ces variables, qui permettent de pointer les composants téléchargés : `HYPERFRAMES_FFMPEG_PATH`,
`HYPERFRAMES_FFPROBE_PATH`, `HYPERFRAMES_BROWSER_PATH` (alias `PRODUCER_HEADLESS_SHELL_PATH`),
`PRODUCER_BROWSER_GPU_MODE`.

## Totaux par scénario

Hypothèse de base : app Tauri ~10 Mo (non mesuré). Installeur = xz (meilleur cas) / gzip (cas `.dmg`, mise à jour
`.tar.gz`). Le disque est le même dans les trois scénarios une fois tout téléchargé.

- **A. Tout embarqué** : app + hyperframes + ACP + Node + FFmpeg + Chrome dans l'installeur.
- **B. Téléchargement au premier lancement** (recommandé) : installeur = app + hyperframes + ACP ; Node, FFmpeg
  et Chrome téléchargés.
- **C. Hybride** : installeur = A sans Chrome (Node et FFmpeg embarqués, Chrome téléchargé au premier rendu,
  comme l'ancien dépôt).

| Système | Disque, tout installé | A : installeur xz / gzip | B : installeur xz / gzip | B : téléchargé au 1er lancement | C : installeur xz / gzip | C : téléchargé au 1er rendu |
|---|---|---|---|---|---|---|
| Linux x64 | 764 Mo | 184 / 258 Mo | **29 / 40 Mo** | 198 Mo | 100 / 144 Mo | 126 Mo |
| macOS arm64 | 658 Mo | 158 / 232 Mo | **29 / 40 Mo** | 210 Mo | 94 / 138 Mo | 100 Mo |
| macOS x64 | 720 Mo | 180 / 249 Mo | **29 / 40 Mo** | 229 Mo | 106 / 150 Mo | 107 Mo |
| Windows x64 | 776 Mo | 200 / 277 Mo | **29 / 40 Mo** | 275 Mo | 111 / 154 Mo | 122 Mo |

« Téléchargé » = somme des archives officielles de Node, FFmpeg et Chrome (le pack d'exécution sur mesure, ne
gardant que les binaires en xz, ferait 135 à 180 Mo). Les 29 Mo de B comptent ~14 Mo pour `hyperframes`, ~5 Mo
pour l'adaptateur, ~10 Mo pour l'app.

Comparaison : l'ancien Studio Electron faisait 273 Mo (`.deb`) et 1 002 Mo installé. Dans le scénario A, Champ
Libre serait à peu près au même poids installé, avec un installeur plus léger (pas d'Electron).

## Mise à jour : l'impact sur l'updater Tauri

Documentation officielle du module (v2.tauri.app/plugin/updater) : avec `createUpdaterArtifacts`, l'artefact
de mise à jour est **l'installeur lui-même** (`.msi` ou `.exe`, `.AppImage`, `.app.tar.gz`) avec sa signature. Je n'ai
trouvé aucun mécanisme de mise à jour différentielle. Chaque mise à jour retélécharge donc tout l'artefact :

| Scénario | Taille d'une mise à jour (même pour une retouche) | Fréquence où les gros composants changent vraiment |
|---|---|---|
| A | 160 à 280 Mo | Rarement (Chrome tous les 4 à 6 semaines, au gré de HyperFrames) |
| C | 95 à 155 Mo | Node/FFmpeg rarement |
| B | **30 à 40 Mo** | Le pack se retélécharge seulement quand le manifeste change de version (Chrome 100 à 126 Mo) |

Autre conséquence pour A et C : sur GitHub Releases (source des mises à jour), chaque version publie 3 à 4
artefacts de 160 à 280 Mo, soit environ 1 Go par release. Sous la limite de 2 Go par fichier, mais lourd pour
la CI et pour le stockage.

## Alternatives évaluées

| Alternative | Verdict |
|---|---|
| **Node remplacé par un binaire unique** (`bun build --compile`, Node SEA) | **Non.** Un exécutable SEA est une copie de `node` (même poids, 96 à 143 Mo). `bun compile` serait de poids comparable (non mesuré) et rien ne garantit que `puppeteer-core`, `esbuild` (binaire natif) et les imports dynamiques de `hyperframes` s'y comportent. De plus, l'agent et ses commandes (`npm`, `npx`) ont besoin d'un vrai Node. On gagne quelques dizaines de Mo au prix d'un support non officiel. |
| **Strip du Node Linux** | **Oui**, gratuit : -32 Mo mesurés. À vérifier sous macOS et Windows (non testé). |
| **Utiliser le Chrome de la personne** | **Repli, pas la voie normale.** `hyperframes` accepte `HYPERFRAMES_BROWSER_PATH` et dit que « n'importe quel Chrome convient pour la capture par copie d'écran », mais le `chrome-headless-shell` est le chemin « optimisé » et la version est figée : un Chrome trop récent peut planter (cas documenté dans le code pour macOS). Les rendus seraient moins reproductibles. À proposer quand le téléchargement est bloqué. La webview de Tauri (WebKit, WebView2) ne convient pas : il faut un Chrome pilotable. |
| **FFmpeg réduit (build LGPL minimal)** | **Pas maintenant.** Gain probable important (un build sur mesure ferait sans doute 10 à 20 Mo par binaire, **non mesuré**), mais : (1) HyperFrames code en dur `libx264` (et `libx265`, `libvpx-vp9`), absents d'un build LGPL ; (2) il faudrait des encodeurs matériels (VideoToolbox sur Mac, NVENC/Media Foundation sous Windows) ou OpenH264, donc un rendu différent selon la machine ; (3) il faudrait construire et maintenir 4 builds dans la CI. À reprendre si un jour on vend avec FFmpeg embarqué. |
| **Sidecars Tauri (`externalBin`)** | **Utile seulement pour A et C.** Doc : le binaire doit exister dans le dossier indiqué avec le suffixe du triplet cible (`ffmpeg-x86_64-unknown-linux-gnu`…) et se lance par `Command::sidecar`. Pour Node (un dossier avec ses bibliothèques) et pour Chrome (des dizaines de fichiers), `bundle.resources` est plus adapté. Dans B, on lance les binaires téléchargés par chemin absolu avec la crate `process` du cœur Rust, sans passer par les sidecars. |
| **Un seul installeur macOS universel** | **Non.** Il doublerait les binaires. Un `.dmg` arm64 et un `.dmg` x64, comme prévu. |

## Recommandation argumentée

**Scénario B, avec un pack d'exécution géré par Champ**, pour ces raisons :

1. **Mises à jour légères.** L'updater Tauri ne fait pas de différentiel : seul B garde les mises à jour de l'app à
   30 à 40 Mo. HyperFrames sort des versions souvent (0.9.104 aujourd'hui) et l'app suivra.
2. **Pas de redistribution de Chrome ni de FFmpeg par nous.** Voir les licences : on évite l'embarquement d'un
   binaire Chrome de marque Google et d'un FFmpeg GPL.
3. **Signature et notarisation macOS plus simples.** Tout binaire embarqué dans le `.app` doit être signé avec
   notre identité et notarisé (Chrome, FFmpeg, Node, `esbuild`) : un `.app` de 600 Mo à envoyer à Apple à chaque
   build. Les fichiers téléchargés par l'app elle-même ne passent pas par ce circuit, et n'ont pas l'attribut de
   quarantaine d'un téléchargement par navigateur. **Point à confirmer au lot L1** sur un vrai Mac (non testé ici).
4. **Le réseau est déjà requis.** L'agent Claude Code a besoin d'Internet : un premier lancement sans réseau n'a
   pas de valeur.
5. **L'ancien dépôt donne le précédent** : Chrome était déjà téléchargé au premier rendu.

Mise en œuvre :

- **Embarqués** (`bundle.resources`) : `hyperframes` (avec `esbuild` de la plateforme) et l'adaptateur ACP,
  installés au build avec `npm install --omit=optional` puis `esbuild` seul. Ils sont testés ensemble avec
  l'app par la CI.
- **Pack d'exécution** : un manifeste dans l'app liste, par système, URL, version et SHA-256 de Node, FFmpeg,
  ffprobe, Chrome (version lue dans `hyperframes`, car il la fige). Téléchargement dans le dossier de données de
  l'app, avec reprise, barre de progression, vérification, puis lancement par chemin absolu et variables
  `HYPERFRAMES_*`. **Ordre : Node d'abord** (l'agent peut démarrer, 25 à 57 Mo), puis FFmpeg, **Chrome en
  dernier** ou au premier rendu (100 à 126 Mo).
- **Sources** : Node depuis nodejs.org, Chrome depuis Google (stockage officiel Chrome for Testing), FFmpeg depuis
  un hébergeur tiers (johnvansickle, gyan, martin-riedl) ou, mieux pour la durée, **notre propre dépôt de
  releases** avec la source correspondante (voir les licences). Un hébergeur tiers peut changer d'adresse ou disparaître :
  prévoir un miroir.
- **Variante hors ligne** : publier en plus, depuis la même CI, un « installeur complet » (scénario A) pour les
  postes derrière un pare-feu d'entreprise. Il n'est pas utilisé par l'updater.
- **Repli** : si le téléchargement échoue, proposer le Chrome ou le FFmpeg déjà présents sur la machine
  (`HYPERFRAMES_BROWSER_PATH`, `HYPERFRAMES_FFMPEG_PATH`).

**Si on préfère un premier lancement qui marche tout de suite :** le scénario C est la seconde meilleure option
(100 à 111 Mo en xz, mises à jour de 95 à 155 Mo). Il ne retire pas le problème de FFmpeg GPL embarqué.

## Licences (à faire valider ; ce n'est pas un avis juridique)

| Composant | Licence | Ce que ça implique pour Champ (AGPL) |
|---|---|---|
| **FFmpeg** (les 4 builds mesurés) | **GPL v3** : chaque binaire contient `--enable-gpl --enable-version3` et x264/x265 (vérifié par `ffmpeg -version` sous Linux et par les chaînes de configuration des binaires macOS et Windows) | Lancé comme un **programme séparé** (pas de liaison), il ne rend pas Champ dérivé de FFmpeg. La GPL v3 et l'AGPL v3 sont compatibles. **Si on le redistribue** (embarqué, ou depuis nos releases), on doit fournir le texte de la licence et la source correspondante ou une offre écrite. Si la personne le télécharge directement chez l'hébergeur tiers, c'est à lui de le faire. H.264 et H.265 portent en plus des brevets (pools de licence) indépendants du droit d'auteur : à examiner avant de **vendre**. |
| FFmpeg LGPL (BtbN lgpl, build sur mesure) | LGPL v2.1+ | Sans x264 ni x265. HyperFrames appelle `libx264` : ne marche pas sans changer ses réglages (voir alternatives). |
| **Chrome for Testing** (`chrome-headless-shell`) | Le fichier `ABOUT` : « Google Chrome. Copyright 2026 Google LLC. All rights reserved… See the Terms of Service at chrome://terms ». Le `LICENSE.headless_shell` (36 000 lignes) rassemble les licences de Chromium et des composants tiers (BSD pour Chromium). | **Le droit de redistribuer un Chrome de marque n'est pas établi.** Le code Chromium est sous licence BSD, mais ce binaire est un build de Chrome. Ne pas l'embarquer ni le republier sur nos releases : le télécharger depuis Google, comme HyperFrames. Si on devait l'embarquer, demander à Google ou utiliser un build Chromium non marqué (non évalué). Dans tous les cas, joindre le fichier `LICENSE.headless_shell`. |
| **Node.js** | MIT + notices tierces (fichier `LICENSE` de 156 Ko dans l'archive) | Redistribuable, joindre `LICENSE`. |
| `hyperframes`, adaptateur ACP | Apache-2.0 | Compatible AGPL. Joindre les notices. |
| Dépendances npm (scan de 183 `package.json`, `license`) | MIT 146, ISC 14, Apache-2.0 13, BSD 6, CC0 1, Unlicense 1 | Rien de gênant. Exceptions : `sharp-libvips` (LGPL-3.0, non embarqué, voir plus haut) et le **SDK `@anthropic-ai/claude-agent-sdk`** (« SEE LICENSE IN README » : Conditions commerciales d'Anthropic), qui est une dépendance de l'adaptateur. À rapprocher du point ouvert de E2 sur les conditions d'Anthropic. |

Obligations pratiques, quel que soit le scénario : un écran « Licences » dans l'app et un dossier
`THIRD-PARTY-NOTICES` dans l'installeur (Node, `hyperframes`, ses dépendances), une page de source pour FFmpeg
si on l'héberge.

## Ce qui reste à vérifier

- **Taille réelle de l'enveloppe Tauri** (10 Mo supposés) et des installeurs finaux : à mesurer au lot L1 en CI sur
  les trois systèmes.
- **Gatekeeper et SmartScreen** pour les binaires téléchargés par l'app (non testé : pas de Mac ni de Windows ici).
  Les builds Node et FFmpeg macOS d'origine sont-ils signés ou ad hoc ? Test sur un Mac vierge.
- **Rendu complet sur Windows et macOS** avec les composants du pack : seul l'enchaînement Linux est connu.
  Rien n'a été exécuté ici (consigne : pas de rendu, pas de build).
- **Version de FFmpeg Linux** (7.0.2, la release de johnvansickle) en retard sur les 9.1 de macOS et Windows : un
  rendu peut différer. Épingler la même version partout, par exemple avec les builds BtbN GPL (non évalués en taille
  décompressée).
- **Linux arm64 et Windows arm64** : hors périmètre demandé, non mesurés. Chrome for Testing publie `linux-arm64`
  mais pas de build Windows arm64 de `chrome-headless-shell`.
- Un Node strippé sous macOS et Windows, et un éventuel `bun compile` : non testés.
- **Taille mesurée des ressources embarquées (2026-11-30, lot L8)** : sous Linux x64, **224 Mo décompressés**
  (HyperFrames, son lecteur et esbuild : 128 Mo ; adaptateur de Claude Code : 78 Mo ; adaptateur de Codex : 18 Mo).
  C'est plus que les 173 Mo estimés. Mesure faite avec `apps/desktop/src-tauri/scripts/preparer-ressources.mjs` ; macOS
  et Windows non mesurés.

## Reproduire

```bash
# Chrome : liste des archives et version stable
curl -s https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json
# Node : https://nodejs.org/dist/v26.13.1/ (SHASUMS256.txt)
# paquets npm
mkdir t && cd t && echo '{"private":true}' > package.json
npm install hyperframes@0.9.104 --omit=optional --ignore-scripts && du -sm node_modules
npm install @agentclientprotocol/claude-agent-acp@0.113.0 --omit=optional --ignore-scripts
# taille d'une archive sans la télécharger
curl -sIL <url> | grep -i content-length
```
