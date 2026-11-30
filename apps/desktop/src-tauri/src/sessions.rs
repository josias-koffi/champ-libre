//! Les sessions avec l'agent : au plus une par projet, ouverte au premier message.
//!
//! Tout ce module est indépendant de la fenêtre Tauri : ce qui part vers l'interface passe par un
//! [`Emetteur`] que l'app branche sur `emit`, et que les tests branchent sur un canal.
//!
//! - La session s'ouvre à `envoyer` (relais MCP, commande ACP, `Session::ouvrir`) et dure jusqu'à
//!   `fermer`, à la disparition du projet ou à la sortie de l'app.
//! - Un seul tour à la fois par projet. Le tour tourne en tâche de fond.
//! - Les demandes de permission passent par la politique d'autonomie, relue dans `projet.json` à chaque
//!   demande. Ce qui n'est pas accepté seul devient une carte, comme `proposer_plan` et `demander_choix`.
//! - Les outils `apercu_afficher` et `rendre` passent par ce module : le premier émet `apercu:afficher`, le
//!   second lance le rendu du [`MoteurRendu`] (mêmes événements `rendu:*` que la commande `rendu_lancer`) et
//!   attend sa fin, sans délai. Un rendu complet est d'abord proposé à la personne, sauf en `fais_et_montre`.
//! - Les outils de marque (`marque_lire`, `marque_proposer`, `regle_proposer`) lisent et écrivent
//!   `marques/<dossier>/marque.json` du dossier de travail ; la fiche validée est copiée dans `<projet>/marque/`.
//!   Un rendu complet est précédé d'un contrôle des couleurs et polices (carte « écarts »).
//! - Une **session de marque** a pour dossier celui d'une marque (`marques/<dossier>/`, avec `marque.json`) :
//!   c'est l'import d'une charte par l'agent. Pas de `projet.json` : autonomie par défaut, journal dans
//!   `<marque>/.champ/discussion.jsonl`, et les outils propres au projet répondent qu'il n'y en a pas.
//! - `fournisseurs_lire` et `generer` passent par ce module et par `generation` : le premier dit à l'agent
//!   ce qu'on peut faire (jamais une clé), le second montre le prix (carte de coût, toujours pour une
//!   génération payante), gère la clé manquante et les plafonds, génère en attendant la fin (événements
//!   `generation:avancement` et `generation:fin`, arrêt avec le tour) et range le fichier dans
//!   `sources/genere/`.
//! - Tout est écrit au fil de l'eau dans `<projet>/.champ/discussion.jsonl` (voir `discussion`).

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use time::OffsetDateTime;

use champ_agent::{
    ChoixPermission, CommandeAgent, DemandePermission, Ecouteur, EvenementAgent, FinDeTour,
    ServeurMcp, Session, StatutAgent,
};
use champ_core::agents::{self, GenreAgent, Recherche};
use champ_core::autonomie::{decider, Decision, GenreAction};
use champ_core::budget::{controler, Montant};
use champ_core::controle::{self, RapportControle};
use champ_core::marque_fichiers::{self, DOSSIER_MARQUE_PROJET, FICHIER_POLICES_CSS};
use champ_core::marques::{
    self, Marque, OrigineRegle, DOSSIER_CHARTE, DOSSIER_MARQUES, DOSSIER_POLICES, FICHIER_MARQUE,
};
use champ_core::projet::{self, Autonomie, Format};
use champ_core::reglages::choisir_agent;
use champ_mcp::fournisseurs::{
    texte_annulee, texte_autres_voix, texte_bloque, texte_echec, texte_faire_sans, texte_lot,
    texte_lot_vide, texte_refus, texte_reussite, texte_voix_choisie, BilanLot,
};
use champ_mcp::{
    AppelOutil, DemandeApercu, DemandeChoix, DemandeGenerer, DemandeLot, DemandeRegle,
    DemandeRendre, GenreDemande, GenrePiece, Gestionnaire, OptionChoix, PropositionCampagne,
    PropositionMarque, PropositionPlan, PropositionVoix, QualiteDemandee, Relais, ReponseCampagne,
    ReponsePlan, SousTitresDemandes, UsageGeneration,
};
use champ_providers::{Annulation, Avancement, Etape as EtapeFournisseur};
use champ_render::rendu::{
    nom_de_format, DemandeRendu, GenreRendu, ModeSousTitres, Qualite, ResultatRendu,
};
use serde::Serialize;
use serde_json::json;
use tokio::sync::{oneshot, watch};

use crate::agent::{etat_agent, Detection, EtatAgent};
use crate::cartes::{
    Carte, CarteCleManquante, CarteCout, CarteCoutLot, CartePlafond, ContenuCarte, ImageCoutLot,
    ReponseCarte,
};
use crate::discussion::{
    self, texte_pour_agent, texte_sans_mot, valider_fichiers, ContenuEntree, EntreeDiscussion,
    FichierJoint,
};
use crate::fournisseurs::EtatFournisseurs;
use crate::generation::{self, Choix, Contexte, Execution, Issue};
use crate::moteur::{completer_outils, Fournisseur};
use crate::outils_generation::OutilsGeneration;
use crate::rendu::{IssueRendu, MoteurRendu};
use crate::sources::{
    etat_sources_depuis_disque, ligne_source, texte_transcription, Etape, MoteurSources,
};

/// Nom sous lequel le serveur MCP de Champ est déclaré à l'agent.
pub const NOM_SERVEUR_MCP: &str = "champ";

/// Délai accordé à la détection des agents avant un premier message.
const DELAI_DETECTION: Duration = Duration::from_secs(30);
/// Délai accordé à un tour pour s'arrêter à la fermeture d'une session.
const DELAI_ARRET_TOUR: Duration = Duration::from_secs(10);
/// Réponse de l'agent annulé par la personne.
const ANNULE: &str = "La personne a annulé : ne continue pas cette demande.";
/// Réponse des outils de projet dans une session de marque.
const PAS_DE_PROJET: &str =
    "Il n'y a pas de projet dans une session de marque : cet outil sert dans un \
                             projet. Ici, lis la charte et propose la fiche avec marque_proposer.";
/// Nombre maximal d'éléments donnés à l'agent par `projet_lire`.
const FICHIERS_MAX: usize = 300;

/// Un événement d'un tour (`agent:evenement`).
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadEvenement {
    /// Chemin relatif du projet.
    pub projet: String,
    /// Ce que fait l'agent.
    pub evenement: EvenementAgent,
}

/// Une carte à montrer (`agent:carte`).
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadCarte {
    /// Chemin relatif du projet.
    pub projet: String,
    /// La carte.
    pub carte: Carte,
}

/// Une carte à retirer, sans réponse (`agent:carte_retiree`).
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadCarteRetiree {
    /// Chemin relatif du projet.
    pub projet: String,
    /// Identifiant de la carte.
    pub id: String,
}

/// Fin d'un tour (`agent:fin`).
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadFin {
    /// Chemin relatif du projet.
    pub projet: String,
    /// Comment le tour s'est terminé.
    pub fin: FinDeTour,
}

/// Un tour qui n'a pas pu se faire (`agent:erreur`).
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadErreur {
    /// Chemin relatif du projet.
    pub projet: String,
    /// Message lisible.
    pub message: String,
}

/// Une action laissée passer par l'autonomie (`agent:accorde_seul`).
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadAccordeSeul {
    /// Chemin relatif du projet.
    pub projet: String,
    /// Titre de l'action.
    pub titre: String,
}

/// L'agent demande à l'aperçu de se montrer (`apercu:afficher`, outil `apercu_afficher`).
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadAfficher {
    /// Chemin relatif du projet.
    pub projet: String,
    /// Recharger la composition depuis le disque.
    pub recharger: bool,
    /// Place la tête de lecture à cet instant (secondes), s'il est donné.
    pub temps_s: Option<f64>,
    /// Montre le cadre de ce format, s'il est donné.
    pub format: Option<Format>,
}

/// Où en est une génération (`generation:avancement`).
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum EtapeGeneration {
    /// La génération part.
    Depart,
    /// Dans la file du fournisseur.
    EnFile {
        /// Place dans la file, si le fournisseur la donne.
        position: Option<u32>,
    },
    /// Le fournisseur travaille.
    EnCours {
        /// Avancement entre 0 et 100, s'il est connu.
        pourcent: Option<f32>,
    },
    /// Le fichier arrive sur le disque.
    Telechargement,
}

/// Avancement d'une génération (`generation:avancement`) : de quoi montrer une carte non bloquante dans la
/// discussion, qui se termine par `generation:fin`.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadGeneration {
    /// Chemin relatif du projet.
    pub projet: String,
    /// Ce qu'on génère.
    pub usage: UsageGeneration,
    /// Où en est la génération.
    pub etape: EtapeGeneration,
    /// Phrase du fournisseur, s'il en donne une.
    pub message: Option<String>,
    /// Identifiant du fournisseur.
    pub fournisseur: String,
    /// Nom à afficher.
    pub nom_fournisseur: String,
    /// Identifiant du modèle.
    pub modele: String,
    /// Nom à afficher.
    pub nom_modele: String,
    /// Quelle image d'un lot (« Image 2 sur 5 ») ; absent pour une génération seule.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub lot: Option<IndiceLot>,
}

/// Où en est un lot d'images : la `rang`-ième des `total` images gardées (à partir de 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct IndiceLot {
    pub rang: usize,
    pub total: usize,
}

/// Comment une génération s'est terminée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum IssueGeneration {
    /// Le fichier est dans le projet.
    Reussie,
    /// Le fournisseur a échoué.
    Echouee,
    /// La personne a arrêté.
    Annulee,
}

/// Fin d'une génération (`generation:fin`) : la carte d'avancement se ferme.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadGenerationFin {
    /// Chemin relatif du projet.
    pub projet: String,
    /// Ce qu'on générait.
    pub usage: UsageGeneration,
    /// Comment ça s'est passé.
    pub issue: IssueGeneration,
    /// Le fichier, relatif au projet (`sources/genere/…`), si réussie.
    pub fichier: Option<String>,
    /// Ce qui a été compté si réussie, ou la raison de l'échec.
    pub message: Option<String>,
    /// Identifiant du fournisseur.
    pub fournisseur: String,
    /// Nom à afficher.
    pub nom_fournisseur: String,
    /// Identifiant du modèle.
    pub modele: String,
    /// Nom à afficher.
    pub nom_modele: String,
    /// Quelle image d'un lot ; absent pour une génération seule.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub lot: Option<IndiceLot>,
}

/// Où en est l'installation de l'adaptateur de l'agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EtatInstallation {
    /// Installation lancée.
    EnCours,
    /// Terminée.
    Fait,
    /// Échouée.
    Echec,
}

/// Installation de l'adaptateur (`agent:installation`).
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadInstallation {
    /// Où elle en est.
    pub etat: EtatInstallation,
    /// Phrase à montrer.
    pub message: String,
}

/// Ce que les sessions annoncent à l'interface.
#[derive(Debug, Clone)]
pub enum Sortie {
    /// `agent:evenement`.
    Evenement(PayloadEvenement),
    /// `agent:carte`.
    Carte(Box<PayloadCarte>),
    /// `agent:carte_retiree`.
    CarteRetiree(PayloadCarteRetiree),
    /// `agent:fin`.
    Fin(PayloadFin),
    /// `agent:erreur`.
    Erreur(PayloadErreur),
    /// `agent:accorde_seul`.
    AccordeSeul(PayloadAccordeSeul),
    /// `agent:installation`.
    Installation(PayloadInstallation),
    /// `apercu:afficher`.
    Afficher(PayloadAfficher),
    /// `generation:avancement`.
    Generation(PayloadGeneration),
    /// `generation:fin`.
    GenerationFin(PayloadGenerationFin),
}

impl Sortie {
    /// Nom de l'événement Tauri.
    pub fn nom(&self) -> &'static str {
        match self {
            Self::Evenement(_) => "agent:evenement",
            Self::Carte(_) => "agent:carte",
            Self::CarteRetiree(_) => "agent:carte_retiree",
            Self::Fin(_) => "agent:fin",
            Self::Erreur(_) => "agent:erreur",
            Self::AccordeSeul(_) => "agent:accorde_seul",
            Self::Installation(_) => "agent:installation",
            Self::Afficher(_) => "apercu:afficher",
            Self::Generation(_) => "generation:avancement",
            Self::GenerationFin(_) => "generation:fin",
        }
    }
}

/// Fonction qui transmet une [`Sortie`] (appelée depuis des tâches de fond).
pub type Emetteur = Arc<dyn Fn(Sortie) + Send + Sync>;

/// Ce que l'interface sait d'une session : de quoi se remettre à jour après un rechargement.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct StatutSession {
    /// Un tour est en cours (ou la session est en train de s'ouvrir).
    pub tour_en_cours: bool,
    /// La session avec l'agent est ouverte.
    pub session_ouverte: bool,
    /// Les cartes qui attendent une réponse.
    pub cartes: Vec<Carte>,
}

/// Réglages de l'app pour les sessions.
#[derive(Debug, Clone)]
pub struct ConfigAgents {
    /// Programme lancé par l'agent pour le serveur MCP (`champ mcp`) : l'exécutable de l'app.
    pub programme_mcp: PathBuf,
    /// Dossier où sont installés les adaptateurs ACP.
    pub dossier_adaptateurs: PathBuf,
}

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Une carte posée à la personne, avec de quoi réveiller celui qui attend.
struct EnAttente {
    carte: Carte,
    reponse: oneshot::Sender<Option<ReponseCarte>>,
}

/// Un outil de l'agent pas encore terminé, gardé jusqu'à son statut final pour une seule entrée.
struct OutilEnCours {
    quand: String,
    id: String,
    titre: String,
    genre: GenreAction,
    statut: StatutAgent,
}

/// Écrit le journal : regroupe les morceaux de texte et les mises à jour d'outil.
struct Journal {
    dossier: PathBuf,
    texte: String,
    texte_quand: String,
    outils: Vec<OutilEnCours>,
}

impl Journal {
    fn nouveau(dossier: PathBuf) -> Self {
        Self {
            dossier,
            texte: String::new(),
            texte_quand: String::new(),
            outils: Vec::new(),
        }
    }

    fn ecrire(&self, entree: &EntreeDiscussion) {
        if let Err(e) = discussion::ajouter(&self.dossier, entree) {
            eprintln!(
                "Discussion : écriture impossible dans {} : {e}",
                self.dossier.display()
            );
        }
    }

    fn vider_texte(&mut self) {
        if !self.texte.is_empty() {
            let texte = std::mem::take(&mut self.texte);
            let quand = std::mem::take(&mut self.texte_quand);
            self.ecrire(&EntreeDiscussion {
                quand,
                contenu: ContenuEntree::Agent { texte },
            });
        }
    }

    /// Écrit une entrée, après le texte en cours : l'ordre du journal est celui de la conversation.
    fn entree(&mut self, contenu: ContenuEntree) {
        self.vider_texte();
        self.ecrire(&EntreeDiscussion::maintenant(contenu));
    }

    fn ecrire_outil(&self, o: &OutilEnCours) {
        self.ecrire(&EntreeDiscussion {
            quand: o.quand.clone(),
            contenu: ContenuEntree::Outil {
                id: o.id.clone(),
                titre: o.titre.clone(),
                genre: o.genre,
                statut: o.statut,
            },
        });
    }

    fn evenement(&mut self, e: &EvenementAgent) {
        if let EvenementAgent::Texte { morceau } = e {
            if self.texte.is_empty() {
                self.texte_quand = EntreeDiscussion::maintenant(ContenuEntree::Agent {
                    texte: String::new(),
                })
                .quand;
            }
            self.texte.push_str(morceau);
            return;
        }
        self.vider_texte();
        match e {
            EvenementAgent::Outil {
                id,
                titre,
                genre,
                statut,
                ..
            } => {
                let outil = OutilEnCours {
                    quand: EntreeDiscussion::maintenant(ContenuEntree::Agent {
                        texte: String::new(),
                    })
                    .quand,
                    id: id.clone(),
                    titre: titre.clone(),
                    genre: *genre,
                    statut: *statut,
                };
                self.outils.retain(|o| o.id != outil.id);
                if final_(*statut) {
                    self.ecrire_outil(&outil);
                } else {
                    self.outils.push(outil);
                }
            }
            EvenementAgent::OutilMaj {
                id, statut, titre, ..
            } => {
                if let Some(i) = self.outils.iter().position(|o| &o.id == id) {
                    if let Some(s) = statut {
                        self.outils[i].statut = *s;
                    }
                    if let Some(t) = titre {
                        self.outils[i].titre.clone_from(t);
                    }
                    if final_(self.outils[i].statut) {
                        let o = self.outils.remove(i);
                        self.ecrire_outil(&o);
                    }
                }
            }
            EvenementAgent::Erreur { message } => {
                self.entree(ContenuEntree::Erreur {
                    message: message.clone(),
                });
            }
            _ => {}
        }
    }

