//! Préparation du rendu, rendus, versions et essais d'un projet. Rien ici ne dépend de la fenêtre Tauri :
//! ce qui part vers l'interface passe par un [`Emetteur`] (branché sur `emit` par l'app, sur un canal par
//! les tests), et Node, FFmpeg, Chrome et HyperFrames par un [`Fournisseur`].
//!
//! # Événements (noms exacts dans [`SortieMoteur::nom`])
//!
//! - `rendu:preparation` : [`PayloadPreparation`], pendant l'installation de ce qui manque ;
//! - `rendu:progression` : [`PayloadRenduProgression`], pendant un rendu ;
//! - `rendu:fin` : [`PayloadRenduFin`], un rendu terminé ;
//! - `rendu:erreur` : [`PayloadRenduErreur`], un rendu échoué ou annulé ;
//! - `apercu:recharger` : [`PayloadRecharger`], un fichier de `scenes/` a changé.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::UNIX_EPOCH;

use champ_core::projet::Format;
use champ_core::sous_titres::SousTitre;
use champ_core::versions::{self, Version};
use champ_render::pack::{
    Annulation, Composant, EtapePack, EtatComposant, EtatPack, Progression as ProgressionPack,
};
use champ_render::rendu::{
    self, nom_de_format, DemandeRendu, ErreurRendu, GenreRendu, ProgressionRendu, ResultatRendu,
};
use serde::Serialize;
use tauri::State;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::espace::EtatEspace;
use crate::moteur::Fournisseur;

/// Ce qui est prêt et ce qui manque pour rendre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct EtatRendu {
    /// Node, FFmpeg et Chrome.
    pub pack: EtatPack,
    /// La ligne de commande HyperFrames et le lecteur sont installés.
    pub hyperframes: bool,
    /// Tout est là : un rendu peut démarrer sans rien télécharger.
    pub pret: bool,
}

/// Un composant à préparer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ComposantPrepare {
    Node,
    Ffmpeg,
    Chrome,
    Hyperframes,
}

impl ComposantPrepare {
    fn nom(self) -> &'static str {
        match self {
            Self::Node => "Node",
            Self::Ffmpeg => "FFmpeg",
            Self::Chrome => "Chrome",
            Self::Hyperframes => "HyperFrames",
        }
    }
}

impl From<Composant> for ComposantPrepare {
    fn from(c: Composant) -> Self {
        match c {
            Composant::Node => Self::Node,
            Composant::Ffmpeg => Self::Ffmpeg,
            Composant::Chrome => Self::Chrome,
        }
    }
}

/// Où en est la préparation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EtapePreparation {
    Telechargement,
    Verification,
    Extraction,
    /// Installation de HyperFrames (npm) : pas de pourcentage.
    Installation,
    /// Ce composant est prêt.
    Termine,
    /// Tout ce qui était demandé est prêt (`composant` absent).
    Pret,
    /// Une installation a échoué ; `message` dit pourquoi.
    Echec,
}

/// `rendu:preparation`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadPreparation {
    /// Le composant concerné ; absent pour `pret`.
    pub composant: Option<ComposantPrepare>,
    pub etape: EtapePreparation,
    /// Octets reçus (0 si inconnu).
    pub recus: u64,
    /// Octets à recevoir (0 si inconnu).
    pub total: u64,
    /// Une phrase simple à afficher.
    pub message: String,
}

/// `rendu:progression`.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadRenduProgression {
    /// Chemin relatif du projet.
    pub projet: String,
    pub progression: ProgressionRendu,
}

/// `rendu:fin`.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadRenduFin {
    pub projet: String,
    pub resultat: ResultatRendu,
}

/// `rendu:erreur`.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadRenduErreur {
    pub projet: String,
    /// Une phrase pour la personne.
    pub message: String,
    /// Le rendu a été annulé par la personne (ou par la fermeture de l'app).
    pub annule: bool,
    /// La version gardée avec les formats déjà finis, s'il y en a.
    pub version: Option<Version>,
}

/// `apercu:recharger`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadRecharger {
    /// Chemin relatif du projet.
    pub projet: String,
}

/// Un essai court déjà rendu (`rendus/essais/`).
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct EssaiRendu {
    /// Chemin relatif au projet (`rendus/essais/…mp4`), à donner à `media_url`.
    pub fichier: String,
    /// Date du fichier, RFC 3339.
    pub cree_le: String,
    /// Format, déduit du nom ; absent si le nom n'est pas reconnu.
    pub format: Option<Format>,
}

