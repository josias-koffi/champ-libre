//! Génération : l'appel d'un fournisseur, de la demande au fichier écrit sur le disque.
//!
//! Tout est **bloquant** (client `ureq`, comme `champ-render`) : l'app appelle [`generer`] dans un thread.
//! Toutes les adresses partent de `fournisseur.adresse_base`, ce qui permet de viser le faux serveur
//! (`crate::faux`) dans les tests.
//!
//! # Choix
//!
//! - **Destination** : l'appelant donne un chemin **sans extension** ; l'extension vient du type MIME de la
//!   réponse (ou de l'URL), et [`Resultat::fichier`] dit le chemin final. Le fichier est écrit en flux dans
//!   `<destination>.partiel`, puis renommé : une vidéo de 50 Mo ne passe jamais en mémoire.
//! - **Images de référence** : lues sur le disque et envoyées en ligne, sans passer par le stockage du
//!   fournisseur (un seul appel, rien à nettoyer) : URL de données (`data:image/png;base64,…`) pour fal et
//!   OpenRouter, `inlineData` pour Gemini. Limite : la taille de la requête (quelques Mo par image).
//! - **Clé** : passée par l'appelant, envoyée seulement dans les en-têtes vers `adresse_base`. Jamais écrite
//!   dans une erreur, un message ou un fichier (les messages du serveur sont nettoyés de la clé). Elle n'est
//!   jamais envoyée au serveur de fichiers de fal (téléchargement du résultat).
//! - **Annulation** : fal (file d'attente) s'interrompt entre deux interrogations et appelle `cancel`.
//!   Gemini et OpenRouter répondent en un seul appel bloquant : l'annulation compte avant l'envoi et pendant
//!   l'écriture, pas pendant l'attente de la réponse.
//! - **Nombre d'images** : fal le transmet (`nb_images`) mais [`Resultat`] ne rend que le premier fichier ;
//!   Gemini et OpenRouter font une image par appel.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use champ_core::budget::Montant;
use serde::Serialize;

use crate::description::{Fournisseur, Modele, Protocole, Usage};
use crate::protocoles;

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

impl Avancement {
    pub(crate) fn nouveau(etape: Etape) -> Self {
        Avancement {
            etape,
            message: None,
        }
    }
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
    /// Pause entre deux interrogations de la file (fal).
    pub intervalle: Duration,
    /// Temps maximal d'attente d'un résultat.
    pub delai_max: Duration,
    pub delai_connexion: Duration,
    /// Temps maximal sans réponse sur une requête (Gemini et OpenRouter répondent après le calcul).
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

/// Génère un fichier (vidéo, image ou voix) et l'écrit à `destination` + extension.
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
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|e| ErreurGeneration::Fichier(e.to_string()))?;
    }
    let mut ctx = protocoles::Contexte {
        fournisseur,
        modele,
        demande,
        destination,
        suivi,
        annulation,
        reglages,
        http: protocoles::Http::nouveau(fournisseur, cle, reglages),
    };
    match fournisseur.protocole {
        Protocole::Fal => protocoles::fal::generer(&mut ctx),
        Protocole::Gemini => protocoles::gemini::generer(&mut ctx),
        Protocole::Openrouter => protocoles::openrouter::generer(&mut ctx),
    }
}

/// Vérifie que le fournisseur accepte la clé, par une requête légère et gratuite.
///
/// Ce que chaque test vérifie vraiment :
/// - **fal** : `GET <adresse_base>/fal-ai/flux/requests/<id bidon>/status`. fal contrôle la clé avant de
///   chercher la tâche : 401/403 = clé refusée ; un 404 « tâche inconnue » = clé acceptée. Ne prouve pas
///   que le compte a du crédit.
/// - **Gemini** : `GET <adresse_base>/v1beta/models?pageSize=1`. Une clé invalide rend 400
///   (« API key not valid »), 401 ou 403. Ne prouve pas que le quota TTS ou image est ouvert.
/// - **OpenRouter** : `GET <adresse_base>/api/v1/key` (infos sur la clé, sans coût). 401 = clé refusée.
///   Ne prouve pas que le crédit est suffisant.
pub fn tester_cle(fournisseur: &Fournisseur, cle: &str) -> Result<(), ErreurGeneration> {
    let reglages = Reglages {
        delai_reponse: Duration::from_secs(15),
        ..Reglages::pour(Usage::Image)
    };
    let http = protocoles::Http::nouveau(fournisseur, cle, &reglages);
    let base = fournisseur.adresse_base.trim_end_matches('/');
    let reponse = match fournisseur.protocole {
        Protocole::Fal => http.obtenir(
            &format!("{base}/fal-ai/flux/requests/00000000-0000-0000-0000-000000000000/status"),
            &protocoles::fal::en_tetes(cle),
        )?,
        Protocole::Gemini => http.obtenir(
            &format!("{base}/v1beta/models?pageSize=1"),
            &protocoles::gemini::en_tetes(cle),
        )?,
        Protocole::Openrouter => http.obtenir(
            &format!("{base}/api/v1/key"),
            &protocoles::openrouter::en_tetes(cle),
        )?,
    };
    match reponse.statut {
        200..=299 => Ok(()),
        // fal : tâche inconnue, donc clé acceptée.
        404 | 422 if fournisseur.protocole == Protocole::Fal => Ok(()),
        _ => Err(http.erreur_statut(&reponse)),
    }
}

