//! Politique d'autonomie : décide si une demande de permission de l'agent passe seule ou est
//! posée à la personne.
//!
//! Tout chemin hors du projet est demandé, quel que soit le niveau. Dans le projet, « Demande-moi
//! tout » ne laisse passer que la lecture, « Propose et attends » y ajoute la modification, et
//! « Fais et montre-moi » laisse tout passer. Une action de genre `Autre` est toujours demandée.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::projet::Autonomie;

/// Genre d'une action de l'agent (indépendant d'ACP : le mapping se fait ailleurs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum GenreAction {
    /// Lire un fichier.
    Lire,
    /// Chercher dans les fichiers.
    Chercher,
    /// Réfléchir (aucun effet sur le disque).
    Reflechir,
    /// Modifier ou créer un fichier.
    Modifier,
    /// Déplacer ou renommer.
    Deplacer,
    /// Supprimer.
    Supprimer,
    /// Exécuter une commande.
    Executer,
    /// Récupérer une page web.
    Recuperer,
    /// Tout autre genre, ou genre inconnu.
    Autre,
}

/// Réponse de la politique.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Decision {
    /// L'action passe sans demander.
    Accepter,
    /// La personne doit décider.
    Demander,
}

/// Décide une demande de permission. Fonction pure : ne touche qu'au disque pour résoudre les
/// liens symboliques.
pub fn decider(
    autonomie: Autonomie,
    projet: &Path,
    genre: GenreAction,
    chemins: &[PathBuf],
) -> Decision {
    use GenreAction::*;
    let racine = resoudre(projet);
    if !chemins.iter().all(|c| dedans(&racine, projet, c)) {
        return Decision::Demander;
    }
    let passe = match autonomie {
        Autonomie::DemandeTout => matches!(genre, Lire | Chercher | Reflechir),
        Autonomie::ProposeEtAttends => matches!(genre, Lire | Chercher | Reflechir | Modifier),
        Autonomie::FaisEtMontre => genre != Autre,
    };
    if passe {
        Decision::Accepter
    } else {
        Decision::Demander
    }
}

/// Le chemin (relatif au projet s'il n'est pas absolu) reste-t-il dans la racine résolue ?
fn dedans(racine: &Path, projet: &Path, chemin: &Path) -> bool {
    let abs = if chemin.is_absolute() {
        chemin.to_path_buf()
    } else {
        projet.join(chemin)
    };
    commence_par(&resoudre(&abs), racine)
}

/// Normalisation lexicale (`.`, `..`) puis résolution des liens symboliques du plus long
/// ancêtre existant ; le reste (fichier pas encore créé) est recollé tel quel.
fn resoudre(chemin: &Path) -> PathBuf {
    let mut n = PathBuf::new();
    for c in chemin.components() {
        match c {
            Component::ParentDir => {
                n.pop();
            }
            Component::CurDir => {}
            c => n.push(c),
        }
    }
    let mut reste: Vec<std::ffi::OsString> = Vec::new();
    let mut courant = n.as_path();
    loop {
        if let Ok(canon) = dunce::canonicalize(courant) {
            let mut res = canon;
            res.extend(reste.iter().rev());
            return res;
        }
        match (courant.parent(), courant.file_name()) {
            (Some(parent), Some(nom)) => {
                reste.push(nom.to_os_string());
                courant = parent;
            }
            _ => return n,
        }
    }
}

