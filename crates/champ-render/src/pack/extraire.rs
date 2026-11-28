//! Extraction d'une archive (`tar.xz`, `tar.gz`, `zip`) dans un dossier, sans jamais en sortir.

use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};

use super::manifeste::FormatArchive;
use super::Annulation;

#[derive(Debug)]
pub(crate) enum ErreurExtraction {
    /// Un chemin de l'archive sort du dossier (zip-slip) ou est absolu.
    CheminDangereux(String),
    Annule,
    Autre(String),
}

impl From<io::Error> for ErreurExtraction {
    fn from(e: io::Error) -> Self {
        Self::Autre(e.to_string())
    }
}

/// Découpe un nom d'entrée d'archive en composants sûrs, ou le refuse.
///
/// Refuse : chemin absolu, `..`, lettre de lecteur ou `:`. Accepte `\` comme séparateur (zip Windows).
fn composants_surs(nom: &str) -> Result<Vec<String>, ErreurExtraction> {
    let dangereux = || ErreurExtraction::CheminDangereux(nom.to_owned());
    if nom.starts_with('/') || nom.starts_with('\\') || nom.contains('\0') {
        return Err(dangereux());
    }
    let mut out = Vec::new();
    for c in nom.split(['/', '\\']) {
        match c {
            "" | "." => {}
            ".." => return Err(dangereux()),
            c if c.contains(':') => return Err(dangereux()),
            c => out.push(c.to_owned()),
        }
    }
    Ok(out)
}

/// Chemin de destination d'une entrée, racine retirée. `None` : l'entrée est la racine elle-même
/// ou n'est pas sous la racine (ignorée).
fn destination(
    nom: &str,
    racine: Option<&str>,
    base: &Path,
) -> Result<Option<PathBuf>, ErreurExtraction> {
    let mut comps = composants_surs(nom)?;
    if let Some(r) = racine {
        let r = composants_surs(r)?;
        if comps.len() < r.len() || comps[..r.len()] != r[..] {
            return Ok(None);
        }
        comps.drain(..r.len());
    }
    if comps.is_empty() {
        return Ok(None);
    }
    Ok(Some(
        comps.iter().fold(base.to_path_buf(), |p, c| p.join(c)),
    ))
}

/// Vérifie qu'un lien symbolique reste dans le dossier d'extraction.
/// `lien` : chemin du lien relatif à `base` ; `cible` : ce qu'il désigne.
fn lien_sur(base: &Path, lien: &Path, cible: &str) -> Result<(), ErreurExtraction> {
    let dangereux = || ErreurExtraction::CheminDangereux(format!("lien vers {cible}"));
    if cible.starts_with('/') || cible.starts_with('\\') || cible.contains(':') {
        return Err(dangereux());
    }
    let relatif = lien.strip_prefix(base).map_err(|_| dangereux())?;
    let mut profondeur = relatif.components().count().saturating_sub(1) as i64;
    for c in cible.split(['/', '\\']) {
        match c {
            "" | "." => {}
            ".." => {
                profondeur -= 1;
                if profondeur < 0 {
                    return Err(dangereux());
                }
            }
            _ => profondeur += 1,
        }
    }
    Ok(())
}

#[cfg(unix)]
fn creer_lien(cible: &str, lien: &Path) -> io::Result<()> {
    if lien.symlink_metadata().is_ok() {
        fs::remove_file(lien)?;
    }
    std::os::unix::fs::symlink(cible, lien)
}

