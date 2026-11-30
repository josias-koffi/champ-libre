//! Essai court et rendu complet, par la ligne de commande `hyperframes render` (L3.4).
//!
//! # Ce que fait la CLI (hyperframes 0.9.104, lue dans son code)
//!
//! `hyperframes render [dir] --composition <fichier> --output <mp4> …` rend en local (Node, FFmpeg,
//! Chrome sans interface). Options utilisées ici :
//!
//! - `dir` : dossier du projet. Avec `--composition` explicite, `index.html` n'est pas exigé à la
//!   racine. On passe la racine du projet de Champ Libre et `--composition scenes/<fmt>/index.html`,
//!   pour que les chemins `../../sources/…` de la composition restent valables ;
//! - `--output` : fichier de sortie ; `--format mp4` (défaut) ;
//! - `--quality` : `draft`, `looks` (défaut, CRF 16), `delivery` (= `high`), `standard`. On prend
//!   `draft` pour l'essai et `delivery` pour un rendu complet ;
//! - `--start` / `--end` (secondes du film) : rend seulement cette plage, le clip repart à 0 et porte
//!   l'audio de cette partie. **C'est l'essai de 10 s** : `--start 0 --end 10`, sans coupe FFmpeg ;
//! - `--resolution` : préréglage de taille (`landscape-4k`, `portrait-4k`, `square-4k`…), même
//!   rapport d'image que la composition. Il n'existe pas de préréglage 4K pour le 4:5 : la demande
//!   est refusée avant tout lancement. Sans `--resolution`, la CLI garde la taille de la composition ;
//! - `--wait` (défaut) : si un autre rendu du même compte tourne, la CLI attend son tour.
//!
//! Progression : hors terminal, la CLI écrit sur la sortie standard, à chaque avancement, une ligne
//! lisible `  ████░░░  42%  <étape>` puis une ligne machine
//! `@hf-progress {"code":"capture","done":12,"total":300,"pct":42}`. Les codes vus : `extract_video`,
//! `start_browsers`, `capture`, `process_audio`, `encode`, `assemble`. `pct` va de 0 à 100 sur
//! l'ensemble du rendu. On lit la ligne machine, et la ligne lisible seulement si la première n'est
//! jamais apparue. `NO_COLOR=1` est posé pour éviter les codes ANSI. Il n'y a pas de `--json` utile
//! pour un rendu seul (`--json` coupe la progression).
//!
//! Codes de sortie : 0 en cas de succès, 1 en cas d'échec ou d'annulation, les erreurs d'usage
//! sortent aussi en non-zéro. Les messages d'erreur vont sur la sortie d'erreur (ou en cadre sur la
//! sortie standard) : on garde les 50 dernières lignes utiles des deux.
//!
//! Annulation : la CLI intercepte `SIGINT`, `SIGTERM` et `SIGHUP`, arrête ses workers puis écrit
//! « Render cancelled » et sort en 1. Ici, on ne s'en remet pas à elle : on lance le processus dans
//! son propre groupe (Unix) et on envoie `SIGTERM` au groupe, puis `SIGKILL` au groupe (Chrome et
//! workers compris) après 3 s ou dès que le processus principal est parti. Sous Windows :
//! `taskkill /T /F`. Le fichier de sortie est écrit sous un nom provisoire (`.<fmt>.partiel.mp4`),
//! renommé seulement quand le rendu est fini, et supprimé sinon.
//!
//! # Règles
//!
//! - Essai : `rendus/essais/<horodatage>-<fmt>.mp4`, qualité brouillon. Ce n'est pas une version.
//! - Rendu complet : `versions::reserver` (copie de `scenes/`), puis un mp4 par format, l'un après
//!   l'autre, dans `rendus/vN/<fmt>.mp4`, ajouté à `version.json` dès qu'il est fini. Le rendu part
//!   de `scenes/` du projet (identique à la copie qu'on vient de faire) : la copie garde l'historique,
//!   mais ses chemins relatifs vers `sources/` n'y seraient plus valables.
//! - Annulation ou échec : les formats déjà finis restent dans la version. Si aucun n'est fini, la
//!   version réservée est retirée (pas de version vide).
//! - Rien ne s'écrase : un essai du même format dans la même seconde prend un suffixe `-2`, `-3`…

use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use champ_core::projet::{self, Format};
use champ_core::sous_titres::{ecrire_srt, SousTitre};
use champ_core::versions::{self, ErreurVersions, FichierRendu, OrigineVersion, Version};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};

use crate::gravure::{self, ErreurGravure};
use crate::hyperframes::CommandeHyperframes;
pub use crate::pack::Annulation;
use crate::{sous_titres as calcul, transcriptions};

/// Nombre de lignes de sortie de la CLI gardées dans une erreur.
const LIGNES_GARDEES: usize = 50;
/// Délai laissé à la CLI pour s'arrêter d'elle-même avant de tuer le groupe de processus.
const DELAI_ARRET: Duration = Duration::from_secs(3);
/// Durée de l'essai par défaut, en secondes.
pub const DUREE_ESSAI_DEFAUT: u32 = 10;

/// Ce qu'on rend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum GenreRendu {
    /// Les premières secondes seulement, en qualité réduite. Ce n'est pas une version.
    Essai {
        /// Durée de l'essai (10 par défaut).
        secondes: u32,
    },
    /// Le film entier : une nouvelle version.
    Complet,
}

