# Champ Libre

Studio vidéo de bureau construit autour d'une conversation avec un agent (Claude Code, Codex, Gemini CLI) et
de l'image en plein champ. Il remplace HyperFrames Studio (`~/perso/projets/hyperframes-studio`), jugé trop
rigide. Tauri 2 (cœur Rust + interface React/TS/Vite), sur **Mac, Windows et Linux**.

## À lire avant de coder

- `docs/VISION.md` : la promesse et les 7 règles du produit (l'agent propose, la personne décide ; tout est
  un dossier ; le prix avant le clic).
- `docs/ARCHITECTURE.md` : les briques, les crates, les lots L1 à L8.
- `docs/essais/E1…E4` : décisions déjà prises.
  - E1 : les médias passent par un serveur HTTP local à jeton, pas par `champ://`.
  - E2 : ACP v1, MCP en stdio, mode `default` forcé, Claude Code de la personne via `CLAUDE_CODE_EXECUTABLE`.
  - E3 : installeur léger, avec Node, FFmpeg et Chrome téléchargés au premier lancement.
  - E4 : whisper `small-q5_1`.
- `docs/parcours.html` et les maquettes (`design/maquettes/project/`, canvas
  https://claude.ai/artifact/EvLYQFPHzDj4XpkyLcWHs1) : écrans et parcours validés.
- DA validée : `design/da/d-fusion.html`.
  - Palette : graphite #141110, tungstène #e9a23b, marqueur #7fb6c9, papier #efe7dd.
  - Typographies : Syne, IBM Plex Sans et Mono.
- Issues GitHub : `josias-koffi/champ-libre` (public).
  - Lots : #1 (L3) à #6 (L8) ; sous-tâches du lot L3 : #7 à #18 ; sous-tâches du lot L4 : #20 à #33 ; sous-tâches du lot L5 : #35 à #45 ; sous-tâches du lot L6 : #47 à #58 ; sous-tâches du lot L7 : #60 à #69 ; sous-tâches du lot L8 : #71 à #80.
  - Les essais E1 à E4 et les lots L1 et L2 (issues, PR, historique) sont dans le dépôt privé
    `josias-koffi/champ-libre-archive`. Les numéros d'issue cités dans `docs/essais/` renvoient à ce dépôt.

## Règles de travail

- **Rien de réservé au Mac** : secrets via `keyring`, chemins et binaires portables sur les trois systèmes.
- **Ne rien imposer dans le flux de l'agent** : un template ou un bloc se propose, il ne s'impose jamais.
- **Tests** : jamais de vrai Claude ni de vraie dépense de fournisseur. Utiliser le faux agent ACP
  (`spikes/e2-agent/test/faux-agent.mjs`, à reprendre en `crates/champ-agent/tests/`).
- **Économiser les tokens** : la session principale orchestre (découpage, relecture, commits, compte rendu),
  et délègue l'exécution à des agents `model: "sonnet"` avec un brief précis, sur des fichiers distincts.
- **Commandes lourdes** (cargo build/test, tauri, vitest, playwright) : `bash ~/.claude/bin/gate.sh <cmd>`.
  - Vérifier `free -h` avant : s'il reste moins de 6 Go disponibles, ne pas lancer.
  - Playwright avec `--workers=2`.
  - Exit 137 : réduire le périmètre de la commande, ne jamais retirer le plafond.
- **Git** :
  - pas de worktree ;
  - ajouter les fichiers par leur nom, jamais `git add -A`, car l'utilisateur modifie le dépôt en parallèle ;
  - une branche par lot (`git switch -c lot/l1-squelette`) ;
  - messages de commit en français, au format conventionnel.
- **Langue** : tout en français (code métier, docs, interface). Ton simple et direct.
- **Disque presque plein** : nettoyer les `target/` des essais finis.

## Vérifier avant de rendre

`cargo fmt --check && cargo clippy -- -D warnings && cargo test`, plus les tests de l'interface, tout par la gate.
