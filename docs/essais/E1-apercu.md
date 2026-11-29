# Essai E1 : lire une composition HyperFrames dans la vue web Tauri 2

> **Décision du lot L3 (28/11/2026) : HTTP local sur les trois systèmes.** Le verdict ci-dessous gardait `champ://`
> pour macOS et Windows, « à confirmer en CI ». On ne le fait pas : l'aperçu passe **partout** par le serveur HTTP
> local à jeton (`127.0.0.1:<port>/<jeton>/…`), page hôte et lecteur compris, sans `champ://`. Raisons : un seul
> chemin à tester et à déboguer au lieu de deux ; le lecteur `<hyperframes-player>` a besoin que la page et
> l'iframe de la composition aient la même origine, ce que la fenêtre de l'app ne donne pas ; et le serveur est
> déjà là pour les médias (Range, vidéos de plusieurs Go lues en flux). La page hôte est servie par ce serveur et
> pilotée par `postMessage`. GSAP, que les compositions chargent depuis le CDN, est réécrit à la volée vers la copie
> locale embarquée par HyperFrames : l'aperçu marche hors ligne. Voir `docs/ARCHITECTURE.md` §2.6.

*27/11/2026 · issue #1 · code : [`spikes/e1-apercu/`](../../spikes/e1-apercu/)*

## Verdict

**Sous Linux, `champ://` ne peut pas servir la vidéo directement : WebKitGTK refuse le schéma.** Tout le reste fonctionne.

- Le protocole `champ://` (avec Range, 206) sert très bien la page, la composition HyperFrames, le lecteur et les scripts.
  Une balise `<video src="champ://…">` échoue, en MP4/H.264 comme en WebM/VP9, avec `MediaError` code 4.
- La cause est dans WebKitGTK, pas dans notre code : sa couche GStreamer applique une liste de schémas autorisés pour les médias
  (`isProtocolAllowed: Requested protocol: champ (allowed: no)`), et la requête est rejetée avant tout appel à notre protocole.
  Les 206 et les en-têtes n'y changent rien (testé aussi en 200 sans Range).
- **Parade : le même contenu servi en HTTP sur `127.0.0.1` (jeton dans le chemin) sous Linux.** Témoin mesuré : H.264 et VP9 passent,
  le seek est immédiat, la composition et le lecteur HyperFrames fonctionnent à l'identique. `champ://` reste le choix sur macOS et
  Windows, à confirmer en CI (voir plus bas).

## Mesures (Linux, WebKitGTK 2.52.6, GStreamer 1.24.2, sous Xvfb)

Temps en ms ; « seek » = délai jusqu'à l'événement `seeked`. Données brutes :
`resultats-linux-champ.json` (page servie par `champ://`) et `resultats-linux-temoin-http.json` (même page servie en HTTP).

| Lecture | `champ://` direct | HTTP `127.0.0.1` (témoin) | `champ://` puis `blob:` |
|---|---|---|---|
| MP4 H.264 1080p, 20 s | **erreur 4** | `canplay` 378 ; seek 5 s : 15, 15 s : 29 ; 60 images en 2 s, 0 perdue | non testé |
| MP4 H.264 proxy 540p | **erreur 4** | `canplay` 115 ; seek 5 s : 13, 15 s : 6 ; 60 images, 0 perdue | `canplay` 174 ; seek 5 s : 17, 15 s : 9 ; 60 images, 0 perdue |
| WebM VP9 proxy 540p | **erreur 4** | `canplay` 134 ; seek 5 s : 13, 15 s : 6 ; 59 images, 0 perdue | `canplay` 123 ; seek 5 s : 8, 15 s : 9 |
| Variante `champ://` en 200 plein, sans Range | erreur 4 (MP4 et WebM) | n/a | n/a |
| Composition HyperFrames (lecteur `<hyperframes-player>`) | page, scripts et lecteur chargés (`ready`, durée 20 s, 960×540, iframe accessible), **vidéo interne en erreur 4** | seek 5 s / 15 s / 3 s : 130 / 112 / 109 (vidéo interne positionnée et prête, 0 erreur) ; lecture 2 s : +1,99 s | non testé |

Codecs déclarés par `canPlayType` (identiques en `champ://` et en HTTP) :

| Type | Réponse |
|---|---|
| H.264 (`avc1.42E01E`, `avc1.640028`, avec AAC) | probably |
| HEVC (`hvc1`) | probably (non lu ; dépend du décodeur libav) |
| VP8, VP9, VP9 + Opus | probably |
| AV1 (MP4 et WebM) | non |
| AAC, Opus, Vorbis, MP3 | probably, probably, probably, maybe |

