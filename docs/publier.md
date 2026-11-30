# Publier Champ Libre

Les paquets sont construits par `.github/workflows/release.yml` (tauri-action) pour macOS (Apple et Intel),
Windows et Linux. La release est toujours un **brouillon** : personne ne publie à ta place.

## Ouvrir un paquet non signé

Tant que les secrets de signature ne sont pas dans GitHub, les paquets ne sont pas signés.

- **macOS** : clic droit sur l'app > Ouvrir > Ouvrir. Ou, dans le Terminal :
  `xattr -d com.apple.quarantine "/Applications/Champ Libre.app"`.
- **Windows** : SmartScreen affiche « Windows a protégé votre ordinateur » : Informations complémentaires >
  Exécuter quand même.
- **Linux** : rien à faire (AppImage : `chmod +x`, puis lancer).

## Publier une version

1. Changer la version (elle reste `0.1.0` pour l'instant), aux trois endroits, avec la même valeur :
   `apps/desktop/src-tauri/tauri.conf.json` (`version`), `Cargo.toml` à la racine (`[workspace.package]`,
   `version`) et `apps/desktop/ui/package.json` (`version`). Mettre `Cargo.lock` à jour (`cargo check`).
2. Fusionner dans `main`, puis poser l'étiquette : `git tag v0.2.0 && git push origin v0.2.0`.
   Sans étiquette : Actions > Release > Run workflow, en saisissant l'étiquette.
3. Le workflow construit les quatre paquets et dépose une release en **brouillon**.
4. Ouvrir le brouillon sur GitHub : vérifier les fichiers (un par système, plus `latest.json` et les `.sig` si
   les mises à jour sont activées), installer au moins un paquet, relire les notes.
5. Publier à la main. C'est cette publication qui rend `latest.json` visible aux apps déjà installées
   (adresse : `releases/latest/download/latest.json`).

## Secrets GitHub à créer

Réglages du dépôt > Secrets and variables > Actions. Chaque groupe est optionnel : sans lui, le workflow passe
quand même et affiche un avertissement ; le paquet concerné est juste non signé.

**Mises à jour automatiques** (sans ces secrets : pas de `latest.json`, les apps ne se mettent pas à jour)
- `TAURI_SIGNING_PRIVATE_KEY` : contenu du fichier `~/.tauri/champ-libre-maj.key` (la clé privée reste hors du
  dépôt ; la clé publique correspondante est dans `tauri.conf.json`).
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` : seulement si la clé a un mot de passe (la clé actuelle n'en a pas ;
  ne pas créer ce secret, ou le laisser vide).

Perdre cette clé empêche de mettre à jour les apps déjà installées : en garder une copie à l'abri.

**macOS : signature** (Apple Developer Program, certificat « Developer ID Application »)
- `APPLE_CERTIFICATE` : le `.p12` encodé en base64 (`base64 -i certificat.p12`).
- `APPLE_CERTIFICATE_PASSWORD` : mot de passe du `.p12`.
- `APPLE_SIGNING_IDENTITY` : par exemple `Developer ID Application: Nom (ABCDE12345)`.

**macOS : notarisation** (sans elle, l'app est signée mais Gatekeeper avertit encore)
- `APPLE_ID` : identifiant Apple.
- `APPLE_PASSWORD` : mot de passe d'application (appleid.apple.com).
- `APPLE_TEAM_ID` : identifiant d'équipe.

**Windows : Azure Trusted Signing** (service de signature de Microsoft, choisi plutôt qu'un certificat en
fichier : pas de clé à garder, et la réputation SmartScreen vient avec). Tous les six sont nécessaires.
- `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` : l'application Azure autorisée à signer.
- `AZURE_SIGNING_ENDPOINT` : adresse du compte (par exemple `https://eus.codesigning.azure.net`).
- `AZURE_SIGNING_ACCOUNT` : nom du compte de signature.
- `AZURE_SIGNING_PROFILE` : nom du profil de certificat.

Le workflow installe `trusted-signing-cli` et fournit à Tauri un fichier de configuration qui renseigne
`bundle.windows.signCommand`. Pour un certificat classique à la place, remplacer ce fichier par
`bundle.windows.certificateThumbprint`.

## Ce que fait le workflow, selon les secrets

- **Binaires embarqués (macOS)** : `ressources/embarques` (esbuild natif, etc.) est copié tel quel dans l'app ;
  Tauri ne signe pas ces ressources, et la notarisation refuse un binaire non signé. Si les secrets Apple
  sont là, une étape signe donc tous les fichiers Mach-O de ce dossier (hardened runtime, horodatage) avant le
  bundle. Pas de fichier `entitlements.plist` : Node, Chrome et FFmpeg du pack sont téléchargés au premier
  lancement (donc ni dans l'app, ni notarisés) et lancés comme processus enfants, ce qui n'a besoin d'aucun
  droit particulier. Si une notarisation réelle s'y oppose, en ajouter un à `bundle.macOS.entitlements`.
- **Mises à jour** : avec `TAURI_SIGNING_PRIVATE_KEY`, le workflow ajoute `tauri.maj.conf.json`
  (`createUpdaterArtifacts: true`) à la construction et tauri-action produit `latest.json`. Sans la clé, Tauri
  échouerait ; on ne l'active donc pas, et la construction passe.
- L'app, elle, vérifie une fois au lancement s'il y a une nouvelle version et propose un bandeau « Installer et
  relancer », jamais pendant un rendu, une préparation d'outils ou une génération.