/// Qualité d'un rendu complet. L'essai est toujours en brouillon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Qualite {
    /// Rapide et léger.
    Brouillon,
    /// Qualité de livraison, taille de la composition (1080p).
    Hd1080,
    /// Qualité de livraison en 4K (16:9, 9:16 et 1:1 seulement).
    Uhd4k,
}

/// Comment livrer les sous-titres d'un rendu complet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ModeSousTitres {
    /// Gravés dans le mp4 (second passage FFmpeg).
    Incrustes,
    /// Un `.srt` à côté de chaque mp4.
    Fichier,
    /// Gravés, et un `.srt` à côté.
    LesDeux,
}

impl ModeSousTitres {
    fn incruste(self) -> bool {
        matches!(self, Self::Incrustes | Self::LesDeux)
    }

    fn fichier(self) -> bool {
        matches!(self, Self::Fichier | Self::LesDeux)
    }
}

/// La demande de la personne.
///
/// `sous_titres`, `clips` et `transcription` ne s'appliquent qu'au rendu complet (l'essai les ignore).
/// Ils sont facultatifs : une demande plus ancienne reste valable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DemandeRendu {
    /// Essai ou rendu complet.
    pub genre: GenreRendu,
    /// Formats à rendre, dans l'ordre. Vide : rien à faire, c'est une erreur.
    pub formats: Vec<Format>,
    /// Qualité (ignorée pour un essai).
    pub qualite: Qualite,
    /// Note gardée dans `version.json` (rendu complet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub note: Option<String>,
    /// Sous-titres tirés de la transcription corrigée ; absent : aucun.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sous_titres: Option<ModeSousTitres>,
    /// Noms des clips à rendre en plus des formats (`scenes/clips/<nom>/`, voir [`lister_clips`]).
    /// Vide : aucun clip.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<String>>"))]
    pub clips: Vec<String>,
    /// Joindre les transcriptions des sources utilisées (`transcriptions/…json` et `.txt`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub transcription: bool,
}

/// Étape d'un rendu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum EtapeRendu {
    /// Lancement, extraction des vidéos sources, démarrage des navigateurs.
    Preparation,
    /// Capture des images.
    Capture,
    /// Encodage, son, assemblage.
    Encodage,
    /// Ce format est terminé.
    Fini,
    /// Ce format a échoué ou a été interrompu.
    Echec,
}

/// Avancement d'un format.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ProgressionRendu {
    /// Format en cours.
    pub format: Format,
    /// Nom du clip en cours (`format` est alors celui de sa composition) ; absent pour un format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub clip: Option<String>,
    /// Étape.
    pub etape: EtapeRendu,
    /// Avancement de ce format, de 0 à 1, jamais décroissant. Absent si inconnu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub fraction: Option<f32>,
    /// Texte de la CLI (ou raison d'un échec), tel quel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub message: Option<String>,
}

/// Résultat d'un rendu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ResultatRendu {
    /// Essai : chemins relatifs au projet (`rendus/essais/…`).
    Essai {
        /// Un fichier par format.
        fichiers: Vec<String>,
    },
    /// Rendu complet : la version créée, avec ses vidéos (`fichiers`, clips compris sous `clips/`), ses
    /// annexes (`.srt`, transcriptions) et ses avertissements (« sous-titres partiels : … »).
    Version(Version),
}

/// Ce qui peut empêcher un rendu. Les messages s'affichent tels quels à la personne.
#[derive(Debug, thiserror::Error)]
pub enum ErreurRendu {
    #[error("Aucun format à rendre.")]
    AucunFormat,
    #[error("Le projet est illisible : {0}")]
    Projet(String),
    #[error("Il manque la composition du format {} (cherché : {}).", libelle(*format), cherche.join(", "))]
    CompositionAbsente {
        format: Format,
        cherche: Vec<String>,
    },
    #[error("Le format {} n'existe pas en 4K. Choisis une autre qualité pour ce format.", libelle(*format))]
    QualiteIndisponible { format: Format },
    #[error("Le clip « {nom} » n'existe pas (cherché : {cherche}).")]
    ClipAbsent { nom: String, cherche: String },
    #[error("{message}")]
    Gravure {
        message: String,
        /// Version gardée avec les vidéos déjà finies, s'il y en a.
        version: Option<Box<Version>>,
    },
    #[error("Impossible de lancer HyperFrames ({programme}) : {source}")]
    Lancement {
        programme: String,
        #[source]
        source: std::io::Error,
    },
    #[error("Le rendu {} a échoué{} :\n{sortie}", libelle(*format), code.map(|c| format!(" (code {c})")).unwrap_or_default())]
    Echec {
        format: Format,
        code: Option<i32>,
        /// Dernières lignes écrites par la CLI.
        sortie: String,
        /// Version gardée avec les formats déjà finis, s'il y en a.
        version: Option<Box<Version>>,
    },
    #[error("Le rendu {} n'a produit aucun fichier.", libelle(*format))]
    SortieAbsente {
        format: Format,
        version: Option<Box<Version>>,
    },
    #[error("Rendu annulé.")]
    Annule {
        /// Version gardée avec les formats déjà finis, s'il y en a.
        version: Option<Box<Version>>,
    },
    #[error(transparent)]
    Versions(#[from] ErreurVersions),
    #[error("{contexte} : {source}")]
    Io {
        contexte: String,
        #[source]
        source: std::io::Error,
    },
}

fn io_ctx(contexte: impl Into<String>) -> impl FnOnce(std::io::Error) -> ErreurRendu {
    let contexte = contexte.into();
    move |source| ErreurRendu::Io { contexte, source }
}

/// Rapport d'image d'un format, comme la personne le lit : `16:9`, `9:16`, `1:1`, `4:5`.
fn libelle(f: Format) -> &'static str {
    match f {
        Format::Paysage => "16:9",
        Format::Vertical => "9:16",
        Format::Carre => "1:1",
        Format::Portrait => "4:5",
    }
}

