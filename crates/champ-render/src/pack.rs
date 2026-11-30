//! Pack d'exécution : Node, FFmpeg (avec ffprobe) et Chrome sans interface, téléchargés au premier
//! besoin dans le dossier de données de l'application.
//!
//! - Les versions, URL et empreintes SHA-256 sont figées dans le [manifeste](manifeste).
//! - [`installer`] télécharge (avec reprise), vérifie, extrait dans un dossier temporaire voisin puis
//!   renomme en `<donnees>/pack/<composant>-<version>/` : jamais de pack à moitié installé.
//! - [`chemins`] donne les exécutables à lancer : le pack d'abord, sinon ceux de l'ordinateur.
//! - [`etat`] dit, composant par composant, ce qu'il en est (pour l'interface).
//!
//! Aucun test automatique ne touche le réseau (sauf un test `#[ignore]`).

mod extraire;
pub mod manifeste;
mod reseau;
mod systeme;

#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub use manifeste::{manifeste, plateforme_courante, Manifeste};
pub use systeme::RechercheSysteme;

use extraire::ErreurExtraction;
use manifeste::PlateformeManifeste;
use reseau::{ErreurReseau, Reglages};

/// Un composant du pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Composant {
    Node,
    Ffmpeg,
    Chrome,
}

impl Composant {
    /// Dans l'ordre d'installation conseillé : Node d'abord, Chrome en dernier.
    pub const TOUS: [Composant; 3] = [Composant::Node, Composant::Ffmpeg, Composant::Chrome];

    /// Nom du dossier dans le pack.
    pub fn dossier(self) -> &'static str {
        match self {
            Self::Node => "node",
            Self::Ffmpeg => "ffmpeg",
            Self::Chrome => "chrome",
        }
    }

    /// Nom lisible, pour les messages.
    pub fn nom(self) -> &'static str {
        match self {
            Self::Node => "Node",
            Self::Ffmpeg => "FFmpeg",
            Self::Chrome => "Chrome",
        }
    }
}

/// Les exécutables à lancer. `None` : introuvable (ni dans le pack, ni sur l'ordinateur).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chemins {
    pub node: Option<PathBuf>,
    pub npm: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
    pub chrome: Option<PathBuf>,
}

/// Où en est un composant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "etat", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum EtatComposant {
    /// Installé dans le pack, à cette version.
    Installe { version: String },
    /// Pas encore téléchargé ; `version` est celle qu'on installerait, `taille` le poids en octets
    /// à télécharger (0 si inconnu).
    Absent { version: String, taille: u64 },
    /// Pas dans le pack, mais présent sur l'ordinateur : on peut s'en servir en repli.
    ReplieSysteme { chemin: String },
    /// Rien pour cet ordinateur (plateforme non gérée) et rien d'installé.
    NonDisponible { raison: String },
}

/// État du pack, composant par composant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct EtatPack {
    /// Plateforme reconnue (`linux-x64`, …), `None` si non gérée.
    pub plateforme: Option<String>,
    pub node: EtatComposant,
    pub ffmpeg: EtatComposant,
    pub chrome: EtatComposant,
}

/// Étape d'une installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum EtapePack {
    Telechargement,
    Verification,
    Extraction,
    Termine,
}

/// Avancement d'une installation, envoyé à l'interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Progression {
    pub composant: Composant,
    pub etape: EtapePack,
    /// Octets déjà reçus (toutes archives du composant confondues).
    pub octets_recus: u64,
    /// Octets à recevoir au total (0 si inconnu).
    pub octets_total: u64,
}

/// Jeton d'annulation : clonable, partagé entre l'interface et le téléchargement.
#[derive(Debug, Clone, Default)]
pub struct Annulation(Arc<AtomicBool>);