    /// Fin d'un tour : le texte en cours et les outils restés ouverts sont écrits tels quels.
    fn terminer(&mut self) {
        self.vider_texte();
        for o in std::mem::take(&mut self.outils) {
            self.ecrire_outil(&o);
        }
    }
}

fn final_(s: StatutAgent) -> bool {
    matches!(s, StatutAgent::Fait | StatutAgent::Echec)
}

/// Ce qui est partagé entre tous les projets.
struct Commun {
    config: ConfigAgents,
    emettre: Emetteur,
    detection: watch::Sender<Option<Arc<Detection>>>,
    prefere: Mutex<Option<GenreAgent>>,
    /// Commande d'agent imposée (tests : le faux agent). Sinon, celle de l'agent détecté.
    commande_fixee: Mutex<Option<CommandeAgent>>,
    /// Le pack d'exécution : son Node sert à l'agent quand l'ordinateur n'en a pas.
    fournisseur: Mutex<Option<Arc<dyn Fournisseur>>>,
    /// Le moteur de rendu : l'outil `rendre` passe par lui, comme la commande `rendu_lancer`.
    moteur: Mutex<Option<MoteurRendu>>,
    /// Les sources : les outils `transcrire` et `transcription_lire` passent par lui.
    sources: Mutex<Option<MoteurSources>>,
    /// Le catalogue des fournisseurs et le journal des coûts de l'app : l'outil `generer` en dépend.
    fournisseurs: Mutex<Option<EtatFournisseurs>>,
    /// Le SDK de génération : préparé à la demande quand `generer` le trouve absent.
    outils_generation: Mutex<Option<OutilsGeneration>>,
    projets: Mutex<HashMap<String, Arc<ProjetEtat>>>,
    compteur: AtomicU64,
    /// Début de l'app en millisecondes : rend les identifiants de cartes uniques d'un lancement à l'autre.
    depart: u128,
}

/// Une session de projet et tout ce qui l'entoure.
struct ProjetEtat {
    commun: Arc<Commun>,
    cle: String,
    dossier: PathBuf,
    /// Session d'import d'une marque : le dossier est celui d'une marque, pas d'un projet.
    session_de_marque: bool,
    /// Un tour est en cours, ou la session s'ouvre.
    occupe: AtomicBool,
    annulation: AtomicBool,
    ferme: AtomicBool,
    session: Mutex<Option<Arc<Session>>>,
    relais: Mutex<Option<Relais>>,
    tour: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    cartes: Mutex<HashMap<String, EnAttente>>,
    journal: Mutex<Journal>,
}

/// L'écouteur de l'agent d'un projet.
struct Ecoute(Arc<ProjetEtat>);

impl Ecouteur for Ecoute {
    fn evenement(&self, e: EvenementAgent) {
        let etat = &self.0;
        (etat.commun.emettre)(Sortie::Evenement(PayloadEvenement {
            projet: etat.cle.clone(),
            evenement: e.clone(),
        }));
        verrou(&etat.journal).evenement(&e);
    }

    fn permission(
        &self,
        d: DemandePermission,
    ) -> Pin<Box<dyn Future<Output = ChoixPermission> + Send>> {
        let etat = self.0.clone();
        Box::pin(async move { etat.permission(d).await })
    }
}

impl ProjetEtat {
    fn emettre(&self, s: Sortie) {
        (self.commun.emettre)(s);
    }

    /// L'autonomie est relue à chaque demande : la personne peut la changer en cours de route. Si
    /// `projet.json` est illisible, on demande tout.
    async fn permission(self: &Arc<Self>, d: DemandePermission) -> ChoixPermission {
        let autonomie = if self.session_de_marque {
            Autonomie::default()
        } else {
            projet::lire(&self.dossier)
                .map(|p| p.autonomie)
                .unwrap_or(Autonomie::DemandeTout)
        };
        match decider(autonomie, &self.dossier, d.genre, &d.chemins) {
            Decision::Accepter => {
                verrou(&self.journal).entree(ContenuEntree::AccordeSeul {
                    titre: d.titre.clone(),
                });
                self.emettre(Sortie::AccordeSeul(PayloadAccordeSeul {
                    projet: self.cle.clone(),
                    titre: d.titre,
                }));
                ChoixPermission::Autoriser
            }
            Decision::Demander => match self.demander(ContenuCarte::Permission(d)).await {
                Some(ReponseCarte::Permission(choix)) => choix,
                _ => ChoixPermission::Annule,
            },
        }
    }

    /// Montre une carte et attend la réponse. `None` : la carte a été retirée sans réponse.
    async fn demander(self: &Arc<Self>, contenu: ContenuCarte) -> Option<ReponseCarte> {
        if self.ferme.load(Ordering::SeqCst) || self.annulation.load(Ordering::SeqCst) {
            return None;
        }
        let n = self.commun.compteur.fetch_add(1, Ordering::SeqCst) + 1;
        let id = format!("c{:x}-{n}", self.commun.depart);
        let carte = Carte {
            id: id.clone(),
            contenu,
        };
        let (reponse, attente) = oneshot::channel();
        verrou(&self.cartes).insert(
            id,
            EnAttente {
                carte: carte.clone(),
                reponse,
            },
        );
        self.emettre(Sortie::Carte(Box::new(PayloadCarte {
            projet: self.cle.clone(),
            carte,
        })));
        attente.await.ok().flatten()
    }

    fn repondre(&self, id: &str, reponse: ReponseCarte) -> Result<(), String> {
        let attente = {
            let mut cartes = verrou(&self.cartes);
            let Some(a) = cartes.get(id) else {
                return Err(
                    "Cette carte n'attend plus de réponse : elle a été retirée ou a déjà reçu la sienne."
                        .to_string(),
                );
            };
            if !a.carte.contenu.accepte(&reponse) {
                return Err(format!(
                    "Cette carte demande {} : la réponse envoyée ne correspond pas.",
                    a.carte.contenu.genre()
                ));
            }
            cartes.remove(id).expect("carte présente")
        };
        verrou(&self.journal).entree(ContenuEntree::Carte {
            carte: attente.carte,
            reponse: Some(reponse.clone()),
        });
        let _ = attente.reponse.send(Some(reponse));
        Ok(())
    }

    /// Retire toutes les cartes en attente : leurs demandeurs reçoivent « annulé ».
    fn retirer_cartes(&self) {
        let toutes: Vec<EnAttente> = verrou(&self.cartes).drain().map(|(_, a)| a).collect();
        for a in toutes {
            verrou(&self.journal).entree(ContenuEntree::Carte {
                carte: a.carte.clone(),
                reponse: None,
            });
            self.emettre(Sortie::CarteRetiree(PayloadCarteRetiree {
                projet: self.cle.clone(),
                id: a.carte.id,
            }));
            let _ = a.reponse.send(None);
        }
    }

    fn gestionnaire(self: &Arc<Self>) -> Gestionnaire {
        let faible: Weak<ProjetEtat> = Arc::downgrade(self);
        Arc::new(move |appel| {
            let etat = faible.upgrade();
            Box::pin(async move {
                let Some(etat) = etat else {
                    return Err("La session avec Champ Libre est fermée.".to_string());
                };
                etat.appel_outil(appel).await
            })
        })
    }

    async fn appel_outil(self: &Arc<Self>, appel: AppelOutil) -> Result<String, String> {
        match appel {
            AppelOutil::ProjetLire if self.session_de_marque => texte_marque(&self.dossier),
            AppelOutil::ProjetLire => {
                let sources = verrou(&self.commun.sources).clone();
                texte_projet_avec(
                    &self.dossier,
                    sources.as_ref().map(|m| (m, self.cle.as_str())),
                )
            }
            AppelOutil::ProposerPlan(plan) => {
                match self.demander(ContenuCarte::Plan(plan.clone())).await {
                    Some(ReponseCarte::Plan(r)) => {
                        let mut texte = r.texte();
                        if r.validee && !self.session_de_marque {
                            match ecrire_plan_md(
                                &self.dossier,
                                &plan,
                                &r,
                                OffsetDateTime::now_utc(),
                            ) {
                                Ok(()) => texte.push_str(" Le plan validé est dans plan.md."),
                                Err(e) => texte.push_str(&format!(
                                    " Le plan validé n'a pas pu être écrit dans plan.md : {e}"
                                )),
                            }
                        }
                        Ok(texte)
                    }
                    _ => Err(ANNULE.to_string()),
                }
            }
            AppelOutil::ProposerCampagne(_) if self.session_de_marque => {
                Err(PAS_DE_PROJET.to_string())
            }
            AppelOutil::ProposerCampagne(campagne) => self.proposer_campagne(campagne).await,
            AppelOutil::DemanderChoix(demande) => {
                match self.demander(ContenuCarte::Choix(demande.clone())).await {
                    Some(ReponseCarte::Choix(r)) => Ok(r.texte_pour(&demande)),
                    _ => Err(ANNULE.to_string()),
                }
            }
            AppelOutil::TemplateLire(_) | AppelOutil::TemplateProposer(_)
                if self.session_de_marque =>
            {
                Err(PAS_DE_PROJET.to_string())
            }
            AppelOutil::TemplateLire(d) => self.template_lire(d.template.as_deref()),
            AppelOutil::TemplateProposer(p) => self.template_proposer(p).await,
            AppelOutil::ApercuAfficher(_)
            | AppelOutil::Rendre(_)
            | AppelOutil::Transcrire(_)
            | AppelOutil::TranscriptionLire(_)
            | AppelOutil::Generer(_)
            | AppelOutil::GenererLot(_)
                if self.session_de_marque =>
            {
                Err(PAS_DE_PROJET.to_string())
            }
            AppelOutil::ApercuAfficher(demande) => self.apercu_afficher(&demande),
            AppelOutil::Rendre(demande) => self.rendre(demande).await,
            AppelOutil::Transcrire(d) => self.transcrire(&d.source).await,
            AppelOutil::FournisseursLire(usage) => self.fournisseurs_lire(usage),
            AppelOutil::Generer(d) => self.generer(d).await,
            AppelOutil::GenererLot(d) => self.generer_lot(d).await,
            AppelOutil::VoixProposer(p) => self.voix_proposer(p).await,
            AppelOutil::MarqueLire => self.marque_lire(),
            AppelOutil::MarqueProposer(p) => self.marque_proposer(p).await,
            AppelOutil::RegleProposer(d) => self.regle_proposer(d).await,
            AppelOutil::TranscriptionLire(d) => {
                match lire_transcription(&self.dossier, &d.source) {
                    Ok(t) => Ok(champ_mcp::formater_lecture(&d.source, &t, &d)),
                    Err(e) => Err(self.pas_prete(&d.source, e)),
                }
            }
        }
    }

    // ------------------------------------------------------------------------------ Fournisseurs

    fn etat_fournisseurs(&self) -> Result<EtatFournisseurs, String> {
        verrou(&self.commun.fournisseurs)
            .clone()
            .ok_or_else(|| "Les fournisseurs ne sont pas disponibles pour le moment.".to_string())
    }

    /// La voix de la marque du projet (ou de la marque d'une session de marque), s'il y en a une.
    fn voix_de_la_marque(&self) -> Option<champ_core::marques::Voix> {
        let dossier = if self.session_de_marque {
            Some(self.dossier.clone())
        } else {
            let nom = projet::lire(&self.dossier).ok()?.marque?;
            dossier_marque_du_projet(&self.dossier, &nom)
        };
        marques::lire(dossier?).ok()?.voix
    }

    /// `fournisseurs_lire` : la voie gratuite, les modèles avec leur prix, la présence d'une clé (jamais la
    /// clé) et le budget.
    fn fournisseurs_lire(&self, usage: Option<UsageGeneration>) -> Result<String, String> {
        let etat = self.etat_fournisseurs()?;
        let catalogue = etat.catalogue();
        let presentes = generation::cles_presentes(&catalogue)?;
        let (preferences, avec_projet) = if self.session_de_marque {
            (Default::default(), false)
        } else {
            let p = projet::lire(&self.dossier).map_err(|e| e.to_string())?;
            (p.fournisseurs_preferes, true)
        };
        let budget = etat.budget(avec_projet.then_some(self.dossier.as_path()));
        Ok(generation::texte_lire(
            &catalogue,
            &presentes,
            usage,
            &preferences,
            self.voix_de_la_marque().as_ref(),
            &budget,
            avec_projet,
        ))
    }

