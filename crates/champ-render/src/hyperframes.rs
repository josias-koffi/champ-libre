//! Installation de HyperFrames (CLI + lecteur) dans le dossier de données de l'app.
//!
//! `hyperframes` et `@hyperframes/player`, version figée [`VERSION_HYPERFRAMES`], sont installés au premier
//! usage avec le Node et le npm du pack d'exécution, dans `<données>/hyperframes-<version>/`. Au lot L8 ils
//! sont aussi livrés dans l'installeur (`<ressources>/embarques/hyperframes-<version>/`, préparé par
//! `scripts/preparer-ressources.mjs`) : [`base`] choisit l'un ou l'autre. Rien n'est installé avec
//! `--omit=optional` : la CLI appelle `esbuild`, dont le
//! binaire de plateforme est une dépendance optionnelle (et `sharp` aussi). `--ignore-scripts` : aucun script
//! d'installation n'est exécuté.
//!
//! GSAP n'a pas besoin d'être installé à part : la CLI en embarque les versions 3.14.2 et 3.15.0
//! (`dist/vendor/npm/gsap@<version>/dist/`), voir [`dossier_gsap`]. Les compositions écrites par l'agent
//! chargent GSAP depuis `cdn.jsdelivr.net/npm/gsap@3.15.0/dist/gsap.min.js` : à l'aperçu, servir ce chemin
//! localement.
//!
//! # Lecteur `<hyperframes-player>` (0.9.104), pour l'interface
//!
//! 1. Servir [`dossier_lecteur`] en entier (le script charge `hyperframe.runtime.iife.js` et ses morceaux
//!    voisins). Page : `<script src="…/hyperframes-player.global.js">` (script classique) ou
//!    `<script type="module" src="…/hyperframes-player.js">`.
//! 2. `<hyperframes-player src="compo/index.html" controls></hyperframes-player>` : la composition est
//!    chargée dans un `<iframe>` isolé (accessible par `el.iframeElement`).
//! 3. Attributs : `src`, `srcdoc`, `controls`, `muted`, `volume`, `playback-rate`, `loop`, `poster`,
//!    `audio-locked`, `range-start` / `range-end` (lecture d'une plage), `type="video/mp4"` (lit un fichier vidéo).
//! 4. Méthodes : `play()`, `pause()`, `seek(secondes, { keepPlaying })`, `stopMedia()`.
//! 5. Propriétés : `currentTime` (lecture et écriture), `duration`, `paused`, `ready`, `playbackRate`,
//!    `muted`, `volume`, `loop`, `compositionWidth`, `compositionHeight`, `scenes` (`{ id, start, duration }`).
//! 6. Événements (`CustomEvent`, `detail` selon l'événement) : `ready`, `timeupdate` (temps courant),
//!    `play`, `pause`, `ended`, `durationchange`, `resize`, `error`, `playbackerror`.
//! 7. Attendre `ready` (ou `el.ready === true`) avant de lire `duration` ou de faire un `seek`.
//! 8. La composition est une page HTML avec `data-composition-id`, `data-start`, `data-duration`,
//!    `data-width`, `data-height`, des éléments `data-track-index`, et une ligne de temps GSAP en pause
//!    enregistrée dans `window.__timelines[<id>]`.
//! 9. Les médias de la composition passent par le serveur HTTP local à jeton (essai E1), pas par `champ://`.
//! 10. Les vidéos internes sont suivies par le lecteur : un `seek` attend qu'elles soient prêtes
//!     (`assetsready` / `painted` côté lecteur).

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::pack::Chemins;

/// Version figée de `hyperframes` et de `@hyperframes/player`.
pub const VERSION_HYPERFRAMES: &str = "0.9.104";

/// Comment lancer la ligne de commande `hyperframes` : programme (Node), arguments de base
/// (le script de la CLI) et variables d'environnement (FFmpeg, Chrome du pack…).
/// Le rendu (`crate::rendu`) y ajoute la sous-commande et ses options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandeHyperframes {
    pub programme: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// Ce qui peut empêcher d'installer ou de lancer HyperFrames.