// Les liens symboliques ne servent qu'aux archives Unix ; sous Windows ils sont ignorés.
#[cfg(not(unix))]
fn creer_lien(_cible: &str, _lien: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn appliquer_mode(chemin: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    // Le propriétaire peut toujours lire et écrire ; les bits d'exécution de l'archive sont gardés.
    fs::set_permissions(chemin, fs::Permissions::from_mode((mode & 0o777) | 0o600))
}

#[cfg(not(unix))]
fn appliquer_mode(_chemin: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

/// Rend un fichier exécutable (Unix).
#[cfg(unix)]
pub(crate) fn rendre_executable(chemin: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(chemin)?.permissions().mode();
    fs::set_permissions(chemin, fs::Permissions::from_mode(mode | 0o755))
}

#[cfg(not(unix))]
pub(crate) fn rendre_executable(_chemin: &Path) -> io::Result<()> {
    Ok(())
}

fn ecrire_fichier(
    dest: &Path,
    lecteur: &mut impl Read,
    mode: u32,
    annulation: &Annulation,
) -> Result<(), ErreurExtraction> {
    if let Some(p) = dest.parent() {
        fs::create_dir_all(p)?;
    }
    // Un fichier déjà présent comme lien ne doit pas rediriger l'écriture hors du dossier.
    if dest
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink())
    {
        fs::remove_file(dest)?;
    }
    let mut f = File::create(dest)?;
    let mut tampon = vec![0u8; 64 * 1024];
    loop {
        if annulation.est_annulee() {
            return Err(ErreurExtraction::Annule);
        }
        let n = lecteur.read(&mut tampon)?;
        if n == 0 {
            break;
        }
        io::Write::write_all(&mut f, &tampon[..n])?;
    }
    drop(f);
    appliquer_mode(dest, mode)?;
    Ok(())
}

/// Extrait `archive` dans `base` (qui doit exister), en retirant `racine`.
pub(crate) fn extraire(
    archive: &Path,
    format: FormatArchive,
    racine: Option<&str>,
    base: &Path,
    annulation: &Annulation,
) -> Result<(), ErreurExtraction> {
    let fichier = BufReader::with_capacity(256 * 1024, File::open(archive)?);
    match format {
        FormatArchive::TarGz => extraire_tar(
            flate2::read::GzDecoder::new(fichier),
            racine,
            base,
            annulation,
        ),
        FormatArchive::TarXz => extraire_tar(
            lzma_rust2::XzReader::new(fichier, false),
            racine,
            base,
            annulation,
        ),
        FormatArchive::Zip => extraire_zip(fichier.into_inner(), racine, base, annulation),
    }
}

fn extraire_tar(
    lecteur: impl Read,
    racine: Option<&str>,
    base: &Path,
    annulation: &Annulation,
) -> Result<(), ErreurExtraction> {
    let mut archive = tar::Archive::new(lecteur);
    for entree in archive.entries()? {
        if annulation.est_annulee() {
            return Err(ErreurExtraction::Annule);
        }
        let mut entree = entree?;
        let nom = String::from_utf8_lossy(&entree.path_bytes()).into_owned();
        let type_ = entree.header().entry_type();
        // Les en-têtes étendus (pax) ne portent pas de fichier.
        if type_.is_pax_global_extensions() || type_.is_pax_local_extensions() {
            continue;
        }
        let Some(dest) = destination(&nom, racine, base)? else {
            continue;
        };
        if type_.is_dir() {
            fs::create_dir_all(&dest)?;
        } else if type_.is_file() || type_.is_contiguous() || type_.is_gnu_longname() {
            let mode = entree.header().mode().unwrap_or(0o644);
            ecrire_fichier(&dest, &mut entree, mode, annulation)?;
        } else if type_.is_symlink() {
            let cible = entree
                .link_name_bytes()
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default();
            lien_sur(base, &dest, &cible)?;
            if let Some(p) = dest.parent() {
                fs::create_dir_all(p)?;
            }
            creer_lien(&cible, &dest)?;
        } else if type_.is_hard_link() {
            let cible = entree
                .link_name_bytes()
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default();
            if let Some(source) = destination(&cible, racine, base)? {
                if let Some(p) = dest.parent() {
                    fs::create_dir_all(p)?;
                }
                if source.is_file() {
                    fs::copy(&source, &dest)?;
                }
            }
        }
    }
    Ok(())
}

fn extraire_zip(
    fichier: File,
    racine: Option<&str>,
    base: &Path,
    annulation: &Annulation,
) -> Result<(), ErreurExtraction> {
    let mut archive =
        zip::ZipArchive::new(fichier).map_err(|e| ErreurExtraction::Autre(e.to_string()))?;
    for i in 0..archive.len() {
        if annulation.est_annulee() {
            return Err(ErreurExtraction::Annule);
        }
        let mut entree = archive
            .by_index(i)
            .map_err(|e| ErreurExtraction::Autre(e.to_string()))?;
        let nom = String::from_utf8_lossy(entree.name_raw()).into_owned();
        let Some(dest) = destination(&nom, racine, base)? else {
            continue;
        };
        let mode = entree.unix_mode();
        if entree.is_dir() || nom.ends_with('/') {
            fs::create_dir_all(&dest)?;
        } else if mode.is_some_and(|m| m & 0o170000 == 0o120000) {
            let mut cible = String::new();
            entree.read_to_string(&mut cible)?;
            lien_sur(base, &dest, &cible)?;
            if let Some(p) = dest.parent() {
                fs::create_dir_all(p)?;
            }
            creer_lien(&cible, &dest)?;
        } else {
            ecrire_fichier(&dest, &mut entree, mode.unwrap_or(0o644), annulation)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chemins_refuses() {
        for mauvais in [
            "../x",
            "a/../../x",
            "/etc/passwd",
            "a\\..\\x",
            "C:/x",
            "a/b:c",
        ] {
            assert!(
                matches!(
                    composants_surs(mauvais),
                    Err(ErreurExtraction::CheminDangereux(_))
                ),
                "{mauvais}"
            );
        }
        assert_eq!(composants_surs("./a//b/").unwrap(), ["a", "b"]);
    }

    #[test]
    fn la_racine_est_retiree() {
        let base = Path::new("/tmp/x");
        assert_eq!(
            destination("r/bin/node", Some("r"), base).unwrap(),
            Some(base.join("bin/node"))
        );
        assert_eq!(destination("r/", Some("r"), base).unwrap(), None);
        assert_eq!(destination("autre/f", Some("r"), base).unwrap(), None);
        assert!(destination("r/../../f", Some("r"), base).is_err());
    }

    #[test]
    fn liens_qui_sortent_refuses() {
        let base = Path::new("/tmp/x");
        assert!(lien_sur(base, &base.join("bin/npm"), "../lib/npm.js").is_ok());
        assert!(lien_sur(base, &base.join("npm"), "../x").is_err());
        assert!(lien_sur(base, &base.join("bin/npm"), "/etc/passwd").is_err());
        assert!(lien_sur(base, &base.join("bin/npm"), "../../x").is_err());
    }
}
