//! Sources d'un projet : dépôt, proxy et transcription en arrière-plan (lot L4.8).
//!
//! # Pour l'interface
//!
//! Chemins : `chemin` vaut toujours `sources/<relatif>` (`sources/clip.mp4`, `sources/a/b.mov`). Les
//! commandes acceptent aussi `<relatif>` seul. `projet` est le chemin du projet dans le dossier de travail,
//! comme pour les autres commandes.
//!
//! Types exportés en TypeScript :
//! - [`EtatSources`] `{ projet, sources: EtatSource[] }` ;
//! - [`EtatSource`] `{ chemin, infos: InfosMedia | null, import, proxy, transcription, detail }` ;
//! - [`Etape`] : `{ etat: "attente" } | { etat: "en_cours", fraction } | { etat: "fait" } |
//!   { etat: "inutile" } | { etat: "erreur", message }` (`fraction` entre 0 et 1) ;
//! - `detail` : une phrase sur ce que fait la transcription en ce moment (« Téléchargement du modèle de
//!   transcription (182 Mo) »), `null` sinon.
//!
//! Sens des étapes : `inutile` = rien à faire (proxy d'une source déjà légère ou sans vidéo, transcription
//! d'une source sans audio ou d'un fichier qui n'est pas un média). `erreur` = échec ou annulation
//! (« Annulé. »). `infos` est `null` tant que la source n'est pas sondée, ou si elle est illisible (alors
//! `proxy` et `transcription` portent l'erreur).
//!
//! Commandes : `sources_importer(projet, chemins)` (chemins absolus ; rend la main tout de suite),
//! `sources_etat(projet) -> EtatSources`, `sources_annuler(projet, chemin)`, `sources_relancer(projet)`
//! (refait ce qui est en erreur), `transcription_lire(projet, source) -> Transcription`,
//! `chercher_passages(texte, limite?) -> Passage[]`.
//!
//! Événement `sources` : un [`EtatSources`] complet du projet concerné, émis à chaque changement d'état
//! (au plus 4 par seconde pour les simples avancements).
//!
//! # Fonctionnement
//!
//! Trois files, chacune servie par un fil unique pour toute la machine : copie et sonde (`fs`), proxys,
//! transcriptions. Proxys et transcriptions peuvent donc tourner l'une à côté de l'autre. Le disque fait
//! foi : `sources/`, `proxys/` et `transcriptions/` sont relus à chaque `sources_etat`, la mémoire ne
//! garde que les tâches en cours. La reprise (proxys périmés, transcriptions non finies, qui repartent de
//! `transcriptions/.travail/`) se fait au premier `sources_etat` d'un projet et à l'ouverture de l'aperçu.
//!
//! Limite connue : FFmpeg tourne à la priorité normale (`champ_render::proxy::fabriquer` ne la règle pas).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use champ_fs::ErreurFs;
use champ_index::{Index, Passage};
use champ_render::pack::Annulation as AnnulationRendu;
use champ_render::proxy::{a_besoin_de_proxy, est_a_jour, fabriquer, ErreurProxy};
use champ_render::sonde::{sonder, InfosMedia};
use champ_transcribe::modeles::{chemin_modele, est_installe, telecharger, Modele};
use champ_transcribe::{
    transcrire, Erreur as ErreurTranscription, Moteur, Progression, Transcription,
};
use serde::Serialize;
use tauri::State;
use tokio::sync::watch;

use crate::espace::EtatEspace;
use crate::moteur::Fournisseur;

/// Nom de l'événement Tauri.
pub const EVENEMENT: &str = "sources";
/// Délai minimal entre deux événements d'avancement.
const PAUSE_AVANCEMENT: Duration = Duration::from_millis(250);

/// Où en est une étape du traitement d'une source.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(tag = "etat", rename_all = "snake_case")]
#[ts(export)]
pub enum Etape {
    Attente,
    EnCours { fraction: f64 },
    Fait,
    Inutile,
    Erreur { message: String },
}

/// Une source du projet et l'état de ses trois étapes.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct EtatSource {
    /// `sources/<relatif>`.
    pub chemin: String,
    pub infos: Option<InfosMedia>,
    pub import: Etape,
    pub proxy: Etape,
    pub transcription: Etape,
    /// Phrase sur ce que fait la transcription en ce moment, s'il y a lieu.
    pub detail: Option<String>,
}

/// Toutes les sources d'un projet. C'est aussi la charge de l'événement `sources`.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct EtatSources {
    pub projet: String,
    pub sources: Vec<EtatSource>,
}

/// Reçoit l'état d'un projet à chaque changement (branché sur `emit` par l'app, sur un canal par les tests).
pub type Emetteur = Arc<dyn Fn(EtatSources) + Send + Sync>;

// ---------------------------------------------------------------------------------------------------
// Le moteur de transcription

/// Nombre de fils de la transcription : la moitié des cœurs, entre 2 et 4.
pub fn threads_transcription() -> usize {
    let coeurs = std::thread::available_parallelism().map_or(4, |n| n.get());
    (coeurs / 2).clamp(2, 4)
}

