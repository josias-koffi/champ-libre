//! Le serveur MCP (stdio), lancé par l'agent avec `champ mcp`.
//!
//! JSON-RPC 2.0, un message par ligne. Chaque appel d'outil est relayé au cœur par la socket du
//! [`crate::relais`]. Pas de SDK : le protocole utile tient en quelques méthodes.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use serde_json::{json, Value};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::TcpStream;
use tokio::sync::{oneshot, Mutex};

use crate::outils::{definitions, AppelOutil};

const VERSION_PAR_DEFAUT: &str = "2025-06-18";
const VERSIONS_CONNUES: [&str; 3] = ["2024-11-05", "2025-03-26", "2025-06-18"];
const COEUR_MUET: &str =
    "Champ Libre ne répond plus. Dis-le à la personne : l'appel n'a pas abouti.";

type Attente = oneshot::Sender<Result<String, String>>;

/// Connexion vers le cœur : les appels en cours attendent leur réponse par `id`.
struct Coeur {
    ecriture: Mutex<OwnedWriteHalf>,
    // `None` une fois la socket fermée.
    attentes: std::sync::Mutex<Option<HashMap<u64, Attente>>>,
    prochain: std::sync::atomic::AtomicU64,
}

impl Coeur {
    async fn connecter(port: u16, jeton: &str) -> io::Result<Arc<Coeur>> {
        let sock = TcpStream::connect(("127.0.0.1", port)).await.map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("Champ Libre est injoignable sur le port {port} : {e}"),
            )
        })?;
        let (lecture, mut ecriture) = sock.into_split();
        ecriture
            .write_all(format!("{}\n", json!({"jeton": jeton})).as_bytes())
            .await?;
        let coeur = Arc::new(Coeur {
            ecriture: Mutex::new(ecriture),
            attentes: std::sync::Mutex::new(Some(HashMap::new())),
            prochain: std::sync::atomic::AtomicU64::new(1),
        });
        tokio::spawn(coeur.clone().lire(BufReader::new(lecture)));
        Ok(coeur)
    }

    fn attentes(&self) -> std::sync::MutexGuard<'_, Option<HashMap<u64, Attente>>> {
        self.attentes.lock().unwrap_or_else(|e| e.into_inner())
    }

    async fn lire(self: Arc<Self>, lecture: BufReader<tokio::net::tcp::OwnedReadHalf>) {
        let mut lignes = lecture.lines();
        while let Ok(Some(ligne)) = lignes.next_line().await {
            let Ok(v) = serde_json::from_str::<Value>(&ligne) else {
                continue;
            };
            let Some(id) = v.get("id").and_then(Value::as_u64) else {
                continue;
            };
            let reponse = match (
                v.get("texte").and_then(Value::as_str),
                v.get("erreur").and_then(Value::as_str),
            ) {
                (Some(t), _) => Ok(t.to_string()),
                (None, Some(e)) => Err(e.to_string()),
                _ => Err("Réponse incompréhensible du cœur.".to_string()),
            };
            let attente = self.attentes().as_mut().and_then(|m| m.remove(&id));
            if let Some(a) = attente {
                let _ = a.send(reponse);
            }
        }
        // Socket fermée : tous les appels en cours échouent (leurs émetteurs sont abandonnés).
        self.attentes().take();
    }

    async fn appeler(&self, outil: &str, arguments: Value) -> Result<String, String> {
        let id = self
            .prochain
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        match self.attentes().as_mut() {
            Some(m) => m.insert(id, tx),
            None => return Err(COEUR_MUET.into()),
        };
        let ligne = format!(
            "{}\n",
            json!({"id": id, "outil": outil, "arguments": arguments})
        );
        let ecrit = self.ecriture.lock().await.write_all(ligne.as_bytes()).await;
        if ecrit.is_err() {
            if let Some(m) = self.attentes().as_mut() {
                m.remove(&id);
            }
            return Err(COEUR_MUET.into());
        }
        rx.await.map_err(|_| COEUR_MUET.to_string())?
    }
}