impl Annulation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn annuler(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn est_annulee(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Ce qui peut empêcher une installation. Les messages s'affichent tels quels à la personne.
#[derive(Debug, thiserror::Error)]
pub enum ErreurPack {
    #[error("{} n'est pas disponible pour cet ordinateur ({plateforme}).", composant.nom())]
    NonDisponible {
        composant: Composant,
        plateforme: String,
    },
    #[error("Le téléchargement de {} a échoué : {detail}", composant.nom())]
    Telechargement {
        composant: Composant,
        detail: String,
    },
    #[error(
        "Le fichier téléchargé pour {} est corrompu ou a été modifié (empreinte SHA-256 différente). \
         Il a été supprimé : réessayez.",
        composant.nom()
    )]
    Empreinte { composant: Composant },
    #[error("L'installation de {} a échoué : {detail}", composant.nom())]
    Installation {
        composant: Composant,
        detail: String,
    },
    #[error(
        "L'archive de {} contient un chemin dangereux ({chemin}) : rien n'a été installé.",
        composant.nom()
    )]
    CheminDangereux {
        composant: Composant,
        chemin: String,
    },
    #[error("Le téléchargement de {} a été annulé.", composant.nom())]
    Annule { composant: Composant },
}

// ---------------------------------------------------------------------------------------------
// État et chemins

fn plateforme_de<'a>(
    m: &'a Manifeste,
    c: Composant,
    plateforme: Option<&str>,
) -> Option<&'a PlateformeManifeste> {
    plateforme
        .and_then(|p| m.composant(c).plateformes.get(p))
        .filter(|p| p.disponible())
}

fn dossier_installe(donnees: &Path, c: Composant, version: &str) -> PathBuf {
    donnees
        .join("pack")
        .join(format!("{}-{version}", c.dossier()))
}

/// Exécutables du composant s'il est installé et complet : nom logique vers chemin.
fn installe(
    m: &Manifeste,
    plateforme: Option<&str>,
    donnees: &Path,
    c: Composant,
) -> Option<Vec<(String, PathBuf)>> {
    let plat = plateforme_de(m, c, plateforme)?;
    let dossier = dossier_installe(donnees, c, &m.composant(c).version);
    let mut out = Vec::new();
    for a in &plat.archives {
        for (nom, rel) in &a.executables {
            let chemin = rel.split('/').fold(dossier.clone(), |p, s| p.join(s));
            if !chemin.is_file() {
                return None;
            }
            out.push((nom.clone(), chemin));
        }
    }
    Some(out)
}

fn chemin_systeme(c: Composant, systeme: &RechercheSysteme) -> Option<PathBuf> {
    match c {
        Composant::Node => systeme.trouver("node"),
        Composant::Ffmpeg => systeme.trouver("ffmpeg"),
        Composant::Chrome => systeme.trouver_chrome(),
    }
}

pub(crate) fn etat_avec(
    m: &Manifeste,
    plateforme: Option<&str>,
    donnees: &Path,
    systeme: &RechercheSysteme,
) -> EtatPack {
    let un = |c: Composant| -> EtatComposant {
        if installe(m, plateforme, donnees, c).is_some() {
            return EtatComposant::Installe {
                version: m.composant(c).version.clone(),
            };
        }
        if let Some(p) = chemin_systeme(c, systeme) {
            return EtatComposant::ReplieSysteme {
                chemin: p.to_string_lossy().into_owned(),
            };
        }
        match plateforme_de(m, c, plateforme) {
            Some(p) => EtatComposant::Absent {
                version: m.composant(c).version.clone(),
                taille: p.taille_totale(),
            },
            None => EtatComposant::NonDisponible {
                raison: format!(
                    "{} n'existe pas pour cet ordinateur ({}).",
                    c.nom(),
                    plateforme.unwrap_or("système non géré")
                ),
            },
        }
    };
    EtatPack {
        plateforme: plateforme.map(str::to_owned),
        node: un(Composant::Node),
        ffmpeg: un(Composant::Ffmpeg),
        chrome: un(Composant::Chrome),
    }
}

