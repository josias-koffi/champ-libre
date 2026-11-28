---
name: hyperframes
description: Écrire ou modifier une composition vidéo HyperFrames (HTML rendu en vidéo) dans un projet Champ Libre, c'est-à-dire tout fichier `scenes/*/index.html`. À utiliser dès qu'on crée, recadre, anime ou rend une vidéo, ou qu'une composition ne s'affiche pas ou ne se rend pas.
---

# HyperFrames dans Champ Libre

Le guide complet est dans `.champ-libre/hyperframes.md` à la racine du dossier de travail : lis-le avant d'écrire.
Ce résumé garde l'essentiel.

## Où écrire

- Une composition par format : `scenes/16x9/index.html`, `scenes/9x16/index.html`, `scenes/1x1/index.html`,
  `scenes/4x5/index.html`. `scenes/index.html` est le format principal (le premier de `formats` dans `projet.json`).
- Recadre chaque format sur ce qui compte, ne te contente pas d'étirer.
- Médias dans `sources/`, par chemin relatif (`../../sources/…`), jamais copiés dans `scenes/`.

## Le contrat

- Racine : `data-composition-id`, `data-width`, `data-height`, `data-duration` ; jamais dans un `<template>`.
- Chaque élément chronométré : `data-start` et une durée, avec `class="clip"`.
- Une timeline GSAP en pause par composition, enregistrée sur `window.__timelines["<data-composition-id>"]`.
- Les médias sont lus par le moteur : jamais de `play()` ni de `currentTime`. Chaque `<audio>` a un `id`.
- Rendu déterministe : pas d'horloge, pas de `Math.random()` sans graine, pas de réseau.
- Ne mets pas `display`, `visibility` ni `autoAlpha` dans une animation d'un `.clip` : anime un enfant.

## Méthode

1. `projet_lire`, puis `proposer_plan` avant un travail long.
2. Écris le format principal, montre-le avec `apercu_afficher`, puis décline les autres formats.
3. Fais un `rendre` en `essai` (10 s) avant le rendu `complet`.
4. Un template ou un bloc se propose, il ne s'impose jamais.
