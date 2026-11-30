//! Génération : l'appel d'un fournisseur, de la demande au fichier écrit sur le disque.
//!
//! Tout est **bloquant** : l'app appelle [`generer`] dans un thread. Les appels passent par le Vercel AI SDK,
//! dans un petit script Node lancé par le cœur (`crate::sdk`) ; seul [`tester_cle`] reste en Rust (une
//! requête HTTP).
//!
//! # Choix
//!
//! - **Destination** : l'appelant donne un chemin **sans extension** ; l'extension vient du type MIME rendu,
//!   et [`Resultat::fichier`] dit le chemin final. Le script écrit `<destination>.partiel` puis renomme.
//! - **Images de référence** : lues par le script depuis le disque (chemins), envoyées en ligne.
//! - **Clé** : passée au script par l'**entrée standard** (jamais en argument, en variable d'environnement,
//!   dans un fichier ou un journal). Les messages du script en sont nettoyés, et le cœur le refait.
//! - **Annulation** : le cœur ferme l'entrée du script (il annule alors la requête en cours) ; sans réponse
//!   sous 3 s, il tue le processus.
//! - **Nombre d'images** : transmis au fournisseur, mais [`Resultat`] ne rend que le premier fichier.
//! - **Outils** : sans configuration ([`crate::configurer_sdk`]) ni installation ([`crate::installer_sdk`]),
//!   [`ErreurGeneration::OutilsAbsents`].

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use champ_core::budget::Montant;
use serde::Serialize;

use crate::description::{Fournisseur, Modele, Paquet, Protocole, Usage};
use crate::http::Http;
use crate::sdk::{self, EnvironnementSdk};