pub(crate) fn chemins_avec(
    m: &Manifeste,
    plateforme: Option<&str>,
    donnees: &Path,
    systeme: &RechercheSysteme,
) -> Chemins {
    let mut ch = Chemins::default();
    let prendre =
        |c: Composant, nom: &str, repli: &dyn Fn() -> Option<PathBuf>| -> Option<PathBuf> {
            installe(m, plateforme, donnees, c)
                .and_then(|v| v.into_iter().find(|(n, _)| n == nom).map(|(_, p)| p))
                .or_else(repli)
        };
    ch.node = prendre(Composant::Node, "node", &|| systeme.trouver("node"));
    ch.npm = prendre(Composant::Node, "npm", &|| systeme.trouver("npm"));
    ch.ffmpeg = prendre(Composant::Ffmpeg, "ffmpeg", &|| systeme.trouver("ffmpeg"));
    ch.ffprobe = prendre(Composant::Ffmpeg, "ffprobe", &|| systeme.trouver("ffprobe"));
    ch.chrome = prendre(Composant::Chrome, "chrome", &|| systeme.trouver_chrome());
    ch
}

/// État de chaque composant sur cet ordinateur.
pub fn etat(donnees: &Path, systeme: &RechercheSysteme) -> EtatPack {
    etat_avec(manifeste(), plateforme_courante(), donnees, systeme)
}

/// Les exécutables à lancer : ceux du pack, sinon ceux de l'ordinateur.
pub fn chemins(donnees: &Path, systeme: &RechercheSysteme) -> Chemins {
    chemins_avec(manifeste(), plateforme_courante(), donnees, systeme)
}

// ---------------------------------------------------------------------------------------------
// Installation

/// Télécharge, vérifie et installe un composant dans `<donnees>/pack/<composant>-<version>/`.
///
/// Reprend un téléchargement interrompu. Les anciennes versions du composant sont supprimées après
/// une installation réussie. `progression` est appelé depuis un fil secondaire.
pub async fn installer(
    composant: Composant,
    donnees: &Path,
    progression: impl Fn(Progression) + Send + Sync + 'static,
    annulation: Annulation,
) -> Result<(), ErreurPack> {
    let donnees = donnees.to_path_buf();
    tokio::task::spawn_blocking(move || {
        installer_avec(
            manifeste(),
            plateforme_courante(),
            composant,
            &donnees,
            &Reglages::default(),
            &progression,
            &annulation,
        )
    })
    .await
    .map_err(|e| ErreurPack::Installation {
        composant,
        detail: format!("l'installation s'est arrêtée brutalement ({e})"),
    })?
}

