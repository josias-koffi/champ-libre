//! Commandes des templates : lister, lire, enregistrer depuis un projet, partir d'un template.
//!
//! Les templates vivent dans `<dossier de travail>/templates/<dossier>/template.json`. L'interface ne
//! manipule que le nom du dossier (`serie-formation`), jamais un chemin. Un template se propose, il ne
//! s'impose jamais : `projet_depuis_template` crée un projet à part, le template n'est pas modifié.
//!
//! La logique est dans des fonctions simples sur [`EtatEspace`] ; les commandes Tauri ne font que les appeler.

use std::path::{Path, PathBuf};

use champ_core::marque_fichiers;
use champ_core::marques::{self, DOSSIER_MARQUES};
use champ_core::projet::{self, Depart};
use champ_core::templates::{
    self, Emplacement, ResumeTemplate, Template, DOSSIER_TEMPLATES, FICHIER_TEMPLATE,
};
use champ_index::ResultatTemplate;
use tauri::State;

use crate::apercu::Apercu;
use crate::espace::EtatEspace;

/// Nombre maximal de templates renvoyés par une recherche.
const LIMITE_RECHERCHE: usize = 50;

/// Vérifie qu'un nom reçu de l'interface est bien un nom de dossier (pas un chemin).
fn valider_dossier<'a>(dossier: &'a str, genre: &str) -> Result<&'a str, String> {
    let interdit = dossier.is_empty()
        || dossier.contains(['/', '\\', ':', '\0'])
        || dossier.contains("..")
        || dossier.starts_with('.')
        || dossier.trim() != dossier;
    if interdit {
        return Err(format!("« {dossier} » n'est pas un nom de {genre} valide."));
    }
    Ok(dossier)
}

/// Dossier d'un template existant (avec son `template.json`), nom validé.
fn dossier_existant(espace: &EtatEspace, dossier: &str) -> Result<PathBuf, String> {
    let dossier = valider_dossier(dossier, "template")?;
    let chemin = espace
        .dossier_travail()?
        .join(DOSSIER_TEMPLATES)
        .join(dossier);
    if !chemin.join(FICHIER_TEMPLATE).is_file() {
        return Err(format!("Le template « {dossier} » n'existe pas."));
    }
    Ok(chemin)
}

/// Met à jour l'index pour un template (retiré de l'index s'il a disparu).
fn reindexer(espace: &EtatEspace, dossier: &str) {
    let resultat = espace
        .dossier_travail()
        .and_then(|travail| espace.avec_index(|i| i.indexer_template(&travail, dossier)));
    if let Err(e) = resultat {
        eprintln!("Templates : index de « {dossier} » non mis à jour : {e}");
    }
}

fn nom_du_dossier(chemin: &Path) -> Result<String, String> {
    chemin
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| "Dossier de template illisible.".to_string())
}

fn lister(espace: &EtatEspace) -> Result<Vec<ResumeTemplate>, String> {
    Ok(templates::lister(
        espace.dossier_travail()?.join(DOSSIER_TEMPLATES),
    ))
}

fn lire(espace: &EtatEspace, dossier: &str) -> Result<Template, String> {
    templates::lire(dossier_existant(espace, dossier)?).map_err(|e| e.to_string())
}

/// Enregistre le projet `projet` (chemin relatif) comme template ; renvoie le nom du dossier créé.
/// Si l'aperçu échoue, le template qui vient d'être créé est retiré : tout ou rien.
fn enregistrer(
    espace: &EtatEspace,
    projet: &str,
    nom: &str,
    description: &str,
    emplacements: Vec<Emplacement>,
    notes: Option<String>,
    apercu: Option<&str>,
) -> Result<String, String> {
    let (_, dossier_projet) = espace.dossier_projet(projet)?;
    let dossier_templates = espace.dossier_travail()?.join(DOSSIER_TEMPLATES);
    let (chemin, _) = templates::enregistrer_depuis_projet(
        &dossier_templates,
        &dossier_projet,
        nom,
        description,
        emplacements,
        notes,
    )
    .map_err(|e| e.to_string())?;
    if let Some(png) = apercu.filter(|p| !p.trim().is_empty()) {
        if let Err(e) = templates::copier_apercu(&chemin, png) {
            let _ = std::fs::remove_dir_all(&chemin);
            return Err(e.to_string());
        }
    }
    let dossier = nom_du_dossier(&chemin)?;
    reindexer(espace, &dossier);
    Ok(dossier)
}