/// Comment un rendu s'est fini : le résultat, ou l'erreur annoncée à l'interface (`annule` distingue
/// l'annulation d'un échec).
pub type IssueRendu = Result<ResultatRendu, PayloadRenduErreur>;

/// Tout ce que le moteur envoie à l'interface.
#[derive(Debug, Clone)]
pub enum SortieMoteur {
    Preparation(PayloadPreparation),
    Progression(PayloadRenduProgression),
    Fin(PayloadRenduFin),
    Erreur(PayloadRenduErreur),
    Recharger(PayloadRecharger),
}

impl SortieMoteur {
    /// Le nom de l'événement Tauri.
    pub fn nom(&self) -> &'static str {
        match self {
            Self::Preparation(_) => "rendu:preparation",
            Self::Progression(_) => "rendu:progression",
            Self::Fin(_) => "rendu:fin",
            Self::Erreur(_) => "rendu:erreur",
            Self::Recharger(_) => "apercu:recharger",
        }
    }
}

/// Transmet une sortie à l'interface (appelée depuis des tâches de fond).
pub type Emetteur = Arc<dyn Fn(SortieMoteur) + Send + Sync>;

/// Ce qu'il faut préparer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Portee {
    /// L'aperçu : Node et HyperFrames (le lecteur). Pas de FFmpeg ni de Chrome.
    Apercu,
    /// Le rendu : Node, FFmpeg, Chrome, puis HyperFrames.
    Rendu,
    /// La génération par les fournisseurs : Node (le SDK s'installe ensuite avec npm).
    Generation,
}

impl Portee {
    fn composants(self) -> &'static [ComposantPrepare] {
        match self {
            Self::Generation => &[ComposantPrepare::Node],
            Self::Apercu => &[ComposantPrepare::Node, ComposantPrepare::Hyperframes],
            Self::Rendu => &[
                ComposantPrepare::Node,
                ComposantPrepare::Ffmpeg,
                ComposantPrepare::Chrome,
                ComposantPrepare::Hyperframes,
            ],
        }
    }
}

struct EnCours {
    annulation: Annulation,
    tache: Option<tauri::async_runtime::JoinHandle<()>>,
}

struct Commun {
    fournisseur: Arc<dyn Fournisseur>,
    emettre: Emetteur,
    /// Une seule installation à la fois ; les autres attendent la fin puis constatent que c'est fait.
    verrou_preparation: tokio::sync::Mutex<()>,
    /// Portées en cours de préparation en fond (pour ne pas les lancer deux fois).
    en_preparation: Mutex<HashSet<Portee>>,
    annulation_preparation: Mutex<Annulation>,
    rendus: Mutex<HashMap<String, EnCours>>,
}

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Préparation, rendus et versions. Se copie à peu de frais (état partagé).
#[derive(Clone)]
pub struct MoteurRendu {
    c: Arc<Commun>,
}

fn pret_pour_pack(e: &EtatComposant) -> bool {
    matches!(
        e,
        EtatComposant::Installe { .. } | EtatComposant::ReplieSysteme { .. }
    )
}

fn en_megaoctets(o: u64) -> u64 {
    o / (1024 * 1024)
}

fn payload_pack(p: &ProgressionPack) -> PayloadPreparation {
    let composant = ComposantPrepare::from(p.composant);
    let (etape, message) = match p.etape {
        EtapePack::Telechargement => (
            EtapePreparation::Telechargement,
            if p.octets_total > 0 {
                format!(
                    "Téléchargement de {} ({} sur {} Mo)…",
                    composant.nom(),
                    en_megaoctets(p.octets_recus),
                    en_megaoctets(p.octets_total)
                )
            } else {
                format!("Téléchargement de {}…", composant.nom())
            },
        ),
        EtapePack::Verification => (
            EtapePreparation::Verification,
            format!("Vérification de {}…", composant.nom()),
        ),
        EtapePack::Extraction => (
            EtapePreparation::Extraction,
            format!("Installation de {}…", composant.nom()),
        ),
        EtapePack::Termine => (
            EtapePreparation::Termine,
            format!("{} est prêt.", composant.nom()),
        ),
    };
    PayloadPreparation {
        composant: Some(composant),
        etape,
        recus: p.octets_recus,
        total: p.octets_total,
        message,
    }
}

