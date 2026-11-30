//! Import des fichiers déposés dans `sources/` (lot L4).
//!
//! Un fichier déposé (chemin absolu quelconque) est copié dans `<projet>/sources/`.
//! La copie se fait par blocs, dans un fichier temporaire `.<nom>.partiel` renommé
//! à la fin : un import interrompu ne laisse jamais un fichier à moitié copié.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::erreur::{ErreurFs, Resultat};

/// Dossier des sources, dans le projet.
const DOSSIER_SOURCES: &str = "sources";
/// Taille d'un bloc copié entre deux rappels de progression.
const TAILLE_BLOC: usize = 1024 * 1024;

/// Drapeau partagé pour arrêter un import en cours. Se clone : tous les clones
/// partagent le même état.
#[derive(Debug, Clone, Default)]
pub struct Annulation(Arc<AtomicBool>);

impl Annulation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn annuler(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn est_annulee(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Copie `fichier` dans `<projet>/sources/` et renvoie son chemin relatif au projet
/// (`sources/clip.mp4`, séparé par `/`).
///
/// - `progression(copies, total)` est appelée après chaque bloc, en octets ;
/// - un nom déjà pris devient `clip (2).mp4`, `clip (3).mp4`, etc. ;
/// - un fichier qui est déjà dans `sources/` de ce projet n'est pas copié : on
///   renvoie son chemin ;
/// - un dossier est refusé ;
/// - à l'annulation ([`ErreurFs::Annule`]) ou en cas d'erreur, rien ne reste sur le disque.
pub fn importer(
    projet: &Path,
    fichier: &Path,
    progression: &dyn Fn(u64, u64),
    annulation: &Annulation,
) -> Resultat<String> {
    let affiche = fichier.display().to_string();
    let meta = fs::metadata(fichier).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => ErreurFs::Introuvable(affiche.clone()),
        _ => ErreurFs::io(format!("lecture de « {affiche} »"), e),
    })?;
    if !meta.is_file() {
        return Err(ErreurFs::PasUnFichier(affiche));
    }
    let nom = fichier
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| ErreurFs::CheminInvalide(affiche.clone()))?;

    let sources = projet.join(DOSSIER_SOURCES);
    fs::create_dir_all(&sources).map_err(|e| ErreurFs::io("création du dossier sources/", e))?;

    // Déjà dans sources/ de ce projet : on ne copie rien.
    if let (Ok(src), Ok(dossier)) = (fs::canonicalize(fichier), fs::canonicalize(&sources)) {
        if src.parent() == Some(dossier.as_path()) {
            return Ok(format!("{DOSSIER_SOURCES}/{nom}"));
        }
    }

    if annulation.est_annulee() {
        return Err(ErreurFs::Annule);
    }

    let (final_nom, destination) = nom_libre(&sources, nom);
    let partiel = sources.join(format!(".{final_nom}.partiel"));

    match copier(fichier, &partiel, meta.len(), progression, annulation)
        .and_then(|()| renommer_partiel(&partiel, &destination, &final_nom))
    {
        Ok(()) => Ok(format!("{DOSSIER_SOURCES}/{final_nom}")),
        Err(e) => {
            let _ = fs::remove_file(&partiel);
            Err(e)
        }
    }
}

/// Premier nom libre dans `dossier` : `nom`, puis `stem (2).ext`, `stem (3).ext`…
fn nom_libre(dossier: &Path, nom: &str) -> (String, PathBuf) {
    let chemin = Path::new(nom);
    let radical = chemin.file_stem().and_then(|s| s.to_str()).unwrap_or(nom);
    let extension = chemin.extension().and_then(|e| e.to_str());
    let mut candidat = nom.to_string();
    let mut n = 2;
    // `symlink_metadata` : un lien cassé occupe aussi le nom.
    while fs::symlink_metadata(dossier.join(&candidat)).is_ok() {
        candidat = match extension {
            Some(ext) => format!("{radical} ({n}).{ext}"),
            None => format!("{radical} ({n})"),
        };
        n += 1;
    }
    let chemin = dossier.join(&candidat);
    (candidat, chemin)
}

fn copier(
    source: &Path,
    partiel: &Path,
    total: u64,
    progression: &dyn Fn(u64, u64),
    annulation: &Annulation,
) -> Resultat<()> {
    let mut entree = File::open(source)
        .map_err(|e| ErreurFs::io(format!("ouverture de « {} »", source.display()), e))?;
    let mut sortie = File::create(partiel)
        .map_err(|e| ErreurFs::io("création du fichier temporaire de l'import", e))?;
    let mut bloc = vec![0u8; TAILLE_BLOC];
    let mut copies: u64 = 0;
    loop {
        if annulation.est_annulee() {
            return Err(ErreurFs::Annule);
        }
        let lus = entree
            .read(&mut bloc)
            .map_err(|e| ErreurFs::io(format!("lecture de « {} »", source.display()), e))?;
        if lus == 0 {
            break;
        }
        sortie
            .write_all(&bloc[..lus])
            .map_err(|e| ErreurFs::io("écriture dans sources/", e))?;
        copies += lus as u64;
        progression(copies, total.max(copies));
    }
    sortie
        .sync_all()
        .map_err(|e| ErreurFs::io("écriture dans sources/", e))?;
    if annulation.est_annulee() {
        return Err(ErreurFs::Annule);
    }
    Ok(())
}

