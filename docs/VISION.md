# Champ Libre : vision

*Décidé le 27/11/2026. Remplace HyperFrames Studio, jugé trop rigide.*

## Le constat

Toutes les vidéos réussies jusqu'ici (série de formation, résumés, sous-titres, découpes) ont été faites dans une
conversation avec Claude Code, au terminal, jamais dans le Studio. Le Studio imposait ses étapes et ses
blocs. Ce qui marche, c'est la liberté de la conversation. Ce qui manque pour le vendre, c'est une interface
propre autour.

## La promesse

> Dis ce que tu veux voir. L'agent monte, propose, et c'est toi qui décides.

Champ Libre est un studio vidéo de bureau, sur Mac, Windows et Linux. Il est construit autour d'une
conversation avec un agent (Claude Code, Codex ou Gemini CLI) et de l'image en plein champ. Il tourne sur
l'ordinateur, avec l'abonnement et les clés de la personne.

## Pour qui

- Les équipes marketing et communication : campagnes, vidéos de marque, formats réseaux.
- Les équipes formation et RH : résumer une formation, sous-titrer, découper un webinaire.
- Les agences : plusieurs marques, plusieurs clients, une charte par client.
- Les indépendants et créateurs qui veulent la liberté du terminal sans le terminal.

## Les règles du produit

1. **Aucun mur à l'entrée.** Pas de compte. On demande une chose au moment où elle sert.
2. **L'agent propose, tu décides.** Un template, un bloc ou une génération est toujours une proposition, avec
   « fais autrement ». Autonomie par défaut : « Propose et attends ».
3. **Tout est un dossier.** Projets, marques et templates sont des dossiers visibles. L'arborescence est la
   même dans l'app et sur le disque, synchronisée dans les deux sens.
4. **Le prix avant le clic.** Toute génération payante affiche son coût et attend un oui. Une voie gratuite
   est toujours proposée.
5. **Essayer avant de produire.** Un essai court ou un storyboard d'abord.
6. **Rien ne s'écrase.** Chaque rendu est une version.
7. **Ouvert à tous.** Les trois systèmes, n'importe quel agent compatible, n'importe quel fournisseur.

## Ce qu'on fait

Quatre points de départ selon ce qu'on a : une vidéo, une idée ou un texte, une campagne, un template.

- Résumer, sous-titrer (y compris derrière la personne), découper en clips, recadrer.
- Créer depuis un texte : script, storyboard en images générées dans la DA, voix, rendu.
- Faire une campagne : vidéo, formats réseaux, carrousel et image dans la même charte.
- Enregistrer une vidéo réussie comme template, et ne changer ensuite que le contenu.
- Retenir les règles de la marque à partir des retours.

## Ce qu'on ne fait pas

- Pas d'éditeur de montage complet en v1 : la timeline sert à retoucher, pas à monter à la main.
- Pas de bibliothèque d'assets à intégrer : les visuels se génèrent dans la DA de la marque.
- Pas de serveur obligatoire : le partage en ligne viendra plus tard, en option.

## Modèle

Logiciel libre sous AGPL-3.0-only. Le revenu viendra plus tard d'une commission sur l'usage via notre propre
passerelle de fournisseurs (crédits), en option, à côté des clés personnelles qui restent gratuites.

## Où sont les détails

- Parcours, onboarding et menus : [`docs/parcours.html`](parcours.html)
- Architecture : [`docs/ARCHITECTURE.md`](ARCHITECTURE.md)
- Direction artistique : [`design/da/d-fusion.html`](../design/da/d-fusion.html)
- Maquettes : [`design/maquettes/`](../design/maquettes/) · https://claude.ai/artifact/EvLYQFPHzDj4XpkyLcWHs1
