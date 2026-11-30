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
//! - Tout est écrit au fil de l'eau dans `<projet>/.champ/discussion.jsonl` (voir `discussion`).

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use champ_agent::{
    ChoixPermission, CommandeAgent, DemandePermission, Ecouteur, EvenementAgent, FinDeTour,
    ServeurMcp, Session, StatutAgent,
};
use champ_core::agents::{self, GenreAgent, Recherche};
use champ_core::autonomie::{decider, Decision, GenreAction};
use champ_core::projet::{self, Autonomie, Format};
use champ_core::reglages::choisir_agent;
use champ_mcp::{
    AppelOutil, DemandeApercu, DemandeChoix, DemandeRendre, GenreDemande, Gestionnaire,
    OptionChoix, QualiteDemandee, Relais, SousTitresDemandes,
};
use champ_render::rendu::{
    nom_de_format, DemandeRendu, GenreRendu, ModeSousTitres, Qualite, ResultatRendu,
};
use serde::Serialize;
use serde_json::json;
use tokio::sync::{oneshot, watch};

use crate::agent::{etat_agent, Detection, EtatAgent};
use crate::cartes::{Carte, ContenuCarte, ReponseCarte};
use crate::discussion::{
    self, texte_pour_agent, texte_sans_mot, valider_fichiers, ContenuEntree, EntreeDiscussion,
    FichierJoint,
};
use crate::moteur::{completer_outils, Fournisseur};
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
    Carte(PayloadCarte),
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
        let autonomie = projet::lire(&self.dossier)
            .map(|p| p.autonomie)
            .unwrap_or(Autonomie::DemandeTout);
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
        self.emettre(Sortie::Carte(PayloadCarte {
            projet: self.cle.clone(),
            carte,
        }));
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
        const ANNULE: &str = "La personne a annulé : ne continue pas cette demande.";
        match appel {
            AppelOutil::ProjetLire => {
                let sources = verrou(&self.commun.sources).clone();
                texte_projet_avec(
                    &self.dossier,
                    sources.as_ref().map(|m| (m, self.cle.as_str())),
                )
            }
            AppelOutil::ProposerPlan(plan) => match self.demander(ContenuCarte::Plan(plan)).await {
                Some(ReponseCarte::Plan(r)) => Ok(r.texte()),
                _ => Err(ANNULE.to_string()),
            },
            AppelOutil::DemanderChoix(demande) => {
                match self.demander(ContenuCarte::Choix(demande.clone())).await {
                    Some(ReponseCarte::Choix(r)) => Ok(r.texte_pour(&demande)),
                    _ => Err(ANNULE.to_string()),
                }
            }
            AppelOutil::ApercuAfficher(demande) => self.apercu_afficher(&demande),
            AppelOutil::Rendre(demande) => self.rendre(demande).await,
            AppelOutil::Transcrire(d) => self.transcrire(&d.source).await,
            AppelOutil::TranscriptionLire(d) => {
                match lire_transcription(&self.dossier, &d.source) {
                    Ok(t) => Ok(champ_mcp::formater_lecture(&d.source, &t, &d)),
                    Err(e) => Err(self.pas_prete(&d.source, e)),
                }
            }
        }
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
        let formats = match d.formats {
            Some(f) => f,
            None if essai => projet.formats.first().copied().into_iter().collect(),
            None => projet.formats.clone(),
        };
        if formats.is_empty() {
            return Err(
                "Le projet n'a aucun format : ajoute-en un dans projet.json ou passe « formats »."
                    .into(),
            );
        }
        for &f in &formats {
            verifier_composition(&self.dossier, f, projet.formats.first() == Some(&f))?;
        }
        let demande = match d.genre {
            GenreDemande::Essai { secondes } => DemandeRendu {
                genre: GenreRendu::Essai { secondes },
                formats: formats.clone(),
                qualite: Qualite::Brouillon,
                note: None,
                sous_titres: None,
                clips: Vec::new(),
                transcription: false,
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
                    formats: formats.clone(),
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
                }
            }
        };
        // L'autonomie est relue à chaque demande. Un essai est gratuit, local et court : il part seul.
        if let GenreDemande::Complet { qualite } = d.genre {
            if projet.autonomie != Autonomie::FaisEtMontre {
                let question = format!(
                    "Lancer le rendu complet ? {}, {}, durée inconnue.",
                    libelles_formats(&formats),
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
        texte_issue(issue.map_err(|_| "Le rendu s'est arrêté sans résultat.".to_string())?)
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
        Ok(CommandeAgent {
            programme: c.programme,
            args: c.args,
            env: c.env,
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

    /// Branche le moteur des sources : sans lui, `transcrire` ne lit que les transcriptions déjà faites.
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
            .filter(|(_, e)| !projet::est_projet(&e.dossier))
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
        "fichiers": lister_fichiers(dossier),
    });
    if !lignes.is_empty() {
        v["sources"] = json!(lignes);
    }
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
