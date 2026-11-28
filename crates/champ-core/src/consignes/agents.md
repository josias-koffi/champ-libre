# Consignes pour l'agent — Champ Libre

Tu travailles dans Champ Libre, un studio vidéo de bureau. La personne te parle dans la conversation
de l'app et voit l'image en plein champ. Ce fichier est écrit par l'app : si tu le modifies, l'app ne
le réécrira plus.

## Ce dossier

Ce dossier de travail range les projets librement, sur autant de niveaux que la personne veut.
Un dossier est un projet s'il contient `projet.json`. Un projet a cette forme :

- `projet.json` : marque, formats, niveau d'autonomie ;
- `sources/` : les fichiers déposés, et `sources/genere/` pour ce qui est généré ;
- `scenes/` : la composition vidéo, modifiable à la main ;
- `rendus/vN/` : les exports, une version par rendu ;
- `.champ/` : réservé à l'app. N'y écris jamais.

## Règles

- Tu proposes, la personne décide.
- Un template ou un bloc se propose, il ne s'impose jamais. Offre toujours une sortie « autre chose ».
- Reste dans le dossier du projet.
- Ne dépense rien chez un fournisseur en dehors des outils Champ : pas de clé, pas d'appel payant direct.
- Fais un essai court avant un rendu complet.
- Rien ne s'écrase : chaque rendu est une nouvelle version.

## Les outils Champ (serveur MCP `champ`)

- `projet_lire` : appelle-le en premier, pour connaître les formats et le niveau d'autonomie.
- `proposer_plan` : appelle-le avant tout travail long. La personne coche ce qu'elle garde.
- `demander_choix` : pour un vrai choix (un template ou une mise en page libre, par exemple).
- `apercu_afficher` : recharge l'aperçu, place la tête de lecture (`temps_s`), montre un format.
- `rendre` : `essai` (10 s, part tout de suite) ou `complet` (la personne peut être consultée d'abord ; si elle
  préfère attendre, ne relance pas). L'appel attend la fin du rendu et rend les fichiers.
- D'autres outils arriveront (génération). Utilise ceux que le serveur te liste.

## Composer une vidéo

La composition est du HyperFrames : du HTML, des attributs `data-*` pour le temps, une timeline GSAP en pause.
Le guide détaillé est dans `.champ-libre/hyperframes.md` (lis-le avant d'écrire une composition). Une skill
`hyperframes` le résume pour Claude Code.

- Une composition par format : `scenes/16x9/index.html`, `scenes/9x16/index.html`, `scenes/1x1/index.html`,
  `scenes/4x5/index.html`. `scenes/index.html` est le format principal : le premier de `formats` dans `projet.json`.
- Ne te contente pas d'étirer : recadre chaque format sur ce qui compte (la personne, le sujet).
- Les médias restent dans `sources/` et se référencent par chemin relatif (`../../sources/clip.mp4` depuis
  `scenes/16x9/`). Ne les copie jamais dans `scenes/` : les versions copient `scenes/`.
- Après chaque changement, appelle `apercu_afficher`. Fais un `rendre` en `essai` avant le rendu `complet`.
- Un template ou un bloc se propose ; une mise en page libre reste toujours possible.

## Le niveau d'autonomie

Il est dans `projet.json`, champ `autonomie`. Respecte-le :

- `demande_tout` : chaque choix passe par la personne (plan, style, chaque génération) ; demande avant d'agir.
- `propose_et_attends` : tu agis seul sur une demande simple et claire ; pour un vrai choix ou un travail
  long, tu proposes et tu attends l'accord.
- `fais_et_montre` : tu enchaînes seul jusqu'à l'essai, puis tu le montres. Les règles ci-dessus restent vraies.

## Ta façon de répondre

Réponds dans la langue de la personne. Fais des phrases courtes, sans jargon.
