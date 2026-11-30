//! Tests de `proposer_campagne` dans une session, de l'écriture de `plan.md` et du passage de l'image et
//! du carrousel à la demande de rendu.

use std::time::Duration;

use champ_mcp::{PieceCampagne, ReponseCampagne};
use tempfile::TempDir;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::tests::etat_de_test_avec;
use super::*;

const DELAI: Duration = Duration::from_secs(20);

struct Banc {
    _tmp: TempDir,
    projet: PathBuf,
    etat: Arc<ProjetEtat>,
    rx: UnboundedReceiver<Sortie>,
}

fn banc() -> Banc {
    let tmp = TempDir::new().unwrap();
    let (projet, _) = projet::creer_projet(tmp.path(), "Film").unwrap();
    let (tx, rx) = unbounded_channel();
    let etat = etat_de_test_avec(
        &projet,
        Arc::new(move |s| {
            let _ = tx.send(s);
        }),
    );
    Banc {
        _tmp: tmp,
        projet,
        etat,
        rx,
    }
}

fn piece(genre: GenrePiece, libelle: &str, format: Option<Format>) -> PieceCampagne {
    PieceCampagne {
        genre,
        libelle: libelle.into(),
        format,
        duree_s: None,
        diapositives: None,
        detail: None,
    }
}

fn campagne() -> PropositionCampagne {
    PropositionCampagne {
        titre: "Lancement".into(),
        brief: "Annoncer l'offre de printemps.".into(),
        pieces: vec![
            PieceCampagne {
                duree_s: Some(45),
                ..piece(GenrePiece::Video, "Film", Some(Format::Paysage))
            },
            piece(GenrePiece::Format, "Story", Some(Format::Vertical)),
            piece(GenrePiece::Format, "Carré", Some(Format::Carre)),
            PieceCampagne {
                diapositives: Some(5),
                ..piece(
                    GenrePiece::Carrousel,
                    "Les 5 points",
                    Some(Format::Portrait),
                )
            },
            piece(GenrePiece::Image, "Visuel", Some(Format::Carre)),
        ],
        note: None,
    }
}

async fn proposer(
    b: &mut Banc,
    c: PropositionCampagne,
    r: ReponseCampagne,
) -> (Result<String, String>, ContenuCarte) {
    let etat = b.etat.clone();
    let tache = tokio::spawn(async move { etat.proposer_campagne(c).await });
    let carte = loop {
        match tokio::time::timeout(DELAI, b.rx.recv()).await.unwrap() {
            Some(Sortie::Carte(c)) => break c.carte,
            Some(_) => {}
            None => panic!("pas de carte"),
        }
    };
    b.etat
        .repondre(&carte.id, ReponseCarte::Campagne(r))
        .unwrap();
    (tache.await.unwrap(), carte.contenu)
}

#[tokio::test]
async fn campagne_validee_met_a_jour_les_formats_et_plan_md() {
    let mut b = banc();
    let avant = projet::lire(&b.projet).unwrap().formats;
    assert_eq!(avant, vec![Format::Paysage]);
    let (texte, contenu) = proposer(
        &mut b,
        campagne(),
        ReponseCampagne {
            validee: true,
            // La story est retirée.
            gardees: vec![0, 2, 3, 4],
            remarque: None,
        },
    )
    .await;
    assert!(matches!(contenu, ContenuCarte::Campagne(c) if c.titre == "Lancement"));
    let texte = texte.unwrap();
    assert!(texte.contains("elle a retiré : 2 (Story)"), "{texte}");
    assert!(
        texte.contains("Formats ajoutés à projet.json : 1:1."),
        "{texte}"
    );
    assert!(texte.contains("plan.md"), "{texte}");
    // Les autres formats restent, celui de la pièce retirée n'est pas ajouté.
    assert_eq!(
        projet::lire(&b.projet).unwrap().formats,
        vec![Format::Paysage, Format::Carre]
    );
    let plan = std::fs::read_to_string(b.projet.join("plan.md")).unwrap();
    assert!(plan.starts_with("# Campagne : Lancement\n"), "{plan}");
    assert!(plan.contains("Pièces gardées (4 sur 5)"), "{plan}");
    assert!(
        plan.contains("- Les 5 points (Carrousel, 4:5, 5 diapositives)"),
        "{plan}"
    );
    assert!(plan.contains("Pièces retirées : Story."), "{plan}");
}