fn ecrire(espace: &EtatEspace, dossier: &str, template: &Template) -> Result<(), String> {
    let chemin = dossier_existant(espace, dossier)?;
    // L'interface ne connaît pas les champs inconnus de template.json (`autres`) : on garde ceux du disque.
    let mut fiche = template.clone();
    if fiche.autres.is_empty() {
        if let Ok(actuel) = templates::lire(&chemin) {
            fiche.autres = actuel.autres;
        }
    }
    templates::ecrire(&chemin, &fiche).map_err(|e| e.to_string())?;
    reindexer(espace, dossier);
    Ok(())
}

/// Envoie le template à la corbeille du système (récupérable) et le retire de l'index.
fn supprimer(espace: &EtatEspace, dossier: &str) -> Result<(), String> {
    dossier_existant(espace, dossier)?;
    espace.element_supprimer(&format!("{DOSSIER_TEMPLATES}/{dossier}"))?;
    reindexer(espace, dossier);
    Ok(())
}

/// Crée un projet à partir du template `dossier`, dans le dossier `parent` (chemin relatif, vide pour la
/// racine). Si le template cite une marque qui existe encore, la copie dans le projet et la lui rattache.
/// Renvoie le chemin relatif du projet.
fn projet_depuis(
    espace: &EtatEspace,
    dossier: &str,
    parent: &str,
    nom: &str,
) -> Result<String, String> {
    let source = dossier_existant(espace, dossier)?;
    let template = templates::lire(&source).map_err(|e| e.to_string())?;
    let dossier_parent = espace.dossier_existant(parent)?;
    let cree =
        templates::creer_projet_depuis(&source, &dossier_parent, nom).map_err(|e| e.to_string())?;
    if let Err(e) = noter_depart(&cree) {
        eprintln!("Templates : point de départ non noté dans « {nom} » : {e}");
    }
    if let Err(e) = rattacher_marque(espace, &template, &cree) {
        // Le projet est créé et utilisable : la marque se rattachera à la main.
        eprintln!("Templates : marque du template non rattachée à « {nom} » : {e}");
    }
    let relatif = espace.chemin_relatif(&cree)?;
    let travail = espace.dossier_travail()?;
    espace.avec_index(|i| i.indexer_projet(&travail, &relatif))?;
    Ok(relatif)
}

/// Note dans `projet.json` que la personne est partie d'un template.
fn noter_depart(dossier_projet: &Path) -> Result<(), String> {
    let mut fiche = projet::lire(dossier_projet).map_err(|e| e.to_string())?;
    fiche.depart = Some(Depart::Template);
    projet::ecrire(dossier_projet, &fiche).map_err(|e| e.to_string())
}

/// Recopie la marque du template (si elle existe) dans le projet et l'écrit dans `projet.json`.
fn rattacher_marque(
    espace: &EtatEspace,
    template: &Template,
    dossier_projet: &Path,
) -> Result<(), String> {
    let Some(nom) = template.marque.as_deref() else {
        return Ok(());
    };
    let nom = valider_dossier(nom, "marque")?;
    let source = espace.dossier_travail()?.join(DOSSIER_MARQUES).join(nom);
    if !source.join(marques::FICHIER_MARQUE).is_file() {
        return Err(format!("la marque « {nom} » n'existe plus"));
    }
    marque_fichiers::copier_dans_projet(&source, dossier_projet).map_err(|e| e.to_string())?;
    let mut fiche = projet::lire(dossier_projet).map_err(|e| e.to_string())?;
    fiche.marque = Some(nom.to_string());
    projet::ecrire(dossier_projet, &fiche).map_err(|e| e.to_string())
}

// --------------------------------------------------------------------------- Outils de l'agent

/// Nombre maximal de templates cités à l'agent quand le projet n'en a pas.
const LISTE_AGENT_MAX: usize = 20;

/// Longueur maximale d'une description dans cette liste (en caractères).
const DESCRIPTION_LISTE_MAX: usize = 120;

