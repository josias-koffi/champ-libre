//! Commandes des marques : fiches, règles, import de fichiers, rattachement à un projet et contrôle
//! de la charte avant l'export.
//!
//! Les marques vivent dans `<dossier de travail>/marques/<dossier>/marque.json`. L'interface ne
//! manipule que le nom du dossier (`atelier-lumen`), jamais un chemin. Un projet rattaché garde une
//! copie de la marque dans `<projet>/marque/` : l'aperçu et le rendu ne lisent que le projet.
//!
//! La logique est dans des fonctions simples sur [`EtatEspace`] ; les commandes Tauri ne font que les appeler.

use std::path::{Path, PathBuf};

use champ_core::controle::{self, RapportControle};
use champ_core::marque_fichiers::{self, BilanCopie, FichierImporte};
use champ_core::marques::{self, Marque, ResumeMarque, DOSSIER_MARQUES};
use champ_core::projet::{self, Format};
use champ_index::{Resultat, ResultatMarque};
use champ_render::rendu::nom_de_format;
use tauri::State;

use crate::espace::EtatEspace;

/// Nombre maximal de marques renvoyées par une recherche.
const LIMITE_RECHERCHE: usize = 50;

/// Vérifie qu'un nom reçu de l'interface est bien un nom de dossier de marque (pas un chemin).
fn valider_dossier(dossier: &str) -> Result<&str, String> {
    let interdit = dossier.is_empty()
        || dossier.contains(['/', '\\', ':', '\0'])
        || dossier.contains("..")
        || dossier.starts_with('.')
        || dossier.trim() != dossier;
    if interdit {
        return Err(format!("« {dossier} » n'est pas un nom de marque valide."));
    }
    Ok(dossier)
}

/// Dossier d'une marque existante (avec son `marque.json`), nom validé.
fn dossier_existant(espace: &EtatEspace, dossier: &str) -> Result<PathBuf, String> {
    let dossier = valider_dossier(dossier)?;
    let chemin = espace
        .dossier_travail()?
        .join(DOSSIER_MARQUES)
        .join(dossier);
    if !chemin.join(marques::FICHIER_MARQUE).is_file() {
        return Err(format!("La marque « {dossier} » n'existe pas."));
    }
    Ok(chemin)
}

/// Met à jour l'index pour une marque (retirée de l'index si elle a disparu).
fn reindexer(espace: &EtatEspace, dossier: &str) -> Result<(), String> {
    let travail = espace.dossier_travail()?;
    espace.avec_index(|i| i.indexer_marque(&travail, dossier))
}

/// La marque d'un projet (nom de dossier dans `projet.json`) si elle existe dans `<travail>/marques/`.
pub fn dossier_marque_du_projet(dossier_travail: &Path, dossier_projet: &Path) -> Option<PathBuf> {
    let projet = projet::lire(dossier_projet).ok()?;
    let nom = projet.marque?;
    valider_dossier(&nom).ok()?;
    let chemin = dossier_travail.join(DOSSIER_MARQUES).join(&nom);
    chemin
        .join(marques::FICHIER_MARQUE)
        .is_file()
        .then_some(chemin)
}

/// Recopie la marque `dossier` dans chaque projet qui la cite. Un projet en échec est signalé dans le
/// journal et n'arrête pas les autres. Renvoie les chemins relatifs des projets rafraîchis.
pub fn rafraichir_projets_de_la_marque(espace: &EtatEspace, dossier: &str) -> Vec<String> {
    let Ok(marque) = dossier_existant(espace, dossier) else {
        return Vec::new();
    };
    let projets = match espace.avec_index(|i| i.projets_de_la_marque(dossier)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Marques : projets de « {dossier} » introuvables : {e}");
            return Vec::new();
        }
    };
    let mut faits = Vec::new();
    for p in projets {
        let copie = espace.dossier_projet(&p.chemin_relatif).and_then(|(_, d)| {
            marque_fichiers::copier_dans_projet(&marque, &d).map_err(|e| e.to_string())
        });
        match copie {
            Ok(_) => faits.push(p.chemin_relatif),
            Err(e) => eprintln!(
                "Marques : copie dans « {} » impossible : {e}",
                p.chemin_relatif
            ),
        }
    }
    faits
}

