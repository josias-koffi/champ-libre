//! Essai E2 : le cœur Rust pilote un agent ACP (Claude Code via `claude-agent-acp`, ou le faux agent).
//!
//! Ce que l'essai montre :
//! - lancer l'agent, `initialize`, `session/new` avec le dossier du projet et le serveur MCP Champ ;
//! - recevoir le flux (`session/update`) : texte, appels d'outils ;
//! - décider les `session/request_permission` avec la politique d'autonomie ;
//! - servir un outil Champ (`proposer_plan`) : l'agent l'appelle par MCP, le serveur MCP relaie au cœur
//!   par une socket locale protégée par un jeton, le cœur montre la carte et renvoie la réponse.
//!
//! Usage :
//!   e2-agent --projet <dossier> [--autonomie demande|propose|autonome] [--reponse oui|non] \
//!            --agent "<commande>" "<message>"
//!   e2-agent mcp      (lancé par l'agent : serveur MCP en stdio, relais vers le cœur)

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    ContentBlock, EnvVariable, InitializeRequest, McpServer, McpServerStdio, NewSessionRequest,
    PermissionOptionKind, PromptRequest, SetSessionModeRequest, RequestPermissionOutcome, RequestPermissionRequest,
    RequestPermissionResponse, SelectedPermissionOutcome, SessionNotification, SessionUpdate,
    TextContent, ToolKind,
};
use agent_client_protocol::{AcpAgent, Agent};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

// ---------------------------------------------------------------- politique d'autonomie

#[derive(Clone, Copy, Debug, PartialEq)]
enum Autonomie {
    /// Tout est demandé à la personne.
    Demande,
    /// Par défaut : lire et écrire dans le projet passe seul, le reste est demandé.
    Propose,
    /// Tout ce qui reste dans le projet passe seul, y compris les commandes ; sortir du projet est demandé.
    Autonome,
}

#[derive(Debug, PartialEq)]
enum Decision {
    Accepter,
    Demander,
}

/// Décide une demande de permission. Pur, donc testable.
fn decider(autonomie: Autonomie, projet: &Path, kind: Option<ToolKind>, chemins: &[PathBuf]) -> Decision {
    let dans_projet = chemins.iter().all(|c| dedans(projet, c));
    if autonomie == Autonomie::Demande || !dans_projet {
        return Decision::Demander;
    }
    match (autonomie, kind) {
        (_, Some(ToolKind::Read | ToolKind::Search | ToolKind::Think | ToolKind::Edit)) => Decision::Accepter,
        (Autonomie::Autonome, Some(ToolKind::Execute | ToolKind::Move | ToolKind::Delete)) => Decision::Accepter,
        _ => Decision::Demander,
    }
}

fn dedans(projet: &Path, chemin: &Path) -> bool {
    let abs = if chemin.is_absolute() { chemin.to_path_buf() } else { projet.join(chemin) };
    // normalisation lexicale (le fichier peut ne pas exister encore)
    let mut n = PathBuf::new();
    for c in abs.components() {
        match c {
            std::path::Component::ParentDir => {
                n.pop();
            }
            std::path::Component::CurDir => {}
            c => n.push(c),
        }
    }
    n.starts_with(projet)
}

// ---------------------------------------------------------------- cœur : socket des outils Champ

/// La socket locale où le serveur MCP relaie les appels d'outils. Renvoie (port, jeton).
async fn ouvrir_socket_outils(reponse: bool, t0: Instant) -> std::io::Result<(u16, String)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let jeton = format!(
        "{:x}{:x}",
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(),
        std::process::id()
    );
    let attendu = jeton.clone();
    tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let attendu = attendu.clone();
            tokio::spawn(async move {
                let (r, mut w) = sock.into_split();
                let mut lignes = BufReader::new(r).lines();
                while let Ok(Some(l)) = lignes.next_line().await {
                    let v: Value = serde_json::from_str(&l).unwrap_or(Value::Null);
                    let sortie = if v["jeton"] != attendu.as_str() {
                        log(t0, "outil", "appel refusé : jeton invalide");
                        json!({"erreur": "jeton invalide"})
                    } else {
                        outil_champ(&v["outil"], &v["args"], reponse, t0)
                    };
                    let _ = w.write_all(format!("{sortie}\n").as_bytes()).await;
                }
            });
        }
    });
    Ok((port, jeton))
}