/// La liste courte des templates du dossier de travail, pour l'agent (une ligne par template).
fn liste_pour_agent(travail: &Path) -> String {
    let liste: Vec<ResumeTemplate> = templates::lister(travail.join(DOSSIER_TEMPLATES))
        .into_iter()
        .filter(|t| t.erreur.is_none())
        .collect();
    if liste.is_empty() {
        return "Il n'y a aucun template dans le dossier de travail.".to_string();
    }
    let mut t = String::from(
        "Templates disponibles (propose-les, ne les impose pas ; template_lire avec « template » \
         en lit un) :",
    );
    for r in liste.iter().take(LISTE_AGENT_MAX) {
        let description: String = r
            .description
            .trim()
            .chars()
            .take(DESCRIPTION_LISTE_MAX)
            .collect();
        t.push_str(&format!("\n- {} : {}", r.dossier, r.nom));
        if !description.is_empty() {
            t.push_str(&format!(" — {description}"));
        }
    }
    if liste.len() > LISTE_AGENT_MAX {
        t.push_str(&format!("\n… et {} autres.", liste.len() - LISTE_AGENT_MAX));
    }
    t
}

/// `template_lire` : le template demandé, à défaut celui dont le projet est parti (`projet.json`), en
/// texte pour l'agent. Sans template : le dit, avec la liste courte des templates disponibles.
pub(crate) fn lire_pour_agent(
    travail: &Path,
    dossier_projet: &Path,
    demande: Option<&str>,
) -> Result<String, String> {
    let (dossier, demande_explicite) = match demande {
        Some(d) => (valider_dossier(d, "template")?.to_string(), true),
        None => {
            let fiche = projet::lire(dossier_projet).map_err(|e| e.to_string())?;
            match fiche.template {
                Some(d) => (d, false),
                None => {
                    return Ok(format!(
                        "Le projet n'est pas parti d'un template.\n{}",
                        liste_pour_agent(travail)
                    ))
                }
            }
        }
    };
    let chemin = travail.join(DOSSIER_TEMPLATES).join(&dossier);
    if !chemin.join(FICHIER_TEMPLATE).is_file() {
        let quoi = if demande_explicite {
            format!("Le template « {dossier} » n'existe pas.")
        } else {
            format!("Le projet est parti du template « {dossier} », qui n'existe plus.")
        };
        return Err(format!("{quoi}\n{}", liste_pour_agent(travail)));
    }
    let template = templates::lire(&chemin).map_err(|e| e.to_string())?;
    Ok(template.texte_pour_agent())
}

/// L'aperçu d'un projet : l'image PNG de son rendu le plus récent qui en a une (`rendus/vN/image.png`, ou
/// la première PNG de la version). Pas d'aperçu si les rendus sont des vidéos : Champ n'en extrait pas
/// d'image ici.
fn apercu_recent(dossier_projet: &Path) -> Option<PathBuf> {
    let versions = champ_core::versions::lister(dossier_projet).ok()?;
    versions.iter().rev().find_map(|v| {
        let png =
            |f: &&champ_core::versions::FichierRendu| f.fichier.to_lowercase().ends_with(".png");
        let fichier = v
            .fichiers
            .iter()
            .filter(png)
            .find(|f| f.fichier == "image.png")
            .or_else(|| v.fichiers.iter().find(png))?;
        let chemin = dossier_projet
            .join(format!("rendus/v{}", v.numero))
            .join(&fichier.fichier);
        chemin.is_file().then_some(chemin)
    })
}

/// Avant d'ouvrir la carte : le projet a-t-il de quoi faire un template ?
pub(crate) fn verifier_projet_enregistrable(dossier_projet: &Path) -> Result<(), String> {
    if dossier_projet
        .join(champ_core::templates::DOSSIER_SCENES)
        .is_dir()
    {
        return Ok(());
    }
    Err(
        "Le projet n'a pas encore de compositions (scenes/) : il n'y a rien à garder comme \
         template. N'insiste pas."
            .to_string(),
    )
}