impl MoteurRendu {
    pub fn nouveau(fournisseur: Arc<dyn Fournisseur>, emettre: Emetteur) -> Self {
        Self {
            c: Arc::new(Commun {
                fournisseur,
                emettre,
                verrou_preparation: tokio::sync::Mutex::new(()),
                en_preparation: Mutex::new(HashSet::new()),
                annulation_preparation: Mutex::new(Annulation::new()),
                rendus: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn fournisseur(&self) -> &Arc<dyn Fournisseur> {
        &self.c.fournisseur
    }

    pub fn emettre(&self, s: SortieMoteur) {
        (self.c.emettre)(s);
    }

    // ----------------------------------------------------------------------------- Préparation

    /// Ce qui est prêt et ce qui manque.
    pub fn etat(&self) -> EtatRendu {
        let pack = self.c.fournisseur.etat_pack();
        let hyperframes = self.c.fournisseur.hyperframes_installe();
        let pret = pret_pour_pack(&pack.node)
            && pret_pour_pack(&pack.ffmpeg)
            && pret_pour_pack(&pack.chrome)
            && hyperframes;
        EtatRendu {
            pack,
            hyperframes,
            pret,
        }
    }

    fn annoncer(&self, p: PayloadPreparation) {
        self.emettre(SortieMoteur::Preparation(p));
    }

    /// Installe ce qui manque pour `portee`, dans l'ordre (Node, FFmpeg, Chrome, puis HyperFrames), en
    /// annonçant l'avancement. Si une préparation est déjà en cours, attend sa fin. Rend `Ok` quand tout
    /// est prêt ; sinon un événement `echec` est émis et l'erreur est renvoyée.
    pub async fn assurer(&self, portee: Portee, annulation: &Annulation) -> Result<(), String> {
        let _seul = self.c.verrou_preparation.lock().await;
        for &composant in portee.composants() {
            if annulation.est_annulee() {
                return Err(self.echec(composant, "La préparation a été annulée.".into()));
            }
            let resultat = match composant {
                ComposantPrepare::Hyperframes => self.assurer_hyperframes().await,
                autre => self.assurer_pack(autre, annulation).await,
            };
            if let Err(message) = resultat {
                return Err(self.echec(composant, message));
            }
        }
        self.annoncer(PayloadPreparation {
            composant: None,
            etape: EtapePreparation::Pret,
            recus: 0,
            total: 0,
            message: "Tout est prêt.".into(),
        });
        Ok(())
    }

    fn echec(&self, composant: ComposantPrepare, message: String) -> String {
        self.annoncer(PayloadPreparation {
            composant: Some(composant),
            etape: EtapePreparation::Echec,
            recus: 0,
            total: 0,
            message: message.clone(),
        });
        message
    }

    async fn assurer_pack(
        &self,
        composant: ComposantPrepare,
        annulation: &Annulation,
    ) -> Result<(), String> {
        let genre = match composant {
            ComposantPrepare::Node => Composant::Node,
            ComposantPrepare::Ffmpeg => Composant::Ffmpeg,
            _ => Composant::Chrome,
        };
        let pack = self.c.fournisseur.etat_pack();
        let etat = match genre {
            Composant::Node => &pack.node,
            Composant::Ffmpeg => &pack.ffmpeg,
            Composant::Chrome => &pack.chrome,
        };
        match etat {
            EtatComposant::Installe { .. } | EtatComposant::ReplieSysteme { .. } => return Ok(()),
            EtatComposant::NonDisponible { raison } => return Err(raison.clone()),
            EtatComposant::Absent { .. } => {}
        }
        let moteur = self.clone();
        self.c
            .fournisseur
            .installer_pack(
                genre,
                Box::new(move |p| moteur.annoncer(payload_pack(&p))),
                annulation.clone(),
            )
            .await
    }

    async fn assurer_hyperframes(&self) -> Result<(), String> {
        if self.c.fournisseur.hyperframes_installe() {
            return Ok(());
        }
        self.annoncer(PayloadPreparation {
            composant: Some(ComposantPrepare::Hyperframes),
            etape: EtapePreparation::Installation,
            recus: 0,
            total: 0,
            message: "Installation de HyperFrames (première fois, un instant)…".into(),
        });
        self.c.fournisseur.installer_hyperframes().await?;
        self.annoncer(PayloadPreparation {
            composant: Some(ComposantPrepare::Hyperframes),
            etape: EtapePreparation::Termine,
            recus: 0,
            total: 0,
            message: "HyperFrames est prêt.".into(),
        });
        Ok(())
    }

    /// Lance la préparation en tâche de fond et rend la main. Sans effet si la même est déjà en cours.
    pub fn preparer_en_fond(&self, portee: Portee) {
        if !verrou(&self.c.en_preparation).insert(portee) {
            return;
        }
        let annulation = Annulation::new();
        *verrou(&self.c.annulation_preparation) = annulation.clone();
        let moteur = self.clone();
        tauri::async_runtime::spawn(async move {
            // Les échecs sont déjà annoncés par l'événement `echec`.
            let _ = moteur.assurer(portee, &annulation).await;
            verrou(&moteur.c.en_preparation).remove(&portee);
        });
    }

    /// Une préparation de cette portée tourne-t-elle encore ? Elle annonce `Pret` juste avant de se
    /// terminer : un nouvel appel à [`Self::preparer_en_fond`] pendant ce court instant est ignoré.
    pub fn preparation_en_cours(&self, portee: Portee) -> bool {
        verrou(&self.c.en_preparation).contains(&portee)
    }

    /// Interrompt le téléchargement en cours lancé par [`Self::preparer_en_fond`].
    pub fn annuler_preparation(&self) {
        verrou(&self.c.annulation_preparation).annuler();
    }

    // ----------------------------------------------------------------------------- Rendu

    /// Un rendu ou une préparation d'outils tourne-t-il, dans n'importe quel projet ?
    pub fn occupe(&self) -> bool {
        !verrou(&self.c.rendus).is_empty() || !verrou(&self.c.en_preparation).is_empty()
    }

    /// Y a-t-il un rendu en cours pour ce projet ?
    pub fn rendu_en_cours(&self, cle: &str) -> bool {
        verrou(&self.c.rendus).contains_key(cle)
    }

    /// Lance un rendu (essai ou complet) et rend la main tout de suite. Prépare d'abord ce qui manque.
    /// La suite arrive par `rendu:progression`, puis `rendu:fin` ou `rendu:erreur`.
    ///
    /// # Erreurs
    ///
    /// Un rendu est déjà en cours pour ce projet, ou aucun format n'est demandé.
    pub fn lancer(&self, cle: &str, dossier: &Path, demande: DemandeRendu) -> Result<(), String> {
        self.lancer_suivi(cle, dossier, demande).map(|_| ())
    }

    /// Comme [`Self::lancer`] (mêmes événements, même refus si un rendu tourne déjà), et rend de quoi
    /// attendre la fin : c'est ce qu'utilise l'outil `rendre` de l'agent. Abandonner le récepteur
    /// n'arrête pas le rendu ; pour l'arrêter, voir [`Self::annuler`].
    ///
    /// # Erreurs
    ///
    /// Les mêmes que [`Self::lancer`].
    pub fn lancer_suivi(
        &self,
        cle: &str,
        dossier: &Path,
        demande: DemandeRendu,
    ) -> Result<tokio::sync::oneshot::Receiver<IssueRendu>, String> {
        // Une image ou un carrousel se rend sans vidéo (rendu complet seulement).
        let pieces =
            matches!(demande.genre, GenreRendu::Complet) && (demande.image || demande.carrousel);
        if demande.formats.is_empty() && !pieces {
            return Err("Choisis au moins un format à rendre.".into());
        }
        let annulation = Annulation::new();
        {
            let mut rendus = verrou(&self.c.rendus);
            if rendus.contains_key(cle) {
                return Err(
                    "Un rendu est déjà en cours pour ce projet. Attends sa fin ou annule-le."
                        .into(),
                );
            }
            rendus.insert(
                cle.to_owned(),
                EnCours {
                    annulation: annulation.clone(),
                    tache: None,
                },
            );
        }
        let (fin, attente) = tokio::sync::oneshot::channel();
        let moteur = self.clone();
        let (cle2, dossier) = (cle.to_owned(), dossier.to_owned());
        let tache = tauri::async_runtime::spawn(async move {
            let issue = moteur
                .executer(&cle2, &dossier, demande, annulation.clone())
                .await;
            // Libéré avant l'annonce : la personne peut relancer dès qu'elle reçoit la fin.
            verrou(&moteur.c.rendus).remove(&cle2);
            let (sortie, issue) = match issue {
                Ok(resultat) => (
                    SortieMoteur::Fin(PayloadRenduFin {
                        projet: cle2,
                        resultat: resultat.clone(),
                    }),
                    Ok(resultat),
                ),
                Err(e) => {
                    let erreur = PayloadRenduErreur {
                        projet: cle2,
                        message: e.message,
                        annule: e.annule || annulation.est_annulee(),
                        version: e.version.map(|v| *v),
                    };
                    (SortieMoteur::Erreur(erreur.clone()), Err(erreur))
                }
            };
            moteur.emettre(sortie);
            // Personne n'attend forcément la fin (la personne a lancé le rendu elle-même).
            let _ = fin.send(issue);
        });
        if let Some(e) = verrou(&self.c.rendus).get_mut(cle) {
            e.tache = Some(tache);
        }
        Ok(attente)
    }

    async fn executer(
        &self,
        cle: &str,
        dossier: &Path,
        demande: DemandeRendu,
        annulation: Annulation,
    ) -> Result<ResultatRendu, ErreurTache> {
        self.assurer(Portee::Rendu, &annulation)
            .await
            .map_err(ErreurTache::simple)?;
        let commande = self.c.fournisseur.commande().map_err(ErreurTache::simple)?;
        let moteur = self.clone();
        let projet = cle.to_owned();
        rendu::rendre(
            &commande,
            dossier,
            demande,
            move |progression| {
                moteur.emettre(SortieMoteur::Progression(PayloadRenduProgression {
                    projet: projet.clone(),
                    progression,
                }));
            },
            annulation,
        )
        .await
        .map_err(ErreurTache::depuis)
    }

    /// Demande l'arrêt du rendu d'un projet (sans effet s'il n'y en a pas). Le rendu finit par
    /// `rendu:erreur` avec `annule`.
    pub fn annuler(&self, cle: &str) {
        if let Some(e) = verrou(&self.c.rendus).get(cle) {
            e.annulation.annuler();
        }
    }

    /// Annule tous les rendus et attend qu'ils soient finis : aucun Chrome ne survit. À la fermeture de l'app.
    pub async fn fermer_tout(&self) {
        self.annuler_preparation();
        let taches: Vec<_> = {
            let mut rendus = verrou(&self.c.rendus);
            rendus
                .values_mut()
                .filter_map(|e| {
                    e.annulation.annuler();
                    e.tache.take()
                })
                .collect()
        };
        for t in taches {
            let _ = t.await;
        }
    }

    // ----------------------------------------------------------------------------- Versions

    /// Revient à une version : l'état actuel est gardé comme une nouvelle version (renvoyée).
    ///
    /// # Erreurs
    ///
    /// Un rendu est en cours (il lit `scenes/`), ou la version n'existe pas.
    pub async fn revenir(&self, cle: &str, dossier: &Path, numero: u32) -> Result<Version, String> {
        if self.rendu_en_cours(cle) {
            return Err(
                "Un rendu est en cours : attends sa fin ou annule-le avant de revenir à une version."
                    .into(),
            );
        }
        let dossier = dossier.to_owned();
        tokio::task::spawn_blocking(move || versions::revenir_a(&dossier, numero))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }
}

/// Les versions d'un projet, de la plus ancienne à la plus récente.
pub fn versions_lister(dossier: &Path) -> Result<Vec<Version>, String> {
    versions::lister(dossier).map_err(|e| e.to_string())
}

/// Les essais courts de `rendus/essais/`, du plus récent au plus ancien. Les fichiers cachés ou
/// partiels (rendu en cours) sont ignorés.
pub fn essais_lister(dossier: &Path) -> Result<Vec<EssaiRendu>, String> {
    let essais = dossier.join("rendus").join("essais");
    let lecture = match std::fs::read_dir(&essais) {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("Impossible de lire les essais : {e}")),
    };
    let mut sortie: Vec<(std::time::SystemTime, EssaiRendu)> = Vec::new();
    for entree in lecture.flatten() {
        let nom = entree.file_name().to_string_lossy().into_owned();
        if nom.starts_with('.') || !nom.ends_with(".mp4") || !entree.path().is_file() {
            continue;
        }
        let modifie = entree
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(UNIX_EPOCH);
        let cree_le = OffsetDateTime::from(modifie)
            .format(&Rfc3339)
            .unwrap_or_default();
        sortie.push((
            modifie,
            EssaiRendu {
                fichier: format!("rendus/essais/{nom}"),
                cree_le,
                format: format_du_nom(&nom),
            },
        ));
    }
    sortie.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.fichier.cmp(&a.1.fichier)));
    Ok(sortie.into_iter().map(|(_, e)| e).collect())
}

/// `20261128T101500Z-16x9.mp4` ou `…-16x9-2.mp4` : le format est le dernier nom de format du fichier.
fn format_du_nom(nom: &str) -> Option<Format> {
    let sans = nom.strip_suffix(".mp4")?;
    let sans = match sans.rsplit_once('-') {
        Some((debut, n)) if n.bytes().all(|b| b.is_ascii_digit()) && !n.is_empty() => debut,
        _ => sans,
    };
    [
        Format::Paysage,
        Format::Vertical,
        Format::Carre,
        Format::Portrait,
    ]
    .into_iter()
    .find(|f| sans.ends_with(&format!("-{}", nom_de_format(*f))))
}

/// Les clips du projet (`scenes/clips/<nom>/index.html`), à mettre dans `DemandeRendu.clips`.
pub fn clips_lister_dans(dossier: &Path) -> Vec<String> {
    rendu::lister_clips(dossier)
}

/// Ce que le projet peut ajouter à un export : ses clips, et la présence d'une image et d'un carrousel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PiecesExportables {
    /// Les clips, par ordre alphabétique (vide s'il n'y en a pas).
    pub clips: Vec<String>,
    /// `scenes/image/index.html` existe : la case « Image » est proposée.
    pub image: bool,
    /// `scenes/carrousel/index.html` existe : la case « Carrousel » est proposée.
    pub carrousel: bool,
}