pub(crate) fn installer_avec(
    m: &Manifeste,
    plateforme: Option<&str>,
    c: Composant,
    donnees: &Path,
    reglages: &Reglages,
    progression: &(dyn Fn(Progression) + Send + Sync),
    annulation: &Annulation,
) -> Result<(), ErreurPack> {
    let Some(plat) = plateforme_de(m, c, plateforme) else {
        return Err(ErreurPack::NonDisponible {
            composant: c,
            plateforme: plateforme.unwrap_or("système non géré").to_owned(),
        });
    };
    let version = &m.composant(c).version;
    let echec_install = |e: &dyn std::fmt::Display| ErreurPack::Installation {
        composant: c,
        detail: e.to_string(),
    };
    let dossier_pack = donnees.join("pack");
    fs::create_dir_all(&dossier_pack).map_err(|e| echec_install(&e))?;
    let cible = dossier_installe(donnees, c, version);
    let total = plat.taille_totale();
    let emettre = |etape: EtapePack, recus: u64| {
        progression(Progression {
            composant: c,
            etape,
            octets_recus: recus,
            octets_total: total,
        })
    };

    if installe(m, plateforme, donnees, c).is_none() {
        // 1. Téléchargement et vérification de chaque archive.
        let mut fichiers = Vec::new();
        let mut avant = 0u64;
        for a in &plat.archives {
            let partiel = dossier_pack.join(".telechargements").join(format!(
                "{}.{}.partiel",
                a.sha256,
                a.format.extension()
            ));
            let base = avant;
            let mut rapport = |recus: u64| emettre(EtapePack::Telechargement, base + recus);
            reseau::telecharger_depuis(
                &a.adresses(),
                &partiel,
                a.taille,
                &a.sha256,
                reglages,
                annulation,
                &mut rapport,
            )
            .map_err(|e| match e {
                ErreurReseau::Echec(detail) | ErreurReseau::Introuvable(detail) => {
                    ErreurPack::Telechargement {
                        composant: c,
                        detail,
                    }
                }
                ErreurReseau::Empreinte => ErreurPack::Empreinte { composant: c },
                ErreurReseau::Annule => ErreurPack::Annule { composant: c },
            })?;
            avant += a
                .taille
                .max(fs::metadata(&partiel).map(|m| m.len()).unwrap_or(0));
            emettre(EtapePack::Verification, avant);
            fichiers.push(partiel);
        }

        // 2. Extraction dans un dossier temporaire voisin.
        emettre(EtapePack::Extraction, total);
        let temp = tempfile::Builder::new()
            .prefix(&format!(".installation-{}-", c.dossier()))
            .tempdir_in(&dossier_pack)
            .map_err(|e| echec_install(&e))?;
        for (a, fichier) in plat.archives.iter().zip(&fichiers) {
            extraire::extraire(
                fichier,
                a.format,
                a.racine.as_deref(),
                temp.path(),
                annulation,
            )
            .map_err(|e| match e {
                ErreurExtraction::CheminDangereux(chemin) => ErreurPack::CheminDangereux {
                    composant: c,
                    chemin,
                },
                ErreurExtraction::Annule => ErreurPack::Annule { composant: c },
                ErreurExtraction::Autre(detail) => ErreurPack::Installation {
                    composant: c,
                    detail,
                },
            })?;
            for rel in a.executables.values() {
                let chemin = rel
                    .split('/')
                    .fold(temp.path().to_path_buf(), |p, s| p.join(s));
                if !chemin.is_file() {
                    return Err(echec_install(&format!("l'archive ne contient pas {rel}")));
                }
                extraire::rendre_executable(&chemin).map_err(|e| echec_install(&e))?;
            }
        }

        // 3. Renommage : le pack apparaît d'un coup.
        if cible.exists() {
            fs::remove_dir_all(&cible).map_err(|e| echec_install(&e))?;
        }
        let rendu = temp.keep();
        if let Err(e) = fs::rename(&rendu, &cible) {
            let _ = fs::remove_dir_all(&rendu);
            return Err(echec_install(&e));
        }
        for f in &fichiers {
            let _ = fs::remove_file(f);
        }
    }

    // 4. Anciennes versions du composant (et restes d'installations interrompues).
    nettoyer_anciennes(&dossier_pack, c, &cible);
    emettre(EtapePack::Termine, total);
    Ok(())
}

/// Supprime les autres versions de `c` et les dossiers d'installation abandonnés. Sans erreur : un
/// échec ici ne doit pas faire échouer une installation réussie.
fn nettoyer_anciennes(dossier_pack: &Path, c: Composant, garder: &Path) {
    let Ok(entrees) = fs::read_dir(dossier_pack) else {
        return;
    };
    let prefixe = format!("{}-", c.dossier());
    let abandon = format!(".installation-{}-", c.dossier());
    for e in entrees.flatten() {
        let nom = e.file_name().to_string_lossy().into_owned();
        let chemin = e.path();
        if chemin != garder && (nom.starts_with(&prefixe) || nom.starts_with(&abandon)) {
            let _ = fs::remove_dir_all(&chemin);
        }
    }
}
