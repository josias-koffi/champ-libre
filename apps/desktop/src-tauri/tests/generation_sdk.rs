//! Génération par le **vrai** Vercel AI SDK, contre le faux serveur local (aucun vrai fournisseur, aucune vraie
//! clé) : écoute d'une voix et image rangée dans un projet, de bout en bout (choix du modèle, devis, fichier,
//! fiche, journaux).
//!
//! Ces tests sont `#[ignore]` : ils demandent `npm ci` (réseau, registre npm public, environ 30 Mo) avec le
//! `node` et le `npm` du PATH. Si l'un manque, le test s'arrête en le disant. Pour les lancer :
//!
//! ```text
//! CHAMP_DONNEES_TEST=/chemin/donnees-test \
//!   bash ~/.claude/bin/gate.sh cargo test -p champ-libre --test generation_sdk -- --ignored --nocapture
//! ```
//!
//! `CHAMP_DONNEES_TEST` : dossier de données réutilisé d'une fois sur l'autre (le SDK y reste installé).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use champ_core::budget::{self, Montant, StatutCout};
use champ_core::projet;
use champ_libre_lib::fournisseurs::{ecouter_sync, Ecoute, EtatFournisseurs};
use champ_libre_lib::generation::{self, Choix, Contexte, Execution, Issue};
use champ_mcp::{DemandeGenerer, UsageGeneration};
use champ_providers::faux::FauxServeur;
use champ_providers::{configurer_sdk, etat_sdk, installer_sdk, Annulation, EnvironnementSdk};

fn disponible(programme: &str) -> bool {
    Command::new(programme)
        .arg("--version")
        .output()
        .is_ok_and(|s| s.status.success())
}

/// Installe (si besoin) et configure le vrai SDK. `None` : node ou npm absent.
fn sdk() -> Option<()> {
    if !disponible("node") || !disponible("npm") {
        eprintln!("node ou npm absent du PATH : test SDK ignoré");
        return None;
    }
    let (donnees, _t) = match std::env::var_os("CHAMP_DONNEES_TEST") {
        Some(d) => (PathBuf::from(d), None),
        None => {
            let t = tempfile::tempdir().unwrap();
            (t.path().to_path_buf(), Some(t))
        }
    };
    if !etat_sdk(&donnees) {
        installer_sdk(&donnees, Path::new("node"), Path::new("npm"))
            .unwrap_or_else(|e| panic!("installation du SDK : {e}"));
    }
    configurer_sdk(EnvironnementSdk::pour(&donnees, PathBuf::from("node")));
    // `_t` doit vivre jusqu'à la fin du test : on le garde en fuite (processus de test court).
    std::mem::forget(_t);
    Some(())
}

/// Les fichiers de fournisseur livrés, avec l'adresse du faux serveur à la place de la vraie : un fichier
/// personnel de même nom remplace l'intégré.
fn etat(serveur: &FauxServeur, tmp: &Path) -> (EtatFournisseurs, PathBuf) {
    let travail = tmp.join("travail");
    std::fs::create_dir_all(travail.join("fournisseurs")).unwrap();
    let livre = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../crates/champ-providers/fournisseurs/fal.toml");
    let texte = std::fs::read_to_string(livre).unwrap();
    assert!(texte.contains("https://queue.fal.run"));
    std::fs::write(
        travail.join("fournisseurs/fal.toml"),
        texte.replace("https://queue.fal.run", &serveur.adresse),
    )
    .unwrap();
    champ_secrets::utiliser_faux_coffre();
    champ_secrets::enregistrer("fal", &serveur.cle()).unwrap();
    let etat = EtatFournisseurs::nouveau(tmp.join("config"), tmp.join("ecoutes"));
    etat.recharger(Some(&travail));
    assert!(etat.avertissements().is_empty());
    (etat, travail)
}

#[test]
#[ignore = "demande npm ci (réseau) : voir l'en-tête du fichier"]
fn ecouter_une_voix_par_le_vrai_sdk() {
    if sdk().is_none() {
        return;
    }
    let serveur = FauxServeur::demarrer();
    let tmp = tempfile::tempdir().unwrap();
    let (etat, _) = etat(&serveur, tmp.path());
    let Ecoute::Fichier(chemin, r) = ecouter_sync(
        &etat,
        "fal",
        Some("fal-ai/gemini-3.1-flash-tts"),
        "Algieba",
        None,
        true,
        None,
    )
    .unwrap() else {
        panic!("fichier attendu")
    };
    assert!(chemin.is_file(), "{}", chemin.display());
    assert!(!r.depuis_cache && r.devis > Montant::ZERO);
    assert_eq!(etat.journal().lire().len(), 1);
    assert!(!serveur.requetes().is_empty());
}

#[test]
#[ignore = "demande npm ci (réseau) : voir l'en-tête du fichier"]
fn generer_une_image_par_le_vrai_sdk() {
    if sdk().is_none() {
        return;
    }
    let serveur = FauxServeur::demarrer();
    let tmp = tempfile::tempdir().unwrap();
    let (etat, travail) = etat(&serveur, tmp.path());
    let (dossier, _) = projet::creer_projet(&travail, "Film").unwrap();
    let brute = DemandeGenerer {
        usage: UsageGeneration::Image,
        texte: "Un phare sous la tempête".into(),
        fournisseur: None,
        modele: Some("fal-ai/flux-2".into()),
        duree_s: None,
        son: None,
        format: None,
        voix: None,
        images: vec![],
        nom: Some("phare".into()),
        raison: None,
    };
    let catalogue = etat.catalogue();
    let presentes: HashSet<String> = ["fal".to_string()].into();
    let ctx = Contexte {
        dossier: &dossier,
        voix_marque: None,
    };
    let Choix::Retenu(retenu) =
        generation::choisir(&catalogue, &brute, None, &presentes, &ctx).unwrap()
    else {
        panic!("modèle retenu attendu")
    };
    let destination = generation::destination(&dossier, &brute, time::OffsetDateTime::now_utc());
    let issue = generation::executer(
        &Execution {
            dossier: &dossier,
            cle_projet: "Film",
            usage: UsageGeneration::Image,
            brute: &brute,
            retenu: &retenu,
            destination: &destination,
            journal: etat.journal(),
            annulation: &Annulation::new(),
        },
        &mut |_| {},
        None,
    );
    let Issue::Reussie { rel, .. } = issue else {
        panic!("réussite attendue : {issue:?}")
    };
    assert!(rel.starts_with("sources/genere/phare."), "{rel}");
    assert!(dossier.join(&rel).is_file());
    assert!(dossier.join("sources/genere/phare.fiche.json").is_file());
    let lignes = budget::lire_journal(&dossier);
    assert_eq!(lignes.len(), 1);
    assert_eq!(lignes[0].statut, StatutCout::Reussie);
    assert_eq!(etat.journal().lire().len(), 1);
}