#[derive(Debug, thiserror::Error)]
pub enum ErreurHyperframes {
    #[error("Node n'est pas encore installé.")]
    NodeAbsent,
    #[error("npm n'est pas encore installé.")]
    NpmAbsent,
    #[error("HyperFrames n'est pas encore installé.")]
    NonInstalle,
    #[error("L'installation de HyperFrames a échoué : {0}")]
    InstallationEchouee(String),
    #[error("Erreur disque ({contexte}) : {source}")]
    Io {
        contexte: String,
        #[source]
        source: std::io::Error,
    },
}

fn io(contexte: impl Into<String>) -> impl FnOnce(std::io::Error) -> ErreurHyperframes {
    let contexte = contexte.into();
    move |source| ErreurHyperframes::Io { contexte, source }
}

fn nom_dossier() -> String {
    format!("hyperframes-{VERSION_HYPERFRAMES}")
}

fn racine(donnees: &Path) -> PathBuf {
    donnees.join(nom_dossier())
}

fn modules(donnees: &Path) -> PathBuf {
    racine(donnees).join("node_modules")
}

fn script_cli(donnees: &Path) -> PathBuf {
    modules(donnees)
        .join("hyperframes")
        .join("bin")
        .join("hyperframes.mjs")
}

/// Le dossier à monter comme « lecteur » dans le serveur de l'aperçu (`dist` de `@hyperframes/player`).
/// `None` tant que HyperFrames n'est pas installé.
pub fn dossier_lecteur(donnees: &Path) -> Option<PathBuf> {
    let dossier = modules(donnees)
        .join("@hyperframes")
        .join("player")
        .join("dist");
    dossier
        .join("hyperframes-player.global.js")
        .is_file()
        .then_some(dossier)
}

/// Les copies de GSAP embarquées par la CLI : `<dossier>/gsap@<version>/dist/gsap.min.js`.
/// `None` tant que HyperFrames n'est pas installé.
pub fn dossier_gsap(donnees: &Path) -> Option<PathBuf> {
    let dossier = modules(donnees)
        .join("hyperframes")
        .join("dist")
        .join("vendor")
        .join("npm");
    dossier.is_dir().then_some(dossier)
}

/// Le dossier à utiliser pour HyperFrames : celui de l'installeur (`<ressources>/embarques`, même
/// arborescence que `<données>`) s'il contient la version figée, sinon `<données>` (installation au premier
/// usage). Toutes les fonctions de ce module prennent le résultat comme `donnees`.
pub fn base<'a>(donnees: &'a Path, embarques: Option<&'a Path>) -> &'a Path {
    match embarques {
        Some(e) if installe(e) => e,
        _ => donnees,
    }
}

/// HyperFrames est-il installé (CLI et lecteur) dans la version figée ?
pub fn installe(donnees: &Path) -> bool {
    script_cli(donnees).is_file() && dossier_lecteur(donnees).is_some()
}

/// Arguments de `npm` pour installer HyperFrames et son lecteur dans `prefixe`.
fn arguments_installation(prefixe: &Path) -> Vec<String> {
    vec![
        "install".into(),
        "--ignore-scripts".into(),
        "--no-audit".into(),
        "--no-fund".into(),
        "--prefix".into(),
        prefixe.to_string_lossy().into_owned(),
        format!("hyperframes@{VERSION_HYPERFRAMES}"),
        format!("@hyperframes/player@{VERSION_HYPERFRAMES}"),
    ]
}