    /// `generer` : choisit le modèle, montre le prix (toujours pour du payant), attend la fin de la
    /// génération et range le fichier dans `sources/genere/`.
    async fn generer(self: &Arc<Self>, demande: DemandeGenerer) -> Result<String, String> {
        let fournisseurs = self.etat_fournisseurs()?;
        let catalogue = fournisseurs.catalogue();
        let mut presentes = generation::cles_presentes(&catalogue)?;
        let projet = projet::lire(&self.dossier).map_err(|e| e.to_string())?;
        let voix_marque = self.voix_de_la_marque();
        let ctx = Contexte {
            dossier: &self.dossier,
            voix_marque: voix_marque.as_ref(),
        };
        let usage = demande.usage;
        let preference = projet
            .fournisseurs_preferes
            .get(generation::usage_de(usage).nom())
            .cloned();
        let mut d = demande;
        // Dit à l'agent qu'une clé vient d'être ajoutée (sans jamais la lui montrer).
        let mut prefixe = String::new();

        // 1. Le modèle, ou la clé qui manque.
        let retenu = match self
            .retenir_modele(
                &catalogue,
                &mut d,
                preference.as_deref(),
                &mut presentes,
                &ctx,
                None,
                &mut prefixe,
            )
            .await?
        {
            Ok(r) => r,
            Err(texte) => return Ok(texte),
        };
        let mut retenu = retenu;

        // 2. Le budget : les plafonds sont relus à chaque tour (la personne peut les relever dans la carte).
        let (apres, budget) = match self
            .controler_budget(&fournisseurs, &retenu, &d, &prefixe)
            .await?
        {
            Ok(r) => r,
            Err(texte) => return Ok(texte),
        };

        // 3. Le prix avant le clic : toujours pour du payant ; pour du gratuit, selon l'autonomie.
        let autonomie = projet::lire(&self.dossier)
            .map(|p| p.autonomie)
            .unwrap_or(Autonomie::DemandeTout);
        if retenu.devis.montant > Montant::ZERO || autonomie == Autonomie::DemandeTout {
            let carte = CarteCout {
                usage,
                texte: d.texte.clone(),
                raison: d.raison.clone(),
                fournisseur: retenu.fournisseur.id.clone(),
                nom_fournisseur: retenu.fournisseur.nom.clone(),
                modele: retenu.modele.id.clone(),
                nom_modele: retenu.modele.nom.clone(),
                devis: retenu.devis.montant,
                detail: retenu.devis.detail.clone(),
                apres,
                plafond_mensuel: budget.plafond_mensuel,
                plafond_projet: budget.plafond_projet,
                duree_s: retenu.duree_s,
                voix: retenu.voix.clone(),
                note: retenu.note.clone(),
                son: retenu.son,
                devis_autre: retenu.devis_autre.as_ref().map(|x| x.montant),
                detail_autre: retenu.devis_autre.as_ref().map(|x| x.detail.clone()),
            };
            match self.demander(ContenuCarte::Cout(carte)).await {
                Some(ReponseCarte::Cout(r)) if r.generer => {
                    // La personne a basculé avec / sans son : nouveau devis, et le budget est recontrôlé.
                    if let Some(son) = r.son.filter(|s| *s != retenu.son) {
                        retenu = generation::avec_son(&retenu, &d, son)?;
                        if let Err(texte) = self
                            .controler_budget(&fournisseurs, &retenu, &d, &prefixe)
                            .await?
                        {
                            return Ok(texte);
                        }
                    }
                }
                Some(ReponseCarte::Cout(r)) => {
                    // Refus : le prix refusé est celui que la personne avait sous les yeux.
                    let (devis, detail) = match (r.son, &retenu.devis_autre) {
                        (Some(son), Some(autre)) if son != retenu.son => {
                            (autre.montant, autre.detail.clone())
                        }
                        _ => (retenu.devis.montant, retenu.devis.detail.clone()),
                    };
                    return Ok(format!("{prefixe}{}", texte_refus(devis, &detail)));
                }
                _ => return Err(ANNULE.to_string()),
            }
        }

        // 4. La génération, dans un fil à part : elle écrit le fichier, la fiche et les journaux même si
        // l'attente est abandonnée. L'arrêt du tour (ou la fermeture) l'arrête.
        let destination = generation::destination(&self.dossier, &d, OffsetDateTime::now_utc());
        let annulation = Annulation::new();
        let _arret = ArretDeLaGeneration(annulation.clone());
        let commun = self.commun.clone();
        let cle = self.cle.clone();
        let dossier = self.dossier.clone();
        let journal = fournisseurs.journal().clone();
        let sources = verrou(&self.commun.sources).clone();
        let outils = verrou(&self.commun.outils_generation).clone();
        let travail = retenu.clone();
        let brute = d.clone();
        let annulation_fil = annulation.clone();
        let mut tache = tauri::async_runtime::spawn_blocking(move || {
            let emettre = |s: Sortie| (commun.emettre)(s);
            let r = &travail;
            let (fournisseur, nom_fournisseur) =
                (r.fournisseur.id.clone(), r.fournisseur.nom.clone());
            let (modele, nom_modele) = (r.modele.id.clone(), r.modele.nom.clone());
            let avancement = |etape: EtapeGeneration, message: Option<String>| {
                Sortie::Generation(PayloadGeneration {
                    projet: cle.clone(),
                    usage,
                    etape,
                    message,
                    fournisseur: fournisseur.clone(),
                    nom_fournisseur: nom_fournisseur.clone(),
                    modele: modele.clone(),
                    nom_modele: nom_modele.clone(),
                    lot: None,
                })
            };
            emettre(avancement(EtapeGeneration::Depart, None));
            let mut suivi = |a: Avancement| {
                let etape = match a.etape {
                    EtapeFournisseur::EnFile { position } => EtapeGeneration::EnFile { position },
                    EtapeFournisseur::EnCours { pourcent } => EtapeGeneration::EnCours { pourcent },
                    EtapeFournisseur::Telechargement => EtapeGeneration::Telechargement,
                };
                emettre(avancement(etape, a.message));
            };
            let preparer = || {
                let Some(o) = &outils else {
                    return Err("la préparation des outils n'est pas branchée".to_string());
                };
                emettre(avancement(
                    EtapeGeneration::Depart,
                    Some("Préparation des outils de génération (une seule fois)…".into()),
                ));
                o.assurer_bloquant()
            };
            let issue = generation::executer(
                &Execution {
                    dossier: &dossier,
                    cle_projet: &cle,
                    usage,
                    brute: &brute,
                    retenu: r,
                    destination: &destination,
                    journal: &journal,
                    annulation: &annulation_fil,
                },
                &mut suivi,
                Some(&preparer),
            );
            let (issue_payload, fichier, message) = match &issue {
                Issue::Reussie { rel, montant } => (
                    IssueGeneration::Reussie,
                    Some(rel.clone()),
                    Some(montant.texte()),
                ),
                Issue::Annulee => (IssueGeneration::Annulee, None, None),
                Issue::Echouee(m) => (IssueGeneration::Echouee, None, Some(m.clone())),
            };
            emettre(Sortie::GenerationFin(PayloadGenerationFin {
                projet: cle.clone(),
                usage,
                issue: issue_payload,
                fichier,
                message,
                fournisseur: fournisseur.clone(),
                nom_fournisseur: nom_fournisseur.clone(),
                modele: modele.clone(),
                nom_modele: nom_modele.clone(),
                lot: None,
            }));
            // Le fichier est une source comme une autre : proxy, sonde, transcription.
            if matches!(issue, Issue::Reussie { .. }) {
                if let Some(m) = &sources {
                    m.reprendre(&cle, &dossier);
                }
            }
            issue
        });
        let issue = loop {
            tokio::select! {
                fini = &mut tache => break fini.map_err(|e| format!("La génération s'est arrêtée sans résultat : {e}"))?,
                () = tokio::time::sleep(Duration::from_millis(150)) => {
                    // L'arrêt du tour arrête la génération ; l'attente continue jusqu'à son retour.
                    if self.annulation.load(Ordering::SeqCst) || self.ferme.load(Ordering::SeqCst) {
                        annulation.annuler();
                    }
                }
            }
        };
        match issue {
            Issue::Reussie { rel, montant } => Ok(format!(
                "{prefixe}{}",
                texte_reussite(
                    &rel,
                    montant,
                    &format!("{} ({})", retenu.modele.nom, retenu.fournisseur.nom),
                    (retenu.modele.usage == champ_providers::Usage::Video).then_some(retenu.son),
                )
            )),
            Issue::Annulee => Ok(format!("{prefixe}{}", texte_annulee())),
            Issue::Echouee(message) => Err(texte_echec(&message)),
        }
    }

    /// Choisit le modèle d'une génération ; si aucune clé n'est enregistrée, la carte `CleManquante` laisse la
    /// personne en ajouter une ou « faire sans ». `Ok(Err(texte))` : la réponse à rendre à l'agent (« faire
    /// sans ») ; `Err` : tour annulé ou demande impossible. `lot` : nombre d'images d'un lot, dont les devis de
    /// la carte tiennent compte. Une clé ajoutée met `fournisseur` et `modele` de `d` et complète `prefixe`.
    #[allow(clippy::too_many_arguments)]
    async fn retenir_modele(
        self: &Arc<Self>,
        catalogue: &champ_providers::Catalogue,
        d: &mut DemandeGenerer,
        preference: Option<&str>,
        presentes: &mut std::collections::HashSet<String>,
        ctx: &Contexte<'_>,
        lot: Option<usize>,
        prefixe: &mut String,
    ) -> Result<Result<generation::Retenu, String>, String> {
        match generation::choisir(catalogue, d, preference, presentes, ctx)? {
            Choix::Retenu(r) => Ok(Ok(*r)),
            Choix::CleManquante(mut options) => {
                let texte = match lot {
                    Some(n) => format!("Storyboard de {n} images"),
                    None => d.texte.clone(),
                };
                if let Some(n) = lot {
                    for o in &mut options {
                        let unitaire = o.detail.clone();
                        o.devis = Montant(o.devis.0.saturating_mul(n as u64));
                        o.detail = format!("{n} images × ({unitaire}) = {}", o.devis.texte());
                    }
                }
                let carte = CarteCleManquante {
                    usage: d.usage,
                    texte,
                    options: options.clone(),
                };
                let id = match self.demander(ContenuCarte::CleManquante(carte)).await {
                    Some(ReponseCarte::CleManquante(r)) => match r.fournisseur {
                        None => return Ok(Err(texte_faire_sans())),
                        Some(id) => id,
                    },
                    _ => return Err(ANNULE.to_string()),
                };
                let Some(option) = options.iter().find(|o| o.fournisseur == id) else {
                    return Err(format!(
                        "« {id} » ne fait pas partie des fournisseurs proposés à la personne."
                    ));
                };
                // La clé vient de l'interface : on vérifie qu'elle est bien dans le coffre.
                if !champ_secrets::presente(&id).map_err(|e| e.to_string())? {
                    return Err(format!(
                        "La clé de {} n'est pas dans le coffre : la personne ne l'a pas enregistrée. \
                         Ne redemande pas, propose la voie gratuite.",
                        option.nom
                    ));
                }
                *prefixe = format!("Clé ajoutée pour {}. ", option.nom);
                presentes.insert(id.clone());
                d.fournisseur = Some(id);
                d.modele = Some(option.modele.clone());
                match generation::choisir(catalogue, d, preference, presentes, ctx)? {
                    Choix::Retenu(r) => Ok(Ok(*r)),
                    Choix::CleManquante(_) => {
                        Err("La clé ajoutée ne correspond à aucun modèle utilisable.".into())
                    }
                }
            }
        }
    }