Côté protocole `champ://`, les requêtes Range sont bien reçues et servies en 206 (`bytes=0-0`, `bytes=0-1445`) : elles viennent
de la couche de chargement de WebKit, qui s'arrête ensuite. 0 réponse 404. L'IPC de la page `champ://` vers la commande Tauri
`enregistrer_resultats` fonctionne (capacité `remote` sur `champ://localhost/*`), puis l'app se ferme seule.

**Limites de l'essai.** (1) Intégration du lecteur HyperFrames réelle (paquet `@hyperframes/player` 0.9.104 + runtime), mais la
composition est minimale : une vidéo, un titre et une barre animés en GSAP. La largeur de la barre lue en test (933 px à 5 s,
alors que la valeur attendue est environ 186 px) ne suit pas la courbe prévue : l'animation CSS/GSAP n'est **pas** validée ici,
seul le positionnement de la vidéo l'est. À reprendre au lot L3 avec un vrai bloc HyperFrames. (2) Pas de GPU ni DRI3 sous
Xvfb : la fluidité (0 image perdue) est mesurée en rendu logiciel, sur un poste chargé ; à refaire sur un vrai affichage. (3) Le
parade « serveur local » est mesuré avec un petit serveur Node équivalent (`test/serveur-http.mjs`), pas avec un serveur Rust
dans le cœur ; le comportement côté WebKit est le même, l'implémentation Rust reste à écrire.

## Parades pour Linux

| Option | Verdict |
|---|---|
| **Serveur HTTP local `127.0.0.1:<port aléatoire>/<jeton>/…`** servant les mêmes fichiers (Range inclus) | **Retenue.** Marche sans changer les compositions (chemins relatifs), seek instantané, une seule implémentation du serveur de fichiers (la fonction Rust de l'essai se réutilise telle quelle derrière hyper/axum ou tiny_http). Sous Linux seulement ; macOS et Windows gardent `champ://` si la CI le confirme. Le jeton empêche un autre processus ou une page web d'y lire le projet. |
| `blob:` après `fetch("champ://…")` | Fonctionne (mesuré), mais le fichier entier passe en mémoire de la vue : correct pour un proxy 540p de quelques Mo, à éviter pour de longues vidéos. Secours, pas règle. |
| Proxy WebM/VP9 au lieu de H.264 | **Inutile** pour contourner le problème (le blocage est celui du schéma, pas du codec) : H.264 et VP9 passent tous deux en HTTP. VP9 reste utile si GStreamer n'a pas de décodeur H.264 (voir ci-dessous) : il ne dépend que de `gst-plugins-good`. |
| `asset://` de Tauri | Même mécanisme de schéma personnalisé, donc très probablement le même refus : non testé. |

## Paquets GStreamer

Installés sur ce poste (Ubuntu 24.04) : `gstreamer1.0-plugins-base`, `-plugins-good`, `-plugins-ugly` 1.24.x, `gstreamer1.0-libav`
1.24.1, `-gl`, `-x`, `-alsa`, `-pipewire`, `-vaapi`, `-tools`, plus la bibliothèque `libgstreamer-plugins-bad1.0-0` (mais **pas** le
paquet `gstreamer1.0-plugins-bad` : `h264parse` est absent).

| Besoin | Paquet | Constat |
|---|---|---|
| Conteneurs MP4/MOV et WebM/Matroska, VP8/VP9 | `gstreamer1.0-plugins-good` | **Dépendance dure** de `libwebkit2gtk-4.1-0` : toujours là. |
| Opus, Vorbis, lecture de base | `gstreamer1.0-plugins-base` | Dépendance dure. |
| **Décodeur H.264 et AAC** (`avdec_h264`, `avdec_aac`) | `gstreamer1.0-libav` | **Requis pour le MP4/H.264**, et seulement *suggéré* par WebKitGTK : il faut le déclarer. Mesuré : H.264 et AAC passent avec libav, sans `plugins-bad`. |
| `h264parse`, encodeur WebVTT | `gstreamer1.0-plugins-bad` | Non nécessaire pour la lecture simple (message WebKit : « sous-titres dégradés »). Utile par précaution pour MSE/HLS et certains MP4 ; à tester sur une machine sans lui avant de trancher. |
| Accélération et rendu GL | `gstreamer1.0-gl`, `libgl1-mesa-dri` | Recommandés par WebKitGTK. |
| AV1 | (absent ici) | `canPlayType` répond « non » : ne pas proposer d'AV1 en aperçu. |

**Dépendances du paquet `.deb`** : `libwebkit2gtk-4.1-0`, `libgtk-3-0`, `gstreamer1.0-plugins-good`, `gstreamer1.0-libav` (ajouter
ces deux dernières dans `bundle.linux.deb.depends` de `tauri.conf.json`), `Recommends: gstreamer1.0-plugins-bad, gstreamer1.0-gl`.
**AppImage** : l'AppImage Tauri embarque WebKitGTK et ses plugins GStreamer ; à vérifier au lot L1 que `gst-libav` y figure (c'est
le point qui casse le plus souvent la lecture H.264 sur les distributions minimales). Toujours garder un **proxy VP9/WebM** comme
second candidat et choisir le format au démarrage par `canPlayType`.