/// Après une écriture : réindexe la marque et rafraîchit les copies des projets.
fn apres_ecriture(espace: &EtatEspace, dossier: &str) {
    if let Err(e) = reindexer(espace, dossier) {
        eprintln!("Marques : index de « {dossier} » non mis à jour : {e}");
    }
    rafraichir_projets_de_la_marque(espace, dossier);
}

fn lister(espace: &EtatEspace) -> Result<Vec<ResumeMarque>, String> {
    Ok(marques::lister(
        espace.dossier_travail()?.join(DOSSIER_MARQUES),
    ))
}

fn lire(espace: &EtatEspace, dossier: &str) -> Result<Marque, String> {
    marques::lire(dossier_existant(espace, dossier)?).map_err(|e| e.to_string())
}

fn creer(espace: &EtatEspace, nom: &str) -> Result<String, String> {
    let travail = espace.dossier_travail()?;
    let (chemin, _) =
        marques::creer(travail.join(DOSSIER_MARQUES), nom).map_err(|e| e.to_string())?;
    let dossier = chemin
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or("Dossier de marque illisible.")?;
    if let Err(e) = reindexer(espace, &dossier) {
        eprintln!("Marques : index de « {dossier} » non mis à jour : {e}");
    }
    Ok(dossier)
}

fn ecrire(espace: &EtatEspace, dossier: &str, marque: &Marque) -> Result<(), String> {
    marques::ecrire(dossier_existant(espace, dossier)?, marque).map_err(|e| e.to_string())?;
    apres_ecriture(espace, dossier);
    Ok(())
}

fn importer(
    espace: &EtatEspace,
    dossier: &str,
    fichiers: &[String],
) -> Result<Vec<FichierImporte>, String> {
    let chemins: Vec<PathBuf> = fichiers.iter().map(PathBuf::from).collect();
    let importes = marque_fichiers::importer(&dossier_existant(espace, dossier)?, &chemins)
        .map_err(|e| e.to_string())?;
    apres_ecriture(espace, dossier);
    Ok(importes)
}

fn modifier_regle(
    espace: &EtatEspace,
    dossier: &str,
    id: &str,
    action: impl FnOnce(&mut Marque, &str) -> bool,
) -> Result<(), String> {
    let chemin = dossier_existant(espace, dossier)?;
    let mut marque = marques::lire(&chemin).map_err(|e| e.to_string())?;
    if !action(&mut marque, id) {
        return Err(format!("La règle « {id} » n'existe pas."));
    }
    marques::ecrire(&chemin, &marque).map_err(|e| e.to_string())?;
    apres_ecriture(espace, dossier);
    Ok(())
}

fn rattacher(
    espace: &EtatEspace,
    projet: &str,
    marque: Option<&str>,
) -> Result<Option<BilanCopie>, String> {
    let (cle, dossier_projet) = espace.dossier_projet(projet)?;
    let mut fiche = projet::lire(&dossier_projet).map_err(|e| e.to_string())?;
    let bilan = match marque {
        Some(nom) => {
            let source = dossier_existant(espace, nom)?;
            // La copie d'abord : si elle échoue, `projet.json` reste inchangé.
            let bilan = marque_fichiers::copier_dans_projet(&source, &dossier_projet)
                .map_err(|e| e.to_string())?;
            fiche.marque = Some(nom.to_string());
            Some(bilan)
        }
        None => {
            fiche.marque = None;
            None
        }
    };
    projet::ecrire(&dossier_projet, &fiche).map_err(|e| e.to_string())?;
    if marque.is_none() {
        marque_fichiers::retirer_du_projet(&dossier_projet).map_err(|e| e.to_string())?;
    }
    let travail = espace.dossier_travail()?;
    espace.avec_index(|i| i.indexer_projet(&travail, &cle))?;
    Ok(bilan)
}