    /// `generer_lot` : plusieurs images d'un coup (le storyboard d'un script). Un seul modèle pour tout le
    /// lot, une seule carte de coût (la personne décoche ce qu'elle ne veut pas), le plafond contrôlé sur le
    /// total des images gardées, puis les images une à une, avec la possibilité d'arrêter.
    async fn generer_lot(self: &Arc<Self>, lot: DemandeLot) -> Result<String, String> {
        let fournisseurs = self.etat_fournisseurs()?;
        let catalogue = fournisseurs.catalogue();
        let mut presentes = generation::cles_presentes(&catalogue)?;
        let projet = projet::lire(&self.dossier).map_err(|e| e.to_string())?;
        let ctx = Contexte {
            dossier: &self.dossier,
            voix_marque: None,
        };
        let n = lot.images.len();
        let preference = projet
            .fournisseurs_preferes
            .get(generation::usage_de(UsageGeneration::Image).nom())
            .cloned();
        let mut prefixe = String::new();

        // 1. Un modèle pour tout le lot : celui de la première image, ou la clé qui manque.
        let mut premiere = lot.demande(0);
        let modele = match self
            .retenir_modele(
                &catalogue,
                &mut premiere,
                preference.as_deref(),
                &mut presentes,
                &ctx,
                Some(n),
                &mut prefixe,
            )
            .await?
        {
            Ok(r) => r,
            Err(texte) => return Ok(texte),
        };
        let mut lot = lot;
        lot.fournisseur = Some(modele.fournisseur.id.clone());
        lot.modele = Some(modele.modele.id.clone());
        let mut demandes = Vec::with_capacity(n);
        let mut retenus = Vec::with_capacity(n);
        for i in 0..n {
            let d = lot.demande(i);
            match generation::choisir(&catalogue, &d, preference.as_deref(), &presentes, &ctx)
                .map_err(|e| format!("Image {} : {e}", i + 1))?
            {
                Choix::Retenu(r) => retenus.push(*r),
                Choix::CleManquante(_) => {
                    return Err("La clé ne correspond à aucun modèle utilisable.".into())
                }
            }
            demandes.push(d);
        }
        let (dossier_lot, destinations) = generation::destinations_lot(&self.dossier, &lot);
        let relatif = |p: &std::path::Path| {
            p.strip_prefix(&self.dossier)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/")
        };
        let nom_modele = format!("{} ({})", modele.modele.nom, modele.fournisseur.nom);
        let somme = |rangs: &[usize]| {
            rangs.iter().fold(Montant::ZERO, |t, i| {
                t.saturating_add(retenus[*i].devis.montant)
            })
        };
        let tous: Vec<usize> = (0..n).collect();
        let total = somme(&tous);

        // 2. Le prix avant le clic : toujours pour du payant ; pour du gratuit, selon l'autonomie.
        let autonomie = projet.autonomie;
        let mut gardees = tous.clone();
        if total > Montant::ZERO || autonomie == Autonomie::DemandeTout {
            let b = fournisseurs.budget(Some(&self.dossier));
            let carte = CarteCoutLot {
                raison: lot.raison.clone(),
                fournisseur: modele.fournisseur.id.clone(),
                nom_fournisseur: modele.fournisseur.nom.clone(),
                modele: modele.modele.id.clone(),
                nom_modele: modele.modele.nom.clone(),
                images: (0..n)
                    .map(|i| ImageCoutLot {
                        texte: lot.images[i].texte.clone(),
                        fichier: destinations[i]
                            .file_name()
                            .map(|f| f.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        references: lot.images[i].images.len(),
                        devis: retenus[i].devis.montant,
                        detail: retenus[i].devis.detail.clone(),
                    })
                    .collect(),
                total,
                depense_projet: b.depense_projet,
                depense_mois: b.depense_mois,
                plafond_projet: b.plafond_projet,
                plafond_mensuel: b.plafond_mensuel,
                dossier: relatif(&dossier_lot),
            };
            match self.demander(ContenuCarte::CoutLot(carte)).await {
                Some(ReponseCarte::CoutLot(r)) if r.generer => {
                    gardees = r.gardees.iter().copied().filter(|i| *i < n).collect();
                    gardees.sort_unstable();
                    gardees.dedup();
                    if gardees.is_empty() {
                        return Ok(format!("{prefixe}{}", texte_lot_vide()));
                    }
                }
                Some(ReponseCarte::CoutLot(_)) => {
                    return Ok(format!(
                        "{prefixe}{}",
                        texte_refus(total, &format!("{n} images, {}", nom_modele))
                    ))
                }
                _ => return Err(ANNULE.to_string()),
            }
        }
        let decochees: Vec<usize> = tous
            .iter()
            .copied()
            .filter(|i| !gardees.contains(i))
            .collect();

        // 3. Le budget, sur le total des images gardées.
        let mut pour_budget = retenus[gardees[0]].clone();
        pour_budget.devis.montant = somme(&gardees);
        pour_budget.devis.detail = format!("{} images", gardees.len());
        let mut d_budget = demandes[gardees[0]].clone();
        d_budget.texte = format!("Storyboard : {} images", gardees.len());
        if let Err(texte) = self
            .controler_budget(&fournisseurs, &pour_budget, &d_budget, &prefixe)
            .await?
        {
            return Ok(texte);
        }

        // 4. Les images, une à une, dans un fil à part (il écrit fichiers, fiches et journaux même si l'attente
        // est abandonnée). L'arrêt du tour (ou la fermeture) arrête l'image en cours ; le reste n'est pas lancé.
        let annulation = Annulation::new();
        let _arret = ArretDeLaGeneration(annulation.clone());
        let commun = self.commun.clone();
        let cle = self.cle.clone();
        let dossier = self.dossier.clone();
        let journal = fournisseurs.journal().clone();
        let sources = verrou(&self.commun.sources).clone();
        let outils = verrou(&self.commun.outils_generation).clone();
        let annulation_fil = annulation.clone();
        let a_faire = gardees.clone();
        let (retenus_fil, demandes_fil, destinations_fil) =
            (retenus.clone(), demandes.clone(), destinations.clone());
        let mut tache = tauri::async_runtime::spawn_blocking(move || {
            let emettre = |s: Sortie| (commun.emettre)(s);
            let mut faites: Vec<(usize, Issue)> = Vec::new();
            for (k, &i) in a_faire.iter().enumerate() {
                if annulation_fil.est_annulee() {
                    break;
                }
                let r = &retenus_fil[i];
                let indice = Some(IndiceLot {
                    rang: k + 1,
                    total: a_faire.len(),
                });
                let (fournisseur, nom_fournisseur) =
                    (r.fournisseur.id.clone(), r.fournisseur.nom.clone());
                let (modele, nom_modele) = (r.modele.id.clone(), r.modele.nom.clone());
                let avancement = |etape: EtapeGeneration, message: Option<String>| {
                    Sortie::Generation(PayloadGeneration {
                        projet: cle.clone(),
                        usage: UsageGeneration::Image,
                        etape,
                        message,
                        fournisseur: fournisseur.clone(),
                        nom_fournisseur: nom_fournisseur.clone(),
                        modele: modele.clone(),
                        nom_modele: nom_modele.clone(),
                        lot: indice,
                    })
                };
                emettre(avancement(EtapeGeneration::Depart, None));
                let mut suivi = |a: Avancement| {
                    let etape = match a.etape {
                        EtapeFournisseur::EnFile { position } => {
                            EtapeGeneration::EnFile { position }
                        }
                        EtapeFournisseur::EnCours { pourcent } => {
                            EtapeGeneration::EnCours { pourcent }
                        }
                        EtapeFournisseur::Telechargement => EtapeGeneration::Telechargement,
                    };
                    emettre(avancement(etape, a.message));
                };
                let preparer = || {
                    let Some(o) = &outils else {
                        return Err("la préparation des outils n'est pas branchée".to_string());
                    };
                    emettre(avancement(
                        EtapeGeneration::Depart,
                        Some("Préparation des outils de génération (une seule fois)…".into()),
                    ));
                    o.assurer_bloquant()
                };
                let issue = generation::executer(
                    &Execution {
                        dossier: &dossier,
                        cle_projet: &cle,
                        usage: UsageGeneration::Image,
                        brute: &demandes_fil[i],
                        retenu: r,
                        destination: &destinations_fil[i],
                        journal: &journal,
                        annulation: &annulation_fil,
                    },
                    &mut suivi,
                    Some(&preparer),
                );
                let (issue_payload, fichier, message) = match &issue {
                    Issue::Reussie { rel, montant } => (
                        IssueGeneration::Reussie,
                        Some(rel.clone()),
                        Some(montant.texte()),
                    ),
                    Issue::Annulee => (IssueGeneration::Annulee, None, None),
                    Issue::Echouee(m) => (IssueGeneration::Echouee, None, Some(m.clone())),
                };
                emettre(Sortie::GenerationFin(PayloadGenerationFin {
                    projet: cle.clone(),
                    usage: UsageGeneration::Image,
                    issue: issue_payload,
                    fichier,
                    message,
                    fournisseur: fournisseur.clone(),
                    nom_fournisseur: nom_fournisseur.clone(),
                    modele: modele.clone(),
                    nom_modele: nom_modele.clone(),
                    lot: indice,
                }));
                // Le fichier est une source comme une autre : proxy, sonde, transcription.
                if matches!(issue, Issue::Reussie { .. }) {
                    if let Some(m) = &sources {
                        m.reprendre(&cle, &dossier);
                    }
                }
                let arret = matches!(issue, Issue::Annulee);
                faites.push((i, issue));
                if arret {
                    break;
                }
            }
            faites
        });
        let faites = loop {
            tokio::select! {
                fini = &mut tache => break fini.map_err(|e| format!("Le storyboard s'est arrêté sans résultat : {e}"))?,
                () = tokio::time::sleep(Duration::from_millis(150)) => {
                    if self.annulation.load(Ordering::SeqCst) || self.ferme.load(Ordering::SeqCst) {
                        annulation.annuler();
                    }
                }
            }
        };

        // 5. Le bilan pour l'agent.
        let mut bilan = BilanLot {
            decochees: decochees.iter().map(|i| i + 1).collect(),
            total: n,
            modele: nom_modele,
            ..BilanLot::default()
        };
        for (i, issue) in &faites {
            match issue {
                Issue::Reussie { rel, montant } => {
                    bilan.obtenues.push((i + 1, rel.clone()));
                    bilan.depense = bilan.depense.saturating_add(*montant);
                }
                Issue::Echouee(m) => bilan.echouees.push((i + 1, m.clone())),
                Issue::Annulee => bilan.arrete = true,
            }
        }
        bilan.non_lancees = gardees
            .iter()
            .filter(|i| !faites.iter().any(|(f, _)| f == *i))
            .map(|i| i + 1)
            .collect();
        bilan.arrete = bilan.arrete || !bilan.non_lancees.is_empty();
        let texte = format!("{prefixe}{}", texte_lot(&bilan));
        if bilan.obtenues.is_empty() && !bilan.echouees.is_empty() && !bilan.arrete {
            return Err(texte);
        }
        Ok(texte)
    }

    /// `voix_proposer` : la carte « Choisis une voix ». Rien n'est généré ici : l'interface écoute chaque voix
    /// avec `voix_ecouter` (prix montré et accord demandé si c'est payant).
    async fn voix_proposer(
        self: &Arc<Self>,
        proposition: PropositionVoix,
    ) -> Result<String, String> {
        let catalogue = self.etat_fournisseurs()?.catalogue();
        let voix_marque = self.voix_de_la_marque();
        let carte = generation::carte_choix_voix(&catalogue, &proposition, voix_marque.as_ref());
        let liste = carte.voix.clone();
        match self.demander(ContenuCarte::ChoixVoix(carte)).await {
            Some(ReponseCarte::ChoixVoix(r)) => match r.choix.filter(|_| !r.autres) {
                Some(i) => {
                    let v = liste.get(i).ok_or_else(|| {
                        format!("La voix n° {} n'est pas dans la liste proposée.", i + 1)
                    })?;
                    Ok(texte_voix_choisie(
                        &v.nom_fournisseur,
                        &v.fournisseur,
                        &v.voix,
                        v.modele.as_deref(),
                    ))
                }
                None => Ok(texte_autres_voix()),
            },
            _ => Err(ANNULE.to_string()),
        }
    }

    /// Contrôle le budget pour ce modèle. `Ok(Ok(..))` : c'est permis ; `Ok(Err(texte))` : bloqué, `texte` est la
    /// réponse à rendre à l'agent ; `Err` : tour annulé. Si un plafond serait dépassé, la carte `Plafond` laisse
    /// la personne le relever (les plafonds sont relus à chaque tour).
    async fn controler_budget(
        self: &Arc<Self>,
        fournisseurs: &EtatFournisseurs,
        retenu: &generation::Retenu,
        d: &DemandeGenerer,
        prefixe: &str,
    ) -> Result<Result<(champ_core::budget::Apres, generation::Budget), String>, String> {
        let devis = retenu.devis.montant;
        let mut relevages = 0;
        loop {
            let b = fournisseurs.budget(Some(&self.dossier));
            match controler(
                devis,
                b.depense_projet,
                b.plafond_projet,
                b.depense_mois,
                b.plafond_mensuel,
            ) {
                Ok(apres) => return Ok(Ok((apres, b))),
                Err(blocage) => {
                    relevages += 1;
                    if relevages > 5 {
                        return Ok(Err(format!("{prefixe}{}", texte_bloque(&blocage.texte()))));
                    }
                    let carte = CartePlafond {
                        blocage,
                        message: blocage.texte(),
                        usage: d.usage,
                        texte: d.texte.clone(),
                        raison: d.raison.clone(),
                        fournisseur: retenu.fournisseur.id.clone(),
                        nom_fournisseur: retenu.fournisseur.nom.clone(),
                        modele: retenu.modele.id.clone(),
                        nom_modele: retenu.modele.nom.clone(),
                        devis,
                        detail: retenu.devis.detail.clone(),
                        depense_projet: b.depense_projet,
                        depense_mois: b.depense_mois,
                        plafond_projet: b.plafond_projet,
                        plafond_mensuel: b.plafond_mensuel,
                    };
                    match self.demander(ContenuCarte::Plafond(carte)).await {
                        Some(ReponseCarte::Plafond(r)) if r.releve => {}
                        Some(ReponseCarte::Plafond(_)) => {
                            return Ok(Err(format!("{prefixe}{}", texte_bloque(&blocage.texte()))))
                        }
                        _ => return Err(ANNULE.to_string()),
                    }
                }
            }
        }
    }

    /// La marque que concerne la session : celle du projet, ou celle du dossier d'une session de marque.
    /// `Ok(None)` : le projet n'a pas de marque.
    fn cible_marque(&self) -> Result<Option<CibleMarque>, String> {
        if self.session_de_marque {
            return Ok(Some(CibleMarque {
                dossier_marque: self.dossier.clone(),
                projet: None,
            }));
        }
        let p = projet::lire(&self.dossier).map_err(|e| e.to_string())?;
        let Some(nom) = p.marque.clone() else {
            return Ok(None);
        };
        match dossier_marque_du_projet(&self.dossier, &nom) {
            Some(d) => Ok(Some(CibleMarque {
                dossier_marque: d,
                projet: Some(p.nom),
            })),
            None => Err(format!(
                "La marque « {nom} » du projet est introuvable dans le dossier de travail \
                 (marques/{nom}). Dis-le à la personne."
            )),
        }
    }

    /// `marque_lire` : la fiche, et où trouver logo et polices dans les compositions.
    fn marque_lire(&self) -> Result<String, String> {
        let Some(cible) = self.cible_marque()? else {
            return Ok("Le projet n'a pas de marque.".to_string());
        };
        let marque = marques::lire(&cible.dossier_marque).map_err(|e| e.to_string())?;
        let mut texte = marque.texte_pour_agent();
        if cible.projet.is_some() {
            texte.push_str(&rappel_chemins(&marque));
        }
        Ok(texte)
    }

    /// `marque_proposer` : carte ; si la personne valide, la fiche retenue est fusionnée dans `marque.json`.
    async fn marque_proposer(
        self: &Arc<Self>,
        proposition: PropositionMarque,
    ) -> Result<String, String> {
        let Some(cible) = self.cible_marque()? else {
            return Err(
                "Le projet n'a pas de marque : la fiche d'une marque se propose depuis \
                        l'import d'une charte, pas depuis un projet. Dis-le à la personne."
                    .to_string(),
            );
        };
        let reponse = match self
            .demander(ContenuCarte::Marque(proposition.clone()))
            .await
        {
            Some(ReponseCarte::Marque(r)) => r,
            _ => return Err(ANNULE.to_string()),
        };
        let mut texte = reponse.texte();
        if reponse.validee {
            let retenue = reponse.fiche.clone().unwrap_or(proposition);
            let ecriture = marques::lire(&cible.dossier_marque).and_then(|mut m| {
                fusionner_fiche(&mut m, &retenue);
                marques::ecrire(&cible.dossier_marque, &m)
            });
            match ecriture {
                Ok(()) => texte.push_str(&self.rafraichir_copie(&cible)),
                Err(e) => texte.push_str(&format!(
                    " Mais Champ n'a pas pu enregistrer la fiche : {e}"
                )),
            }
        }
        Ok(texte)
    }

    /// `regle_proposer` : toujours une carte, quel que soit le niveau d'autonomie.
    async fn regle_proposer(self: &Arc<Self>, demande: DemandeRegle) -> Result<String, String> {
        let Some(cible) = self.cible_marque()? else {
            return Err(
                "Le projet n'a pas de marque : ne propose pas de règle de marque, et \
                        n'insiste pas."
                    .to_string(),
            );
        };
        let Some(nom_projet) = cible.projet.clone() else {
            return Err(
                "Dans une session de marque, les règles se lisent dans la charte : \
                        mets-les dans la fiche avec marque_proposer."
                    .to_string(),
            );
        };
        let reponse = match self.demander(ContenuCarte::Regle(demande.clone())).await {
            Some(ReponseCarte::Regle(r)) => r,
            _ => return Err(ANNULE.to_string()),
        };
        let mut texte = reponse.texte();
        if reponse.retenue {
            let retenue = reponse
                .texte
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .unwrap_or(demande.texte.trim())
                .to_string();
            let ecriture = marques::lire(&cible.dossier_marque).and_then(|mut m| {
                if !m.regles.iter().any(|r| r.texte.trim() == retenue) {
                    m.ajouter_regle(retenue, OrigineRegle::Appris { projet: nom_projet });
                }
                marques::ecrire(&cible.dossier_marque, &m)
            });
            match ecriture {
                Ok(()) => texte.push_str(&self.rafraichir_copie(&cible)),
                Err(e) => texte.push_str(&format!(
                    " Mais Champ n'a pas pu enregistrer la règle : {e}"
                )),
            }
        }
        Ok(texte)
    }

    /// Le dossier de travail du projet de la session.
    fn travail_du_projet(&self) -> Result<PathBuf, String> {
        dossier_travail_de(&self.dossier).ok_or_else(|| {
            "Le dossier de travail du projet est introuvable : dis-le à la personne.".to_string()
        })
    }

    /// `template_lire` : la structure du template du projet (ou du template demandé).
    fn template_lire(&self, demande: Option<&str>) -> Result<String, String> {
        crate::templates::lire_pour_agent(&self.travail_du_projet()?, &self.dossier, demande)
    }

    /// `template_proposer` : toujours une carte, quel que soit le niveau d'autonomie. Si la personne
    /// accepte, Champ enregistre le projet avec ses corrections ; l'agent ne touche à aucun fichier.
    /// `proposer_campagne` : la carte est toujours montrée (c'est un plan). Une campagne validée ajoute les
    /// formats des pièces gardées à `projet.json` et s'écrit dans `plan.md`.
    async fn proposer_campagne(
        self: &Arc<Self>,
        campagne: PropositionCampagne,
    ) -> Result<String, String> {
        let reponse = match self
            .demander(ContenuCarte::Campagne(campagne.clone()))
            .await
        {
            Some(ReponseCarte::Campagne(r)) => r,
            _ => return Err(ANNULE.to_string()),
        };
        let mut texte = reponse.texte_pour(&campagne);
        if !reponse.validee {
            return Ok(texte);
        }
        let gardees = campagne.gardees_valides(&reponse);
        match ajouter_formats_de_campagne(&self.dossier, &campagne, &gardees) {
            Ok(ajoutes) if ajoutes.is_empty() => {}
            Ok(ajoutes) => texte.push_str(&format!(
                " Formats ajoutés à projet.json : {}.",
                libelles_formats(&ajoutes)
            )),
            Err(e) => texte.push_str(&format!(
                " Les formats n'ont pas pu être ajoutés à projet.json : {e}"
            )),
        }
        match ecrire_campagne_md(
            &self.dossier,
            &campagne,
            &reponse,
            OffsetDateTime::now_utc(),
        ) {
            Ok(()) => texte.push_str(" La campagne est notée dans plan.md."),
            Err(e) => texte.push_str(&format!(
                " La campagne n'a pas pu être écrite dans plan.md : {e}"
            )),
        }
        Ok(texte)
    }

    async fn template_proposer(
        self: &Arc<Self>,
        demande: champ_mcp::PropositionTemplate,
    ) -> Result<String, String> {
        let travail = self.travail_du_projet()?;
        crate::templates::verifier_projet_enregistrable(&self.dossier)?;
        let mut reponse = match self.demander(ContenuCarte::Template(demande.clone())).await {
            Some(ReponseCarte::Template(r)) => r,
            _ => return Err(ANNULE.to_string()),
        };
        if !reponse.enregistre {
            return Ok(reponse.texte());
        }
        let retenu = reponse.template.clone().unwrap_or(demande);
        let (dossier, remarque) =
            crate::templates::enregistrer_proposition(&travail, &self.dossier, &retenu)?;
        reponse.template = Some(retenu);
        reponse.dossier = Some(dossier);
        if let Some(r) = remarque {
            reponse.remarque = Some(match reponse.remarque.take() {
                Some(avant) if !avant.trim().is_empty() => format!("{avant} {r}"),
                _ => r,
            });
        }
        Ok(reponse.texte())
    }

    /// Rafraîchit `<projet>/marque/` après une écriture de la fiche ou des règles : le projet de la session
    /// (s'il y en a un) et tous les autres projets rattachés à la même marque. Rend la phrase à ajouter
    /// au résultat (vide si tout va bien).
    fn rafraichir_copie(&self, cible: &CibleMarque) -> String {
        let mut texte = String::new();
        if cible.projet.is_some() {
            texte = match marque_fichiers::copier_dans_projet(&cible.dossier_marque, &self.dossier)
            {
                Ok(b) if b.manquants.is_empty() => String::new(),
                Ok(b) => format!(
                    " Fichiers cités par la fiche mais introuvables : {}.",
                    b.manquants.join(", ")
                ),
                Err(e) => format!(" Mais la copie dans le projet (marque/) a échoué : {e}"),
            };
        }
        for autre in projets_rattaches(&cible.dossier_marque) {
            if autre == self.dossier {
                continue;
            }
            if let Err(e) = marque_fichiers::copier_dans_projet(&cible.dossier_marque, &autre) {
                eprintln!("Marques : copie dans {} impossible : {e}", autre.display());
            }
        }
        texte
    }

    /// Les écarts à la charte des compositions rendues (formats, clips, image et carrousel), s'il y a une marque lisible.
    fn controle_charte(
        &self,
        formats: &[Format],
        clips: &[String],
        image: bool,
        carrousel: bool,
    ) -> Option<RapportControle> {
        let cible = self.cible_marque().ok().flatten()?;
        cible.projet.as_ref()?;
        let marque = marques::lire(&cible.dossier_marque).ok()?;
        let principal = projet::lire(&self.dossier)
            .ok()
            .and_then(|p| p.formats.first().copied());
        let mut rapport = RapportControle::default();
        let mut ajouter = |r: Result<RapportControle, controle::ErreurControle>| match r {
            Ok(r) => {
                rapport.ecarts.extend(r.ecarts);
                for f in r.fichiers_controles {
                    if !rapport.fichiers_controles.contains(&f) {
                        rapport.fichiers_controles.push(f);
                    }
                }
            }
            Err(e) => eprintln!("Contrôle de la charte : {e}"),
        };
        for &f in formats {
            let scene = format!("scenes/{}", nom_de_format(f));
            if self.dossier.join(&scene).join("index.html").is_file() {
                ajouter(controle::controler_composition(
                    &self.dossier,
                    Path::new(&scene),
                    &marque,
                ));
            } else if principal == Some(f) {
                ajouter(controle::controler_fichiers(
                    &self.dossier,
                    &[PathBuf::from("scenes/index.html")],
                    &marque,
                ));
            }
        }
        for c in clips {
            ajouter(controle::controler_composition(
                &self.dossier,
                &Path::new("scenes/clips").join(c),
                &marque,
            ));
        }
        for (rendue, scene) in [(image, "scenes/image"), (carrousel, "scenes/carrousel")] {
            if rendue && self.dossier.join(scene).join("index.html").is_file() {
                ajouter(controle::controler_composition(
                    &self.dossier,
                    Path::new(scene),
                    &marque,
                ));
            }
        }
        Some(rapport)
    }

    /// `transcrire` : lance la transcription si elle n'est ni faite ni en cours, attend la fin (sans
    /// délai) et rend le résumé.
    async fn transcrire(self: &Arc<Self>, source: &str) -> Result<String, String> {
        let sources = verrou(&self.commun.sources).clone();
        if let Some(m) = sources {
            m.transcrire_et_attendre(&self.cle, &self.dossier, source)
                .await?;
        }
        lire_transcription(&self.dossier, source).map(|t| t.resume(source))
    }

    /// Le message quand la transcription manque : dit où elle en est si on le sait.
    fn pas_prete(&self, source: &str, defaut: String) -> String {
        let Some(m) = verrou(&self.commun.sources).clone() else {
            return defaut;
        };
        match m.etat_source(&self.cle, &self.dossier, source) {
            Some(e) => match e.transcription {
                Etape::EnCours { .. } => format!(
                    "« {source} » : {} ; réessaie dans un moment ou appelle transcrire pour \
                     attendre.",
                    texte_transcription(&e)
                ),
                Etape::Attente => format!(
                    "La transcription de « {source} » est en attente : réessaie dans un moment \
                     ou appelle transcrire pour attendre."
                ),
                Etape::Erreur { message } => format!(
                    "La transcription de « {source} » a échoué : {message} Appelle transcrire \
                     pour la relancer."
                ),
                Etape::Inutile => format!("« {source} » n'a rien à transcrire (pas d'audio)."),
                Etape::Fait => defaut,
            },
            None => format!("« {source} » n'existe pas dans les sources du projet."),
        }
    }

    /// `apercu_afficher` : vérifie le format demandé, annonce à l'interface et répond tout de suite.
    fn apercu_afficher(&self, d: &DemandeApercu) -> Result<String, String> {
        if let Some(format) = d.format {
            let projet = projet::lire(&self.dossier).map_err(|e| e.to_string())?;
            verifier_composition(
                &self.dossier,
                format,
                projet.formats.first() == Some(&format),
            )?;
        }
        self.emettre(Sortie::Afficher(PayloadAfficher {
            projet: self.cle.clone(),
            recharger: d.recharger,
            temps_s: d.temps_s,
            format: d.format,
        }));
        let mut parties = vec![if d.recharger {
            "Aperçu rechargé".to_string()
        } else {
            "Aperçu affiché".to_string()
        }];
        if let Some(t) = d.temps_s {
            parties.push(format!("tête de lecture à {}", horloge(t)));
        }
        if let Some(f) = d.format {
            parties.push(format!("format {}", libelle_format(f)));
        }
        Ok(format!("{}.", parties.join(", ")))
    }

    /// `rendre` : essai lancé seul ; rendu complet proposé d'abord (sauf `fais_et_montre`). Attend la fin
    /// du rendu, sans délai, et en rend le résultat.
    async fn rendre(self: &Arc<Self>, d: DemandeRendre) -> Result<String, String> {
        let moteur = verrou(&self.commun.moteur)
            .clone()
            .ok_or("Le rendu n'est pas disponible pour le moment.")?;
        let projet = projet::lire(&self.dossier).map_err(|e| e.to_string())?;
        let essai = matches!(d.genre, GenreDemande::Essai { .. });
        // Sans `formats`, un rendu complet qui demande une image ou un carrousel ne rend que ces pièces.
        let seulement_les_pieces = !essai && d.formats.is_none() && (d.image || d.carrousel);
        let formats = match d.formats.clone() {
            Some(f) => f,
            None if essai => projet.formats.first().copied().into_iter().collect(),
            None if seulement_les_pieces => Vec::new(),
            None => projet.formats.clone(),
        };
        if formats.is_empty() && !seulement_les_pieces {
            return Err(
                "Le projet n'a aucun format : ajoute-en un dans projet.json ou passe « formats »."
                    .into(),
            );
        }
        for &f in &formats {
            verifier_composition(&self.dossier, f, projet.formats.first() == Some(&f))?;
        }
        let clips_demandes = d.clips.clone();
        let demande = demande_de_rendu(d.clone(), &formats)?;
        // Charte : couleurs et polices hors marque. Avant un rendu complet, la personne décide ; pour un essai,
        // le résumé part avec le résultat.
        let ecarts = self
            .controle_charte(&formats, &clips_demandes, d.image, d.carrousel)
            .filter(|r| !r.ecarts.is_empty());
        let mut note_charte = String::new();
        // « Rendre quand même » vaut accord pour le rendu : pas de seconde carte juste après.
        let mut deja_accepte = false;
        if let Some(rapport) = ecarts {
            if matches!(d.genre, GenreDemande::Complet { .. }) {
                let resume = rapport.resume();
                match self.demander(ContenuCarte::Ecarts(rapport)).await {
                    Some(ReponseCarte::Ecarts(r)) if r.rendre_quand_meme => {}
                    Some(ReponseCarte::Ecarts(_)) => {
                        return Err(format!(
                            "Le rendu n'est pas lancé : {resume} La personne préfère corriger avant le \
                             rendu : corrige ces écarts, montre l'aperçu, puis relance."
                        ))
                    }
                    _ => return Err("La personne a annulé : ne continue pas cette demande.".into()),
                }
                deja_accepte = true;
                note_charte =
                    format!(" Écarts à la charte (rendu accepté par la personne) : {resume}");
            } else {
                note_charte = format!(" Écarts à la charte : {}", rapport.resume());
            }
        }
        // L'autonomie est relue à chaque demande. Un essai est gratuit, local et court : il part seul.
        if let GenreDemande::Complet { qualite } = d.genre {
            if projet.autonomie != Autonomie::FaisEtMontre && !deja_accepte {
                let mut pieces = Vec::new();
                if !formats.is_empty() {
                    pieces.push(libelles_formats(&formats));
                }
                if d.image {
                    pieces.push("une image".to_string());
                }
                if d.carrousel {
                    pieces.push("un carrousel".to_string());
                }
                let question = format!(
                    "Lancer le rendu complet ? {}, {}, durée inconnue.",
                    pieces.join(", "),
                    qualite.libelle()
                );
                let choix = DemandeChoix {
                    question,
                    options: vec![
                        OptionChoix {
                            libelle: "Lancer le rendu".into(),
                            detail: Some(
                                "Il tourne sur ton ordinateur et crée une nouvelle version.".into(),
                            ),
                        },
                        OptionChoix {
                            libelle: "Pas maintenant".into(),
                            detail: None,
                        },
                    ],
                    autre_chose: false,
                };
                match self.demander(ContenuCarte::Choix(choix)).await {
                    Some(ReponseCarte::Choix(r)) if r.choix == Some(0) => {}
                    Some(ReponseCarte::Choix(_)) => {
                        return Ok("La personne préfère attendre.".to_string())
                    }
                    _ => return Err("La personne a annulé : ne continue pas cette demande.".into()),
                }
            }
        }
        let attente = moteur.lancer_suivi(&self.cle, &self.dossier, demande)?;
        // Si l'appel est abandonné (tour annulé, session fermée), le rendu s'arrête : pas de Chrome orphelin.
        let mut garde = ArretDuRendu {
            moteur: &moteur,
            cle: &self.cle,
            fini: false,
        };
        let issue = attente.await;
        garde.fini = true;
        let texte =
            texte_issue(issue.map_err(|_| "Le rendu s'est arrêté sans résultat.".to_string())?)?;
        Ok(format!("{texte}{note_charte}"))
    }

    /// La commande de l'agent : celle qui est imposée, sinon celle de l'agent détecté. Si l'adaptateur
    /// manque, on l'installe (en le disant à l'interface).
    async fn commande(self: &Arc<Self>) -> Result<CommandeAgent, String> {
        if let Some(c) = verrou(&self.commun.commande_fixee).clone() {
            return Ok(c);
        }
        let mut rx = self.commun.detection.subscribe();
        let detection = tokio::time::timeout(DELAI_DETECTION, rx.wait_for(Option::is_some))
            .await
            .map_err(|_| "La recherche de l'agent n'est pas terminée : réessaie dans un instant.")?
            .map_err(|_| "La recherche de l'agent a échoué.")?
            .clone()
            .expect("détection présente");
        let prefere = *verrou(&self.commun.prefere);
        let agent = choisir_agent(&detection.agents, prefere)
            .ok_or(
                "Aucun agent n'a été trouvé sur cet ordinateur. Installe Claude Code, Codex ou Gemini CLI.",
            )?
            .clone();
        let detection = self.assurer_node(agent.genre, detection).await?;
        let dossier = &self.commun.config.dossier_adaptateurs;
        let premiere = agents::commande_acp(&agent, &detection.outils, dossier);
        let commande = match premiere {
            Err(agents::ErreurAgent::AdaptateurAbsent { genre }) => {
                self.installer(genre, &detection).await?;
                agents::commande_acp(&agent, &detection.outils, dossier)
            }
            autre => autre,
        };
        let c = commande.map_err(|e| e.to_string())?;
        // Clé API de Claude Code rangée au coffre : passée à l'adaptateur par l'environnement, nulle part ailleurs.
        let mut env = c.env;
        env.extend(crate::agent::variable_cle_agent(agent.genre));
        Ok(CommandeAgent {
            programme: c.programme,
            args: c.args,
            env,
        })
    }

    /// L'agent a besoin de Node (tous sauf Gemini CLI) : s'il manque sur l'ordinateur, installe celui du
    /// pack d'exécution (en le disant à l'interface) et garde la détection mise à jour.
    async fn assurer_node(
        &self,
        genre: GenreAgent,
        detection: Arc<Detection>,
    ) -> Result<Arc<Detection>, String> {
        let fournisseur = verrou(&self.commun.fournisseur).clone();
        let Some(fournisseur) = fournisseur else {
            return Ok(detection);
        };
        if genre == GenreAgent::Gemini || detection.outils.node.is_some() {
            return Ok(detection);
        }
        let annonce = |etat, message: String| {
            self.emettre(Sortie::Installation(PayloadInstallation { etat, message }));
        };
        annonce(
            EtatInstallation::EnCours,
            "Préparation de Node.js (première fois, un instant)…".to_string(),
        );
        let installation = fournisseur
            .installer_pack(
                champ_render::pack::Composant::Node,
                Box::new(|_| {}),
                champ_render::pack::Annulation::new(),
            )
            .await;
        if let Err(e) = installation {
            annonce(EtatInstallation::Echec, e.clone());
            return Err(e);
        }
        let (outils, node_installable) = completer_outils(&detection.outils, &*fournisseur);
        if outils.node.is_none() {
            let e = "Node.js est introuvable après son installation.".to_string();
            annonce(EtatInstallation::Echec, e.clone());
            return Err(e);
        }
        annonce(EtatInstallation::Fait, "Node.js est prêt.".to_string());
        let nouvelle = Arc::new(Detection {
            agents: detection.agents.clone(),
            outils,
            node_installable,
        });
        self.commun.detection.send_replace(Some(nouvelle.clone()));
        Ok(nouvelle)
    }

    async fn installer(&self, genre: GenreAgent, detection: &Detection) -> Result<(), String> {
        let annonce = |etat, message: String| {
            self.emettre(Sortie::Installation(PayloadInstallation { etat, message }));
        };
        annonce(
            EtatInstallation::EnCours,
            format!(
                "Préparation de {} (première fois, un instant)…",
                genre.nom()
            ),
        );
        let outils = detection.outils.clone();
        let dossier = self.commun.config.dossier_adaptateurs.clone();
        let resultat = tauri::async_runtime::spawn_blocking(move || {
            agents::installer_adaptateur(genre, &outils, &dossier)
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r.map_err(|e| e.to_string()));
        match resultat {
            Ok(()) => {
                annonce(EtatInstallation::Fait, format!("{} est prêt.", genre.nom()));
                Ok(())
            }
            Err(e) => {
                annonce(EtatInstallation::Echec, e.clone());
                Err(e)
            }
        }
    }

    /// La session ouverte, ou une nouvelle (relais MCP, commande ACP, `Session::ouvrir`).
    async fn assurer_session(self: &Arc<Self>) -> Result<Arc<Session>, String> {
        if let Some(s) = verrou(&self.session).clone() {
            return Ok(s);
        }
        let commande = self.commande().await?;
        let relais = Relais::ouvrir(self.gestionnaire())
            .await
            .map_err(|e| format!("Impossible d'ouvrir le relais local des outils Champ : {e}"))?;
        let mcp = ServeurMcp {
            nom: NOM_SERVEUR_MCP.to_string(),
            programme: self.commun.config.programme_mcp.clone(),
            args: vec!["mcp".to_string()],
            env: relais.variables_env(),
        };
        let session = Session::ouvrir(
            commande,
            &self.dossier,
            vec![mcp],
            Arc::new(Ecoute(self.clone())),
        )
        .await
        .map_err(|e| e.to_string())?;
        let session = Arc::new(session);
        *verrou(&self.relais) = Some(relais);
        *verrou(&self.session) = Some(session.clone());
        Ok(session)
    }

    /// Libère la session et le relais (l'agent s'arrête quand la session est lâchée).
    fn abandonner_session(&self) {
        verrou(&self.session).take();
        verrou(&self.relais).take();
    }

    /// Un tour, de bout en bout, en tâche de fond.
    async fn tour(self: Arc<Self>, texte: String) {
        let resultat: Result<FinDeTour, String> = async {
            let session = self.assurer_session().await?;
            if self.annulation.load(Ordering::SeqCst) {
                return Ok(FinDeTour::Annule);
            }
            session.envoyer(&texte).await.map_err(|e| e.to_string())
        }
        .await;
        self.retirer_cartes();
        {
            let mut journal = verrou(&self.journal);
            journal.terminer();
            match &resultat {
                Ok(fin) => journal.entree(ContenuEntree::Fin { fin: *fin }),
                Err(message) => journal.entree(ContenuEntree::Erreur {
                    message: message.clone(),
                }),
            }
        }
        // Si l'agent s'est arrêté ou n'a pas démarré, le prochain message repart d'une session neuve.
        if resultat.is_err() {
            self.abandonner_session();
        }
        // Libre avant d'annoncer la fin : l'interface peut renvoyer un message tout de suite.
        self.occupe.store(false, Ordering::SeqCst);
        match resultat {
            Ok(fin) => self.emettre(Sortie::Fin(PayloadFin {
                projet: self.cle.clone(),
                fin,
            })),
            Err(message) => self.emettre(Sortie::Erreur(PayloadErreur {
                projet: self.cle.clone(),
                message,
            })),
        }
    }

    /// Ferme tout : cartes retirées, tour interrompu, agent arrêté.
    async fn arreter(self: &Arc<Self>) {
        self.ferme.store(true, Ordering::SeqCst);
        self.retirer_cartes();
        let session = verrou(&self.session).clone();
        if let Some(s) = &session {
            let _ = s.annuler().await;
        }
        drop(session);
        let tour = verrou(&self.tour).take();
        if let Some(mut t) = tour {
            if tokio::time::timeout(DELAI_ARRET_TOUR, &mut t)
                .await
                .is_err()
            {
                t.abort();
            }
        }
        verrou(&self.relais).take();
        let session = verrou(&self.session).take();
        if let Some(s) = session {
            // Sinon (un clone traîne), la lâcher suffit : son `Drop` arrête l'agent.
            if let Ok(s) = Arc::try_unwrap(s) {
                s.fermer().await;
            }
        }
        verrou(&self.journal).terminer();
    }
}

/// Les sessions de l'app : au plus une par projet.
pub struct EtatAgents {
    commun: Arc<Commun>,
}

impl EtatAgents {
    /// Sans session ni détection. `emettre` reçoit tout ce qui part vers l'interface.
    pub fn nouveau(config: ConfigAgents, emettre: Emetteur) -> Self {
        let (detection, _) = watch::channel(None);
        let depart = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        Self {
            commun: Arc::new(Commun {
                config,
                emettre,
                detection,
                prefere: Mutex::new(None),
                commande_fixee: Mutex::new(None),
                fournisseur: Mutex::new(None),
                moteur: Mutex::new(None),
                sources: Mutex::new(None),
                fournisseurs: Mutex::new(None),
                outils_generation: Mutex::new(None),
                projets: Mutex::new(HashMap::new()),
                compteur: AtomicU64::new(0),
                depart,
            }),
        }
    }

    /// Impose la commande de l'agent (tests : le faux agent), sans détection ni installation.
    pub fn fixer_commande(&self, commande: Option<CommandeAgent>) {
        *verrou(&self.commun.commande_fixee) = commande;
    }

    /// Branche le pack d'exécution : Node et npm du pack complètent ceux de l'ordinateur (prérequis « Node
    /// installé » retiré), et Node est téléchargé au premier tour s'il manque.
    pub fn fixer_fournisseur(&self, fournisseur: Arc<dyn Fournisseur>) {
        *verrou(&self.commun.fournisseur) = Some(fournisseur);
    }

    /// Branche le moteur de rendu : sans lui, l'outil `rendre` répond qu'il n'est pas disponible.
    pub fn fixer_moteur(&self, moteur: MoteurRendu) {
        *verrou(&self.commun.moteur) = Some(moteur);
    }

    /// Branche le catalogue des fournisseurs : sans lui, `generer` répond qu'il n'est pas disponible.
    pub fn fixer_fournisseurs(&self, fournisseurs: EtatFournisseurs) {
        *verrou(&self.commun.fournisseurs) = Some(fournisseurs);
    }

    /// Branche la préparation des outils de génération (SDK) : sans elle, `generer` échoue si le SDK manque.
    pub fn fixer_outils_generation(&self, outils: OutilsGeneration) {
        *verrou(&self.commun.outils_generation) = Some(outils);
    }

    /// Branche le moteur des sources : sans lui, `transcrire` ne lit que les transcriptions déjà faites ;
    /// un fichier généré y est pris en charge (proxy, transcription).
    pub fn fixer_sources(&self, sources: MoteurSources) {
        *verrou(&self.commun.sources) = Some(sources);
    }

    /// Retient l'agent choisi par la personne (venu de `reglages.json`).
    pub fn definir_prefere(&self, genre: Option<GenreAgent>) {
        *verrou(&self.commun.prefere) = genre;
    }

    /// Le choix retenu.
    pub fn prefere(&self) -> Option<GenreAgent> {
        *verrou(&self.commun.prefere)
    }

    /// Donne une détection toute faite.
    pub fn fixer_detection(&self, detection: Detection) {
        self.commun
            .detection
            .send_replace(Some(Arc::new(detection)));
    }

    /// Cherche les agents et Node dans un fil de travail, sans bloquer. Le résultat remplace le précédent.
    pub fn lancer_detection(&self, recherche: Recherche) {
        self.commun.detection.send_replace(None);
        let envoi = self.commun.detection.clone();
        let fournisseur = verrou(&self.commun.fournisseur).clone();
        tauri::async_runtime::spawn_blocking(move || {
            let (agents, outils) = agents::detecter(&recherche);
            let (outils, node_installable) = match &fournisseur {
                Some(f) => completer_outils(&outils, &**f),
                None => (outils, false),
            };
            envoi.send_replace(Some(Arc::new(Detection {
                agents,
                outils,
                node_installable,
            })));
        });
    }

    /// L'état de l'agent ; attend la fin de la détection en cours.
    pub async fn etat(&self) -> Result<EtatAgent, String> {
        let mut rx = self.commun.detection.subscribe();
        let detection = tokio::time::timeout(DELAI_DETECTION, rx.wait_for(Option::is_some))
            .await
            .map_err(|_| "La recherche de l'agent n'est pas terminée.".to_string())?
            .map_err(|_| "La recherche de l'agent a échoué.".to_string())?
            .clone()
            .expect("détection présente");
        Ok(etat_agent(
            &detection,
            self.prefere(),
            &self.commun.config.dossier_adaptateurs,
        ))
    }

    fn projet(&self, cle: &str) -> Option<Arc<ProjetEtat>> {
        verrou(&self.commun.projets).get(cle).cloned()
    }

    /// Envoie un message de la personne et rend la main : le tour tourne en tâche de fond et se termine
    /// par `agent:fin` ou `agent:erreur`.
    ///
    /// # Erreurs
    /// Message vide (sans fichier joint), chemin de fichier refusé, ou un tour déjà en cours sur ce projet.
    pub fn envoyer(
        &self,
        cle: &str,
        dossier: &Path,
        texte: &str,
        fichiers: &[FichierJoint],
    ) -> Result<(), String> {
        let chemins: Vec<String> = fichiers.iter().map(|f| f.chemin.clone()).collect();
        valider_fichiers(&chemins)?;
        // Des fichiers sans un mot : le message le dit à leur place.
        let texte = if texte.trim().is_empty() && !fichiers.is_empty() {
            texte_sans_mot(fichiers)
        } else {
            texte.to_string()
        };
        if texte.trim().is_empty() {
            return Err("Le message est vide.".to_string());
        }
        let etat = {
            let mut projets = verrou(&self.commun.projets);
            projets
                .entry(cle.to_string())
                .or_insert_with(|| {
                    Arc::new(ProjetEtat {
                        commun: self.commun.clone(),
                        cle: cle.to_string(),
                        dossier: dossier.to_path_buf(),
                        session_de_marque: est_dossier_de_marque(dossier),
                        occupe: AtomicBool::new(false),
                        annulation: AtomicBool::new(false),
                        ferme: AtomicBool::new(false),
                        session: Mutex::new(None),
                        relais: Mutex::new(None),
                        tour: Mutex::new(None),
                        cartes: Mutex::new(HashMap::new()),
                        journal: Mutex::new(Journal::nouveau(dossier.to_path_buf())),
                    })
                })
                .clone()
        };
        if etat
            .occupe
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(
                "L'agent travaille déjà sur ce projet : attends la fin de son tour, ou annule-le."
                    .to_string(),
            );
        }
        etat.annulation.store(false, Ordering::SeqCst);
        verrou(&etat.journal).entree(ContenuEntree::Personne {
            texte: texte.clone(),
            fichiers: chemins,
        });
        // L'agent reçoit en plus la ligne des fichiers joints ; le journal garde le texte seul.
        let tache =
            tauri::async_runtime::spawn(etat.clone().tour(texte_pour_agent(&texte, fichiers)));
        *verrou(&etat.tour) = Some(tache);
        Ok(())
    }

    /// Demande à l'agent d'arrêter le tour en cours. Les cartes en attente sont retirées.
    pub async fn annuler(&self, cle: &str) {
        let Some(etat) = self.projet(cle) else { return };
        etat.annulation.store(true, Ordering::SeqCst);
        etat.retirer_cartes();
        let session = verrou(&etat.session).clone();
        if let Some(s) = session {
            let _ = s.annuler().await;
        }
    }

    /// Ferme la session d'un projet (sans effet s'il n'y en a pas).
    pub async fn fermer(&self, cle: &str) {
        let etat = verrou(&self.commun.projets).remove(cle);
        if let Some(e) = etat {
            e.arreter().await;
        }
    }

    /// Ferme les sessions de `chemin` et de tout ce qu'il contient (projet supprimé ou renommé).
    pub async fn fermer_sous(&self, chemin: &str) {
        let prefixe = format!("{chemin}/");
        let cles: Vec<String> = verrou(&self.commun.projets)
            .keys()
            .filter(|k| k.as_str() == chemin || k.starts_with(&prefixe))
            .cloned()
            .collect();
        for c in cles {
            self.fermer(&c).await;
        }
    }

    /// Ferme les sessions dont le projet n'existe plus sur le disque.
    pub async fn fermer_orphelines(&self) {
        let cles: Vec<String> = verrou(&self.commun.projets)
            .iter()
            .filter(|(_, e)| {
                if e.session_de_marque {
                    !est_dossier_de_marque(&e.dossier)
                } else {
                    !projet::est_projet(&e.dossier)
                }
            })
            .map(|(k, _)| k.clone())
            .collect();
        for c in cles {
            self.fermer(&c).await;
        }
    }

    /// Ferme toutes les sessions (sortie de l'app) : aucun agent ne doit rester.
    pub async fn fermer_tout(&self) {
        let toutes: Vec<Arc<ProjetEtat>> = verrou(&self.commun.projets)
            .drain()
            .map(|(_, e)| e)
            .collect();
        for e in toutes {
            e.arreter().await;
        }
    }

    /// Répond à une carte.
    ///
    /// # Erreurs
    /// Pas de session, carte inconnue ou réponse d'un autre genre que la carte.
    pub fn repondre(&self, cle: &str, id: &str, reponse: ReponseCarte) -> Result<(), String> {
        let Some(etat) = self.projet(cle) else {
            return Err("Il n'y a pas de discussion en cours sur ce projet.".to_string());
        };
        etat.repondre(id, reponse)
    }

    /// Où en est la session d'un projet.
    pub fn statut(&self, cle: &str) -> StatutSession {
        match self.projet(cle) {
            None => StatutSession {
                tour_en_cours: false,
                session_ouverte: false,
                cartes: Vec::new(),
            },
            Some(e) => {
                let mut cartes: Vec<Carte> = verrou(&e.cartes)
                    .values()
                    .map(|a| a.carte.clone())
                    .collect();
                cartes.sort_by(|a, b| a.id.cmp(&b.id));
                StatutSession {
                    tour_en_cours: e.occupe.load(Ordering::SeqCst),
                    session_ouverte: verrou(&e.session).is_some(),
                    cartes,
                }
            }
        }
    }
}

/// Arrête la génération si l'attente de l'outil `generer` est abandonnée (tour annulé, session fermée).
/// Sans effet une fois la génération finie.
struct ArretDeLaGeneration(Annulation);

impl Drop for ArretDeLaGeneration {
    fn drop(&mut self) {
        self.0.annuler();
    }
}

/// Arrête le rendu d'un projet si l'attente de l'outil `rendre` est abandonnée avant la fin.
struct ArretDuRendu<'a> {
    moteur: &'a MoteurRendu,
    cle: &'a str,
    fini: bool,
}

