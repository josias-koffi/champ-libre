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
use champ_core::projet::{self, Autonomie};
use champ_core::reglages::choisir_agent;
use champ_mcp::{AppelOutil, Gestionnaire, Relais};
use serde::Serialize;
use serde_json::json;
use tokio::sync::{oneshot, watch};

use crate::agent::{etat_agent, Detection, EtatAgent};
use crate::cartes::{Carte, ContenuCarte, ReponseCarte};
use crate::discussion::{self, ContenuEntree, EntreeDiscussion};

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
            AppelOutil::ProjetLire => texte_projet(&self.dossier),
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
        }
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
        let agent = choisir_agent(&detection.agents, prefere).ok_or(
            "Aucun agent n'a été trouvé sur cet ordinateur. Installe Claude Code, Codex ou Gemini CLI.",
        )?;
        let dossier = &self.commun.config.dossier_adaptateurs;
        let premiere = agents::commande_acp(agent, &detection.outils, dossier);
        let commande = match premiere {
            Err(agents::ErreurAgent::AdaptateurAbsent { genre }) => {
                self.installer(genre, &detection).await?;
                agents::commande_acp(agent, &detection.outils, dossier)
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
        tauri::async_runtime::spawn_blocking(move || {
            let (agents, outils) = agents::detecter(&recherche);
            envoi.send_replace(Some(Arc::new(Detection { agents, outils })));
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
    /// Message vide, ou un tour déjà en cours sur ce projet.
    pub fn envoyer(&self, cle: &str, dossier: &Path, texte: &str) -> Result<(), String> {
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
            texte: texte.to_string(),
        });
        let tache = tauri::async_runtime::spawn(etat.clone().tour(texte.to_string()));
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

/// Ce que `projet_lire` rend à l'agent : nom, formats, autonomie, marque et fichiers du projet.
pub fn texte_projet(dossier: &Path) -> Result<String, String> {
    let p = projet::lire(dossier).map_err(|e| e.to_string())?;
    serde_json::to_string_pretty(&json!({
        "nom": p.nom,
        "formats": p.formats,
        "autonomie": p.autonomie,
        "marque": p.marque,
        "fichiers": lister_fichiers(dossier),
    }))
    .map_err(|e| e.to_string())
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
