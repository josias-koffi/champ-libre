# Guide HyperFrames — composer une vidéo dans Champ Libre

Ce guide est écrit par l'app dans `.champ-libre/hyperframes.md`. Si tu le modifies, l'app ne le réécrira plus.
Il complète `AGENTS.md` : lis `AGENTS.md` d'abord, ici tu trouves le détail du format de composition.

HyperFrames fabrique une vidéo à partir de HTML. Une composition est un fichier HTML dont le DOM déclare le
temps avec des attributs `data-*`, dont l'animation est une timeline que l'on peut positionner à n'importe quel
instant, et dont la lecture des médias est gérée par le moteur, jamais par ton code.

Tout ce qui suit se propose : la personne garde le dernier mot sur le style, la structure et les blocs.

## 1. Où écrire

```text
mon-projet/
  projet.json            formats, marque, autonomie
  sources/               médias déposés (sources/genere/ pour le généré)
  scenes/
    index.html           format principal (le premier de projet.json → formats)
    16x9/index.html      1920 × 1080
    9x16/index.html      1080 × 1920
    1x1/index.html       1080 × 1080
    4x5/index.html       1080 × 1350
  rendus/vN/             exports, jamais écrasés
```

- Écris seulement les formats que `projet.json` demande.
- Chaque format a sa propre composition. Ce n'est pas un étirement : recadre sur ce qui compte (le visage, le
  sujet, le texte clé), refais la mise en page, change la taille des textes. Un 9x16 qui est un 16x9 réduit est raté.
- Les médias sont dans `sources/`, référencés par chemin relatif : `../../sources/interview.mp4` depuis
  `scenes/16x9/index.html`, `../sources/interview.mp4` depuis `scenes/index.html`. Ne copie rien dans `scenes/`
  (les versions du projet copient `scenes/`, un média copié serait dupliqué à chaque version).
- Un chemin absolu, une URL distante ou un fichier hors du projet casse le rendu sur une autre machine.

## 2. Le squelette minimal

```html
<!doctype html>
<html lang="fr">
  <head>
    <meta charset="UTF-8" />
    <title>Titre</title>
    <script src="https://cdn.jsdelivr.net/npm/gsap@3.14.2/dist/gsap.min.js"></script>
    <style>
      html, body { margin: 0; width: 100%; height: 100%; background: #141110; color: #efe7dd; }
      #root { position: relative; width: 100%; height: 100%; overflow: hidden; }
      .clip { position: absolute; inset: 0; display: grid; place-items: center; }
      h1 { margin: 0; font-size: 96px; }
    </style>
  </head>
  <body>
    <div id="root" data-composition-id="principal" data-start="0"
         data-width="1920" data-height="1080" data-duration="5">
      <section id="titre-carte" class="clip" data-start="0" data-duration="5">
        <h1 id="titre">Bonjour</h1>
      </section>
    </div>
    <script>
      window.__timelines = window.__timelines || {};
      const tl = gsap.timeline({ paused: true });
      tl.from("#titre", { y: 48, opacity: 0, duration: 0.6, ease: "power3.out" }, 0.2);
      window.__timelines["principal"] = tl;
    </script>
  </body>
</html>
```

À retenir :

- Le `<div>` racine porte `data-composition-id`, `data-width`, `data-height` (la taille du format) et
  `data-duration` (la durée totale en secondes). La durée de rendu est celle de `data-duration`, pas celle de la
  timeline : une timeline plus longue est coupée, une plus courte garde sa dernière image.
- Le fichier racine n'est jamais enveloppé dans `<template>` (cela cacherait tout).
- Ne mets pas `1920px` en dur sur `#root` : la taille vient de `data-width` / `data-height`, `#root` fait
  `width: 100%; height: 100%`.
  Donne aussi `width: 100%; height: 100%` à `html, body` : sinon `#root` retombe à 0 de haut dès que ses enfants
  sont en `position: absolute`, et l'aperçu reste noir (le rendu, lui, peut sembler juste).
- Pense à une version sans GSAP si la personne n'en veut pas : seule compte une animation qui se positionne à
  n'importe quel instant (GSAP en pause, CSS keyframes, Web Animations).

