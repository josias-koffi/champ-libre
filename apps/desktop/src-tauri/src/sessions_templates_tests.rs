//! Tests de `template_lire` et `template_proposer` dans une session : les cartes sont reçues sur le canal de
//! l'émetteur et reçoivent leur réponse comme le ferait l'interface.

use std::path::PathBuf;
use std::time::Duration;

use champ_core::templates::{self, Emplacement, GenreEmplacement};
use champ_core::versions::{self, FichierRendu, OrigineVersion};
use champ_mcp::{PropositionTemplate, ReponseTemplate};
use tempfile::TempDir;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::tests::etat_de_test_avec;
use super::*;

const DELAI: Duration = Duration::from_secs(20);
const PNG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

struct Banc {
    _tmp: TempDir,
    travail: PathBuf,
    projet: PathBuf,
    etat: Arc<ProjetEtat>,
    rx: UnboundedReceiver<Sortie>,
}

/// Un dossier de travail (`marques/`, `templates/`) avec un projet « Film » qui a une composition.
fn banc() -> Banc {
    let tmp = TempDir::new().unwrap();
    let travail = tmp.path().to_path_buf();
    std::fs::create_dir_all(travail.join("marques")).unwrap();
    std::fs::create_dir_all(travail.join("templates")).unwrap();
    let (projet, _) = projet::creer_projet(&travail, "Film").unwrap();
    std::fs::create_dir_all(projet.join("scenes/16x9")).unwrap();
    std::fs::write(projet.join("scenes/16x9/index.html"), "<h1 id=\"titre\"/>").unwrap();
    let (tx, rx) = unbounded_channel();
    let etat = etat_de_test_avec(
        &projet,
        Arc::new(move |s| {
            let _ = tx.send(s);
        }),
    );
    Banc {
        _tmp: tmp,
        travail,
        projet,
        etat,
        rx,
    }
}

fn emplacement(id: &str) -> Emplacement {
    Emplacement {
        id: id.into(),
        genre: GenreEmplacement::Texte,
        description: "Titre de l'épisode".into(),
        ou: "scenes/16x9/index.html, #titre".into(),
        exemple: None,
    }
}

fn proposition(nom: &str) -> PropositionTemplate {
    PropositionTemplate {
        nom: nom.into(),
        description: "Un épisode.".into(),
        emplacements: vec![emplacement("titre"), emplacement("sous-titre")],
        notes: None,
    }
}

fn reponse(enregistre: bool, template: Option<PropositionTemplate>) -> ReponseTemplate {
    ReponseTemplate {
        enregistre,
        template,
        dossier: None,
        remarque: None,
    }
}

/// Lance `template_proposer`, répond à la carte, rend le résultat de l'outil et la carte vue.
async fn proposer(
    b: &mut Banc,
    p: PropositionTemplate,
    r: ReponseTemplate,
) -> (Result<String, String>, ContenuCarte) {
    let etat = b.etat.clone();
    let tache = tokio::spawn(async move { etat.template_proposer(p).await });
    let carte = loop {
        match tokio::time::timeout(DELAI, b.rx.recv()).await.unwrap() {
            Some(Sortie::Carte(c)) => break c.carte,
            Some(_) => {}
            None => panic!("pas de carte"),
        }
    };
    b.etat
        .repondre(&carte.id, ReponseCarte::Template(r))
        .unwrap();
    (tache.await.unwrap(), carte.contenu)
}

#[test]
fn template_lire_sans_template_liste_les_templates_disponibles() {
    let b = banc();
    let t = b.etat.template_lire(None).unwrap();
    assert!(
        t.starts_with("Le projet n'est pas parti d'un template."),
        "{t}"
    );
    assert!(t.contains("aucun template"), "{t}");

    templates::enregistrer_depuis_projet(
        b.travail.join("templates"),
        &b.projet,
        "Série formation",
        "Épisodes de la formation.",
        vec![emplacement("titre")],
        None,
    )
    .unwrap();
    let t = b.etat.template_lire(None).unwrap();
    assert!(t.contains("serie-formation : Série formation"), "{t}");
    assert!(t.contains("Épisodes de la formation."), "{t}");
}

#[test]
fn template_lire_rend_le_template_du_projet_ou_celui_demande() {
    let b = banc();
    templates::enregistrer_depuis_projet(
        b.travail.join("templates"),
        &b.projet,
        "Série formation",
        "Épisodes.",
        vec![emplacement("titre")],
        Some("Garder 40 caractères.".into()),
    )
    .unwrap();
    // Le projet est parti de ce template.
    let mut fiche = projet::lire(&b.projet).unwrap();
    fiche.template = Some("serie-formation".into());
    projet::ecrire(&b.projet, &fiche).unwrap();
    let t = b.etat.template_lire(None).unwrap();
    assert!(t.contains("Template : Série formation"), "{t}");
    assert!(t.contains("titre"), "{t}");
    assert!(t.contains("Garder 40 caractères."), "{t}");
    // Un autre template, par son dossier.
    assert_eq!(b.etat.template_lire(Some("serie-formation")).unwrap(), t);
    // Inconnu, ou pas un nom de dossier.
    let e = b.etat.template_lire(Some("absent")).unwrap_err();
    assert!(
        e.contains("n'existe pas") && e.contains("serie-formation"),
        "{e}"
    );
    assert!(b.etat.template_lire(Some("../x")).is_err());
    // Le template cité par le projet a disparu.
    std::fs::remove_dir_all(b.travail.join("templates/serie-formation")).unwrap();
    let e = b.etat.template_lire(None).unwrap_err();
    assert!(e.contains("n'existe plus"), "{e}");
}