/// Fabrique le moteur de transcription.
///
/// - `CHAMP_FAUX_TRANSCRIPTION=1` : le faux moteur (tests, démos), rien n'est téléchargé ;
/// - sinon whisper `small-q5_1` : le modèle est téléchargé dans `donnees` s'il manque (`detail(fraction,
///   phrase)` annonce l'avancement), puis chargé.
pub fn fabriquer_moteur(
    donnees: &Path,
    detail: &(dyn Fn(f64, &str) + Send + Sync),
    annulation: &AtomicBool,
) -> Result<Box<dyn Moteur>, String> {
    if std::env::var("CHAMP_FAUX_TRANSCRIPTION").is_ok_and(|v| v == "1") {
        return Ok(Box::new(champ_transcribe::FauxMoteur::default()));
    }
    let modele = Modele::DEFAUT;
    if !est_installe(donnees, modele) {
        let mo = modele.info().taille / 1_000_000;
        let phrase = format!("Téléchargement du modèle de transcription ({mo} Mo)");
        detail(0.0, &phrase);
        telecharger(
            donnees,
            modele,
            &|recus, total| detail(recus as f64 / total.max(1) as f64, &phrase),
            annulation,
        )
        .map_err(|e| e.to_string())?;
    }
    detail(0.0, "Chargement du modèle de transcription");
    let moteur = champ_transcribe::MoteurWhisper::charger(
        &chemin_modele(donnees, modele),
        threads_transcription(),
    )
    .map_err(|e| e.to_string())?;
    Ok(Box::new(moteur))
}

// ---------------------------------------------------------------------------------------------------
// État en mémoire

/// Drapeaux d'annulation des trois étapes d'une source (ils se lèvent ensemble).
#[derive(Clone, Default)]
struct Drapeaux {
    fs: champ_fs::Annulation,
    rendu: AnnulationRendu,
    transcription: Arc<AtomicBool>,
}

impl Drapeaux {
    fn annuler(&self) {
        self.fs.annuler();
        self.rendu.annuler();
        self.transcription.store(true, Ordering::SeqCst);
    }

    fn annule(&self) -> bool {
        self.fs.est_annulee()
    }
}

struct Suivi {
    infos: Option<InfosMedia>,
    import: Etape,
    proxy: Etape,
    transcription: Etape,
    detail: Option<String>,
    drapeaux: Drapeaux,
}

impl Suivi {
    fn nouveau(import: Etape) -> Self {
        Self {
            infos: None,
            import,
            proxy: Etape::Attente,
            transcription: Etape::Attente,
            detail: None,
            drapeaux: Drapeaux::default(),
        }
    }

    fn en_erreur(&self) -> bool {
        [&self.proxy, &self.transcription, &self.import]
            .iter()
            .any(|e| matches!(e, Etape::Erreur { .. }))
    }

    fn vers_etat(&self, rel: &str) -> EtatSource {
        EtatSource {
            chemin: format!("sources/{rel}"),
            infos: self.infos.clone(),
            import: self.import.clone(),
            proxy: self.proxy.clone(),
            transcription: self.transcription.clone(),
            detail: self.detail.clone(),
        }
    }
}

struct Projet {
    dossier: PathBuf,
    suivis: HashMap<String, Suivi>,
    dernier_envoi: Instant,
}

/// Une copie en cours porte, le temps de l'import, le nom du fichier provisoire que `champ-fs` écrit.
fn est_provisoire(rel: &str) -> bool {
    rel.starts_with('.') && rel.ends_with(".partiel")
}

enum JobFs {
    Importer {
        cle: String,
        fichier: PathBuf,
        provisoire: String,
        drapeaux: Drapeaux,
    },
    Planifier {
        cle: String,
        rel: String,
        drapeaux: Drapeaux,
    },
}

struct Job {
    cle: String,
    rel: String,
    drapeaux: Drapeaux,
}

struct Commun {
    fournisseur: Arc<dyn Fournisseur>,
    emettre: Emetteur,
    donnees: PathBuf,
    fichier_index: PathBuf,
    projets: Mutex<HashMap<String, Projet>>,
    file_fs: Sender<JobFs>,
    file_proxy: Sender<Job>,
    file_transcription: Sender<Job>,
    /// Compteur qui monte à chaque changement d'état : de quoi attendre une étape sans boucle serrée.
    signal: watch::Sender<u64>,
}

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Dépôt, proxys et transcriptions des projets. Se copie à peu de frais (état partagé).
#[derive(Clone)]
pub struct MoteurSources {
    c: Arc<Commun>,
}

const EXTENSIONS_MEDIA: &[&str] = &[
    "mp4", "mov", "m4v", "mkv", "webm", "avi", "mts", "m2ts", "mxf", "ts", "wmv", "flv", "3gp",
    "ogv", "mp3", "wav", "m4a", "aac", "flac", "ogg", "opus", "wma", "aif", "aiff",
];

fn est_media(rel: &str) -> bool {
    Path::new(rel)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS_MEDIA.contains(&e.to_ascii_lowercase().as_str()))
}