## 3. Le temps : attributs `data-*`

| Attribut | Rôle |
| --- | --- |
| `data-start` | Début en secondes, relatif à la composition qui contient l'élément. C'est lui qui fait d'un élément un clip. |
| `data-duration` | Durée en secondes. Un clip qui finit après la durée de la racine est coupé : allonge la racine. |
| `data-track-index` | Piste d'affichage dans l'éditeur de timeline. Le rendu ne la lit pas, deux clips d'une même piste peuvent se chevaucher. |
| `data-media-start` | Décalage dans le fichier source, en secondes (pour commencer une vidéo à 12 s). |
| `data-volume` | Gain de l'audio : 1 par défaut, 0 muet. Pour des fondus et du ducking, une courbe `data-automation`. |
| `data-has-audio="true"` | La vidéo garde son propre son. Sinon, mets `muted`. |
| `data-label` | Nom lisible de l'élément dans l'éditeur (« Titre », « Logo »). Utile pour la personne qui retouche à la main. |

Règles :

- Tout élément chronométré a `data-start` et une durée.
- Donne `class="clip"` aux éléments visuels chronométrés : c'est la classe qui lui donne sa boîte plein cadre,
  et le contrôle (`lint`) avertit sans elle.
- Les pistes servent à ranger : une piste par sorte d'élément (vidéo, titres, sous-titres, musique), pas une
  piste par clip. Les sous-titres sur une seule piste.
- Le moteur gère la visibilité d'un clip selon `data-start` et `data-duration`. Ne mets jamais de
  `display`, `visibility` ou `autoAlpha` dans une animation d'un `.clip` : anime un enfant, ou `opacity`.
- Ne fais pas de `tl.set(..., { visibility: "hidden" })` à la sortie d'une scène : le moteur la masque déjà.

## 4. La timeline

- Une seule timeline par composition, créée en pause : `gsap.timeline({ paused: true })`.
- Enregistre-la sous la clé qui est exactement le `data-composition-id` de la racine, après
  `window.__timelines = window.__timelines || {};` (sans cette ligne, l'aperçu reste figé) :
  `window.__timelines["principal"] = tl;`. Si tu la construis après `document.fonts.ready`, enregistre-la à
  la fin, une fois les animations ajoutées. Une timeline vide enregistrée trop tôt donne une vidéo vide.
- Ne lance jamais `tl.play()`. Ne crée pas de tween vide juste pour allonger la durée : utilise `data-duration`.
- Une animation par ligne, avec une position numérique, pour qu'elle suive le clip si la personne le déplace :
  `tl.to("#titre", { opacity: 1, duration: 0.4 }, 3.2);`
- Ne mets pas un `transform` CSS initial et une animation GSAP sur la même propriété : ils se battent. Pour
  centrer, utilise flex ou `inset`, pas `translate(-50%, -50%)`. Pour un état de départ, `gsap.fromTo`.
- Ne fais pas deux animations de la même propriété d'un même élément en même temps.
- Une répétition infinie (`repeat: -1`) n'est admise que sous une `data-duration` finie. Pour une boucle qui doit
  s'arrêter avant la fin, compte : `repeat: Math.max(0, Math.floor(duree / cycle) - 1)` (`floor`, jamais `ceil`).

## 5. Médias

```html
<video id="plan-a" class="clip" src="../../sources/interview.mp4" playsinline
       data-has-audio="true" data-start="0" data-duration="12" data-volume="1"></video>

<video id="plan-b" class="clip" src="../../sources/plan-coupe.mp4" playsinline muted
       data-start="12" data-duration="6" data-media-start="3.5"></video>

<audio id="musique" src="../../sources/musique.mp3"
       data-start="0" data-duration="18" data-volume="0.3"></audio>
```

- Le moteur lit, cherche et décode les médias. N'appelle jamais `play()`, `pause()` ni ne positionne
  `currentTime` dans la composition.
- Une vidéo avec son garde son son (`data-has-audio="true"`, pas de `muted`). La musique, la voix off et un son
  de remplacement sont des `<audio>` à part. Une vidéo sans son ou une image animée de fond : `muted`.
- Chaque `<audio>` a un `id`. Sans `id`, il n'est jamais mixé : le rendu est muet.
- Pas d'attribut `crossorigin` sur `<video>` ni `<audio>`.
- Ne donne pas `data-start` à un parent d'une `<video data-start>` : tu chronomètres soit l'enveloppe, soit la
  vidéo, jamais les deux (sinon, mauvaises images puis disparition en cours de route).
- N'anime pas la taille d'un média chronométré : anime une enveloppe sans `data-start`.
- Une vidéo H.265 se rend correctement ; l'aperçu peut la convertir en arrière-plan à la première lecture.
- Les chemins de médias sont relatifs au fichier HTML (voir §1).

## 6. Polices

- Une famille de police nommée dans le CSS a besoin d'un `@font-face` vers un fichier présent dans le projet
  (`sources/polices/…`), sinon le contrôle avertit et le rendu retombe sur une autre police selon la machine.
- Pas de police chargée depuis le réseau au rendu : tout est local.
- Trois polices au plus. Vérifie qu'un caractère rare existe dans la police (le « & » d'une police manuscrite peut
  ressembler à un « + » : prends une autre police pour lui).
