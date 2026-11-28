//! Opérations sur le disque : créer, renommer, déplacer, supprimer.
//!
//! Chacune renvoie le nouveau chemin relatif (séparateur `/`). Aucune n'écrase un
//! élément existant, et aucune ne touche à la racine elle-même.

use std::ffi::OsStr;
use std::fs;
use std::path::Path;

use crate::erreur::{ErreurFs, Resultat};
use crate::nom::valider_nom;
use crate::racine::Racine;

/// Le disque ignore-t-il la casse ? Oui sous macOS et Windows.
const CASSE_IGNOREE: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// Vrai si `nom` est déjà pris dans `dossier`. `ignorer` désigne l'élément en cours
/// de renommage, qui ne compte pas comme un conflit avec lui-même.
fn nom_pris(dossier: &Path, nom: &str, ignorer: Option<&OsStr>) -> Resultat<bool> {
    if !CASSE_IGNOREE {
        return Ok(fs::symlink_metadata(dossier.join(nom)).is_ok());
    }
    let nom_min = nom.to_lowercase();
    let lecture = fs::read_dir(dossier)
        .map_err(|e| ErreurFs::io(format!("lecture de {}", dossier.display()), e))?;
    Ok(lecture.flatten().any(|e| {
        let n = e.file_name();
        Some(n.as_os_str()) != ignorer && n.to_string_lossy().to_lowercase() == nom_min
    }))
}

fn conflit(nom: &str) -> ErreurFs {
    ErreurFs::DejaExistant {
        genre: "Un élément",
        nom: nom.to_string(),
    }
}

/// Résout un élément qui doit exister et n'est pas la racine.
fn existant(racine: &Racine, relatif: &str) -> Resultat<std::path::PathBuf> {
    let chemin = racine.resoudre(relatif)?;
    if racine.est_racine(&chemin) {
        return Err(ErreurFs::RacineProtegee);
    }
    if fs::symlink_metadata(&chemin).is_err() {
        return Err(ErreurFs::Introuvable(relatif.to_string()));
    }
    Ok(chemin)
}

/// Résout un dossier de destination existant.
fn dossier_existant(racine: &Racine, relatif: &str) -> Resultat<std::path::PathBuf> {
    let chemin = racine.resoudre(relatif)?;
    if !chemin.is_dir() {
        return Err(if chemin.exists() {
            ErreurFs::PasUnDossier(relatif.to_string())
        } else {
            ErreurFs::Introuvable(relatif.to_string())
        });
    }
    Ok(chemin)
}

fn nom_de(chemin: &Path) -> Resultat<&OsStr> {
    chemin
        .file_name()
        .ok_or_else(|| ErreurFs::CheminInvalide(chemin.display().to_string()))
}

/// Crée un dossier `nom` dans `parent` et renvoie son chemin relatif.
///
/// Refuse un nom invalide ou déjà pris.
pub fn creer_dossier(racine: &Racine, parent: &str, nom: &str) -> Resultat<String> {
    valider_nom(nom)?;
    let dossier = dossier_existant(racine, parent)?;
    if nom_pris(&dossier, nom, None)? {
        return Err(ErreurFs::DejaExistant {
            genre: "Un dossier",
            nom: nom.to_string(),
        });
    }
    let cible = dossier.join(nom);
    fs::create_dir(&cible).map_err(|e| ErreurFs::io(format!("création de « {nom} »"), e))?;
    racine.relatif(&cible)
}

/// Renomme l'élément `chemin` en `nouveau_nom` (même dossier) et renvoie son
/// nouveau chemin relatif.
///
/// Un renommage qui ne change que la casse (`atelier` vers `Atelier`) est accepté,
/// y compris sur les disques qui ignorent la casse.
pub fn renommer(racine: &Racine, chemin: &str, nouveau_nom: &str) -> Resultat<String> {
    valider_nom(nouveau_nom)?;
    let source = existant(racine, chemin)?;
    let ancien = nom_de(&source)?.to_os_string();
    let parent = source
        .parent()
        .ok_or_else(|| ErreurFs::CheminInvalide(chemin.to_string()))?;
    let cible = parent.join(nouveau_nom);
    if ancien == OsStr::new(nouveau_nom) {
        return racine.relatif(&source);
    }
    if nom_pris(parent, nouveau_nom, Some(&ancien))? {
        return Err(conflit(nouveau_nom));
    }
    fs::rename(&source, &cible)
        .map_err(|e| ErreurFs::io(format!("renommage de « {chemin} »"), e))?;
    racine.relatif(&cible)
}

