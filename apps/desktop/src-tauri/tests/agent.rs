//! Tests des sessions de l'agent avec le faux agent ACP (Node, sans modèle ni réseau) et le vrai serveur
//! MCP de Champ (`champ-libre mcp`, le binaire de l'app).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use champ_agent::{ChoixPermission, CommandeAgent, EvenementAgent, FinDeTour, StatutAgent};
use champ_core::autonomie::GenreAction;
use champ_core::marques::{self, OrigineRegle, RoleCouleur};
use champ_core::projet::{self, Autonomie};
use champ_libre_lib::cartes::{ContenuCarte, ReponseCarte};
use champ_libre_lib::discussion::{self, ContenuEntree, EntreeDiscussion, FichierJoint};
use champ_libre_lib::sessions::{texte_projet, ConfigAgents, EtatAgents, Sortie};
use champ_mcp::{ReponseChoix, ReponsePlan};
use tempfile::TempDir;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

const DELAI: Duration = Duration::from_secs(60);
const CLE: &str = "p";

fn faux_agent_dossier() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../crates/champ-agent/tests/faux-agent")
}

/// Un projet temporaire, des sessions branchées sur le faux agent, et le canal de ce qui part vers l'UI.
struct Cadre {
    _tmp: TempDir,
    scenario: PathBuf,
    projet: PathBuf,
    agents: EtatAgents,
    rx: UnboundedReceiver<Sortie>,
    vus: Vec<Sortie>,
}

fn cadre(scenario: &str, autonomie: Autonomie) -> Cadre {
    let tmp = TempDir::new().unwrap();
    let (projet, mut p) = projet::creer_projet(tmp.path(), "Film").unwrap();
    p.autonomie = autonomie;
    projet::ecrire(&projet, &p).unwrap();
    // Copie du scénario dans le dossier temporaire : sa ligne de commande identifie l'agent du test.
    let copie = tmp.path().join(format!("{scenario}.json"));
    std::fs::copy(
        faux_agent_dossier()
            .join("scenarios")
            .join(format!("{scenario}.json")),
        &copie,
    )
    .unwrap();
    let (tx, rx) = unbounded_channel();
    let agents = EtatAgents::nouveau(
        ConfigAgents {
            programme_mcp: PathBuf::from(env!("CARGO_BIN_EXE_champ-libre")),
            dossier_adaptateurs: tmp.path().join("adaptateurs"),
        },
        Arc::new(move |s| {
            let _ = tx.send(s);
        }),
    );
    agents.fixer_commande(Some(CommandeAgent {
        programme: PathBuf::from("node"),
        args: vec![
            faux_agent_dossier()
                .join("faux-agent.mjs")
                .display()
                .to_string(),
            "--scenario".into(),
            copie.display().to_string(),
        ],
        env: vec![],
    }));
    Cadre {
        _tmp: tmp,
        scenario: copie,
        projet,
        agents,
        rx,
        vus: Vec::new(),
    }
}

impl Cadre {
    fn envoyer(&self, texte: &str) -> Result<(), String> {
        self.agents.envoyer(CLE, &self.projet, texte, &[])
    }

    /// Attend (60 s au plus) la première sortie qui satisfait `ok`, en gardant tout ce qui passe.
    async fn attendre(&mut self, ok: impl Fn(&Sortie) -> bool) -> Sortie {
        tokio::time::timeout(DELAI, async {
            loop {
                let s = self.rx.recv().await.expect("canal fermé");
                self.vus.push(s.clone());
                if ok(&s) {
                    return s;
                }
            }
        })
        .await
        .expect("délai dépassé : sortie attendue jamais reçue")
    }

    async fn attendre_fin(&mut self) -> FinDeTour {
        match self
            .attendre(|s| matches!(s, Sortie::Fin(_) | Sortie::Erreur(_)))
            .await
        {
            Sortie::Fin(f) => f.fin,
            Sortie::Erreur(e) => panic!("erreur du tour : {}", e.message),
            _ => unreachable!(),
        }
    }

    async fn attendre_carte(&mut self) -> champ_libre_lib::cartes::Carte {
        match self.attendre(|s| matches!(s, Sortie::Carte(_))).await {
            Sortie::Carte(c) => c.carte,
            _ => unreachable!(),
        }
    }