/// Chemin relatif à `sources/` : accepte `sources/x.mp4` ou `x.mp4`. Refuse `..`, absolu, vide.
fn rel_de(chemin: &str) -> Result<String, String> {
    let c = chemin.replace('\\', "/");
    let rel = c.strip_prefix("sources/").unwrap_or(&c);
    let sain = !rel.is_empty()
        && rel
            .split('/')
            .all(|s| !s.is_empty() && s != "." && s != "..");
    if sain && !Path::new(rel).is_absolute() {
        Ok(rel.to_string())
    } else {
        Err(format!(
            "« {chemin} » n'est pas un chemin de source valide."
        ))
    }
}

/// Les fichiers de `sources/` (hors fichiers cachés), chemins relatifs avec `/`.
fn lister_sources(dossier: &Path) -> Vec<String> {
    fn parcourir(base: &Path, prefixe: &str, sortie: &mut Vec<String>) {
        let Ok(entrees) = std::fs::read_dir(base) else {
            return;
        };
        for e in entrees.flatten() {
            let nom = e.file_name().to_string_lossy().into_owned();
            // Les fiches des fichiers générés (`x.fiche.json`) ne sont pas des sources.
            if nom.starts_with('.') || nom.ends_with(crate::generation::SUFFIXE_FICHE) {
                continue;
            }
            let rel = if prefixe.is_empty() {
                nom
            } else {
                format!("{prefixe}/{nom}")
            };
            match e.file_type() {
                Ok(t) if t.is_dir() => parcourir(&e.path(), &rel, sortie),
                Ok(t) if t.is_file() => sortie.push(rel),
                _ => {}
            }
        }
    }
    let mut sortie = Vec::new();
    parcourir(&dossier.join("sources"), "", &mut sortie);
    sortie.sort();
    sortie
}

fn chemin_transcription(dossier: &Path, rel: &str) -> PathBuf {
    dossier.join("transcriptions").join(format!("{rel}.json"))
}

/// La transcription existe et n'est pas plus vieille que la source.
fn transcription_a_jour(dossier: &Path, rel: &str) -> bool {
    let date = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    match (
        date(&chemin_transcription(dossier, rel)),
        date(&dossier.join("sources").join(rel)),
    ) {
        (Some(t), Some(s)) => t >= s,
        _ => false,
    }
}

impl MoteurSources {
    /// Remet une transcription dans l'index de recherche après une correction (`sources/x.mp4` ou `x.mp4`).
    pub fn reindexer(&self, cle: &str, dossier: &Path, source: &str) {
        let rel = source.strip_prefix("sources/").unwrap_or(source);
        self.c.indexer(cle, dossier, rel);
    }

