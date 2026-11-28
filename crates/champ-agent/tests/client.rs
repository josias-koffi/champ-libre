//! Tests d'intégration du client ACP avec le faux agent (Node, sans modèle ni réseau).

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use champ_agent::{
    ChoixPermission, CommandeAgent, DemandePermission, Ecouteur, ErreurAgent, EvenementAgent,
    FinDeTour, ServeurMcp, Session, StatutAgent,
};
use champ_core::autonomie::GenreAction;

const DELAI_TEST: Duration = Duration::from_secs(60);

fn dossier_faux_agent() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/faux-agent")
}

fn node() -> PathBuf {
    PathBuf::from(if cfg!(windows) { "node.exe" } else { "node" })
}

fn verifier_node() {
    let ok = std::process::Command::new(node())
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    assert!(
        ok,
        "Node est introuvable : les tests d'intégration lancent le faux agent avec `node` (Node 20 ou plus)."
    );
}

fn faux_agent(scenario: &str, env: Vec<(String, String)>) -> CommandeAgent {
    verifier_node();
    let d = dossier_faux_agent();
    CommandeAgent {
        programme: node(),
        args: vec![
            d.join("faux-agent.mjs").display().to_string(),
            "--scenario".into(),
            d.join("scenarios")
                .join(format!("{scenario}.json"))
                .display()
                .to_string(),
        ],
        env,
    }
}

/// Écouteur de test : enregistre tout, répond aux permissions selon une table.
#[derive(Default)]
struct Enregistreur {
    evenements: Mutex<Vec<EvenementAgent>>,
    demandes: Mutex<Vec<DemandePermission>>,
    reponses: Mutex<HashMap<String, ChoixPermission>>,
    /// Si vrai, une permission n'obtient jamais de réponse.
    muet: bool,
}

impl Enregistreur {
    fn avec(reponses: &[(&str, ChoixPermission)]) -> Arc<Self> {
        Arc::new(Self {
            reponses: Mutex::new(
                reponses
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.clone()))
                    .collect(),
            ),
            ..Default::default()
        })
    }
    fn evenements(&self) -> Vec<EvenementAgent> {
        self.evenements.lock().unwrap().clone()
    }
    fn texte(&self) -> String {
        self.evenements()
            .into_iter()
            .filter_map(|e| match e {
                EvenementAgent::Texte { morceau } => Some(morceau),
                _ => None,
            })
            .collect()
    }
}

impl Ecouteur for Enregistreur {
    fn evenement(&self, e: EvenementAgent) {
        self.evenements.lock().unwrap().push(e);
    }
    fn permission(
        &self,
        d: DemandePermission,
    ) -> Pin<Box<dyn Future<Output = ChoixPermission> + Send>> {
        let choix = self.reponses.lock().unwrap().get(&d.id_outil).cloned();
        self.demandes.lock().unwrap().push(d);
        let muet = self.muet;
        Box::pin(async move {
            if muet {
                std::future::pending::<()>().await;
            }
            choix.unwrap_or(ChoixPermission::Refuser)
        })
    }
}

async fn ouvrir(
    scenario: &str,
    ecouteur: &Arc<Enregistreur>,
    dossier: &Path,
    mcp: Vec<ServeurMcp>,
    env: Vec<(String, String)>,
) -> Session {
    Session::ouvrir(faux_agent(scenario, env), dossier, mcp, ecouteur.clone())
        .await
        .expect("ouverture de la session")
}

#[tokio::test(flavor = "multi_thread")]
async fn bonjour_texte_en_morceaux_et_info() {
    tokio::time::timeout(DELAI_TEST, async {
        let dir = tempfile::tempdir().unwrap();
        let ec = Enregistreur::avec(&[]);
        let s = ouvrir("bonjour", &ec, dir.path(), vec![], vec![]).await;
        assert!(
            !s.info().nom.is_empty(),
            "l'agent doit se présenter : {:?}",
            s.info()
        );
        assert_eq!(s.info().protocole, 1);

        let fin = s.envoyer("Salut").await.unwrap();
        assert_eq!(fin, FinDeTour::Termine);
        let morceaux = ec
            .evenements()
            .iter()
            .filter(|e| matches!(e, EvenementAgent::Texte { .. }))
            .count();
        assert!(
            morceaux > 1,
            "le texte doit arriver en plusieurs morceaux, reçu {morceaux}"
        );
        assert_eq!(ec.texte(), "Bonjour, je suis le faux agent de Champ Libre.");
        assert!(ec
            .evenements()
            .iter()
            .any(|e| matches!(e, EvenementAgent::Pensee { .. })));
        assert!(!ec
            .evenements()
            .iter()
            .any(|e| matches!(e, EvenementAgent::ModeForce { .. })));
        s.fermer().await;
    })
    .await
    .expect("délai dépassé");
}