#[tokio::test(flavor = "multi_thread")]
async fn proposition_acceptee_cree_le_template_avec_les_corrections() {
    let mut b = banc();
    // Un rendu en image : il sert d'aperçu.
    let v = versions::reserver(&b.projet, OrigineVersion::Rendu, None).unwrap();
    std::fs::write(
        b.projet.join(format!("rendus/v{}/image.png", v.numero)),
        PNG,
    )
    .unwrap();
    versions::ajouter_fichier(
        &b.projet,
        v.numero,
        FichierRendu {
            format: champ_core::projet::Format::Paysage,
            fichier: "image.png".into(),
            duree_s: None,
            taille: None,
        },
    )
    .unwrap();

    let mut corrige = proposition("Épisode corrigé");
    corrige.description = "Corrigée par la personne.".into();
    corrige.emplacements.remove(1);
    corrige.notes = Some("Une note.".into());
    let (resultat, contenu) =
        proposer(&mut b, proposition("Épisode"), reponse(true, Some(corrige))).await;
    // La carte porte la proposition de l'agent, même dans une session au niveau « confiance ».
    assert!(matches!(contenu, ContenuCarte::Template(p) if p.nom == "Épisode"));
    let texte = resultat.unwrap();
    assert!(texte.contains("templates/episode-corrige"), "{texte}");
    assert!(texte.contains("1 emplacement"), "{texte}");

    let dossier = b.travail.join("templates/episode-corrige");
    let t = templates::lire(&dossier).unwrap();
    assert_eq!(t.nom, "Épisode corrigé");
    assert_eq!(t.description, "Corrigée par la personne.");
    assert_eq!(t.emplacements.len(), 1);
    assert_eq!(t.notes.as_deref(), Some("Une note."));
    assert_eq!(t.depuis_projet.as_deref(), Some("Film"));
    assert!(dossier.join("scenes/16x9/index.html").is_file());
    assert!(dossier.join("apercu.png").is_file());
    assert!(!texte.contains("Pas d'aperçu"), "{texte}");
    // Seules les scènes sont copiées.
    assert!(!dossier.join("rendus").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn proposition_acceptee_sans_rendu_en_image_n_a_pas_d_apercu() {
    let mut b = banc();
    std::fs::create_dir_all(b.projet.join("rendus")).unwrap();
    std::fs::write(b.projet.join("rendus/film.mp4"), "video").unwrap();
    let (resultat, _) = proposer(&mut b, proposition("Épisode"), reponse(true, None)).await;
    let texte = resultat.unwrap();
    assert!(texte.contains("Pas d'aperçu"), "{texte}");
    let dossier = b.travail.join("templates/episode");
    assert_eq!(templates::lire(&dossier).unwrap().emplacements.len(), 2);
    assert!(!dossier.join("apercu.png").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn proposition_refusee_ne_cree_rien() {
    let mut b = banc();
    let mut r = reponse(false, None);
    r.remarque = Some("Pas pour celui-là.".into());
    let (resultat, _) = proposer(&mut b, proposition("Épisode"), r).await;
    let texte = resultat.unwrap();
    assert!(texte.contains("Ne le repropose pas"), "{texte}");
    assert!(texte.contains("Pas pour celui-là."), "{texte}");
    assert_eq!(
        std::fs::read_dir(b.travail.join("templates"))
            .unwrap()
            .count(),
        0
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn nom_deja_pris_dit_de_choisir_un_autre_nom() {
    let mut b = banc();
    templates::enregistrer_depuis_projet(
        b.travail.join("templates"),
        &b.projet,
        "Épisode",
        "Déjà là.",
        vec![],
        None,
    )
    .unwrap();
    let (resultat, _) = proposer(&mut b, proposition("Épisode"), reponse(true, None)).await;
    let e = resultat.unwrap_err();
    assert!(e.contains("occupe déjà le dossier « episode »"), "{e}");
    assert!(e.contains("autre nom"), "{e}");
    // L'existant n'est pas touché.
    assert_eq!(
        templates::lire(b.travail.join("templates/episode"))
            .unwrap()
            .description,
        "Déjà là."
    );
}

#[test]
fn projet_sans_compositions_ne_ouvre_pas_de_carte() {
    let t = TempDir::new().unwrap();
    std::fs::create_dir_all(t.path().join("marques")).unwrap();
    std::fs::create_dir_all(t.path().join("templates")).unwrap();
    let (projet, _) = projet::creer_projet(t.path(), "Vide").unwrap();
    let etat = etat_de_test_avec(&projet, Arc::new(|_| {}));
    let e = tauri::async_runtime::block_on(etat.template_proposer(proposition("X"))).unwrap_err();
    assert!(e.contains("scenes/"), "{e}");
}

#[test]
fn session_de_marque_refuse_les_outils_de_template() {
    let t = TempDir::new().unwrap();
    let (dossier_marque, _) = marques::creer(t.path().join("marques"), "Acme").unwrap();
    let etat = etat_de_test_avec(&dossier_marque, Arc::new(|_| {}));
    for appel in [
        AppelOutil::TemplateLire(champ_mcp::DemandeTemplateLire { template: None }),
        AppelOutil::TemplateProposer(proposition("X")),
    ] {
        let e = tauri::async_runtime::block_on(etat.appel_outil(appel)).unwrap_err();
        assert!(e.contains("session de marque"), "{e}");
    }
}