/// Contrôle les couleurs et polices de chaque format du projet (et des clips) face à sa marque.
fn controler(espace: &EtatEspace, projet: &str) -> Result<Option<RapportControle>, String> {
    let (_, dossier_projet) = espace.dossier_projet(projet)?;
    let fiche = projet::lire(&dossier_projet).map_err(|e| e.to_string())?;
    let Some(nom) = fiche.marque.as_deref() else {
        return Ok(None);
    };
    let marque = lire(espace, nom)?;
    let erreur = |e: controle::ErreurControle| e.to_string();

    let mut dossiers: Vec<PathBuf> = Vec::new();
    let mut rapport = RapportControle::default();
    for (i, format) in fiche.formats.iter().enumerate() {
        let propre = Path::new("scenes").join(nom_de_format(*format));
        if dossier_projet.join(&propre).join("index.html").is_file() {
            dossiers.push(propre);
        } else if i == 0 && dossier_projet.join("scenes/index.html").is_file() {
            // Composition générale du format principal : tout `scenes/` sauf les dossiers de format et de clips.
            let autres: Vec<PathBuf> = [
                Format::Paysage,
                Format::Vertical,
                Format::Carre,
                Format::Portrait,
            ]
            .iter()
            .map(|f| Path::new("scenes").join(nom_de_format(*f)))
            .chain([PathBuf::from("scenes/clips")])
            .collect();
            let fichiers: Vec<PathBuf> =
                controle::fichiers_a_controler(&dossier_projet.join("scenes"))
                    .map_err(erreur)?
                    .into_iter()
                    .filter(|f| {
                        let rel = f.strip_prefix(&dossier_projet).unwrap_or(f);
                        !autres.iter().any(|a| rel.starts_with(a))
                    })
                    .collect();
            fusionner(
                &mut rapport,
                controle::controler_fichiers(&dossier_projet, &fichiers, &marque)
                    .map_err(erreur)?,
            );
        }
    }
    if dossier_projet.join("scenes/clips").is_dir() {
        dossiers.push(PathBuf::from("scenes/clips"));
    }
    for d in dossiers {
        fusionner(
            &mut rapport,
            controle::controler_composition(&dossier_projet, &d, &marque).map_err(erreur)?,
        );
    }
    Ok(Some(rapport))
}

/// Ajoute un rapport à un autre, sans doublon de fichier.
fn fusionner(total: &mut RapportControle, autre: RapportControle) {
    for f in autre.fichiers_controles {
        if !total.fichiers_controles.contains(&f) {
            total.fichiers_controles.push(f);
        }
    }
    for e in autre.ecarts {
        if !total.ecarts.contains(&e) {
            total.ecarts.push(e);
        }
    }
}

/// Les marques du dossier de travail, triées par nom.
#[tauri::command]
pub async fn marques_lister(espace: State<'_, EtatEspace>) -> Result<Vec<ResumeMarque>, String> {
    lister(&espace)
}

/// La fiche d'une marque.
#[tauri::command]
pub async fn marque_lire(dossier: String, espace: State<'_, EtatEspace>) -> Result<Marque, String> {
    lire(&espace, &dossier)
}

/// Crée une marque vide et renvoie le nom de son dossier.
#[tauri::command]
pub async fn marque_creer(nom: String, espace: State<'_, EtatEspace>) -> Result<String, String> {
    creer(&espace, &nom)
}

/// Enregistre la fiche d'une marque.
#[tauri::command]
pub async fn marque_ecrire(
    dossier: String,
    marque: Marque,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    ecrire(&espace, &dossier, &marque)
}

/// Copie des fichiers (logo, polices) dans une marque.
#[tauri::command]
pub async fn marque_importer(
    dossier: String,
    fichiers: Vec<String>,
    espace: State<'_, EtatEspace>,
) -> Result<Vec<FichierImporte>, String> {
    importer(&espace, &dossier, &fichiers)
}

/// Active ou désactive une règle de la marque.
#[tauri::command]
pub async fn regle_activer(
    dossier: String,
    id: String,
    active: bool,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    modifier_regle(&espace, &dossier, &id, |m, id| m.activer_regle(id, active))
}

/// Retire une règle de la marque.
#[tauri::command]
pub async fn regle_retirer(
    dossier: String,
    id: String,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    modifier_regle(&espace, &dossier, &id, |m, id| {
        m.retirer_regle(id).is_some()
    })
}

/// Cherche des marques (nom, ton, règles, couleurs, polices).
#[tauri::command]
pub async fn marques_chercher(
    texte: String,
    espace: State<'_, EtatEspace>,
) -> Result<Vec<ResultatMarque>, String> {
    espace.avec_index(|i| i.chercher_marques(&texte, LIMITE_RECHERCHE))
}

