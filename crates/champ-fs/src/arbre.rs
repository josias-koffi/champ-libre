//! Lecture de l'arborescence : l'arbre principal et le contenu d'un dossier.

use std::cmp::Ordering;
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use champ_core::projet::FICHIER_PROJET;
use serde::{Deserialize, Serialize};

use crate::erreur::{ErreurFs, Resultat};
use crate::racine::Racine;

/// Ce qu'est un nœud de l'arbre principal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum GenreNoeud {
    /// Simple dossier de rangement.
    Dossier,
    /// Dossier qui contient un `projet.json`.
    Projet,
}

/// Un dossier ou un projet de l'arbre principal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Noeud {
    /// Nom affiché (dernier segment du chemin).
    pub nom: String,
    /// Chemin relatif à la racine, séparé par `/` sur tous les systèmes (`""` pour la racine).
    pub chemin_relatif: String,
    /// Dossier ou projet.
    pub genre: GenreNoeud,
    /// Sous-éléments, triés. Toujours vide pour un projet : on n'y descend pas.
    pub enfants: Vec<Noeud>,
}

/// L'arbre des dossiers et des projets du dossier de travail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Arbre {
    /// Le nœud de la racine, dont les enfants sont le premier niveau.
    pub racine: Noeud,
}

/// Ce qu'est une entrée d'un dossier listé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum GenreEntree {
    /// Simple dossier.
    Dossier,
    /// Dossier qui contient un `projet.json`.
    Projet,
    /// Fichier.
    Fichier,
}

/// Une ligne du tiroir Fichiers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Entree {
    /// Nom de l'entrée.
    pub nom: String,
    /// Chemin relatif à la racine, séparé par `/`.
    pub chemin_relatif: String,
    /// Dossier, projet ou fichier.
    pub genre: GenreEntree,
    /// Taille en octets (`None` pour un dossier).
    pub taille: Option<u64>,
    /// Date de modification, en millisecondes depuis le 1er janvier 1970.
    pub modifie_ms: Option<u64>,
}

fn est_cache(nom: &str) -> bool {
    nom.starts_with('.')
}

fn est_projet(dossier: &Path) -> bool {
    dossier.join(FICHIER_PROJET).is_file()
}

/// Métadonnées d'une entrée, ou `None` si on doit l'ignorer : illisible, lien cassé,
/// lien qui sort de la racine.
fn metadonnees_sures(racine: &Racine, chemin: &Path) -> Option<Metadata> {
    let lien = fs::symlink_metadata(chemin).ok()?.file_type().is_symlink();
    if lien
        && !dunce::canonicalize(chemin)
            .ok()?
            .starts_with(racine.chemin())
    {
        return None;
    }
    fs::metadata(chemin).ok()
}

/// Comparaison pour l'affichage : insensible à la casse, naturelle (`v2` avant `v10`).
fn comparer_noms(a: &str, b: &str) -> Ordering {
    let (mut ia, mut ib) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ia.peek().copied(), ib.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let na = nombre(&mut ia);
                let nb = nombre(&mut ib);
                let ord = na.len().cmp(&nb.len()).then_with(|| na.cmp(&nb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(ca), Some(cb)) => {
                let ord = ca.to_lowercase().cmp(cb.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                ia.next();
                ib.next();
            }
        }
    }
}

/// Consomme une suite de chiffres et renvoie sa valeur sans zéros de tête.
fn nombre(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(c) = it.next_if(char::is_ascii_digit) {
        s.push(c);
    }
    let sans_zeros = s.trim_start_matches('0');
    sans_zeros.to_string()
}

fn chemin_enfant(parent: &str, nom: &str) -> String {
    if parent.is_empty() {
        nom.to_string()
    } else {
        format!("{parent}/{nom}")
    }
}

/// Parcourt toute la racine et renvoie ses dossiers et ses projets.
///
/// Ignore les entrées cachées (nom commençant par `.`), les fichiers simples et les
/// liens symboliques qui sortent de la racine. Ne descend pas dans un projet.
/// Un sous-dossier illisible apparaît sans enfants plutôt que de faire échouer le scan.
pub fn scanner(racine: &Racine) -> Resultat<Arbre> {
    fs::read_dir(racine.chemin()).map_err(|e| ErreurFs::io("lecture du dossier de travail", e))?;
    let nom = racine
        .chemin()
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut chaine = vec![racine.chemin().to_path_buf()];
    let enfants = scanner_dossier(racine, racine.chemin(), "", &mut chaine);
    Ok(Arbre {
        racine: Noeud {
            nom,
            chemin_relatif: String::new(),
            genre: GenreNoeud::Dossier,
            enfants,
        },
    })
}