// ---- Utilitaires partagés par les protocoles ----

/// Pause qui se laisse interrompre. `false` si l'annulation a été levée.
pub(crate) fn pause(duree: Duration, annulation: &Annulation) -> bool {
    let fin = Instant::now() + duree;
    loop {
        if annulation.est_annulee() {
            return false;
        }
        let reste = fin.saturating_duration_since(Instant::now());
        if reste.is_zero() {
            return true;
        }
        std::thread::sleep(reste.min(Duration::from_millis(25)));
    }
}

pub(crate) fn mime_image(chemin: &Path) -> Option<&'static str> {
    match chemin.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

/// Lit une image de référence : type MIME et octets.
pub(crate) fn lire_image(chemin: &Path) -> Result<(&'static str, Vec<u8>), ErreurGeneration> {
    let illisible = |detail: String| ErreurGeneration::ImageIllisible {
        chemin: chemin.to_path_buf(),
        detail,
    };
    let mime = mime_image(chemin)
        .ok_or_else(|| illisible("format non pris en charge (png, jpg, webp ou gif)".into()))?;
    let octets = fs::read(chemin).map_err(|e| illisible(e.to_string()))?;
    if octets.is_empty() {
        return Err(illisible("fichier vide".into()));
    }
    Ok((mime, octets))
}

pub(crate) fn base64_encode(octets: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(octets)
}

pub(crate) fn base64_decode(texte: &str) -> Result<Vec<u8>, String> {
    let propre: String = texte.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(propre.as_bytes())
        .map_err(|e| e.to_string())
}

pub(crate) fn url_de_donnees(mime: &str, octets: &[u8]) -> String {
    format!("data:{mime};base64,{}", base64_encode(octets))
}

/// `data:<mime>;base64,<données>` → (mime, octets).
pub(crate) fn lire_url_de_donnees(url: &str) -> Result<(String, Vec<u8>), String> {
    let reste = url
        .strip_prefix("data:")
        .ok_or("ce n'est pas une URL de données")?;
    let (entete, donnees) = reste.split_once(',').ok_or("URL de données sans virgule")?;
    let mime = entete
        .strip_suffix(";base64")
        .ok_or("URL de données non encodée en base64")?;
    Ok((mime.to_string(), base64_decode(donnees)?))
}

/// Extension (sans point) d'un type MIME connu.
pub(crate) fn extension_du_mime(mime: &str) -> Option<&'static str> {
    let mime = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    Some(match mime.as_str() {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/ogg" => "ogg",
        "audio/flac" => "flac",
        "audio/aac" => "aac",
        "audio/mp4" | "audio/m4a" => "m4a",
        _ => return None,
    })
}

pub(crate) fn mime_de_extension(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "aac" => "audio/aac",
        "m4a" => "audio/mp4",
        _ => "application/octet-stream",
    }
}

/// Extension d'après le chemin d'une URL (sans la requête).
pub(crate) fn extension_de_url(url: &str) -> Option<String> {
    let chemin = url.split(['?', '#']).next()?;
    let nom = chemin.rsplit('/').next()?;
    let (_, ext) = nom.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    (!ext.is_empty() && ext.len() <= 5 && ext.chars().all(|c| c.is_ascii_alphanumeric()))
        .then_some(ext)
}

pub(crate) fn extension_par_defaut(usage: Usage) -> &'static str {
    match usage {
        Usage::Video => "mp4",
        Usage::Image => "png",
        Usage::Voix | Usage::Transcription => "wav",
    }
}

/// `<destination>.<ext>` (l'extension est ajoutée, sans remplacer un point du nom).
pub(crate) fn chemin_final(destination: &Path, ext: &str) -> PathBuf {
    let mut s = destination.as_os_str().to_os_string();
    s.push(".");
    s.push(ext);
    PathBuf::from(s)
}

pub(crate) fn chemin_partiel(destination: &Path) -> PathBuf {
    let mut s = destination.as_os_str().to_os_string();
    s.push(".partiel");
    PathBuf::from(s)
}