impl Drop for ArretDuRendu<'_> {
    fn drop(&mut self) {
        if !self.fini {
            self.moteur.annuler(self.cle);
        }
    }
}

/// Le texte rendu à l'agent à la fin d'un rendu. L'annulation par la personne n'est pas une erreur.
fn texte_issue(issue: IssueRendu) -> Result<String, String> {
    match issue {
        Ok(ResultatRendu::Essai { fichiers }) => {
            Ok(format!("Essai prêt : {}", fichiers.join(", ")))
        }
        Ok(ResultatRendu::Version(v)) => Ok(format!(
            "Version v{} prête : {}",
            v.numero,
            fichiers_de_version(&v).join(", ")
        )),
        Err(e) => {
            let gardee = e
                .version
                .as_ref()
                .filter(|v| !v.fichiers.is_empty())
                .map(|v| {
                    format!(
                        " Les formats déjà finis sont gardés dans la version v{} : {}.",
                        v.numero,
                        fichiers_de_version(v).join(", ")
                    )
                })
                .unwrap_or_default();
            if e.annule {
                Ok(format!(
                    "La personne a annulé le rendu. Ne le relance pas sans qu'elle le demande.{gardee}"
                ))
            } else {
                Err(format!("Le rendu a échoué : {}{gardee}", e.message))
            }
        }
    }
}

