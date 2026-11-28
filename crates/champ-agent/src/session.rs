//! Une session ACP : le processus de l'agent, la connexion, et la boucle qui la pilote.
//!
//! La connexion ACP vit dans une tâche tokio. [`Session`] lui parle par un canal de commandes. Quand la
//! tâche s'arrête (fermeture, panique, [`Drop`]), la crate ACP tue le processus de l'agent et son groupe.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema::{
    CancelNotification, ContentBlock, EnvVariable, InitializeRequest, McpServer, McpServerStdio,
    NewSessionRequest, PermissionOptionKind, PromptRequest, RequestPermissionOutcome,
    RequestPermissionRequest, RequestPermissionResponse, SelectedPermissionOutcome,
    SessionNotification, SessionUpdate, SetSessionModeRequest, TextContent,
};
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::{
    is_connection_terminated, is_incoming_transport_closed, AcpAgent, AcpAgentConfig, Agent,
    LineDirection,
};
use champ_core::autonomie::GenreAction;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use crate::erreur::ErreurAgent;
use crate::evenement::{
    ChoixPermission, DemandePermission, EvenementAgent, FinDeTour, InfoAgent, OptionPermission,
};
use crate::traduction;

/// Délai maximal pour `initialize` + `session/new`.
const DELAI_OUVERTURE: Duration = Duration::from_secs(30);
/// Délai accordé à l'agent pour s'arrêter proprement.
const DELAI_FERMETURE: Duration = Duration::from_secs(5);
/// Nombre de lignes de stderr gardées pour le diagnostic.
const LIGNES_STDERR: usize = 50;

/// Comment lancer l'agent : jamais par un shell.
#[derive(Debug, Clone)]
pub struct CommandeAgent {
    /// Programme à lancer.
    pub programme: PathBuf,
    /// Arguments.
    pub args: Vec<String>,
    /// Variables d'environnement ajoutées.
    pub env: Vec<(String, String)>,
}

/// Un serveur MCP (stdio) que l'agent doit lancer pour la session.
#[derive(Debug, Clone)]
pub struct ServeurMcp {
    /// Nom du serveur.
    pub nom: String,
    /// Programme à lancer.
    pub programme: PathBuf,
    /// Arguments.
    pub args: Vec<String>,
    /// Variables d'environnement.
    pub env: Vec<(String, String)>,
}

/// Reçoit ce que fait l'agent. C'est l'application qui l'implémente.
///
/// **Politique d'autonomie** : la crate ne la connaît pas. [`Ecouteur::permission`] reçoit toutes les
/// demandes, et l'application décide (accepter seule via `champ_core::autonomie::decider`, ou montrer une
/// carte à la personne et attendre). Une demande sans réponse laisse l'agent en attente ; [`Session::annuler`]
/// y met fin (réponse `cancelled`).
pub trait Ecouteur: Send + Sync + 'static {
    /// Un événement du tour en cours. Appelé dans l'ordre, ne doit pas bloquer.
    fn evenement(&self, e: EvenementAgent);
    /// L'agent demande la permission d'agir.
    fn permission(
        &self,
        d: DemandePermission,
    ) -> Pin<Box<dyn Future<Output = ChoixPermission> + Send>>;
}

enum Commande {
    Envoyer {
        texte: String,
        reponse: oneshot::Sender<Result<FinDeTour, ErreurAgent>>,
    },
    Annuler,
    Fermer,
}

type TourReponse = oneshot::Sender<Result<FinDeTour, ErreurAgent>>;
type Pret = oneshot::Sender<Result<InfoAgent, ErreurAgent>>;