Build : `libwebkit2gtk-4.1-dev` et `libsoup-3.0-dev`, déjà présents sur ce poste ; aucune dépendance manquante n'a bloqué l'essai.

## macOS et Windows : ce qu'on sait, ce qu'il faut confirmer en CI

Non testé ici (Linux uniquement). Ce qui est établi, et sa source :

- **URL du protocole** : `champ://localhost/…` sous macOS, iOS et Linux ; `http://champ.localhost/…` sous Windows et Android
  (`https` avec `use_https_scheme`). Source : documentation de `register_asynchronous_uri_scheme_protocol` dans la crate `tauri`
  2.12.7 (`src/app.rs`), lue pendant l'essai. Le code de l'essai gère déjà les deux formes.
- **Windows (WebView2)** : le protocole est exposé en `http://champ.localhost`, donc un schéma HTTP ordinaire pour le moteur
  Chromium ; la lecture H.264/AAC est assurée par Edge/WebView2 (non vérifié ici : à citer depuis la documentation Microsoft
  WebView2 avant de s'y fier). Risque faible ; à confirmer : seek par Range, et HEVC (dépend du système).
- **macOS (WKWebView)** : les schémas personnalisés passent par `WKURLSchemeHandler` ; le lecteur média natif (AVFoundation)
  fait des requêtes Range et **exige des réponses 206 correctes** (`Content-Range`, `Content-Length`), ce que notre protocole
  fournit déjà. Des retours de la communauté Tauri signalent des échecs de lecture vidéo sur schéma personnalisé quand le
  Range est mal géré ; je n'ai pas vérifié ces tickets dans cette session, donc pas de référence précise ici.
- **À confirmer en CI (3 systèmes), avec ce même essai** : `canplay` et seek à 5 s / 15 s en `champ://` direct ; H.264 d'abord,
  puis VP9/WebM ; composition HyperFrames dans le lecteur (iframe de même origine, vidéo interne). Le JSON de sortie est le
  même ; il suffit de lancer l'app sous Xvfb (Linux), sur un runner macOS et sur un runner Windows, et de comparer à
  `resultats-linux-*.json`. Sous Windows, vérifier aussi la commande IPC depuis la page `http://champ.localhost`.

## Décisions et suite

1. **Aperçu** : un serveur de fichiers local est nécessaire sous Linux ; le concevoir dès le départ comme **l'unique serveur de
   médias de l'aperçu** (`champ://` en façade sur macOS/Windows, HTTP local sous Linux, même code de service de fichiers avec Range).
2. À écrire dans `ARCHITECTURE.md` §2.6 (non modifié ici) : le « À vérifier » sur WebKitGTK est tranché (le blocage vient du schéma,
   pas des codecs) ; les paquets `gstreamer1.0-libav` et `-plugins-good` sont des dépendances du paquet Linux.
3. Les proxys d'aperçu : H.264 540p par défaut, VP9/WebM en secours si `canPlayType` refuse H.264.
4. Licences à vérifier avant d'embarquer : `@hyperframes/player` et le runtime (copies npm dans `www/vendor/` pour l'essai),
   GSAP (licence « no charge » de gsap.com).

## Reproduire

```bash
cd spikes/e1-apercu
bash ~/.claude/bin/gate.sh cargo build -j 2          # 2 min 20 s, 2,9 Go de cible
E1_OUT=resultats.json xvfb-run -a ./target/debug/e1-apercu        # champ:// ; l'app se ferme seule
node test/serveur-http.mjs 8099 &                    # témoin : même page en HTTP
E1_URL=http://127.0.0.1:8099/index.html E1_OUT=/tmp/app.json xvfb-run -a ./target/debug/e1-apercu
GST_DEBUG="3,webkit*:7" WEBKIT_DEBUG=Media ...       # pour voir « isProtocolAllowed: champ (allowed: no) »
```