fn fichiers_de_version(v: &champ_core::versions::Version) -> Vec<String> {
    v.fichiers
        .iter()
        .map(|f| format!("rendus/v{}/{}", v.numero, f.fichier))
        .collect()
}

/// La composition d'un format existe-t-elle ? `scenes/<fmt>/index.html`, ou `scenes/index.html` pour le
/// format principal.
fn verifier_composition(dossier: &Path, format: Format, principal: bool) -> Result<(), String> {
    let propre = format!("scenes/{}/index.html", nom_de_format(format));
    if dossier.join(&propre).is_file() || (principal && dossier.join("scenes/index.html").is_file())
    {
        return Ok(());
    }
    let ou = if principal {
        format!("{propre} (ou scenes/index.html)")
    } else {
        propre
    };
    Err(format!(
        "Le format {} n'a pas de composition : il manque {ou}. Crée-la, ou choisis un autre format.",
        libelle_format(format)
    ))
}

/// Rapport d'image d'un format, comme la personne le lit.
fn libelle_format(f: Format) -> &'static str {
    match f {
        Format::Paysage => "16:9",
        Format::Vertical => "9:16",
        Format::Carre => "1:1",
        Format::Portrait => "4:5",
    }
}

fn libelles_formats(formats: &[Format]) -> String {
    formats
        .iter()
        .map(|f| libelle_format(*f))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Un instant en `m:ss` (`0:12`), avec le dixième s'il y en a un (`0:12,5`).
fn horloge(secondes: f64) -> String {
    let dixiemes = (secondes * 10.0).round() as u64;
    let (minutes, reste) = (dixiemes / 600, dixiemes % 600);
    let (s, d) = (reste / 10, reste % 10);
    if d == 0 {
        format!("{minutes}:{s:02}")
    } else {
        format!("{minutes}:{s:02},{d}")
    }
}

/// Ce que `projet_lire` rend à l'agent : nom, formats, autonomie, marque et fichiers du projet.
/// Lit `transcriptions/<chemin sous sources/>.json` pour la source `sources/…` (chemin déjà validé par
/// champ-mcp). Message clair pour l'agent si elle n'existe pas encore.
fn lire_transcription(dossier: &Path, source: &str) -> Result<champ_mcp::Transcription, String> {
    let sous_sources = source.strip_prefix("sources/").unwrap_or(source);
    let chemin = dossier
        .join("transcriptions")
        .join(format!("{sous_sources}.json"));
    match std::fs::read_to_string(&chemin) {
        Ok(json) => champ_mcp::Transcription::depuis_json(&json),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(format!(
            "La transcription de « {source} » n'est pas encore prête : elle se fait en local, \
             lancée au dépôt de la vidéo. Réessaie dans un moment."
        )),
        Err(e) => Err(format!(
            "Lecture de la transcription de « {source} » impossible : {e}"
        )),
    }
}

pub fn texte_projet(dossier: &Path) -> Result<String, String> {
    texte_projet_avec(dossier, None)
}

/// Comme [`texte_projet`], avec l'état des sources du moteur (et sa clé de projet) s'il y en a un ;
/// sinon l'état est relu sur le disque.
fn texte_projet_avec(
    dossier: &Path,
    sources: Option<(&MoteurSources, &str)>,
) -> Result<String, String> {
    let p = projet::lire(dossier).map_err(|e| e.to_string())?;
    let etat = match sources {
        Some((m, cle)) => m.etat(cle, dossier),
        None => etat_sources_depuis_disque("", dossier),
    };
    let lignes: Vec<String> = etat.sources.iter().map(ligne_source).collect();
    let mut v = json!({
        "nom": p.nom,
        "formats": p.formats,
        "autonomie": p.autonomie,
        "marque": p.marque,
        "marque_note": note_marque(dossier, p.marque.as_deref()),
        "fichiers": lister_fichiers(dossier),
    });
    if let Some(d) = p.depart {
        // Le point de départ choisi par la personne : une indication, pas un parcours imposé.
        v["depart"] = json!(d);
    }
    if let Some(t) = &p.template {
        v["template"] = json!(format!(
            "Parti du template « {t} » : appelle template_lire pour sa structure."
        ));
    }
    if !lignes.is_empty() {
        v["sources"] = json!(lignes);
    }
    serde_json::to_string_pretty(&v).map_err(|e| e.to_string())
}

/// La marque que vise une session : son dossier, et le nom du projet (absent dans une session de marque).
struct CibleMarque {
    dossier_marque: PathBuf,
    projet: Option<String>,
}

/// Le dossier est-il celui d'une marque (`<travail>/marques/<dossier>/` avec un `marque.json`) ?
pub fn est_dossier_de_marque(dossier: &Path) -> bool {
    dossier
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|n| n == DOSSIER_MARQUES)
        && dossier.join(FICHIER_MARQUE).is_file()
}

/// Le dossier de travail d'un projet : le premier dossier au-dessus qui contient `marques/`.
fn dossier_travail_de(dossier_projet: &Path) -> Option<PathBuf> {
    dossier_projet
        .ancestors()
        .skip(1)
        .find(|a| a.join(DOSSIER_MARQUES).is_dir())
        .map(Path::to_path_buf)
}

