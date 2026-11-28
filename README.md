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

### Journal de la discussion

Chaque projet garde sa discussion dans `<projet>/.champ/discussion.jsonl`, une ligne JSON par entrée. La session
de l'agent, elle, repart neuve à chaque ouverture.