/// Nom court d'un format, sûr dans un chemin : `16x9`, `9x16`, `1x1`, `4x5`.
pub fn nom_de_format(f: Format) -> &'static str {
    match f {
        Format::Paysage => "16x9",
        Format::Vertical => "9x16",
        Format::Carre => "1x1",
        Format::Portrait => "4x5",
    }
}

/// Estimation grossière du temps de calcul (« ≈ N min sur ton ordinateur »).
///
/// Règle : pour chaque format, 15 s de mise en route, plus la durée rendue multipliée par un
/// coefficient (brouillon 0,5 ; 1080p 1,5 ; 4K 5). La durée rendue est `duree_s`, plafonnée aux
/// `secondes` d'un essai. Les formats s'additionnent (ils sont rendus l'un après l'autre).
/// Rendu complet seulement : la gravure des sous-titres ajoute 0,25 s par seconde rendue à chaque
/// vidéo, et chaque clip compte comme 15 s de mise en route plus 30 % d'un format (sa durée n'est pas
/// connue ici : on suppose un clip bien plus court que le film).
/// C'est un ordre de grandeur pour un ordinateur courant, pas une promesse.
pub fn estimer(demande: &DemandeRendu, duree_s: f64) -> Duration {
    let (rendue, coef) = match demande.genre {
        GenreRendu::Essai { secondes } => (duree_s.min(f64::from(secondes)), 0.5),
        GenreRendu::Complet => (
            duree_s,
            match demande.qualite {
                Qualite::Brouillon => 0.5,
                Qualite::Hd1080 => 1.5,
                Qualite::Uhd4k => 5.0,
            },
        ),
    };
    let rendue = rendue.max(0.0);
    let complet = matches!(demande.genre, GenreRendu::Complet);
    let grave = if complet && demande.sous_titres.is_some_and(ModeSousTitres::incruste) {
        0.25 * rendue
    } else {
        0.0
    };
    let par_format = 15.0 + rendue * coef + grave;
    let par_clip = 15.0 + 0.3 * (rendue * coef + grave);
    let clips = if complet { demande.clips.len() } else { 0 };
    Duration::from_secs_f64(par_format * demande.formats.len() as f64 + par_clip * clips as f64)
}

