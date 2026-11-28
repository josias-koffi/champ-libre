//! Le dossier de travail et la garantie que tout chemin reste dessous.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::erreur::{ErreurFs, Resultat};

/// Le dossier de travail, canonicalisé. Point d'entrée de toute la crate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Racine {
    chemin: PathBuf,
}

impl Racine {
    /// Ouvre un dossier de travail existant.
    pub fn ouvrir(chemin: impl AsRef<Path>) -> Resultat<Self> {
        let chemin = chemin.as_ref();
        let canon = dunce::canonicalize(chemin).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ErreurFs::Introuvable(chemin.display().to_string())
            } else {
                ErreurFs::io(format!("ouverture de {}", chemin.display()), e)
            }
        })?;
        if !canon.is_dir() {
            return Err(ErreurFs::PasUnDossier(chemin.display().to_string()));
        }
        Ok(Self { chemin: canon })
    }

    /// Chemin absolu (canonique) du dossier de travail.
    pub fn chemin(&self) -> &Path {
        &self.chemin
    }

    /// Transforme un chemin relatif (séparateur `/`) en chemin absolu sûr.
    ///
    /// Refuse les chemins absolus, les `..`, et tout ce qui sortirait de la racine
    /// une fois les liens symboliques résolus. L'élément final n'a pas besoin
    /// d'exister, mais son dossier parent oui. Un lien symbolique final est
    /// désigné lui-même (on ne le suit pas), sauf s'il pointe hors de la racine :
    /// il est alors refusé.
    pub fn resoudre(&self, relatif: &str) -> Resultat<PathBuf> {
        let segments = segments(relatif)?;
        let Some((dernier, intermediaires)) = segments.split_last() else {
            return Ok(self.chemin.clone());
        };
        let mut parent = self.chemin.clone();
        parent.extend(intermediaires);
        let parent = dunce::canonicalize(&parent).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ErreurFs::Introuvable(relatif.to_string())
            } else {
                ErreurFs::io(format!("résolution de {relatif}"), e)
            }
        })?;
        if !parent.starts_with(&self.chemin) {
            return Err(ErreurFs::HorsRacine(relatif.to_string()));
        }
        let complet = parent.join(dernier);
        if fs::symlink_metadata(&complet).is_ok_and(|m| m.file_type().is_symlink()) {
            match dunce::canonicalize(&complet) {
                Ok(cible) if !cible.starts_with(&self.chemin) => {
                    return Err(ErreurFs::HorsRacine(relatif.to_string()));
                }
                Ok(_) => {}
                Err(_) => return Err(ErreurFs::Introuvable(relatif.to_string())),
            }
        }
        Ok(complet)
    }

    /// Chemin relatif (séparateur `/`) d'un chemin absolu situé sous la racine.
    pub fn relatif(&self, absolu: &Path) -> Resultat<String> {
        let reste = absolu
            .strip_prefix(&self.chemin)
            .map_err(|_| ErreurFs::HorsRacine(absolu.display().to_string()))?;
        Ok(joindre(reste))
    }

    /// Vrai si le chemin absolu est la racine elle-même.
    pub(crate) fn est_racine(&self, absolu: &Path) -> bool {
        absolu == self.chemin
    }
}

/// Assemble des composantes avec `/`, quel que soit le système.
pub(crate) fn joindre(chemin: &Path) -> String {
    chemin
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Découpe un chemin relatif en segments, en refusant tout ce qui est suspect.
fn segments(relatif: &str) -> Resultat<Vec<String>> {
    let invalide = || ErreurFs::CheminInvalide(relatif.to_string());
    if relatif.contains('\\') || relatif.contains('\0') {
        return Err(invalide());
    }
    let mut out = Vec::new();
    for c in Path::new(relatif).components() {
        match c {
            Component::Normal(s) => out.push(s.to_str().ok_or_else(invalide)?.to_string()),
            Component::CurDir => {}
            _ => return Err(invalide()),
        }
    }
    Ok(out)
}
