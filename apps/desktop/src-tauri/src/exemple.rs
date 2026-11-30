//! Le projet d'exemple : un projet complet, déjà rendu, livré avec l'app (dossier `exemple/` des
//! ressources) et copié dans le dossier de travail à la demande, sans agent ni pack d'exécution.
//!
//! La copie est atomique : le projet est d'abord construit dans un dossier caché voisin (`.Exemple.copie-…`,
//! ignoré par l'arbre et la surveillance), puis renommé. Un projet « Exemple » déjà là n'est jamais écrasé.

use std::fs;
use std::path::{Path, PathBuf};

use champ_core::projet::{self, SOUS_DOSSIERS};
use tauri::{Manager, State};

use crate::espace::EtatEspace;

/// Nom du dossier du projet d'exemple, dans `projets/`.
const NOM_EXEMPLE: &str = "Exemple";

/// Dossier des projets, dans le dossier de travail.
const DOSSIER_PROJETS: &str = "projets";

/// Copie récursive des dossiers et des fichiers (les liens symboliques sont ignorés).
fn copier_arbre(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(destination)
        .map_err(|e| format!("impossible de créer « {} » : {e}", destination.display()))?;
    let entrees = fs::read_dir(source)
        .map_err(|e| format!("impossible de lire « {} » : {e}", source.display()))?;
    for entree in entrees {
        let entree = entree.map_err(|e| format!("lecture de « {} » : {e}", source.display()))?;
        let type_ = entree
            .file_type()
            .map_err(|e| format!("lecture de « {} » : {e}", entree.path().display()))?;
        let cible = destination.join(entree.file_name());
        if type_.is_dir() {
            copier_arbre(&entree.path(), &cible)?;
        } else if type_.is_file() {
            fs::copy(entree.path(), &cible).map_err(|e| {
                format!("impossible de copier « {} » : {e}", entree.path().display())
            })?;
        }
    }
    Ok(())
}

/// Copie le projet d'exemple de `source` dans `<dossier_travail>/projets/Exemple/` et renvoie son chemin.
///
/// - S'il existe déjà un projet « Exemple » (un dossier avec `projet.json`), il n'est pas touché : son
///   chemin est renvoyé.
/// - Si le nom est pris par autre chose, le projet s'appelle « Exemple 2 », « Exemple 3 »…
///
/// # Erreurs
/// Un message lisible si la source est absente ou si la copie échoue ; rien n'est laissé à moitié copié.
pub fn copier_exemple(source: &Path, dossier_travail: &Path) -> Result<PathBuf, String> {
    if !projet::est_projet(source) {
        return Err(format!(
            "Le projet d'exemple est introuvable (« {} »).",
            source.display()
        ));
    }
    let projets = dossier_travail.join(DOSSIER_PROJETS);
    fs::create_dir_all(&projets)
        .map_err(|e| format!("impossible de créer « {} » : {e}", projets.display()))?;

    let habituel = projets.join(NOM_EXEMPLE);
    if projet::est_projet(&habituel) {
        return Ok(habituel);
    }

    let temporaire = projets.join(format!(".{NOM_EXEMPLE}.copie-{}", std::process::id()));
    let _ = fs::remove_dir_all(&temporaire);
    let copie = copier_arbre(source, &temporaire).and_then(|()| {
        // Les sous-dossiers de base d'un projet existent toujours (git ne garde pas les dossiers vides).
        for sous in SOUS_DOSSIERS {
            let dossier = temporaire.join(sous);
            fs::create_dir_all(&dossier)
                .map_err(|e| format!("impossible de créer « {} » : {e}", dossier.display()))?;
        }
        Ok(())
    });
    if let Err(e) = copie {
        let _ = fs::remove_dir_all(&temporaire);
        return Err(e);
    }

    // `fs::rename` échoue sur un dossier non vide déjà présent : on ne remplace jamais rien.
    let mut numero = 1;
    loop {
        let cible = if numero == 1 {
            habituel.clone()
        } else {
            projets.join(format!("{NOM_EXEMPLE} {numero}"))
        };
        if cible.symlink_metadata().is_err() {
            match fs::rename(&temporaire, &cible) {
                Ok(()) => return Ok(cible),
                Err(_) if cible.symlink_metadata().is_ok() => {} // pris entre-temps : suivant
                Err(e) => {
                    let _ = fs::remove_dir_all(&temporaire);
                    return Err(format!(
                        "impossible d'enregistrer « {} » : {e}",
                        cible.display()
                    ));
                }
            }
        }
        numero += 1;
        if numero > 1000 {
            let _ = fs::remove_dir_all(&temporaire);
            return Err("trop de projets d'exemple dans ce dossier.".into());
        }
    }
}