/// Déplace l'élément `chemin` dans le dossier `nouveau_parent` et renvoie son
/// nouveau chemin relatif.
///
/// Refuse de déplacer un dossier dans lui-même ou dans un de ses descendants.
pub fn deplacer(racine: &Racine, chemin: &str, nouveau_parent: &str) -> Resultat<String> {
    let source = existant(racine, chemin)?;
    let destination = dossier_existant(racine, nouveau_parent)?;
    let nom = nom_de(&source)?.to_os_string();
    let est_dossier = fs::symlink_metadata(&source)?.is_dir();
    if est_dossier && destination.starts_with(&source) {
        return Err(ErreurFs::DeplacementDansSoiMeme);
    }
    let cible = destination.join(&nom);
    if source.parent() == Some(destination.as_path()) {
        return racine.relatif(&source);
    }
    let nom_txt = nom.to_string_lossy();
    if nom_pris(&destination, &nom_txt, None)? {
        return Err(ErreurFs::DejaExistant {
            genre: if est_dossier {
                "Un dossier"
            } else {
                "Un fichier"
            },
            nom: nom_txt.into_owned(),
        });
    }
    fs::rename(&source, &cible)
        .map_err(|e| ErreurFs::io(format!("déplacement de « {chemin} »"), e))?;
    racine.relatif(&cible)
}

/// Envoie l'élément `chemin` à la corbeille du système. Rien n'est supprimé
/// définitivement : la personne peut le récupérer depuis la corbeille.
///
/// Renvoie le chemin relatif du dossier qui le contenait.
pub fn supprimer(racine: &Racine, chemin: &str) -> Resultat<String> {
    let source = existant(racine, chemin)?;
    let parent = source
        .parent()
        .ok_or_else(|| ErreurFs::CheminInvalide(chemin.to_string()))?
        .to_path_buf();
    trash::delete(&source).map_err(|e| ErreurFs::Corbeille {
        chemin: chemin.to_string(),
        detail: e.to_string(),
    })?;
    racine.relatif(&parent)
}