/// Écrit des octets : fichier `.partiel` puis renommage.
pub(crate) fn ecrire_octets(
    destination: &Path,
    ext: &str,
    octets: &[u8],
) -> Result<PathBuf, ErreurGeneration> {
    let partiel = chemin_partiel(destination);
    let final_ = chemin_final(destination, ext);
    let ecrire = || -> std::io::Result<()> {
        let mut f = fs::File::create(&partiel)?;
        f.write_all(octets)?;
        f.sync_all()?;
        fs::rename(&partiel, &final_)
    };
    ecrire().map_err(|e| {
        let _ = fs::remove_file(&partiel);
        ErreurGeneration::Fichier(e.to_string())
    })?;
    Ok(final_)
}

/// Copie un flux vers le fichier partiel, en surveillant l'annulation.
pub(crate) fn copier_flux(
    lecteur: &mut dyn Read,
    destination: &Path,
    ext: &str,
    annulation: &Annulation,
) -> Result<PathBuf, ErreurGeneration> {
    let partiel = chemin_partiel(destination);
    let final_ = chemin_final(destination, ext);
    let echec = |e: String| {
        let _ = fs::remove_file(&partiel);
        ErreurGeneration::Fichier(e)
    };
    let mut f = fs::File::create(&partiel).map_err(|e| echec(e.to_string()))?;
    let mut tampon = vec![0u8; 64 * 1024];
    loop {
        if annulation.est_annulee() {
            drop(f);
            let _ = fs::remove_file(&partiel);
            return Err(ErreurGeneration::Annulee);
        }
        let n = lecteur
            .read(&mut tampon)
            .map_err(|e| echec(e.to_string()))?;
        if n == 0 {
            break;
        }
        f.write_all(&tampon[..n])
            .map_err(|e| echec(e.to_string()))?;
    }
    f.sync_all().map_err(|e| echec(e.to_string()))?;
    drop(f);
    fs::rename(&partiel, &final_).map_err(|e| echec(e.to_string()))?;
    Ok(final_)
}

/// Emballe du PCM 16 bits little-endian mono dans un fichier WAV.
pub fn pcm16_en_wav(pcm: &[u8], hz: u32) -> Vec<u8> {
    let taille = pcm.len() as u32;
    let mut w = Vec::with_capacity(44 + pcm.len());
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + taille).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&hz.to_le_bytes());
    w.extend_from_slice(&(hz * 2).to_le_bytes()); // octets par seconde
    w.extend_from_slice(&2u16.to_le_bytes()); // alignement
    w.extend_from_slice(&16u16.to_le_bytes()); // bits
    w.extend_from_slice(b"data");
    w.extend_from_slice(&taille.to_le_bytes());
    w.extend_from_slice(pcm);
    w
}

/// Valeur à un chemin `a.b.0.c` (segments séparés par des points, nombres pour les listes).
pub(crate) fn valeur_a<'a>(
    v: &'a serde_json::Value,
    chemin: &str,
) -> Option<&'a serde_json::Value> {
    let mut courant = v;
    for segment in chemin.split('.') {
        courant = match segment.parse::<usize>() {
            Ok(i) if courant.is_array() => courant.get(i)?,
            _ => courant.get(segment)?,
        };
    }
    Some(courant)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wav_valide() {
        let w = pcm16_en_wav(&[1, 0, 2, 0], 24_000);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()), 36 + 4);
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(u16::from_le_bytes(w[22..24].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), 24_000);
        assert_eq!(u16::from_le_bytes(w[34..36].try_into().unwrap()), 16);
        assert_eq!(&w[36..40], b"data");
        assert_eq!(w.len(), 48);
    }

    #[test]
    fn chemins_et_extensions() {
        assert_eq!(
            chemin_final(Path::new("/a/b.c/clip"), "mp4"),
            Path::new("/a/b.c/clip.mp4")
        );
        assert_eq!(
            extension_de_url("https://x.test/f/abc.MP4?sig=1").as_deref(),
            Some("mp4")
        );
        assert_eq!(extension_de_url("https://x.test/f/abc"), None);
        assert_eq!(extension_du_mime("audio/wav; charset=x"), Some("wav"));
    }

    #[test]
    fn valeur_a_un_chemin() {
        let v = json!({"images":[{"url":"u0"},{"url":"u1"}],"video":{"url":"v"}});
        assert_eq!(valeur_a(&v, "images.1.url"), Some(&json!("u1")));
        assert_eq!(valeur_a(&v, "video.url"), Some(&json!("v")));
        assert_eq!(valeur_a(&v, "audio.url"), None);
    }

    #[test]
    fn url_de_donnees_aller_retour() {
        let u = url_de_donnees("image/png", &[1, 2, 3]);
        assert_eq!(
            lire_url_de_donnees(&u).unwrap(),
            ("image/png".into(), vec![1, 2, 3])
        );
        assert!(lire_url_de_donnees("https://x").is_err());
    }
}