/// Les clips du projet : les dossiers de `scenes/clips/` qui contiennent un `index.html`, par ordre
/// alphabétique. Vide s'il n'y en a pas. Les noms sont ceux à mettre dans [`DemandeRendu::clips`].
pub fn lister_clips(projet: &Path) -> Vec<String> {
    let Ok(lecture) = fs::read_dir(projet.join("scenes").join("clips")) else {
        return Vec::new();
    };
    let mut noms: Vec<String> = lecture
        .flatten()
        .filter(|e| e.path().join("index.html").is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.'))
        .collect();
    noms.sort();
    noms
}

/// Un clip demandé : sa composition doit exister, et son nom ne doit pas sortir de `scenes/clips/`.
fn composition_de_clip(projet: &Path, nom: &str) -> Result<String, ErreurRendu> {
    let composition = format!("scenes/clips/{nom}/index.html");
    let sain = !nom.is_empty()
        && !nom.starts_with('.')
        && !nom.contains(['/', '\\', '\0', ':'])
        && projet.join(&composition).is_file();
    if sain {
        Ok(composition)
    } else {
        Err(ErreurRendu::ClipAbsent {
            nom: nom.to_string(),
            cherche: composition,
        })
    }
}

/// Le format d'une composition, d'après `data-width` et `data-height` de sa racine (le plus proche
/// des quatre ; 16:9 si elles manquent).
fn format_de_composition(projet: &Path, composition: &str) -> Format {
    let html = fs::read_to_string(projet.join(composition)).unwrap_or_default();
    let lire = |attr: &str| -> Option<u32> {
        let i = html.find(&format!("{attr}=\""))? + attr.len() + 2;
        let fin = html[i..].find('"')?;
        html[i..i + fin].trim().parse().ok()
    };
    match (lire("data-width"), lire("data-height")) {
        (Some(l), Some(h)) if l > 0 && h > 0 => gravure::format_des_dimensions(l, h),
        _ => Format::Paysage,
    }
}

/// Une vidéo à rendre : un format, ou un clip.
struct Unite {
    format: Format,
    clip: Option<String>,
    /// Composition à rendre, relative au projet.
    composition: String,
    /// Dossier de sortie.
    dossier: PathBuf,
    /// Nom du mp4 dans `dossier`.
    nom: String,
    /// Chemin du mp4 relatif à `rendus/vN` (`16x9.mp4`, `clips/x.mp4`).
    rel: String,
    /// Nom du fichier provisoire (caché, dans `dossier`).
    partiel: String,
}

type Rapport = Arc<dyn Fn(ProgressionRendu) + Send + Sync>;

impl Unite {
    fn emettre(
        &self,
        progression: &Rapport,
        etape: EtapeRendu,
        fraction: Option<f32>,
        message: Option<String>,
    ) {
        progression(ProgressionRendu {
            format: self.format,
            clip: self.clip.clone(),
            etape,
            fraction,
            message,
        });
    }

    /// Libellé pour la personne : « 16:9 » ou « clip x ».
    fn libelle(&self) -> String {
        match &self.clip {
            Some(c) => format!("le clip « {c} »"),
            None => libelle(self.format).to_string(),
        }
    }
}

/// Lance l'essai ou le rendu complet. Les formats sont rendus l'un après l'autre.
///
/// `progression` reçoit l'avancement de chaque format (étapes `Preparation` à `Fini`, ou `Echec`).
/// Annulation : voir la doc du module.
pub async fn rendre(
    cmd: &CommandeHyperframes,
    projet: &Path,
    demande: DemandeRendu,
    progression: impl Fn(ProgressionRendu) + Send + Sync + 'static,
    annulation: Annulation,
) -> Result<ResultatRendu, ErreurRendu> {
    let progression: Rapport = Arc::new(progression);
    let formats = formats_uniques(&demande.formats);
    if formats.is_empty() {
        return Err(ErreurRendu::AucunFormat);
    }
    let compositions = compositions_de(projet, &formats)?;
    let essai = matches!(demande.genre, GenreRendu::Essai { .. });
    if !essai && demande.qualite == Qualite::Uhd4k {
        if let Some(f) = formats.iter().find(|f| preset_4k(**f).is_none()) {
            return Err(ErreurRendu::QualiteIndisponible { format: *f });
        }
    }
    if annulation.est_annulee() {
        return Err(ErreurRendu::Annule { version: None });
    }

    match demande.genre {
        GenreRendu::Essai { secondes } => {
            let dossier = projet.join("rendus").join("essais");
            fs::create_dir_all(&dossier)
                .map_err(io_ctx(format!("création de {}", dossier.display())))?;
            let horodatage = horodatage_utc();
            let mut fichiers = Vec::new();
            for (format, composition) in compositions {
                let nom = nom_unique(&dossier, &format!("{horodatage}-{}", nom_de_format(format)));
                let unite = Unite {
                    format,
                    clip: None,
                    composition,
                    dossier: dossier.clone(),
                    rel: format!("rendus/essais/{nom}"),
                    partiel: format!(".{}.partiel.mp4", nom_de_format(format)),
                    nom,
                };
                let options = Options {
                    qualite: "draft",
                    plage: Some(secondes.max(1)),
                    resolution: None,
                    part_hyperframes: 1.0,
                };
                rendre_un(cmd, projet, &unite, options, &progression, &annulation).await?;
                unite.emettre(&progression, EtapeRendu::Fini, Some(1.0), None);
                fichiers.push(unite.rel);
            }
            Ok(ResultatRendu::Essai { fichiers })
        }
        GenreRendu::Complet => {
            rendre_complet(
                cmd,
                projet,
                &demande,
                compositions,
                &progression,
                &annulation,
            )
            .await
        }
    }
}

/// Programme d'un outil FFmpeg : la variable posée par `hyperframes::commande`, sinon le nom seul.
fn outil(cmd: &CommandeHyperframes, variable: &str, nom: &str) -> PathBuf {
    cmd.env
        .iter()
        .find(|(k, _)| k == variable)
        .map_or_else(|| PathBuf::from(nom), |(_, v)| PathBuf::from(v))
}

fn erreur_gravure(e: ErreurGravure) -> ErreurRendu {
    match e {
        ErreurGravure::Annule => ErreurRendu::Annule { version: None },
        autre => ErreurRendu::Gravure {
            message: autre.to_string(),
            version: None,
        },
    }
}

/// Part de l'avancement d'un format donnée à HyperFrames quand une gravure suit (le reste va à FFmpeg).
const PART_HYPERFRAMES_AVEC_GRAVURE: f32 = 0.85;

async fn rendre_complet(
    cmd: &CommandeHyperframes,
    projet: &Path,
    demande: &DemandeRendu,
    compositions: Vec<(Format, String)>,
    progression: &Rapport,
    annulation: &Annulation,
) -> Result<ResultatRendu, ErreurRendu> {
    let ffmpeg = outil(cmd, "HYPERFRAMES_FFMPEG_PATH", "ffmpeg");
    let ffprobe = outil(cmd, "HYPERFRAMES_FFPROBE_PATH", "ffprobe");
    let mode = demande.sous_titres;
    let incruste = mode.is_some_and(ModeSousTitres::incruste);

    // Tout est vérifié avant de réserver la version.
    let mut unites_clips: Vec<(String, String)> = Vec::new();
    for nom in &demande.clips {
        if unites_clips.iter().any(|(n, _)| n == nom) {
            continue;
        }
        unites_clips.push((nom.clone(), composition_de_clip(projet, nom)?));
    }
    if incruste {
        gravure::verifier_libass(&ffmpeg)
            .await
            .map_err(erreur_gravure)?;
    }

    let projet_buf = projet.to_path_buf();
    let note = demande.note.clone();
    let mut version = tokio::task::spawn_blocking(move || {
        versions::reserver(&projet_buf, OrigineVersion::Rendu, note)
    })
    .await
    .map_err(|e| ErreurRendu::Io {
        contexte: "réservation de la version".into(),
        source: std::io::Error::other(e.to_string()),
    })??;
    let dossier = projet.join("rendus").join(format!("v{}", version.numero));

    let mut unites: Vec<Unite> = Vec::new();
    for (format, composition) in compositions {
        unites.push(Unite {
            format,
            clip: None,
            composition,
            dossier: dossier.clone(),
            nom: format!("{}.mp4", nom_de_format(format)),
            rel: format!("{}.mp4", nom_de_format(format)),
            partiel: format!(".{}.partiel.mp4", nom_de_format(format)),
        });
    }
    if !unites_clips.is_empty() {
        fs::create_dir_all(dossier.join("clips"))
            .map_err(io_ctx("création du dossier des clips"))?;
    }
    for (nom, composition) in unites_clips {
        unites.push(Unite {
            format: format_de_composition(projet, &composition),
            composition,
            dossier: dossier.join("clips"),
            rel: format!("clips/{nom}.mp4"),
            partiel: format!(".clip-{nom}.partiel.mp4"),
            nom: format!("{nom}.mp4"),
            clip: Some(nom),
        });
    }

    let analyser = mode.is_some() || demande.transcription;
    let mut sources: Vec<String> = Vec::new();
    // Une erreur sort de la boucle : `finis` (l'indice) est le nombre de vidéos déjà finies.
    for (finis, unite) in unites.iter().enumerate() {
        let garde = |v: &Version, finis: usize| (finis > 0).then(|| Box::new(v.clone()));
        let echec = |e: ErreurRendu, v: &Version, finis: usize| {
            if finis == 0 {
                // Pas de version vide : on retire celle qu'on vient de réserver.
                let _ = fs::remove_dir_all(&dossier);
            }
            avec_version(e, garde(v, finis))
        };

        // Sous-titres : calculés sur la copie de `scenes/` de la version, avant le rendu.
        let mut avertissements: Vec<String> = Vec::new();
        let mut sous_titres: Vec<SousTitre> = Vec::new();
        if analyser {
            let (base, p, comp) = (
                dossier.clone(),
                projet.to_path_buf(),
                unite.composition.clone(),
            );
            let regles = calcul::regles_pour(unite.format);
            let sonde = ffprobe.clone();
            let calcule = tokio::task::spawn_blocking(move || {
                calcul::calculer(&base, &p, &comp, &regles, Some(&sonde))
            })
            .await
            .map_err(|e| ErreurRendu::Io {
                contexte: "calcul des sous-titres".into(),
                source: std::io::Error::other(e.to_string()),
            })?;
            for s in calcule.sources {
                if !sources.contains(&s) {
                    sources.push(s);
                }
            }
            avertissements = calcule.avertissements;
            if mode.is_some() {
                sous_titres = calcule.sous_titres;
                if sous_titres.is_empty() && avertissements.is_empty() {
                    avertissements.push(format!(
                        "Aucun sous-titre pour {} : les sources n'ont pas de parole transcrite.",
                        unite.libelle()
                    ));
                }
            }
        }
        let a_graver = incruste && !sous_titres.is_empty();

        let (qualite, resolution) = match demande.qualite {
            Qualite::Brouillon => ("draft", None),
            Qualite::Hd1080 => ("delivery", None),
            Qualite::Uhd4k => ("delivery", preset_4k(unite.format)),
        };
        let options = Options {
            qualite,
            plage: None,
            resolution,
            part_hyperframes: if a_graver {
                PART_HYPERFRAMES_AVEC_GRAVURE
            } else {
                1.0
            },
        };
        let taille = match rendre_un(cmd, projet, unite, options, progression, annulation).await {
            Ok(t) => t,
            Err(e) => return Err(echec(e, &version, finis)),
        };

        let mp4 = unite.dossier.join(&unite.nom);
        let mut taille = taille;
        if a_graver {
            let suite = |f: f32| {
                let fraction =
                    PART_HYPERFRAMES_AVEC_GRAVURE + (1.0 - PART_HYPERFRAMES_AVEC_GRAVURE) * f;
                unite.emettre(
                    progression,
                    EtapeRendu::Encodage,
                    Some(fraction.min(0.99)),
                    Some("Gravure des sous-titres…".into()),
                );
            };
            suite(0.0);
            let fin = gravure::graver(
                &ffmpeg,
                &ffprobe,
                &mp4,
                &sous_titres,
                demande.qualite,
                suite,
                annulation,
            )
            .await;
            if let Err(e) = fin {
                let _ = fs::remove_file(&mp4);
                let e = erreur_gravure(e);
                match &e {
                    ErreurRendu::Annule { .. } => {
                        unite.emettre(progression, EtapeRendu::Echec, None, Some("Annulé.".into()));
                    }
                    autre => unite.emettre(
                        progression,
                        EtapeRendu::Echec,
                        None,
                        Some(autre.to_string()),
                    ),
                }
                return Err(echec(e, &version, finis));
            }
            taille = fs::metadata(&mp4).map_or(taille, |m| m.len());
        }
        unite.emettre(progression, EtapeRendu::Fini, Some(1.0), None);

        let mut annexes = Vec::new();
        if mode.is_some_and(ModeSousTitres::fichier) && !sous_titres.is_empty() {
            let rel_srt = format!("{}.srt", unite.rel.trim_end_matches(".mp4"));
            let srt = dossier.join(&rel_srt);
            match fs::write(&srt, ecrire_srt(&sous_titres)) {
                Ok(()) => annexes.push(rel_srt),
                Err(e) => avertissements.push(format!(
                    "Impossible d'écrire les sous-titres de {} : {e}.",
                    unite.libelle()
                )),
            }
        }
        version = versions::ajouter_fichier(
            projet,
            version.numero,
            FichierRendu {
                format: unite.format,
                fichier: unite.rel.clone(),
                duree_s: None,
                taille: Some(taille),
            },
        )?;
        version = versions::ajouter_annexes(projet, version.numero, &annexes, &avertissements)?;
    }

    if demande.transcription {
        let (p, d, s) = (projet.to_path_buf(), dossier.clone(), sources);
        let (fichiers, avertissements) =
            tokio::task::spawn_blocking(move || transcriptions::copier(&p, &d, &s))
                .await
                .map_err(|e| ErreurRendu::Io {
                    contexte: "copie des transcriptions".into(),
                    source: std::io::Error::other(e.to_string()),
                })?;
        let mut avertissements = avertissements;
        if fichiers.is_empty() && avertissements.is_empty() {
            avertissements
                .push("Aucune source dans le film : pas de transcription à joindre.".into());
        }
        version = versions::ajouter_annexes(projet, version.numero, &fichiers, &avertissements)?;
    }
    Ok(ResultatRendu::Version(version))
}

fn avec_version(e: ErreurRendu, v: Option<Box<Version>>) -> ErreurRendu {
    match e {
        ErreurRendu::Echec {
            format,
            code,
            sortie,
            ..
        } => ErreurRendu::Echec {
            format,
            code,
            sortie,
            version: v,
        },
        ErreurRendu::SortieAbsente { format, .. } => {
            ErreurRendu::SortieAbsente { format, version: v }
        }
        ErreurRendu::Annule { .. } => ErreurRendu::Annule { version: v },
        ErreurRendu::Gravure { message, .. } => ErreurRendu::Gravure {
            message,
            version: v,
        },
        autre => autre,
    }
}

fn formats_uniques(formats: &[Format]) -> Vec<Format> {
    let mut vus = Vec::new();
    for f in formats {
        if !vus.contains(f) {
            vus.push(*f);
        }
    }
    vus
}

/// Préréglage `--resolution` 4K de la CLI, s'il existe pour ce format.
fn preset_4k(f: Format) -> Option<&'static str> {
    match f {
        Format::Paysage => Some("landscape-4k"),
        Format::Vertical => Some("portrait-4k"),
        Format::Carre => Some("square-4k"),
        Format::Portrait => None,
    }
}