    fn texte(&self) -> String {
        self.vus
            .iter()
            .filter_map(|s| match s {
                Sortie::Evenement(e) => match &e.evenement {
                    EvenementAgent::Texte { morceau } => Some(morceau.as_str()),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    fn journal(&self) -> Vec<ContenuEntree> {
        discussion::lire(&self.projet)
            .unwrap()
            .into_iter()
            .map(|e| e.contenu)
            .collect()
    }

    /// Ferme tout et vérifie qu'aucun agent de ce test ne survit.
    async fn fermer_et_verifier(&self) {
        tokio::time::timeout(DELAI, self.agents.fermer_tout())
            .await
            .expect("fermeture trop longue");
        assert!(
            !processus_vivant(&self.scenario),
            "le faux agent tourne encore"
        );
    }
}

/// Vrai si un processus a `marqueur` dans sa ligne de commande (Linux ; ailleurs, toujours faux).
fn processus_vivant(marqueur: &Path) -> bool {
    let marqueur = marqueur.display().to_string();
    // Laisse au système le temps de ramasser le processus.
    for _ in 0..50 {
        if !lecture_proc(&marqueur) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

fn lecture_proc(marqueur: &str) -> bool {
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| {
            std::fs::read(e.path().join("cmdline"))
                .map(|c| String::from_utf8_lossy(&c).contains(marqueur))
                .unwrap_or(false)
        })
}

fn titres_accordes(vus: &[Sortie]) -> Vec<String> {
    vus.iter()
        .filter_map(|s| match s {
            Sortie::AccordeSeul(a) => Some(a.titre.clone()),
            _ => None,
        })
        .collect()
}

fn permission(c: &champ_libre_lib::cartes::Carte) -> &champ_agent::DemandePermission {
    match &c.contenu {
        ContenuCarte::Permission(d) => d,
        autre => panic!("carte de permission attendue, reçu {autre:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn tour_simple_evenements_et_journal() {
    let mut c = cadre("bonjour", Autonomie::ProposeEtAttends);
    c.envoyer("Salut").unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    assert_eq!(c.texte(), "Bonjour, je suis le faux agent de Champ Libre.");
    assert!(c.vus.iter().any(|s| matches!(
        s,
        Sortie::Evenement(e) if matches!(e.evenement, EvenementAgent::Pensee { .. }) && e.projet == CLE
    )));
    let statut = c.agents.statut(CLE);
    assert!(!statut.tour_en_cours && statut.session_ouverte && statut.cartes.is_empty());
    assert_eq!(
        c.journal(),
        vec![
            ContenuEntree::Personne {
                texte: "Salut".into(),
                fichiers: vec![]
            },
            ContenuEntree::Agent {
                texte: "Bonjour, je suis le faux agent de Champ Libre.".into()
            },
            ContenuEntree::Fin {
                fin: FinDeTour::Termine
            },
        ]
    );
    // Un second tour réutilise la session.
    c.envoyer("Encore").unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    c.fermer_et_verifier().await;
    assert!(!c.agents.statut(CLE).session_ouverte);
}

#[tokio::test(flavor = "multi_thread")]
async fn outil_une_seule_entree_au_statut_final() {
    let mut c = cadre("outil", Autonomie::FaisEtMontre);
    c.envoyer("Écris").unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    let outils: Vec<_> = c
        .journal()
        .into_iter()
        .filter(|e| matches!(e, ContenuEntree::Outil { .. }))
        .collect();
    assert_eq!(
        outils,
        vec![ContenuEntree::Outil {
            id: "t1".into(),
            titre: "Écrire index.html".into(),
            genre: GenreAction::Modifier,
            statut: StatutAgent::Fait,
        }]
    );
    c.fermer_et_verifier().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn propose_et_attends_ecriture_seule_hors_projet_demande() {
    let mut c = cadre("permissions", Autonomie::ProposeEtAttends);
    c.envoyer("Go").unwrap();
    // t1 (écriture dans le projet) passe seule ; t2 (hors projet) devient une carte.
    let carte = c.attendre_carte().await;
    assert_eq!(permission(&carte).titre, "Écrire ~/.bashrc");
    assert_eq!(titres_accordes(&c.vus), vec!["Écrire index.html"]);
    assert_eq!(c.agents.statut(CLE).cartes, vec![carte.clone()]);
    c.agents
        .repondre(
            CLE,
            &carte.id,
            ReponseCarte::Permission(ChoixPermission::Refuser),
        )
        .unwrap();
    // t3 (commande) est aussi demandée à ce niveau.
    let carte3 = c.attendre_carte().await;
    assert_eq!(permission(&carte3).genre, GenreAction::Executer);
    c.agents
        .repondre(
            CLE,
            &carte3.id,
            ReponseCarte::Permission(ChoixPermission::Autoriser),
        )
        .unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    assert!(
        c.texte()
            .contains("Écriture projet : accepte · hors projet : refuse · commande : accepte."),
        "{}",
        c.texte()
    );
    let j = c.journal();
    assert!(j.contains(&ContenuEntree::AccordeSeul {
        titre: "Écrire index.html".into()
    }));
    assert!(j.iter().any(|e| matches!(
        e,
        ContenuEntree::Carte { carte, reponse: Some(ReponseCarte::Permission(ChoixPermission::Refuser)) }
            if permission(carte).titre == "Écrire ~/.bashrc"
    )));
    assert!(matches!(
        j.last(),
        Some(ContenuEntree::Fin {
            fin: FinDeTour::Termine
        })
    ));
    c.fermer_et_verifier().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn fais_et_montre_la_commande_passe_seule() {
    let mut c = cadre("permissions", Autonomie::FaisEtMontre);
    c.envoyer("Go").unwrap();
    // Seule l'écriture hors du projet est demandée.
    let carte = c.attendre_carte().await;
    assert_eq!(permission(&carte).titre, "Écrire ~/.bashrc");
    c.agents
        .repondre(
            CLE,
            &carte.id,
            ReponseCarte::Permission(ChoixPermission::Refuser),
        )
        .unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    assert_eq!(
        titres_accordes(&c.vus),
        vec!["Écrire index.html", "npx hyperframes render"]
    );
    assert_eq!(
        c.vus
            .iter()
            .filter(|s| matches!(s, Sortie::Carte(_)))
            .count(),
        1
    );
    assert!(c.texte().contains("commande : accepte"));
    c.fermer_et_verifier().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn demande_tout_l_ecriture_dans_le_projet_devient_une_carte() {
    let mut c = cadre("permissions", Autonomie::DemandeTout);
    c.envoyer("Go").unwrap();
    for titre in [
        "Écrire index.html",
        "Écrire ~/.bashrc",
        "npx hyperframes render",
    ] {
        let carte = c.attendre_carte().await;
        assert_eq!(permission(&carte).titre, titre);
        c.agents
            .repondre(
                CLE,
                &carte.id,
                ReponseCarte::Permission(ChoixPermission::Autoriser),
            )
            .unwrap();
    }
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    assert!(titres_accordes(&c.vus).is_empty());
    c.fermer_et_verifier().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn l_autonomie_est_relue_a_chaque_demande() {
    let mut c = cadre("permissions", Autonomie::DemandeTout);
    c.envoyer("Go").unwrap();
    let carte = c.attendre_carte().await;
    assert_eq!(permission(&carte).titre, "Écrire index.html");
    // La personne passe en « Fais et montre-moi » pendant le tour : la commande suivante passe seule.
    let mut p = projet::lire(&c.projet).unwrap();
    p.autonomie = Autonomie::FaisEtMontre;
    projet::ecrire(&c.projet, &p).unwrap();
    c.agents
        .repondre(
            CLE,
            &carte.id,
            ReponseCarte::Permission(ChoixPermission::Autoriser),
        )
        .unwrap();
    let hors = c.attendre_carte().await;
    assert_eq!(permission(&hors).titre, "Écrire ~/.bashrc");
    c.agents
        .repondre(
            CLE,
            &hors.id,
            ReponseCarte::Permission(ChoixPermission::Refuser),
        )
        .unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    assert_eq!(titres_accordes(&c.vus), vec!["npx hyperframes render"]);
    c.fermer_et_verifier().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn une_reponse_d_un_autre_genre_est_refusee() {
    let mut c = cadre("permissions", Autonomie::DemandeTout);
    c.envoyer("Go").unwrap();
    let carte = c.attendre_carte().await;
    let faux = ReponseCarte::Plan(ReponsePlan {
        validee: true,
        etapes_gardees: vec![],
        remarque: None,
        retouches: vec![],
    });
    let e = c.agents.repondre(CLE, &carte.id, faux).unwrap_err();
    assert!(e.contains("ne correspond pas"), "{e}");
    assert!(c
        .agents
        .repondre(
            CLE,
            "inconnue",
            ReponseCarte::Permission(ChoixPermission::Refuser)
        )
        .is_err());
    // La carte attend toujours.
    assert_eq!(c.agents.statut(CLE).cartes.len(), 1);
    c.agents.annuler(CLE).await;
    assert_eq!(c.attendre_fin().await, FinDeTour::Annule);
    c.fermer_et_verifier().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn proposer_plan_passe_par_le_vrai_serveur_mcp() {
    let mut c = cadre("plan", Autonomie::ProposeEtAttends);
    c.envoyer("Planifie").unwrap();
    let carte = c.attendre_carte().await;
    let ContenuCarte::Plan(plan) = &carte.contenu else {
        panic!("carte de plan attendue : {carte:?}");
    };
    assert_eq!(plan.titre, "Résumé de la formation");
    assert_eq!(plan.etapes.len(), 4);
    let reponse = ReponsePlan {
        validee: true,
        etapes_gardees: vec![0, 2],
        remarque: Some("Plutôt court".into()),
        retouches: vec![],
    };
    c.agents
        .repondre(CLE, &carte.id, ReponseCarte::Plan(reponse.clone()))
        .unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    assert!(
        c.texte()
            .contains(&format!("Réponse à mon plan : {}", reponse.texte())),
        "{}",
        c.texte()
    );
    let j = c.journal();
    assert!(j.iter().any(|e| matches!(
        e,
        ContenuEntree::Carte { reponse: Some(ReponseCarte::Plan(r)), .. } if *r == reponse
    )));
    c.fermer_et_verifier().await;
}

/// Le scénario `demo` (celui de `CHAMP_FAUX_AGENT=demo`) : toutes les cartes en un tour, puis un second tour.
#[tokio::test(flavor = "multi_thread")]
async fn le_scenario_demo_montre_toutes_les_cartes() {
    let mut c = cadre("demo", Autonomie::ProposeEtAttends);
    c.envoyer("Résume la formation").unwrap();

    // L'écriture dans le projet passe seule ; seule l'écriture hors du projet devient une carte.
    let hors = c.attendre_carte().await;
    assert_eq!(permission(&hors).genre, GenreAction::Modifier);
    assert_eq!(permission(&hors).titre, "Écrire ~/Modèles/sous-titres.srt");
    assert_eq!(titres_accordes(&c.vus), vec!["Écrire plan.md"]);
    c.agents
        .repondre(
            CLE,
            &hors.id,
            ReponseCarte::Permission(ChoixPermission::Refuser),
        )
        .unwrap();

    let carte_plan = c.attendre_carte().await;
    let ContenuCarte::Plan(plan) = &carte_plan.contenu else {
        panic!("carte de plan attendue : {carte_plan:?}");
    };
    assert_eq!(plan.titre, "Résumé de la formation");
    let etapes: Vec<_> = plan
        .etapes
        .iter()
        .map(|e| (e.libelle.as_str(), e.duree_s, e.cochee))
        .collect();
    assert_eq!(
        etapes,
        vec![
            ("Accueil et valeurs", Some(32), true),
            ("Qui fait quoi", Some(41), true),
            ("Les outils du quotidien", Some(38), true),
            ("Ton premier mois", Some(29), true),
            ("Questions fréquentes", Some(24), false),
            ("Le mot de la fin", Some(16), true),
        ]
    );
    let reponse_plan = ReponsePlan {
        validee: true,
        etapes_gardees: vec![0, 1, 2, 3, 5],
        remarque: None,
        retouches: vec![],
    };
    c.agents
        .repondre(
            CLE,
            &carte_plan.id,
            ReponseCarte::Plan(reponse_plan.clone()),
        )
        .unwrap();

    let carte_choix = c.attendre_carte().await;
    let ContenuCarte::Choix(demande) = &carte_choix.contenu else {
        panic!("carte de choix attendue : {carte_choix:?}");
    };
    let libelles: Vec<_> = demande.options.iter().map(|o| o.libelle.as_str()).collect();
    assert_eq!(
        libelles,
        vec!["Mise en page libre", "Template « Série formation »"]
    );
    let reponse_choix = ReponseChoix {
        choix: Some(1),
        autre: None,
    };
    c.agents
        .repondre(
            CLE,
            &carte_choix.id,
            ReponseCarte::Choix(reponse_choix.clone()),
        )
        .unwrap();

    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    let texte = c.texte();
    assert!(texte.contains(&reponse_plan.texte()), "{texte}");
    assert!(
        texte.contains(&reponse_choix.texte_pour(demande)),
        "{texte}"
    );

    // La discussion continue : un second tour sur la même session.
    c.envoyer("Merci").unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    assert!(
        c.texte().contains("la discussion continue"),
        "{}",
        c.texte()
    );
    c.fermer_et_verifier().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn annuler_retire_les_cartes_et_termine_annule() {
    let mut c = cadre("permissions", Autonomie::DemandeTout);
    c.envoyer("Go").unwrap();
    let carte = c.attendre_carte().await;
    c.agents.annuler(CLE).await;
    let retiree = c.attendre(|s| matches!(s, Sortie::CarteRetiree(_))).await;
    assert!(matches!(retiree, Sortie::CarteRetiree(r) if r.id == carte.id && r.projet == CLE));
    assert_eq!(c.attendre_fin().await, FinDeTour::Annule);
    assert!(c.agents.statut(CLE).cartes.is_empty());
    let j = c.journal();
    assert!(j
        .iter()
        .any(|e| matches!(e, ContenuEntree::Carte { reponse: None, .. })));
    assert!(matches!(
        j.last(),
        Some(ContenuEntree::Fin {
            fin: FinDeTour::Annule
        })
    ));
    c.fermer_et_verifier().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn fermer_pendant_un_tour_long_arrete_l_agent() {
    let mut c = cadre("long", Autonomie::ProposeEtAttends);
    c.envoyer("Long").unwrap();
    c.attendre(|s| matches!(s, Sortie::Evenement(e) if matches!(e.evenement, EvenementAgent::Texte { .. }))).await;
    tokio::time::timeout(DELAI, c.agents.fermer(CLE))
        .await
        .expect("fermeture trop longue");
    assert!(
        !processus_vivant(&c.scenario),
        "le faux agent tourne encore"
    );
    assert!(!c.agents.statut(CLE).session_ouverte);
}

/// Ce que le faux agent a reçu comme texte de prompt, dans l'ordre (son journal brut).
fn prompts_recus(journal: &Path) -> Vec<String> {
    std::fs::read_to_string(journal)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|m| m["method"] == "session/prompt")
        .map(|m| {
            m["params"]["prompt"]
                .as_array()
                .map(|blocs| {
                    blocs
                        .iter()
                        .filter_map(|b| b["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("")
                })
                .unwrap_or_default()
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn les_fichiers_joints_vont_au_journal_et_a_l_agent_avec_leur_ligne() {
    let mut c = cadre("bonjour", Autonomie::ProposeEtAttends);
    let journal_agent = c._tmp.path().join("faux-agent-journal.jsonl");
    let commande = CommandeAgent {
        programme: PathBuf::from("node"),
        args: vec![
            faux_agent_dossier()
                .join("faux-agent.mjs")
                .display()
                .to_string(),
            "--scenario".into(),
            c.scenario.display().to_string(),
        ],
        env: vec![(
            "FAUX_AGENT_JOURNAL".into(),
            journal_agent.display().to_string(),
        )],
    };
    c.agents.fixer_commande(Some(commande));

    let joint = FichierJoint {
        chemin: "sources/essai.mp4".into(),
        duree_s: Some(60.0),
    };
    c.agents
        .envoyer(
            CLE,
            &c.projet,
            "Fais un résumé",
            std::slice::from_ref(&joint),
        )
        .unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);

    // L'agent reçoit le texte suivi de la ligne des fichiers joints.
    assert_eq!(
        prompts_recus(&journal_agent),
        vec!["Fais un résumé\n\nFichiers joints : sources/essai.mp4 (1:00)".to_string()]
    );
    // Le journal garde le texte seul, et les chemins à part.
    assert_eq!(
        c.journal()[0],
        ContenuEntree::Personne {
            texte: "Fais un résumé".into(),
            fichiers: vec!["sources/essai.mp4".into()]
        }
    );

    // Des fichiers sans un mot : le message le dit.
    c.agents
        .envoyer(CLE, &c.projet, "  ", std::slice::from_ref(&joint))
        .unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    assert_eq!(
        c.journal()
            .into_iter()
            .filter_map(|e| match e {
                ContenuEntree::Personne { texte, fichiers } => Some((texte, fichiers)),
                _ => None,
            })
            .next_back(),
        Some((
            "J'ai ajouté sources/essai.mp4.".to_string(),
            vec!["sources/essai.mp4".to_string()]
        ))
    );
    c.fermer_et_verifier().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn un_chemin_joint_hors_de_sources_est_refuse_sans_rien_ecrire() {
    let c = cadre("bonjour", Autonomie::ProposeEtAttends);
    for mauvais in [
        "/etc/passwd",
        "sources/../projet.json",
        "rendus/v1/film.mp4",
    ] {
        let e = c
            .agents
            .envoyer(
                CLE,
                &c.projet,
                "Regarde",
                &[FichierJoint {
                    chemin: mauvais.into(),
                    duree_s: None,
                }],
            )
            .unwrap_err();
        assert!(e.contains("sources/"), "{e}");
    }
    assert!(c.journal().is_empty());
    assert!(!c.agents.statut(CLE).tour_en_cours);
}

#[tokio::test(flavor = "multi_thread")]
async fn deux_envois_simultanes_le_second_est_refuse() {
    let mut c = cadre("long", Autonomie::ProposeEtAttends);
    c.envoyer("Premier").unwrap();
    let e = c.envoyer("Second").unwrap_err();
    assert!(e.contains("déjà"), "{e}");
    assert!(c.envoyer("   ").is_err());
    assert!(c.agents.statut(CLE).tour_en_cours);
    c.attendre(|s| matches!(s, Sortie::Evenement(e) if matches!(e.evenement, EvenementAgent::Texte { .. }))).await;
    c.agents.annuler(CLE).await;
    assert_eq!(c.attendre_fin().await, FinDeTour::Annule);
    // Un seul message de la personne dans le journal.
    let personnes = c
        .journal()
        .into_iter()
        .filter(|e| matches!(e, ContenuEntree::Personne { .. }))
        .count();
    assert_eq!(personnes, 1);
    c.fermer_et_verifier().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn un_agent_qui_echoue_donne_une_erreur_puis_on_peut_reessayer() {
    let mut c = cadre("erreur", Autonomie::ProposeEtAttends);
    c.envoyer("Échoue").unwrap();
    let s = c
        .attendre(|s| matches!(s, Sortie::Fin(_) | Sortie::Erreur(_)))
        .await;
    let Sortie::Erreur(e) = s else {
        panic!("erreur attendue")
    };
    assert!(
        e.message.contains("Le faux agent a échoué exprès"),
        "{}",
        e.message
    );
    assert!(matches!(
        c.journal().last(),
        Some(ContenuEntree::Erreur { .. })
    ));
    // Le tour est terminé : on peut renvoyer un message (nouvelle session).
    c.envoyer("Encore").unwrap();
    c.attendre(|s| matches!(s, Sortie::Fin(_) | Sortie::Erreur(_)))
        .await;
    c.fermer_et_verifier().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sans_commande_ni_agent_l_erreur_est_claire() {
    let mut c = cadre("bonjour", Autonomie::ProposeEtAttends);
    c.agents.fixer_commande(None);
    c.agents
        .fixer_detection(champ_libre_lib::agent::Detection::default());
    c.envoyer("Salut").unwrap();
    let Sortie::Erreur(e) = c
        .attendre(|s| matches!(s, Sortie::Fin(_) | Sortie::Erreur(_)))
        .await
    else {
        panic!("erreur attendue")
    };
    assert!(e.message.contains("Aucun agent"), "{}", e.message);
    let etat = c.agents.etat().await.unwrap();
    assert!(etat.probleme.is_some() && etat.choisi.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn la_discussion_survit_et_ignore_les_lignes_invalides() {
    let mut c = cadre("bonjour", Autonomie::ProposeEtAttends);
    c.envoyer("Salut").unwrap();
    c.attendre_fin().await;
    c.fermer_et_verifier().await;
    // Une carte restée sans réponse, puis une ligne cassée.
    let carte = champ_libre_lib::cartes::Carte {
        id: "c1".into(),
        contenu: ContenuCarte::Choix(champ_mcp::DemandeChoix {
            question: "Quel style ?".into(),
            options: vec![],
            autre_chose: true,
        }),
    };
    discussion::ajouter(
        &c.projet,
        &EntreeDiscussion::maintenant(ContenuEntree::Carte {
            carte: carte.clone(),
            reponse: None,
        }),
    )
    .unwrap();
    use std::io::Write;
    std::fs::OpenOptions::new()
        .append(true)
        .open(discussion::chemin_journal(&c.projet))
        .unwrap()
        .write_all(b"{ceci n'est pas du json\n")
        .unwrap();
    // « Redémarrage » : tout est relu depuis le disque.
    let relu = discussion::lire(&c.projet).unwrap();
    assert_eq!(relu.len(), 4);
    assert!(
        matches!(&relu[3].contenu, ContenuEntree::Carte { carte: k, reponse: None } if *k == carte)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn projet_lire_rend_formats_et_autonomie_sans_champ() {
    let t = TempDir::new().unwrap();
    let (dossier, mut p) = projet::creer_projet(t.path(), "Film").unwrap();
    p.autonomie = Autonomie::FaisEtMontre;
    p.marque = Some("acme".into());
    projet::ecrire(&dossier, &p).unwrap();
    std::fs::create_dir_all(dossier.join("sources/rush")).unwrap();
    std::fs::write(dossier.join("sources/a.mp4"), "x").unwrap();
    std::fs::write(dossier.join("sources/rush/b.mp4"), "x").unwrap();
    std::fs::write(dossier.join(".cache"), "x").unwrap();
    std::fs::write(dossier.join(".champ/discussion.jsonl"), "x").unwrap();
    let texte = texte_projet(&dossier).unwrap();
    let v: serde_json::Value = serde_json::from_str(&texte).unwrap();
    assert_eq!(v["nom"], "Film");
    assert_eq!(v["formats"], serde_json::json!(["16:9"]));
    assert_eq!(v["autonomie"], "fais_et_montre");
    assert_eq!(v["marque"], "acme");
    let fichiers: Vec<&str> = v["fichiers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap())
        .collect();
    assert!(fichiers.contains(&"sources/a.mp4") && fichiers.contains(&"sources/rush/"));
    assert!(fichiers.contains(&"projet.json"));
    assert!(
        !texte.contains(".champ") && !texte.contains(".cache"),
        "{texte}"
    );
    // Les niveaux au-delà du deuxième ne sont pas listés.
    assert!(!fichiers.contains(&"sources/rush/b.mp4"));
}

#[test]
fn champ_mcp_sans_environnement_echoue_sans_rien_ecrire_sur_stdout() {
    let sortie = std::process::Command::new(env!("CARGO_BIN_EXE_champ-libre"))
        .arg("mcp")
        .env_remove("CHAMP_PORT")
        .env_remove("CHAMP_JETON")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(!sortie.status.success());
    assert!(sortie.stdout.is_empty());
    assert!(String::from_utf8_lossy(&sortie.stderr).contains("CHAMP_PORT"));
}

/// Une marque « Atelier Lumen » dans `<travail>/marques/`, et le projet du cadre rattaché à elle.
/// Rend le dossier de la marque.
fn marque_du_cadre(c: &Cadre) -> PathBuf {
    let travail = c._tmp.path();
    let (dossier_marque, _) = marques::creer(travail.join("marques"), "Atelier Lumen").unwrap();
    let nom = dossier_marque
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let mut p = projet::lire(&c.projet).unwrap();
    p.marque = Some(nom);
    projet::ecrire(&c.projet, &p).unwrap();
    dossier_marque
}

/// Session de marque avec le scénario `marque` : la carte `Marque` validée écrit `marque.json` (couleurs,
/// police, règles d'origine charte) et refait la copie `marque/` des projets rattachés.
#[tokio::test(flavor = "multi_thread")]
async fn le_scenario_marque_valide_la_fiche_et_rafraichit_les_projets() {
    let mut c = cadre("marque", Autonomie::ProposeEtAttends);
    let dossier_marque = marque_du_cadre(&c);
    c.agents
        .envoyer(CLE, &dossier_marque, "Voici ma charte", &[])
        .unwrap();
    let carte = c.attendre_carte().await;
    let ContenuCarte::Marque(fiche) = &carte.contenu else {
        panic!("carte de marque attendue : {carte:?}");
    };
    assert_eq!(fiche.nom, "Atelier Lumen");
    assert_eq!(fiche.couleurs.len(), 3);
    assert_eq!(fiche.regles.len(), 2);
    let reponse = champ_mcp::ReponseMarque {
        validee: true,
        fiche: None,
        remarque: None,
    };
    c.agents
        .repondre(CLE, &carte.id, ReponseCarte::Marque(reponse.clone()))
        .unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    assert!(c.texte().contains(&reponse.texte()), "{}", c.texte());

    let m = marques::lire(&dossier_marque).unwrap();
    assert_eq!(m.nom, "Atelier Lumen");
    let couleurs: Vec<_> = m
        .couleurs
        .iter()
        .map(|x| (x.hex.as_str(), x.role))
        .collect();
    assert_eq!(
        couleurs,
        vec![
            ("#141110", RoleCouleur::Fond),
            ("#efe7dd", RoleCouleur::Texte),
            ("#e9a23b", RoleCouleur::Accent),
        ]
    );
    assert_eq!(m.polices[0].famille, "IBM Plex Sans");
    let regles: Vec<_> = m.regles.iter().map(|r| r.texte.as_str()).collect();
    assert_eq!(
        regles,
        vec!["Logo toujours en haut à gauche", "Jamais de rouge"]
    );
    assert!(m
        .regles
        .iter()
        .all(|r| matches!(r.origine, OrigineRegle::Charte { .. })));
    // Le projet rattaché a reçu la copie de la fiche validée, sans passer par une commande.
    let copie = std::fs::read_to_string(c.projet.join("marque/marque.json")).unwrap();
    assert!(copie.contains("Jamais de rouge"), "{copie}");
    c.fermer_et_verifier().await;
}

/// Session de projet rattaché avec le scénario `marque` : la composition est écrite avec sa couleur hors
/// charte, puis la règle apprise (carte `Regle`) arrive dans `marque.json` avec le nom du projet.
#[tokio::test(flavor = "multi_thread")]
async fn le_scenario_marque_apprend_une_regle_depuis_un_projet() {
    let mut c = cadre("marque", Autonomie::ProposeEtAttends);
    let dossier_marque = marque_du_cadre(&c);
    // Un second projet de la même marque : il doit recevoir la règle aussi.
    std::fs::create_dir_all(c._tmp.path().join("autres")).unwrap();
    let (second, mut p2) = projet::creer_projet(c._tmp.path().join("autres"), "Second").unwrap();
    p2.marque = projet::lire(&c.projet).unwrap().marque;
    projet::ecrire(&second, &p2).unwrap();

    c.envoyer("Fais un titre").unwrap();
    let carte = c.attendre_carte().await;
    let ContenuCarte::Regle(demande) = &carte.contenu else {
        panic!("carte de règle attendue : {carte:?}");
    };
    assert_eq!(demande.texte, "Jamais de rouge");
    let reponse = champ_mcp::ReponseRegle {
        retenue: true,
        texte: None,
    };
    c.agents
        .repondre(CLE, &carte.id, ReponseCarte::Regle(reponse.clone()))
        .unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);

    // La composition écrite contient volontairement la couleur hors charte.
    let html = std::fs::read_to_string(c.projet.join("scenes/16x9/index.html")).unwrap();
    assert!(html.contains("#ff0000") && html.contains("../../marque/polices.css"));
    // Sans moteur de rendu, l'essai répond poliment ; le scénario continue jusqu'à la règle.
    assert!(
        c.texte().contains("Le rendu n'est pas disponible"),
        "{}",
        c.texte()
    );

    let m = marques::lire(&dossier_marque).unwrap();
    let regle = m
        .regles
        .iter()
        .find(|r| r.texte == "Jamais de rouge")
        .expect("règle apprise");
    assert_eq!(
        regle.origine,
        OrigineRegle::Appris {
            projet: "Film".into()
        }
    );
    for p in [&c.projet, &second] {
        let copie = std::fs::read_to_string(p.join("marque/marque.json")).unwrap();
        assert!(copie.contains("Jamais de rouge"), "{}", p.display());
    }
    c.fermer_et_verifier().await;
}