/// Les projets rattachés à une marque.
#[tauri::command]
pub async fn marque_projets(
    dossier: String,
    espace: State<'_, EtatEspace>,
) -> Result<Vec<Resultat>, String> {
    let dossier = valider_dossier(&dossier)?;
    espace.avec_index(|i| i.projets_de_la_marque(dossier))
}

/// Montre le dossier d'une marque dans le gestionnaire de fichiers.
#[tauri::command]
pub async fn marque_ouvrir_dossier(
    dossier: String,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    let dossier = valider_dossier(&dossier)?;
    crate::ouvrir_dans_gestionnaire(format!("{DOSSIER_MARQUES}/{dossier}"), espace).await
}

/// Rattache un projet à une marque (ou le détache avec `None`) et copie la marque dans le projet.
/// Renvoie le bilan de la copie, `None` pour un détachement.
#[tauri::command]
pub async fn projet_rattacher_marque(
    projet: String,
    marque: Option<String>,
    espace: State<'_, EtatEspace>,
) -> Result<Option<BilanCopie>, String> {
    rattacher(&espace, &projet, marque.as_deref())
}

/// Contrôle la charte du projet avant l'export. `None` si le projet n'a pas de marque.
#[tauri::command]
pub async fn charte_controler(
    projet: String,
    espace: State<'_, EtatEspace>,
) -> Result<Option<RapportControle>, String> {
    controler(&espace, &projet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::espace::{Emetteur, Notification};
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tempfile::TempDir;

    fn cadre() -> (TempDir, TempDir, EtatEspace) {
        let travail = TempDir::new().unwrap();
        let cache = TempDir::new().unwrap();
        std::fs::create_dir_all(travail.path().join("marques")).unwrap();
        let etat = EtatEspace::nouveau(cache.path().join("index.sqlite"));
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let emettre: Emetteur = Arc::new(move |n| {
            let _ = tx.lock().unwrap().send(n);
        });
        etat.ouvrir(travail.path(), emettre).unwrap();
        while let Ok(n) = rx.recv_timeout(Duration::from_secs(15)) {
            if n == Notification::IndexPret {
                break;
            }
        }
        (travail, cache, etat)
    }

    #[test]
    fn nom_de_dossier_valide() {
        assert!(valider_dossier("atelier-lumen").is_ok());
        for mauvais in ["", "a/b", "a\\b", "..", "a..b", ".cache", "c:x", " a"] {
            assert!(valider_dossier(mauvais).is_err(), "{mauvais}");
        }
    }

    #[test]
    fn creer_lister_ecrire_lire() {
        let (_t, _c, etat) = cadre();
        let d = creer(&etat, "Atelier Lumen").unwrap();
        assert_eq!(d, "atelier-lumen");
        assert!(creer(&etat, "Atelier Lumen").is_err());
        let liste = lister(&etat).unwrap();
        assert_eq!(liste.len(), 1);
        assert_eq!(liste[0].nom, "Atelier Lumen");

        let mut m = lire(&etat, &d).unwrap();
        m.ton = Some("chaleureux".into());
        ecrire(&etat, &d, &m).unwrap();
        assert_eq!(lire(&etat, &d).unwrap().ton.as_deref(), Some("chaleureux"));
        let trouvees = etat
            .avec_index(|i| i.chercher_marques("chaleureux", 5))
            .unwrap();
        assert_eq!(trouvees.len(), 1);

        assert!(lire(&etat, "../x").is_err());
        assert!(lire(&etat, "absente").unwrap_err().contains("n'existe pas"));
    }

    #[test]
    fn regles_activer_et_retirer() {
        let (_t, _c, etat) = cadre();
        let d = creer(&etat, "Lumen").unwrap();
        let mut m = lire(&etat, &d).unwrap();
        let id = m
            .ajouter_regle(
                "Toujours le logo en bas",
                champ_core::marques::OrigineRegle::Manuelle,
            )
            .id
            .clone();
        ecrire(&etat, &d, &m).unwrap();
        modifier_regle(&etat, &d, &id, |m, id| m.activer_regle(id, false)).unwrap();
        assert!(!lire(&etat, &d).unwrap().regles[0].active);
        modifier_regle(&etat, &d, &id, |m, id| m.retirer_regle(id).is_some()).unwrap();
        assert!(lire(&etat, &d).unwrap().regles.is_empty());
        assert!(
            modifier_regle(&etat, &d, "inconnue", |m, id| m.retirer_regle(id).is_some()).is_err()
        );
    }

    fn projet_et_marque(etat: &EtatEspace, travail: &Path) -> (String, PathBuf) {
        let d = creer(etat, "Lumen").unwrap();
        std::fs::write(travail.join("marques/lumen/logo.svg"), "<svg/>").unwrap();
        let mut m = lire(etat, &d).unwrap();
        m.logo = Some("logo.svg".into());
        ecrire(etat, &d, &m).unwrap();
        let p = etat.projet_creer("", "Film").unwrap();
        (p.clone(), travail.join(&p))
    }

    #[test]
    fn rattacher_copie_puis_detache() {
        let (t, _c, etat) = cadre();
        let (p, dossier) = projet_et_marque(&etat, t.path());
        let bilan = rattacher(&etat, &p, Some("lumen")).unwrap().unwrap();
        assert!(bilan.fichiers.iter().any(|f| f.contains("logo.svg")));
        assert!(dossier.join("marque/logo.svg").is_file());
        assert_eq!(
            projet::lire(&dossier).unwrap().marque.as_deref(),
            Some("lumen")
        );
        assert_eq!(
            dossier_marque_du_projet(t.path(), &dossier),
            Some(t.path().join("marques/lumen"))
        );
        let liés = etat
            .avec_index(|i| i.projets_de_la_marque("lumen"))
            .unwrap();
        assert_eq!(liés.len(), 1);

        assert!(rattacher(&etat, &p, Some("absente")).is_err());
        assert!(rattacher(&etat, &p, Some("../x")).is_err());

        assert!(rattacher(&etat, &p, None).unwrap().is_none());
        assert!(!dossier.join("marque").exists());
        assert_eq!(projet::lire(&dossier).unwrap().marque, None);
        assert_eq!(dossier_marque_du_projet(t.path(), &dossier), None);
    }

    #[test]
    fn ecrire_une_marque_rafraichit_les_projets() {
        let (t, _c, etat) = cadre();
        let (p, dossier) = projet_et_marque(&etat, t.path());
        rattacher(&etat, &p, Some("lumen")).unwrap();
        let mut m = lire(&etat, "lumen").unwrap();
        m.ton = Some("sobre".into());
        ecrire(&etat, "lumen", &m).unwrap();
        let copie = std::fs::read_to_string(dossier.join("marque/marque.json")).unwrap();
        assert!(copie.contains("sobre"));
    }

    #[test]
    fn charte_controler_sans_marque_puis_avec() {
        let (t, _c, etat) = cadre();
        let (p, dossier) = projet_et_marque(&etat, t.path());
        assert_eq!(controler(&etat, &p).unwrap(), None);

        let mut m = lire(&etat, "lumen").unwrap();
        m.couleurs.push(champ_core::marques::Couleur {
            nom: "Encre".into(),
            hex: "#112233".into(),
            role: champ_core::marques::RoleCouleur::Accent,
        });
        ecrire(&etat, "lumen", &m).unwrap();
        rattacher(&etat, &p, Some("lumen")).unwrap();

        std::fs::create_dir_all(dossier.join("scenes/16x9")).unwrap();
        std::fs::create_dir_all(dossier.join("scenes/clips/a")).unwrap();
        std::fs::write(
            dossier.join("scenes/16x9/index.html"),
            "<p style=\"color:#ff0000\">x</p>",
        )
        .unwrap();
        std::fs::write(
            dossier.join("scenes/clips/a/index.html"),
            "<p style=\"color:#112233\">x</p>",
        )
        .unwrap();
        let r = controler(&etat, &p).unwrap().unwrap();
        assert_eq!(r.fichiers_controles.len(), 2);
        assert_eq!(r.ecarts.len(), 1);
        assert_eq!(r.ecarts[0].valeur_normalisee, "#ff0000");
    }
}
