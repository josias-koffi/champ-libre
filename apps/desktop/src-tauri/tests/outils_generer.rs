//! Tests des outils `fournisseurs_lire` et `generer` de bout en bout : faux agent ACP (Node), vrai serveur MCP
//! de Champ (`champ-libre mcp`), faux serveur des fournisseurs et faux coffre en mémoire. Aucun vrai agent,
//! aucune vraie clé, aucun réseau.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use champ_agent::{CommandeAgent, EvenementAgent, FinDeTour};
use champ_core::budget::{self, Montant, StatutCout};
use champ_core::projet::{self, Autonomie};
use champ_libre_lib::cartes::{
    Carte, ContenuCarte, ReponseCarte, ReponseChoixVoix, ReponseCout, ReponseCoutLot,
};
use champ_libre_lib::fournisseurs::EtatFournisseurs;
use champ_libre_lib::sessions::{
    ConfigAgents, EtapeGeneration, EtatAgents, IssueGeneration, Sortie,
};
use champ_providers::faux::{FauxServeur, Options};
use tempfile::TempDir;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

const DELAI: Duration = Duration::from_secs(60);
const CLE: &str = "p";
const FOURNISSEUR: &str = "e2e-fournisseur";

fn racine() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

struct Cadre {
    _tmp: TempDir,
    scenario: PathBuf,
    projet: PathBuf,
    agents: EtatAgents,
    fournisseurs: EtatFournisseurs,
    serveur: FauxServeur,
    rx: UnboundedReceiver<Sortie>,
    vus: Vec<Sortie>,
}

/// Un faux SDK pour tout le processus de test : le SDK installé de façade, et un Node qui charge d'abord le
/// faux script (il répond à la requête et s'arrête avant que le vrai `generer.mjs` ne démarre).
fn faux_sdk() {
    static UNE_FOIS: std::sync::Once = std::sync::Once::new();
    UNE_FOIS.call_once(|| {
        let dossier = tempfile::tempdir().unwrap().keep();
        std::fs::create_dir_all(dossier.join("node_modules/ai")).unwrap();
        std::fs::write(dossier.join("node_modules/ai/package.json"), "{}").unwrap();
        std::fs::write(dossier.join("generer.mjs"), "").unwrap();
        let faux = dossier.join("faux-generer.mjs");
        std::fs::write(&faux, include_str!("support/faux-generer.mjs")).unwrap();
        let chemin = faux.to_string_lossy().replace('\\', "/");
        let url = if chemin.starts_with('/') {
            format!("file://{chemin}")
        } else {
            format!("file:///{chemin}")
        };
        std::env::set_var("NODE_OPTIONS", format!("--import {url}"));
        champ_providers::configurer_sdk(champ_providers::EnvironnementSdk {
            node: "node".into(),
            dossier_installation: dossier,
        });
    });
}

