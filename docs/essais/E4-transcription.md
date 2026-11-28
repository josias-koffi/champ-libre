# Essai E4 : transcrire en local avec whisper.cpp (`whisper-rs`)

*27/11/2026 · issue #4 · code : [`spikes/e4-transcription/`](../../spikes/e4-transcription/)*

## Verdict

**Ça marche sans carte graphique, mais seuls les petits modèles tiennent sur un ordinateur modeste.**
`whisper-rs` 0.16.0 (whisper.cpp embarqué dans `whisper-rs-sys` 0.15.0) compile du premier coup et sort
des segments et des horodatages par mot.

- **Par défaut : `small-q5_1`** (182 Mo). Sur 2 cœurs physiques (4 threads), il transcrit en **0,46 fois la
  durée** : environ **28 min pour 1 h** de vidéo. `base` (142 Mo, 11 min pour 1 h) reste le repli pour les machines très lentes.
- **En option : `medium-q5_0`** (515 Mo), plus juste, mais **1,2 fois la durée** sur ce poste (environ 72 min pour 1 h).
  `large-v3-turbo-q5_0` n'apporte rien ici : encore plus lent (1,6 fois) pour une qualité proche de `small-q5_1`.
- **Les horodatages par mot sont exploitables pour des sous-titres**, à condition de **regrouper les mots nous-mêmes**
  en lignes de 1,5 à 6 s : les segments bruts de whisper font 6 s en moyenne et jusqu'à 14 s.

## Poste de mesure

AMD Ryzen 5 PRO 7540U, 6 cœurs / 12 threads, AVX2 et AVX-512, GPU non utilisé (`use_gpu(false)`), 30 Go de RAM.
Les mesures passent par `gate.sh` : **4 cœurs logiques = 2 cœurs physiques avec SMT**, priorité basse (`nice 19`), à côté
d'autres sessions (18 Go déjà utilisés, swap à 70 %). C'est donc un cas **pessimiste** : un portable de bureau
avec 4 cœurs physiques irait plus vite. Le « modeste » visé ici correspond à du 2 cœurs / 4 threads.

## Résultats

Audio : 5 min d'un enregistrement Teams réel en français (réunion de formation, plusieurs voix, qualité visio),
converti par `ffmpeg -ac 1 -ar 16000`. Décodage glouton (`Greedy best_of 1`), langue forcée `fr`, 4 threads,
jetons horodatés. Un seul passage par modèle.

| Modèle | Taille | Temps pour 5 min | RTF | Estimation pour 1 h | Mémoire max | Qualité (extrait de 30 s) |
|---|---|---|---|---|---|---|
| `base` | 142 Mo | 54 s | 0,18 | **11 min** | 473 Mo | Moyenne : plusieurs mots faux ou inventés, phrases déformées |
| `small-q5_1` | 182 Mo | 138 s | 0,46 | **28 min** | 632 Mo | Correcte : sens compris, quelques mots faux |
| `small` (f16) | 466 Mo | 163 s | 0,54 | **33 min** | 923 Mo | **Échec** : boucle d'hallucination (voir plus bas) |
| `medium-q5_0` | 515 Mo | 362 s | 1,21 | **72 min** | 1,17 Go | Bonne : la plus fidèle des cinq |
| `large-v3-turbo-q5_0` | 548 Mo | 486 s | 1,62 | **97 min** | 1,12 Go | Correcte, proche de `small-q5_1` |

Le chargement du modèle prend 0,2 à 0,7 s. L'estimation pour 1 h est une règle de trois : à vérifier sur une
heure entière (chauffe du processeur, mémoire). Aucun dépassement du plafond (pas de 137).

### Qualité : ce qui a été relu, et ses limites

Je n'ai **pas de transcription de référence** et je n'ai pas écouté l'audio : j'ai relu l'extrait de 30 s
(de 1:00 à 1:30) et comparé les cinq sorties entre elles. `medium-q5_0` sert de repère, elle est la plus cohérente.
Erreurs visibles (extraits très courts, anonymisés) :

- `base` : « dans mon objectif **en tant que ici** », un mot inventé à la place d'un nom propre, « deux **têtes** différents » ;
- `small-q5_1` : début de phrase déformé (« **en dedans ici**, c'est de digitaliser… »), un mot inventé, « **Dans la table**, il y a… » ;
- `medium-q5_0` : ouverture propre, une seule fin de phrase douteuse (« **créatives, collectives, etc.** ») ;
- `large-v3-turbo-q5_0` : mêmes mots mal compris que `small-q5_1` pour le nom propre, mais ponctuation et nombres (« cinq ») plus propres.

Mesures automatiques sur les 5 min :

| Modèle | Segments | Segment moyen | Mots à probabilité < 0,3 | Segments répétés |
|---|---|---|---|---|
| `base` | 83 | 3,6 s | 67 | 0 |
| `small-q5_1` | 49 | 6,1 s | 31 | 0 |
| `small` | 139 | 2,1 s | 13 | **83** |
| `medium-q5_0` | 51 | 5,9 s | 11 | 0 |
| `large-v3-turbo-q5_0` | 225 | 1,3 s | 3 | 14 (« Donc, », « Oui, ») |

**Boucle d'hallucination.** `small` en f16 répète « Je suis en train de vous déranger. » **84 fois entre 0:56 et 3:17**,
puis repart normalement. C'est le défaut connu de whisper en décodage glouton sur un passage bruité. La version
quantifiée n'a pas bouclé sur le même audio : c'est de la chance, pas une garantie. Il faut des garde-fous :
filtre de voix (la crate expose `whisper_vad.rs`), seuil de non-parole, repli de température, découpe en morceaux
sans contexte (`set_no_context(true)`) pour qu'une boucle reste locale, détection des segments identiques répétés.
**Non essayé ici** : à traiter au lot qui écrira `champ-transcribe`.

## Horodatages pour les sous-titres

`set_token_timestamps(true)` donne un début et une fin par jeton, en centisecondes (`token_data().t0/t1`). Les jetons
sont regroupés en mots (un mot commence par une espace) dans `src/main.rs`.

- **Ordre cohérent** : zéro mot qui revient en arrière sur les cinq sorties.
- **Précision par mot** : les mots s'enchaînent presque sans trou (la fin d'un mot est le début du suivant), ce sont donc
  des estimations lissées, pas un alignement forcé. Sur l'extrait relu, les débuts de mots paraissent plausibles, mais
  **l'erreur n'a pas été mesurée contre une référence**.