/// Composition d'un format : voir [`compositions_de`].
pub(crate) fn composition_du_format(projet: &Path, format: Format) -> Result<String, ErreurRendu> {
    compositions_de(projet, &[format]).map(|mut v| v.remove(0).1)
}

/// Composition de chaque format : `scenes/<fmt>/index.html`, ou `scenes/index.html` pour le format
/// principal (le premier de `projet.json`). Tout est vérifié avant de lancer quoi que ce soit.
fn compositions_de(
    projet: &Path,
    formats: &[Format],
) -> Result<Vec<(Format, String)>, ErreurRendu> {
    let principal = projet::lire(projet)
        .map_err(|e| ErreurRendu::Projet(e.to_string()))?
        .formats
        .first()
        .copied();
    let mut sortie = Vec::new();
    for &format in formats {
        let propre = format!("scenes/{}/index.html", nom_de_format(format));
        if projet.join(&propre).is_file() {
            sortie.push((format, propre));
            continue;
        }
        let mut cherche = vec![propre];
        if Some(format) == principal {
            let general = "scenes/index.html".to_string();
            if projet.join(&general).is_file() {
                sortie.push((format, general));
                continue;
            }
            cherche.push(general);
        }
        return Err(ErreurRendu::CompositionAbsente { format, cherche });
    }
    Ok(sortie)
}