fn cadre(scenario: &str, options: Options) -> Cadre {
    champ_secrets::utiliser_faux_coffre();
    faux_sdk();
    let tmp = TempDir::new().unwrap();
    let travail = tmp.path().join("travail");
    std::fs::create_dir_all(travail.join("fournisseurs")).unwrap();
    let (projet, mut p) = projet::creer_projet(&travail, "Film").unwrap();
    p.autonomie = Autonomie::FaisEtMontre;
    projet::ecrire(&projet, &p).unwrap();

    // Un fournisseur personnel qui pointe sur le faux serveur.
    let serveur = FauxServeur::avec(Options {
        polls_en_file: 0,
        ..options
    });
    std::fs::write(
        travail.join(format!("fournisseurs/{FOURNISSEUR}.toml")),
        format!(
            r#"nom = "Faux"
site = "https://exemple.test"
protocole = "ai-sdk"
paquet = "fal"
adresse_base = "{}"
prix_verifies_le = "2026-11-30"
[cle]
libelle = "Clé API faux"
lien = "https://exemple.test/cles"
[[modeles]]
id = "ex/image-1"
nom = "Image"
usage = "image"
prix = {{ regle = "par_image", dollars = 0.03 }}
[[modeles]]
id = "ex/video-son"
nom = "Vidéo"
usage = "video"
prix = {{ regle = "par_seconde", dollars = 0.1 }}
prix_avec_son = {{ regle = "par_seconde", dollars = 0.15 }}
parametres = {{ durees = [4, 6] }}
[modeles.options_fournisseur]
generate_audio = "{{son}}"
"#,
            serveur.adresse
        ),
    )
    .unwrap();
    champ_secrets::enregistrer(FOURNISSEUR, &serveur.cle()).unwrap();
    let fournisseurs =
        EtatFournisseurs::nouveau(tmp.path().join("config"), tmp.path().join("ecoutes"));
    fournisseurs.recharger(Some(&travail));

    let copie = tmp.path().join(format!("{scenario}.json"));
    std::fs::write(
        &copie,
        SCENARIOS.iter().find(|(n, _)| *n == scenario).unwrap().1,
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
    agents.fixer_fournisseurs(fournisseurs.clone());
    agents.fixer_commande(Some(CommandeAgent {
        programme: PathBuf::from("node"),
        args: vec![
            racine()
                .join("crates/champ-agent/tests/faux-agent/faux-agent.mjs")
                .display()
                .to_string(),
            "--scenario".into(),
            copie.display().to_string(),
        ],
        // Le faux SDK passe par NODE_OPTIONS : le faux agent, lui, doit démarrer normalement.
        env: vec![("NODE_OPTIONS".into(), String::new())],
    }));
    Cadre {
        _tmp: tmp,
        scenario: copie,
        projet,
        agents,
        fournisseurs,
        serveur,
        rx,
        vus: Vec::new(),
    }
}

const SCENARIOS: &[(&str, &str)] = &[
    (
        "generer",
        r#"{ "mode_initial": "default", "tours": [ [
          { "mcp": { "serveur": "champ", "outil": "fournisseurs_lire", "arguments": { "usage": "image" } } },
          { "dire": "LIRE=[{{mcp}}] " },
          { "mcp": { "serveur": "champ", "outil": "generer", "arguments": { "usage": "image", "texte": "Un phare", "nom": "phare" } } },
          { "dire": "GEN=[{{mcp}}] " },
          { "mcp": { "serveur": "champ", "outil": "generer", "arguments": { "usage": "image", "texte": "Un autre phare", "nom": "phare2" } } },
          { "dire": "REFUS=[{{mcp}}] " },
          { "mcp": { "serveur": "champ", "outil": "generer", "arguments": { "usage": "image", "texte": "Encore", "fournisseur": "inconnu" } } },
          { "dire": "ERREUR=[{{mcp}}]" }
        ] ] }"#,
    ),
    // Le vrai scénario du faux agent, celui qu'on essaie à la main (`CHAMP_FAUX_AGENT=generer`).
    (
        "generer-reel",
        include_str!("../../../../crates/champ-agent/tests/faux-agent/scenarios/generer.json"),
    ),
    (
        "generer-son",
        r#"{ "mode_initial": "default", "tours": [ [
          { "mcp": { "serveur": "champ", "outil": "generer", "arguments": { "usage": "image", "texte": "Un phare", "son": true } } },
          { "dire": "IMAGE=[{{mcp}}] " },
          { "mcp": { "serveur": "champ", "outil": "generer", "arguments": { "usage": "video", "texte": "Un phare", "duree_s": 4, "son": true, "nom": "phare" } } },
          { "dire": "VIDEO=[{{mcp}}]" }
        ] ] }"#,
    ),
    (
        "generer-lot",
        r#"{ "mode_initial": "default", "tours": [ [
          { "mcp": { "serveur": "champ", "outil": "generer_lot", "arguments": { "images": [
            { "texte": "Scène 1 : un phare" }, { "texte": "Scène 2 : la mer" }, { "texte": "Scène 3 : le port" }
          ] } } },
          { "dire": "LOT=[{{mcp}}] " },
          { "mcp": { "serveur": "champ", "outil": "generer_lot", "arguments": { "images": [] } } },
          { "dire": "VIDE=[{{mcp}}]" }
        ] ] }"#,
    ),
    (
        "voix-proposer",
        r#"{ "mode_initial": "default", "tours": [ [
          { "mcp": { "serveur": "champ", "outil": "voix_proposer", "arguments": {
            "voix": [ { "fournisseur": "gemini", "voix": "Algieba", "pourquoi": "Posée." }, { "fournisseur": "gemini", "voix": "Puck" } ],
            "texte_essai": "Bienvenue." } } },
          { "dire": "VOIX=[{{mcp}}]" }
        ] ] }"#,
    ),
    (
        "generer-un",
        r#"{ "mode_initial": "default", "tours": [ [
          { "mcp": { "serveur": "champ", "outil": "generer", "arguments": { "usage": "image", "texte": "LENT : un phare", "nom": "phare" } } },
          { "dire": "GEN=[{{mcp}}]" }
        ] ] }"#,
    ),
];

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

    fn repondre(&self, carte: &Carte, generer: bool) {
        self.repondre_son(carte, generer, None);
    }

    fn repondre_son(&self, carte: &Carte, generer: bool, son: Option<bool>) {
        self.agents
            .repondre(
                CLE,
                &carte.id,
                ReponseCarte::Cout(ReponseCout { generer, son }),
            )
            .unwrap();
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

    /// Ce que l'agent a reçu sous l'étiquette `NOM=[…]`.
    fn recu(&self, nom: &str) -> String {
        let texte = self.texte();
        let debut = texte
            .find(&format!("{nom}=["))
            .unwrap_or_else(|| panic!("{nom} absent de : {texte}"))
            + nom.len()
            + 2;
        let fin = texte[debut..].find("] ").map_or(texte.len(), |i| debut + i);
        texte[debut..fin].trim_end_matches(']').to_string()
    }

    async fn fermer(&self) {
        tokio::time::timeout(DELAI, self.agents.fermer_tout())
            .await
            .expect("fermeture trop longue");
        assert!(
            !processus_vivant(&self.scenario.display().to_string()),
            "le faux agent tourne encore"
        );
    }
}