fn lire_journal(f: &Path) -> Vec<serde_json::Value> {
    std::fs::read_to_string(f)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn set_modes(journal: &[serde_json::Value]) -> Vec<String> {
    journal
        .iter()
        .filter(|m| m["method"] == "session/set_mode")
        .map(|m| {
            m["params"]["modeId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn mode_force_quand_l_agent_est_en_auto() {
    tokio::time::timeout(DELAI_TEST, async {
        let dir = tempfile::tempdir().unwrap();
        let journal = dir.path().join("journal.jsonl");
        let ec = Enregistreur::avec(&[]);
        let env = vec![(
            "FAUX_AGENT_JOURNAL".to_string(),
            journal.display().to_string(),
        )];
        let s = ouvrir("mode-auto", &ec, dir.path(), vec![], env).await;
        assert!(
            ec.evenements()
                .contains(&EvenementAgent::ModeForce { de: "auto".into() }),
            "événements : {:?}",
            ec.evenements()
        );
        assert_eq!(set_modes(&lire_journal(&journal)), vec!["default"]);
        s.fermer().await;
    })
    .await
    .expect("délai dépassé");
}

#[tokio::test(flavor = "multi_thread")]
async fn mode_non_force_quand_deja_default() {
    tokio::time::timeout(DELAI_TEST, async {
        let dir = tempfile::tempdir().unwrap();
        let journal = dir.path().join("journal.jsonl");
        let ec = Enregistreur::avec(&[]);
        let env = vec![(
            "FAUX_AGENT_JOURNAL".to_string(),
            journal.display().to_string(),
        )];
        let s = ouvrir("bonjour", &ec, dir.path(), vec![], env).await;
        assert!(!ec
            .evenements()
            .iter()
            .any(|e| matches!(e, EvenementAgent::ModeForce { .. })));
        assert!(set_modes(&lire_journal(&journal)).is_empty());
        s.fermer().await;
    })
    .await
    .expect("délai dépassé");
}

#[tokio::test(flavor = "multi_thread")]
async fn permissions_genre_chemins_et_reponses() {
    tokio::time::timeout(DELAI_TEST, async {
        let dir = tempfile::tempdir().unwrap();
        let racine = dunce::canonicalize(dir.path()).unwrap();
        let ec = Enregistreur::avec(&[
            ("t1", ChoixPermission::Autoriser),
            ("t2", ChoixPermission::Refuser),
            ("t3", ChoixPermission::Annule),
        ]);
        let s = ouvrir("permissions", &ec, dir.path(), vec![], vec![]).await;
        assert_eq!(s.envoyer("Écris").await.unwrap(), FinDeTour::Termine);

        let demandes = ec.demandes.lock().unwrap().clone();
        assert_eq!(demandes.len(), 3);
        assert_eq!(demandes[0].id_outil, "t1");
        assert_eq!(demandes[0].genre, GenreAction::Modifier);
        assert_eq!(demandes[0].chemins, vec![racine.join("index.html")]);
        assert_eq!(demandes[1].genre, GenreAction::Modifier);
        assert!(demandes[1].chemins.iter().all(|c| c.is_absolute()) && demandes[1].chemins.len() == 1);
        assert!(demandes[1].chemins[0].ends_with(".bashrc"));
        assert_eq!(demandes[2].genre, GenreAction::Executer);
        assert!(demandes[2].chemins.is_empty());
        assert_eq!(demandes[0].options.len(), 4);

        assert_eq!(
            ec.texte(),
            "Je regarde le projet.Écriture projet : accepte · hors projet : refuse · commande : annule."
        );
        s.fermer().await;
    })
    .await
    .expect("délai dépassé");
}

#[tokio::test(flavor = "multi_thread")]
async fn permission_par_identifiant_d_option() {
    tokio::time::timeout(DELAI_TEST, async {
        let dir = tempfile::tempdir().unwrap();
        // Le faux agent nomme ses options `allow_once`, `allow_always`, `reject_once`, `reject_always`.
        let probe = Enregistreur::avec(&[]);
        let s = ouvrir("permissions", &probe, dir.path(), vec![], vec![]).await;
        s.envoyer("x").await.unwrap();
        let ids: Vec<String> =
            probe.demandes.lock().unwrap()[0].options.iter().map(|o| o.id.clone()).collect();
        s.fermer().await;

        let toujours = ids.iter().find(|i| i.contains("allow_always")).cloned().expect("option allow_always");
        let ec = Enregistreur::avec(&[
            ("t1", ChoixPermission::Option(toujours)),
            ("t2", ChoixPermission::Option("inconnue".into())),
            ("t3", ChoixPermission::Autoriser),
        ]);
        let s = ouvrir("permissions", &ec, dir.path(), vec![], vec![]).await;
        s.envoyer("x").await.unwrap();
        // une option inconnue équivaut à une annulation
        assert_eq!(
            ec.texte(),
            "Je regarde le projet.Écriture projet : accepte · hors projet : annule · commande : accepte."
        );
        s.fermer().await;
    })
    .await
    .expect("délai dépassé");
}

#[tokio::test(flavor = "multi_thread")]
async fn plan_avec_serveur_mcp() {
    tokio::time::timeout(DELAI_TEST, async {
        let dir = tempfile::tempdir().unwrap();
        let ec = Enregistreur::avec(&[]);
        let mcp = ServeurMcp {
            nom: "champ".into(),
            programme: node(),
            args: vec![dossier_faux_agent()
                .join("mcp-de-test.mjs")
                .display()
                .to_string()],
            env: vec![("FAUX_MCP_REPONSE".into(), "plan validé".into())],
        };
        let s = ouvrir("plan", &ec, dir.path(), vec![mcp], vec![]).await;
        assert_eq!(s.envoyer("Planifie").await.unwrap(), FinDeTour::Termine);
        assert_eq!(
            ec.texte(),
            "Je prépare un plan.Réponse à mon plan : plan validé"
        );
        let evs = ec.evenements();
        assert!(evs.iter().any(|e| matches!(
            e,
            EvenementAgent::Outil {
                genre: GenreAction::Autre,
                ..
            }
        )));
        assert!(evs.iter().any(|e| matches!(
            e,
            EvenementAgent::OutilMaj {
                statut: Some(StatutAgent::Fait),
                ..
            }
        )));
        let plan = evs
            .iter()
            .find_map(|e| match e {
                EvenementAgent::Plan { entrees } => Some(entrees.clone()),
                _ => None,
            })
            .expect("événement Plan");
        assert_eq!(plan.len(), 2);
        assert_eq!(plan[0].texte, "Transcrire");
        assert_eq!(plan[0].statut, StatutAgent::EnAttente);
        s.fermer().await;
    })
    .await
    .expect("délai dépassé");
}

#[tokio::test(flavor = "multi_thread")]
async fn outil_sans_permission_annonce_puis_met_a_jour() {
    tokio::time::timeout(DELAI_TEST, async {
        let dir = tempfile::tempdir().unwrap();
        let ec = Enregistreur::avec(&[]);
        let s = ouvrir("outil", &ec, dir.path(), vec![], vec![]).await;
        s.envoyer("Écris").await.unwrap();
        let evs = ec.evenements();
        assert!(
            evs.iter().any(|e| matches!(
                e,
                EvenementAgent::Outil { id, genre: GenreAction::Modifier, chemins, .. }
                    if id == "t1" && chemins.len() == 1 && chemins[0].is_absolute()
            )),
            "événements : {evs:?}"
        );
        assert!(ec.demandes.lock().unwrap().is_empty());
        s.fermer().await;
    })
    .await
    .expect("délai dépassé");
}

#[tokio::test(flavor = "multi_thread")]
async fn long_puis_annuler() {
    tokio::time::timeout(DELAI_TEST, async {
        let dir = tempfile::tempdir().unwrap();
        let ec = Enregistreur::avec(&[]);
        let s = Arc::new(ouvrir("long", &ec, dir.path(), vec![], vec![]).await);
        let t0 = Instant::now();
        let s2 = s.clone();
        let tour = tokio::spawn(async move { s2.envoyer("Travaille longtemps").await });
        tokio::time::sleep(Duration::from_millis(500)).await;
        s.annuler().await.unwrap();
        let fin = tokio::time::timeout(Duration::from_secs(5), tour)
            .await
            .expect("l'annulation doit finir le tour en moins de 5 s")
            .unwrap()
            .unwrap();
        assert_eq!(fin, FinDeTour::Annule);
        assert!(t0.elapsed() < Duration::from_secs(5));
        Arc::try_unwrap(s).expect("seule référence").fermer().await;
    })
    .await
    .expect("délai dépassé");
}

#[tokio::test(flavor = "multi_thread")]
async fn annuler_pendant_une_permission_sans_reponse() {
    tokio::time::timeout(DELAI_TEST, async {
        let dir = tempfile::tempdir().unwrap();
        let ec = Arc::new(Enregistreur {
            muet: true,
            ..Default::default()
        });
        let s = Arc::new(ouvrir("permissions", &ec, dir.path(), vec![], vec![]).await);
        let s2 = s.clone();
        let tour = tokio::spawn(async move { s2.envoyer("x").await });
        tokio::time::sleep(Duration::from_millis(800)).await;
        assert_eq!(ec.demandes.lock().unwrap().len(), 1);
        s.annuler().await.unwrap();
        let fin = tokio::time::timeout(Duration::from_secs(5), tour)
            .await
            .expect("fin du tour")
            .unwrap()
            .unwrap();
        assert_eq!(fin, FinDeTour::Annule);
        Arc::try_unwrap(s).expect("seule référence").fermer().await;
    })
    .await
    .expect("délai dépassé");
}

#[tokio::test(flavor = "multi_thread")]
async fn erreur_de_l_agent() {
    tokio::time::timeout(DELAI_TEST, async {
        let dir = tempfile::tempdir().unwrap();
        let ec = Enregistreur::avec(&[]);
        let s = ouvrir("erreur", &ec, dir.path(), vec![], vec![]).await;
        let e = s.envoyer("Échoue").await.unwrap_err();
        match &e {
            ErreurAgent::Agent { message, .. } => {
                assert!(message.contains("échoué exprès"), "{message}")
            }
            autre => panic!("erreur inattendue : {autre:?}"),
        }
        s.fermer().await;
    })
    .await
    .expect("délai dépassé");
}

#[tokio::test(flavor = "multi_thread")]
async fn deux_tours() {
    tokio::time::timeout(DELAI_TEST, async {
        let dir = tempfile::tempdir().unwrap();
        let ec = Enregistreur::avec(&[]);
        let s = ouvrir("deux-tours", &ec, dir.path(), vec![], vec![]).await;
        assert_eq!(s.envoyer("un").await.unwrap(), FinDeTour::Termine);
        assert_eq!(ec.texte(), "Premier tour.");
        assert_eq!(s.envoyer("deux").await.unwrap(), FinDeTour::Refus);
        assert_eq!(ec.texte(), "Premier tour.Second tour.");
        s.fermer().await;
    })
    .await
    .expect("délai dépassé");
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_introuvable() {
    tokio::time::timeout(DELAI_TEST, async {
        let dir = tempfile::tempdir().unwrap();
        let cmd = CommandeAgent {
            programme: dir.path().join("cet-agent-n-existe-pas"),
            args: vec![],
            env: vec![],
        };
        let e = Session::ouvrir(cmd, dir.path(), vec![], Enregistreur::avec(&[]))
            .await
            .unwrap_err();
        assert!(matches!(e, ErreurAgent::Lancement { .. }), "{e:?}");
        assert!(e.to_string().contains("cet-agent-n-existe-pas"), "{e}");
    })
    .await
    .expect("délai dépassé");
}

#[tokio::test(flavor = "multi_thread")]
async fn dossier_introuvable() {
    tokio::time::timeout(DELAI_TEST, async {
        let dir = tempfile::tempdir().unwrap();
        let e = Session::ouvrir(
            faux_agent("bonjour", vec![]),
            &dir.path().join("absent"),
            vec![],
            Enregistreur::avec(&[]),
        )
        .await
        .unwrap_err();
        assert!(matches!(e, ErreurAgent::Dossier { .. }), "{e:?}");
    })
    .await
    .expect("délai dépassé");
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_qui_meurt_au_demarrage() {
    tokio::time::timeout(DELAI_TEST, async {
        verifier_node();
        let dir = tempfile::tempdir().unwrap();
        let cmd = CommandeAgent {
            programme: node(),
            args: vec![
                "-e".into(),
                "console.error('adieu cruel monde'); process.exit(3)".into(),
            ],
            env: vec![],
        };
        let t0 = Instant::now();
        let e = Session::ouvrir(cmd, dir.path(), vec![], Enregistreur::avec(&[]))
            .await
            .unwrap_err();
        assert!(
            t0.elapsed() < Duration::from_secs(20),
            "ne doit pas attendre le délai de 30 s"
        );
        assert!(matches!(e, ErreurAgent::AgentArrete { .. }), "{e:?}");
        assert!(
            e.to_string().contains("adieu cruel monde"),
            "stderr attendu dans : {e}"
        );
    })
    .await
    .expect("délai dépassé");
}

/// Agent minimal : répond à `initialize` et `session/new`, puis meurt au premier `session/prompt`.
const AGENT_QUI_MEURT_EN_TOUR: &str = r#"
const rl = require('readline').createInterface({ input: process.stdin });
const send = (m) => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...m }) + '\n');
rl.on('line', (l) => {
  const m = JSON.parse(l);
  if (m.method === 'initialize') send({ id: m.id, result: { protocolVersion: 1, agentCapabilities: {}, authMethods: [], agentInfo: { name: 'mortel', version: '1' } } });
  else if (m.method === 'session/new') send({ id: m.id, result: { sessionId: 's1' } });
  else if (m.method === 'session/prompt') { console.error('panne en plein tour'); process.exit(7); }
});
"#;

#[tokio::test(flavor = "multi_thread")]
async fn agent_qui_meurt_pendant_un_tour() {
    tokio::time::timeout(DELAI_TEST, async {
        verifier_node();
        let dir = tempfile::tempdir().unwrap();
        let cmd = CommandeAgent {
            programme: node(),
            args: vec!["-e".into(), AGENT_QUI_MEURT_EN_TOUR.into()],
            env: vec![],
        };
        let ec = Enregistreur::avec(&[]);
        let s = Session::ouvrir(cmd, dir.path(), vec![], ec.clone())
            .await
            .expect("ouverture");
        assert_eq!(s.info().nom, "mortel");
        let e = tokio::time::timeout(Duration::from_secs(20), s.envoyer("Salut"))
            .await
            .expect("envoyer ne doit pas bloquer")
            .unwrap_err();
        assert!(matches!(e, ErreurAgent::AgentArrete { .. }), "{e:?}");
        assert!(e.to_string().contains("panne en plein tour"), "{e}");
        let erreurs = ec
            .evenements()
            .iter()
            .filter(|e| matches!(e, EvenementAgent::Erreur { .. }))
            .count();
        assert_eq!(erreurs, 1, "l'écouteur reçoit exactement une erreur");
        // la session est morte : tout nouvel envoi échoue sans bloquer
        assert!(s.envoyer("encore").await.is_err());
        s.fermer().await;
    })
    .await
    .expect("délai dépassé");
}

#[tokio::test(flavor = "multi_thread")]
async fn lacher_la_session_tue_l_agent() {
    tokio::time::timeout(DELAI_TEST, async {
        let dir = tempfile::tempdir().unwrap();
        let journal = dir.path().join("journal.jsonl");
        let ec = Enregistreur::avec(&[]);
        let env = vec![(
            "FAUX_AGENT_JOURNAL".to_string(),
            journal.display().to_string(),
        )];
        let s = ouvrir("long", &ec, dir.path(), vec![], env).await;
        drop(s);
        // Le processus doit disparaître : on retrouve le faux agent par son scénario dans les processus.
        tokio::time::sleep(Duration::from_millis(1500)).await;
        #[cfg(unix)]
        {
            let sortie = std::process::Command::new("pgrep")
                .args([
                    "-f",
                    &format!("{}/scenarios/long.json", dossier_faux_agent().display()),
                ])
                .output()
                .unwrap();
            assert!(
                String::from_utf8_lossy(&sortie.stdout).trim().is_empty(),
                "le faux agent tourne encore après le Drop"
            );
        }
    })
    .await
    .expect("délai dépassé");
}