fn renommer_partiel(partiel: &Path, destination: &Path, nom: &str) -> Resultat<()> {
    fs::rename(partiel, destination)
        .map_err(|e| ErreurFs::io(format!("finalisation de « {nom} »"), e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn ecrire(chemin: &Path, octets: usize) {
        fs::write(chemin, vec![7u8; octets]).unwrap();
    }

    fn importer_simple(projet: &Path, fichier: &Path) -> Resultat<String> {
        importer(projet, fichier, &|_, _| {}, &Annulation::new())
    }

    fn contenu_sources(projet: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(projet.join("sources"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn copie_et_cree_sources() {
        let projet = tempfile::tempdir().unwrap();
        let ailleurs = tempfile::tempdir().unwrap();
        let f = ailleurs.path().join("clip.mp4");
        ecrire(&f, 1000);
        let rel = importer_simple(projet.path(), &f).unwrap();
        assert_eq!(rel, "sources/clip.mp4");
        assert_eq!(fs::read(projet.path().join(&rel)).unwrap().len(), 1000);
        assert!(f.exists(), "l'original reste en place");
        assert_eq!(contenu_sources(projet.path()), ["clip.mp4"]);
    }

    #[test]
    fn noms_sans_doublon() {
        let projet = tempfile::tempdir().unwrap();
        let ailleurs = tempfile::tempdir().unwrap();
        let f = ailleurs.path().join("clip.mp4");
        let g = ailleurs.path().join("note");
        ecrire(&f, 10);
        ecrire(&g, 10);
        assert_eq!(
            importer_simple(projet.path(), &f).unwrap(),
            "sources/clip.mp4"
        );
        assert_eq!(
            importer_simple(projet.path(), &f).unwrap(),
            "sources/clip (2).mp4"
        );
        assert_eq!(
            importer_simple(projet.path(), &f).unwrap(),
            "sources/clip (3).mp4"
        );
        assert_eq!(importer_simple(projet.path(), &g).unwrap(), "sources/note");
        assert_eq!(
            importer_simple(projet.path(), &g).unwrap(),
            "sources/note (2)"
        );
    }

    #[test]
    fn progression_croissante_jusqu_au_total() {
        let projet = tempfile::tempdir().unwrap();
        let ailleurs = tempfile::tempdir().unwrap();
        let f = ailleurs.path().join("gros.bin");
        let taille = TAILLE_BLOC * 2 + 5;
        ecrire(&f, taille);
        let appels = RefCell::new(Vec::new());
        importer(
            projet.path(),
            &f,
            &|c, t| appels.borrow_mut().push((c, t)),
            &Annulation::new(),
        )
        .unwrap();
        let appels = appels.into_inner();
        assert_eq!(appels.len(), 3);
        assert!(appels.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(appels.iter().all(|(_, t)| *t == taille as u64));
        assert_eq!(appels.last().unwrap().0, taille as u64);
    }

    #[test]
    fn annulation_supprime_le_partiel() {
        let projet = tempfile::tempdir().unwrap();
        let ailleurs = tempfile::tempdir().unwrap();
        let f = ailleurs.path().join("gros.bin");
        ecrire(&f, TAILLE_BLOC * 3);
        let annulation = Annulation::new();
        let a = annulation.clone();
        let r = importer(projet.path(), &f, &|_, _| a.annuler(), &annulation);
        assert!(matches!(r, Err(ErreurFs::Annule)));
        assert!(contenu_sources(projet.path()).is_empty());
    }

    #[test]
    fn deja_annule_ne_cree_rien() {
        let projet = tempfile::tempdir().unwrap();
        let ailleurs = tempfile::tempdir().unwrap();
        let f = ailleurs.path().join("a.bin");
        ecrire(&f, 10);
        let annulation = Annulation::new();
        annulation.annuler();
        let r = importer(projet.path(), &f, &|_, _| {}, &annulation);
        assert!(matches!(r, Err(ErreurFs::Annule)));
        assert!(contenu_sources(projet.path()).is_empty());
    }

    #[test]
    fn refuse_un_dossier_et_un_absent() {
        let projet = tempfile::tempdir().unwrap();
        let ailleurs = tempfile::tempdir().unwrap();
        assert!(matches!(
            importer_simple(projet.path(), ailleurs.path()),
            Err(ErreurFs::PasUnFichier(_))
        ));
        assert!(matches!(
            importer_simple(projet.path(), &ailleurs.path().join("absent.mp4")),
            Err(ErreurFs::Introuvable(_))
        ));
    }

    #[test]
    fn fichier_deja_dans_sources_n_est_pas_copie() {
        let projet = tempfile::tempdir().unwrap();
        fs::create_dir(projet.path().join("sources")).unwrap();
        let f = projet.path().join("sources").join("clip.mp4");
        ecrire(&f, 10);
        assert_eq!(
            importer_simple(projet.path(), &f).unwrap(),
            "sources/clip.mp4"
        );
        assert_eq!(contenu_sources(projet.path()), ["clip.mp4"]);
    }

    #[test]
    fn fichier_de_sources_d_un_autre_projet_est_copie() {
        let projet = tempfile::tempdir().unwrap();
        let autre = tempfile::tempdir().unwrap();
        fs::create_dir(autre.path().join("sources")).unwrap();
        let f = autre.path().join("sources").join("clip.mp4");
        ecrire(&f, 10);
        assert_eq!(
            importer_simple(projet.path(), &f).unwrap(),
            "sources/clip.mp4"
        );
        assert_eq!(contenu_sources(projet.path()), ["clip.mp4"]);
    }
}