/// Ici l'interface afficherait la carte. L'essai l'imprime et répond à la place de la personne.
fn outil_champ(outil: &Value, args: &Value, reponse: bool, t0: Instant) -> Value {
    match outil.as_str() {
        Some("proposer_plan") => {
            let titre = args["titre"].as_str().unwrap_or("Plan");
            log(t0, "carte", &format!("plan « {titre} »"));
            if let Some(etapes) = args["etapes"].as_array() {
                for e in etapes {
                    log(t0, "carte", &format!("  ☐ {}", e.as_str().unwrap_or("?")));
                }
            }
            let r = if reponse { "La personne valide le plan." } else { "La personne refuse : fais autrement." };
            log(t0, "carte", &format!("→ {r}"));
            json!({"texte": r})
        }
        o => json!({"erreur": format!("outil inconnu : {o:?}")}),
    }
}

// ---------------------------------------------------------------- serveur MCP (stdio), lancé par l'agent

const OUTILS: &str = r#"[{"name":"proposer_plan","description":"Montre à la personne un plan à cocher et attend sa réponse. À appeler avant tout travail long.","inputSchema":{"type":"object","properties":{"titre":{"type":"string"},"etapes":{"type":"array","items":{"type":"string"}}},"required":["titre","etapes"]}}]"#;

async fn serveur_mcp() -> std::io::Result<()> {
    let port = std::env::var("CHAMP_PORT").expect("CHAMP_PORT");
    let jeton = std::env::var("CHAMP_JETON").expect("CHAMP_JETON");
    let coeur = tokio::net::TcpStream::connect(format!("127.0.0.1:{port}")).await?;
    let (cr, mut cw) = coeur.into_split();
    let mut coeur_lignes = BufReader::new(cr).lines();
    let mut entree = BufReader::new(tokio::io::stdin()).lines();
    let mut sortie = tokio::io::stdout();
    while let Some(l) = entree.next_line().await? {
        let req: Value = match serde_json::from_str(&l) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let Some(id) = req.get("id").cloned() else { continue }; // notification
        let resultat = match req["method"].as_str().unwrap_or("") {
            "initialize" => json!({
                "protocolVersion": req["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "champ", "version": "0.0.0"}
            }),
            "tools/list" => json!({"tools": serde_json::from_str::<Value>(OUTILS).unwrap()}),
            "tools/call" => {
                let msg = json!({"jeton": jeton, "outil": req["params"]["name"], "args": req["params"]["arguments"]});
                cw.write_all(format!("{msg}\n").as_bytes()).await?;
                let rep: Value = serde_json::from_str(&coeur_lignes.next_line().await?.unwrap_or_default())
                    .unwrap_or(json!({"erreur": "cœur muet"}));
                match rep["texte"].as_str() {
                    Some(t) => json!({"content": [{"type": "text", "text": t}]}),
                    None => json!({"content": [{"type": "text", "text": rep.to_string()}], "isError": true}),
                }
            }
            "ping" => json!({}),
            m => {
                let err = json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("méthode inconnue {m}")}});
                sortie.write_all(format!("{err}\n").as_bytes()).await?;
                sortie.flush().await?;
                continue;
            }
        };
        let rep = json!({"jsonrpc": "2.0", "id": id, "result": resultat});
        sortie.write_all(format!("{rep}\n").as_bytes()).await?;
        sortie.flush().await?;
    }
    Ok(())
}

// ---------------------------------------------------------------- client ACP

fn log(t0: Instant, quoi: &str, texte: &str) {
    println!("{:>6.2}s [{quoi}] {texte}", t0.elapsed().as_secs_f32());
}