    /// `donnees` : dossier de données de l'app (modèles). `fichier_index` : l'index de recherche.
    pub fn nouveau(
        fournisseur: Arc<dyn Fournisseur>,
        emettre: Emetteur,
        donnees: PathBuf,
        fichier_index: PathBuf,
    ) -> Self {
        let (file_fs, rx_fs) = channel();
        let (file_proxy, rx_proxy) = channel();
        let (file_transcription, rx_transcription) = channel();
        let c = Arc::new(Commun {
            fournisseur,
            emettre,
            donnees,
            fichier_index,
            projets: Mutex::new(HashMap::new()),
            file_fs,
            file_proxy,
            file_transcription,
            signal: watch::channel(0).0,
        });
        let faible = Arc::downgrade(&c);
        demarrer(
            "champ-sources-fs",
            faible.clone(),
            rx_fs,
            |c, job| match job {
                JobFs::Importer {
                    cle,
                    fichier,
                    provisoire,
                    drapeaux,
                } => c.faire_import(&cle, &fichier, &provisoire, &drapeaux),
                JobFs::Planifier { cle, rel, drapeaux } => c.planifier(&cle, &rel, &drapeaux),
            },
        );
        let faible2 = faible.clone();
        std::thread::Builder::new()
            .name("champ-sources-proxy".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                while let Ok(job) = rx_proxy.recv() {
                    let Some(c) = faible2.upgrade() else { break };
                    rt.block_on(c.faire_proxy(job));
                }
            })
            .expect("fil des proxys");
        let mut moteur: Option<Box<dyn Moteur>> = None;
        demarrer(
            "champ-sources-transcription",
            faible,
            rx_transcription,
            move |c, job| {
                c.faire_transcription(&mut moteur, job);
            },
        );
        Self { c }
    }

    /// Met des fichiers (chemins absolus) en file d'import dans le projet. Rend la main tout de suite.
    pub fn importer(&self, cle: &str, dossier: &Path, chemins: &[String]) -> Result<(), String> {
        if chemins.is_empty() {
            return Err("Aucun fichier à importer.".into());
        }
        let mut noms = Vec::new();
        for c in chemins {
            let fichier = PathBuf::from(c);
            let nom = fichier
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| format!("« {c} » n'est pas un fichier."))?
                .to_string();
            noms.push((fichier, format!(".{nom}.partiel")));
        }
        for (fichier, provisoire) in noms {
            let drapeaux = {
                let mut projets = verrou(&self.c.projets);
                let p = projet_de(&mut projets, cle, dossier);
                if p.suivis.contains_key(&provisoire) {
                    continue; // déjà en file
                }
                let mut s = Suivi::nouveau(Etape::Attente);
                s.drapeaux = Drapeaux::default();
                let d = s.drapeaux.clone();
                p.suivis.insert(provisoire.clone(), s);
                d
            };
            let _ = self.c.file_fs.send(JobFs::Importer {
                cle: cle.to_string(),
                fichier,
                provisoire,
                drapeaux,
            });
        }
        self.c.notifier(cle, true);
        Ok(())
    }

    /// L'état du projet, relu depuis le disque et complété par les tâches en cours. Lance la reprise de
    /// ce qui n'est pas encore suivi.
    pub fn etat(&self, cle: &str, dossier: &Path) -> EtatSources {
        self.reprendre(cle, dossier);
        self.c.instantane(cle, dossier)
    }

    /// Suit les sources pas encore connues : sonde, puis proxy et transcription si besoin (la
    /// transcription repart de `transcriptions/.travail/`).
    pub fn reprendre(&self, cle: &str, dossier: &Path) {
        let rels = lister_sources(dossier);
        let mut nouveaux = Vec::new();
        {
            let mut projets = verrou(&self.c.projets);
            let p = projet_de(&mut projets, cle, dossier);
            for rel in rels {
                p.suivis.entry(rel.clone()).or_insert_with(|| {
                    let s = Suivi::nouveau(Etape::Fait);
                    nouveaux.push((rel, s.drapeaux.clone()));
                    s
                });
            }
        }
        for (rel, drapeaux) in nouveaux {
            let _ = self.c.file_fs.send(JobFs::Planifier {
                cle: cle.to_string(),
                rel,
                drapeaux,
            });
        }
    }

    /// Refait ce qui était en erreur (annulation, moteur absent, FFmpeg manquant…).
    pub fn relancer(&self, cle: &str, dossier: &Path) {
        {
            let mut projets = verrou(&self.c.projets);
            if let Some(p) = projets.get_mut(cle) {
                p.suivis
                    .retain(|rel, s| est_provisoire(rel) || !s.en_erreur());
            }
        }
        self.reprendre(cle, dossier);
        self.c.notifier(cle, true);
    }

    /// Annule le travail en cours ou en attente sur une source. Une copie annulée disparaît.
    pub fn annuler(&self, cle: &str, chemin: &str) -> Result<(), String> {
        let rel = rel_de(chemin)?;
        {
            let mut projets = verrou(&self.c.projets);
            let p = projets
                .get_mut(cle)
                .ok_or_else(|| "Ce projet n'a pas de source en cours.".to_string())?;
            let s = p
                .suivis
                .get_mut(&rel)
                .ok_or_else(|| format!("« {chemin} » n'est pas une source de ce projet."))?;
            s.drapeaux.annuler();
            if est_provisoire(&rel) {
                p.suivis.remove(&rel);
            } else {
                for e in [&mut s.import, &mut s.proxy, &mut s.transcription] {
                    if matches!(e, Etape::Attente | Etape::EnCours { .. }) {
                        *e = Etape::Erreur {
                            message: "Annulé.".into(),
                        };
                    }
                }
                s.detail = None;
            }
        }
        self.c.notifier(cle, true);
        Ok(())
    }

    /// Annule tout (fermeture de l'app).
    pub fn annuler_tout(&self) {
        for p in verrou(&self.c.projets).values() {
            for s in p.suivis.values() {
                s.drapeaux.annuler();
            }
        }
    }

    /// Lance la transcription d'une source si elle n'est ni faite ni en cours, puis attend la fin, sans
    /// limite de temps. Une transcription restée en erreur (annulation, FFmpeg absent plus tôt) est
    /// relancée une fois ; si elle échoue encore, rend le message de l'étape.
    ///
    /// Abandonner l'attente (tour annulé, session fermée) n'arrête pas la transcription : elle sert
    /// aussi à la personne, qui peut l'annuler depuis l'interface.
    pub async fn transcrire_et_attendre(
        &self,
        cle: &str,
        dossier: &Path,
        source: &str,
    ) -> Result<(), String> {
        let rel = rel_de(source)?;
        if !dossier.join("sources").join(&rel).is_file() {
            return Err(format!(
                "« sources/{rel} » n'existe pas dans les sources du projet."
            ));
        }
        if transcription_a_jour(dossier, &rel) {
            return Ok(());
        }
        let chemin = format!("sources/{rel}");
        let mut rx = self.c.signal.subscribe();
        self.reprendre(cle, dossier);
        let mut relance = false;
        loop {
            // Marquer le compteur comme vu avant de lire l'état : aucun changement ne se perd.
            rx.borrow_and_update();
            let etat = self
                .c
                .instantane(cle, dossier)
                .sources
                .into_iter()
                .find(|s| s.chemin == chemin);
            let Some(etat) = etat else {
                return Err(format!(
                    "« {chemin} » n'existe pas dans les sources du projet."
                ));
            };
            match etat.transcription {
                Etape::Fait => return Ok(()),
                Etape::Inutile => {
                    return Err(if !est_media(&rel) {
                        format!(
                            "« {chemin} » n'est pas un fichier audio ou vidéo : rien à transcrire."
                        )
                    } else if etat.infos.is_some_and(|i| !i.a_audio) {
                        format!("« {chemin} » n'a pas de piste audio : rien à transcrire.")
                    } else {
                        format!("« {chemin} » ne peut pas être transcrite.")
                    })
                }
                Etape::Erreur { message } => {
                    if relance {
                        return Err(message);
                    }
                    relance = true;
                    self.relancer_source(cle, dossier, &rel);
                    continue;
                }
                Etape::Attente | Etape::EnCours { .. } => {}
            }
            // Le délai est un filet : le signal réveille dès qu'un état change.
            let _ = tokio::time::timeout(Duration::from_secs(2), rx.changed()).await;
        }
    }

    /// Refait une seule source si elle est en erreur.
    fn relancer_source(&self, cle: &str, dossier: &Path, rel: &str) {
        {
            let mut projets = verrou(&self.c.projets);
            if let Some(p) = projets.get_mut(cle) {
                if p.suivis.get(rel).is_some_and(Suivi::en_erreur) {
                    p.suivis.remove(rel);
                }
            }
        }
        self.reprendre(cle, dossier);
        self.c.notifier(cle, true);
    }

    /// L'état d'une source (`sources/x.mp4` ou `x.mp4`), sans rien lancer.
    pub fn etat_source(&self, cle: &str, dossier: &Path, source: &str) -> Option<EtatSource> {
        let chemin = format!("sources/{}", rel_de(source).ok()?);
        self.c
            .instantane(cle, dossier)
            .sources
            .into_iter()
            .find(|s| s.chemin == chemin)
    }

    /// La transcription d'une source (`sources/x.mp4` ou `x.mp4`).
    pub fn transcription_lire(dossier: &Path, source: &str) -> Result<Transcription, String> {
        let rel = rel_de(source)?;
        let fichier = chemin_transcription(dossier, &rel);
        let texte = std::fs::read_to_string(&fichier)
            .map_err(|_| format!("« sources/{rel} » n'a pas encore de transcription."))?;
        serde_json::from_str(&texte)
            .map_err(|e| format!("La transcription de « sources/{rel} » est illisible : {e}"))
    }

    /// Cherche des mots prononcés dans les transcriptions de tous les projets.
    pub fn chercher_passages(&self, texte: &str, limite: usize) -> Result<Vec<Passage>, String> {
        let index = Index::ouvrir(&self.c.fichier_index).map_err(|e| e.to_string())?;
        index
            .chercher_passages(texte, limite)
            .map_err(|e| e.to_string())
    }
}