/// Les pièces exportables d'un projet, à la place de la liste des clips seule : la commande garde son
/// nom (`clips_lister`), l'interface lit `clips`, `image` et `carrousel`.
pub fn pieces_exportables_dans(dossier: &Path) -> PiecesExportables {
    PiecesExportables {
        clips: clips_lister_dans(dossier),
        image: rendu::image_presente(dossier),
        carrousel: rendu::carrousel_presente(dossier),
    }
}

/// Les clips du projet, et la présence d'une image et d'un carrousel (voir [`PiecesExportables`]).
#[tauri::command]
pub async fn clips_lister(
    projet: String,
    espace: State<'_, EtatEspace>,
) -> Result<PiecesExportables, String> {
    let (_, dossier) = espace.dossier_projet(&projet)?;
    Ok(pieces_exportables_dans(&dossier))
}

/// Les sous-titres du format, calculés depuis la composition actuelle (`scenes/`) et les transcriptions
/// corrigées, dans le temps du film : de quoi les afficher par-dessus l'aperçu. Vide s'il n'y a rien à
/// sous-titrer (aucun clip de source, ou sources pas transcrites).
#[tauri::command]
pub async fn sous_titres_apercu(
    projet: String,
    format: Format,
    moteur: State<'_, MoteurRendu>,
    espace: State<'_, EtatEspace>,
) -> Result<Vec<SousTitre>, String> {
    let (_, dossier) = espace.dossier_projet(&projet)?;
    let ffprobe = moteur.fournisseur().chemins().ffprobe;
    sous_titres_apercu_dans(dossier, format, ffprobe).await
}