/// Le dossier de la marque `nom` (`projet.json.marque`) du projet, si elle existe.
fn dossier_marque_du_projet(dossier_projet: &Path, nom: &str) -> Option<PathBuf> {
    if nom.is_empty() || nom == ".." || nom.contains(['/', '\\']) {
        return None;
    }
    let d = dossier_travail_de(dossier_projet)?
        .join(DOSSIER_MARQUES)
        .join(nom);
    d.join(FICHIER_MARQUE).is_file().then_some(d)
}

/// Profondeur maximale du parcours du dossier de travail pour trouver les projets.
const PROFONDEUR_PROJETS: usize = 8;

/// Les projets du dossier de travail dont `projet.json.marque` est le dossier `dossier_marque`.
/// Parcours comme celui de l'index : pas de descente dans un projet, ni dans les dossiers cachés ni
/// dans `marques/`.
fn projets_rattaches(dossier_marque: &Path) -> Vec<PathBuf> {
    let (Some(nom), Some(travail)) = (
        dossier_marque
            .file_name()
            .map(|n| n.to_string_lossy().into_owned()),
        dossier_marque.parent().and_then(Path::parent),
    ) else {
        return Vec::new();
    };
    let mut trouves = Vec::new();
    parcourir_projets(travail, &nom, PROFONDEUR_PROJETS, &mut trouves);
    trouves.sort();
    trouves
}

fn parcourir_projets(dossier: &Path, nom: &str, profondeur: usize, trouves: &mut Vec<PathBuf>) {
    let Ok(entrees) = std::fs::read_dir(dossier) else {
        return;
    };
    for e in entrees.flatten() {
        let chemin = e.path();
        let fichier = e.file_name().to_string_lossy().into_owned();
        // `is_dir` suit les liens ; on ne suit pas les liens symboliques pour ne pas sortir du travail.
        let Ok(t) = e.file_type() else { continue };
        if !t.is_dir() || fichier.starts_with('.') || fichier == DOSSIER_MARQUES {
            continue;
        }
        if projet::est_projet(&chemin) {
            if projet::lire(&chemin).is_ok_and(|p| p.marque.as_deref() == Some(nom)) {
                trouves.push(chemin);
            }
        } else if profondeur > 0 {
            parcourir_projets(&chemin, nom, profondeur - 1, trouves);
        }
    }
}

/// Ce que `projet_lire` dit de la marque du projet.
fn note_marque(dossier: &Path, marque: Option<&str>) -> String {
    let Some(nom) = marque else {
        return "aucune marque".to_string();
    };
    match dossier_marque_du_projet(dossier, nom).map(marques::lire) {
        Some(Ok(m)) => format!(
            "Marque « {} » : appelle marque_lire pour la fiche (couleurs, polices, règles).",
            m.nom
        ),
        Some(Err(e)) => format!("Marque « {nom} » : fiche illisible ({e})."),
        None => format!("Marque « {nom} » introuvable dans le dossier de travail."),
    }
}

/// Où trouver logo et polices depuis une composition (`scenes/<format>/index.html`).
fn rappel_chemins(m: &Marque) -> String {
    let mut t = format!(
        "\nDans les compositions (depuis scenes/<format>/) : polices à charger avec \
         `../../{DOSSIER_MARQUE_PROJET}/{FICHIER_POLICES_CSS}`"
    );
    match m
        .logo
        .as_deref()
        .and_then(|l| Path::new(l).extension())
        .and_then(|e| e.to_str())
    {
        Some(ext) => t.push_str(&format!(
            ", logo `../../{DOSSIER_MARQUE_PROJET}/logo.{ext}`."
        )),
        None => t.push_str(". La marque n'a pas de logo."),
    }
    t.push('\n');
    t
}

/// Fusionne une fiche proposée dans la fiche existante. Nom, couleurs et polices sont remplacés ; logo, ton
/// et voix le sont s'ils sont donnés. Les règles existantes sont gardées ; celles de la proposition sont
/// ajoutées (origine : la charte) si aucun texte identique n'existe déjà.
fn fusionner_fiche(marque: &mut Marque, p: &PropositionMarque) {
    marque.nom.clone_from(&p.nom);
    marque.couleurs.clone_from(&p.couleurs);
    marque.polices.clone_from(&p.polices);
    if p.logo.is_some() {
        marque.logo.clone_from(&p.logo);
    }
    if p.ton.is_some() {
        marque.ton.clone_from(&p.ton);
    }
    if p.voix.is_some() {
        marque.voix.clone_from(&p.voix);
    }
    for r in &p.regles {
        let texte = r.texte.trim();
        if texte.is_empty() || marque.regles.iter().any(|x| x.texte.trim() == texte) {
            continue;
        }
        marque.ajouter_regle(
            texte,
            OrigineRegle::Charte {
                document: r.document.clone(),
                page: r.page,
            },
        );
    }
}

/// Noms (triés) des fichiers d'un sous-dossier de la marque, avec le préfixe du sous-dossier.
fn fichiers_de(dossier: &Path, sous: &str) -> Vec<String> {
    let Ok(l) = std::fs::read_dir(dossier.join(sous)) else {
        return Vec::new();
    };
    let mut v: Vec<String> = l
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().to_str().map(|n| format!("{sous}/{n}")))
        .filter(|n| !n.contains("/."))
        .collect();
    v.sort();
    v
}

/// Ce que `projet_lire` rend dans une session de marque : charte, logo, polices et fiche actuelle.
fn texte_marque(dossier: &Path) -> Result<String, String> {
    let m = marques::lire(dossier).map_err(|e| e.to_string())?;
    let v = json!({
        "marque": m.nom,
        "dossier": format!("{DOSSIER_MARQUES}/{}", dossier.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())),
        "session": "marque : lis les documents de charte/ et propose la fiche avec marque_proposer",
        "charte": fichiers_de(dossier, DOSSIER_CHARTE),
        "logo": m.logo,
        "polices": fichiers_de(dossier, DOSSIER_POLICES),
        "fiche_actuelle": m.texte_pour_agent(),
    });
    serde_json::to_string_pretty(&v).map_err(|e| e.to_string())
}

/// Fichiers et dossiers du projet sur deux niveaux, sans fichier caché (donc sans `.champ/`).
fn lister_fichiers(dossier: &Path) -> Vec<String> {
    fn noms(dossier: &Path) -> Vec<(String, bool)> {
        let Ok(lecture) = std::fs::read_dir(dossier) else {
            return Vec::new();
        };
        let mut v: Vec<(String, bool)> = lecture
            .flatten()
            .filter_map(|e| {
                let nom = e.file_name().to_str()?.to_string();
                // `file_type` ne suit pas les liens symboliques.
                let est_dossier = e.file_type().ok()?.is_dir();
                (!nom.starts_with('.')).then_some((nom, est_dossier))
            })
            .collect();
        v.sort();
        v
    }
    let mut sortie = Vec::new();
    for (nom, est_dossier) in noms(dossier) {
        sortie.push(if est_dossier {
            format!("{nom}/")
        } else {
            nom.clone()
        });
        if est_dossier {
            for (enfant, enfant_dossier) in noms(&dossier.join(&nom)) {
                sortie.push(format!(
                    "{nom}/{enfant}{}",
                    if enfant_dossier { "/" } else { "" }
                ));
            }
        }
        if sortie.len() >= FICHIERS_MAX {
            sortie.truncate(FICHIERS_MAX);
            break;
        }
    }
    sortie
}

// ------------------------------------------------------------------------------------- plan.md

/// La demande au moteur de rendu, d'après celle de l'agent et les formats retenus.
fn demande_de_rendu(d: DemandeRendre, formats: &[Format]) -> Result<DemandeRendu, String> {
    Ok(match d.genre {
        GenreDemande::Essai { secondes } => DemandeRendu {
            genre: GenreRendu::Essai { secondes },
            formats: formats.to_vec(),
            qualite: Qualite::Brouillon,
            note: None,
            sous_titres: None,
            clips: Vec::new(),
            transcription: false,
            image: false,
            carrousel: false,
        },
        GenreDemande::Complet { qualite } => {
            if qualite == QualiteDemandee::Uhd4k && formats.contains(&Format::Portrait) {
                return Err(
                    "Le format 4:5 n'existe pas en 4K. Choisis « 1080p », ou retire ce format."
                        .into(),
                );
            }
            DemandeRendu {
                genre: GenreRendu::Complet,
                formats: formats.to_vec(),
                qualite: match qualite {
                    QualiteDemandee::Hd1080 => Qualite::Hd1080,
                    QualiteDemandee::Uhd4k => Qualite::Uhd4k,
                },
                note: d.note,
                sous_titres: d.sous_titres.map(|m| match m {
                    SousTitresDemandes::Incrustes => ModeSousTitres::Incrustes,
                    SousTitresDemandes::Fichier => ModeSousTitres::Fichier,
                    SousTitresDemandes::LesDeux => ModeSousTitres::LesDeux,
                }),
                clips: d.clips,
                transcription: false,
                image: d.image,
                carrousel: d.carrousel,
            }
        }
    })
}

/// Nom du fichier du plan validé, à la racine du projet.
const FICHIER_PLAN: &str = "plan.md";

fn duree_plan(secondes: f64) -> String {
    let s = secondes.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Le contenu de `plan.md` : le plan validé, avec les textes retouchés par la personne.
fn contenu_plan_md(plan: &PropositionPlan, reponse: &ReponsePlan, date: time::Date) -> String {
    let mut gardees: Vec<usize> = reponse
        .etapes_gardees
        .iter()
        .copied()
        .filter(|i| *i < plan.etapes.len())
        .collect();
    gardees.sort_unstable();
    gardees.dedup();
    let mut t = format!("# {}\n", plan.titre.trim());
    if let Some(note) = plan.note.as_deref().filter(|n| !n.trim().is_empty()) {
        t.push_str(&format!("\n{}\n", note.trim()));
    }
    let total: u32 = gardees
        .iter()
        .map(|i| plan.etapes[*i].duree_s.unwrap_or(0))
        .sum();
    let mut infos = Vec::new();
    if let Some(c) = plan.cible_s {
        infos.push(format!("Cible : {}", duree_plan(f64::from(c))));
    }
    if total > 0 {
        infos.push(format!(
            "Durée des étapes gardées : {}",
            duree_plan(f64::from(total))
        ));
    }
    if !infos.is_empty() {
        t.push_str(&format!("\n{}\n", infos.join(" · ")));
    }
    for (rang, i) in gardees.iter().enumerate() {
        let e = &plan.etapes[*i];
        let retouche = reponse.retouches.iter().rev().find(|r| r.indice == *i);
        let voix_off = retouche
            .and_then(|r| r.voix_off.as_deref())
            .or(e.voix_off.as_deref());
        let visuel = retouche
            .and_then(|r| r.visuel.as_deref())
            .or(e.visuel.as_deref());
        t.push_str(&format!("\n## {}. {}", rang + 1, e.libelle.trim()));
        if let Some(d) = e.duree_s {
            t.push_str(&format!(" ({})", duree_plan(f64::from(d))));
        }
        t.push('\n');
        if let Some(v) = visuel.filter(|v| !v.trim().is_empty()) {
            t.push_str(&format!("\nVisuel : {}\n", v.trim()));
        }
        if let Some(v) = voix_off.filter(|v| !v.trim().is_empty()) {
            t.push_str("\nVoix off :\n\n");
            for ligne in v.trim().lines() {
                t.push_str(&format!("> {ligne}\n"));
            }
        }
        match (e.source.as_deref(), e.debut_s) {
            (Some(src), Some(d)) => {
                t.push_str(&format!("\nSource : {src} à {}\n", duree_plan(d)));
            }
            (Some(src), None) => t.push_str(&format!("\nSource : {src}\n")),
            (None, Some(d)) => t.push_str(&format!("\nDébut dans la source : {}\n", duree_plan(d))),
            (None, None) => {}
        }
    }
    t.push_str(&format!("\n---\nValidé le {date}.\n"));
    t
}

/// Écrit `plan.md` à la racine du projet, de façon atomique (fichier temporaire voisin, puis
/// renommage), en remplaçant le précédent. Un plan refusé n'écrit rien.
fn ecrire_plan_md(
    dossier: &Path,
    plan: &PropositionPlan,
    reponse: &ReponsePlan,
    maintenant: OffsetDateTime,
) -> Result<(), String> {
    if !reponse.validee {
        return Ok(());
    }
    let mut contenu = contenu_plan_md(plan, reponse, maintenant.date());
    // Un nouveau plan ne fait pas perdre la campagne déjà notée.
    if let Some(campagne) = std::fs::read_to_string(dossier.join(FICHIER_PLAN))
        .ok()
        .and_then(|t| section_campagne(&t).map(str::to_string))
    {
        contenu.push('\n');
        contenu.push_str(&campagne);
    }
    let cible = dossier.join(FICHIER_PLAN);
    let temporaire = dossier.join(format!(".{FICHIER_PLAN}.tmp"));
    std::fs::write(&temporaire, contenu)
        .map_err(|e| format!("impossible d'écrire « {} » : {e}", temporaire.display()))?;
    std::fs::rename(&temporaire, &cible).map_err(|e| {
        let _ = std::fs::remove_file(&temporaire);
        format!("impossible d'enregistrer « {} » : {e}", cible.display())
    })
}

/// Début de la section de la campagne dans `plan.md`.
const TITRE_CAMPAGNE: &str = "# Campagne : ";

/// La section « Campagne » d'un `plan.md` (jusqu'à la fin du fichier), s'il y en a une.
fn section_campagne(texte: &str) -> Option<&str> {
    if texte.starts_with(TITRE_CAMPAGNE) {
        return Some(texte);
    }
    texte
        .find(&format!("\n{TITRE_CAMPAGNE}"))
        .map(|i| &texte[i + 1..])
}

fn libelle_genre_piece(g: GenrePiece) -> &'static str {
    match g {
        GenrePiece::Video => "Vidéo",
        GenrePiece::Format => "Format réseau",
        GenrePiece::Carrousel => "Carrousel",
        GenrePiece::Image => "Image",
    }
}

/// Le contenu de la section « Campagne » : le brief et les pièces gardées.
fn contenu_campagne_md(
    campagne: &PropositionCampagne,
    reponse: &ReponseCampagne,
    date: time::Date,
) -> String {
    let gardees = campagne.gardees_valides(reponse);
    let mut t = format!("{TITRE_CAMPAGNE}{}\n", campagne.titre.trim());
    t.push_str(&format!("\n{}\n", campagne.brief.trim()));
    if let Some(note) = campagne.note.as_deref().filter(|n| !n.trim().is_empty()) {
        t.push_str(&format!("\n{}\n", note.trim()));
    }
    t.push_str(&format!(
        "\nPièces gardées ({} sur {}) :\n\n",
        gardees.len(),
        campagne.pieces.len()
    ));
    for i in &gardees {
        let p = &campagne.pieces[*i];
        let mut infos = vec![libelle_genre_piece(p.genre).to_string()];
        if let Some(f) = p.format {
            infos.push(libelle_format(f).to_string());
        }
        if let Some(d) = p.duree_s {
            infos.push(duree_plan(f64::from(d)));
        }
        if let Some(n) = p.diapositives {
            infos.push(format!("{n} diapositives"));
        }
        t.push_str(&format!("- {} ({})", p.libelle.trim(), infos.join(", ")));
        if let Some(d) = p.detail.as_deref().filter(|d| !d.trim().is_empty()) {
            t.push_str(&format!(" : {}", d.trim()));
        }
        t.push('\n');
    }
    let retirees: Vec<&str> = (0..campagne.pieces.len())
        .filter(|i| !gardees.contains(i))
        .map(|i| campagne.pieces[i].libelle.trim())
        .collect();
    if !retirees.is_empty() {
        t.push_str(&format!("\nPièces retirées : {}.\n", retirees.join(", ")));
    }
    t.push_str(&format!("\n---\nCampagne validée le {date}.\n"));
    t
}