impl From<std::io::Error> for ErreurFs {
    fn from(e: std::io::Error) -> Self {
        ErreurFs::io("accès au disque", e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{create_dir_all, write};
    use tempfile::TempDir;

    fn cadre() -> (TempDir, Racine) {
        let t = TempDir::new().unwrap();
        create_dir_all(t.path().join("projets/client")).unwrap();
        create_dir_all(t.path().join("marques")).unwrap();
        write(t.path().join("projets/note.txt"), "x").unwrap();
        let r = Racine::ouvrir(t.path()).unwrap();
        (t, r)
    }

    #[test]
    fn creer_un_dossier() {
        let (t, r) = cadre();
        assert_eq!(
            creer_dossier(&r, "projets", "Nouveau").unwrap(),
            "projets/Nouveau"
        );
        assert!(t.path().join("projets/Nouveau").is_dir());
        assert_eq!(creer_dossier(&r, "", "racine").unwrap(), "racine");
        assert_eq!(
            creer_dossier(&r, "projets/client", "a").unwrap(),
            "projets/client/a"
        );
    }

    #[test]
    fn creer_refuse_existant_nom_invalide_et_parent_absent() {
        let (_t, r) = cadre();
        let e = creer_dossier(&r, "projets", "client").unwrap_err();
        assert_eq!(e.to_string(), "Un dossier « client » existe déjà ici.");
        assert!(matches!(
            creer_dossier(&r, "projets", "note.txt"),
            Err(ErreurFs::DejaExistant { .. })
        ));
        assert!(matches!(
            creer_dossier(&r, "projets", "a/b"),
            Err(ErreurFs::NomInvalide { .. })
        ));
        assert!(matches!(
            creer_dossier(&r, "projets", "CON"),
            Err(ErreurFs::NomInvalide { .. })
        ));
        assert!(matches!(
            creer_dossier(&r, "absent", "x"),
            Err(ErreurFs::Introuvable(_))
        ));
        assert!(matches!(
            creer_dossier(&r, "projets/note.txt", "x"),
            Err(ErreurFs::PasUnDossier(_))
        ));
    }

    #[test]
    fn renommer_un_dossier() {
        let (t, r) = cadre();
        assert_eq!(
            renommer(&r, "projets/client", "Client 2").unwrap(),
            "projets/Client 2"
        );
        assert!(t.path().join("projets/Client 2").is_dir());
        assert!(!t.path().join("projets/client").exists());
    }

    #[test]
    fn renommer_en_changeant_seulement_la_casse() {
        let (t, r) = cadre();
        assert_eq!(
            renommer(&r, "projets/client", "Client").unwrap(),
            "projets/Client"
        );
        let noms: Vec<_> = fs::read_dir(t.path().join("projets"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert!(noms.contains(&"Client".to_string()));
        assert!(!noms.contains(&"client".to_string()));
        // Même nom : rien à faire, pas d'erreur.
        assert_eq!(
            renommer(&r, "projets/Client", "Client").unwrap(),
            "projets/Client"
        );
    }

    #[test]
    fn renommer_refuse_ecrasement_et_nom_invalide() {
        let (_t, r) = cadre();
        let e = renommer(&r, "projets/client", "note.txt").unwrap_err();
        assert!(matches!(e, ErreurFs::DejaExistant { .. }));
        assert_eq!(e.to_string(), "Un élément « note.txt » existe déjà ici.");
        assert!(matches!(
            renommer(&r, "projets/client", "a|b"),
            Err(ErreurFs::NomInvalide { .. })
        ));
        assert!(matches!(
            renommer(&r, "projets/client", ""),
            Err(ErreurFs::NomInvalide { .. })
        ));
        assert!(matches!(
            renommer(&r, "projets/absent", "x"),
            Err(ErreurFs::Introuvable(_))
        ));
    }

    #[test]
    fn renommer_est_insensible_a_la_casse_selon_le_systeme() {
        let (_t, r) = cadre();
        let res = renommer(&r, "marques", "PROJETS");
        if CASSE_IGNOREE {
            assert!(matches!(res, Err(ErreurFs::DejaExistant { .. })));
        } else {
            assert_eq!(res.unwrap(), "PROJETS");
        }
    }

    #[test]
    fn deplacer_un_dossier_et_un_fichier() {
        let (t, r) = cadre();
        assert_eq!(
            deplacer(&r, "projets/client", "marques").unwrap(),
            "marques/client"
        );
        assert!(t.path().join("marques/client").is_dir());
        assert_eq!(deplacer(&r, "projets/note.txt", "").unwrap(), "note.txt");
        assert!(t.path().join("note.txt").is_file());
        // Même parent : sans effet.
        assert_eq!(
            deplacer(&r, "marques/client", "marques").unwrap(),
            "marques/client"
        );
    }

    #[test]
    fn deplacer_refuse_soi_meme_descendant_et_ecrasement() {
        let (t, r) = cadre();
        create_dir_all(t.path().join("projets/client/sous/profond")).unwrap();
        assert!(matches!(
            deplacer(&r, "projets", "projets"),
            Err(ErreurFs::DeplacementDansSoiMeme)
        ));
        assert!(matches!(
            deplacer(&r, "projets", "projets/client/sous/profond"),
            Err(ErreurFs::DeplacementDansSoiMeme)
        ));
        create_dir_all(t.path().join("marques/client")).unwrap();
        assert!(matches!(
            deplacer(&r, "projets/client", "marques"),
            Err(ErreurFs::DejaExistant { .. })
        ));
        assert!(matches!(
            deplacer(&r, "projets/client", "absent"),
            Err(ErreurFs::Introuvable(_))
        ));
        assert!(matches!(
            deplacer(&r, "projets/client", "projets/note.txt"),
            Err(ErreurFs::PasUnDossier(_))
        ));
    }

    #[test]
    fn la_racine_est_protegee() {
        let (_t, r) = cadre();
        assert!(matches!(
            renommer(&r, "", "x"),
            Err(ErreurFs::RacineProtegee)
        ));
        assert!(matches!(
            renommer(&r, ".", "x"),
            Err(ErreurFs::RacineProtegee)
        ));
        assert!(matches!(
            deplacer(&r, "", "marques"),
            Err(ErreurFs::RacineProtegee)
        ));
        assert!(matches!(supprimer(&r, ""), Err(ErreurFs::RacineProtegee)));
    }

    #[test]
    fn chemins_refuses() {
        let (t, r) = cadre();
        let absolu = t.path().join("projets").display().to_string();
        for chemin in [
            "../x",
            "projets/../../x",
            "projets/..",
            "/etc",
            absolu.as_str(),
            "a\\b",
        ] {
            assert!(
                matches!(renommer(&r, chemin, "z"), Err(ErreurFs::CheminInvalide(_))),
                "{chemin}"
            );
            assert!(
                matches!(deplacer(&r, chemin, ""), Err(ErreurFs::CheminInvalide(_))),
                "{chemin}"
            );
            assert!(
                matches!(supprimer(&r, chemin), Err(ErreurFs::CheminInvalide(_))),
                "{chemin}"
            );
            assert!(
                matches!(
                    creer_dossier(&r, chemin, "z"),
                    Err(ErreurFs::CheminInvalide(_))
                ),
                "{chemin}"
            );
        }
        assert!(matches!(
            deplacer(&r, "projets/client", "../.."),
            Err(ErreurFs::CheminInvalide(_))
        ));
        assert!(t.path().join("projets/client").is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn les_liens_qui_sortent_sont_refuses() {
        use std::os::unix::fs::symlink;
        let dehors = TempDir::new().unwrap();
        create_dir_all(dehors.path().join("d")).unwrap();
        let (t, r) = cadre();
        symlink(dehors.path().join("d"), t.path().join("evasion")).unwrap();
        assert!(matches!(
            creer_dossier(&r, "evasion", "x"),
            Err(ErreurFs::HorsRacine(_))
        ));
        assert!(matches!(
            creer_dossier(&r, "evasion/sous", "x"),
            Err(ErreurFs::HorsRacine(_))
        ));
        assert!(matches!(
            renommer(&r, "evasion", "autre"),
            Err(ErreurFs::HorsRacine(_))
        ));
        assert!(matches!(
            supprimer(&r, "evasion"),
            Err(ErreurFs::HorsRacine(_))
        ));
        assert!(matches!(
            deplacer(&r, "projets/client", "evasion"),
            Err(ErreurFs::HorsRacine(_))
        ));
        assert!(!dehors.path().join("d/x").exists());
    }

    #[test]
    fn supprimer_refuse_l_introuvable() {
        let (_t, r) = cadre();
        assert!(matches!(
            supprimer(&r, "projets/absent"),
            Err(ErreurFs::Introuvable(_))
        ));
    }

    /// Envoie vraiment un dossier à la corbeille du système. Ignoré par défaut : un
    /// environnement de CI sans session graphique (conteneur, serveur) n'a souvent
    /// pas de corbeille. À lancer à la main avec `cargo test -- --ignored`.
    #[test]
    #[ignore = "nécessite une corbeille système (absente de la plupart des CI)"]
    fn supprimer_envoie_a_la_corbeille() {
        let (t, r) = cadre();
        assert_eq!(supprimer(&r, "projets/client").unwrap(), "projets");
        assert!(!t.path().join("projets/client").exists());
    }
}
