//! Aller-retour complet : client MCP (en mémoire) ↔ serveur ↔ socket ↔ relais ↔ gestionnaire.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use champ_mcp::{servir, AppelOutil, Gestionnaire, Relais, ReponseChoix, ReponsePlan};
use serde_json::{json, Value};
use tokio::io::{duplex, AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};
use tokio::net::TcpStream;

struct Client {
    ecriture: DuplexStream,
    lecture: tokio::io::Lines<BufReader<DuplexStream>>,
}

impl Client {
    async fn envoyer(&mut self, v: Value) {
        self.brut(&v.to_string()).await;
    }
    async fn brut(&mut self, ligne: &str) {
        self.ecriture
            .write_all(format!("{ligne}\n").as_bytes())
            .await
            .unwrap();
    }
    async fn recevoir(&mut self) -> Value {
        let l = tokio::time::timeout(Duration::from_secs(5), self.lecture.next_line())
            .await
            .expect("délai dépassé")
            .unwrap()
            .expect("flux fermé");
        serde_json::from_str(&l).unwrap()
    }
    async fn appel(&mut self, id: u64, nom: &str, arguments: Value) {
        self.envoyer(json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":nom,"arguments":arguments}}))
            .await;
    }
}

fn demarrer(port: u16, jeton: String) -> Client {
    let (c_ecr, s_lec) = duplex(64 * 1024);
    let (s_ecr, c_lec) = duplex(64 * 1024);
    tokio::spawn(async move {
        let _ = servir(BufReader::new(s_lec), s_ecr, port, &jeton).await;
    });
    Client {
        ecriture: c_ecr,
        lecture: BufReader::new(c_lec).lines(),
    }
}

fn texte(rep: &Value) -> &str {
    rep["result"]["content"][0]["text"].as_str().unwrap()
}

fn gestionnaire_simple(compteur: Arc<AtomicUsize>) -> Gestionnaire {
    Arc::new(move |appel| {
        let compteur = compteur.clone();
        Box::pin(async move {
            compteur.fetch_add(1, Ordering::SeqCst);
            match appel {
                AppelOutil::ProjetLire => Ok("projet : 16:9".into()),
                AppelOutil::ProposerPlan(_) => Ok(ReponsePlan {
                    validee: true,
                    etapes_gardees: vec![0, 2],
                    remarque: None,
                    retouches: vec![],
                }
                .texte()),
                AppelOutil::DemanderChoix(d) => Ok(ReponseChoix {
                    choix: Some(1),
                    autre: None,
                }
                .texte_pour(&d)),
                AppelOutil::ApercuAfficher(_) => Ok("Aperçu rechargé.".into()),
                AppelOutil::Rendre(_) => Ok("Essai prêt.".into()),
                AppelOutil::Transcrire(_) => Ok("Transcription prête.".into()),
                AppelOutil::TranscriptionLire(_) => Ok("[00:00] Salut.".into()),
                AppelOutil::MarqueLire => Ok("Le projet n'a pas de marque.".into()),
                AppelOutil::MarqueProposer(_) => Ok("Fiche validée.".into()),
                AppelOutil::RegleProposer(_) => Ok("Règle retenue.".into()),
                AppelOutil::TemplateLire(_) => {
                    Ok("Le projet n'est pas parti d'un template.".into())
                }
                AppelOutil::TemplateProposer(_) => Ok("Template enregistré.".into()),
                AppelOutil::FournisseursLire(_) => Ok("Voie gratuite : composer en local.".into()),
                AppelOutil::Generer(_) => Ok("Génération terminée.".into()),
                AppelOutil::GenererLot(_) => Ok("Storyboard terminé.".into()),
                AppelOutil::VoixProposer(_) => Ok("Voix choisie.".into()),
                AppelOutil::ProposerCampagne(_) => Ok("La personne garde : 1.".into()),
            }
        })
    })
}

#[tokio::test]
async fn jeton_invalide_refuse() {
    let relais = Relais::ouvrir(gestionnaire_simple(Arc::default()))
        .await
        .unwrap();
    let mut sock = TcpStream::connect(("127.0.0.1", relais.port()))
        .await
        .unwrap();
    sock.write_all(b"{\"jeton\":\"faux\"}\n").await.unwrap();
    let mut lignes = BufReader::new(sock).lines();
    let fin = tokio::time::timeout(Duration::from_secs(5), lignes.next_line())
        .await
        .unwrap();
    assert!(
        matches!(fin, Ok(None) | Err(_)),
        "la connexion doit être fermée"
    );
}

#[tokio::test]
async fn variables_env_et_jeton() {
    let relais = Relais::ouvrir(gestionnaire_simple(Arc::default()))
        .await
        .unwrap();
    assert_eq!(relais.jeton().len(), 64);
    let env = relais.variables_env();
    assert_eq!(
        env[0],
        ("CHAMP_PORT".to_string(), relais.port().to_string())
    );
    assert_eq!(
        env[1],
        ("CHAMP_JETON".to_string(), relais.jeton().to_string())
    );
}

#[tokio::test]
async fn initialize_ping_liste_et_notification() {
    let relais = Relais::ouvrir(gestionnaire_simple(Arc::default()))
        .await
        .unwrap();
    let mut c = demarrer(relais.port(), relais.jeton().into());

    c.envoyer(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}})).await;
    let r = c.recevoir().await;
    assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(r["result"]["serverInfo"]["name"], "champ");

    c.envoyer(json!({"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"1999-01-01"}})).await;
    assert_eq!(
        c.recevoir().await["result"]["protocolVersion"],
        "2025-06-18"
    );

    // Une notification n'a pas de réponse : la suivante répond la première.
    c.envoyer(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .await;
    c.envoyer(json!({"jsonrpc":"2.0","id":3,"method":"ping"}))
        .await;
    assert_eq!(c.recevoir().await["id"], 3);

    c.envoyer(json!({"jsonrpc":"2.0","id":4,"method":"tools/list"}))
        .await;
    let r = c.recevoir().await;
    let noms: Vec<_> = r["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        noms,
        [
            "projet_lire",
            "proposer_plan",
            "demander_choix",
            "apercu_afficher",
            "rendre",
            "transcrire",
            "transcription_lire",
            "marque_lire",
            "marque_proposer",
            "regle_proposer",
            "template_lire",
            "template_proposer",
            "fournisseurs_lire",
            "generer",
            "generer_lot",
            "voix_proposer",
            "proposer_campagne"
        ]
    );

    c.envoyer(json!({"jsonrpc":"2.0","id":5,"method":"inconnue"}))
        .await;
    assert_eq!(c.recevoir().await["error"]["code"], -32601);
}

#[tokio::test]
async fn aller_retour_complet() {
    let compteur = Arc::new(AtomicUsize::new(0));
    let relais = Relais::ouvrir(gestionnaire_simple(compteur.clone()))
        .await
        .unwrap();
    let mut c = demarrer(relais.port(), relais.jeton().into());

    c.appel(1, "projet_lire", json!({})).await;
    assert_eq!(texte(&c.recevoir().await), "projet : 16:9");

    c.appel(
        2,
        "proposer_plan",
        json!({"titre":"T","etapes":["a","b","c"]}),
    )
    .await;
    let r = c.recevoir().await;
    assert_eq!(
        texte(&r),
        "La personne valide le plan. Étapes gardées : 1, 3."
    );
    assert!(r["result"].get("isError").is_none());

    c.appel(
        3,
        "demander_choix",
        json!({"question":"Quel format ?","options":["9:16","16:9"]}),
    )
    .await;
    assert_eq!(
        texte(&c.recevoir().await),
        "La personne choisit l'option 2 (« 16:9 »)."
    );
    assert_eq!(compteur.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn arguments_invalides_sans_appeler_le_gestionnaire() {
    let compteur = Arc::new(AtomicUsize::new(0));
    let relais = Relais::ouvrir(gestionnaire_simple(compteur.clone()))
        .await
        .unwrap();
    let mut c = demarrer(relais.port(), relais.jeton().into());

    c.appel(1, "proposer_plan", json!({"titre":"T","etapes":[]}))
        .await;
    let r = c.recevoir().await;
    assert_eq!(r["result"]["isError"], true);
    assert!(texte(&r).contains("au moins une étape"));

    c.appel(2, "outil_fantome", json!({})).await;
    let r = c.recevoir().await;
    assert_eq!(r["result"]["isError"], true);
    assert!(texte(&r).contains("Outil inconnu"));
    assert_eq!(compteur.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn appels_concurrents_chacun_avec_son_id() {
    let gestionnaire: Gestionnaire = Arc::new(|appel| {
        Box::pin(async move {
            if let AppelOutil::ProposerPlan(p) = appel {
                if p.titre == "lent" {
                    tokio::time::sleep(Duration::from_millis(400)).await;
                }
                Ok(format!("plan {}", p.titre))
            } else {
                Err("inattendu".into())
            }
        })
    });
    let relais = Relais::ouvrir(gestionnaire).await.unwrap();
    let mut c = demarrer(relais.port(), relais.jeton().into());

    c.appel(10, "proposer_plan", json!({"titre":"lent","etapes":["a"]}))
        .await;
    c.appel(11, "proposer_plan", json!({"titre":"vite","etapes":["a"]}))
        .await;
    let premier = c.recevoir().await;
    let second = c.recevoir().await;
    assert_eq!(
        (premier["id"].as_u64(), texte(&premier)),
        (Some(11), "plan vite")
    );
    assert_eq!(
        (second["id"].as_u64(), texte(&second)),
        (Some(10), "plan lent")
    );
}

#[tokio::test]
async fn erreur_du_gestionnaire_devient_is_error() {
    let gestionnaire: Gestionnaire =
        Arc::new(|_| Box::pin(async { Err("Le projet n'est pas ouvert.".to_string()) }));
    let relais = Relais::ouvrir(gestionnaire).await.unwrap();
    let mut c = demarrer(relais.port(), relais.jeton().into());
    c.appel(1, "projet_lire", json!({})).await;
    let r = c.recevoir().await;
    assert_eq!(r["result"]["isError"], true);
    assert_eq!(texte(&r), "Le projet n'est pas ouvert.");
}

#[tokio::test]
async fn coeur_ferme_donne_is_error() {
    // Appel en cours quand le cœur disparaît, puis appel après la disparition.
    let gestionnaire: Gestionnaire = Arc::new(|_| {
        Box::pin(async {
            tokio::time::sleep(Duration::from_secs(60)).await;
            Ok(String::new())
        })
    });
    let relais = Relais::ouvrir(gestionnaire).await.unwrap();
    let mut c = demarrer(relais.port(), relais.jeton().into());

    c.appel(1, "projet_lire", json!({})).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    relais.fermer();
    let r = c.recevoir().await;
    assert_eq!(r["id"], 1);
    assert_eq!(r["result"]["isError"], true);
    assert!(texte(&r).contains("Champ Libre ne répond plus"));

    c.appel(2, "projet_lire", json!({})).await;
    let r = c.recevoir().await;
    assert_eq!(r["result"]["isError"], true);
    assert!(texte(&r).contains("Champ Libre ne répond plus"));
}

#[tokio::test]
async fn ligne_invalide_donne_32700() {
    let relais = Relais::ouvrir(gestionnaire_simple(Arc::default()))
        .await
        .unwrap();
    let mut c = demarrer(relais.port(), relais.jeton().into());
    c.brut("{pas du json").await;
    let r = c.recevoir().await;
    assert_eq!(r["error"]["code"], -32700);
    assert!(r["id"].is_null());
    // Le serveur continue de répondre.
    c.envoyer(json!({"jsonrpc":"2.0","id":1,"method":"ping"}))
        .await;
    assert_eq!(c.recevoir().await["id"], 1);
}

#[tokio::test]
async fn servir_echoue_si_le_coeur_est_injoignable() {
    let port = {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        l.local_addr().unwrap().port()
    };
    let (_c, s_lec) = duplex(64);
    let (s_ecr, _l) = duplex(64);
    let err = servir(BufReader::new(s_lec), s_ecr, port, "x")
        .await
        .unwrap_err();
    assert!(err.to_string().contains("injoignable"));
}