/// `m:ss` ou `mm:ss` pour une durée en secondes.
fn mm_ss(secondes: f64) -> String {
    let t = secondes.max(0.0).round() as u64;
    format!("{:02}:{:02}", t / 60, t % 60)
}

/// L'état de la transcription d'une source, en une expression courte pour l'agent.
pub fn texte_transcription(e: &EtatSource) -> String {
    match &e.transcription {
        Etape::Fait => "transcription faite".into(),
        Etape::EnCours { fraction } => format!(
            "transcription en cours : {} %",
            (fraction * 100.0).round() as u32
        ),
        Etape::Attente => "transcription en attente".into(),
        Etape::Inutile => "rien à transcrire".into(),
        Etape::Erreur { message } => format!("transcription en erreur : {message}"),
    }
}

/// Une ligne par source pour `projet_lire` : chemin, durée, dimensions, audio, transcription.
pub fn ligne_source(e: &EtatSource) -> String {
    let mut parties = vec![e.chemin.clone()];
    if let Some(i) = &e.infos {
        parties.push(mm_ss(i.duree));
        if let (Some(l), Some(h)) = (i.largeur, i.hauteur) {
            parties.push(format!("{l}x{h}"));
        }
        parties.push(if i.a_audio { "audio" } else { "sans audio" }.into());
    }
    parties.push(texte_transcription(e));
    parties.join(", ")
}

/// L'état des sources lu seulement sur le disque (sans moteur : tests, démos). Pas de durée ni de
/// dimensions, car rien n'est sondé.
pub fn etat_sources_depuis_disque(cle: &str, dossier: &Path) -> EtatSources {
    let sources = lister_sources(dossier)
        .into_iter()
        .map(|rel| {
            let transcription = if !est_media(&rel) {
                Etape::Inutile
            } else if transcription_a_jour(dossier, &rel) {
                Etape::Fait
            } else {
                Etape::Attente
            };
            EtatSource {
                chemin: format!("sources/{rel}"),
                infos: None,
                import: Etape::Fait,
                proxy: Etape::Attente,
                transcription,
                detail: None,
            }
        })
        .collect();
    EtatSources {
        projet: cle.to_string(),
        sources,
    }
}

fn demarrer<T: Send + 'static>(
    nom: &str,
    faible: Weak<Commun>,
    rx: Receiver<T>,
    mut travail: impl FnMut(&Arc<Commun>, T) + Send + 'static,
) {
    std::thread::Builder::new()
        .name(nom.into())
        .spawn(move || {
            while let Ok(job) = rx.recv() {
                let Some(c) = faible.upgrade() else { break };
                travail(&c, job);
            }
        })
        .expect("fil de travail des sources");
}

fn projet_de<'a>(
    projets: &'a mut HashMap<String, Projet>,
    cle: &str,
    dossier: &Path,
) -> &'a mut Projet {
    let p = projets.entry(cle.to_string()).or_insert_with(|| Projet {
        dossier: dossier.to_path_buf(),
        suivis: HashMap::new(),
        dernier_envoi: Instant::now() - PAUSE_AVANCEMENT,
    });
    p.dossier = dossier.to_path_buf();
    p
}

