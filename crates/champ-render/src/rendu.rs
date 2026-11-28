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
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use champ_core::projet::{self, Format};
use champ_core::versions::{self, ErreurVersions, FichierRendu, OrigineVersion, Version};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};

use crate::hyperframes::CommandeHyperframes;
pub use crate::pack::Annulation;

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

/// La demande de la personne.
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
    /// Rendu complet : la version créée, avec ses fichiers.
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
    let par_format = 15.0 + rendue.max(0.0) * coef;
    Duration::from_secs_f64(par_format * demande.formats.len() as f64)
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
    let progression: Arc<dyn Fn(ProgressionRendu) + Send + Sync> = Arc::new(progression);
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
                let options = Options {
                    qualite: "draft",
                    plage: Some(secondes.max(1)),
                    resolution: None,
                };
                rendre_un(
                    cmd,
                    projet,
                    format,
                    &composition,
                    &dossier,
                    &nom,
                    options,
                    &progression,
                    &annulation,
                )
                .await?;
                fichiers.push(format!("rendus/essais/{nom}"));
            }
            Ok(ResultatRendu::Essai { fichiers })
        }
        GenreRendu::Complet => {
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
            let mut finis = 0usize;
            for (format, composition) in compositions {
                let nom = format!("{}.mp4", nom_de_format(format));
                let (qualite, resolution) = match demande.qualite {
                    Qualite::Brouillon => ("draft", None),
                    Qualite::Hd1080 => ("delivery", None),
                    Qualite::Uhd4k => ("delivery", preset_4k(format)),
                };
                let options = Options {
                    qualite,
                    plage: None,
                    resolution,
                };
                let garde = |v: &Version, finis: usize| (finis > 0).then(|| Box::new(v.clone()));
                let fin = rendre_un(
                    cmd,
                    projet,
                    format,
                    &composition,
                    &dossier,
                    &nom,
                    options,
                    &progression,
                    &annulation,
                )
                .await;
                match fin {
                    Ok(taille) => {
                        finis += 1;
                        version = versions::ajouter_fichier(
                            projet,
                            version.numero,
                            FichierRendu {
                                format,
                                fichier: nom,
                                duree_s: None,
                                taille: Some(taille),
                            },
                        )?;
                    }
                    Err(e) => {
                        if finis == 0 {
                            // Pas de version vide : on retire celle qu'on vient de réserver.
                            let _ = fs::remove_dir_all(&dossier);
                        }
                        return Err(avec_version(e, garde(&version, finis)));
                    }
                }
            }
            Ok(ResultatRendu::Version(version))
        }
    }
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
}

/// Rend un format dans `dossier/nom`. Renvoie la taille du fichier. Le fichier partiel est
/// supprimé dans tous les cas d'échec.
#[allow(clippy::too_many_arguments)]
async fn rendre_un(
    cmd: &CommandeHyperframes,
    projet: &Path,
    format: Format,
    composition: &str,
    dossier: &Path,
    nom: &str,
    options: Options,
    progression: &Arc<dyn Fn(ProgressionRendu) + Send + Sync>,
    annulation: &Annulation,
) -> Result<u64, ErreurRendu> {
    let finale = dossier.join(nom);
    let partiel = dossier.join(format!(".{}.partiel.mp4", nom_de_format(format)));
    let _ = fs::remove_file(&partiel);

    let emettre = |etape, fraction: Option<f32>, message: Option<String>| {
        progression(ProgressionRendu {
            format,
            etape,
            fraction,
            message,
        });
    };
    emettre(EtapeRendu::Preparation, Some(0.0), None);

    let mut args: Vec<OsString> = cmd.args.iter().map(OsString::from).collect();
    args.extend(["render".into(), projet.as_os_str().to_owned()]);
    args.extend(["--composition".into(), composition.into()]);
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

    let resultat = lancer(cmd, &args, projet, format, progression, annulation).await;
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
        Ok(_) => emettre(EtapeRendu::Fini, Some(1.0), None),
        Err(ErreurRendu::Annule { .. }) => emettre(EtapeRendu::Echec, None, Some("Annulé.".into())),
        Err(e) => emettre(EtapeRendu::Echec, None, Some(e.to_string())),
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