/// Lance le serveur sur stdin/stdout, avec `CHAMP_PORT` et `CHAMP_JETON` pris dans l'environnement.
pub async fn servir_stdio_depuis_env() -> io::Result<()> {
    let manque = |nom: &str| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("La variable d'environnement {nom} est absente : `champ mcp` doit être lancé par Champ Libre."),
        )
    };
    let port = std::env::var("CHAMP_PORT").map_err(|_| manque("CHAMP_PORT"))?;
    let port: u16 = port.trim().parse().map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("CHAMP_PORT n'est pas un port valide : « {port} »."),
        )
    })?;
    let jeton = std::env::var("CHAMP_JETON").map_err(|_| manque("CHAMP_JETON"))?;
    servir(
        BufReader::new(tokio::io::stdin()),
        tokio::io::stdout(),
        port,
        &jeton,
    )
    .await
}

/// Sert le protocole MCP sur `entree`/`sortie` jusqu'à la fin de l'entrée, en relayant les appels
/// d'outils au cœur (`127.0.0.1:port`, avec `jeton`).
pub async fn servir<R, W>(entree: R, sortie: W, port: u16, jeton: &str) -> io::Result<()>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let coeur = Coeur::connecter(port, jeton).await?;
    let sortie = Arc::new(Mutex::new(sortie));
    let mut lignes = entree.lines();
    let mut taches = tokio::task::JoinSet::new();

    while let Some(ligne) = lignes.next_line().await? {
        if ligne.trim().is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(&ligne) else {
            ecrire(&sortie, erreur(Value::Null, -32700, "Ligne JSON invalide.")).await?;
            continue;
        };
        let methode = req.get("method").and_then(Value::as_str).unwrap_or("");
        // Sans `id` : notification (ou réponse d'un client), jamais de réponse.
        let Some(id) = req.get("id").cloned() else {
            continue;
        };
        if methode.is_empty() {
            continue; // réponse du client à une requête : rien à en faire
        }

        if methode == "tools/call" {
            let params = req.get("params").cloned().unwrap_or(Value::Null);
            let (coeur, sortie) = (coeur.clone(), sortie.clone());
            taches.spawn(async move {
                let resultat = appeler_outil(&coeur, &params).await;
                let _ = ecrire(
                    &sortie,
                    json!({"jsonrpc": "2.0", "id": id, "result": resultat}),
                )
                .await;
            });
            continue;
        }

        let message = match methode {
            "initialize" => {
                let demandee = req["params"]["protocolVersion"].as_str().unwrap_or("");
                let version = if VERSIONS_CONNUES.contains(&demandee) {
                    demandee
                } else {
                    VERSION_PAR_DEFAUT
                };
                json!({"jsonrpc": "2.0", "id": id, "result": {
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "champ", "version": env!("CARGO_PKG_VERSION")}
                }})
            }
            "tools/list" => json!({"jsonrpc": "2.0", "id": id, "result": {"tools": definitions()}}),
            "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
            m => erreur(id, -32601, &format!("Méthode inconnue : {m}")),
        };
        ecrire(&sortie, message).await?;
    }

    // Entrée fermée : on laisse finir les appels en cours avant de rendre la main.
    while taches.join_next().await.is_some() {}
    Ok(())
}

async fn appeler_outil(coeur: &Coeur, params: &Value) -> Value {
    let nom = params.get("name").and_then(Value::as_str).unwrap_or("");
    let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);
    // Les arguments invalides ne partent jamais au cœur : l'agent se corrige.
    let appel = match AppelOutil::decoder(nom, &arguments) {
        Ok(a) => a,
        Err(e) => return resultat(Err(e)),
    };
    resultat(coeur.appeler(appel.nom(), appel.arguments()).await)
}

fn resultat(r: Result<String, String>) -> Value {
    match r {
        Ok(t) => json!({"content": [{"type": "text", "text": t}]}),
        Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
    }
}

fn erreur(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

async fn ecrire<W: AsyncWrite + Unpin>(sortie: &Mutex<W>, message: Value) -> io::Result<()> {
    let mut s = sortie.lock().await;
    s.write_all(format!("{message}\n").as_bytes()).await?;
    s.flush().await
}
