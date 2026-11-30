//! L'espace de travail ouvert : dossier, index de recherche et surveillance du disque.
//!
//! Tout ce module est indépendant de la fenêtre Tauri : les notifications vers l'interface passent par
//! un [`Emetteur`] que l'app branche sur `emit`, et que les tests branchent sur un canal. Les chemins
//! échangés avec l'interface sont toujours relatifs au dossier de travail, séparés par `/`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};

use champ_core::projet::{self, Autonomie, ErreurProjet, Format, Projet, FICHIER_PROJET};
use champ_fs::nom::valider_nom;
use champ_fs::{Arbre, Entree, Evenement, Racine, Surveillance};
use champ_index::{ErreurIndex, Index, Resultat};

/// Message quand une commande arrive sans dossier de travail ouvert.
pub const AUCUN_DOSSIER: &str = "Aucun dossier de travail n'est ouvert.";

/// Plafond du nombre de résultats d'une recherche.
const LIMITE_MAX: usize = 200;

/// Ce que l'espace annonce à l'interface.
#[derive(Debug, Clone, PartialEq)]
pub enum Notification {
    /// L'index vient d'être reconstruit : `index:pret`.
    IndexPret,
    /// La reconstruction de l'index a échoué : `index:erreur`, avec le message.
    IndexErreur(String),
    /// Le disque a changé et l'index est à jour : `arbre:change`, avec l'événement.
    ArbreChange(Evenement),
    /// Un fichier de `scenes/` d'un projet a changé : `apercu:recharger`. Ce n'est pas un changement
    /// d'arbre, il n'est pas envoyé en `arbre:change`.
    CompositionModifiee {
        /// Chemin relatif du projet.
        projet: String,
    },
}

/// Fonction qui transmet une [`Notification`] (appelée depuis des fils de travail).
pub type Emetteur = Arc<dyn Fn(Notification) + Send + Sync>;

/// Ce qui vit tant qu'un dossier de travail est ouvert.
struct Ouvert {
    racine: Racine,
    surveillance: Surveillance,
}

/// État de l'espace de travail, partagé entre les commandes.
pub struct EtatEspace {
    /// Fichier de l'index : un cache, hors du dossier de travail.
    fichier_index: PathBuf,
    /// L'index, ouvert à la première ouverture d'un dossier, puis gardé (on le vide à chaque changement).
    index: Mutex<Option<Arc<Mutex<Index>>>>,
    ouvert: Mutex<Option<Ouvert>>,
    /// Numéro de l'ouverture en cours : les fils d'une ouverture précédente s'arrêtent d'eux-mêmes.
    generation: Arc<AtomicU64>,
}

fn verrou<T>(m: &Mutex<T>) -> Result<MutexGuard<'_, T>, String> {
    m.lock()
        .map_err(|_| "l'état interne de l'app est inaccessible".to_string())
}

/// Ouvre l'index ; s'il est illisible, c'est un cache : on le supprime et on repart de zéro.
fn ouvrir_index(fichier: &Path) -> Result<Index, String> {
    if let Some(parent) = fichier.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "Impossible de créer le dossier de cache « {} » : {e}",
                parent.display()
            )
        })?;
    }
    Index::ouvrir(fichier).or_else(|_| {
        for suffixe in ["", "-wal", "-shm"] {
            let mut nom = fichier.as_os_str().to_os_string();
            nom.push(suffixe);
            let _ = fs::remove_file(PathBuf::from(nom));
        }
        Index::ouvrir(fichier).map_err(|e| e.to_string())
    })
}

fn joindre(parent: &str, nom: &str) -> String {
    if parent.is_empty() {
        nom.to_string()
    } else {
        format!("{parent}/{nom}")
    }
}

/// Projets présents sous `relatif` (lui-même compris), sans descendre dans un projet ni dans un dossier
/// caché. Sert quand un dossier entier apparaît d'un coup (déplacé ou copié depuis l'extérieur).
fn projets_sous(racine: &Path, relatif: &str) -> Vec<String> {
    fn collecter(absolu: &Path, relatif: &str, sortie: &mut Vec<String>) {
        if !absolu.is_dir() {
            return;
        }
        if absolu.join(FICHIER_PROJET).is_file() {
            sortie.push(relatif.to_string());
            return;
        }
        let Ok(lecture) = fs::read_dir(absolu) else {
            return;
        };
        for entree in lecture.flatten() {
            // `file_type` ne suit pas les liens symboliques : pas de boucle possible.
            if !entree.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let Some(nom) = entree.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if !nom.starts_with('.') {
                collecter(&entree.path(), &joindre(relatif, &nom), sortie);
            }
        }
    }
    let mut absolu = racine.to_path_buf();
    absolu.extend(relatif.split('/').filter(|s| !s.is_empty()));
    let mut sortie = Vec::new();
    collecter(&absolu, relatif, &mut sortie);
    sortie
}

/// Dossier de la marque (`atelier-lumen`) touchée par un chemin relatif `marques/<d>/…`.
/// `Some(None)` : le dossier `marques/` lui-même (tout relire) ; `None` : sans rapport avec les marques.
fn marque_de_chemin(chemin: &str) -> Option<Option<&str>> {
    let mut segments = chemin.split('/').filter(|s| !s.is_empty());
    if segments.next()? != champ_core::marques::DOSSIER_MARQUES {
        return None;
    }
    Some(segments.next())
}