#[tokio::test]
async fn campagne_refusee_ne_change_rien() {
    let mut b = banc();
    let (texte, _) = proposer(
        &mut b,
        campagne(),
        ReponseCampagne {
            validee: false,
            gardees: vec![0, 1],
            remarque: Some("Trop long".into()),
        },
    )
    .await;
    let texte = texte.unwrap();
    assert!(
        texte.contains("refuse") && texte.contains("Trop long"),
        "{texte}"
    );
    assert_eq!(
        projet::lire(&b.projet).unwrap().formats,
        vec![Format::Paysage]
    );
    assert!(!b.projet.join("plan.md").exists());
}

#[test]
fn plan_md_garde_la_campagne_et_la_campagne_garde_le_plan() {
    let d = TempDir::new().unwrap();
    let maintenant = OffsetDateTime::from_unix_timestamp(1_795_000_000).unwrap();
    let reponse_plan = ReponsePlan {
        validee: true,
        etapes_gardees: vec![0],
        remarque: None,
        retouches: vec![],
    };
    let plan = PropositionPlan {
        titre: "Teaser".into(),
        etapes: vec![champ_mcp::EtapePlan {
            libelle: "Accroche".into(),
            duree_s: None,
            cochee: true,
            debut_s: None,
            source: None,
            voix_off: None,
            visuel: None,
        }],
        note: None,
        cible_s: None,
    };
    ecrire_plan_md(d.path(), &plan, &reponse_plan, maintenant).unwrap();
    let rc = ReponseCampagne {
        validee: true,
        gardees: vec![0, 4],
        remarque: None,
    };
    ecrire_campagne_md(d.path(), &campagne(), &rc, maintenant).unwrap();
    let t = std::fs::read_to_string(d.path().join("plan.md")).unwrap();
    assert!(
        t.starts_with("# Teaser\n") && t.contains("# Campagne : Lancement"),
        "{t}"
    );
    // Une deuxième campagne remplace la première, le plan reste.
    ecrire_campagne_md(d.path(), &campagne(), &rc, maintenant).unwrap();
    let t = std::fs::read_to_string(d.path().join("plan.md")).unwrap();
    assert_eq!(t.matches("# Campagne : ").count(), 1, "{t}");
    assert!(t.starts_with("# Teaser\n"));
    // Un nouveau plan garde la campagne.
    ecrire_plan_md(d.path(), &plan, &reponse_plan, maintenant).unwrap();
    let t = std::fs::read_to_string(d.path().join("plan.md")).unwrap();
    assert!(
        t.starts_with("# Teaser\n") && t.contains("# Campagne : Lancement"),
        "{t}"
    );
    assert_eq!(t.matches("# Campagne : ").count(), 1, "{t}");
}

fn demande(image: bool, carrousel: bool) -> DemandeRendre {
    DemandeRendre {
        genre: GenreDemande::Complet {
            qualite: QualiteDemandee::Hd1080,
        },
        formats: None,
        note: None,
        sous_titres: None,
        clips: vec![],
        image,
        carrousel,
    }
}

#[test]
fn la_demande_de_rendu_recoit_l_image_et_le_carrousel() {
    let d = demande_de_rendu(demande(true, true), &[Format::Paysage]).unwrap();
    assert!(d.image && d.carrousel);
    assert_eq!(d.formats, vec![Format::Paysage]);
    // Sans vidéo : que des pièces image et carrousel.
    let d = demande_de_rendu(demande(true, false), &[]).unwrap();
    assert!(d.image && !d.carrousel && d.formats.is_empty());
    // Un essai n'en tire jamais.
    let mut essai = demande(true, true);
    essai.genre = GenreDemande::Essai { secondes: 5 };
    let d = demande_de_rendu(essai, &[Format::Paysage]).unwrap();
    assert!(!d.image && !d.carrousel);
}

#[test]
fn le_controle_de_charte_n_est_pas_fait_sans_marque() {
    let b = banc();
    assert!(b.etat.controle_charte(&[], &[], true, true).is_none());
}