/// `chaine` contient les dossiers canoniques déjà traversés, pour ne pas boucler
/// sur un lien symbolique qui pointe vers un ancêtre.
fn scanner_dossier(
    racine: &Racine,
    dossier: &Path,
    relatif: &str,
    chaine: &mut Vec<PathBuf>,
) -> Vec<Noeud> {
    let Ok(lecture) = fs::read_dir(dossier) else {
        return Vec::new();
    };
    let mut noeuds = Vec::new();
    for entree in lecture.flatten() {
        let Some(nom) = entree.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if est_cache(&nom) {
            continue;
        }
        let chemin = entree.path();
        let Some(meta) = metadonnees_sures(racine, &chemin) else {
            continue;
        };
        if !meta.is_dir() {
            continue;
        }
        let chemin_relatif = chemin_enfant(relatif, &nom);
        if est_projet(&chemin) {
            noeuds.push(Noeud {
                nom,
                chemin_relatif,
                genre: GenreNoeud::Projet,
                enfants: Vec::new(),
            });
            continue;
        }
        let Ok(canon) = dunce::canonicalize(&chemin) else {
            continue;
        };
        if chaine.contains(&canon) {
            continue;
        }
        chaine.push(canon);
        let enfants = scanner_dossier(racine, &chemin, &chemin_relatif, chaine);
        chaine.pop();
        noeuds.push(Noeud {
            nom,
            chemin_relatif,
            genre: GenreNoeud::Dossier,
            enfants,
        });
    }
    noeuds.sort_by(|a, b| comparer_noms(&a.nom, &b.nom));
    noeuds
}