/// Enregistre le projet comme template avec la fiche relue par la personne : `scenes/` copiées, fiche,
/// et l'aperçu du rendu le plus récent s'il y en a un. Renvoie le nom du dossier créé et, si besoin, une
/// remarque pour l'agent (pas d'aperçu).
pub(crate) fn enregistrer_proposition(
    travail: &Path,
    dossier_projet: &Path,
    p: &champ_mcp::PropositionTemplate,
) -> Result<(String, Option<String>), String> {
    let (chemin, _) =
        templates::enregistrer_depuis_projet(
            travail.join(DOSSIER_TEMPLATES),
            dossier_projet,
            &p.nom,
            &p.description,
            p.emplacements.clone(),
            p.notes.clone(),
        )
        .map_err(|e| match e {
            templates::ErreurTemplate::DejaExistant(c) => format!(
            "La personne a accepté, mais un template occupe déjà le dossier « {} » : rien n'a été \
             enregistré. Propose-le de nouveau avec un autre nom.",
            c.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        ),
            autre => format!("Champ n'a pas pu enregistrer le template : {autre}"),
        })?;
    let remarque = match apercu_recent(dossier_projet) {
        Some(png) => match templates::copier_apercu(&chemin, png) {
            Ok(()) => None,
            Err(e) => Some(format!("Pas d'aperçu : {e}.")),
        },
        None => Some(
            "Pas d'aperçu : le projet n'a pas de rendu en image ; la personne peut en ajouter un \
             plus tard."
                .to_string(),
        ),
    };
    Ok((nom_du_dossier(&chemin)?, remarque))
}

/// Les templates du dossier de travail, triés par nom.
#[tauri::command]
pub async fn templates_lister(
    espace: State<'_, EtatEspace>,
) -> Result<Vec<ResumeTemplate>, String> {
    lister(&espace)
}

/// La fiche d'un template.
#[tauri::command]
pub async fn template_lire(
    dossier: String,
    espace: State<'_, EtatEspace>,
) -> Result<Template, String> {
    lire(&espace, &dossier)
}

/// Enregistre un projet comme template (`scenes/` copiées, fiche, aperçu PNG facultatif) ; renvoie le nom
/// du dossier du template.
#[tauri::command]
pub async fn template_enregistrer(
    projet: String,
    nom: String,
    description: String,
    emplacements: Vec<Emplacement>,
    notes: Option<String>,
    apercu: Option<String>,
    espace: State<'_, EtatEspace>,
) -> Result<String, String> {
    enregistrer(
        &espace,
        &projet,
        &nom,
        &description,
        emplacements,
        notes,
        apercu.as_deref(),
    )
}

/// Enregistre la fiche d'un template.
#[tauri::command]
pub async fn template_ecrire(
    dossier: String,
    template: Template,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    ecrire(&espace, &dossier, &template)
}

/// Envoie un template à la corbeille.
#[tauri::command]
pub async fn template_supprimer(
    dossier: String,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    supprimer(&espace, &dossier)
}

/// Crée un projet à partir d'un template ; renvoie son chemin relatif.
#[tauri::command]
pub async fn projet_depuis_template(
    dossier: String,
    parent: String,
    nom: String,
    espace: State<'_, EtatEspace>,
) -> Result<String, String> {
    projet_depuis(&espace, &dossier, &parent, &nom)
}

/// Cherche des templates (nom, description, notes, emplacements).
#[tauri::command]
pub async fn templates_chercher(
    texte: String,
    espace: State<'_, EtatEspace>,
) -> Result<Vec<ResultatTemplate>, String> {
    espace.avec_index(|i| i.chercher_templates(&texte, LIMITE_RECHERCHE))
}

/// URL (serveur local à jeton) de l'aperçu d'un template, pour l'afficher dans l'interface.
#[tauri::command]
pub async fn template_apercu_url(
    dossier: String,
    apercu: State<'_, Apercu>,
    espace: State<'_, EtatEspace>,
) -> Result<String, String> {
    let dossier = valider_dossier(&dossier, "template")?;
    let chemin = espace.dossier_travail()?.join(DOSSIER_TEMPLATES);
    apercu.url_apercu_template(&chemin, dossier).await
}