- Si la marque de `projet.json` impose des polices et des couleurs, utilise-les d'abord.

## 7. Déterminisme : ce qui casse un rendu

Une image doit se calculer à partir du seul instant demandé. Évite :

- `Date.now()`, `performance.now()`, toute horloge ;
- `Math.random()` sans graine (utilise un petit générateur à graine fixe) ;
- tout accès réseau pour un média ou une donnée nécessaire ;
- l'état du survol, du défilement, du pointeur, du focus ;
- les boucles infinies sans durée finie ;
- les chiffres formatés selon la langue de la machine : une locale française écrit `11,50`, un
  `data-duration="11,50"` est invalide. Écris les nombres avec un point.

Autres pièges qui ne font aucune erreur mais abîment l'image :

- `<br>` dans un texte courant : le saut ignore la largeur réelle et se double d'un retour à la ligne naturel.
  Fixe une `max-width` et laisse le texte passer à la ligne. Exception : un titre court dont chaque mot est voulu seul.
- `transform` ou `scale` sur un `<span>` : sans effet. Un élément transformé est en `block` / `inline-block` /
  flex, avec une vraie largeur et une vraie hauteur (une barre de largeur 0 qu'on étire n'apparaît jamais).
- Une décoration qui pulse ou rebondit (`yoyo`, `back.out`) a besoin de marge à sa taille maximale et ne doit
  pas déborder d'un `overflow: hidden`.
- Un compte à rebours ou une valeur qui passe à la ligne : `white-space: nowrap`.
- Un texte clair sur un fond clair ou chargé : vérifie le contraste sur une capture avant le rendu.
- `vector-effect: non-scaling-stroke` avec `pathLength` donne des traits en pointillés : dessine le SVG dans un
  `viewBox` en pixels.
