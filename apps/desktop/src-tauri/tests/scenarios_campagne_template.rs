//! Les scénarios `campagne` et `template` du faux agent ACP (ceux qu'on essaie à la main avec
//! `CHAMP_FAUX_AGENT=campagne|template`), joués de bout en bout avec le vrai serveur MCP de Champ. Aucun
//! vrai agent, aucun réseau. Le `rendre` de `campagne` est retiré du scénario : il a besoin de Chrome et de
//! HyperFrames, et le rendu a ses propres tests (`rendu.rs`, `outils_rendu.rs`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use champ_agent::{CommandeAgent, EvenementAgent, FinDeTour};
use champ_core::projet::{self, Autonomie, Format};
use champ_core::templates::{self, Emplacement, GenreEmplacement};
use champ_libre_lib::cartes::{Carte, ContenuCarte, ReponseCarte};
use champ_libre_lib::sessions::{ConfigAgents, EtatAgents, Sortie};
use champ_mcp::{PropositionTemplate, ReponseCampagne, ReponseTemplate};
use tempfile::TempDir;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

const DELAI: Duration = Duration::from_secs(60);
const CLE: &str = "p";

fn faux_agent_dossier() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../crates/champ-agent/tests/faux-agent")
}

struct Cadre {
    _tmp: TempDir,
    travail: PathBuf,
    projet: PathBuf,
    agents: EtatAgents,
    rx: UnboundedReceiver<Sortie>,
    vus: Vec<Sortie>,
}

/// Le scénario du faux agent, sans les appels à `rendre` si `sans_rendu`.
fn scenario(nom: &str, sans_rendu: bool) -> String {
    let texte = std::fs::read_to_string(
        faux_agent_dossier()
            .join("scenarios")
            .join(format!("{nom}.json")),
    )
    .unwrap();
    if !sans_rendu {
        return texte;
    }
    fn filtrer(etapes: &mut Vec<serde_json::Value>) {
        etapes.retain(|e| e["mcp"]["outil"] != "rendre");
        for e in etapes.iter_mut() {
            for branche in ["alors", "sinon"] {
                if let Some(sous) = e.get_mut(branche).and_then(|b| b.as_array_mut()) {
                    filtrer(sous);
                }
            }
        }
    }
    let mut v: serde_json::Value = serde_json::from_str(&texte).unwrap();
    for tour in v["tours"].as_array_mut().unwrap() {
        filtrer(tour.as_array_mut().unwrap());
    }
    v.to_string()
}

/// Un dossier de travail (`marques/`, `templates/`) et un projet dedans, sur le scénario donné.
fn cadre(nom: &str, sans_rendu: bool, creer: impl FnOnce(&Path) -> PathBuf) -> Cadre {
    let tmp = TempDir::new().unwrap();
    let travail = tmp.path().join("travail");
    std::fs::create_dir_all(travail.join("marques")).unwrap();
    std::fs::create_dir_all(travail.join("templates")).unwrap();
    let projet = creer(&travail);
    let mut fiche = projet::lire(&projet).unwrap();
    fiche.autonomie = Autonomie::FaisEtMontre;
    projet::ecrire(&projet, &fiche).unwrap();
    let copie = tmp.path().join(format!("{nom}.json"));
    std::fs::write(&copie, scenario(nom, sans_rendu)).unwrap();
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
        travail,
        projet,
        agents,
        rx,
        vus: Vec::new(),
    }
}

impl Cadre {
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

    async fn attendre_carte(&mut self) -> Carte {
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

    async fn fermer(&self) {
        tokio::time::timeout(DELAI, self.agents.fermer_tout())
            .await
            .expect("fermeture trop longue");
    }
}

fn nouveau_projet(travail: &Path) -> PathBuf {
    projet::creer_projet(travail, "Film").unwrap().0
}

#[tokio::test(flavor = "multi_thread")]
async fn scenario_campagne_validee_met_a_jour_les_formats_et_ecrit_les_compositions() {
    let mut c = cadre("campagne", true, nouveau_projet);
    c.agents.envoyer(CLE, &c.projet, "Campagne", &[]).unwrap();

    let carte = c.attendre_carte().await;
    let ContenuCarte::Campagne(campagne) = &carte.contenu else {
        panic!("carte de campagne attendue : {:?}", carte.contenu)
    };
    assert_eq!(campagne.pieces.len(), 4);
    c.agents
        .repondre(
            CLE,
            &carte.id,
            ReponseCarte::Campagne(ReponseCampagne {
                validee: true,
                gardees: vec![0, 1, 2, 3],
                remarque: None,
            }),
        )
        .unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);