fn processus_vivant(marqueur: &str) -> bool {
    for _ in 0..50 {
        let present = std::fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                std::fs::read(e.path().join("cmdline"))
                    .map(|c| String::from_utf8_lossy(&c).contains(marqueur))
                    .unwrap_or(false)
            });
        if !present {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

#[tokio::test(flavor = "multi_thread")]
async fn generer_accepte_puis_refuse_puis_erreur_claire() {
    let mut c = cadre("generer", Options::default());
    c.agents.envoyer(CLE, &c.projet, "Génère", &[]).unwrap();

    // 1. Accepté : la carte montre le prix, même en « fais et montre ».
    let carte = c.attendre_carte().await;
    let ContenuCarte::Cout(cout) = &carte.contenu else {
        panic!("carte de coût attendue : {:?}", carte.contenu)
    };
    assert_eq!(cout.devis, Montant(30_000));
    assert_eq!(cout.fournisseur, FOURNISSEUR);
    c.repondre(&carte, true);
    c.attendre(|s| matches!(s, Sortie::GenerationFin(_))).await;

    // 2. Refusé.
    let carte = c.attendre_carte().await;
    c.repondre(&carte, false);
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);

    // Ce que l'agent a reçu.
    let lire = c.recu("LIRE");
    assert!(lire.contains("Faux (clé présente)"), "{lire}");
    assert!(lire.contains("≈ 0,03 $/image"));
    assert!(!lire.contains(&c.serveur.cle()));
    assert!(c
        .recu("GEN")
        .contains("Le fichier est dans le projet : sources/genere/phare.png"));
    assert!(c.recu("REFUS").contains("préféré ne pas payer"));
    assert!(c.recu("ERREUR").contains("n'existe pas"));

    // Le fichier, sa fiche et les deux journaux.
    assert!(c.projet.join("sources/genere/phare.png").is_file());
    assert!(c.projet.join("sources/genere/phare.fiche.json").is_file());
    assert!(!c.projet.join("sources/genere/phare2.png").exists());
    let lignes = budget::lire_journal(&c.projet);
    assert_eq!(lignes.len(), 1);
    assert_eq!(lignes[0].statut, StatutCout::Reussie);
    assert_eq!(c.fournisseurs.journal().lire().len(), 1);
    assert_eq!(c.fournisseurs.journal().lire()[0].projet, CLE);

    // La carte d'avancement a été annoncée puis fermée.
    assert!(c
        .vus
        .iter()
        .any(|s| matches!(s, Sortie::Generation(g) if g.etape == EtapeGeneration::Depart)));
    assert!(c
        .vus
        .iter()
        .any(|s| matches!(s, Sortie::GenerationFin(f) if f.issue == IssueGeneration::Reussie)));
    c.fermer().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn le_son_est_refuse_hors_video_et_la_carte_porte_le_choix() {
    let mut c = cadre("generer-son", Options::default());
    c.agents.envoyer(CLE, &c.projet, "Génère", &[]).unwrap();

    // L'image avec « son » est refusée avant toute carte ; la vidéo avec son montre le prix avec son.
    let carte = c.attendre_carte().await;
    let ContenuCarte::Cout(cout) = &carte.contenu else {
        panic!("carte de coût attendue : {:?}", carte.contenu)
    };
    assert!(cout.son);
    assert_eq!(cout.devis, Montant(600_000));
    assert_eq!(cout.detail, "4 s × 0,15 $/s (avec son) = 0,60 $");
    assert_eq!(cout.devis_autre, Some(Montant(400_000)));
    // La personne enlève le son : la génération part avec generate_audio = false.
    c.repondre_son(&carte, true, Some(false));
    c.attendre(|s| matches!(s, Sortie::GenerationFin(_))).await;
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);

    assert!(c
        .recu("IMAGE")
        .contains("« son » ne sert que pour une vidéo"));
    assert!(c.recu("VIDEO").contains("sans son"), "{}", c.recu("VIDEO"));
    let lignes = budget::lire_journal(&c.projet);
    assert_eq!(lignes.len(), 1);
    assert_eq!(lignes[0].son, Some(false));
    assert_eq!(lignes[0].devis, Montant(400_000));
    c.fermer().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn arreter_le_tour_arrete_la_generation_et_note_la_ligne_annulee() {
    let mut c = cadre("generer-un", Options::default());
    c.agents.envoyer(CLE, &c.projet, "Génère", &[]).unwrap();
    let carte = c.attendre_carte().await;
    c.repondre(&carte, true);
    c.attendre(
        |s| matches!(s, Sortie::Generation(g) if matches!(g.etape, EtapeGeneration::EnCours { .. })),
    )
    .await;

    // Le bouton « Arrêter » de la discussion.
    c.agents.annuler(CLE).await;
    assert_eq!(c.attendre_fin().await, FinDeTour::Annule);
    let fin = c.attendre(|s| matches!(s, Sortie::GenerationFin(_))).await;
    assert!(matches!(fin, Sortie::GenerationFin(f) if f.issue == IssueGeneration::Annulee));

    let lignes = budget::lire_journal(&c.projet);
    assert_eq!(lignes.len(), 1, "{lignes:?}");
    assert_eq!(lignes[0].statut, StatutCout::Annulee);
    assert_eq!(c.fournisseurs.journal().lire().len(), 1);
    assert!(!c.projet.join("sources/genere/phare.png").exists());
    c.fermer().await;
}

/// Le fichier du dossier `sources/genere/` qui a cette extension.
fn fichier_genere(projet: &Path, extension: &str) -> Option<PathBuf> {
    std::fs::read_dir(projet.join("sources/genere"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == extension))
}

#[tokio::test(flavor = "multi_thread")]
async fn scenario_generer_carte_acceptee_l_image_est_dans_la_composition() {
    let mut c = cadre("generer-reel", Options::default());
    c.agents.envoyer(CLE, &c.projet, "Génère", &[]).unwrap();

    let carte = c.attendre_carte().await;
    let ContenuCarte::Cout(cout) = &carte.contenu else {
        panic!("carte de coût attendue : {:?}", carte.contenu)
    };
    assert_eq!(cout.devis, Montant(30_000));
    assert_eq!(cout.raison.as_deref(), Some("Plan d'ouverture"));
    c.repondre(&carte, true);
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);

    // L'image, sa fiche et les deux journaux.
    let image = fichier_genere(&c.projet, "png").expect("image générée");
    let nom = image.file_name().unwrap().to_string_lossy().into_owned();
    assert!(image.is_file());
    assert!(image.with_extension("fiche.json").is_file());
    let lignes = budget::lire_journal(&c.projet);
    assert_eq!(lignes.len(), 1, "{lignes:?}");
    assert_eq!(lignes[0].statut, StatutCout::Reussie);
    assert_eq!(c.fournisseurs.journal().lire().len(), 1);

    // La composition écrite par l'agent montre cette image, par son chemin relatif.
    let html = std::fs::read_to_string(c.projet.join("scenes/16x9/index.html")).unwrap();
    assert!(
        html.contains(&format!("src=\"../../sources/genere/{nom}\"")),
        "{html}"
    );
    assert!(html.contains("Bureau au lever du soleil"));
    assert!(html.contains("window.__timelines = window.__timelines || {};"));
    assert!(c.texte().contains("L'image est dans la composition"));
    c.fermer().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scenario_generer_carte_refusee_composition_sans_image() {
    let mut c = cadre("generer-reel", Options::default());
    c.agents.envoyer(CLE, &c.projet, "Génère", &[]).unwrap();

    let carte = c.attendre_carte().await;
    c.repondre(&carte, false);
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);

    // Rien n'est généré ni compté : aucune ligne réussie, aucun fichier.
    assert!(fichier_genere(&c.projet, "png").is_none());
    assert!(!budget::lire_journal(&c.projet)
        .iter()
        .any(|l| l.statut == StatutCout::Reussie));
    assert!(c.fournisseurs.journal().lire().is_empty());
    assert!(c.serveur.requetes().is_empty());

    // La composition est écrite quand même : le titre seul sur fond uni, et l'agent le dit.
    let html = std::fs::read_to_string(c.projet.join("scenes/16x9/index.html")).unwrap();
    assert!(
        !html.contains("<img") && !html.contains("sources/genere"),
        "{html}"
    );
    assert!(html.contains("Bureau au lever du soleil"));
    assert!(c.texte().contains("Pas d'image générée"));
    c.fermer().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn generer_lot_de_bout_en_bout_avec_une_image_decochee() {
    let mut c = cadre("generer-lot", Options::default());
    c.agents.envoyer(CLE, &c.projet, "Storyboard", &[]).unwrap();
    let carte = c.attendre_carte().await;
    let ContenuCarte::CoutLot(lot) = &carte.contenu else {
        panic!("carte de coût de lot attendue : {:?}", carte.contenu)
    };
    assert_eq!(lot.images.len(), 3);
    assert_eq!(lot.total, Montant(90_000));
    c.agents
        .repondre(
            CLE,
            &carte.id,
            ReponseCarte::CoutLot(ReponseCoutLot {
                generer: true,
                gardees: vec![0, 2],
            }),
        )
        .unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    let lot = c.recu("LOT");
    assert!(lot.contains("2 image(s) sur 3"), "{lot}");
    assert!(lot.contains("sources/genere/storyboard/03.png"), "{lot}");
    assert!(c.recu("VIDE").contains("de 1 à 12"));
    assert!(c.projet.join("sources/genere/storyboard/01.png").is_file());
    assert!(!c.projet.join("sources/genere/storyboard/02.png").exists());
    assert_eq!(budget::lire_journal(&c.projet).len(), 2);
    c.fermer().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn voix_proposer_de_bout_en_bout() {
    let mut c = cadre("voix-proposer", Options::default());
    c.agents.envoyer(CLE, &c.projet, "Une voix", &[]).unwrap();
    let carte = c.attendre_carte().await;
    let ContenuCarte::ChoixVoix(v) = &carte.contenu else {
        panic!("carte de choix de voix attendue : {:?}", carte.contenu)
    };
    assert_eq!(v.voix.len(), 2);
    assert_eq!(v.texte_essai.as_deref(), Some("Bienvenue."));
    c.agents
        .repondre(
            CLE,
            &carte.id,
            ReponseCarte::ChoixVoix(ReponseChoixVoix {
                choix: Some(0),
                autres: false,
            }),
        )
        .unwrap();
    assert_eq!(c.attendre_fin().await, FinDeTour::Termine);
    let t = c.recu("VOIX");
    assert!(
        t.contains("« Algieba »") && t.contains("Rien n'a été généré"),
        "{t}"
    );
    assert!(budget::lire_journal(&c.projet).is_empty());
    c.fermer().await;
}
