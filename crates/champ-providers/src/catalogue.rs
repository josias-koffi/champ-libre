//! Catalogue des fournisseurs : fichiers livrés (intégrés à l'app) et fichiers de la personne.
//!
//! Les fichiers de la personne (`<dossier de travail>/fournisseurs/*.toml`) l'emportent sur un fichier
//! intégré de même nom. Un fichier invalide n'empêche pas les autres : il est listé dans les avertissements.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

use crate::description::{lire_fournisseur, Fournisseur, Modele, Usage};

/// Fichiers livrés : `(nom sans extension, contenu)`. Pour en ajouter un, déposer le fichier dans
/// `fournisseurs/` et ajouter une ligne, par exemple :
/// `("fal", include_str!("../fournisseurs/fal.toml")),`
pub const INTEGRES: &[(&str, &str)] = &[
    ("fal", include_str!("../fournisseurs/fal.toml")),
    ("google", include_str!("../fournisseurs/google.toml")),
    (
        "openrouter",
        include_str!("../fournisseurs/openrouter.toml"),
    ),
];

/// Un fichier qui n'a pas pu être chargé, avec la raison.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AvertissementFichier {
    pub fichier: String,
    pub erreur: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalogue {
    /// Triés par identifiant.
    fournisseurs: Vec<Fournisseur>,
}

impl Catalogue {
    /// Charge les fichiers intégrés puis ceux de la personne (`dossier_personne` = le dossier
    /// `fournisseurs/` à lire, s'il existe).
    pub fn charger(dossier_personne: Option<&Path>) -> (Catalogue, Vec<AvertissementFichier>) {
        Catalogue::charger_avec(INTEGRES, dossier_personne)
    }

    /// Comme `charger`, avec une liste d'intégrés donnée (pour les tests).
    pub fn charger_avec(
        integres: &[(&str, &str)],
        dossier_personne: Option<&Path>,
    ) -> (Catalogue, Vec<AvertissementFichier>) {
        let mut par_id: BTreeMap<String, Fournisseur> = BTreeMap::new();
        let mut avertissements = Vec::new();

        for (id, texte) in integres {
            let fichier = format!("{id}.toml (intégré)");
            match lire_fournisseur(id, &fichier, texte) {
                Ok(f) => {
                    par_id.insert(f.id.clone(), f);
                }
                Err(e) => avertissements.push(AvertissementFichier {
                    fichier,
                    erreur: e.to_string(),
                }),
            }
        }

        if let Some(dossier) = dossier_personne {
            let (fichiers, mut erreurs) = lister_toml(dossier);
            avertissements.append(&mut erreurs);
            for chemin in fichiers {
                let nom_fichier = chemin
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let id = chemin
                    .file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let resultat = std::fs::read_to_string(&chemin)
                    .map_err(|e| e.to_string())
                    .and_then(|texte| {
                        lire_fournisseur(&id, &nom_fichier, &texte).map_err(|e| e.to_string())
                    });
                match resultat {
                    Ok(f) => {
                        par_id.insert(f.id.clone(), f);
                    }
                    Err(erreur) => avertissements.push(AvertissementFichier {
                        fichier: nom_fichier,
                        erreur,
                    }),
                }
            }
        }

        (
            Catalogue {
                fournisseurs: par_id.into_values().collect(),
            },
            avertissements,
        )
    }

    pub fn fournisseurs(&self) -> &[Fournisseur] {
        &self.fournisseurs
    }

    pub fn fournisseur(&self, id: &str) -> Option<&Fournisseur> {
        self.fournisseurs.iter().find(|f| f.id == id)
    }

    pub fn modele(&self, fournisseur: &str, modele: &str) -> Option<&Modele> {
        self.fournisseur(fournisseur)?.modele(modele)
    }