/// Montre le dossier d'un template dans le gestionnaire de fichiers.
#[tauri::command]
pub async fn template_ouvrir_dossier(
    dossier: String,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    let dossier = valider_dossier(&dossier, "template")?;
    crate::ouvrir_dans_gestionnaire(format!("{DOSSIER_TEMPLATES}/{dossier}"), espace).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::espace::{Emetteur, Notification};
    use champ_core::projet::Format;
    use champ_core::templates::GenreEmplacement;
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tempfile::TempDir;

    fn cadre() -> (TempDir, TempDir, EtatEspace) {
        let travail = TempDir::new().unwrap();
        let cache = TempDir::new().unwrap();
        std::fs::create_dir_all(travail.path().join("templates")).unwrap();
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

    fn emplacement() -> Emplacement {
        Emplacement {
            id: "titre".into(),
            genre: GenreEmplacement::Texte,
            description: "Titre de l'épisode".into(),
            ou: "scenes/index.html, #titre".into(),
            exemple: Some("Épisode 1".into()),
        }
    }

    /// Un projet « Film » avec une composition, rattaché à la marque « Lumen » qui a un logo.
    fn projet_avec_marque(etat: &EtatEspace, travail: &Path) -> String {
        let (_, _) = marques::creer(travail.join("marques"), "Lumen").unwrap();
        std::fs::write(travail.join("marques/lumen/logo.svg"), "<svg/>").unwrap();
        let mut m = marques::lire(travail.join("marques/lumen")).unwrap();
        m.logo = Some("logo.svg".into());
        marques::ecrire(travail.join("marques/lumen"), &m).unwrap();

        let p = etat.projet_creer("", "Film").unwrap();
        let dossier = travail.join(&p);
        std::fs::create_dir_all(dossier.join("scenes/16x9")).unwrap();
        std::fs::write(dossier.join("scenes/16x9/index.html"), "<h1 id=\"titre\"/>").unwrap();
        std::fs::write(dossier.join("rendus/film.mp4"), "rendu").unwrap();
        let mut fiche = projet::lire(&dossier).unwrap();
        fiche.marque = Some("lumen".into());
        fiche.formats = vec![Format::Vertical];
        projet::ecrire(&dossier, &fiche).unwrap();
        p
    }

    #[test]
    fn nom_de_dossier_valide() {
        assert!(valider_dossier("serie-formation", "template").is_ok());
        for mauvais in ["", "a/b", "a\\b", "..", "a..b", ".cache", "c:x", " a"] {
            assert!(valider_dossier(mauvais, "template").is_err(), "{mauvais}");
        }
    }

    #[test]
    fn dossiers_invalides_refuses_partout() {
        let (_t, _c, etat) = cadre();
        for mauvais in ["../x", "a/b", ".cache", ""] {
            assert!(lire(&etat, mauvais).is_err(), "lire {mauvais}");
            assert!(supprimer(&etat, mauvais).is_err(), "supprimer {mauvais}");
            assert!(
                ecrire(&etat, mauvais, &Template::nouveau("x")).is_err(),
                "ecrire {mauvais}"
            );
            assert!(
                projet_depuis(&etat, mauvais, "", "Neuf").is_err(),
                "projet {mauvais}"
            );
        }
        assert!(lire(&etat, "absent").unwrap_err().contains("n'existe pas"));
    }

    #[test]
    fn enregistrer_lister_lire_ecrire_chercher() {
        let (t, _c, etat) = cadre();
        let p = projet_avec_marque(&etat, t.path());
        let png = t.path().join("apercu-source.png");
        std::fs::write(&png, [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0]).unwrap();
        let d = enregistrer(
            &etat,
            &p,
            "Série formation",
            "Épisodes de formation",
            vec![emplacement()],
            Some("Titre court".into()),
            png.to_str(),
        )
        .unwrap();
        assert_eq!(d, "serie-formation");
        assert!(t
            .path()
            .join("templates/serie-formation/apercu.png")
            .is_file());
        assert!(t
            .path()
            .join("templates/serie-formation/scenes/16x9/index.html")
            .is_file());
        assert!(!t.path().join("templates/serie-formation/rendus").exists());

        let liste = lister(&etat).unwrap();
        assert_eq!(liste.len(), 1);
        assert_eq!(liste[0].nom, "Série formation");
        assert!(liste[0].a_un_apercu);
        assert_eq!(liste[0].formats, vec![Format::Vertical]);

        let mut fiche = lire(&etat, &d).unwrap();
        assert_eq!(fiche.marque.as_deref(), Some("lumen"));
        fiche.description = "Nouvelle description".into();
        ecrire(&etat, &d, &fiche).unwrap();
        assert_eq!(lire(&etat, &d).unwrap().description, "Nouvelle description");
        // Une fiche invalide est refusée.
        fiche.nom = String::new();
        assert!(ecrire(&etat, &d, &fiche).is_err());

        let trouves = etat
            .avec_index(|i| i.chercher_templates("nouvelle", 5))
            .unwrap();
        assert_eq!(trouves.len(), 1);
        assert_eq!(trouves[0].dossier, "templates/serie-formation");

        // Même nom : refusé. Aperçu invalide : rien n'est laissé.
        assert!(enregistrer(&etat, &p, "Série formation", "", vec![], None, None).is_err());
        let faux = t.path().join("faux.png");
        std::fs::write(&faux, "pas un png").unwrap();
        assert!(enregistrer(&etat, &p, "Autre", "", vec![], None, faux.to_str()).is_err());
        assert!(!t.path().join("templates/autre").exists());
        assert!(enregistrer(&etat, "absent", "Autre", "", vec![], None, None).is_err());
    }

    #[test]
    fn projet_depuis_un_template_avec_sa_marque() {
        let (t, _c, etat) = cadre();
        let p = projet_avec_marque(&etat, t.path());
        let d = enregistrer(&etat, &p, "Série", "", vec![emplacement()], None, None).unwrap();

        let neuf = projet_depuis(&etat, &d, "", "Épisode 2").unwrap();
        assert_eq!(neuf, "Épisode 2");
        let dossier = t.path().join(&neuf);
        assert!(dossier.join("scenes/16x9/index.html").is_file());
        assert!(!dossier.join("rendus/film.mp4").exists());
        assert!(dossier.join("marque/logo.svg").is_file());
        let fiche = projet::lire(&dossier).unwrap();
        assert_eq!(fiche.template.as_deref(), Some("serie"));
        assert_eq!(fiche.depart, Some(Depart::Template));
        assert_eq!(fiche.marque.as_deref(), Some("lumen"));
        assert_eq!(fiche.formats, vec![Format::Vertical]);
        // Le projet est connu de l'index.
        assert_eq!(etat.chercher("Épisode", 5).unwrap().len(), 1);
        // Le template n'a pas bougé.
        assert!(lire(&etat, &d).is_ok());

        // Nom déjà pris, nom refusé, parent absent : erreurs, rien de laissé.
        assert!(projet_depuis(&etat, &d, "", "Épisode 2").is_err());
        assert!(projet_depuis(&etat, &d, "", "a/b").is_err());
        assert!(projet_depuis(&etat, &d, "absent", "Autre").is_err());
        assert!(projet_depuis(&etat, &d, "../dehors", "Autre").is_err());
    }

    #[test]
    fn un_projet_cree_avec_un_depart_le_note_dans_projet_json() {
        let (t, _c, etat) = cadre();
        for (depart, texte) in [
            (Depart::Video, "video"),
            (Depart::Texte, "texte"),
            (Depart::Campagne, "campagne"),
        ] {
            let nom = format!("P {texte}");
            let c = crate::creer_projet_avec_depart(&etat, "", &nom, Some(depart)).unwrap();
            assert_eq!(
                projet::lire(t.path().join(&c)).unwrap().depart,
                Some(depart)
            );
            let brut = std::fs::read_to_string(t.path().join(&c).join("projet.json")).unwrap();
            assert!(brut.contains(&format!("\"depart\": \"{texte}\"")), "{brut}");
        }
        let sans = crate::creer_projet_avec_depart(&etat, "", "Sans", None).unwrap();
        let brut = std::fs::read_to_string(t.path().join(&sans).join("projet.json")).unwrap();
        assert!(!brut.contains("depart"));
        // Nom déjà pris : l'erreur reste celle de la création.
        assert!(crate::creer_projet_avec_depart(&etat, "", "Sans", Some(Depart::Video)).is_err());
    }

    #[test]
    fn marque_disparue_le_projet_se_cree_quand_meme() {
        let (t, _c, etat) = cadre();
        let p = projet_avec_marque(&etat, t.path());
        let d = enregistrer(&etat, &p, "Série", "", vec![], None, None).unwrap();
        std::fs::remove_dir_all(t.path().join("marques/lumen")).unwrap();
        let neuf = projet_depuis(&etat, &d, "", "Sans marque").unwrap();
        let fiche = projet::lire(t.path().join(&neuf)).unwrap();
        assert_eq!(fiche.marque, None);
        assert_eq!(fiche.template.as_deref(), Some("serie"));
        assert!(!t.path().join(&neuf).join("marque").exists());
    }
}