- **Défauts** : mots de durée nulle (`medium-q5_0` 16 sur 724, `base` 37 sur 743, `small` f16 99 sur 1023) et 1 à 3 %
  de mots de plus de 1,5 s (une pause absorbée par le mot précédent).
- **Segments bruts trop longs** pour des sous-titres (jusqu'à 14 s). Regrouper à partir des mots : 42 caractères par
  ligne, 2 lignes, 1,5 à 6 s, coupure sur la ponctuation et sur les pauses de plus de 0,4 s. Donner aux mots de durée
  nulle le temps du mot voisin.

Si la précision au mot devient une exigence (animation mot à mot), l'option `dtw_parameters` existe dans
`WhisperContextParameters` (alignement par attention, désactivé avec `flash_attn`) : non essayée.

## Mac et Windows

Ce qui est connu, **lu dans les sources de la version essayée** (pas mesuré : ni Mac ni Windows sous la main) :

- **Mac** : `whisper-rs` 0.16.0 a les fonctionnalités `metal` et `coreml` (son `Cargo.toml`). Dans le whisper.cpp
  embarqué, `ggml/CMakeLists.txt` active Metal et le BLAS d'Apple par défaut sur Apple (`GGML_METAL_DEFAULT ON`). Sur
  Apple Silicon, le GPU devrait accélérer nettement : **à mesurer sur un Mac au lot L1**.
- **Windows** : pas de GPU requis ; le calcul passe par les instructions SIMD du processeur. La fonctionnalité `vulkan`
  existe, mais ce n'est pas notre cible. Le `build.rs` de `whisper-rs-sys` a une branche Windows ; compilation à confirmer en CI.
- **Piège de distribution** : par défaut ggml se compile avec `GGML_NATIVE=ON`, c'est-à-dire **pour le processeur de la
  machine de build** (ici AVX-512 activé, voir `CMakeCache.txt`). Un binaire livré doit être compilé avec `GGML_NATIVE=OFF`
  et un jeu d'instructions choisi (AVX2 + FMA + F16C au minimum), sinon il plante sur un processeur plus ancien. Le coût en
  vitesse n'est pas mesuré : **les chiffres ci-dessus viennent d'un build natif**.

## Stratégie pour `champ-transcribe`

1. **Téléchargement au premier usage**, pas dans l'installeur : `ggml-small-q5_1.bin` (182 Mo) depuis
   `huggingface.co/ggerganov/whisper.cpp`, avec reprise, vérification d'intégrité et barre de progression.
   `medium-q5_0` (515 Mo) proposé dans les réglages, téléchargé seulement si on le demande.
2. **Transcription en arrière-plan**, dans un fil dédié, priorité basse, 2 à 4 threads (jamais tous les cœurs : la
   prévisualisation et le rendu tournent à côté).
3. **Découpe en morceaux** : extraire l'audio en 16 kHz mono par FFmpeg, couper en morceaux de 30 à 60 s à une
   pause (VAD), **contexte vierge par morceau**, recoller en décalant les horodatages. Avantages : progression exacte
   (morceaux faits / total), reprise après arrêt (un JSON par morceau), boucle d'hallucination limitée à un morceau.
4. **Progression** par morceaux terminés (le rappel de `whisper-rs` ne donne qu'un pourcentage par appel).
5. **Résultat** : JSON des mots horodatés écrit à côté de la vidéo, indexé dans `champ-index` (FTS5). Cache reconstructible.
6. **Garde-fous** à coder : segments répétés, mots de durée nulle, regroupement en sous-titres.
7. **Durée annoncée honnêtement** : environ la moitié de la durée de la vidéo avec `small-q5_1`, plus que la durée
   avec `medium-q5_0` sur une petite machine.

## Toujours à vérifier

- Les chiffres sur **une heure entière** et sur une machine à 4 cœurs physiques.
- Le coût du **build portable** (`GGML_NATIVE=OFF`) sur la vitesse.
- La qualité sur une voix **propre** (voix off, micro) : l'essai porte sur de l'audio de visio, plus difficile.
- Les garde-fous contre les boucles, et l'erreur réelle des horodatages contre une référence.
- Metal sur Mac, Windows en CI.

## Reproduire

```bash
cd spikes/e4-transcription
cargo build --release                     # compile whisper.cpp (C++, une minute environ)
ffmpeg -i video.mp4 -vn -ac 1 -ar 16000 -c:a pcm_s16le audio.wav
curl -L -o ggml-small-q5_1.bin https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin
/usr/bin/time -v ./target/release/e4-transcription audio.wav ggml-small-q5_1.bin --threads 4 --mots --sortie out.json
```
