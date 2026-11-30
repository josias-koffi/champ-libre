//! Tests des outils `apercu_afficher` et `rendre` : faux agent ACP (Node), vrai serveur MCP de Champ
//! (`champ-libre mcp`), faux `hyperframes` et faux fournisseur de pack. Aucun vrai agent, aucun vrai rendu,
//! aucun réseau.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use champ_agent::{CommandeAgent, EvenementAgent, FinDeTour};
use champ_core::projet::{self, Autonomie, Format};
use champ_libre_lib::cartes::{Carte, ContenuCarte, ReponseCarte};
use champ_libre_lib::moteur::{FauxFournisseur, Fournisseur};
use champ_libre_lib::rendu::{essais_lister, versions_lister, MoteurRendu, SortieMoteur};
use champ_libre_lib::sessions::{ConfigAgents, EtatAgents, Sortie};
use champ_mcp::ReponseChoix;
use champ_render::hyperframes::CommandeHyperframes;
use tempfile::TempDir;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

const DELAI: Duration = Duration::from_secs(60);
const CLE: &str = "p";

fn racine() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

struct Cadre {
    _tmp: TempDir,
    scenario: PathBuf,
    projet: PathBuf,
    agents: EtatAgents,
    moteur: MoteurRendu,
    rx: UnboundedReceiver<Sortie>,
    rx_moteur: UnboundedReceiver<SortieMoteur>,
    vus: Vec<Sortie>,
    vus_moteur: Vec<SortieMoteur>,
}