struct Args {
    projet: PathBuf,
    autonomie: Autonomie,
    reponse: bool,
    agent: String,
    message: String,
}

fn lire_args() -> Args {
    let mut a = std::env::args().skip(1);
    let (mut projet, mut autonomie, mut reponse, mut agent, mut message) =
        (None, Autonomie::Propose, true, None, None);
    while let Some(x) = a.next() {
        match x.as_str() {
            "--projet" => projet = a.next().map(PathBuf::from),
            "--autonomie" => {
                autonomie = match a.next().as_deref() {
                    Some("demande") => Autonomie::Demande,
                    Some("autonome") => Autonomie::Autonome,
                    _ => Autonomie::Propose,
                }
            }
            "--reponse" => reponse = a.next().as_deref() != Some("non"),
            "--agent" => agent = a.next(),
            _ => message = Some(x),
        }
    }
    let projet = std::fs::canonicalize(projet.expect("--projet <dossier>")).expect("dossier du projet introuvable");
    Args { projet, autonomie, reponse, agent: agent.expect("--agent \"<commande>\""), message: message.expect("message") }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        return Ok(serveur_mcp().await?);
    }
    let args = Arc::new(lire_args());
    let t0 = Instant::now();
    let (port, jeton) = ouvrir_socket_outils(args.reponse, t0).await?;
    let moi = std::env::current_exe()?;

    let agent = AcpAgent::from_args(shell_words(&args.agent))?;
    log(t0, "cœur", &format!("lance l'agent : {} (autonomie {:?})", args.agent, args.autonomie));

    let a_perm = args.clone();
    agent_client_protocol::Client
        .v1()
        .name("champ-libre-e2")
        .on_receive_notification(
            async move |n: SessionNotification, _cx| {
                match n.update {
                    SessionUpdate::AgentMessageChunk(c) => {
                        if let ContentBlock::Text(t) = c.content {
                            log(t0, "agent", t.text.trim_end())
                        }
                    }
                    SessionUpdate::ToolCall(tc) => log(t0, "outil", &format!("{:?} · {}", tc.kind, tc.title)),
                    SessionUpdate::ToolCallUpdate(u) => {
                        if let Some(s) = u.fields.status {
                            log(t0, "outil", &format!("{} → {s:?}", u.tool_call_id.0))
                        }
                    }
                    SessionUpdate::Plan(p) => log(t0, "plan", &format!("{} étapes", p.entries.len())),
                    _ => {}
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |req: RequestPermissionRequest, responder, _cx| {
                let f = &req.tool_call.fields;
                let chemins: Vec<PathBuf> = f.locations.iter().flatten().map(|l| l.path.clone()).collect();
                let titre = f.title.clone().unwrap_or_default();
                let d = decider(a_perm.autonomie, &a_perm.projet, f.kind, &chemins);
                let accepte = match d {
                    Decision::Accepter => true,
                    // ici l'interface montrerait la carte de permission ; l'essai répond à la place
                    Decision::Demander => a_perm.reponse,
                };
                log(t0, "permission", &format!(
                    "{:?} « {titre} » {:?} → {:?} → {}",
                    f.kind, chemins, d, if accepte { "accepté" } else { "refusé" }
                ));
                let voulu = if accepte { PermissionOptionKind::AllowOnce } else { PermissionOptionKind::RejectOnce };
                let id = req.options.iter().find(|o| o.kind == voulu).map(|o| o.option_id.clone());
                responder.respond(RequestPermissionResponse::new(match id {
                    Some(id) => RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(id)),
                    None => RequestPermissionOutcome::Cancelled,
                }))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(agent, |cx: ConnectionTo<Agent>| async move {
            let init = cx.send_request(InitializeRequest::new(ProtocolVersion::V1)).block_task().await?;
            log(t0, "cœur", &format!(
                "agent prêt : {:?} · protocole {:?} · mcp {:?} · auth {:?}",
                init.agent_info.map(|i| format!("{} {}", i.name, i.version)),
                init.protocol_version,
                init.agent_capabilities.mcp_capabilities,
                init.auth_methods.iter().map(|m| format!("{m:?}")).collect::<Vec<_>>()
            ));
            let mcp = McpServer::Stdio(McpServerStdio::new("champ", moi).args(vec!["mcp".into()]).env(vec![
                EnvVariable::new("CHAMP_PORT", port.to_string()),
                EnvVariable::new("CHAMP_JETON", jeton),
            ]));
            let s = cx
                .send_request(NewSessionRequest::new(args.projet.clone()).mcp_servers(vec![mcp]))
                .block_task()
                .await?;
            log(t0, "cœur", &format!("session {} dans {}", s.session_id.0, args.projet.display()));
            // La session hérite des réglages Claude Code de la personne (mode « auto », autorisations).
            // Champ force le mode « default » : toute action sensible passe alors par request_permission,
            // donc par la politique d'autonomie de Champ.
            if let Some(m) = &s.modes {
                let ids: Vec<&str> = m.available_modes.iter().map(|x| &*x.id.0).collect();
                log(t0, "cœur", &format!("modes {ids:?}, actuel {}", m.current_mode_id.0));
                if &*m.current_mode_id.0 != "default" && ids.contains(&"default") {
                    cx.send_request(SetSessionModeRequest::new(s.session_id.clone(), "default"))
                        .block_task()
                        .await?;
                    log(t0, "cœur", "mode forcé : default");
                }
            }
            log(t0, "toi", &args.message);
            let fin = cx
                .send_request(PromptRequest::new(
                    s.session_id.clone(),
                    vec![ContentBlock::Text(TextContent::new(args.message.clone()))],
                ))
                .block_task()
                .await?;
            log(t0, "cœur", &format!("fin du tour : {:?}", fin.stop_reason));
            Ok(())
        })
        .await?;
    Ok(())
}

/// Découpe simple d'une commande (guillemets doubles), sans dépendance.
fn shell_words(s: &str) -> Vec<String> {
    let (mut v, mut cur, mut q) = (vec![], String::new(), false);
    for ch in s.chars() {
        match ch {
            '"' => q = !q,
            ' ' if !q => {
                if !cur.is_empty() {
                    v.push(std::mem::take(&mut cur))
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        v.push(cur)
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p() -> PathBuf {
        PathBuf::from("/travail/projet")
    }

    #[test]
    fn propose_ecrire_dans_le_projet_passe_seul() {
        let d = decider(Autonomie::Propose, &p(), Some(ToolKind::Edit), &[p().join("index.html")]);
        assert_eq!(d, Decision::Accepter);
    }

    #[test]
    fn propose_une_commande_est_demandee() {
        assert_eq!(decider(Autonomie::Propose, &p(), Some(ToolKind::Execute), &[]), Decision::Demander);
    }

    #[test]
    fn sortir_du_projet_est_toujours_demande() {
        let dehors = PathBuf::from("/travail/projet/../autre/x.txt");
        for a in [Autonomie::Propose, Autonomie::Autonome] {
            assert_eq!(decider(a, &p(), Some(ToolKind::Edit), &[dehors.clone()]), Decision::Demander);
        }
    }

    #[test]
    fn autonome_une_commande_dans_le_projet_passe() {
        assert_eq!(decider(Autonomie::Autonome, &p(), Some(ToolKind::Execute), &[]), Decision::Accepter);
    }

    #[test]
    fn demande_tout_est_demande() {
        let d = decider(Autonomie::Demande, &p(), Some(ToolKind::Read), &[p().join("a")]);
        assert_eq!(d, Decision::Demander);
    }

    #[test]
    fn decoupe_la_commande() {
        assert_eq!(shell_words(r#"node "mon agent.mjs" --x"#), vec!["node", "mon agent.mjs", "--x"]);
    }
}