impl Commun {
    /// Change l'état d'une source si elle existe encore et que ce travail n'a pas été annulé.
    fn modifier(&self, cle: &str, rel: &str, drapeaux: &Drapeaux, f: impl FnOnce(&mut Suivi)) {
        if drapeaux.annule() {
            return;
        }
        if let Some(s) = verrou(&self.projets)
            .get_mut(cle)
            .and_then(|p| p.suivis.get_mut(rel))
        {
            f(s);
        }
    }

    /// Envoie l'état du projet. Sans `forcer`, au plus un envoi toutes les 250 ms.
    fn notifier(&self, cle: &str, forcer: bool) {
        self.signal.send_modify(|n| *n += 1);
        let dossier = {
            let mut projets = verrou(&self.projets);
            let Some(p) = projets.get_mut(cle) else {
                return;
            };
            if !forcer && p.dernier_envoi.elapsed() < PAUSE_AVANCEMENT {
                return;
            }
            p.dernier_envoi = Instant::now();
            p.dossier.clone()
        };
        (self.emettre)(self.instantane(cle, &dossier));
    }

    fn instantane(&self, cle: &str, dossier: &Path) -> EtatSources {
        let rels = lister_sources(dossier);
        let projets = verrou(&self.projets);
        let memoire = projets.get(cle).map(|p| &p.suivis);
        let mut sources: BTreeMap<String, EtatSource> = BTreeMap::new();
        for rel in rels {
            let etat = match memoire.and_then(|m| m.get(&rel)) {
                Some(s) => s.vers_etat(&rel),
                None => {
                    let mut s = Suivi::nouveau(Etape::Fait);
                    if est_a_jour(dossier, &rel) {
                        s.proxy = Etape::Fait;
                    }
                    if transcription_a_jour(dossier, &rel) {
                        s.transcription = Etape::Fait;
                    }
                    s.vers_etat(&rel)
                }
            };
            sources.insert(rel, etat);
        }
        if let Some(m) = memoire {
            for (rel, s) in m {
                if est_provisoire(rel) {
                    sources.insert(rel.clone(), s.vers_etat(rel));
                }
            }
        }
        EtatSources {
            projet: cle.to_string(),
            sources: sources.into_values().collect(),
        }
    }

    fn dossier_de(&self, cle: &str) -> Option<PathBuf> {
        verrou(&self.projets).get(cle).map(|p| p.dossier.clone())
    }

    fn erreur_source(
        &self,
        cle: &str,
        rel: &str,
        d: &Drapeaux,
        proxy: bool,
        transcription: bool,
        message: String,
    ) {
        self.modifier(cle, rel, d, |s| {
            if proxy {
                s.proxy = Etape::Erreur {
                    message: message.clone(),
                };
            }
            if transcription {
                s.transcription = Etape::Erreur { message };
                s.detail = None;
            }
        });
        self.notifier(cle, true);
    }

    // ------------------------------------------------------------------------------------ Import

    fn faire_import(self: &Arc<Self>, cle: &str, fichier: &Path, provisoire: &str, d: &Drapeaux) {
        let Some(dossier) = self.dossier_de(cle) else {
            return;
        };
        if d.annule() {
            return;
        }
        self.modifier(cle, provisoire, d, |s| {
            s.import = Etape::EnCours { fraction: 0.0 };
        });
        self.notifier(cle, true);
        let progression = |copies: u64, total: u64| {
            self.modifier(cle, provisoire, d, |s| {
                s.import = Etape::EnCours {
                    fraction: copies as f64 / total.max(1) as f64,
                };
            });
            self.notifier(cle, false);
        };
        match champ_fs::importer(&dossier, fichier, &progression, &d.fs) {
            Ok(chemin) => {
                let rel = chemin
                    .strip_prefix("sources/")
                    .unwrap_or(&chemin)
                    .to_string();
                let neuf = {
                    let mut projets = verrou(&self.projets);
                    let Some(p) = projets.get_mut(cle) else {
                        return;
                    };
                    p.suivis.remove(provisoire);
                    if p.suivis.contains_key(&rel) {
                        false
                    } else {
                        let mut s = Suivi::nouveau(Etape::Fait);
                        s.drapeaux = d.clone();
                        p.suivis.insert(rel.clone(), s);
                        true
                    }
                };
                if neuf {
                    self.planifier(cle, &rel, d);
                } else {
                    self.notifier(cle, true);
                }
            }
            Err(ErreurFs::Annule) => {
                verrou(&self.projets)
                    .get_mut(cle)
                    .map(|p| p.suivis.remove(provisoire));
                self.notifier(cle, true);
            }
            Err(e) => {
                let message = e.to_string();
                self.modifier(cle, provisoire, d, |s| {
                    s.import = Etape::Erreur { message };
                    s.proxy = Etape::Inutile;
                    s.transcription = Etape::Inutile;
                });
                self.notifier(cle, true);
            }
        }
    }

    // ------------------------------------------------------------------------- Sonde et décisions