fn cadre(autonomie: Autonomie) -> Cadre {
    let tmp = TempDir::new().unwrap();
    let (projet, mut p) = projet::creer_projet(tmp.path(), "Film").unwrap();
    p.autonomie = autonomie;
    p.formats = vec![Format::Paysage, Format::Vertical];
    projet::ecrire(&projet, &p).unwrap();
    for f in ["16x9", "9x16"] {
        fs::create_dir_all(projet.join(format!("scenes/{f}"))).unwrap();
        fs::write(
            projet.join(format!("scenes/{f}/index.html")),
            "<html></html>",
        )
        .unwrap();
    }
    let lecteur = tmp.path().join("lecteur");
    let gsap = tmp.path().join("gsap");
    fs::create_dir_all(&lecteur).unwrap();
    fs::create_dir_all(&gsap).unwrap();
    let copie = tmp.path().join("apercu-rendu.json");
    fs::copy(
        racine().join("crates/champ-agent/tests/faux-agent/scenarios/apercu-rendu.json"),
        &copie,
    )
    .unwrap();

    let hyperframes = CommandeHyperframes {
        programme: PathBuf::from("node"),
        args: vec![racine()
            .join("crates/champ-render/tests/faux-hyperframes.mjs")
            .display()
            .to_string()],
        env: vec![],
    };
    let fournisseur: Arc<dyn Fournisseur> =
        Arc::new(FauxFournisseur::pret(hyperframes, &lecteur, &gsap));
    let (tx_moteur, rx_moteur) = unbounded_channel();
    let moteur = MoteurRendu::nouveau(
        fournisseur,
        Arc::new(move |s| {
            let _ = tx_moteur.send(s);
        }),
    );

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
    agents.fixer_moteur(moteur.clone());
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
        env: vec![],
    }));
    Cadre {
        _tmp: tmp,
        scenario: copie,
        projet,
        agents,
        moteur,
        rx,
        rx_moteur,
        vus: Vec::new(),
        vus_moteur: Vec::new(),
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

    async fn attendre_fin(&mut self) {
        match self
            .attendre(|s| matches!(s, Sortie::Fin(_) | Sortie::Erreur(_)))
            .await
        {
            Sortie::Fin(f) => assert_eq!(f.fin, FinDeTour::Termine),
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

    /// Range les événements du moteur reçus jusqu'ici.
    fn relever_moteur(&mut self) {
        while let Ok(s) = self.rx_moteur.try_recv() {
            self.vus_moteur.push(s);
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

    fn cartes_vues(&self) -> usize {
        self.vus
            .iter()
            .filter(|s| matches!(s, Sortie::Carte(_)))
            .count()
    }

    async fn fermer_et_verifier(&self) {
        tokio::time::timeout(DELAI, async {
            self.agents.fermer_tout().await;
            self.moteur.fermer_tout().await;
        })
        .await
        .expect("fermeture trop longue");
        assert!(!rendu_vivant(&self.projet), "un rendu tourne encore");
        assert!(
            !processus_vivant(&self.scenario.display().to_string()),
            "le faux agent tourne encore"
        );
    }
}

fn rendu_vivant(projet: &Path) -> bool {
    let projet = projet.display().to_string();
    for _ in 0..50 {
        let present = std::fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                std::fs::read(e.path().join("cmdline")).is_ok_and(|c| {
                    let t = String::from_utf8_lossy(&c);
                    t.contains("faux-hyperframes") && t.contains(&projet)
                })
            });
        if !present {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

fn processus_vivant(marqueur: &str) -> bool {
    let present = || {
        std::fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                std::fs::read(e.path().join("cmdline"))
                    .map(|c| String::from_utf8_lossy(&c).contains(marqueur))
                    .unwrap_or(false)
            })
    };
    for _ in 0..50 {
        if !present() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

fn question(c: &Carte) -> (&str, Vec<&str>, bool) {
    match &c.contenu {
        ContenuCarte::Choix(d) => (
            d.question.as_str(),
            d.options.iter().map(|o| o.libelle.as_str()).collect(),
            d.autre_chose,
        ),
        autre => panic!("carte de choix attendue, reçu {autre:?}"),
    }
}

fn repondre(c: &Cadre, carte: &Carte, choix: usize) {
    c.agents
        .repondre(
            CLE,
            &carte.id,
            ReponseCarte::Choix(ReponseChoix {
                choix: Some(choix),
                autre: None,
            }),
        )
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn apercu_essai_seul_puis_complet_accepte() {
    let mut c = cadre(Autonomie::ProposeEtAttends);
    c.agents.envoyer(CLE, &c.projet, "Montre-moi", &[]).unwrap();

    // L'essai part seul : la première carte est celle du rendu complet, après la fin de l'essai.
    let carte = c.attendre_carte().await;
    c.relever_moteur();
    assert!(
        c.vus_moteur
            .iter()
            .any(|s| matches!(s, SortieMoteur::Progression(_))),
        "l'essai aurait dû envoyer sa progression"
    );
    assert!(c
        .vus_moteur
        .iter()
        .any(|s| matches!(s, SortieMoteur::Fin(_))));
    let (q, options, autre) = question(&carte);
    assert_eq!(q, "Lancer le rendu complet ? 16:9, 1080p, durée inconnue.");
    assert_eq!(options, ["Lancer le rendu", "Pas maintenant"]);
    assert!(!autre);
    assert!(versions_lister(&c.projet).unwrap().is_empty());

    repondre(&c, &carte, 0);
    c.attendre_fin().await;
    c.relever_moteur();

    // L'événement de l'aperçu : seul l'appel valide l'a émis.
    let afficher: Vec<_> = c
        .vus
        .iter()
        .filter_map(|s| match s {
            Sortie::Afficher(a) => Some(a.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(afficher.len(), 1);
    assert_eq!(afficher[0].projet, CLE);
    assert!(afficher[0].recharger);
    assert_eq!(afficher[0].temps_s, Some(12.0));
    assert_eq!(afficher[0].format, Some(Format::Vertical));

    // Ce que l'agent a reçu.
    assert_eq!(
        c.recu("APERCU"),
        "Aperçu rechargé, tête de lecture à 0:12, format 9:16."
    );
    assert!(c
        .recu("ABSENT")
        .contains("Le format 4:5 n'a pas de composition"));
    assert!(c.recu("ESSAI").starts_with("Essai prêt : rendus/essais/"));
    assert!(c.recu("ESSAI").ends_with("-16x9.mp4"));
    assert_eq!(c.recu("COMPLET"), "Version v1 prête : rendus/v1/16x9.mp4");
    assert!(c.recu("INVALIDE").contains("qu'au rendu complet"));

    // Un essai, une version, et les événements `rendu:*` pour l'interface.
    assert_eq!(essais_lister(&c.projet).unwrap().len(), 1);
    let versions = versions_lister(&c.projet).unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(c.cartes_vues(), 1);
    assert_eq!(
        c.vus_moteur
            .iter()
            .filter(|s| matches!(s, SortieMoteur::Fin(_)))
            .count(),
        2,
        "un `rendu:fin` pour l'essai, un autre pour le rendu complet"
    );
    c.fermer_et_verifier().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn complet_refuse_ne_rend_rien() {
    let mut c = cadre(Autonomie::DemandeTout);
    c.agents.envoyer(CLE, &c.projet, "Montre-moi", &[]).unwrap();
    let carte = c.attendre_carte().await;
    repondre(&c, &carte, 1);
    c.attendre_fin().await;
    assert_eq!(c.recu("COMPLET"), "La personne préfère attendre.");
    assert!(versions_lister(&c.projet).unwrap().is_empty());
    assert_eq!(
        essais_lister(&c.projet).unwrap().len(),
        1,
        "l'essai est parti seul"
    );
    c.fermer_et_verifier().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn fais_et_montre_lance_le_complet_sans_carte() {
    let mut c = cadre(Autonomie::FaisEtMontre);
    c.agents.envoyer(CLE, &c.projet, "Montre-moi", &[]).unwrap();
    c.attendre_fin().await;
    assert_eq!(c.cartes_vues(), 0);
    assert_eq!(c.recu("COMPLET"), "Version v1 prête : rendus/v1/16x9.mp4");
    assert_eq!(versions_lister(&c.projet).unwrap().len(), 1);
    c.fermer_et_verifier().await;
}