/// Liste un seul niveau d'un dossier, fichiers compris (tiroir Fichiers d'un projet).
///
/// `chemin_relatif` vaut `""` pour la racine. Les entrées cachées sont exclues.
pub fn lister(racine: &Racine, chemin_relatif: &str) -> Resultat<Vec<Entree>> {
    let dossier = racine.resoudre(chemin_relatif)?;
    if !dossier.is_dir() {
        return Err(if dossier.exists() {
            ErreurFs::PasUnDossier(chemin_relatif.to_string())
        } else {
            ErreurFs::Introuvable(chemin_relatif.to_string())
        });
    }
    let lecture = fs::read_dir(&dossier)
        .map_err(|e| ErreurFs::io(format!("lecture de « {chemin_relatif} »"), e))?;
    let base = racine.relatif(&dossier)?;
    let mut entrees = Vec::new();
    for entree in lecture.flatten() {
        let Some(nom) = entree.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if est_cache(&nom) {
            continue;
        }
        let chemin = entree.path();
        let Some(meta) = metadonnees_sures(racine, &chemin) else {
            continue;
        };
        let (genre, taille) = if !meta.is_dir() {
            (GenreEntree::Fichier, Some(meta.len()))
        } else if est_projet(&chemin) {
            (GenreEntree::Projet, None)
        } else {
            (GenreEntree::Dossier, None)
        };
        let modifie_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| u64::try_from(d.as_millis()).ok());
        entrees.push(Entree {
            chemin_relatif: chemin_enfant(&base, &nom),
            nom,
            genre,
            taille,
            modifie_ms,
        });
    }
    entrees.sort_by(|a, b| comparer_noms(&a.nom, &b.nom));
    Ok(entrees)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{create_dir_all, write};
    use tempfile::TempDir;

    fn projet(base: &Path, chemin: &str) {
        let d = base.join(chemin);
        create_dir_all(&d).unwrap();
        write(d.join(FICHIER_PROJET), "{}").unwrap();
    }

    fn noms(n: &[Noeud]) -> Vec<&str> {
        n.iter().map(|x| x.nom.as_str()).collect()
    }

    #[test]
    fn tri_naturel_et_insensible_a_la_casse() {
        let mut v = vec!["v10", "b", "V2", "A", "a1", "v1", "a10", "a2"];
        v.sort_by(|a, b| comparer_noms(a, b));
        assert_eq!(v, ["A", "a1", "a2", "a10", "b", "v1", "V2", "v10"]);
    }

    #[test]
    fn scan_projets_imbriques_sans_descendre_dans_un_projet() {
        let t = TempDir::new().unwrap();
        let b = t.path();
        projet(b, "projets/Atelier Lumen/Campagne/spot");
        projet(b, "projets/formation");
        create_dir_all(b.join("projets/formation/scenes/interne")).unwrap();
        projet(b, "projets/formation/scenes/interne/faux-projet");
        create_dir_all(b.join("marques/lumen")).unwrap();
        create_dir_all(b.join("templates")).unwrap();
        write(b.join("CLAUDE.md"), "x").unwrap();
        write(b.join("projets/note.txt"), "x").unwrap();

        let racine = Racine::ouvrir(b).unwrap();
        let arbre = scanner(&racine).unwrap().racine;
        assert_eq!(arbre.chemin_relatif, "");
        assert_eq!(noms(&arbre.enfants), ["marques", "projets", "templates"]);

        let projets = &arbre.enfants[1];
        assert_eq!(noms(&projets.enfants), ["Atelier Lumen", "formation"]);
        let formation = &projets.enfants[1];
        assert_eq!(formation.genre, GenreNoeud::Projet);
        assert_eq!(formation.chemin_relatif, "projets/formation");
        assert!(formation.enfants.is_empty());

        let lumen = &projets.enfants[0];
        assert_eq!(lumen.genre, GenreNoeud::Dossier);
        let campagne = &lumen.enfants[0];
        assert_eq!(campagne.chemin_relatif, "projets/Atelier Lumen/Campagne");
        let spot = &campagne.enfants[0];
        assert_eq!(spot.genre, GenreNoeud::Projet);
        assert_eq!(spot.chemin_relatif, "projets/Atelier Lumen/Campagne/spot");
    }

    #[test]
    fn scan_ignore_caches_et_champ() {
        let t = TempDir::new().unwrap();
        create_dir_all(t.path().join(".champ/x")).unwrap();
        create_dir_all(t.path().join(".git")).unwrap();
        create_dir_all(t.path().join("visible/.cache")).unwrap();
        let racine = Racine::ouvrir(t.path()).unwrap();
        let arbre = scanner(&racine).unwrap().racine;
        assert_eq!(noms(&arbre.enfants), ["visible"]);
        assert!(arbre.enfants[0].enfants.is_empty());
    }

    #[test]
    fn scan_serialise_en_json() {
        let t = TempDir::new().unwrap();
        projet(t.path(), "p");
        let racine = Racine::ouvrir(t.path()).unwrap();
        let json = serde_json::to_string(&scanner(&racine).unwrap()).unwrap();
        assert!(json.contains("\"genre\":\"projet\""));
        assert!(json.contains("\"chemin_relatif\":\"p\""));
    }

    #[test]
    fn lister_un_niveau_avec_fichiers() {
        let t = TempDir::new().unwrap();
        let b = t.path();
        projet(b, "p");
        create_dir_all(b.join("p/sources/sous")).unwrap();
        write(b.join("p/plan.md"), "abc").unwrap();
        write(b.join("p/.cache"), "x").unwrap();
        write(b.join("p/sources/a.mp4"), "x").unwrap();
        projet(b, "p/imbrique");

        let racine = Racine::ouvrir(b).unwrap();
        let e = lister(&racine, "p").unwrap();
        let vue: Vec<_> = e.iter().map(|x| (x.nom.as_str(), x.genre)).collect();
        assert_eq!(
            vue,
            [
                ("imbrique", GenreEntree::Projet),
                ("plan.md", GenreEntree::Fichier),
                ("projet.json", GenreEntree::Fichier),
                ("sources", GenreEntree::Dossier),
            ]
        );
        let plan = &e[1];
        assert_eq!(plan.chemin_relatif, "p/plan.md");
        assert_eq!(plan.taille, Some(3));
        assert!(plan.modifie_ms.is_some());
        assert_eq!(e[3].taille, None);

        let racine_liste = lister(&racine, "").unwrap();
        assert_eq!(racine_liste.len(), 1);
    }

    #[test]
    fn lister_refuse_fichier_introuvable_et_chemins_invalides() {
        let t = TempDir::new().unwrap();
        write(t.path().join("f.txt"), "x").unwrap();
        let racine = Racine::ouvrir(t.path()).unwrap();
        assert!(matches!(
            lister(&racine, "f.txt"),
            Err(ErreurFs::PasUnDossier(_))
        ));
        assert!(matches!(
            lister(&racine, "nope"),
            Err(ErreurFs::Introuvable(_))
        ));
        assert!(matches!(
            lister(&racine, "../x"),
            Err(ErreurFs::CheminInvalide(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn liens_symboliques_qui_sortent_sont_ignores() {
        use std::os::unix::fs::symlink;
        let dehors = TempDir::new().unwrap();
        create_dir_all(dehors.path().join("secret")).unwrap();
        let t = TempDir::new().unwrap();
        create_dir_all(t.path().join("reel")).unwrap();
        symlink(dehors.path().join("secret"), t.path().join("evasion")).unwrap();
        symlink(t.path().join("reel"), t.path().join("alias")).unwrap();
        symlink(t.path(), t.path().join("reel/boucle")).unwrap();
        symlink(t.path().join("absent"), t.path().join("casse")).unwrap();

        let racine = Racine::ouvrir(t.path()).unwrap();
        let arbre = scanner(&racine).unwrap().racine;
        assert_eq!(noms(&arbre.enfants), ["alias", "reel"]);
        // Pas de boucle infinie : le lien vers un ancêtre est ignoré.
        assert!(arbre.enfants[1].enfants.is_empty());
        let l = lister(&racine, "").unwrap();
        assert_eq!(l.len(), 2);
        assert!(matches!(
            lister(&racine, "evasion"),
            Err(ErreurFs::HorsRacine(_))
        ));
    }
}