/// Préfixe par composants ; insensible à la casse sur macOS et Windows (disques courants).
fn commence_par(chemin: &Path, racine: &Path) -> bool {
    if cfg!(any(target_os = "macos", windows)) {
        let mut c = chemin.components();
        racine.components().all(|r| {
            c.next().is_some_and(|x| {
                x.as_os_str().to_string_lossy().to_lowercase()
                    == r.as_os_str().to_string_lossy().to_lowercase()
            })
        })
    } else {
        chemin.starts_with(racine)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Autonomie::*;
    use Decision::*;
    use GenreAction::*;

    fn projet() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join("sources")).unwrap();
        std::fs::write(t.path().join("sources/a.mp4"), b"x").unwrap();
        t
    }

    fn d(a: Autonomie, p: &Path, g: GenreAction, c: &[&str]) -> Decision {
        let chemins: Vec<PathBuf> = c.iter().map(PathBuf::from).collect();
        decider(a, p, g, &chemins)
    }

    #[test]
    fn demande_tout() {
        let t = projet();
        let p = t.path();
        for g in [Lire, Chercher, Reflechir] {
            assert_eq!(d(DemandeTout, p, g, &["sources/a.mp4"]), Accepter);
        }
        for g in [Modifier, Deplacer, Supprimer, Executer, Recuperer, Autre] {
            assert_eq!(d(DemandeTout, p, g, &["sources/a.mp4"]), Demander);
        }
    }

    #[test]
    fn propose_et_attends() {
        let t = projet();
        let p = t.path();
        for g in [Lire, Chercher, Reflechir, Modifier] {
            assert_eq!(d(ProposeEtAttends, p, g, &["sources/a.mp4"]), Accepter);
        }
        for g in [Deplacer, Supprimer, Executer, Recuperer, Autre] {
            assert_eq!(d(ProposeEtAttends, p, g, &["sources/a.mp4"]), Demander);
        }
    }

    #[test]
    fn fais_et_montre() {
        let t = projet();
        let p = t.path();
        for g in [
            Lire, Chercher, Reflechir, Modifier, Deplacer, Supprimer, Executer, Recuperer,
        ] {
            assert_eq!(d(FaisEtMontre, p, g, &["sources/a.mp4"]), Accepter);
        }
        assert_eq!(d(FaisEtMontre, p, Autre, &["sources/a.mp4"]), Demander);
    }

    #[test]
    fn hors_projet_toujours_demande() {
        let t = projet();
        let p = t.path();
        let dehors = tempfile::tempdir().unwrap();
        let abs = dehors.path().join("x.txt");
        let abs = abs.to_str().unwrap();
        for a in [DemandeTout, ProposeEtAttends, FaisEtMontre] {
            assert_eq!(d(a, p, Lire, &["../autre.txt"]), Demander);
            assert_eq!(d(a, p, Lire, &["sources/../../autre.txt"]), Demander);
            assert_eq!(d(a, p, Lire, &[abs]), Demander);
            // Un seul chemin dehors suffit.
            assert_eq!(d(a, p, Lire, &["sources/a.mp4", abs]), Demander);
        }
    }

    #[test]
    fn point_point_qui_reste_dedans() {
        let t = projet();
        assert_eq!(
            d(
                ProposeEtAttends,
                t.path(),
                Lire,
                &["sources/../sources/./a.mp4"]
            ),
            Accepter
        );
    }

    #[test]
    fn fichier_pas_encore_cree_et_dossier_inexistant() {
        let t = projet();
        let p = t.path();
        assert_eq!(
            d(ProposeEtAttends, p, Modifier, &["rendus/nouveau/v1.mp4"]),
            Accepter
        );
        assert_eq!(
            d(ProposeEtAttends, p, Modifier, &["sources/neuf.txt"]),
            Accepter
        );
    }

    #[test]
    fn chemin_absolu_dans_le_projet() {
        let t = projet();
        let abs = t.path().join("sources/a.mp4");
        assert_eq!(
            d(DemandeTout, t.path(), Lire, &[abs.to_str().unwrap()]),
            Accepter
        );
    }

    #[test]
    fn sans_chemin() {
        let t = projet();
        let p = t.path();
        assert_eq!(d(ProposeEtAttends, p, Modifier, &[]), Accepter);
        assert_eq!(d(FaisEtMontre, p, Supprimer, &[]), Accepter);
        assert_eq!(d(DemandeTout, p, Modifier, &[]), Demander);
        assert_eq!(d(DemandeTout, p, Lire, &[]), Accepter);
    }

    #[cfg(unix)]
    #[test]
    fn lien_symbolique_sortant_est_dehors() {
        let t = projet();
        let dehors = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(dehors.path(), t.path().join("lien")).unwrap();
        let p = t.path();
        for a in [DemandeTout, ProposeEtAttends, FaisEtMontre] {
            assert_eq!(d(a, p, Lire, &["lien/secret.txt"]), Demander);
            assert_eq!(d(a, p, Lire, &["lien"]), Demander);
        }
    }

    #[cfg(unix)]
    #[test]
    fn lien_symbolique_vers_l_interieur_reste_dedans() {
        let t = projet();
        std::os::unix::fs::symlink(t.path().join("sources"), t.path().join("raccourci")).unwrap();
        assert_eq!(
            d(ProposeEtAttends, t.path(), Lire, &["raccourci/a.mp4"]),
            Accepter
        );
    }

    #[cfg(unix)]
    #[test]
    fn projet_lui_meme_derriere_un_lien() {
        let t = projet();
        let lien = tempfile::tempdir().unwrap();
        let lien = lien.path().join("p");
        std::os::unix::fs::symlink(t.path(), &lien).unwrap();
        assert_eq!(
            d(ProposeEtAttends, &lien, Lire, &["sources/a.mp4"]),
            Accepter
        );
    }
}