/// Une session ouverte avec un agent. Fermer la session, ou la lâcher, arrête l'agent.
pub struct Session {
    commandes: mpsc::UnboundedSender<Commande>,
    info: InfoAgent,
    tache: Option<JoinHandle<()>>,
    stderr: Arc<Mutex<VecDeque<String>>>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

/// Un agent qui meurt à l'ouverture peut être vu avant que sa sortie d'erreur ne soit lue :
/// on lui laisse un court instant (500 ms au plus) pour qu'elle arrive.
async fn stderr_apres_sortie(tampon: &Mutex<VecDeque<String>>) -> String {
    for _ in 0..25 {
        let texte = texte_stderr(tampon);
        if !texte.is_empty() {
            return texte;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    texte_stderr(tampon)
}

fn texte_stderr(tampon: &Mutex<VecDeque<String>>) -> String {
    let t = tampon.lock().unwrap_or_else(|e| e.into_inner());
    t.iter().cloned().collect::<Vec<_>>().join("\n")
}

#[derive(Clone)]
struct InfoOutil {
    titre: String,
    genre: GenreAction,
    chemins: Vec<PathBuf>,
}

impl Session {
    /// Lance l'agent, négocie le protocole v1, ouvre la session sur `dossier` et force le mode `default`.
    ///
    /// # Errors
    /// [`ErreurAgent`] si l'agent ne se lance pas, refuse le protocole, demande une connexion, ou ne
    /// répond pas en 30 s.
    pub async fn ouvrir(
        cmd: CommandeAgent,
        dossier: &Path,
        mcp: Vec<ServeurMcp>,
        ecouteur: Arc<dyn Ecouteur>,
    ) -> Result<Session, ErreurAgent> {
        let dossier = dunce::canonicalize(dossier).map_err(|e| ErreurAgent::Dossier {
            chemin: dossier.display().to_string(),
            detail: e.to_string(),
        })?;

        let stderr: Arc<Mutex<VecDeque<String>>> = Arc::default();
        let tampon = stderr.clone();
        let config = AcpAgentConfig::new(&cmd.programme)
            .args(cmd.args.clone())
            .envs(cmd.env.clone());
        let agent = AcpAgent::new(config).with_debug(move |ligne, sens| {
            if sens == LineDirection::Stderr {
                let mut t = tampon.lock().unwrap_or_else(|e| e.into_inner());
                if t.len() >= LIGNES_STDERR {
                    t.pop_front();
                }
                t.push_back(ligne.to_string());
            }
        });

        let (tx, rx) = mpsc::unbounded_channel();
        let (pret_tx, pret_rx) = oneshot::channel();
        let tache = tokio::spawn(boucle(
            agent,
            dossier,
            mcp,
            ecouteur,
            rx,
            pret_tx,
            stderr.clone(),
            cmd.programme.display().to_string(),
        ));
        // Dès ici, lâcher `session` (y compris sur une erreur) abat la tâche, donc l'agent.
        let mut session = Session {
            commandes: tx,
            info: InfoAgent {
                nom: String::new(),
                version: String::new(),
                protocole: 1,
            },
            tache: Some(tache),
            stderr,
        };
        match tokio::time::timeout(DELAI_OUVERTURE, pret_rx).await {
            Err(_) => Err(ErreurAgent::Delai {
                secondes: DELAI_OUVERTURE.as_secs(),
                stderr: texte_stderr(&session.stderr),
            }),
            Ok(Err(_)) => Err(ErreurAgent::AgentArrete {
                stderr: stderr_apres_sortie(&session.stderr).await,
            }),
            Ok(Ok(Err(ErreurAgent::AgentArrete { stderr }))) if stderr.is_empty() => {
                Err(ErreurAgent::AgentArrete {
                    stderr: stderr_apres_sortie(&session.stderr).await,
                })
            }
            Ok(Ok(Err(e))) => Err(e),
            Ok(Ok(Ok(info))) => {
                session.info = info;
                Ok(session)
            }
        }
    }

    /// Ce que l'agent dit de lui.
    pub fn info(&self) -> &InfoAgent {
        &self.info
    }

    /// Envoie un message et attend la fin du tour. Les événements arrivent par l'[`Ecouteur`] pendant ce
    /// temps.
    ///
    /// # Errors
    /// [`ErreurAgent::AgentArrete`] si l'agent meurt pendant le tour, [`ErreurAgent::Agent`] s'il répond
    /// par une erreur.
    pub async fn envoyer(&self, texte: &str) -> Result<FinDeTour, ErreurAgent> {
        let (reponse, attente) = oneshot::channel();
        self.commandes
            .send(Commande::Envoyer {
                texte: texte.to_string(),
                reponse,
            })
            .map_err(|_| self.arret())?;
        attente.await.unwrap_or_else(|_| Err(self.arret()))
    }

    /// Demande à l'agent d'arrêter le tour en cours (`session/cancel`). [`Session::envoyer`] se termine
    /// alors avec [`FinDeTour::Annule`]. Sans effet s'il n'y a pas de tour.
    ///
    /// # Errors
    /// [`ErreurAgent::Fermee`] si la session est déjà arrêtée.
    pub async fn annuler(&self) -> Result<(), ErreurAgent> {
        self.commandes
            .send(Commande::Annuler)
            .map_err(|_| ErreurAgent::Fermee)
    }

    /// Arrête l'agent proprement (fin de l'entrée, puis signal), et le tue s'il traîne.
    pub async fn fermer(mut self) {
        let _ = self.commandes.send(Commande::Fermer);
        if let Some(mut tache) = self.tache.take() {
            if tokio::time::timeout(DELAI_FERMETURE * 2, &mut tache)
                .await
                .is_err()
            {
                tache.abort();
                let _ = tache.await;
            }
        }
    }

    fn arret(&self) -> ErreurAgent {
        ErreurAgent::AgentArrete {
            stderr: texte_stderr(&self.stderr),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Abattre la tâche lâche la connexion ; la crate ACP tue alors le processus et son groupe.
        if let Some(t) = self.tache.take() {
            t.abort();
        }
    }
}

fn signaler(pret: &Mutex<Option<Pret>>, r: Result<InfoAgent, ErreurAgent>) {
    if let Some(p) = pret.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = p.send(r);
    }
}

#[allow(clippy::too_many_arguments)]
async fn boucle(
    agent: AcpAgent,
    dossier: PathBuf,
    mcp: Vec<ServeurMcp>,
    ecouteur: Arc<dyn Ecouteur>,
    mut commandes: mpsc::UnboundedReceiver<Commande>,
    pret: Pret,
    stderr: Arc<Mutex<VecDeque<String>>>,
    programme: String,
) {
    let pret = Arc::new(Mutex::new(Some(pret)));
    let outils: Arc<Mutex<HashMap<String, InfoOutil>>> = Arc::default();
    let (annulation_tx, _) = watch::channel(0u64);
    let annulation_tx = Arc::new(annulation_tx);
    let signalee = Arc::new(AtomicBool::new(false));
    let ferme = Arc::new(AtomicBool::new(false));
    // Le tour en cours : si la connexion tombe, c'est la fin de cette fonction qui lui répond, après avoir
    // prévenu l'écouteur (sinon l'appelant verrait l'échec avant l'événement).
    let tour_en_cours: Arc<Mutex<Option<TourReponse>>> = Arc::default();

    let resultat = {
        let (ec_notif, outils_notif) = (ecouteur.clone(), outils.clone());
        let (ec_perm, outils_perm, annul_perm) =
            (ecouteur.clone(), outils.clone(), annulation_tx.clone());
        let (pret, stderr, signalee, ferme, annulation_tx) = (
            pret.clone(),
            stderr.clone(),
            signalee.clone(),
            ferme.clone(),
            annulation_tx.clone(),
        );
        let ec_main = ecouteur.clone();
        let tour_slot = tour_en_cours.clone();

        agent_client_protocol::Client
            .v1()
            .name("champ-libre")
            .on_receive_notification(
                async move |n: SessionNotification, _cx| {
                    suivre_outil(&outils_notif, &n.update);
                    if let Some(e) = traduction::evenement(&n.update) {
                        ec_notif.evenement(e);
                    }
                    Ok(())
                },
                agent_client_protocol::on_receive_notification!(),
            )
            .on_receive_request(
                async move |req: RequestPermissionRequest, responder, cx| {
                    let id = req.tool_call.tool_call_id.0.to_string();
                    let f = &req.tool_call.fields;
                    let connu = outils_perm.lock().unwrap_or_else(|e| e.into_inner()).get(&id).cloned();
                    let chemins = match f.locations.as_deref() {
                        Some(l) if !l.is_empty() => traduction::chemins(l),
                        _ => connu.as_ref().map(|c| c.chemins.clone()).unwrap_or_default(),
                    };
                    let titre = f
                        .title
                        .clone()
                        .or_else(|| connu.as_ref().map(|c| c.titre.clone()))
                        .unwrap_or_default();
                    let genre = match f.kind {
                        Some(k) => traduction::genre(Some(k)),
                        None => connu.map_or(GenreAction::Autre, |c| c.genre),
                    };
                    let demande = DemandePermission {
                        id_outil: id,
                        titre,
                        genre,
                        chemins,
                        options: req
                            .options
                            .iter()
                            .map(|o| OptionPermission {
                                id: o.option_id.0.to_string(),
                                libelle: o.name.clone(),
                                genre: traduction::genre_option(o.kind),
                            })
                            .collect(),
                    };
                    let options = req.options.clone();
                    let ecouteur = ec_perm.clone();
                    let mut annulation = annul_perm.subscribe();
                    // La réponse peut attendre la personne : on ne bloque pas la boucle de messages.
                    cx.spawn(async move {
                        let choix = tokio::select! {
                            c = ecouteur.permission(demande) => c,
                            _ = annulation.changed() => ChoixPermission::Annule,
                        };
                        let sortie = match choisir(&options, &choix) {
                            Some(id) => RequestPermissionOutcome::Selected(
                                SelectedPermissionOutcome::new(id),
                            ),
                            None => RequestPermissionOutcome::Cancelled,
                        };
                        responder.respond(RequestPermissionResponse::new(sortie))
                    })?;
                    Ok(())
                },
                agent_client_protocol::on_receive_request!(),
            )
            .connect_with(agent, move |cx: ConnectionTo<Agent>| async move {
                let (session_id, info) =
                    match ouvrir_session(&cx, &dossier, &mcp, &ec_main, &signalee, &pret).await {
                        Ok(v) => v,
                        Err(e) => {
                            signaler(&pret, Err(e));
                            return Ok(());
                        }
                    };
                signaler(&pret, Ok(info));

                while let Some(c) = commandes.recv().await {
                    match c {
                        Commande::Fermer => break,
                        Commande::Annuler => {
                            let _ = cx.send_notification(CancelNotification::new(session_id.clone()));
                        }
                        Commande::Envoyer { texte, reponse } => {
                            *tour_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(reponse);
                            let tour = cx
                                .send_request(PromptRequest::new(
                                    session_id.clone(),
                                    vec![ContentBlock::Text(TextContent::new(texte))],
                                ))
                                .block_task();
                            tokio::pin!(tour);
                            let r = loop {
                                tokio::select! {
                                    r = &mut tour => break Some(r),
                                    c = commandes.recv() => match c {
                                        Some(Commande::Annuler) => {
                                            // Les permissions en attente reçoivent `cancelled`.
                                            annulation_tx.send_modify(|n| *n += 1);
                                            let _ = cx.send_notification(CancelNotification::new(session_id.clone()));
                                        }
                                        Some(Commande::Envoyer { reponse, .. }) => {
                                            let _ = reponse.send(Err(ErreurAgent::Agent {
                                                message: "un tour est déjà en cours".into(),
                                                stderr: String::new(),
                                            }));
                                        }
                                        Some(Commande::Fermer) | None => {
                                            ferme.store(true, Ordering::SeqCst);
                                            let _ = cx.send_notification(CancelNotification::new(session_id.clone()));
                                            break None;
                                        }
                                    },
                                }
                            };
                            let reponse = tour_slot.lock().unwrap_or_else(|e| e.into_inner()).take();
                            let Some(r) = r else {
                                if let Some(p) = reponse {
                                    let _ = p.send(Err(ErreurAgent::Fermee));
                                }
                                break;
                            };
                            let r = match r {
                                Ok(p) => Ok(traduction::fin_de_tour(p.stop_reason)),
                                Err(e) => {
                                    let err = erreur_acp(&e, &stderr);
                                    if matches!(err, ErreurAgent::AgentArrete { .. }) {
                                        signalee.store(true, Ordering::SeqCst);
                                        ec_main.evenement(EvenementAgent::Erreur { message: err.to_string() });
                                    }
                                    Err(err)
                                }
                            };
                            let fin = r.is_err();
                            if let Some(p) = reponse {
                                let _ = p.send(r);
                            }
                            if fin && signalee.load(Ordering::SeqCst) {
                                break;
                            }
                        }
                    }
                }
                Ok(())
            })
            .await
    };

    if let Err(e) = resultat {
        let err = if signalee.load(Ordering::SeqCst) || ferme.load(Ordering::SeqCst) {
            None
        } else if agent_parti(&e) {
            Some(ErreurAgent::AgentArrete {
                stderr: diagnostic(&e, &stderr),
            })
        } else {
            Some(ErreurAgent::Lancement {
                programme,
                detail: e.message.clone(),
            })
        };
        if let Some(err) = err {
            // Si l'ouverture n'est pas finie, c'est elle qui reçoit l'erreur ; sinon l'écouteur.
            let ouverture_en_cours = pret.lock().unwrap_or_else(|e| e.into_inner()).is_some();
            if ouverture_en_cours {
                signaler(&pret, Err(err));
            } else {
                ecouteur.evenement(EvenementAgent::Erreur {
                    message: err.to_string(),
                });
                let en_cours = tour_en_cours
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take();
                if let Some(p) = en_cours {
                    let _ = p.send(Err(err));
                }
            }
        }
    }
}

/// `initialize`, `session/new`, puis mode `default`.
async fn ouvrir_session(
    cx: &ConnectionTo<Agent>,
    dossier: &Path,
    mcp: &[ServeurMcp],
    ecouteur: &Arc<dyn Ecouteur>,
    signalee: &AtomicBool,
    pret: &Mutex<Option<Pret>>,
) -> Result<(agent_client_protocol::v1::schema::SessionId, InfoAgent), ErreurAgent> {
    let _ = pret;
    let init = cx
        .send_request(InitializeRequest::new(ProtocolVersion::V1))
        .block_task()
        .await
        .map_err(|e| ouverture_echouee(&e, false))?;
    if init.protocol_version != ProtocolVersion::V1 {
        return Err(ErreurAgent::ProtocoleRefuse {
            version: version_numerique(init.protocol_version),
        });
    }
    let (nom, version) = init.agent_info.map_or_else(
        || ("agent inconnu".to_string(), String::new()),
        |i| (i.name, i.version),
    );
    let a_auth = !init.auth_methods.is_empty();

    let serveurs = mcp
        .iter()
        .map(|s| {
            McpServer::Stdio(
                McpServerStdio::new(s.nom.clone(), s.programme.clone())
                    .args(s.args.clone())
                    .env(
                        s.env
                            .iter()
                            .map(|(k, v)| EnvVariable::new(k.clone(), v.clone()))
                            .collect(),
                    ),
            )
        })
        .collect::<Vec<_>>();
    let s = cx
        .send_request(NewSessionRequest::new(dossier.to_path_buf()).mcp_servers(serveurs))
        .block_task()
        .await
        .map_err(|e| ouverture_echouee(&e, a_auth))?;

    // Règle E2 : la session hérite sinon du mode de la personne (`auto`) et ne demande plus rien.
    if let Some(m) = &s.modes {
        let actuel = m.current_mode_id.0.to_string();
        let defaut_permis = m.available_modes.iter().any(|x| &*x.id.0 == "default");
        if actuel != "default" && defaut_permis {
            cx.send_request(SetSessionModeRequest::new(s.session_id.clone(), "default"))
                .block_task()
                .await
                .map_err(|e| ouverture_echouee(&e, false))?;
            ecouteur.evenement(EvenementAgent::ModeForce { de: actuel });
        }
    }
    let _ = signalee;
    Ok((
        s.session_id,
        InfoAgent {
            nom,
            version,
            protocole: 1,
        },
    ))
}

/// Vrai si l'erreur dit que l'agent n'est plus là (connexion coupée, ou processus sorti).
fn agent_parti(e: &agent_client_protocol::Error) -> bool {
    is_connection_terminated(e) || is_incoming_transport_closed(e) || detail_sortie(e).is_some()
}

/// « Process exited with exit status: 3: <stderr> » : ce que la crate ACP joint à l'erreur de connexion.
fn detail_sortie(e: &agent_client_protocol::Error) -> Option<String> {
    match &e.data {
        Some(serde_json::Value::String(s)) if s.starts_with("Process exited") => {
            Some(s.trim_end().to_string())
        }
        _ => None,
    }
}

/// Le texte de diagnostic d'un agent parti : la sortie d'erreur, ou à défaut ce que dit la crate ACP.
fn diagnostic(e: &agent_client_protocol::Error, tampon: &Mutex<VecDeque<String>>) -> String {
    let propre = texte_stderr(tampon);
    match detail_sortie(e) {
        Some(d) if !propre.contains(d.rsplit(": ").next().unwrap_or("")) || propre.is_empty() => d,
        _ => propre,
    }
}

fn version_numerique(v: ProtocolVersion) -> u16 {
    serde_json::to_value(v)
        .ok()
        .and_then(|n| n.as_u64())
        .and_then(|n| u16::try_from(n).ok())
        .unwrap_or(0)
}

fn ouverture_echouee(e: &agent_client_protocol::Error, a_auth: bool) -> ErreurAgent {
    if e.code == agent_client_protocol::ErrorCode::AUTH_REQUIRED
        || (a_auth && !is_connection_terminated(e))
    {
        return ErreurAgent::AuthRequise;
    }
    if is_connection_terminated(e) || is_incoming_transport_closed(e) {
        // la boucle complète le message avec stderr
        return ErreurAgent::AgentArrete {
            stderr: String::new(),
        };
    }
    ErreurAgent::Agent {
        message: e.message.clone(),
        stderr: String::new(),
    }
}

fn erreur_acp(e: &agent_client_protocol::Error, tampon: &Mutex<VecDeque<String>>) -> ErreurAgent {
    let stderr = texte_stderr(tampon);
    if agent_parti(e) {
        ErreurAgent::AgentArrete {
            stderr: diagnostic(e, tampon),
        }
    } else {
        ErreurAgent::Agent {
            message: e.message.clone(),
            stderr,
        }
    }
}

/// Garde la trace des outils vus, pour compléter les demandes de permission.
fn suivre_outil(table: &Mutex<HashMap<String, InfoOutil>>, u: &SessionUpdate) {
    let mut t = table.lock().unwrap_or_else(|e| e.into_inner());
    match u {
        SessionUpdate::ToolCall(c) => {
            t.insert(
                c.tool_call_id.0.to_string(),
                InfoOutil {
                    titre: c.title.clone(),
                    genre: traduction::genre(Some(c.kind)),
                    chemins: traduction::chemins(&c.locations),
                },
            );
        }
        SessionUpdate::ToolCallUpdate(c) => {
            if let Some(i) = t.get_mut(&*c.tool_call_id.0) {
                if let Some(titre) = &c.fields.title {
                    i.titre.clone_from(titre);
                }
                if let Some(k) = c.fields.kind {
                    i.genre = traduction::genre(Some(k));
                }
                if let Some(l) = c.fields.locations.as_deref() {
                    i.chemins = traduction::chemins(l);
                }
            }
        }
        _ => {}
    }
}

/// Choisit l'option ACP qui correspond au choix de l'écouteur. `None` = annuler.
fn choisir(
    options: &[agent_client_protocol::v1::schema::PermissionOption],
    choix: &ChoixPermission,
) -> Option<agent_client_protocol::v1::schema::PermissionOptionId> {
    let trouver = |une: PermissionOptionKind, autre: PermissionOptionKind| {
        options
            .iter()
            .find(|o| o.kind == une)
            .or_else(|| options.iter().find(|o| o.kind == autre))
            .map(|o| o.option_id.clone())
    };
    match choix {
        ChoixPermission::Option(id) => options
            .iter()
            .find(|o| &*o.option_id.0 == id.as_str())
            .map(|o| o.option_id.clone()),
        ChoixPermission::Autoriser => trouver(
            PermissionOptionKind::AllowOnce,
            PermissionOptionKind::AllowAlways,
        ),
        ChoixPermission::Refuser => trouver(
            PermissionOptionKind::RejectOnce,
            PermissionOptionKind::RejectAlways,
        ),
        ChoixPermission::Annule => None,
    }
}