/// Installe HyperFrames dans `<donnees>/hyperframes-<version>/` avec le Node et le npm du pack.
///
/// L'installation se fait dans un dossier temporaire voisin, renommé à la fin : une installation à moitié
/// faite n'existe jamais, et un échec laisse l'ancienne version en place. Les anciennes versions sont
/// supprimées après une installation réussie. Bloquant : à appeler dans un `spawn_blocking`.
///
/// # Erreurs
///
/// Node ou npm absents, échec de npm (réseau, disque), erreur disque.
pub fn installer(donnees: &Path, chemins_pack: &Chemins) -> Result<(), ErreurHyperframes> {
    let node = chemins_pack
        .node
        .as_ref()
        .ok_or(ErreurHyperframes::NodeAbsent)?;
    let npm = chemins_pack
        .npm
        .as_ref()
        .ok_or(ErreurHyperframes::NpmAbsent)?;

    fs::create_dir_all(donnees).map_err(io(format!("création de {}", donnees.display())))?;
    let temporaire = donnees.join(format!(".{}.installation", nom_dossier()));
    if temporaire.exists() {
        fs::remove_dir_all(&temporaire).map_err(io("nettoyage d'une installation interrompue"))?;
    }

    // npm est un script qui cherche `node` dans le PATH : on y met les dossiers de Node et de npm.
    let mut dossiers: Vec<PathBuf> = [node, npm]
        .iter()
        .filter_map(|p| p.parent().map(Path::to_path_buf))
        .collect();
    if let Some(path) = std::env::var_os("PATH") {
        dossiers.extend(std::env::split_paths(&path));
    }
    let path: OsString = std::env::join_paths(dossiers)
        .map_err(|e| ErreurHyperframes::InstallationEchouee(e.to_string()))?;

    let sortie = Command::new(npm)
        .args(arguments_installation(&temporaire))
        .env("PATH", path)
        .stdin(Stdio::null())
        .output()
        .map_err(io("lancement de npm"))?;
    if !sortie.status.success() {
        let _ = fs::remove_dir_all(&temporaire);
        let erreur = String::from_utf8_lossy(&sortie.stderr);
        let fin: Vec<&str> = erreur.lines().rev().take(5).collect();
        return Err(ErreurHyperframes::InstallationEchouee(
            fin.into_iter().rev().collect::<Vec<_>>().join(" / "),
        ));
    }

    let cible = racine(donnees);
    if cible.exists() {
        fs::remove_dir_all(&cible).map_err(io("remplacement d'une installation incomplète"))?;
    }
    if let Err(e) = fs::rename(&temporaire, &cible) {
        let _ = fs::remove_dir_all(&temporaire);
        return Err(io(format!("mise en place de {}", cible.display()))(e));
    }
    if !installe(donnees) {
        let _ = fs::remove_dir_all(&cible);
        return Err(ErreurHyperframes::InstallationEchouee(
            "la ligne de commande ou le lecteur sont introuvables après l'installation".into(),
        ));
    }
    supprimer_anciennes_versions(donnees);
    Ok(())
}

/// Supprime les `hyperframes-<autre version>` (au mieux : une erreur n'est pas fatale).
fn supprimer_anciennes_versions(donnees: &Path) {
    let Ok(entrees) = fs::read_dir(donnees) else {
        return;
    };
    let courant = nom_dossier();
    for entree in entrees.flatten() {
        let nom = entree.file_name().to_string_lossy().into_owned();
        if nom.starts_with("hyperframes-") && nom != courant && entree.path().is_dir() {
            let _ = fs::remove_dir_all(entree.path());
        }
    }
}