- Les identifiants sont uniques dans toute la page (préfixe-les avec l'identifiant de la composition).
- Si deux éléments se chevauchent exprès (texte posé sur une image), marque-le `data-layout-allow-overlap` sur
  chacun : l'attribut ne se transmet pas aux enfants.
- Un fond plein sur la racine est bon en rendu normal ; si tu emploies des transitions à shaders ou du HDR, mets
  le fond sur un enfant `position: absolute; inset: 0`.

## 8. Textes qui tiennent

- Construis d'abord l'image finale en HTML et CSS statiques, puis anime vers elle ou depuis elle.
- Mise en page par flex, grid, `padding` et `max-width`, pas par des `top` / `left` en dur.
- Un texte dynamique reste dans sa boîte : `max-width`, retour à la ligne, ou réduction de la taille. Mesure-le
  dans l'aperçu avec une marge d'environ 12 px.
- Zones sûres : en 9x16, garde les textes importants loin des 15 % du haut et des 20 % du bas (interfaces des
  réseaux). Garde aussi une marge latérale d'au moins 5 % sur tous les formats.
- Un sous-titre qui remplace un autre commence après la fin du fondu de sortie du précédent.

## 9. Sous-compositions (scènes séparées)

Pour une vidéo de plusieurs scènes, tu peux mettre chaque scène dans son fichier et l'appeler depuis la racine :

```html
<div id="scene-intro" data-composition-id="scene-intro"
     data-composition-src="compositions/scene-intro.html"
     data-start="0" data-duration="6" data-width="1920" data-height="1080"></div>
```

- Le fichier de la scène enveloppe sa racine dans `<template>`, avec son `<style>` et son `<script>` **dedans**
  (ce qui est hors du `<template>` est jeté). Il a sa propre timeline, à la clé de son `data-composition-id`.
- Le `data-composition-id` de l'hôte est celui du fichier. Même identifiant partout.
- Une timeline de scène n'anime que ce que la scène contient. Un média posé dans la racine s'anime depuis la
  timeline de la racine, en temps global (début de la scène + temps local).
- Dans un dossier de format, place ces fichiers dans le même dossier (`scenes/16x9/compositions/…`) et garde les
  médias dans `sources/`.

## 10. Variables

Pour un texte, une image ou une couleur que la personne voudra changer, déclare-les sur `<html>` :

```html
<html data-composition-variables='[
  {"id":"titre","type":"string","label":"Titre","default":"Bonjour"},
  {"id":"accent","type":"color","label":"Couleur d'accent","default":"#e9a23b"}
]'>
```

Puis `data-var-text="titre"` sur l'élément, `data-var-src="image"` pour une image, et `var(--accent)` en CSS.
Donne toujours une valeur par défaut valable : l'aperçu doit marcher sans réglage.

## 11. Méthode qui marche

1. Lis `projet.json`, regarde `sources/`, puis propose un plan (`proposer_plan`) avant un travail long.
2. Écris le format principal en entier, montre-le avec `apercu_afficher`, fais valider.
3. Décline ensuite les autres formats, un par un, en recadrant. Montre-les avec `apercu_afficher`.
4. Cale la chorégraphie sur les mots dits et les temps forts de la voix, pas au jugé : cherche les instants
   dans la transcription ou le fichier d'alignement s'il existe. Quelque chose de nouveau toutes les 2 à 4 s.
5. Quand l'élément principal change de zone ou de plan, fais arriver le premier élément avant que le mouvement
   se termine : pas de fond vide à l'arrivée.
6. Regarde une capture avant le rendu : texte qui déborde, contraste, éléments superposés, zones sûres.
7. Fais un rendu `essai` (10 s) avec `rendre`, regarde-le, puis seulement le rendu `complet`. Une vidéo longue :
   fais valider un extrait d'une minute d'abord.
8. Chaque rendu est une nouvelle version : ne remplace jamais un export.

## 12. Leçons tirées de vraies vidéos

- **Valide un extrait court avant de produire le reste.** Choisir le style sur une minute coûte moins cher que
  refaire une série.
- **Les horodatages d'une transcription sont décalés.** Un mot situé par la transcription peut être faux de
  0,4 à 1,4 s. Pour couper ou caler sur la parole, coupe au milieu d'un vrai silence (profil de volume au pas de
  20 ms), jamais sur une estimation. Vérifie chaque extrait coupé avec une transcription : un mot d'une phrase
  voisine ou une phrase tronquée au raccord se repère tout de suite.
- **Une voix de synthèse peut lire sa consigne de ton, ou ajouter du bruit après le dernier mot.** Vérifie que
  la fin de chaque prise est dite, coupe quelques centièmes de seconde après le dernier mot, normalise le volume.
- **Contrôle les chiffres.** Une transcription écrit « 4 » ou « 90 % » là où le script dit « quatre » ou
  « quatre-vingt-dix pour cent » : de faux écarts. Compare avec les deux écritures.
- **Un contenu repris vraiment du matériau de la personne** (définitions, exemples, chiffres) vaut mieux qu'une
  paraphrase générique. N'invente jamais un chiffre ni une citation, et ne cite pas un nom sans accord.
