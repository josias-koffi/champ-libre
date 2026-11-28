//! Le relais, côté cœur : une socket TCP sur `127.0.0.1` protégée par un jeton propre à la session.
//!
//! Protocole, un JSON par ligne :
//! - première ligne du client : `{"jeton": "..."}` (sinon la connexion est fermée) ;
//! - ensuite `{"id": n, "outil": "...", "arguments": {...}}` ;
//! - réponse `{"id": n, "texte": "..."}` ou `{"id": n, "erreur": "..."}`.
//!
//! Plusieurs appels peuvent être en cours sur une connexion : les réponses partent dans l'ordre où
//! elles sont prêtes, avec leur `id`. Aucun délai d'expiration : `proposer_plan` attend la personne.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};

use crate::outils::AppelOutil;

/// Futur boxé rendu par un gestionnaire : le texte pour l'agent, ou une erreur (renvoyée en `isError`).
pub type Reponse = Pin<Box<dyn Future<Output = Result<String, String>> + Send>>;

/// Ce que le cœur fait d'un appel d'outil.
pub type Gestionnaire = Arc<dyn Fn(AppelOutil) -> Reponse + Send + Sync>;

/// Le relais ouvert côté cœur. Il s'arrête quand on l'abandonne ou qu'on appelle [`Relais::fermer`].
pub struct Relais {
    port: u16,
    jeton: String,
    // Abandonner l'émetteur réveille toutes les tâches, qui s'arrêtent.
    _arret: watch::Sender<()>,
}

impl Relais {
    /// Écoute sur `127.0.0.1` (port libre) et génère le jeton de la session.
    pub async fn ouvrir(gestionnaire: Gestionnaire) -> io::Result<Relais> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let jeton = nouveau_jeton()?;
        let (arret, rx) = watch::channel(());
        tokio::spawn(accepter(listener, jeton.clone(), gestionnaire, rx));
        Ok(Relais {
            port,
            jeton,
            _arret: arret,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn jeton(&self) -> &str {
        &self.jeton
    }

    /// Les variables d'environnement à donner à `champ mcp`.
    pub fn variables_env(&self) -> Vec<(String, String)> {
        vec![
            ("CHAMP_PORT".into(), self.port.to_string()),
            ("CHAMP_JETON".into(), self.jeton.clone()),
        ]
    }

    /// Arrête le relais et ferme les connexions ouvertes.
    pub fn fermer(self) {}
}

fn nouveau_jeton() -> io::Result<String> {
    let mut octets = [0u8; 32];
    getrandom::fill(&mut octets)
        .map_err(|e| io::Error::other(format!("jeton aléatoire impossible : {e}")))?;
    Ok(octets.iter().map(|o| format!("{o:02x}")).collect())
}

/// Comparaison en temps constant (pas de sortie anticipée selon le contenu).
fn egaux(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= usize::from(a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0));
    }
    diff == 0
}

async fn accepter(
    listener: TcpListener,
    jeton: String,
    gestionnaire: Gestionnaire,
    mut arret: watch::Receiver<()>,
) {
    loop {
        tokio::select! {
            _ = arret.changed() => break,
            accepte = listener.accept() => {
                let Ok((sock, _)) = accepte else { continue };
                tokio::spawn(connexion(sock, jeton.clone(), gestionnaire.clone(), arret.clone()));
            }
        }
    }
}

async fn connexion(
    sock: TcpStream,
    jeton: String,
    gestionnaire: Gestionnaire,
    mut arret: watch::Receiver<()>,
) {
    let (lecture, mut ecriture) = sock.into_split();
    let mut lignes = BufReader::new(lecture).lines();

    // Première ligne : le jeton.
    let premiere = tokio::select! {
        _ = arret.changed() => return,
        l = lignes.next_line() => l,
    };
    let Ok(Some(premiere)) = premiere else { return };
    let recu = serde_json::from_str::<Value>(&premiere)
        .ok()
        .and_then(|v| v.get("jeton").and_then(Value::as_str).map(str::to_owned));
    if !recu.is_some_and(|r| egaux(r.as_bytes(), jeton.as_bytes())) {
        return; // la connexion se ferme en quittant
    }

    // Un seul écrivain : les réponses passent par un canal.
    let (envoi, mut reception) = mpsc::unbounded_channel::<Value>();
    let ecrivain = tokio::spawn(async move {
        while let Some(v) = reception.recv().await {
            if ecriture
                .write_all(format!("{v}\n").as_bytes())
                .await
                .is_err()
            {
                break;
            }
        }
    });

    let mut appels = tokio::task::JoinSet::new();
    loop {
        let ligne = tokio::select! {
            _ = arret.changed() => break,
            l = lignes.next_line() => l,
        };
        let Ok(Some(ligne)) = ligne else { break };
        if ligne.trim().is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(&ligne) else {
            let _ = envoi.send(
                json!({"id": null, "erreur": "Requête illisible : une ligne JSON est attendue."}),
            );
            continue;
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let appel = AppelOutil::decoder(
            req.get("outil").and_then(Value::as_str).unwrap_or(""),
            req.get("arguments").unwrap_or(&Value::Null),
        );
        match appel {
            Err(e) => {
                let _ = envoi.send(json!({"id": id, "erreur": e}));
            }
            Ok(appel) => {
                let futur = gestionnaire(appel);
                let envoi = envoi.clone();
                appels.spawn(async move {
                    let rep = match futur.await {
                        Ok(texte) => json!({"id": id, "texte": texte}),
                        Err(e) => json!({"id": id, "erreur": e}),
                    };
                    let _ = envoi.send(rep);
                });
            }
        }
    }
    // Fin de connexion ou arrêt : les appels en attente sont abandonnés, la socket se ferme.
    appels.abort_all();
    ecrivain.abort();
}