/// Comment lancer la CLI : `node <hyperframes.mjs>` avec FFmpeg, ffprobe et Chrome du pack (ou du système).
///
/// Variables posées (noms vérifiés dans `hyperframes` 0.9.104) :
/// - `HYPERFRAMES_FFMPEG_PATH`, `HYPERFRAMES_FFPROBE_PATH` quand ils sont connus ;
/// - `HYPERFRAMES_BROWSER_PATH` : le Chrome du pack. S'il existe, la CLI ne télécharge rien. S'il est
///   inconnu, on pointe vers un fichier inexistant : la CLI échoue avec un message clair au lieu de
///   télécharger ~260 Mo dans `~/.cache/hyperframes` ;
/// - `HYPERFRAMES_NO_UPDATE_CHECK=1` et `HYPERFRAMES_NO_TELEMETRY=1` : aucun appel réseau de la CLI hors rendu.
///
/// # Erreurs
///
/// Node absent, ou HyperFrames pas encore installé.
pub fn commande(
    donnees: &Path,
    chemins_pack: &Chemins,
) -> Result<CommandeHyperframes, ErreurHyperframes> {
    let node = chemins_pack
        .node
        .clone()
        .ok_or(ErreurHyperframes::NodeAbsent)?;
    let script = script_cli(donnees);
    if !script.is_file() {
        return Err(ErreurHyperframes::NonInstalle);
    }
    let texte = |p: &Path| p.to_string_lossy().into_owned();
    let mut env: Vec<(String, String)> = Vec::new();
    if let Some(p) = &chemins_pack.ffmpeg {
        env.push(("HYPERFRAMES_FFMPEG_PATH".into(), texte(p)));
    }
    if let Some(p) = &chemins_pack.ffprobe {
        env.push(("HYPERFRAMES_FFPROBE_PATH".into(), texte(p)));
    }
    let chrome = chemins_pack
        .chrome
        .clone()
        .unwrap_or_else(|| donnees.join("pack").join("chrome-absent"));
    env.push(("HYPERFRAMES_BROWSER_PATH".into(), texte(&chrome)));
    env.push(("HYPERFRAMES_NO_UPDATE_CHECK".into(), "1".into()));
    env.push(("HYPERFRAMES_NO_TELEMETRY".into(), "1".into()));
    Ok(CommandeHyperframes {
        programme: node,
        args: vec![texte(&script)],
        env,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Écrit un faux `npm` : il lit `--prefix <dossier>` et crée l'arborescence de HyperFrames.
    /// `reussit` : faux = il échoue après avoir écrit un message. Il note son PATH dans `<prefixe>/path.txt`.
    fn faux_npm(dossier: &Path, reussit: bool) -> PathBuf {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let p = dossier.join("npm");
            let corps = if reussit {
                r#"mkdir -p "$P/node_modules/hyperframes/bin" "$P/node_modules/hyperframes/dist/vendor/npm" "$P/node_modules/@hyperframes/player/dist"
echo "$PATH" > "$P/path.txt"
echo "$A" > "$P/args.txt"
: > "$P/node_modules/hyperframes/bin/hyperframes.mjs"
: > "$P/node_modules/@hyperframes/player/dist/hyperframes-player.global.js""#
            } else {
                "mkdir -p \"$P\"\necho 'réseau coupé' >&2\nexit 1"
            };
            let script = format!(
                "#!/bin/sh\nA=\"$*\"\nwhile [ $# -gt 0 ]; do if [ \"$1\" = \"--prefix\" ]; then P=\"$2\"; fi; shift; done\n{corps}\n"
            );
            fs::write(&p, script).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
            p
        }
        #[cfg(windows)]
        {
            let p = dossier.join("npm.cmd");
            let corps = if reussit {
                "mkdir \"%P%\\node_modules\\hyperframes\\bin\" \"%P%\\node_modules\\hyperframes\\dist\\vendor\\npm\" \"%P%\\node_modules\\@hyperframes\\player\\dist\"\r\ntype nul > \"%P%\\node_modules\\hyperframes\\bin\\hyperframes.mjs\"\r\ntype nul > \"%P%\\node_modules\\@hyperframes\\player\\dist\\hyperframes-player.global.js\""
            } else {
                "mkdir \"%P%\"\r\necho reseau coupe 1>&2\r\nexit /b 1"
            };
            let script = format!(
                "@echo off\r\n:b\r\nif \"%~1\"==\"--prefix\" set P=%~2\r\nshift\r\nif not \"%~1\"==\"\" goto b\r\n{corps}\r\n"
            );
            fs::write(&p, script).unwrap();
            p
        }
    }

    fn pack(dossier: &Path, reussit: bool) -> Chemins {
        Chemins {
            node: Some(dossier.join("bin").join("node")),
            npm: Some(faux_npm(dossier, reussit)),
            ffmpeg: Some(PathBuf::from("/pack/ffmpeg")),
            ffprobe: Some(PathBuf::from("/pack/ffprobe")),
            chrome: Some(PathBuf::from("/pack/chrome")),
        }
    }

    #[test]
    fn installation_atomique_et_nettoyage() {
        let t = tempfile::tempdir().unwrap();
        let donnees = t.path().join("donnees");
        fs::create_dir_all(donnees.join("hyperframes-0.1.0/node_modules")).unwrap();
        let chemins = pack(t.path(), true);
        assert!(!installe(&donnees));
        installer(&donnees, &chemins).unwrap();
        assert!(installe(&donnees));
        assert!(
            !donnees.join("hyperframes-0.1.0").exists(),
            "ancienne version supprimée"
        );
        assert!(!donnees
            .join(format!(".{}.installation", nom_dossier()))
            .exists());
        assert!(dossier_gsap(&donnees).is_some());
    }

    #[cfg(unix)]
    #[test]
    fn npm_voit_le_dossier_de_node_et_les_bons_paquets() {
        let t = tempfile::tempdir().unwrap();
        let donnees = t.path().join("donnees");
        let chemins = pack(t.path(), true);
        installer(&donnees, &chemins).unwrap();
        let path = fs::read_to_string(racine(&donnees).join("path.txt")).unwrap();
        assert!(path.starts_with(&format!("{}/bin:", t.path().display())));
        let args = fs::read_to_string(racine(&donnees).join("args.txt")).unwrap();
        assert!(args.contains("hyperframes@0.9.104 @hyperframes/player@0.9.104"));
        assert!(args.contains("--ignore-scripts"));
        assert!(!args.contains("--omit=optional"));
    }

    #[test]
    fn echec_laisse_l_ancienne_version() {
        let t = tempfile::tempdir().unwrap();
        let donnees = t.path().join("donnees");
        let chemins = pack(t.path(), true);
        installer(&donnees, &chemins).unwrap();
        let ancienne = racine(&donnees).join("marqueur");
        fs::write(&ancienne, "ok").unwrap();

        let ko = pack(t.path(), false);
        let e = installer(&donnees, &ko).unwrap_err();
        assert!(
            matches!(e, ErreurHyperframes::InstallationEchouee(ref d) if d.contains("réseau") || d.contains("reseau"))
        );
        assert!(e
            .to_string()
            .starts_with("L'installation de HyperFrames a échoué"));
        assert!(ancienne.exists(), "l'ancienne installation est intacte");
        assert!(installe(&donnees));
        assert!(!donnees
            .join(format!(".{}.installation", nom_dossier()))
            .exists());
    }

    #[test]
    fn node_ou_npm_absent() {
        let t = tempfile::tempdir().unwrap();
        let mut c = pack(t.path(), true);
        c.node = None;
        assert!(matches!(
            installer(t.path(), &c),
            Err(ErreurHyperframes::NodeAbsent)
        ));
        assert!(matches!(
            commande(t.path(), &c),
            Err(ErreurHyperframes::NodeAbsent)
        ));
        let mut c = pack(t.path(), true);
        c.npm = None;
        assert!(matches!(
            installer(t.path(), &c),
            Err(ErreurHyperframes::NpmAbsent)
        ));
    }

    #[test]
    fn commande_avec_les_variables_du_pack() {
        let t = tempfile::tempdir().unwrap();
        let donnees = t.path().join("donnees");
        let chemins = pack(t.path(), true);
        assert!(matches!(
            commande(&donnees, &chemins),
            Err(ErreurHyperframes::NonInstalle)
        ));
        installer(&donnees, &chemins).unwrap();
        let c = commande(&donnees, &chemins).unwrap();
        assert_eq!(Some(&c.programme), chemins.node.as_ref());
        assert_eq!(c.args, vec![script_cli(&donnees).to_string_lossy()]);
        let var = |n: &str| c.env.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_str());
        assert_eq!(var("HYPERFRAMES_FFMPEG_PATH"), Some("/pack/ffmpeg"));
        assert_eq!(var("HYPERFRAMES_FFPROBE_PATH"), Some("/pack/ffprobe"));
        assert_eq!(var("HYPERFRAMES_BROWSER_PATH"), Some("/pack/chrome"));
        assert_eq!(var("HYPERFRAMES_NO_UPDATE_CHECK"), Some("1"));
        assert_eq!(var("HYPERFRAMES_NO_TELEMETRY"), Some("1"));

        // Sans Chrome : un chemin inexistant, pour que la CLI n'aille rien télécharger.
        let sans = Chemins {
            chrome: None,
            ffmpeg: None,
            ..chemins
        };
        let c = commande(&donnees, &sans).unwrap();
        let chrome = c
            .env
            .iter()
            .find(|(k, _)| k == "HYPERFRAMES_BROWSER_PATH")
            .unwrap();
        assert!(!Path::new(&chrome.1).exists());
        assert!(c.env.iter().all(|(k, _)| k != "HYPERFRAMES_FFMPEG_PATH"));
    }

    #[test]
    fn dossier_lecteur_selon_l_installation() {
        let t = tempfile::tempdir().unwrap();
        let donnees = t.path().join("donnees");
        assert_eq!(dossier_lecteur(&donnees), None);
        installer(&donnees, &pack(t.path(), true)).unwrap();
        let d = dossier_lecteur(&donnees).unwrap();
        assert!(d.ends_with("@hyperframes/player/dist"));
        assert!(d.join("hyperframes-player.global.js").is_file());
    }

    #[test]
    fn embarque_present_il_est_utilise_sinon_dossier_de_donnees() {
        let t = tempfile::tempdir().unwrap();
        let donnees = t.path().join("donnees");
        let embarques = t.path().join("embarques");
        // Pas de ressources (ou ressources non préparées : dossier vide) : le dossier de données.
        assert_eq!(base(&donnees, None), donnees);
        assert_eq!(base(&donnees, Some(&embarques)), donnees);
        fs::create_dir_all(&embarques).unwrap();
        fs::write(embarques.join(".gitkeep"), "").unwrap();
        assert_eq!(base(&donnees, Some(&embarques)), donnees);
        // Version embarquée complète : on l'utilise, même si une installation existe dans les données.
        installer(&embarques, &pack(t.path(), true)).unwrap();
        assert_eq!(base(&donnees, Some(&embarques)), embarques);
        installer(&donnees, &pack(t.path(), true)).unwrap();
        assert_eq!(base(&donnees, Some(&embarques)), embarques);
        let b = base(&donnees, Some(&embarques));
        assert!(installe(b));
        assert!(commande(b, &pack(t.path(), true)).unwrap().args[0].contains("embarques"));
    }

    /// Vraie installation (réseau, ~100 Mo) avec le Node du pack. `cargo test -- --ignored`.
    #[test]
    #[ignore = "télécharge Node et HyperFrames"]
    fn installation_reelle() {
        let t = tempfile::tempdir().unwrap();
        let donnees = t.path();
        let systeme = crate::pack::RechercheSysteme::du_systeme();
        let mut chemins = crate::pack::chemins(donnees, &systeme);
        if chemins.node.is_none() || chemins.npm.is_none() {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(crate::pack::installer(
                crate::pack::Composant::Node,
                donnees,
                |_| {},
                crate::pack::Annulation::new(),
            ))
            .unwrap();
            chemins = crate::pack::chemins(donnees, &systeme);
        }
        installer(donnees, &chemins).unwrap();
        assert!(installe(donnees));
        let c = commande(donnees, &chemins).unwrap();
        let sortie = Command::new(&c.programme)
            .args(&c.args)
            .arg("--version")
            .envs(c.env.iter().cloned())
            .output()
            .unwrap();
        let texte = String::from_utf8_lossy(&sortie.stdout);
        assert!(texte.contains(VERSION_HYPERFRAMES), "sortie : {texte}");
        assert!(dossier_gsap(donnees)
            .unwrap()
            .join("gsap@3.15.0/dist/gsap.min.js")
            .is_file());
    }
}