    /// Tous les modèles d'un usage, avec leur fournisseur, dans l'ordre du catalogue.
    pub fn par_usage(&self, usage: Usage) -> Vec<(&Fournisseur, &Modele)> {
        self.fournisseurs
            .iter()
            .flat_map(|f| {
                f.modeles
                    .iter()
                    .filter(move |m| m.usage == usage)
                    .map(move |m| (f, m))
            })
            .collect()
    }
}

/// Les `*.toml` d'un dossier, triés ; un dossier absent n'est pas une erreur.
fn lister_toml(dossier: &Path) -> (Vec<std::path::PathBuf>, Vec<AvertissementFichier>) {
    let entrees = match std::fs::read_dir(dossier) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (vec![], vec![]),
        Err(e) => {
            return (
                vec![],
                vec![AvertissementFichier {
                    fichier: dossier.display().to_string(),
                    erreur: format!("dossier illisible ({e})"),
                }],
            )
        }
    };
    let mut fichiers: Vec<_> = entrees
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "toml"))
        .collect();
    fichiers.sort();
    (fichiers, vec![])
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXEMPLE: &str = include_str!("../tests/donnees/exemple.toml");

    #[test]
    fn dossier_personnel_absent() {
        let (seul, a) = Catalogue::charger(None);
        assert!(a.is_empty());
        let (c, a) = Catalogue::charger(Some(Path::new("/chemin/qui/n/existe/pas")));
        assert!(a.is_empty());
        assert_eq!(c, seul);
    }

    #[test]
    fn integre_puis_surcharge_personnelle() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("exemple.toml"),
            EXEMPLE.replace("Exemple Vidéo", "Ma version"),
        )
        .unwrap();
        let (c, a) = Catalogue::charger_avec(&[("exemple", EXEMPLE)], None);
        assert!(a.is_empty());
        assert_eq!(c.fournisseur("exemple").unwrap().nom, "Exemple Vidéo");
        let (c, a) = Catalogue::charger_avec(&[("exemple", EXEMPLE)], Some(dir.path()));
        assert!(a.is_empty());
        assert_eq!(c.fournisseurs().len(), 1);
        assert_eq!(c.fournisseur("exemple").unwrap().nom, "Ma version");
    }

    #[test]
    fn fichier_personnel_invalide_liste_a_part() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("casse.toml"), "nom = ").unwrap();
        std::fs::write(
            dir.path().join("mauvais-protocole.toml"),
            EXEMPLE.replace("\"fal\"", "\"inconnu\""),
        )
        .unwrap();
        std::fs::write(dir.path().join("bon.toml"), EXEMPLE).unwrap();
        std::fs::write(dir.path().join("notes.txt"), "ignoré").unwrap();
        let (c, a) = Catalogue::charger_avec(&[], Some(dir.path()));
        assert_eq!(c.fournisseurs().len(), 1);
        assert!(c.fournisseur("bon").is_some());
        let fichiers: Vec<_> = a.iter().map(|w| w.fichier.as_str()).collect();
        assert_eq!(fichiers, ["casse.toml", "mauvais-protocole.toml"]);
        assert!(a[1].erreur.contains("protocoles connus"));
    }

    #[test]
    fn integre_invalide_est_un_avertissement() {
        let (c, a) = Catalogue::charger_avec(&[("vide", "")], None);
        assert!(c.fournisseurs().is_empty());
        assert!(a[0].fichier.contains("intégré"));
    }

    #[test]
    fn recherche_par_usage_et_par_id() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("b.toml"), EXEMPLE).unwrap();
        let (c, _) = Catalogue::charger_avec(&[("a", EXEMPLE)], Some(dir.path()));
        let voix = c.par_usage(Usage::Voix);
        assert_eq!(voix.len(), 2);
        assert_eq!((voix[0].0.id.as_str(), voix[1].0.id.as_str()), ("a", "b"));
        assert_eq!(voix[0].1.id, "ex/voix-1");
        assert!(c.modele("a", "ex/image-1").is_some());
        assert!(c.modele("a", "nope").is_none());
        assert!(c.modele("zz", "ex/image-1").is_none());
    }
}