    // Le format réseau gardé est ajouté à projet.json ; la campagne est dans plan.md.
    assert_eq!(
        projet::lire(&c.projet).unwrap().formats,
        vec![Format::Paysage, Format::Vertical]
    );
    let plan = std::fs::read_to_string(c.projet.join("plan.md")).unwrap();
    assert!(
        plan.starts_with("# Campagne : Lancement de l'atelier"),
        "{plan}"
    );

    // Une composition par pièce gardée, le carrousel avec ses trois diapositives d'une seconde.
    for chemin in ["16x9", "9x16", "carrousel", "image"] {
        let html = std::fs::read_to_string(c.projet.join(format!("scenes/{chemin}/index.html")))
            .unwrap_or_else(|e| panic!("scenes/{chemin} : {e}"));
        assert!(html.contains("window.__timelines[\"principal\"] = tl;"));
    }
    let carrousel = std::fs::read_to_string(c.projet.join("scenes/carrousel/index.html")).unwrap();
    assert_eq!(carrousel.matches("data-duration=\"1\"").count(), 3);
    assert!(c.texte().contains("rendues d'un coup"));
    c.fermer().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scenario_campagne_refusee_n_ecrit_rien() {
    let mut c = cadre("campagne", true, nouveau_projet);
    c.agents.envoyer(CLE, &c.projet, "Campagne", &[]).unwrap();
    let carte = c.attendre_carte().await;
    c.agents
        .repondre(
            CLE,
            &carte.id,
            ReponseCarte::Campagne(ReponseCampagne {
                validee: false,
                gardees: vec![],
                remarque: None,
            }),
        )
        .unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    assert!(!c.projet.join("scenes/image").exists());
    assert!(!c.projet.join("plan.md").exists());
    assert_eq!(
        projet::lire(&c.projet).unwrap().formats,
        vec![Format::Paysage]
    );
    assert!(c.texte().contains("je ne compose rien"));
    c.fermer().await;
}

fn emplacement(id: &str) -> Emplacement {
    Emplacement {
        id: id.into(),
        genre: GenreEmplacement::Texte,
        description: "Titre de l'épisode, 40 caractères au plus".into(),
        ou: "scenes/16x9/index.html, #titre".into(),
        exemple: None,
    }
}

/// Un projet « Modèle » enregistré comme template « Série formation », puis un projet « Épisode 2 » créé
/// depuis lui, comme le fait l'écran Templates.
fn projet_depuis_un_template(travail: &Path) -> PathBuf {
    let (modele, _) = projet::creer_projet(travail, "Modèle").unwrap();
    std::fs::create_dir_all(modele.join("scenes/16x9")).unwrap();
    std::fs::write(
        modele.join("scenes/16x9/index.html"),
        "<div id=\"titre\">Épisode 1</div>",
    )
    .unwrap();
    let (dossier, _) = templates::enregistrer_depuis_projet(
        travail.join("templates"),
        &modele,
        "Série formation",
        "Les épisodes de la formation.",
        vec![emplacement("titre")],
        Some("Garder le titre court.".into()),
    )
    .unwrap();
    templates::creer_projet_depuis(dossier, travail, "Épisode 2").unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn scenario_template_lit_la_structure_puis_propose_le_template() {
    let mut c = cadre("template", false, projet_depuis_un_template);
    assert_eq!(
        projet::lire(&c.projet).unwrap().template.as_deref(),
        Some("serie-formation")
    );
    c.agents.envoyer(CLE, &c.projet, "Épisode", &[]).unwrap();

    // Le titre est réécrit, le signalement est dit, puis la carte de template arrive en fin de tour.
    let carte = c.attendre_carte().await;
    let ContenuCarte::Template(t) = &carte.contenu else {
        panic!("carte de template attendue : {:?}", carte.contenu)
    };
    assert_eq!(t.emplacements[0].id, "titre");
    let html = std::fs::read_to_string(c.projet.join("scenes/16x9/index.html")).unwrap();
    assert!(
        html.contains("Nouvel épisode : l'atelier du printemps"),
        "{html}"
    );
    assert!(c.texte().contains("Ce qui ne rentre pas"));
    c.agents
        .repondre(
            CLE,
            &carte.id,
            ReponseCarte::Template(ReponseTemplate {
                enregistre: true,
                template: Some(PropositionTemplate {
                    nom: "Épisode de l'atelier".into(),
                    description: "Un titre sur fond uni.".into(),
                    emplacements: vec![emplacement("titre")],
                    notes: None,
                }),
                dossier: None,
                remarque: None,
            }),
        )
        .unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    assert_eq!(templates::lister(c.travail.join("templates")).len(), 2);
    c.fermer().await;
}