/// Cœur de [`sous_titres_apercu`], sans la fenêtre.
pub async fn sous_titres_apercu_dans(
    dossier: std::path::PathBuf,
    format: Format,
    ffprobe: Option<std::path::PathBuf>,
) -> Result<Vec<SousTitre>, String> {
    tokio::task::spawn_blocking(move || {
        champ_render::sous_titres::sous_titres_apercu_avec(&dossier, format, ffprobe.as_deref())
            .map(|c| c.sous_titres)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

struct ErreurTache {
    message: String,
    annule: bool,
    /// Boxée : garde l'erreur petite (`result_large_err`).
    version: Option<Box<Version>>,
}

impl ErreurTache {
    fn simple(message: String) -> Self {
        Self {
            message,
            annule: false,
            version: None,
        }
    }

    fn depuis(e: ErreurRendu) -> Self {
        let message = e.to_string();
        let (annule, version) = match e {
            ErreurRendu::Annule { version } => (true, version),
            ErreurRendu::Echec { version, .. }
            | ErreurRendu::SortieAbsente { version, .. }
            | ErreurRendu::Piece { version, .. }
            | ErreurRendu::Gravure { version, .. } => (false, version),
            _ => (false, None),
        };
        Self {
            message,
            annule,
            version,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_format_se_lit_dans_le_nom_de_l_essai() {
        assert_eq!(
            format_du_nom("20261128T101500Z-16x9.mp4"),
            Some(Format::Paysage)
        );
        assert_eq!(
            format_du_nom("20261128T101500Z-9x16-2.mp4"),
            Some(Format::Vertical)
        );
        assert_eq!(
            format_du_nom("20261128T101500Z-1x1-12.mp4"),
            Some(Format::Carre)
        );
        assert_eq!(format_du_nom("n-importe-quoi.mp4"), None);
        assert_eq!(format_du_nom("16x9.txt"), None);
    }

    #[tokio::test]
    async fn clips_et_sous_titres_de_l_apercu() {
        let t = tempfile::tempdir().unwrap();
        let ecrire = |rel: &str, contenu: &str| {
            let p = t.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, contenu).unwrap();
        };
        ecrire(
            "projet.json",
            r#"{"version":1,"nom":"x","formats":["16:9"]}"#,
        );
        ecrire("scenes/clips/teaser/index.html", "<html></html>");
        ecrire(
            "scenes/index.html",
            r#"<video src="../sources/a.mp4" data-start="0" data-duration="3"></video>"#,
        );
        ecrire(
            "transcriptions/a.mp4.json",
            r#"{"langue":"fr","modele":"x","duree_s":3.0,"mots":[{"texte":"Salut","debut_s":0.0,"fin_s":1.0,"proba":1.0},{"texte":"tout","debut_s":1.0,"fin_s":1.5,"proba":1.0},{"texte":"le","debut_s":1.5,"fin_s":1.8,"proba":1.0},{"texte":"monde.","debut_s":1.8,"fin_s":2.5,"proba":1.0}]}"#,
        );
        assert_eq!(clips_lister_dans(t.path()), ["teaser"]);
        let p = pieces_exportables_dans(t.path());
        assert_eq!((p.image, p.carrousel), (false, false));
        ecrire("scenes/image/index.html", "<html></html>");
        let p = pieces_exportables_dans(t.path());
        assert_eq!(
            (p.clips, p.image, p.carrousel),
            (vec!["teaser".to_string()], true, false)
        );
        ecrire("scenes/carrousel/index.html", "<html></html>");
        assert!(pieces_exportables_dans(t.path()).carrousel);
        let s = sous_titres_apercu_dans(t.path().to_path_buf(), Format::Paysage, None)
            .await
            .unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].lignes, ["Salut tout le monde."]);
        // Format sans composition : une phrase claire.
        let e = sous_titres_apercu_dans(t.path().to_path_buf(), Format::Vertical, None)
            .await
            .unwrap_err();
        assert!(e.contains("9:16"), "{e}");
    }

    #[test]
    fn les_noms_d_evenements_sont_ceux_de_l_interface() {
        let p = PayloadRecharger { projet: "a".into() };
        assert_eq!(SortieMoteur::Recharger(p).nom(), "apercu:recharger");
    }

    #[test]
    fn le_moteur_est_occupe_pendant_un_rendu_ou_une_preparation() {
        let m = MoteurRendu::nouveau(
            Arc::new(crate::moteur::FauxFournisseur::vide()),
            Arc::new(|_| {}),
        );
        assert!(!m.occupe());
        verrou(&m.c.rendus).insert(
            "p".into(),
            EnCours {
                annulation: Annulation::new(),
                tache: None,
            },
        );
        assert!(m.occupe());
        verrou(&m.c.rendus).clear();
        assert!(!m.occupe());
        verrou(&m.c.en_preparation).insert(Portee::Rendu);
        assert!(m.occupe());
    }
}