    /// Sonde la source, puis met en file son proxy et sa transcription si besoin.
    fn planifier(self: &Arc<Self>, cle: &str, rel: &str, d: &Drapeaux) {
        let Some(dossier) = self.dossier_de(cle) else {
            return;
        };
        if d.annule() {
            return;
        }
        if !est_media(rel) {
            self.modifier(cle, rel, d, |s| {
                s.proxy = Etape::Inutile;
                s.transcription = Etape::Inutile;
            });
            self.notifier(cle, true);
            return;
        }
        let Some(ffprobe) = self.fournisseur.chemins().ffprobe else {
            let m = "FFprobe est introuvable : préparez d'abord les outils vidéo.".to_string();
            self.erreur_source(cle, rel, d, true, true, m);
            return;
        };
        let infos = match sonder(&ffprobe, &dossier.join("sources").join(rel)) {
            Ok(i) => i,
            Err(e) => {
                self.erreur_source(cle, rel, d, true, true, e.to_string());
                return;
            }
        };
        let (proxy, transcription) = (
            if !a_besoin_de_proxy(&infos) {
                Etape::Inutile
            } else if est_a_jour(&dossier, rel) {
                Etape::Fait
            } else {
                Etape::Attente
            },
            if !infos.a_audio {
                Etape::Inutile
            } else if transcription_a_jour(&dossier, rel) {
                Etape::Fait
            } else {
                Etape::Attente
            },
        );
        let (veut_proxy, veut_transcription) =
            (proxy == Etape::Attente, transcription == Etape::Attente);
        self.modifier(cle, rel, d, |s| {
            s.infos = Some(infos);
            s.proxy = proxy;
            s.transcription = transcription;
        });
        self.notifier(cle, true);
        let job = || Job {
            cle: cle.to_string(),
            rel: rel.to_string(),
            drapeaux: d.clone(),
        };
        if veut_proxy {
            let _ = self.file_proxy.send(job());
        }
        if veut_transcription {
            let _ = self.file_transcription.send(job());
        }
    }

    // ------------------------------------------------------------------------------------ Proxy

    async fn faire_proxy(self: &Arc<Self>, job: Job) {
        let Job {
            cle,
            rel,
            drapeaux: d,
        } = job;
        let (Some(dossier), false) = (self.dossier_de(&cle), d.annule()) else {
            return;
        };
        let infos = verrou(&self.projets)
            .get(&cle)
            .and_then(|p| p.suivis.get(&rel))
            .and_then(|s| s.infos.clone());
        let (Some(infos), Some(ffmpeg)) = (infos, self.fournisseur.chemins().ffmpeg) else {
            let m = "FFmpeg est introuvable : préparez d'abord les outils vidéo.".to_string();
            self.erreur_source(&cle, &rel, &d, true, false, m);
            return;
        };
        self.modifier(&cle, &rel, &d, |s| {
            s.proxy = Etape::EnCours { fraction: 0.0 };
        });
        self.notifier(&cle, true);
        let suivi = {
            let (c, cle, rel, d) = (self.clone(), cle.clone(), rel.clone(), d.clone());
            move |fraction: f64| {
                c.modifier(&cle, &rel, &d, |s| {
                    if matches!(s.proxy, Etape::EnCours { .. }) {
                        s.proxy = Etape::EnCours { fraction };
                    }
                });
                c.notifier(&cle, false);
            }
        };
        match fabriquer(&ffmpeg, &dossier, &rel, &infos, suivi, &d.rendu).await {
            Ok(_) => {
                self.modifier(&cle, &rel, &d, |s| s.proxy = Etape::Fait);
                self.notifier(&cle, true);
            }
            Err(ErreurProxy::Annulee) => {}
            Err(e) => self.erreur_source(&cle, &rel, &d, true, false, e.to_string()),
        }
    }

    // ------------------------------------------------------------------------- Transcription

    fn faire_transcription(self: &Arc<Self>, moteur: &mut Option<Box<dyn Moteur>>, job: Job) {
        let Job {
            cle,
            rel,
            drapeaux: d,
        } = job;
        let (Some(dossier), false) = (self.dossier_de(&cle), d.annule()) else {
            return;
        };
        let Some(ffmpeg) = self.fournisseur.chemins().ffmpeg else {
            let m = "FFmpeg est introuvable : préparez d'abord les outils vidéo.".to_string();
            self.erreur_source(&cle, &rel, &d, false, true, m);
            return;
        };
        self.modifier(&cle, &rel, &d, |s| {
            s.transcription = Etape::EnCours { fraction: 0.0 };
        });
        self.notifier(&cle, true);
        if moteur.is_none() {
            let detail = |fraction: f64, phrase: &str| {
                self.modifier(&cle, &rel, &d, |s| {
                    s.transcription = Etape::EnCours { fraction };
                    s.detail = Some(phrase.to_string());
                });
                self.notifier(&cle, false);
            };
            match fabriquer_moteur(&self.donnees, &detail, &d.transcription) {
                Ok(m) => *moteur = Some(m),
                Err(m) => {
                    if !d.annule() {
                        self.erreur_source(&cle, &rel, &d, false, true, m);
                    }
                    return;
                }
            }
        }
        let Some(moteur) = moteur.as_deref() else {
            return;
        };
        self.modifier(&cle, &rel, &d, |s| s.detail = None);
        let progression = |p: Progression| {
            self.modifier(&cle, &rel, &d, |s| {
                s.transcription = Etape::EnCours {
                    fraction: p.faits as f64 / p.total.max(1) as f64,
                };
            });
            self.notifier(&cle, false);
        };
        let resultat = transcrire(
            &dossier.join("sources").join(&rel),
            Path::new(&rel),
            &ffmpeg,
            &dossier.join("transcriptions"),
            moteur,
            None,
            &d.transcription,
            &progression,
        );
        match resultat {
            Ok(_) => {
                self.indexer(&cle, &dossier, &rel);
                self.modifier(&cle, &rel, &d, |s| s.transcription = Etape::Fait);
                self.notifier(&cle, true);
            }
            Err(ErreurTranscription::Annule) => {}
            Err(e) => self.erreur_source(&cle, &rel, &d, false, true, e.to_string()),
        }
    }