/// Note la campagne validée dans `plan.md` : la section « Campagne » remplace la précédente, le reste du
/// fichier (un plan validé) est gardé. Écriture atomique. Une campagne refusée n'écrit rien.
fn ecrire_campagne_md(
    dossier: &Path,
    campagne: &PropositionCampagne,
    reponse: &ReponseCampagne,
    maintenant: OffsetDateTime,
) -> Result<(), String> {
    if !reponse.validee {
        return Ok(());
    }
    let section = contenu_campagne_md(campagne, reponse, maintenant.date());
    let cible = dossier.join(FICHIER_PLAN);
    let avant = std::fs::read_to_string(&cible).unwrap_or_default();
    let garde = match avant.find(&format!("\n{TITRE_CAMPAGNE}")) {
        Some(i) => avant[..=i].trim_end().to_string(),
        None if avant.starts_with(TITRE_CAMPAGNE) => String::new(),
        None => avant.trim_end().to_string(),
    };
    let contenu = if garde.is_empty() {
        section
    } else {
        format!("{garde}\n\n{section}")
    };
    let temporaire = dossier.join(format!(".{FICHIER_PLAN}.tmp"));
    std::fs::write(&temporaire, contenu)
        .map_err(|e| format!("impossible d'écrire « {} » : {e}", temporaire.display()))?;
    std::fs::rename(&temporaire, &cible).map_err(|e| {
        let _ = std::fs::remove_file(&temporaire);
        format!("impossible d'enregistrer « {} » : {e}", cible.display())
    })
}

/// Ajoute à `projet.json` les formats des pièces vidéo et format gardées, à la suite de ceux qui y sont.
/// Rend les formats ajoutés.
fn ajouter_formats_de_campagne(
    dossier: &Path,
    campagne: &PropositionCampagne,
    gardees: &[usize],
) -> Result<Vec<Format>, String> {
    let mut projet = projet::lire(dossier).map_err(|e| e.to_string())?;
    let mut ajoutes = Vec::new();
    for i in gardees {
        let p = &campagne.pieces[*i];
        if !matches!(p.genre, GenrePiece::Video | GenrePiece::Format) {
            continue;
        }
        if let Some(f) = p.format {
            if !projet.formats.contains(&f) {
                projet.formats.push(f);
                ajoutes.push(f);
            }
        }
    }
    if !ajoutes.is_empty() {
        projet::ecrire(dossier, &projet).map_err(|e| e.to_string())?;
    }
    Ok(ajoutes)
}

#[cfg(test)]
mod tests_plan_md {
    use super::*;
    use champ_mcp::{EtapePlan, RetoucheEtape};

    fn etape(libelle: &str) -> EtapePlan {
        EtapePlan {
            libelle: libelle.into(),
            duree_s: None,
            cochee: true,
            debut_s: None,
            source: None,
            voix_off: None,
            visuel: None,
        }
    }

    fn plan() -> PropositionPlan {
        PropositionPlan {
            titre: "Teaser".into(),
            note: Some("Ton posé.".into()),
            cible_s: Some(60),
            etapes: vec![
                EtapePlan {
                    duree_s: Some(8),
                    voix_off: Some("Bonjour.".into()),
                    visuel: Some("Plan large".into()),
                    ..etape("Accroche")
                },
                etape("Écartée"),
                EtapePlan {
                    duree_s: Some(30),
                    debut_s: Some(724.0),
                    source: Some("sources/f.mp4".into()),
                    voix_off: Some("Ligne un.\nLigne deux.".into()),
                    ..etape("Démo")
                },
            ],
        }
    }

    fn reponse(validee: bool) -> ReponsePlan {
        ReponsePlan {
            validee,
            etapes_gardees: vec![2, 0],
            remarque: None,
            retouches: vec![RetoucheEtape {
                indice: 0,
                voix_off: Some("Salut !".into()),
                visuel: None,
            }],
        }
    }

    fn maintenant() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_795_000_000).unwrap()
    }

    #[test]
    fn plan_valide_ecrit_dans_plan_md() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("plan.md"), "ancien").unwrap();
        ecrire_plan_md(d.path(), &plan(), &reponse(true), maintenant()).unwrap();
        let t = std::fs::read_to_string(d.path().join("plan.md")).unwrap();
        let attendu = "# Teaser

Ton posé.

Cible : 1:00 · Durée des étapes gardées : 0:38

## 1. Accroche (0:08)

Visuel : Plan large

Voix off :

> Salut !

## 2. Démo (0:30)

Voix off :

> Ligne un.
> Ligne deux.

Source : sources/f.mp4 à 12:04

---
Validé le ";
        assert!(t.starts_with(attendu), "{t}");
        assert!(t.ends_with(".\n"));
        assert!(!t.contains("Écartée") && !t.contains("ancien"));
        assert!(!d.path().join(".plan.md.tmp").exists());
    }

    #[test]
    fn plan_refuse_n_ecrit_rien() {
        let d = tempfile::tempdir().unwrap();
        ecrire_plan_md(d.path(), &plan(), &reponse(false), maintenant()).unwrap();
        assert!(!d.path().join("plan.md").exists());
        std::fs::write(d.path().join("plan.md"), "ancien").unwrap();
        ecrire_plan_md(d.path(), &plan(), &reponse(false), maintenant()).unwrap();
        assert_eq!(
            std::fs::read_to_string(d.path().join("plan.md")).unwrap(),
            "ancien"
        );
    }

    #[test]
    fn date_du_jour_dans_le_pied() {
        let t = contenu_plan_md(&plan(), &reponse(true), maintenant().date());
        assert!(
            t.ends_with(&format!("Validé le {}.\n", maintenant().date())),
            "{t}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_horloge_se_lit_en_minutes_et_secondes() {
        assert_eq!(horloge(0.0), "0:00");
        assert_eq!(horloge(12.0), "0:12");
        assert_eq!(horloge(12.5), "0:12,5");
        assert_eq!(horloge(59.96), "1:00");
        assert_eq!(horloge(125.0), "2:05");
    }

    fn proposition(regles: &[&str]) -> PropositionMarque {
        PropositionMarque {
            nom: "Acme 2".into(),
            couleurs: vec![],
            polices: vec![],
            logo: None,
            ton: Some("chaleureux".into()),
            voix: None,
            regles: regles
                .iter()
                .map(|t| champ_mcp::RegleLue {
                    texte: (*t).into(),
                    document: Some("charte/guide.pdf".into()),
                    page: Some(3),
                })
                .collect(),
            note: None,
        }
    }

    #[test]
    fn la_fusion_ajoute_les_regles_de_charte_sans_doublon_et_garde_les_existantes() {
        let mut m = Marque::nouvelle("Acme");
        m.logo = Some("logo.svg".into());
        m.ajouter_regle("Pas de rouge", OrigineRegle::Manuelle);
        fusionner_fiche(
            &mut m,
            &proposition(&["Pas de rouge", " Logo en haut ", "Logo en haut"]),
        );
        assert_eq!(m.nom, "Acme 2");
        assert_eq!(m.logo.as_deref(), Some("logo.svg"));
        assert_eq!(m.ton.as_deref(), Some("chaleureux"));
        let textes: Vec<&str> = m.regles.iter().map(|r| r.texte.as_str()).collect();
        assert_eq!(textes, ["Pas de rouge", "Logo en haut"]);
        assert_eq!(m.regles[0].origine, OrigineRegle::Manuelle);
        assert_eq!(
            m.regles[1].origine,
            OrigineRegle::Charte {
                document: Some("charte/guide.pdf".into()),
                page: Some(3)
            }
        );
    }

    fn travail_avec_marque() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let (dossier_marque, _) = marques::creer(t.path().join("marques"), "Acme").unwrap();
        std::fs::create_dir_all(t.path().join("projets")).unwrap();
        let (projet_dossier, mut p) =
            projet::creer_projet(t.path().join("projets"), "Film").unwrap();
        p.marque = Some(
            dossier_marque
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        );
        projet::ecrire(&projet_dossier, &p).unwrap();
        (t, dossier_marque, projet_dossier)
    }

    #[test]
    fn une_session_de_marque_se_repere_au_dossier() {
        let (t, dossier_marque, projet_dossier) = travail_avec_marque();
        assert!(est_dossier_de_marque(&dossier_marque));
        assert!(!est_dossier_de_marque(&projet_dossier));
        assert!(!est_dossier_de_marque(&t.path().join("marques")));
        // Sous `marques/` mais sans fiche : pas une marque.
        std::fs::create_dir_all(t.path().join("marques/vide")).unwrap();
        assert!(!est_dossier_de_marque(&t.path().join("marques/vide")));
        assert_eq!(
            dossier_marque_du_projet(
                &projet_dossier,
                dossier_marque.file_name().unwrap().to_str().unwrap()
            ),
            Some(dossier_marque.clone())
        );
        assert_eq!(dossier_marque_du_projet(&projet_dossier, "../x"), None);
    }

    #[test]
    fn projet_lire_d_une_marque_decrit_la_charte() {
        let (_t, dossier_marque, _) = travail_avec_marque();
        std::fs::write(dossier_marque.join("charte/guide.pdf"), "x").unwrap();
        let v: serde_json::Value =
            serde_json::from_str(&texte_marque(&dossier_marque).unwrap()).unwrap();
        assert_eq!(v["marque"], "Acme");
        assert_eq!(v["charte"], json!(["charte/guide.pdf"]));
        assert!(v["fiche_actuelle"].as_str().unwrap().contains("Acme"));
    }

    #[test]
    fn projet_lire_dit_la_marque_ou_son_absence() {
        let (_t, dossier_marque, projet_dossier) = travail_avec_marque();
        let v: serde_json::Value =
            serde_json::from_str(&texte_projet(&projet_dossier).unwrap()).unwrap();
        assert!(v["marque_note"].as_str().unwrap().contains("marque_lire"));
        assert!(v["marque_note"].as_str().unwrap().contains("Acme"));
        assert_eq!(note_marque(&dossier_marque, None), "aucune marque");
    }

    #[test]
    fn projets_rattaches_trouve_les_projets_de_la_marque_seulement() {
        let (t, dossier_marque, projet_dossier) = travail_avec_marque();
        // Un projet sans marque, un autre d'une autre marque, un sous-dossier caché.
        let (sans, _) = projet::creer_projet(t.path().join("projets"), "Sans").unwrap();
        let (autre, mut pa) = projet::creer_projet(t.path().join("projets"), "Autre").unwrap();
        pa.marque = Some("autre-marque".into());
        projet::ecrire(&autre, &pa).unwrap();
        std::fs::create_dir_all(t.path().join("projets/.cache")).unwrap();
        let (cache, mut pc) = projet::creer_projet(t.path().join("projets/.cache"), "C").unwrap();
        pc.marque = dossier_marque
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        projet::ecrire(&cache, &pc).unwrap();
        // Un second projet de la marque, dans un sous-dossier.
        std::fs::create_dir_all(t.path().join("projets/clients")).unwrap();
        let (second, mut p2) =
            projet::creer_projet(t.path().join("projets/clients"), "Second").unwrap();
        p2.marque = pc.marque.clone();
        projet::ecrire(&second, &p2).unwrap();
        let v = projets_rattaches(&dossier_marque);
        assert!(v.contains(&projet_dossier) && v.contains(&second), "{v:?}");
        assert!(
            !v.contains(&sans) && !v.contains(&autre) && !v.contains(&cache),
            "{v:?}"
        );
    }

    #[test]
    fn valider_une_fiche_refait_la_copie_de_tous_les_projets_de_la_marque() {
        let (t, dossier_marque, projet_dossier) = travail_avec_marque();
        let (second, mut p2) = projet::creer_projet(t.path().join("projets"), "Second").unwrap();
        p2.marque = projet::lire(&projet_dossier).unwrap().marque;
        projet::ecrire(&second, &p2).unwrap();
        let mut m = marques::lire(&dossier_marque).unwrap();
        m.ajouter_regle("Jamais de rouge", OrigineRegle::Manuelle);
        marques::ecrire(&dossier_marque, &m).unwrap();
        // Depuis la session de marque : tous les projets sont rafraîchis.
        let etat = etat_de_test(&dossier_marque);
        let cible = etat.cible_marque().unwrap().unwrap();
        etat.rafraichir_copie(&cible);
        for p in [&projet_dossier, &second] {
            let copie = std::fs::read_to_string(p.join("marque/marque.json")).unwrap();
            assert!(copie.contains("Jamais de rouge"), "{}", p.display());
        }
        // Depuis le premier projet : le second est rafraîchi aussi.
        m.ajouter_regle("Logo en haut", OrigineRegle::Manuelle);
        marques::ecrire(&dossier_marque, &m).unwrap();
        let etat = etat_de_test(&projet_dossier);
        let cible = etat.cible_marque().unwrap().unwrap();
        etat.rafraichir_copie(&cible);
        let copie = std::fs::read_to_string(second.join("marque/marque.json")).unwrap();
        assert!(copie.contains("Logo en haut"));
    }

    fn etat_de_test(dossier: &Path) -> Arc<ProjetEtat> {
        etat_de_test_avec(dossier, Arc::new(|_| {}))
    }

    pub(crate) fn etat_de_test_avec(dossier: &Path, emettre: Emetteur) -> Arc<ProjetEtat> {
        let (detection, _) = watch::channel(None);
        let commun = Arc::new(Commun {
            config: ConfigAgents {
                programme_mcp: PathBuf::new(),
                dossier_adaptateurs: PathBuf::new(),
            },
            emettre,
            detection,
            prefere: Mutex::new(None),
            commande_fixee: Mutex::new(None),
            fournisseur: Mutex::new(None),
            moteur: Mutex::new(None),
            sources: Mutex::new(None),
            fournisseurs: Mutex::new(None),
            outils_generation: Mutex::new(None),
            projets: Mutex::new(HashMap::new()),
            compteur: AtomicU64::new(0),
            depart: 0,
        });
        Arc::new(ProjetEtat {
            commun,
            cle: "p".into(),
            dossier: dossier.to_path_buf(),
            session_de_marque: est_dossier_de_marque(dossier),
            occupe: AtomicBool::new(false),
            annulation: AtomicBool::new(false),
            ferme: AtomicBool::new(false),
            session: Mutex::new(None),
            relais: Mutex::new(None),
            tour: Mutex::new(None),
            cartes: Mutex::new(HashMap::new()),
            journal: Mutex::new(Journal::nouveau(dossier.to_path_buf())),
        })
    }

    #[test]
    fn marque_lire_sans_marque_n_est_pas_une_erreur() {
        let t = tempfile::tempdir().unwrap();
        let (dossier, _) = projet::creer_projet(t.path(), "Film").unwrap();
        let etat = etat_de_test(&dossier);
        assert_eq!(etat.marque_lire().unwrap(), "Le projet n'a pas de marque.");
    }

    #[test]
    fn marque_lire_rend_la_fiche_et_les_chemins_du_projet() {
        let (_t, dossier_marque, projet_dossier) = travail_avec_marque();
        let mut m = marques::lire(&dossier_marque).unwrap();
        m.logo = Some("logo.svg".into());
        marques::ecrire(&dossier_marque, &m).unwrap();
        let texte = etat_de_test(&projet_dossier).marque_lire().unwrap();
        assert!(texte.contains("Marque : Acme"), "{texte}");
        assert!(texte.contains("../../marque/logo.svg"), "{texte}");
        assert!(texte.contains("../../marque/polices.css"), "{texte}");
        // Dans une session de marque : la fiche seule.
        let seule = etat_de_test(&dossier_marque).marque_lire().unwrap();
        assert!(seule.contains("Marque : Acme") && !seule.contains("../../marque"));
    }

    #[test]
    fn regle_proposer_sans_marque_dit_de_ne_pas_insister() {
        let t = tempfile::tempdir().unwrap();
        let (dossier, _) = projet::creer_projet(t.path(), "Film").unwrap();
        let etat = etat_de_test(&dossier);
        let e = tauri::async_runtime::block_on(etat.regle_proposer(DemandeRegle {
            texte: "x".into(),
            raison: None,
        }))
        .unwrap_err();
        assert!(e.contains("n'insiste pas"), "{e}");
    }

    #[test]
    fn l_evenement_de_l_apercu_a_le_nom_attendu() {
        let p = PayloadAfficher {
            projet: "a".into(),
            recharger: true,
            temps_s: None,
            format: None,
        };
        assert_eq!(Sortie::Afficher(p).nom(), "apercu:afficher");
    }
}

#[cfg(test)]
#[path = "sessions_generer_tests.rs"]
mod tests_generer;

#[cfg(test)]
#[path = "sessions_templates_tests.rs"]
mod tests_templates;

#[cfg(test)]
#[path = "sessions_campagne_tests.rs"]
mod tests_campagne;