- **Une marque a des règles** (couleur dominante, polices, logo). Si le projet en a, applique-les avant le
  style libre, et demande le logo officiel plutôt que de le redessiner.
- **Cache ou floute ce qui doit rester privé** (visages, noms de participants) avant de proposer le rendu.
- **Les personnages dans un cercle ou un cadre** : place-les par le centre du torse, pas par un même `right` ou
  `left` pour tous, car chaque image a ses marges.
- **Les rendus de vidéos longues sont longs** : de 10 à 20 minutes pour 3 minutes de vidéo. Un seul rendu à la
  fois, sur la machine entière. Vérifie la durée de chaque fichier rendu contre ce que tu attendais : un rendu
  sous le mauvais nom ou tronqué passe inaperçu.
- **Un rendu qui échoue sur une image vide** (`empty frame`) : relance avec moins de processus en parallèle.
- **Une transition ou un texte qui disparaît trop vite** ne se lit pas : prévois assez de temps de lecture
  (environ 0,25 s par mot affiché).
- **Le moindre ajout se vérifie dans l'aperçu**, pas seulement dans le code : un élément chronométré qui n'a pas
  son événement ou son `data-start` n'apparaît jamais.

## 13. Autres exemples courts

Texte qui s'écrit mot par mot, calé sur des instants connus :

```html
<p id="phrase" class="clip" data-start="2" data-duration="4" data-label="Phrase">
  <span class="mot">Un</span> <span class="mot">projet</span> <span class="mot">simple</span>
</p>
<script>
  const instants = [0.0, 0.35, 0.8]; // en secondes, depuis le début du clip
  instants.forEach((t, i) =>
    tl.from(`#phrase .mot:nth-child(${i + 1})`, { opacity: 0, y: 20, duration: 0.25 }, 2 + t));
</script>
```

Un zoom lent sur une image (le recadrage d'un format se règle dans l'enveloppe) :

```html
<div id="cadre" class="clip" data-start="0" data-duration="8" style="overflow:hidden">
  <img id="photo" src="../../sources/photo.jpg" style="width:100%;height:100%;object-fit:cover" />
</div>
<script>
  tl.fromTo("#photo", { scale: 1 }, { scale: 1.08, duration: 8, ease: "none" }, 0);
</script>
```

Pour un 9x16, change `object-fit` et `object-position` (`object-position: 30% 50%`) pour garder le sujet dans
le cadre : c'est le recadrage, pas l'étirement.

## 14. Avant de rendre la main

- [ ] Chaque format demandé a sa composition et sa taille (`data-width`, `data-height`).
- [ ] Aucun média copié dans `scenes/`, tous les chemins sont relatifs et vers `sources/`.
- [ ] Chaque clip a `data-start` et sa durée, la racine couvre le dernier clip.
- [ ] Chaque `<audio>` a un `id` ; une seule timeline par composition, à la bonne clé.
- [ ] Rien d'aléatoire, aucune horloge, aucun réseau.
- [ ] Les textes tiennent et restent dans les zones sûres, vérifiés sur une capture.
- [ ] `apercu_afficher` pour montrer ; `rendre` en `essai` avant le `complet`.

## 15. Image et carrousel

Une image fixe et un carrousel sont des compositions comme les autres, rendues en PNG par Champ (`rendre` avec
`image` ou `carrousel`).

- Une image : `scenes/image/index.html`. Un carrousel : `scenes/carrousel/index.html`. Taille 1080×1080 (1:1) ou
  1080×1350 (4:5), dans `data-width` et `data-height` de la racine.
- Un carrousel dure une seconde par diapositive (20 au plus) : la diapositive N occupe de N-1 à N secondes.
- Champ capture l'état posé au milieu de la seconde (0,5 s pour une image). Tout doit être en place avant :
  une animation qui n'est pas posée à ce moment-là est coupée dans le PNG.
- Anime l'arrivée des éléments en 0,4 s au plus, puis ne bouge plus. Pas de boucle, pas d'élément qui sort avant la fin.