    /// Met la transcription dans l'index de recherche (un cache : un échec n'arrête rien).
    fn indexer(&self, cle: &str, dossier: &Path, rel: &str) {
        let mut racine = dossier.to_path_buf();
        for _ in cle.split('/').filter(|s| !s.is_empty()) {
            racine.pop();
        }
        if let Some(parent) = self.fichier_index.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let resultat = Index::ouvrir(&self.fichier_index)
            .and_then(|mut i| i.indexer_transcription(&racine, cle, rel));
        if let Err(e) = resultat {
            eprintln!("Index : transcription de « {rel} » non indexée ({e}).");
        }
    }
}

// ---------------------------------------------------------------------------------------------------
// Commandes Tauri

/// Dépose des fichiers (chemins absolus) dans les sources du projet ; le travail part en fond.
#[tauri::command]
pub async fn sources_importer(
    projet: String,
    chemins: Vec<String>,
    sources: State<'_, MoteurSources>,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    let (cle, dossier) = espace.dossier_projet(&projet)?;
    sources.importer(&cle, &dossier, &chemins)
}

/// L'état des sources du projet, relu depuis le disque.
#[tauri::command]
pub async fn sources_etat(
    projet: String,
    sources: State<'_, MoteurSources>,
    espace: State<'_, EtatEspace>,
) -> Result<EtatSources, String> {
    let (cle, dossier) = espace.dossier_projet(&projet)?;
    Ok(sources.etat(&cle, &dossier))
}

/// Annule le travail en cours sur une source (`sources/x.mp4`).
#[tauri::command]
pub async fn sources_annuler(
    projet: String,
    chemin: String,
    sources: State<'_, MoteurSources>,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    let (cle, _) = espace.dossier_projet(&projet)?;
    sources.annuler(&cle, &chemin)
}

/// Refait ce qui était en erreur.
#[tauri::command]
pub async fn sources_relancer(
    projet: String,
    sources: State<'_, MoteurSources>,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    let (cle, dossier) = espace.dossier_projet(&projet)?;
    sources.relancer(&cle, &dossier);
    Ok(())
}

/// La transcription d'une source (`sources/x.mp4`).
#[tauri::command]
pub async fn transcription_lire(
    projet: String,
    source: String,
    espace: State<'_, EtatEspace>,
) -> Result<Transcription, String> {
    let (_, dossier) = espace.dossier_projet(&projet)?;
    MoteurSources::transcription_lire(&dossier, &source)
}

/// Cherche des mots prononcés dans les transcriptions (20 passages au plus par défaut).
#[tauri::command]
pub async fn chercher_passages(
    texte: String,
    limite: Option<usize>,
    sources: State<'_, MoteurSources>,
) -> Result<Vec<Passage>, String> {
    sources.chercher_passages(&texte, limite.unwrap_or(20))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(infos: Option<InfosMedia>, transcription: Etape) -> EtatSource {
        EtatSource {
            chemin: "sources/a/clip.mp4".into(),
            infos,
            import: Etape::Fait,
            proxy: Etape::Inutile,
            transcription,
            detail: None,
        }
    }

    fn infos(audio: bool) -> InfosMedia {
        InfosMedia {
            duree: 125.4,
            largeur: Some(1920),
            hauteur: Some(1080),
            images_par_seconde: Some(25.0),
            a_audio: audio,
            codec_video: Some("h264".into()),
            rotation: 0,
        }
    }

    #[test]
    fn la_ligne_d_une_source_est_compacte() {
        let e = source(Some(infos(true)), Etape::EnCours { fraction: 0.424 });
        assert_eq!(
            ligne_source(&e),
            "sources/a/clip.mp4, 02:05, 1920x1080, audio, transcription en cours : 42 %"
        );
        let e = source(Some(infos(false)), Etape::Inutile);
        assert_eq!(
            ligne_source(&e),
            "sources/a/clip.mp4, 02:05, 1920x1080, sans audio, rien à transcrire"
        );
        let e = source(
            None,
            Etape::Erreur {
                message: "FFmpeg absent".into(),
            },
        );
        assert_eq!(
            ligne_source(&e),
            "sources/a/clip.mp4, transcription en erreur : FFmpeg absent"
        );
    }
}