/// Les marques à réindexer pour un événement : `Ok(dossiers)`, ou `Err(())` pour tout relire.
fn marques_touchees(evenement: &Evenement) -> Result<Vec<&str>, ()> {
    let chemins: Vec<&str> = match evenement {
        Evenement::Cree { chemin } | Evenement::Supprime { chemin } => vec![chemin],
        Evenement::Renomme { de, vers } => vec![de, vers],
        _ => Vec::new(),
    };
    let mut dossiers = Vec::new();
    for c in chemins {
        match marque_de_chemin(c) {
            None => {}
            Some(None) => return Err(()),
            Some(Some(d)) if !d.starts_with('.') && !dossiers.contains(&d) => dossiers.push(d),
            Some(Some(_)) => {}
        }
    }
    Ok(dossiers)
}

/// Relit les marques touchées par un événement : une marque disparue est retirée de l'index.
fn indexer_marques(
    index: &mut Index,
    racine: &Path,
    evenement: &Evenement,
) -> Result<(), ErreurIndex> {
    match marques_touchees(evenement) {
        Ok(dossiers) => dossiers.into_iter().try_for_each(|d| {
            // `indexer_marque` retire déjà la marque quand son `marque.json` a disparu.
            index.indexer_marque(racine, d)
        }),
        Err(()) => index.reconstruire_marques(&racine.join(champ_core::marques::DOSSIER_MARQUES)),
    }
}

/// Dossier du template (`serie-formation`) touché par un chemin relatif `templates/<d>/…`.
/// `Some(None)` : le dossier `templates/` lui-même (tout relire) ; `None` : sans rapport avec les templates.
fn template_de_chemin(chemin: &str) -> Option<Option<&str>> {
    let mut segments = chemin.split('/').filter(|s| !s.is_empty());
    if segments.next()? != champ_core::templates::DOSSIER_TEMPLATES {
        return None;
    }
    Some(segments.next())
}

/// Les templates à réindexer pour un événement : `Ok(dossiers)`, ou `Err(())` pour tout relire.
fn templates_touches(evenement: &Evenement) -> Result<Vec<&str>, ()> {
    let chemins: Vec<&str> = match evenement {
        Evenement::Cree { chemin } | Evenement::Supprime { chemin } => vec![chemin],
        Evenement::Renomme { de, vers } => vec![de, vers],
        _ => Vec::new(),
    };
    let mut dossiers = Vec::new();
    for c in chemins {
        match template_de_chemin(c) {
            None => {}
            Some(None) => return Err(()),
            Some(Some(d)) if !d.starts_with('.') && !dossiers.contains(&d) => dossiers.push(d),
            Some(Some(_)) => {}
        }
    }
    Ok(dossiers)
}

/// Relit les templates touchés par un événement : un template disparu est retiré de l'index.
fn indexer_templates(
    index: &mut Index,
    racine: &Path,
    evenement: &Evenement,
) -> Result<(), ErreurIndex> {
    match templates_touches(evenement) {
        Ok(dossiers) => dossiers.into_iter().try_for_each(|d| {
            // `indexer_template` retire déjà le template quand son `template.json` a disparu.
            index.indexer_template(racine, d)
        }),
        Err(()) => {
            index.reconstruire_templates(&racine.join(champ_core::templates::DOSSIER_TEMPLATES))
        }
    }
}

/// Met l'index à jour pour un événement du disque. En cas d'échec, on relit tout : l'index n'est qu'un cache.
fn appliquer(index: &Mutex<Index>, racine: &Path, evenement: &Evenement) {
    let Ok(mut index) = index.lock() else {
        return;
    };
    let resultat: Result<(), ErreurIndex> = match evenement {
        Evenement::Cree { chemin } => projets_sous(racine, chemin)
            .iter()
            .try_for_each(|p| index.indexer_projet(racine, p)),
        Evenement::ProjetModifie { chemin_projet } => index.indexer_projet(racine, chemin_projet),
        Evenement::Supprime { chemin } => index.retirer(chemin),
        // Après le déplacement des chemins déjà connus, on relit le disque sous `vers` : un
        // renommage ne doit pas dépendre de ce que l'index contenait (entrée absente ou déjà retirée).
        Evenement::Renomme { de, vers } => index.renommer(racine, de, vers).and_then(|()| {
            projets_sous(racine, vers)
                .iter()
                .try_for_each(|p| index.indexer_projet(racine, p))
        }),
        Evenement::Rescanner => index.reconstruire(racine),
        // La composition n'est pas dans l'index.
        Evenement::CompositionModifiee { .. } => Ok(()),
    }
    .and_then(|()| indexer_marques(&mut index, racine, evenement))
    .and_then(|()| indexer_templates(&mut index, racine, evenement));
    if let Err(e) = resultat {
        eprintln!("Index : mise à jour impossible ({e}), reconstruction complète.");
        let _ = index.reconstruire(racine);
    }
}

