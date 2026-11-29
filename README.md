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

### Journal de la discussion

Chaque projet garde sa discussion dans `<projet>/.champ/discussion.jsonl`, une ligne JSON par entrée. La session
de l'agent, elle, repart neuve à chaque ouverture.