struct Options {
    qualite: &'static str,
    /// Essai : durée en secondes (`--start 0 --end N`).
    plage: Option<u32>,
    resolution: Option<&'static str>,
    /// Part de la barre donnée à HyperFrames (1 : tout ; moins : une gravure suit).
    part_hyperframes: f32,
}

/// Rend une vidéo dans `unite.dossier/unite.nom`. Renvoie la taille du fichier. Le fichier partiel est
/// supprimé dans tous les cas d'échec. L'étape `Fini` est émise par l'appelant (une gravure peut suivre) ;
/// l'échec, lui, est annoncé ici.
async fn rendre_un(
    cmd: &CommandeHyperframes,
    projet: &Path,
    unite: &Unite,
    options: Options,
    progression: &Rapport,
    annulation: &Annulation,
) -> Result<u64, ErreurRendu> {
    let format = unite.format;
    let finale = unite.dossier.join(&unite.nom);
    let partiel = unite.dossier.join(&unite.partiel);
    let _ = fs::remove_file(&partiel);

    unite.emettre(progression, EtapeRendu::Preparation, Some(0.0), None);

    // La progression de la CLI porte le nom du clip et ne remplit que sa part de la barre.
    let part = options.part_hyperframes;
    let clip = unite.clip.clone();
    let suite = progression.clone();
    let progression_cli: Rapport = Arc::new(move |mut p: ProgressionRendu| {
        p.clip.clone_from(&clip);
        p.fraction = p.fraction.map(|f| f * part);
        suite(p);
    });

    let mut args: Vec<OsString> = cmd.args.iter().map(OsString::from).collect();
    args.extend(["render".into(), projet.as_os_str().to_owned()]);
    args.extend(["--composition".into(), unite.composition.clone().into()]);
    args.extend(["--output".into(), partiel.as_os_str().to_owned()]);
    args.extend([
        "--format".into(),
        "mp4".into(),
        "--quality".into(),
        options.qualite.into(),
    ]);
    if let Some(s) = options.plage {
        args.extend([
            "--start".into(),
            "0".into(),
            "--end".into(),
            s.to_string().into(),
        ]);
    }
    if let Some(r) = options.resolution {
        args.extend(["--resolution".into(), r.into()]);
    }

    let resultat = lancer(cmd, &args, projet, format, &progression_cli, annulation).await;
    let issue = match resultat {
        Ok(()) => match fs::metadata(&partiel) {
            Ok(m) if m.len() > 0 => fs::rename(&partiel, &finale)
                .map(|()| m.len())
                .map_err(io_ctx(format!("écriture de {}", finale.display()))),
            _ => Err(ErreurRendu::SortieAbsente {
                format,
                version: None,
            }),
        },
        Err(e) => Err(e),
    };
    let _ = fs::remove_file(&partiel);
    match &issue {
        Ok(_) => {}
        Err(ErreurRendu::Annule { .. }) => {
            unite.emettre(progression, EtapeRendu::Echec, None, Some("Annulé.".into()));
        }
        Err(e) => unite.emettre(progression, EtapeRendu::Echec, None, Some(e.to_string())),
    }
    issue
}