impl EtatEspace {
    /// État sans dossier ouvert ; l'index vivra dans `fichier_index`.
    pub fn nouveau(fichier_index: PathBuf) -> Self {
        Self {
            fichier_index,
            index: Mutex::new(None),
            ouvert: Mutex::new(None),
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    fn index_partage(&self) -> Result<Arc<Mutex<Index>>, String> {
        let mut garde = verrou(&self.index)?;
        if let Some(i) = garde.as_ref() {
            return Ok(Arc::clone(i));
        }
        let i = Arc::new(Mutex::new(ouvrir_index(&self.fichier_index)?));
        *garde = Some(Arc::clone(&i));
        Ok(i)
    }

    /// Ouvre `dossier` comme dossier de travail, en remplaçant proprement l'espace précédent.
    ///
    /// L'index est reconstruit dans un fil à part (puis [`Notification::IndexPret`]) ; la surveillance
    /// démarre tout de suite. Chaque événement du disque est transmis à un fil de travail qui met l'index
    /// à jour puis notifie : le fil de la surveillance ne fait que passer la main.
    pub fn ouvrir(&self, dossier: &Path, emettre: Emetteur) -> Result<(), String> {
        let mut ouvert = verrou(&self.ouvert)?;
        let racine = Racine::ouvrir(dossier).map_err(|e| e.to_string())?;
        let index = self.index_partage()?;
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(ancien) = ouvert.take() {
            ancien.surveillance.arreter();
        }
        let chemin = racine.chemin().to_path_buf();

        let (envoi, reception) = mpsc::channel::<Evenement>();
        let surveillance = Surveillance::demarrer(&racine, move |e| {
            let _ = envoi.send(e);
        })
        .map_err(|e| e.to_string())?;
        {
            let (index, chemin, emettre) = (index.clone(), chemin.clone(), emettre.clone());
            let courante = Arc::clone(&self.generation);
            // Le fil se termine quand la surveillance est lâchée (l'émetteur du canal disparaît).
            std::thread::spawn(move || {
                for evenement in reception {
                    if courante.load(Ordering::SeqCst) != generation {
                        break;
                    }
                    if let Evenement::CompositionModifiee { projet } = evenement {
                        emettre(Notification::CompositionModifiee { projet });
                        continue;
                    }
                    appliquer(&index, &chemin, &evenement);
                    emettre(Notification::ArbreChange(evenement));
                }
            });
        }

        let courante = Arc::clone(&self.generation);
        tauri::async_runtime::spawn_blocking(move || {
            let resultat = {
                let Ok(mut index) = index.lock() else {
                    return;
                };
                // Un dossier a pu être ouvert entre-temps : ce travail ne servirait plus à rien.
                if courante.load(Ordering::SeqCst) != generation {
                    return;
                }
                index.reconstruire(&chemin)
            };
            // Le verrou est lâché avant de notifier.
            if courante.load(Ordering::SeqCst) != generation {
                return;
            }
            emettre(match resultat {
                Ok(()) => Notification::IndexPret,
                Err(e) => Notification::IndexErreur(e.to_string()),
            });
        });

        *ouvert = Some(Ouvert {
            racine,
            surveillance,
        });
        Ok(())
    }

    /// La racine du dossier ouvert (copie : aucun verrou n'est gardé ensuite).
    fn racine(&self) -> Result<Racine, String> {
        verrou(&self.ouvert)?
            .as_ref()
            .map(|o| o.racine.clone())
            .ok_or_else(|| AUCUN_DOSSIER.to_string())
    }

    /// Chemin absolu du dossier de travail ouvert.
    pub fn dossier_travail(&self) -> Result<PathBuf, String> {
        Ok(self.racine()?.chemin().to_path_buf())
    }

    /// Travaille sur l'index (attend la fin d'une reconstruction en cours).
    pub fn avec_index<T>(
        &self,
        travail: impl FnOnce(&mut Index) -> Result<T, ErreurIndex>,
    ) -> Result<T, String> {
        let index = self.index_partage()?;
        let mut index = verrou(&index)?;
        travail(&mut index).map_err(|e| e.to_string())
    }

    /// Chemin absolu du dossier de travail ouvert, s'il y en a un.
    #[cfg(test)]
    fn chemin_ouvert(&self) -> Option<PathBuf> {
        self.racine().ok().map(|r| r.chemin().to_path_buf())
    }

    /// L'arbre des dossiers et des projets.
    pub fn arbre_lire(&self) -> Result<Arbre, String> {
        champ_fs::scanner(&self.racine()?).map_err(|e| e.to_string())
    }

    /// Le contenu d'un dossier, fichiers compris.
    pub fn dossier_lister(&self, chemin: &str) -> Result<Vec<Entree>, String> {
        champ_fs::lister(&self.racine()?, chemin).map_err(|e| e.to_string())
    }

    /// Crée un dossier et renvoie son chemin relatif.
    pub fn dossier_creer(&self, parent: &str, nom: &str) -> Result<String, String> {
        champ_fs::creer_dossier(&self.racine()?, parent, nom).map_err(|e| e.to_string())
    }

    /// Renomme un élément et renvoie son nouveau chemin relatif.
    pub fn element_renommer(&self, chemin: &str, nouveau_nom: &str) -> Result<String, String> {
        champ_fs::renommer(&self.racine()?, chemin, nouveau_nom).map_err(|e| e.to_string())
    }

    /// Déplace un élément dans un autre dossier et renvoie son nouveau chemin relatif.
    pub fn element_deplacer(&self, chemin: &str, nouveau_parent: &str) -> Result<String, String> {
        champ_fs::deplacer(&self.racine()?, chemin, nouveau_parent).map_err(|e| e.to_string())
    }

    /// Envoie un élément à la corbeille et renvoie le chemin relatif du dossier qui le contenait.
    pub fn element_supprimer(&self, chemin: &str) -> Result<String, String> {
        champ_fs::supprimer(&self.racine()?, chemin).map_err(|e| e.to_string())
    }

    /// Crée un projet (dossier, `projet.json`, sous-dossiers) et renvoie son chemin relatif.
    pub fn projet_creer(&self, parent: &str, nom: &str) -> Result<String, String> {
        let racine = self.racine()?;
        // Mêmes règles que pour un dossier : pas d'espace autour, pas de point au début.
        valider_nom(nom).map_err(|e| e.to_string())?;
        let dossier = racine.resoudre(parent).map_err(|e| e.to_string())?;
        if !dossier.is_dir() {
            return Err(format!("« {parent} » n'est pas un dossier."));
        }
        let (cree, _) = projet::creer_projet(&dossier, nom).map_err(|e| match e {
            ErreurProjet::DejaExistant(_) => format!("« {nom} » existe déjà ici."),
            autre => autre.to_string(),
        })?;
        racine.relatif(&cree).map_err(|e| e.to_string())
    }

    /// Dossier absolu d'un dossier de l'espace (`parent` relatif, vide pour la racine) : doit exister.
    pub fn dossier_existant(&self, parent: &str) -> Result<PathBuf, String> {
        let dossier = self.racine()?.resoudre(parent).map_err(|e| e.to_string())?;
        if !dossier.is_dir() {
            return Err(format!("« {parent} » n'est pas un dossier."));
        }
        Ok(dossier)
    }

    /// Chemin relatif (séparateur `/`) d'un chemin absolu situé dans le dossier de travail.
    pub fn chemin_relatif(&self, absolu: &Path) -> Result<String, String> {
        self.racine()?.relatif(absolu).map_err(|e| e.to_string())
    }

    /// Un projet de l'espace : son chemin relatif normalisé et son dossier. Refuse un chemin hors du
    /// dossier de travail ou un dossier sans `projet.json`.
    pub fn dossier_projet(&self, chemin: &str) -> Result<(String, PathBuf), String> {
        let racine = self.racine()?;
        let dossier = racine.resoudre(chemin).map_err(|e| e.to_string())?;
        if !projet::est_projet(&dossier) {
            return Err(format!("« {chemin} » n'est pas un projet."));
        }
        let relatif = racine.relatif(&dossier).map_err(|e| e.to_string())?;
        Ok((relatif, dossier))
    }

    /// Le contenu du `projet.json` d'un projet.
    pub fn projet_lire(&self, chemin: &str) -> Result<Projet, String> {
        let dossier = self.racine()?.resoudre(chemin).map_err(|e| e.to_string())?;
        projet::lire(&dossier).map_err(|e| match e {
            ErreurProjet::FichierAbsent(_) => format!("« {chemin} » n'est pas un projet."),
            autre => autre.to_string(),
        })
    }

    /// Change le niveau d'autonomie d'un projet : relit `projet.json`, modifie ce seul champ
    /// (les autres, y compris inconnus, sont conservés) et réécrit de façon atomique.
    pub fn projet_autonomie_ecrire(
        &self,
        chemin: &str,
        autonomie: Autonomie,
    ) -> Result<Projet, String> {
        let dossier = self.racine()?.resoudre(chemin).map_err(|e| e.to_string())?;
        let mut projet = projet::lire(&dossier).map_err(|e| match e {
            ErreurProjet::FichierAbsent(_) => format!("« {chemin} » n'est pas un projet."),
            autre => autre.to_string(),
        })?;
        projet.autonomie = autonomie;
        projet::ecrire(&dossier, &projet).map_err(|e| e.to_string())?;
        Ok(projet)
    }

    /// Change les formats d'un projet : relit `projet.json`, modifie ce seul champ (les autres, y compris
    /// inconnus, sont conservés) et réécrit de façon atomique. Refuse une liste vide ou avec doublons.
    pub fn projet_formats_ecrire(
        &self,
        chemin: &str,
        formats: Vec<Format>,
    ) -> Result<Projet, String> {
        if formats.is_empty() {
            return Err("Un projet garde au moins un format.".into());
        }
        let mut vus = std::collections::HashSet::new();
        if !formats.iter().all(|f| vus.insert(*f)) {
            return Err("Un format ne peut figurer qu'une fois.".into());
        }
        let dossier = self.racine()?.resoudre(chemin).map_err(|e| e.to_string())?;
        let mut projet = projet::lire(&dossier).map_err(|e| match e {
            ErreurProjet::FichierAbsent(_) => format!("« {chemin} » n'est pas un projet."),
            autre => autre.to_string(),
        })?;
        projet.formats = formats;
        projet::ecrire(&dossier, &projet).map_err(|e| e.to_string())?;
        Ok(projet)
    }

    /// Cherche des projets dans l'index (attend la fin d'une reconstruction en cours).
    pub fn chercher(&self, texte: &str, limite: usize) -> Result<Vec<Resultat>, String> {
        let racine = self.racine()?;
        let index = self.index_partage()?;
        let mut index = verrou(&index)?;
        let resultats = index
            .chercher(texte, limite.clamp(1, LIMITE_MAX))
            .map_err(|e| e.to_string())?;
        // L'index n'est qu'un cache : un projet créé puis renommé dans la même fenêtre de
        // regroupement de la surveillance n'arrive qu'en « créé » au nouveau nom, et l'ancienne
        // entrée resterait. On ne montre que ce qui existe encore sur le disque, et on retire le reste.
        let (presents, fantomes): (Vec<_>, Vec<_>) = resultats.into_iter().partition(|r| {
            racine
                .resoudre(&r.chemin_relatif)
                .is_ok_and(|absolu| absolu.join(FICHIER_PROJET).is_file())
        });
        for fantome in &fantomes {
            let _ = index.retirer(&fantome.chemin_relatif);
        }
        Ok(presents)
    }

    /// Chemin absolu à montrer dans le gestionnaire de fichiers, et vrai si c'est un dossier (on
    /// l'ouvre) ou faux si c'est un fichier (on le met en évidence dans son dossier).
    pub fn chemin_a_ouvrir(&self, chemin: &str) -> Result<(PathBuf, bool), String> {
        let absolu = self.racine()?.resoudre(chemin).map_err(|e| e.to_string())?;
        if !absolu.exists() {
            return Err(format!("« {chemin} » est introuvable."));
        }
        let dossier = absolu.is_dir();
        Ok((absolu, dossier))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::time::{Duration, Instant};
    use tempfile::TempDir;

    const ATTENTE: Duration = Duration::from_secs(15);

    /// État ouvert sur un dossier de travail temporaire, avec le canal des notifications.
    fn cadre() -> (TempDir, TempDir, EtatEspace, Receiver<Notification>) {
        let travail = TempDir::new().unwrap();
        let cache = TempDir::new().unwrap();
        let etat = EtatEspace::nouveau(cache.path().join("index.sqlite"));
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let emettre: Emetteur = Arc::new(move |n| {
            let _ = tx.lock().unwrap().send(n);
        });
        etat.ouvrir(travail.path(), emettre).unwrap();
        attendre(&rx, |n| *n == Notification::IndexPret);
        (travail, cache, etat, rx)
    }

    /// Attend, au plus `ATTENTE`, une notification qui satisfait `ok`.
    fn attendre(rx: &Receiver<Notification>, ok: impl Fn(&Notification) -> bool) {
        let fin = Instant::now() + ATTENTE;
        loop {
            let reste = fin.saturating_duration_since(Instant::now());
            match rx.recv_timeout(reste) {
                Ok(n) if ok(&n) => return,
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => panic!("notification attendue, rien reçu"),
                Err(RecvTimeoutError::Disconnected) => panic!("canal fermé"),
            }
        }
    }

    /// Cherche `texte` jusqu'à le trouver, en laissant passer les notifications.
    fn trouver(etat: &EtatEspace, rx: &Receiver<Notification>, texte: &str) -> Vec<Resultat> {
        let fin = Instant::now() + ATTENTE;
        loop {
            let r = etat.chercher(texte, 10).unwrap();
            if !r.is_empty() {
                return r;
            }
            assert!(Instant::now() < fin, "« {texte} » jamais indexé");
            let _ = rx.recv_timeout(Duration::from_millis(200));
        }
    }

    #[test]
    fn la_surveillance_indexe_et_retire_les_marques() {
        let (travail, _cache, etat, _rx) = cadre();
        let dossier = travail.path().join("marques/lumen");
        let (chemin, _) =
            champ_core::marques::creer(travail.path().join("marques"), "Lumen").unwrap();
        assert_eq!(chemin, dossier);
        let fin = Instant::now() + ATTENTE;
        let trouve = |etat: &EtatEspace| {
            etat.avec_index(|i| i.chercher_marques("lumen", 5))
                .unwrap()
                .len()
        };
        while trouve(&etat) == 0 {
            assert!(Instant::now() < fin, "marque jamais indexée");
            std::thread::sleep(Duration::from_millis(100));
        }
        std::fs::remove_dir_all(&dossier).unwrap();
        while trouve(&etat) != 0 {
            assert!(Instant::now() < fin, "marque jamais retirée");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    #[test]
    fn la_surveillance_indexe_et_retire_les_templates() {
        let (travail, _cache, etat, _rx) = cadre();
        let dossier = travail.path().join("templates/serie");
        std::fs::create_dir_all(&dossier).unwrap();
        std::fs::write(dossier.join("template.json"), r#"{"nom":"Série lumen"}"#).unwrap();
        let fin = Instant::now() + ATTENTE;
        let trouve = |etat: &EtatEspace| {
            etat.avec_index(|i| i.chercher_templates("lumen", 5))
                .unwrap()
                .len()
        };
        while trouve(&etat) == 0 {
            assert!(Instant::now() < fin, "template jamais indexé");
            std::thread::sleep(Duration::from_millis(100));
        }
        std::fs::remove_dir_all(&dossier).unwrap();
        while trouve(&etat) != 0 {
            assert!(Instant::now() < fin, "template jamais retiré");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    #[test]
    fn dossier_projet_exige_un_projet_dans_le_dossier_de_travail() {
        let (travail, _cache, etat, _rx) = cadre();
        let cree = etat.projet_creer("", "Film").unwrap();
        std::fs::create_dir(travail.path().join("vide")).unwrap();
        let (cle, dossier) = etat.dossier_projet(&cree).unwrap();
        assert_eq!(cle, "Film");
        assert!(dossier.join(FICHIER_PROJET).is_file());
        assert!(etat
            .dossier_projet("vide")
            .unwrap_err()
            .contains("n'est pas un projet"));
        assert!(etat.dossier_projet("../autre").is_err());
        assert!(etat.dossier_projet("absent").is_err());
    }

    #[test]
    fn sans_dossier_ouvert_chaque_commande_le_dit() {
        let cache = TempDir::new().unwrap();
        let etat = EtatEspace::nouveau(cache.path().join("index.sqlite"));
        let erreurs = [
            etat.arbre_lire().err(),
            etat.dossier_lister("").err(),
            etat.dossier_creer("", "a").err(),
            etat.element_renommer("a", "b").err(),
            etat.element_deplacer("a", "").err(),
            etat.element_supprimer("a").err(),
            etat.projet_creer("", "a").err(),
            etat.projet_lire("a").err(),
            etat.dossier_projet("a").err(),
            etat.chercher("a", 5).err(),
            etat.chemin_a_ouvrir("a").err(),
        ];
        for e in erreurs {
            assert_eq!(e.as_deref(), Some(AUCUN_DOSSIER));
        }
    }

    #[test]
    fn ouvrir_un_dossier_inexistant_echoue_sans_rien_ouvrir() {
        let t = TempDir::new().unwrap();
        let etat = EtatEspace::nouveau(t.path().join("cache/index.sqlite"));
        let emettre: Emetteur = Arc::new(|_| {});
        assert!(etat.ouvrir(&t.path().join("absent"), emettre).is_err());
        assert_eq!(etat.chemin_ouvert(), None);
    }

    #[test]
    fn creer_renommer_deplacer_et_lister() {
        let (_t, _c, etat, _rx) = cadre();
        assert_eq!(etat.dossier_creer("", "Clients").unwrap(), "Clients");
        assert_eq!(
            etat.dossier_creer("Clients", "Lumen").unwrap(),
            "Clients/Lumen"
        );
        assert_eq!(etat.dossier_creer("", "Archives").unwrap(), "Archives");
        assert_eq!(
            etat.element_renommer("Clients/Lumen", "Lumen 2026")
                .unwrap(),
            "Clients/Lumen 2026"
        );
        assert_eq!(
            etat.element_deplacer("Clients/Lumen 2026", "Archives")
                .unwrap(),
            "Archives/Lumen 2026"
        );
        let noms: Vec<_> = etat
            .dossier_lister("Archives")
            .unwrap()
            .into_iter()
            .map(|e| e.nom)
            .collect();
        assert_eq!(noms, ["Lumen 2026"]);
        let arbre = etat.arbre_lire().unwrap();
        let racine: Vec<_> = arbre
            .racine
            .enfants
            .iter()
            .map(|n| n.nom.as_str())
            .collect();
        assert_eq!(racine, ["Archives", "Clients"]);
    }

    #[test]
    fn les_refus_sont_des_messages_lisibles() {
        let (_t, _c, etat, _rx) = cadre();
        etat.dossier_creer("", "A").unwrap();
        assert!(etat
            .dossier_creer("", "A")
            .unwrap_err()
            .contains("existe déjà"));
        assert!(etat
            .dossier_creer("", "a/b")
            .unwrap_err()
            .contains("interdit"));
        assert!(etat
            .dossier_creer("", ".cache")
            .unwrap_err()
            .contains("caché"));
        assert!(etat.dossier_creer("", " A").unwrap_err().contains("espace"));
        assert!(etat
            .dossier_lister("nulle-part")
            .unwrap_err()
            .contains("introuvable"));
    }

    #[test]
    fn rien_ne_sort_du_dossier_de_travail() {
        let (_t, _c, etat, _rx) = cadre();
        etat.dossier_creer("", "A").unwrap();
        for chemin in ["../dehors", "/etc/passwd", "A/../../x"] {
            assert!(etat.element_supprimer(chemin).is_err(), "{chemin}");
            assert!(etat.element_renommer(chemin, "x").is_err(), "{chemin}");
            assert!(etat.element_deplacer(chemin, "A").is_err(), "{chemin}");
            assert!(etat.dossier_lister(chemin).is_err(), "{chemin}");
            assert!(etat.projet_lire(chemin).is_err(), "{chemin}");
            assert!(etat.chemin_a_ouvrir(chemin).is_err(), "{chemin}");
        }
        assert!(etat.element_deplacer("A", "../dehors").is_err());
        assert!(etat.projet_creer("../dehors", "P").is_err());
        // La racine elle-même est protégée.
        assert!(etat.element_supprimer("").is_err());
    }

    #[test]
    fn projet_autonomie_ecrire_change_seulement_l_autonomie() {
        let (t, _c, etat, _rx) = cadre();
        let chemin = etat.projet_creer("", "P").unwrap();
        let fichier = t.path().join("P/projet.json");
        let texte = fs::read_to_string(&fichier).unwrap();
        let texte = texte.replacen('{', "{\"inconnu\":{\"a\":[1,2]},", 1);
        fs::write(&fichier, texte).unwrap();

        let ecrit = etat
            .projet_autonomie_ecrire(&chemin, Autonomie::FaisEtMontre)
            .unwrap();
        assert_eq!(ecrit.autonomie, Autonomie::FaisEtMontre);

        let relu = fs::read_to_string(&fichier).unwrap();
        assert!(relu.contains("\"autonomie\": \"fais_et_montre\""), "{relu}");
        assert!(relu.contains("\"inconnu\""), "{relu}");
        assert!(relu.contains("\"nom\": \"P\""), "{relu}");
        assert_eq!(
            etat.projet_lire(&chemin).unwrap().autonomie,
            Autonomie::FaisEtMontre
        );

        // Garde de chemin : hors du dossier de travail, ou pas un projet.
        assert!(etat
            .projet_autonomie_ecrire("../dehors", Autonomie::DemandeTout)
            .is_err());
        etat.dossier_creer("", "Vide").unwrap();
        assert!(etat
            .projet_autonomie_ecrire("Vide", Autonomie::DemandeTout)
            .unwrap_err()
            .contains("n'est pas un projet"));
    }

    #[test]
    fn projet_formats_ecrire_change_seulement_les_formats() {
        let (t, _c, etat, _rx) = cadre();
        let chemin = etat.projet_creer("", "P").unwrap();
        let fichier = t.path().join("P/projet.json");
        let texte = fs::read_to_string(&fichier).unwrap();
        let texte = texte.replacen('{', "{\"inconnu\":{\"a\":[1,2]},", 1);
        fs::write(&fichier, texte).unwrap();
        etat.projet_autonomie_ecrire(&chemin, Autonomie::FaisEtMontre)
            .unwrap();

        let ecrit = etat
            .projet_formats_ecrire(&chemin, vec![Format::Paysage, Format::Vertical])
            .unwrap();
        assert_eq!(ecrit.formats, vec![Format::Paysage, Format::Vertical]);
        let relu = fs::read_to_string(&fichier).unwrap();
        assert!(relu.contains("\"9:16\""), "{relu}");
        assert!(relu.contains("\"inconnu\""), "{relu}");
        assert!(relu.contains("\"nom\": \"P\""), "{relu}");
        let lu = etat.projet_lire(&chemin).unwrap();
        assert_eq!(lu.formats, vec![Format::Paysage, Format::Vertical]);
        assert_eq!(lu.autonomie, Autonomie::FaisEtMontre);

        // Refus : liste vide, doublons, chemin hors du dossier, dossier qui n'est pas un projet.
        assert!(etat.projet_formats_ecrire(&chemin, vec![]).is_err());
        assert!(etat
            .projet_formats_ecrire(&chemin, vec![Format::Carre, Format::Carre])
            .is_err());
        assert_eq!(etat.projet_lire(&chemin).unwrap().formats, lu.formats);
        assert!(etat
            .projet_formats_ecrire("../dehors", vec![Format::Paysage])
            .is_err());
        etat.dossier_creer("", "Vide").unwrap();
        assert!(etat
            .projet_formats_ecrire("Vide", vec![Format::Paysage])
            .unwrap_err()
            .contains("n'est pas un projet"));
    }

    #[test]
    fn projet_creer_puis_lire_puis_chercher_le_trouve() {
        let (t, _c, etat, rx) = cadre();
        etat.dossier_creer("", "Clients").unwrap();
        let chemin = etat.projet_creer("Clients", "Campagne printemps").unwrap();
        assert_eq!(chemin, "Clients/Campagne printemps");
        assert!(t
            .path()
            .join("Clients/Campagne printemps/projet.json")
            .is_file());

        let projet = etat.projet_lire(&chemin).unwrap();
        assert_eq!(projet.nom, "Campagne printemps");

        let trouves = trouver(&etat, &rx, "camp print");
        assert_eq!(trouves[0].chemin_relatif, chemin);

        assert!(etat
            .projet_creer("Clients", "Campagne printemps")
            .unwrap_err()
            .contains("existe déjà"));
        assert!(etat
            .projet_lire("Clients")
            .unwrap_err()
            .contains("n'est pas un projet"));
        let (absolu, dossier) = etat.chemin_a_ouvrir(&chemin).unwrap();
        assert!(dossier && absolu.ends_with("Campagne printemps"));
    }

    #[test]
    fn la_surveillance_met_l_index_a_jour_puis_previent() {
        let (t, _c, etat, rx) = cadre();
        // Un projet apparaît sur le disque, sans passer par l'app.
        let (_, _) = projet::creer_projet(t.path(), "Atelier Lumen").unwrap();
        attendre(&rx, |n| matches!(n, Notification::ArbreChange(_)));
        let trouves = trouver(&etat, &rx, "lumen");
        assert_eq!(trouves[0].chemin_relatif, "Atelier Lumen");

        // Renommé : l'index suit (le nom du projet reste celui de son `projet.json`).
        etat.element_renommer("Atelier Lumen", "Studio Lumen")
            .unwrap();
        let fin = Instant::now() + ATTENTE;
        // Sous Windows (et parfois macOS), un renommage arrive en « supprimé » puis « créé » :
        // entre les deux, la recherche peut ne rien trouver. On attend l'état final.
        while etat
            .chercher("lumen", 10)
            .unwrap()
            .first()
            .map(|r| r.chemin_relatif.as_str())
            != Some("Studio Lumen")
        {
            assert!(Instant::now() < fin, "renommage jamais suivi par l'index");
            let _ = rx.recv_timeout(Duration::from_millis(200));
        }

        // Supprimé du disque : il disparaît de l'index.
        fs::remove_dir_all(t.path().join("Studio Lumen")).unwrap();
        let fin = Instant::now() + ATTENTE;
        while !etat.chercher("lumen", 10).unwrap().is_empty() {
            assert!(Instant::now() < fin, "projet jamais retiré de l'index");
            let _ = rx.recv_timeout(Duration::from_millis(200));
        }
    }

    #[test]
    fn l_agent_qui_ecrit_dans_scenes_ne_recharge_pas_a_chaque_ecriture() {
        let (t, _c, _etat, rx) = cadre();
        let (projet, _) = projet::creer_projet(t.path(), "Film").unwrap();
        let scene = projet.join("scenes").join("16x9");
        fs::create_dir_all(&scene).unwrap();
        // Laisse retomber la création du projet.
        while rx.recv_timeout(Duration::from_millis(1200)).is_ok() {}

        // Une rafale d'écritures, comme l'agent.
        for i in 0..6 {
            fs::write(scene.join("index.html"), format!("<p>{i}</p>")).unwrap();
        }
        fs::write(scene.join("style.css"), "p{}").unwrap();
        let attendu = Notification::CompositionModifiee {
            projet: "Film".into(),
        };
        attendre(&rx, |n| *n == attendu);
        // Pas un rechargement par écriture : le système peut étaler la rafale sur quelques lots
        // (trois vus sur un runner Linux chargé), jamais sur les sept écritures. Le dédoublonnage
        // dans un lot est testé dans `champ-fs`.
        let suite: Vec<_> =
            std::iter::from_fn(|| rx.recv_timeout(Duration::from_millis(1200)).ok())
                .filter(|n| *n == attendu)
                .collect();
        assert!(suite.len() <= 2, "rechargements en trop : {suite:?}");
    }

    #[test]
    fn un_dossier_de_projets_depose_d_un_coup_est_indexe() {
        let (t, _c, etat, rx) = cadre();
        let ailleurs = TempDir::new().unwrap();
        fs::create_dir(ailleurs.path().join("lot")).unwrap();
        projet::creer_projet(ailleurs.path().join("lot"), "Interieur").unwrap();
        fs::rename(ailleurs.path().join("lot"), t.path().join("lot")).unwrap();
        let trouves = trouver(&etat, &rx, "interieur");
        assert_eq!(trouves[0].chemin_relatif, "lot/Interieur");
    }

    #[test]
    fn une_entree_fantome_de_l_index_n_est_pas_montree_et_est_retiree() {
        let (t, _c, etat, rx) = cadre();
        projet::creer_projet(t.path(), "Atelier Lumen").unwrap();
        trouver(&etat, &rx, "lumen");
        // On fabrique un fantôme : l'index croit le projet ailleurs, où rien n'existe.
        {
            let index = etat.index_partage().unwrap();
            let mut index = index.lock().unwrap();
            index
                .renommer(t.path(), "Atelier Lumen", "Disparu/Atelier Lumen")
                .unwrap();
            assert_eq!(index.chercher("lumen", 10).unwrap().len(), 1);
        }
        // Le fantôme n'est pas montré. (La surveillance peut, sur une machine lente, réindexer le vrai
        // projet entre-temps : seul compte qu'aucun résultat ne pointe vers le chemin disparu.)
        let fantome = |r: &[champ_index::Resultat]| {
            r.iter().any(|r| r.chemin_relatif.starts_with("Disparu/"))
        };
        assert!(!fantome(&etat.chercher("lumen", 10).unwrap()));
        // Et il a été retiré de l'index lui-même.
        let index = etat.index_partage().unwrap();
        assert!(!fantome(
            &index.lock().unwrap().chercher("lumen", 10).unwrap()
        ));
    }

    #[test]
    fn changer_de_dossier_remplace_l_espace_et_l_index() {
        let (t, _c, etat, rx) = cadre();
        projet::creer_projet(t.path(), "Ancien").unwrap();
        trouver(&etat, &rx, "ancien");

        let autre = TempDir::new().unwrap();
        projet::creer_projet(autre.path(), "Nouveau").unwrap();
        let (tx, rx2) = mpsc::channel();
        let tx = Mutex::new(tx);
        let emettre: Emetteur = Arc::new(move |n| {
            let _ = tx.lock().unwrap().send(n);
        });
        etat.ouvrir(autre.path(), emettre).unwrap();
        attendre(&rx2, |n| *n == Notification::IndexPret);

        assert!(etat.chercher("ancien", 5).unwrap().is_empty());
        assert_eq!(etat.chercher("nouveau", 5).unwrap().len(), 1);
        assert_eq!(
            etat.chemin_ouvert().unwrap(),
            Racine::ouvrir(autre.path()).unwrap().chemin()
        );
        // L'ancienne surveillance est arrêtée : plus rien ne vient de l'ancien dossier.
        projet::creer_projet(t.path(), "Apres").unwrap();
        std::thread::sleep(Duration::from_millis(1200));
        assert!(etat.chercher("apres", 5).unwrap().is_empty());
    }
}