/// Où est le projet d'exemple : dans les ressources de l'app, sinon (en développement, quand la ressource
/// n'est pas encore copiée) dans les sources du dépôt.
fn source_exemple(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let ressource = app
        .path()
        .resource_dir()
        .map_err(|e| format!("impossible de trouver les ressources de l'app : {e}"))?
        .join("exemple");
    if projet::est_projet(&ressource) {
        return Ok(ressource);
    }
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("exemple");
    if projet::est_projet(&sources) {
        return Ok(sources);
    }
    Err("Le projet d'exemple est introuvable dans cette installation.".into())
}

/// Copie le projet d'exemple dans le dossier de travail (une seule fois) et renvoie son chemin relatif au
/// dossier de travail (`projets/Exemple`), celui que l'interface passe aux autres commandes. L'arbre et
/// l'index le voient par la surveillance du disque, comme tout dossier créé hors de l'app.
#[tauri::command]
pub async fn exemple_ouvrir(
    app: tauri::AppHandle,
    espace: State<'_, EtatEspace>,
) -> Result<String, String> {
    let travail = espace.dossier_travail()?;
    let source = source_exemple(&app)?;
    let copie = tauri::async_runtime::spawn_blocking(move || copier_exemple(&source, &travail))
        .await
        .map_err(|e| format!("la copie du projet d'exemple a été interrompue : {e}"))??;
    espace.chemin_relatif(&copie)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discussion::{ContenuEntree, EntreeDiscussion};
    use champ_core::budget;
    use champ_core::marque_fichiers::polices_css;
    use champ_core::marques;
    use champ_core::projet::{Autonomie, Depart, Format};
    use champ_core::versions;

    fn livre() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("exemple")
    }

    #[test]
    fn copie_dans_projets_exemple() {
        let travail = tempfile::tempdir().unwrap();
        let chemin = copier_exemple(&livre(), travail.path()).unwrap();
        assert_eq!(chemin, travail.path().join("projets/Exemple"));
        assert!(projet::est_projet(&chemin));
        assert!(chemin.join("rendus/v1/16x9.mp4").is_file());
        assert!(chemin.join("sources").is_dir());
        // Rien ne reste du dossier temporaire.
        let restes: Vec<_> = fs::read_dir(travail.path().join("projets"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(restes, vec!["Exemple".to_string()]);
    }

    #[test]
    fn un_exemple_deja_la_nest_pas_ecrase() {
        let travail = tempfile::tempdir().unwrap();
        let premier = copier_exemple(&livre(), travail.path()).unwrap();
        fs::write(premier.join("plan.md"), "retouché").unwrap();
        let second = copier_exemple(&livre(), travail.path()).unwrap();
        assert_eq!(second, premier);
        assert_eq!(
            fs::read_to_string(premier.join("plan.md")).unwrap(),
            "retouché"
        );
        assert!(!travail.path().join("projets/Exemple 2").exists());
    }

    #[test]
    fn un_nom_pris_par_autre_chose_prend_un_suffixe() {
        let travail = tempfile::tempdir().unwrap();
        let projets = travail.path().join("projets");
        fs::create_dir_all(projets.join("Exemple")).unwrap();
        fs::write(projets.join("Exemple/notes.txt"), "à moi").unwrap();
        let chemin = copier_exemple(&livre(), travail.path()).unwrap();
        assert_eq!(chemin, projets.join("Exemple 2"));
        assert!(projet::est_projet(&chemin));
        assert_eq!(
            fs::read_to_string(projets.join("Exemple/notes.txt")).unwrap(),
            "à moi"
        );
        // Un fichier nommé « Exemple » pose le même problème.
        let autre = tempfile::tempdir().unwrap();
        fs::create_dir_all(autre.path().join("projets")).unwrap();
        fs::write(autre.path().join("projets/Exemple"), "x").unwrap();
        let chemin = copier_exemple(&livre(), autre.path()).unwrap();
        assert_eq!(chemin, autre.path().join("projets/Exemple 2"));
    }

    #[test]
    fn source_absente_est_une_erreur_claire() {
        let travail = tempfile::tempdir().unwrap();
        let vide = tempfile::tempdir().unwrap();
        let e = copier_exemple(vide.path(), travail.path()).unwrap_err();
        assert!(e.contains("introuvable"), "{e}");
        assert!(!travail.path().join("projets/Exemple").exists());
    }

    #[test]
    fn le_contenu_livre_est_un_projet_valide() {
        let dossier = livre();

        let p = projet::lire(&dossier).unwrap();
        assert_eq!(p.nom, "Exemple");
        assert_eq!(p.formats, vec![Format::Paysage]);
        assert_eq!(p.depart, Some(Depart::Texte));
        assert_eq!(p.autonomie, Autonomie::ProposeEtAttends);
        assert_eq!(p.marque.as_deref(), Some("Champ Libre"));

        // La marque copiée dans le projet, et sa feuille de polices, sont celles que l'app écrirait.
        let marque = marques::lire(dossier.join("marque")).unwrap();
        assert_eq!(marque.nom, "Champ Libre");
        assert_eq!(
            fs::read_to_string(dossier.join("marque/polices.css")).unwrap(),
            polices_css(&marque)
        );
        for police in &marque.polices {
            for f in &police.fichiers {
                assert!(dossier.join("marque").join(f).is_file(), "{f} manque");
            }
        }
        assert!(dossier.join("marque/logo.svg").is_file());

        // La discussion se relit avec le vrai parseur, ligne à ligne.
        let texte = fs::read_to_string(dossier.join(".champ/discussion.jsonl")).unwrap();
        let entrees: Vec<EntreeDiscussion> = texte
            .lines()
            .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e} : {l}")))
            .collect();
        assert!(entrees.len() >= 8);
        assert!(matches!(
            entrees.first().unwrap().contenu,
            ContenuEntree::Personne { .. }
        ));
        assert!(matches!(
            entrees.last().unwrap().contenu,
            ContenuEntree::Fin { .. }
        ));
        assert!(entrees.iter().any(|e| matches!(
            &e.contenu,
            ContenuEntree::Carte {
                reponse: Some(_),
                ..
            }
        )));

        // Le plan et la composition.
        let plan = fs::read_to_string(dossier.join("plan.md")).unwrap();
        assert!(plan.starts_with("# Champ Libre en 40 secondes"));
        for scene in ["scenes/index.html", "scenes/16x9/index.html"] {
            let html = fs::read_to_string(dossier.join(scene)).unwrap();
            assert!(html.contains("data-duration=\"40\""), "{scene}");
            assert!(
                html.contains("cdn.jsdelivr.net/npm/gsap@3.15.0/"),
                "{scene}"
            );
            assert!(
                !html.contains("/home/") && !html.contains("Documents"),
                "{scene}"
            );
        }

        // La version 1 : fichier lisible, vidéo présente et légère, copie de la composition.
        let versions = versions::lister(&dossier).unwrap();
        assert_eq!(versions.len(), 1);
        let v = &versions[0];
        assert_eq!(v.numero, 1);
        assert_eq!(v.fichiers.len(), 1);
        assert_eq!(v.fichiers[0].format, Format::Paysage);
        let mp4 = dossier.join("rendus/v1").join(&v.fichiers[0].fichier);
        let taille = fs::metadata(&mp4).unwrap().len();
        assert_eq!(Some(taille), v.fichiers[0].taille);
        assert!(taille > 100_000 && taille < 5_000_000, "{taille} octets");
        assert!(dossier.join("rendus/v1/scenes/16x9/index.html").is_file());

        // Aucun coût noté : l'exemple n'a rien dépensé.
        assert!(budget::lire_journal(&dossier).is_empty());
    }
}