type Queue = Arc<Mutex<VecDeque<String>>>;

fn garder(queue: &Queue, ligne: String) {
    if ligne.trim().is_empty() {
        return;
    }
    if let Ok(mut q) = queue.lock() {
        if q.len() >= LIGNES_GARDEES {
            q.pop_front();
        }
        q.push_back(ligne);
    }
}

/// Lance la CLI et attend sa fin, en relayant la progression et en surveillant l'annulation.
async fn lancer(
    cmd: &CommandeHyperframes,
    args: &[OsString],
    projet: &Path,
    format: Format,
    progression: &Arc<dyn Fn(ProgressionRendu) + Send + Sync>,
    annulation: &Annulation,
) -> Result<(), ErreurRendu> {
    let mut commande = Command::new(&cmd.programme);
    commande
        .args(args)
        .current_dir(projet)
        .env("NO_COLOR", "1")
        .envs(cmd.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    commande.process_group(0);
    #[cfg(windows)]
    commande.creation_flags(0x0800_0000); // CREATE_NO_WINDOW

    let mut enfant = commande.spawn().map_err(|source| ErreurRendu::Lancement {
        programme: cmd.programme.display().to_string(),
        source,
    })?;
    let queue: Queue = Arc::default();
    let stdout = enfant.stdout.take().expect("stdout demandé");
    let stderr = enfant.stderr.take().expect("stderr demandé");
    let lecture_out = tokio::spawn(lire_sortie(
        stdout,
        format,
        progression.clone(),
        queue.clone(),
    ));
    let lecture_err = tokio::spawn(lire_erreurs(stderr, queue.clone()));

    let fin = loop {
        tokio::select! {
            r = enfant.wait() => break Some(r),
            () = tokio::time::sleep(Duration::from_millis(100)) => {
                if annulation.est_annulee() { break None; }
            }
        }
    };
    let statut = match fin {
        Some(r) => {
            // Au cas où des enfants survivraient au processus principal (Chrome).
            if let Some(pid) = enfant.id() {
                signaler(pid, true).await;
            }
            Some(r.map_err(io_ctx("attente de HyperFrames"))?)
        }
        None => {
            arreter_arbre(&mut enfant).await;
            None
        }
    };
    for t in [lecture_out, lecture_err] {
        if tokio::time::timeout(Duration::from_secs(2), t)
            .await
            .is_err()
        {
            // Un petit-enfant échappé garde le tube ouvert : on n'attend pas plus.
        }
    }
    match statut {
        None => Err(ErreurRendu::Annule { version: None }),
        Some(s) if s.success() => Ok(()),
        Some(s) => {
            let sortie = queue
                .lock()
                .map(|q| q.iter().cloned().collect::<Vec<_>>().join("\n"))
                .unwrap_or_default();
            Err(ErreurRendu::Echec {
                format,
                code: s.code(),
                sortie,
                version: None,
            })
        }
    }
}

/// Arrête le processus et tout son groupe : `TERM`, puis `KILL` après le délai.
async fn arreter_arbre(enfant: &mut Child) {
    let Some(pid) = enfant.id() else { return };
    signaler(pid, false).await;
    if tokio::time::timeout(DELAI_ARRET, enfant.wait())
        .await
        .is_err()
    {
        signaler(pid, true).await;
        let _ = enfant.kill().await;
    } else {
        signaler(pid, true).await;
    }
}

/// Envoie un signal au groupe de processus (Unix) ou à l'arbre (Windows). Sans shell.
async fn signaler(pid: u32, dur: bool) {
    #[cfg(unix)]
    let mut c = {
        let mut c = Command::new("kill");
        c.args([
            "-s",
            if dur { "KILL" } else { "TERM" },
            "--",
            &format!("-{pid}"),
        ]);
        c
    };
    #[cfg(windows)]
    let mut c = {
        let _ = dur;
        let mut c = Command::new("taskkill");
        c.args(["/PID", &pid.to_string(), "/T", "/F"]);
        c
    };
    let _ = c
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
}

async fn lire_erreurs(flux: impl AsyncRead + Unpin, queue: Queue) {
    let mut lignes = BufReader::new(flux).lines();
    while let Ok(Some(l)) = lignes.next_line().await {
        garder(&queue, sans_ansi(&l));
    }
}

/// État de lecture de la progression d'un format.
struct Suivi {
    format: Format,
    etape: EtapeRendu,
    maxi: f32,
    machine_vue: bool,
}

async fn lire_sortie(
    flux: impl AsyncRead + Unpin,
    format: Format,
    progression: Arc<dyn Fn(ProgressionRendu) + Send + Sync>,
    queue: Queue,
) {
    let mut suivi = Suivi {
        format,
        etape: EtapeRendu::Preparation,
        maxi: 0.0,
        machine_vue: false,
    };
    let mut lignes = BufReader::new(flux).lines();
    while let Ok(Some(brute)) = lignes.next_line().await {
        let ligne = sans_ansi(&brute);
        match lire_ligne(&ligne, &mut suivi) {
            Some(p) => progression(p),
            None => garder(&queue, ligne),
        }
    }
}

/// Interprète une ligne de la CLI. `None` : ce n'est pas de la progression.
fn lire_ligne(ligne: &str, suivi: &mut Suivi) -> Option<ProgressionRendu> {
    let t = ligne.trim();
    if let Some(json) = t.strip_prefix("@hf-progress ") {
        let v: serde_json::Value = serde_json::from_str(json).ok()?;
        suivi.machine_vue = true;
        suivi.etape = match v.get("code").and_then(|c| c.as_str()) {
            Some("capture") => EtapeRendu::Capture,
            Some("encode" | "assemble" | "process_audio") => EtapeRendu::Encodage,
            _ => EtapeRendu::Preparation,
        };
        let pct = v.get("pct").and_then(serde_json::Value::as_f64)?;
        return Some(suivi.produire(pct, None));
    }
    let i = t.find('%')?;
    let chiffres: String = t[..i]
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let pct: f64 = chiffres.parse().ok()?;
    let message = t[i + 1..].trim().to_string();
    if suivi.machine_vue {
        return None; // La ligne machine du même avancement a déjà tout dit.
    }
    let bas = message.to_lowercase();
    suivi.etape = if bas.contains("encod") || bas.contains("assembl") || bas.contains("audio") {
        EtapeRendu::Encodage
    } else if bas.contains("captur") || bas.contains("frame") {
        EtapeRendu::Capture
    } else {
        EtapeRendu::Preparation
    };
    Some(suivi.produire(pct, (!message.is_empty()).then_some(message)))
}

impl Suivi {
    fn produire(&mut self, pct: f64, message: Option<String>) -> ProgressionRendu {
        let f = ((pct / 100.0) as f32).clamp(0.0, 0.99);
        self.maxi = self.maxi.max(f);
        ProgressionRendu {
            format: self.format,
            clip: None,
            etape: self.etape,
            fraction: Some(self.maxi),
            message,
        }
    }
}

/// Retire les séquences ANSI (`ESC [ … lettre`).
fn sans_ansi(s: &str) -> String {
    let mut sortie = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for d in it.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            sortie.push(c);
        }
    }
    sortie
}

/// `AAAAMMJJ-HHMMSS`, en UTC.
fn horodatage_utc() -> String {
    let s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (jours, reste) = ((s / 86_400) as i64, s % 86_400);
    // Jour civil depuis l'époque (algorithme de H. Hinnant).
    let z = jours + 719_468;
    let ere = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let jour = doy - (153 * mp + 2) / 5 + 1;
    let mois = if mp < 10 { mp + 3 } else { mp - 9 };
    let annee = yoe + ere * 400 + i64::from(mois <= 2);
    format!(
        "{annee:04}{mois:02}{jour:02}-{:02}{:02}{:02}",
        reste / 3600,
        reste % 3600 / 60,
        reste % 60
    )
}

/// `<base>.mp4`, ou `<base>-2.mp4`… si le nom est pris : rien ne s'écrase.
fn nom_unique(dossier: &Path, base: &str) -> String {
    let mut n = 1;
    loop {
        let nom = if n == 1 {
            format!("{base}.mp4")
        } else {
            format!("{base}-{n}.mp4")
        };
        if !dossier.join(&nom).exists() {
            return nom;
        }
        n += 1;
    }
}
