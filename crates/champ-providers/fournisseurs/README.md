# Fournisseurs livrés

Les fichiers `<nom>.toml` de ce dossier sont intégrés à l'application : `fal`, `google`, `openrouter`.
Le format est décrit en tête de `src/description.rs`. Les appels passent par le Vercel AI SDK (`sdk/`, versions
figées dans `sdk/package.json` et `sdk/package-lock.json`).

## Ajouter un fournisseur

1. Déposer `<nom>.toml` ici (le nom du fichier devient l'identifiant).
2. Ajouter une ligne à `INTEGRES` dans `src/catalogue.rs` :
   `("<nom>", include_str!("../fournisseurs/<nom>.toml")),`
3. Pour chaque modèle : identifiant exact **tel que le SDK l'attend** (paquet `fal`, `google` ou `openrouter`),
   prix et unité relevés sur la page officielle, plages de durée (`duree_min_s`, `duree_max_s`, ou la liste fermée
   `durees`) et formats permis. Ce que le SDK n'écrit pas lui-même (résolution, nom de champ propre au modèle)
   va dans `[modeles.options_fournisseur]`, avec `"{duree}"`, `"{format}"`, `"{texte}"`… pour reprendre la
   demande. Pas de prix connu, pas de modèle.
   Vidéo avec son : si le modèle sait aussi faire le son, ajouter `prix_avec_son = { regle = "par_seconde",
   dollars = … }` (même règle que `prix`, qui reste le prix **sans son**) et `generate_audio = "{son}"` (ou le
   champ propre au modèle) dans `options_fournisseur` : `"{son}"` vaut `false` sauf demande contraire. Un modèle
   sans `prix_avec_son` ne fait pas de son et refuse la demande « avec son ».
4. Renseigner `cle.lien` (page où créer la clé), une `cle.aide` courte et `prix_verifies_le`.
5. `cargo test -p champ-providers` (par la gate) : le test `le_catalogue_integre_est_complet_et_chiffrable`
   refuse tout avertissement et calcule un devis pour chaque modèle.

Prix en jetons : convertir en prix par seconde, image ou millier de caractères avec une hypothèse écrite
en commentaire dans le fichier, arrondie vers le haut. Le prix affiché est celui du palier payant, même si
une offre gratuite existe (`gratuit_jusqu_a`).

## Revérifier les prix

Les prix changent : un fichier dont `prix_verifies_le` a plus de quelques semaines est à relire.
Pages à ouvrir (lecture seule, aucune clé nécessaire) :

- fal : https://fal.ai/pricing, et `https://fal.ai/models/<id>/api` pour les paramètres ;
- Google : https://ai.google.dev/gemini-api/docs/pricing, `/speech-generation`, `/image-generation` ;
- OpenRouter : `https://openrouter.ai/<modèle>` (prix par jeton) et https://openrouter.ai/docs.

Puis corriger `dollars`, les commentaires de conversion et `prix_verifies_le` (AAAA-MM-JJ).
Attention : le tarif Gemini TTS change le 1er janvier 2027 (voir `google.toml`).
