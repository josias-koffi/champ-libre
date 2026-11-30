//! Écran « Licences » des Réglages : lit le dossier `THIRD-PARTY-NOTICES` joint à l'installeur.
//!
//! Le dossier est produit par `scripts/notices.mjs` ; il contient un `index.json` et un fichier texte par composant.
//! En dev (build de debug), à défaut du dossier de ressources, on lit celui de `apps/desktop/src-tauri/ressources/`.
//! Absent : liste vide, l'interface affiche « Les licences sont jointes à l'installeur. ».

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

/// Nom du dossier des notices, dans les ressources de l'app.
const DOSSIER_NOTICES: &str = "THIRD-PARTY-NOTICES";
const FICHIER_INDEX: &str = "index.json";
/// Un texte de licence plus gros que ça n'est pas une licence : on le refuse.
const TAILLE_MAX: u64 = 4 * 1024 * 1024;

/// Un composant tiers et sa licence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct Licence {
    pub nom: String,
    pub version: String,
    /// Expression SPDX ou phrase (« SEE LICENSE IN README.md »).
    pub licence: String,
    /// `app`, `embarque`, `interface` ou `telecharge`.
    pub groupe: String,
    /// Chemin relatif au dossier des notices ; absent si le composant n'a pas de texte à lire.
    #[serde(default)]
    #[ts(optional)]
    pub fichier: Option<String>,
}

/// Dossiers où chercher les notices, du plus probable au repli de dev.
fn candidats(app: &AppHandle) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(res) = app.path().resource_dir() {
        v.push(res.join(DOSSIER_NOTICES));
        // Tauri range parfois les ressources déclarées avec un chemin relatif dans `resources/`.
        v.push(res.join("ressources").join(DOSSIER_NOTICES));
    }
    if cfg!(debug_assertions) {
        v.push(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("ressources")
                .join(DOSSIER_NOTICES),
        );
    }
    v
}

/// Premier dossier de notices qui existe vraiment (avec son index).
fn dossier_notices(app: &AppHandle) -> Option<PathBuf> {
    candidats(app)
        .into_iter()
        .find(|d| d.join(FICHIER_INDEX).is_file())
}

/// Lit l'index d'un dossier de notices. Dossier ou index absent ou illisible : liste vide.
fn lire_index(dossier: &Path) -> Vec<Licence> {
    std::fs::read_to_string(dossier.join(FICHIER_INDEX))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Lit un texte de licence. `fichier` est relatif au dossier : pas de chemin absolu, pas de `..`, pas de sortie
/// du dossier (liens symboliques compris).
fn lire_texte(dossier: &Path, fichier: &str) -> Result<String, String> {
    let refus = || format!("« {fichier} » n'est pas un fichier de licence.");
    let relatif = Path::new(fichier);
    let propre = !fichier.is_empty()
        && !fichier.contains(['\\', '\0'])
        && relatif
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
    if !propre {
        return Err(refus());
    }
    let racine = dossier.canonicalize().map_err(|_| refus())?;
    let chemin = racine.join(relatif).canonicalize().map_err(|_| refus())?;
    if !chemin.starts_with(&racine) || !chemin.is_file() {
        return Err(refus());
    }
    let taille = std::fs::metadata(&chemin).map_err(|_| refus())?.len();
    if taille > TAILLE_MAX {
        return Err(refus());
    }
    std::fs::read_to_string(&chemin).map_err(|e| format!("Lecture de la licence impossible : {e}"))
}

/// La liste des licences jointes à l'installeur (vide si le dossier est absent).
#[tauri::command]
pub fn licences_lire(app: AppHandle) -> Vec<Licence> {
    dossier_notices(&app)
        .map(|d| lire_index(&d))
        .unwrap_or_default()
}

/// Le texte d'une licence, d'après le `fichier` de l'index.
#[tauri::command]
pub fn licence_texte(app: AppHandle, fichier: String) -> Result<String, String> {
    let dossier = dossier_notices(&app)
        .ok_or_else(|| "Les licences sont jointes à l'installeur.".to_string())?;
    lire_texte(&dossier, &fichier)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dossier() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join("notices/interface")).unwrap();
        std::fs::write(
            t.path().join("notices/index.json"),
            r#"[{"nom":"react","version":"19.0.0","licence":"MIT","groupe":"interface","fichier":"interface/react@19.0.0.txt"},
               {"nom":"Node.js","version":"24","licence":"MIT","groupe":"telecharge"}]"#,
        )
        .unwrap();
        std::fs::write(
            t.path().join("notices/interface/react@19.0.0.txt"),
            "Texte MIT",
        )
        .unwrap();
        std::fs::write(t.path().join("secret.txt"), "hors du dossier").unwrap();
        t
    }

    #[test]
    fn lit_l_index_avec_et_sans_fichier() {
        let t = dossier();
        let l = lire_index(&t.path().join("notices"));
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].fichier.as_deref(), Some("interface/react@19.0.0.txt"));
        assert_eq!(l[1].fichier, None);
    }

    #[test]
    fn dossier_ou_index_absent_donne_une_liste_vide() {
        let t = tempfile::tempdir().unwrap();
        assert!(lire_index(&t.path().join("rien")).is_empty());
        std::fs::write(t.path().join("index.json"), "pas du json").unwrap();
        assert!(lire_index(t.path()).is_empty());
    }

    #[test]
    fn lit_le_texte_d_une_licence() {
        let t = dossier();
        let d = t.path().join("notices");
        assert_eq!(
            lire_texte(&d, "interface/react@19.0.0.txt").unwrap(),
            "Texte MIT"
        );
    }

    #[test]
    fn refuse_de_sortir_du_dossier() {
        let t = dossier();
        let d = t.path().join("notices");
        let absolu = t.path().join("secret.txt");
        for mauvais in [
            "../secret.txt",
            "interface/../../secret.txt",
            absolu.to_str().unwrap(),
            "/etc/passwd",
            "..\\secret.txt",
            "",
            ".",
            "interface",
            "absent.txt",
        ] {
            assert!(
                lire_texte(&d, mauvais).is_err(),
                "{mauvais} aurait dû être refusé"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn refuse_un_lien_symbolique_qui_sort() {
        let t = dossier();
        let d = t.path().join("notices");
        std::os::unix::fs::symlink(t.path().join("secret.txt"), d.join("lien.txt")).unwrap();
        assert!(lire_texte(&d, "lien.txt").is_err());
    }
}
