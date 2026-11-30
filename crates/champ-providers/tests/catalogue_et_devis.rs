//! Parcours complet : fichier d'exemple → catalogue → devis.

use champ_core::budget::Montant;
use champ_providers::{devis, Catalogue, DemandeDevis, Protocole, Usage};

const EXEMPLE: &str = include_str!("donnees/exemple.toml");

#[test]
fn de_la_description_au_devis() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("exemple.toml"), EXEMPLE).unwrap();
    let (catalogue, avertissements) = Catalogue::charger(Some(dir.path()));
    assert!(avertissements.is_empty(), "{avertissements:?}");

    let f = catalogue.fournisseur("exemple").unwrap();
    assert_eq!(f.protocole, Protocole::Fal);

    let videos = catalogue.par_usage(Usage::Video);
    assert_eq!(videos.len(), 1);
    let (_, modele) = videos[0];
    let demande = DemandeDevis {
        duree_s: Some(8.0),
        ..DemandeDevis::pour(Usage::Video)
    };
    let d = devis(modele, &demande).unwrap();
    assert_eq!(d.montant, Montant(640_000));
    assert_eq!(d.detail, "8 s × 0,08 $/s = 0,64 $");

    let transcription = catalogue.modele("exemple", "ex/transcription-1").unwrap();
    let d = devis(transcription, &DemandeDevis::default()).unwrap();
    assert_eq!(d.montant, Montant::ZERO);
}