/// Drapeau d'annulation : clonable, partagé entre l'interface et le thread de génération.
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

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "etape", rename_all = "snake_case")]
pub enum Etape {
    /// La demande attend son tour chez le fournisseur.
    EnFile { position: Option<u32> },
    /// Le fournisseur travaille (ou, pour un appel direct, l'appel est parti).
    EnCours { pourcent: Option<f32> },
    /// Le fichier est en cours d'écriture sur le disque.
    Telechargement,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Avancement {
    pub etape: Etape,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct DemandeGeneration {
    pub usage: Option<Usage>,
    /// Le prompt, ou le texte à dire.
    pub texte: String,
    pub duree_s: Option<f64>,
    /// `16:9`, `9:16`…
    pub format: Option<String>,
    pub voix: Option<String>,
    /// Images de référence locales : lues, puis envoyées.
    pub images: Vec<PathBuf>,
    pub nb_images: Option<u32>,
    /// Vidéo avec le son du modèle : remplace `"{son}"` dans `options_fournisseur` (faux si `None`).
    pub son: Option<bool>,
}

impl DemandeGeneration {
    pub fn pour(usage: Usage, texte: impl Into<String>) -> Self {
        DemandeGeneration {
            usage: Some(usage),
            texte: texte.into(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resultat {
    /// Le fichier écrit : `<destination>.<extension>`.
    pub fichier: PathBuf,
    /// Sans le point : `mp4`, `png`, `wav`…
    pub extension: String,
    pub type_mime: String,
    /// Coût réel quand le fournisseur le rend (OpenRouter).
    pub cout_reel: Option<Montant>,
    /// Identifiant de la tâche chez le fournisseur (fal : `request_id`).
    pub identifiant_tache: Option<String>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ErreurGeneration {
    #[error("la clé est refusée par {fournisseur}")]
    CleRefusee { fournisseur: String },
    #[error("{fournisseur} a atteint une limite ou un quota (trop de demandes, ou crédit épuisé){}", detail_suite(.detail))]
    Limite { fournisseur: String, detail: String },
    #[error("{fournisseur} a refusé le contenu{}", detail_suite(.detail))]
    ContenuRefuse { fournisseur: String, detail: String },
    #[error("{fournisseur} a répondu {statut}{}", detail_suite(.detail))]
    Refus {
        fournisseur: String,
        statut: u16,
        detail: String,
    },
    #[error("réponse inattendue de {fournisseur} : {detail}")]
    ReponseInattendue { fournisseur: String, detail: String },
    #[error("{fournisseur} est injoignable : {detail}")]
    Reseau { fournisseur: String, detail: String },
    #[error("délai dépassé : pas de résultat après {secondes} s")]
    DelaiDepasse { secondes: u64 },
    #[error("génération annulée")]
    Annulee,
    #[error("image de référence illisible ({}) : {detail}", chemin.display())]
    ImageIllisible { chemin: PathBuf, detail: String },
    #[error("écriture du fichier impossible : {0}")]
    Fichier(String),
    #[error("demande impossible : {0}")]
    Demande(String),
    #[error("Je dois d'abord préparer les outils de génération (une seule fois).")]
    OutilsAbsents,
}

fn detail_suite(detail: &str) -> String {
    if detail.is_empty() {
        String::new()
    } else {
        format!(" : {detail}")
    }
}

/// Délais d'une génération.
#[derive(Debug, Clone)]
pub struct Reglages {
    /// Pause entre deux interrogations du fournisseur (vidéo).
    pub intervalle: Duration,
    /// Temps maximal d'attente d'un résultat.
    pub delai_max: Duration,
    pub delai_connexion: Duration,
    /// Temps maximal sans réponse sur la requête du test de clé.
    pub delai_reponse: Duration,
}

impl Reglages {
    pub fn pour(usage: Usage) -> Self {
        Reglages {
            intervalle: Duration::from_secs(2),
            delai_max: match usage {
                Usage::Video => Duration::from_secs(15 * 60),
                _ => Duration::from_secs(5 * 60),
            },
            delai_connexion: Duration::from_secs(20),
            delai_reponse: Duration::from_secs(180),
        }
    }
}

/// Génère avec les réglages par défaut de l'usage du modèle. Voir [`generer_avec`].
pub fn generer(
    fournisseur: &Fournisseur,
    modele: &Modele,
    cle: &str,
    demande: &DemandeGeneration,
    destination: &Path,
    suivi: &mut dyn FnMut(Avancement),
    annulation: &Annulation,
) -> Result<Resultat, ErreurGeneration> {
    generer_avec(
        fournisseur,
        modele,
        cle,
        demande,
        destination,
        suivi,
        annulation,
        &Reglages::pour(modele.usage),
    )
}

/// Génère un fichier (vidéo, image ou voix) et l'écrit à `destination` + extension, avec l'environnement
/// du SDK configuré par [`crate::configurer_sdk`].
#[allow(clippy::too_many_arguments)]
pub fn generer_avec(
    fournisseur: &Fournisseur,
    modele: &Modele,
    cle: &str,
    demande: &DemandeGeneration,
    destination: &Path,
    suivi: &mut dyn FnMut(Avancement),
    annulation: &Annulation,
    reglages: &Reglages,
) -> Result<Resultat, ErreurGeneration> {
    let environnement = sdk::environnement_configure();
    generer_dans(
        environnement.as_ref(),
        fournisseur,
        modele,
        cle,
        demande,
        destination,
        suivi,
        annulation,
        reglages,
    )
}

/// Comme [`generer_avec`], avec un environnement du SDK donné au lieu de l'environnement global (tests).
#[allow(clippy::too_many_arguments)]
pub fn generer_dans(
    environnement: Option<&EnvironnementSdk>,
    fournisseur: &Fournisseur,
    modele: &Modele,
    cle: &str,
    demande: &DemandeGeneration,
    destination: &Path,
    suivi: &mut dyn FnMut(Avancement),
    annulation: &Annulation,
    reglages: &Reglages,
) -> Result<Resultat, ErreurGeneration> {
    if modele.usage == Usage::Transcription {
        return Err(ErreurGeneration::Demande(
            "la transcription se fait en local, pas par ce protocole".into(),
        ));
    }
    if let Some(u) = demande.usage {
        if u != modele.usage {
            return Err(ErreurGeneration::Demande(format!(
                "le modèle « {} » sert à l'usage « {} », pas « {} »",
                modele.id,
                modele.usage.nom(),
                u.nom()
            )));
        }
    }
    if annulation.est_annulee() {
        return Err(ErreurGeneration::Annulee);
    }
    for image in &demande.images {
        verifier_image(image)?;
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|e| ErreurGeneration::Fichier(e.to_string()))?;
    }
    match fournisseur.protocole {
        Protocole::AiSdk => sdk::generer(
            environnement,
            &sdk::Appel {
                fournisseur,
                modele,
                cle,
                demande,
                destination,
                reglages,
            },
            suivi,
            annulation,
        ),
    }
}

/// Une image de référence doit être lisible et d'un format que les fournisseurs prennent.
fn verifier_image(chemin: &Path) -> Result<(), ErreurGeneration> {
    let illisible = |detail: String| ErreurGeneration::ImageIllisible {
        chemin: chemin.to_path_buf(),
        detail,
    };
    let ext = chemin
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !["png", "jpg", "jpeg", "webp", "gif"].contains(&ext.as_str()) {
        return Err(illisible(
            "format non pris en charge (png, jpg, webp ou gif)".into(),
        ));
    }
    let meta = fs::metadata(chemin).map_err(|e| illisible(e.to_string()))?;
    if meta.len() == 0 {
        return Err(illisible("fichier vide".into()));
    }
    Ok(())
}

/// Vérifie que le fournisseur accepte la clé, par une requête légère et gratuite (en Rust, sans le SDK).
///
/// Ce que chaque test vérifie vraiment :
/// - **fal** : `GET <adresse_base>/fal-ai/flux/requests/<id bidon>/status`. fal contrôle la clé avant de
///   chercher la tâche : 401/403 = clé refusée ; un 404 « tâche inconnue » = clé acceptée. Ne prouve pas
///   que le compte a du crédit.
/// - **Google** : `GET <adresse_base>/v1beta/models?pageSize=1`. Une clé invalide rend 400
///   (« API key not valid »), 401 ou 403. Ne prouve pas que le quota TTS ou image est ouvert.
/// - **OpenRouter** : `GET <adresse_base>/api/v1/key` (infos sur la clé, sans coût). 401 = clé refusée.
///   Ne prouve pas que le crédit est suffisant.
pub fn tester_cle(fournisseur: &Fournisseur, cle: &str) -> Result<(), ErreurGeneration> {
    let http = Http::nouveau(
        fournisseur,
        cle,
        Duration::from_secs(20),
        Duration::from_secs(15),
    );
    let base = fournisseur.adresse_base.trim_end_matches('/');
    let reponse = match fournisseur.paquet {
        Paquet::Fal => http.obtenir(
            &format!("{base}/fal-ai/flux/requests/00000000-0000-0000-0000-000000000000/status"),
            &[("Authorization", format!("Key {cle}"))],
        )?,
        Paquet::Google => http.obtenir(
            &format!("{base}/v1beta/models?pageSize=1"),
            &[("x-goog-api-key", cle.to_string())],
        )?,
        Paquet::Openrouter => http.obtenir(
            &format!("{base}/api/v1/key"),
            &[("Authorization", format!("Bearer {cle}"))],
        )?,
    };
    match reponse.statut {
        200..=299 => Ok(()),
        // fal : tâche inconnue, donc clé acceptée.
        404 | 422 if fournisseur.paquet == Paquet::Fal => Ok(()),
        _ => Err(http.erreur_statut(&reponse)),
    }
}
