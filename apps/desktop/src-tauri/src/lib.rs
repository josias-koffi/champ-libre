//! Cœur de l'application de bureau Champ Libre.

pub mod agent;
pub mod apercu;
pub mod cartes;
pub mod discussion;
mod espace;
mod exemple;
pub mod fournisseurs;
pub mod generation;
pub mod licences;
pub mod marques;
pub mod moteur;
pub mod outils_generation;
pub mod rendu;
pub mod sessions;
pub mod sources;
pub mod templates;
pub mod transcription;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use champ_core::agents::{GenreAgent, Recherche};
use champ_core::consignes;
use champ_core::projet::{Autonomie, Depart, Format, Projet};
use champ_core::reglages::{self, AffichageProjet, ErreurReglages, Reglages};
use champ_fs::{Arbre, Entree};
use champ_index::Resultat;
use serde::Serialize;
use tauri::{Emitter, Manager, State};

use agent::EtatAgent;
use apercu::{Apercu, InfoApercu};
use cartes::ReponseCarte;
use champ_core::versions::Version;
use champ_render::rendu::DemandeRendu;
use discussion::EntreeDiscussion;
use espace::{Emetteur, EtatEspace, Notification};
use fournisseurs::EtatFournisseurs;
use moteur::Reel;
use rendu::{EssaiRendu, EtatRendu, MoteurRendu, PayloadRecharger, Portee, SortieMoteur};
use sessions::{ConfigAgents, EtatAgents, Sortie, StatutSession};
use sources::MoteurSources;

/// Réglages de l'app, chargés au démarrage, avec le dossier où ils sont enregistrés.
struct EtatReglages {
    dossier_config: PathBuf,
    reglages: Mutex<Reglages>,
    /// Message gardé si `reglages.json` n'a pas pu être lu au démarrage.
    avertissement_lecture: Mutex<Option<String>>,
}

/// Ce que l'interface sait du dossier de travail.
#[derive(Debug, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct EtatDossier {
    /// Dossier déjà choisi, s'il y en a un.
    pub actuel: Option<String>,
    /// Dossier proposé à la personne : Documents/Champ Libre.
    pub propose: String,
    /// Message à montrer à la personne (réglages illisibles, dossier disparu).
    pub avertissement: Option<String>,
}

/// Renvoie la version du paquet, pour que l'interface l'affiche.
#[tauri::command]
fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Un rendu, une préparation des outils ou une génération tourne-t-il ? L'interface s'en sert pour ne pas
/// installer une mise à jour (qui relance l'app) au milieu d'un travail.
fn travail_en_cours_de(moteur: &MoteurRendu) -> bool {
    moteur.occupe() || generation::generation_en_cours()
}

#[tauri::command]
fn travail_en_cours(moteur: State<'_, MoteurRendu>) -> bool {
    travail_en_cours_de(&moteur)
}

fn texte(chemin: &Path) -> String {
    chemin.to_string_lossy().into_owned()
}

fn etat_dossier(etat: &EtatReglages, documents: &Path) -> Result<EtatDossier, String> {
    let garde = etat
        .reglages
        .lock()
        .map_err(|_| "les réglages sont inaccessibles".to_string())?;
    let defaut = texte(&reglages::dossier_travail_par_defaut(documents));
    let enregistre = garde
        .dossier_travail
        .as_deref()
        .filter(|c| !c.as_os_str().is_empty());
    Ok(match enregistre {
        Some(c) if c.is_dir() => EtatDossier {
            actuel: Some(texte(c)),
            propose: defaut,
            avertissement: None,
        },
        // Disparu ou devenu un fichier : on revient à la bienvenue, sans effacer l'ancien chemin.
        Some(c) => EtatDossier {
            actuel: None,
            propose: texte(c),
            avertissement: Some(format!(
                "Le dossier « {} » est introuvable. Choisis-le à nouveau, ou un autre.",
                c.display()
            )),
        },
        None => EtatDossier {
            actuel: None,
            propose: defaut,
            avertissement: etat
                .avertissement_lecture
                .lock()
                .ok()
                .and_then(|a| a.clone()),
        },
    })
}

/// Message montré quand `reglages.json` n'a pas pu être lu au démarrage.
fn avertissement_de_lecture(e: &ErreurReglages) -> String {
    let detail = match e {
        ErreurReglages::JsonInvalide { ligne, colonne, .. } => {
            format!("erreur ligne {ligne}, colonne {colonne}")
        }
        autre => autre.to_string(),
    };
    format!(
        "Tes réglages n'ont pas pu être lus ({detail}) : choisis à nouveau ton dossier de travail. \
         L'ancien fichier est gardé à côté."
    )
}

/// Prépare le dossier, l'enregistre dans les réglages (mémoire et disque) et renvoie le chemin retenu.
///
/// Si l'enregistrement échoue, les réglages en mémoire restent inchangés.
fn choisir_dossier(etat: &EtatReglages, chemin: &str) -> Result<String, String> {
    let retenu = reglages::preparer_dossier_travail(chemin.trim()).map_err(|e| e.to_string())?;
    // Un fichier illisible n'est jamais écrasé : on le met de côté avant d'écrire le nouveau.
    reglages::mettre_de_cote_si_illisible(&etat.dossier_config).map_err(|e| e.to_string())?;
    let mut garde = etat
        .reglages
        .lock()
        .map_err(|_| "les réglages sont inaccessibles".to_string())?;
    let mut nouveaux = garde.clone();
    nouveaux.dossier_travail = Some(retenu.clone());
    reglages::ecrire(&etat.dossier_config, &nouveaux).map_err(|e| e.to_string())?;
    *garde = nouveaux;
    if let Ok(mut a) = etat.avertissement_lecture.lock() {
        *a = None;
    }
    Ok(texte(&retenu))
}

/// La mise en page de l'écran Projet, telle qu'enregistrée.
fn affichage_lire(etat: &EtatReglages) -> Result<AffichageProjet, String> {
    etat.reglages
        .lock()
        .map(|r| r.affichage_projet)
        .map_err(|_| "les réglages sont inaccessibles".to_string())
}

/// Enregistre la mise en page de l'écran Projet (disque d'abord, puis mémoire) et la renvoie.
///
/// Si l'enregistrement échoue, les réglages en mémoire restent inchangés.
fn affichage_ecrire(
    etat: &EtatReglages,
    affichage: AffichageProjet,
) -> Result<AffichageProjet, String> {
    // Un fichier illisible n'est jamais écrasé : on le met de côté avant d'écrire le nouveau.
    reglages::mettre_de_cote_si_illisible(&etat.dossier_config).map_err(|e| e.to_string())?;
    let mut garde = etat
        .reglages
        .lock()
        .map_err(|_| "les réglages sont inaccessibles".to_string())?;
    let mut nouveaux = garde.clone();
    nouveaux.affichage_projet = affichage;
    reglages::ecrire(&etat.dossier_config, &nouveaux).map_err(|e| e.to_string())?;
    *garde = nouveaux;
    Ok(affichage)
}

fn dossier_documents(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    match app.path().document_dir() {
        Ok(d) => Ok(d),
        Err(_) => app
            .path()
            .home_dir()
            .map(|h| h.join("Documents"))
            .map_err(|e| format!("impossible de trouver votre dossier Documents : {e}")),
    }
}

/// Dossier de travail actuel (s'il est réglé) et dossier proposé.
#[tauri::command]
fn dossier_travail_lire(
    app: tauri::AppHandle,
    etat: State<'_, EtatReglages>,
) -> Result<EtatDossier, String> {
    let documents = dossier_documents(&app)?;
    etat_dossier(&etat, &documents)
}

/// La mise en page de l'écran Projet : `plein_fond` (par défaut) ou `cote_a_cote`.
#[tauri::command]
fn reglages_affichage_lire(etat: State<'_, EtatReglages>) -> Result<AffichageProjet, String> {
    affichage_lire(&etat)
}

/// Retient la mise en page de l'écran Projet ; renvoie la valeur enregistrée.
#[tauri::command]
fn reglages_affichage_ecrire(
    affichage: AffichageProjet,
    etat: State<'_, EtatReglages>,
) -> Result<AffichageProjet, String> {
    affichage_ecrire(&etat, affichage)
}

/// Branche l'espace de travail sur les événements Tauri :
/// `index:pret` (sans charge utile), `index:erreur` (message) et `arbre:change` (un `Evenement`).
fn emetteur(app: &tauri::AppHandle) -> Emetteur {
    let app = app.clone();
    Arc::new(move |notification| {
        // Si la fenêtre n'écoute pas (ou plus), il n'y a rien à faire de l'échec.
        let _ = match notification {
            Notification::IndexPret => app.emit("index:pret", ()),
            Notification::IndexErreur(message) => app.emit("index:erreur", message),
            Notification::ArbreChange(evenement) => {
                fermer_sessions_disparues(&app, &evenement);
                app.emit("arbre:change", evenement)
            }
            Notification::CompositionModifiee { projet } => {
                app.emit("apercu:recharger", PayloadRecharger { projet })
            }
        };
    })
}

/// Branche le moteur de rendu sur les événements Tauri `rendu:*` (voir [`SortieMoteur::nom`]).
fn emetteur_rendu(app: &tauri::AppHandle) -> rendu::Emetteur {
    let app = app.clone();
    Arc::new(move |sortie| {
        let nom = sortie.nom();
        let _ = match sortie {
            SortieMoteur::Preparation(p) => app.emit(nom, p),
            SortieMoteur::Progression(p) => app.emit(nom, p),
            SortieMoteur::Fin(p) => app.emit(nom, p),
            SortieMoteur::Erreur(p) => app.emit(nom, p),
            SortieMoteur::Recharger(p) => app.emit(nom, p),
        };
    })
}

/// Branche les sources sur l'événement Tauri `sources` (voir [`sources::EVENEMENT`]).
fn emetteur_sources(app: &tauri::AppHandle) -> sources::Emetteur {
    let app = app.clone();
    Arc::new(move |etat| {
        let _ = app.emit(sources::EVENEMENT, etat);
    })
}

/// Branche la préparation des outils de génération sur l'événement `generation:preparation`.
fn emetteur_generation(app: &tauri::AppHandle) -> outils_generation::Emetteur {
    let app = app.clone();
    Arc::new(move |p| {
        let _ = app.emit("generation:preparation", p);
    })
}

/// Un projet supprimé, déplacé ou renommé n'a plus de session : on l'arrête.
fn fermer_sessions_disparues(app: &tauri::AppHandle, evenement: &champ_fs::Evenement) {
    use champ_fs::Evenement;
    let chemin = match evenement {
        Evenement::Supprime { chemin } => Some(chemin.clone()),
        Evenement::Renomme { de, .. } => Some(de.clone()),
        Evenement::Rescanner => None,
        _ => return,
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Some(agents) = app.try_state::<EtatAgents>() else {
            return;
        };
        match chemin {
            Some(c) => agents.fermer_sous(&c).await,
            None => agents.fermer_orphelines().await,
        }
    });
}

/// Branche les sessions de l'agent sur les événements Tauri `agent:*` (voir [`Sortie::nom`]).
fn emetteur_agents(app: &tauri::AppHandle) -> sessions::Emetteur {
    let app = app.clone();
    Arc::new(move |sortie| {
        let nom = sortie.nom();
        let _ = match sortie {
            Sortie::Evenement(p) => app.emit(nom, p),
            Sortie::Carte(p) => app.emit(nom, p),
            Sortie::CarteRetiree(p) => app.emit(nom, p),
            Sortie::Fin(p) => app.emit(nom, p),
            Sortie::Erreur(p) => app.emit(nom, p),
            Sortie::AccordeSeul(p) => app.emit(nom, p),
            Sortie::Installation(p) => app.emit(nom, p),
            Sortie::Afficher(p) => app.emit(nom, p),
            Sortie::Generation(p) => app.emit(nom, p),
            Sortie::GenerationFin(p) => app.emit(nom, p),
        };
    })
}

/// Écrit les consignes de l'agent à la racine du dossier de travail. Une erreur est journalisée, jamais
/// bloquante.
fn ecrire_consignes_du_dossier(dossier: &Path) {
    if let Err(e) = consignes::ecrire_consignes(dossier) {
        eprintln!(
            "Consignes de l'agent : impossible de les écrire dans {} : {e}",
            dossier.display()
        );
    }
}

/// Enregistre l'agent choisi (disque d'abord, puis mémoire).
fn agent_ecrire(etat: &EtatReglages, genre: GenreAgent) -> Result<(), String> {
    reglages::mettre_de_cote_si_illisible(&etat.dossier_config).map_err(|e| e.to_string())?;
    let mut garde = etat
        .reglages
        .lock()
        .map_err(|_| "les réglages sont inaccessibles".to_string())?;
    let mut nouveaux = garde.clone();
    nouveaux.agent = Some(genre);
    reglages::ecrire(&etat.dossier_config, &nouveaux).map_err(|e| e.to_string())?;
    *garde = nouveaux;
    Ok(())
}

/// Prépare et retient le dossier de travail choisi, l'ouvre (index et surveillance) ; renvoie le chemin retenu.
#[tauri::command]
fn dossier_travail_choisir(
    chemin: String,
    app: tauri::AppHandle,
    etat: State<'_, EtatReglages>,
    espace: State<'_, EtatEspace>,
    fournisseurs: State<'_, EtatFournisseurs>,
) -> Result<String, String> {
    let retenu = choisir_dossier(&etat, &chemin)?;
    ecrire_consignes_du_dossier(Path::new(&retenu));
    // Les fichiers de fournisseur de la personne vivent dans le dossier de travail.
    fournisseurs.recharger(Some(Path::new(&retenu)));
    espace
        .ouvrir(Path::new(&retenu), emetteur(&app))
        .map_err(|e| format!("Le dossier est retenu, mais impossible de l'ouvrir : {e}"))?;
    Ok(retenu)
}

/// L'onboarding du premier lancement est-il fait (ou inutile) ? Une installation qui a déjà un dossier
/// de travail compte comme faite.
#[tauri::command]
fn onboarding_etat(etat: State<'_, EtatReglages>) -> Result<bool, String> {
    onboarding_lire(&etat)
}

fn onboarding_lire(etat: &EtatReglages) -> Result<bool, String> {
    etat.reglages
        .lock()
        .map(|r| r.onboarding_fait())
        .map_err(|_| "les réglages sont inaccessibles".to_string())
}

/// Note que l'onboarding est terminé (ou passé) : on ne le montre plus.
#[tauri::command]
fn onboarding_terminer(etat: State<'_, EtatReglages>) -> Result<(), String> {
    onboarding_ecrire(&etat)
}

fn onboarding_ecrire(etat: &EtatReglages) -> Result<(), String> {
    reglages::mettre_de_cote_si_illisible(&etat.dossier_config).map_err(|e| e.to_string())?;
    let mut garde = etat
        .reglages
        .lock()
        .map_err(|_| "les réglages sont inaccessibles".to_string())?;
    let mut nouveaux = garde.clone();
    nouveaux.onboarding_termine = true;
    reglages::ecrire(&etat.dossier_config, &nouveaux).map_err(|e| e.to_string())?;
    *garde = nouveaux;
    Ok(())
}

/// Les agents trouvés, celui qui sera lancé, et ce qui empêche de travailler s'il y a un problème.
/// Attend la fin de la détection lancée au démarrage.
#[tauri::command]
async fn agent_etat(agents: State<'_, EtatAgents>) -> Result<EtatAgent, String> {
    agents.etat().await
}

/// Retient l'agent choisi dans `reglages.json` ; renvoie le nouvel état.
#[tauri::command]
async fn agent_choisir(
    genre: GenreAgent,
    agents: State<'_, EtatAgents>,
    reglages: State<'_, EtatReglages>,
) -> Result<EtatAgent, String> {
    if !agents
        .etat()
        .await?
        .trouves
        .iter()
        .any(|a| a.genre == genre)
    {
        return Err(format!(
            "{} est introuvable sur cet ordinateur.",
            genre.nom()
        ));
    }
    agent_ecrire(&reglages, genre)?;
    agents.definir_prefere(Some(genre));
    agents.etat().await
}

/// Cherche à nouveau les agents et Node ; renvoie le nouvel état.
#[tauri::command]
async fn agent_redetecter(agents: State<'_, EtatAgents>) -> Result<EtatAgent, String> {
    agents.lancer_detection(Recherche::du_systeme());
    agents.etat().await
}

/// Envoie un message à l'agent et rend la main : le tour se suit par les événements `agent:*`.
/// `fichiers` : les sources jointes (`sources/…`), gardées dans la discussion et annoncées à l'agent.
#[tauri::command]
async fn agent_envoyer(
    projet: String,
    texte: String,
    fichiers: Option<Vec<String>>,
    agents: State<'_, EtatAgents>,
    espace: State<'_, EtatEspace>,
    sources: State<'_, MoteurSources>,
) -> Result<(), String> {
    let (cle, dossier) = espace.dossier_projet(&projet)?;
    let chemins = fichiers.unwrap_or_default();
    discussion::valider_fichiers(&chemins)?;
    let joints = if chemins.is_empty() {
        Vec::new()
    } else {
        let etat = sources.etat(&cle, &dossier).sources;
        chemins
            .into_iter()
            .map(|chemin| {
                let duree_s = etat
                    .iter()
                    .find(|s| s.chemin == chemin)
                    .and_then(|s| s.infos.as_ref())
                    .map(|i| i.duree);
                discussion::FichierJoint { chemin, duree_s }
            })
            .collect()
    };
    agents.envoyer(&cle, &dossier, &texte, &joints)
}

/// Demande à l'agent d'arrêter le tour en cours ; les cartes en attente sont retirées.
#[tauri::command]
async fn agent_annuler(
    projet: String,
    agents: State<'_, EtatAgents>,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    let (cle, _) = espace.dossier_projet(&projet)?;
    agents.annuler(&cle).await;
    Ok(())
}

/// Ferme la session avec l'agent d'un projet (la discussion écrite reste).
#[tauri::command]
async fn agent_fermer(
    projet: String,
    agents: State<'_, EtatAgents>,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    let (cle, _) = espace.dossier_projet(&projet)?;
    agents.fermer(&cle).await;
    Ok(())
}

/// Répond à une carte de l'agent (permission, plan ou choix).
#[tauri::command]
async fn agent_repondre(
    projet: String,
    id: String,
    reponse: ReponseCarte,
    agents: State<'_, EtatAgents>,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    let (cle, _) = espace.dossier_projet(&projet)?;
    agents.repondre(&cle, &id, reponse)
}

/// Où en est la discussion d'un projet : tour en cours, session ouverte, cartes en attente.
#[tauri::command]
async fn agent_statut(
    projet: String,
    agents: State<'_, EtatAgents>,
    espace: State<'_, EtatEspace>,
) -> Result<StatutSession, String> {
    let (cle, _) = espace.dossier_projet(&projet)?;
    Ok(agents.statut(&cle))
}

/// Le journal de discussion d'un projet, dans l'ordre. Les lignes illisibles sont ignorées.
#[tauri::command]
async fn discussion_lire(
    projet: String,
    espace: State<'_, EtatEspace>,
) -> Result<Vec<EntreeDiscussion>, String> {
    let (_, dossier) = espace.dossier_projet(&projet)?;
    discussion::lire(&dossier).map_err(|e| format!("Impossible de lire la discussion : {e}"))
}

/// Ce qui est prêt pour rendre (Node, FFmpeg, Chrome, HyperFrames) et ce qui manque.
#[tauri::command]
fn rendu_etat(moteur: State<'_, MoteurRendu>) -> EtatRendu {
    moteur.etat()
}

/// Installe ce qui manque (Node, FFmpeg, Chrome, puis HyperFrames) en tâche de fond et rend la main ;
/// l'avancement arrive par `rendu:preparation`, qui finit par `pret` ou `echec`.
#[tauri::command]
fn rendu_preparer(moteur: State<'_, MoteurRendu>) {
    moteur.preparer_en_fond(Portee::Rendu);
}

/// Interrompt le téléchargement lancé par `rendu_preparer`.
#[tauri::command]
fn rendu_preparation_annuler(moteur: State<'_, MoteurRendu>) {
    moteur.annuler_preparation();
}

/// Ouvre l'aperçu d'un projet : URL du lecteur et des compositions. Si HyperFrames manque, lance sa
/// préparation et rend `pret: false`.
#[tauri::command]
async fn apercu_ouvrir(
    projet: String,
    apercu: State<'_, Apercu>,
    espace: State<'_, EtatEspace>,
    sources: State<'_, MoteurSources>,
) -> Result<InfoApercu, String> {
    let (cle, dossier) = espace.dossier_projet(&projet)?;
    // Reprise des proxys périmés et des transcriptions non finies.
    sources.relancer(&cle, &dossier);
    apercu.ouvrir(&cle, &dossier).await
}

/// Ferme l'aperçu d'un projet.
#[tauri::command]
async fn apercu_fermer(
    projet: String,
    apercu: State<'_, Apercu>,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    let (cle, _) = espace.dossier_projet(&projet)?;
    apercu.fermer(&cle).await;
    Ok(())
}

/// URL pour lire un fichier du projet (vidéo d'une version ou d'un essai).
#[tauri::command]
async fn media_url(
    projet: String,
    chemin_relatif: String,
    apercu: State<'_, Apercu>,
    espace: State<'_, EtatEspace>,
) -> Result<String, String> {
    let (cle, dossier) = espace.dossier_projet(&projet)?;
    apercu.media_url(&cle, &dossier, &chemin_relatif).await
}

/// Lance un essai court ou un rendu complet et rend la main ; la suite arrive par `rendu:progression`,
/// puis `rendu:fin` ou `rendu:erreur`. Un seul rendu à la fois par projet.
#[tauri::command]
async fn rendu_lancer(
    projet: String,
    demande: DemandeRendu,
    moteur: State<'_, MoteurRendu>,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    let (cle, dossier) = espace.dossier_projet(&projet)?;
    moteur.lancer(&cle, &dossier, demande)
}

/// Annule le rendu en cours d'un projet (le rendu finit par `rendu:erreur` avec `annule`).
#[tauri::command]
async fn rendu_annuler(
    projet: String,
    moteur: State<'_, MoteurRendu>,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    let (cle, _) = espace.dossier_projet(&projet)?;
    moteur.annuler(&cle);
    Ok(())
}

/// Temps de calcul estimé, en secondes, pour une demande et une composition de `duree_s` secondes
/// (l'interface la lit dans le lecteur : `duration`).
#[tauri::command]
async fn rendu_estimer(
    projet: String,
    demande: DemandeRendu,
    duree_s: f64,
    espace: State<'_, EtatEspace>,
) -> Result<f64, String> {
    espace.dossier_projet(&projet)?;
    Ok(champ_render::rendu::estimer(&demande, duree_s).as_secs_f64())
}

/// Les versions (`rendus/vN/`) d'un projet.
#[tauri::command]
async fn versions_lister(
    projet: String,
    espace: State<'_, EtatEspace>,
) -> Result<Vec<Version>, String> {
    let (_, dossier) = espace.dossier_projet(&projet)?;
    rendu::versions_lister(&dossier)
}

/// Les essais courts (`rendus/essais/`), du plus récent au plus ancien.
#[tauri::command]
async fn essais_lister(
    projet: String,
    espace: State<'_, EtatEspace>,
) -> Result<Vec<EssaiRendu>, String> {
    let (_, dossier) = espace.dossier_projet(&projet)?;
    rendu::essais_lister(&dossier)
}

/// Revient à une version ; renvoie la sauvegarde de l'état d'avant.
#[tauri::command]
async fn version_revenir(
    projet: String,
    numero: u32,
    moteur: State<'_, MoteurRendu>,
    espace: State<'_, EtatEspace>,
) -> Result<Version, String> {
    let (cle, dossier) = espace.dossier_projet(&projet)?;
    moteur.revenir(&cle, &dossier, numero).await
}

/// L'arbre des dossiers et des projets du dossier de travail.
#[tauri::command]
async fn arbre_lire(espace: State<'_, EtatEspace>) -> Result<Arbre, String> {
    espace.arbre_lire()
}

/// Le contenu d'un dossier (chemin relatif, `""` pour la racine), fichiers compris.
#[tauri::command]
async fn dossier_lister(
    chemin: String,
    espace: State<'_, EtatEspace>,
) -> Result<Vec<Entree>, String> {
    espace.dossier_lister(&chemin)
}

/// Crée un dossier ; renvoie son chemin relatif.
#[tauri::command]
async fn dossier_creer(
    parent: String,
    nom: String,
    espace: State<'_, EtatEspace>,
) -> Result<String, String> {
    espace.dossier_creer(&parent, &nom)
}

/// Renomme un dossier, un projet ou un fichier ; renvoie son nouveau chemin relatif.
#[tauri::command]
async fn element_renommer(
    chemin: String,
    nouveau_nom: String,
    espace: State<'_, EtatEspace>,
) -> Result<String, String> {
    espace.element_renommer(&chemin, &nouveau_nom)
}

/// Déplace un élément dans un autre dossier ; renvoie son nouveau chemin relatif.
#[tauri::command]
async fn element_deplacer(
    chemin: String,
    nouveau_parent: String,
    espace: State<'_, EtatEspace>,
) -> Result<String, String> {
    espace.element_deplacer(&chemin, &nouveau_parent)
}

/// Envoie un élément à la corbeille ; renvoie le chemin relatif du dossier qui le contenait.
#[tauri::command]
async fn element_supprimer(
    chemin: String,
    espace: State<'_, EtatEspace>,
) -> Result<String, String> {
    espace.element_supprimer(&chemin)
}

/// Crée un projet ; renvoie son chemin relatif.
#[tauri::command]
async fn projet_creer(
    parent: String,
    nom: String,
    depart: Option<Depart>,
    espace: State<'_, EtatEspace>,
) -> Result<String, String> {
    creer_projet_avec_depart(&espace, &parent, &nom, depart)
}

/// Crée un projet et note le point de départ choisi dans `projet.json` (sans lui, rien n'est écrit en plus).
pub(crate) fn creer_projet_avec_depart(
    espace: &EtatEspace,
    parent: &str,
    nom: &str,
    depart: Option<Depart>,
) -> Result<String, String> {
    let chemin = espace.projet_creer(parent, nom)?;
    if let Some(d) = depart {
        let (_, dossier) = espace.dossier_projet(&chemin)?;
        let mut fiche = champ_core::projet::lire(&dossier).map_err(|e| e.to_string())?;
        fiche.depart = Some(d);
        champ_core::projet::ecrire(&dossier, &fiche).map_err(|e| e.to_string())?;
    }
    Ok(chemin)
}

/// Le contenu de `projet.json` d'un projet.
#[tauri::command]
async fn projet_lire(chemin: String, espace: State<'_, EtatEspace>) -> Result<Projet, String> {
    espace.projet_lire(&chemin)
}

/// Change le niveau d'autonomie de l'agent dans `projet.json` ; renvoie le projet réécrit.
#[tauri::command]
async fn projet_autonomie_ecrire(
    chemin: String,
    autonomie: Autonomie,
    espace: State<'_, EtatEspace>,
) -> Result<Projet, String> {
    espace.projet_autonomie_ecrire(&chemin, autonomie)
}

/// Change les formats du projet dans `projet.json` ; renvoie le projet réécrit.
#[tauri::command]
async fn projet_formats_ecrire(
    chemin: String,
    formats: Vec<Format>,
    espace: State<'_, EtatEspace>,
) -> Result<Projet, String> {
    espace.projet_formats_ecrire(&chemin, formats)
}

/// Cherche des projets par nom, marque ou dossier.
#[tauri::command]
async fn chercher(
    texte: String,
    limite: usize,
    espace: State<'_, EtatEspace>,
) -> Result<Vec<Resultat>, String> {
    espace.chercher(&texte, limite)
}

/// Ouvre un dossier dans le gestionnaire de fichiers du système, ou y met un fichier en évidence.
///
/// Appelé depuis le cœur : aucune permission du plugin `opener` n'est demandée à la fenêtre.
#[tauri::command]
async fn ouvrir_dans_gestionnaire(
    chemin: String,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    let (absolu, dossier) = espace.chemin_a_ouvrir(&chemin)?;
    let resultat = if dossier {
        tauri_plugin_opener::open_path(&absolu, None::<&str>)
    } else {
        tauri_plugin_opener::reveal_item_in_dir(&absolu)
    };
    resultat.map_err(|e| format!("Impossible d'ouvrir « {chemin} » : {e}"))
}

/// Démarre l'application.
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            // Mises à jour : la vérification se fait côté interface, après le chargement.
            #[cfg(desktop)]
            app.handle()
                .plugin(tauri_plugin_updater::Builder::new().build())?;
            let dossier_config = app.path().app_config_dir()?;
            // Réglages illisibles : on démarre quand même, avec les défauts, et on garde le message.
            let (reglages, avertissement) = match reglages::lire(&dossier_config) {
                Ok(r) => (r, None),
                Err(e) => (Reglages::default(), Some(avertissement_de_lecture(&e))),
            };
            let agent_choisi = reglages.agent;
            // Fournisseurs : fichiers livrés + `<dossier de travail>/fournisseurs/`, journal des coûts nettoyé.
            let fournisseurs = EtatFournisseurs::nouveau(
                dossier_config.clone(),
                app.path().app_data_dir()?.join("ecoutes"),
            );
            fournisseurs.nettoyer_journal();
            fournisseurs.recharger(reglages.dossier_travail.as_deref().filter(|d| d.is_dir()));
            app.manage(EtatReglages {
                dossier_config,
                reglages: Mutex::new(reglages),
                avertissement_lecture: Mutex::new(avertissement),
            });
            // Les agents : détectés en tâche de fond, sans retarder l'interface.
            // HyperFrames et les adaptateurs ACP livrés avec l'installeur (absents en développement) : à fixer
            // avant la première détection des agents.
            let embarques = app.path().resource_dir().ok().map(|d| d.join("embarques"));
            if let Some(e) = &embarques {
                champ_core::agents::definir_adaptateurs_embarques(e.join("adaptateurs"));
            }
            let agents = EtatAgents::nouveau(
                ConfigAgents {
                    programme_mcp: std::env::current_exe()?,
                    dossier_adaptateurs: app.path().app_data_dir()?.join("adaptateurs"),
                },
                emetteur_agents(app.handle()),
            );
            // Le pack d'exécution (Node, FFmpeg, Chrome) vit dans le dossier de données ; HyperFrames aussi,
            // sauf s'il est livré avec l'installeur.
            let fournisseur: Arc<dyn moteur::Fournisseur> =
                Arc::new(Reel::nouveau(app.path().app_data_dir()?).avec_embarques(embarques));
            agents.fixer_fournisseur(fournisseur.clone());
            agents.definir_prefere(agent_choisi);
            // Développement : `CHAMP_FAUX_AGENT=<scénario>` remplace la détection par le faux agent.
            let faux = if cfg!(debug_assertions) {
                std::env::var("CHAMP_FAUX_AGENT")
                    .ok()
                    .filter(|v| !v.is_empty())
            } else {
                None
            };
            match faux.map(|v| agent::faux_agent_de_dev(&v)) {
                Some(Ok((commande, detection))) => {
                    eprintln!("Faux agent : {:?}", commande.args);
                    agents.fixer_commande(Some(commande));
                    agents.fixer_detection(detection);
                }
                autre => {
                    if let Some(Err(e)) = autre {
                        eprintln!("{e}");
                    }
                    agents.lancer_detection(Recherche::du_systeme());
                }
            }
            let fichier_index = app.path().app_cache_dir()?.join("index.sqlite");
            let sources = MoteurSources::nouveau(
                fournisseur.clone(),
                emetteur_sources(app.handle()),
                app.path().app_data_dir()?,
                fichier_index,
            );
            agents.fixer_sources(sources.clone());
            agents.fixer_fournisseurs(fournisseurs.clone());
            app.manage(fournisseurs);
            app.manage(sources);
            let moteur = MoteurRendu::nouveau(fournisseur.clone(), emetteur_rendu(app.handle()));
            agents.fixer_moteur(moteur.clone());
            // Le SDK de génération : configuré s'il est déjà installé, sinon préparé à la première demande.
            let outils_generation = outils_generation::OutilsGeneration::nouveau(
                app.path().app_data_dir()?,
                fournisseur.clone(),
                moteur.clone(),
                emetteur_generation(app.handle()),
            );
            outils_generation.configurer_si_installe();
            agents.fixer_outils_generation(outils_generation.clone());
            app.manage(outils_generation);
            app.manage(agents);
            app.manage(Apercu::nouveau(moteur.clone()));
            app.manage(moteur);
            // L'index est un cache : il vit dans le dossier de cache de l'app, jamais dans le dossier de travail.
            let fichier_index = app.path().app_cache_dir()?.join("index.sqlite");
            app.manage(EtatEspace::nouveau(fichier_index));
            // Dossier de travail déjà réglé : on l'ouvre. S'il a disparu, l'écran de bienvenue s'en charge.
            let dossier = app
                .state::<EtatReglages>()
                .reglages
                .lock()
                .ok()
                .and_then(|r| r.dossier_travail.clone())
                .filter(|d| d.is_dir());
            if let Some(dossier) = dossier {
                ecrire_consignes_du_dossier(&dossier);
                if let Err(e) = app
                    .state::<EtatEspace>()
                    .ouvrir(&dossier, emetteur(app.handle()))
                {
                    eprintln!("Impossible d'ouvrir le dossier de travail : {e}");
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            version,
            dossier_travail_lire,
            dossier_travail_choisir,
            reglages_affichage_lire,
            reglages_affichage_ecrire,
            arbre_lire,
            dossier_lister,
            dossier_creer,
            element_renommer,
            element_deplacer,
            element_supprimer,
            projet_creer,
            projet_lire,
            projet_autonomie_ecrire,
            projet_formats_ecrire,
            chercher,
            ouvrir_dans_gestionnaire,
            marques::marques_lister,
            marques::marque_lire,
            marques::marque_creer,
            marques::marque_ecrire,
            marques::marque_importer,
            marques::regle_activer,
            marques::regle_retirer,
            marques::marques_chercher,
            marques::marque_projets,
            marques::marque_ouvrir_dossier,
            marques::projet_rattacher_marque,
            marques::charte_controler,
            templates::templates_lister,
            templates::template_lire,
            templates::template_enregistrer,
            templates::template_ecrire,
            templates::template_supprimer,
            templates::projet_depuis_template,
            templates::templates_chercher,
            templates::template_ouvrir_dossier,
            templates::template_apercu_url,
            agent_etat,
            agent_choisir,
            agent_redetecter,
            agent::agent_cle_enregistrer,
            agent::agent_cle_presente,
            agent::agent_cle_retirer,
            onboarding_etat,
            onboarding_terminer,
            exemple::exemple_ouvrir,
            licences::licences_lire,
            licences::licence_texte,
            agent_envoyer,
            agent_annuler,
            agent_fermer,
            agent_repondre,
            agent_statut,
            discussion_lire,
            agent::marque_lancer_import,
            agent::marque_agent_envoyer,
            agent::marque_agent_annuler,
            agent::marque_agent_fermer,
            agent::marque_agent_repondre,
            agent::marque_agent_statut,
            agent::marque_discussion_lire,
            rendu_etat,
            rendu_preparer,
            rendu_preparation_annuler,
            apercu_ouvrir,
            apercu_fermer,
            media_url,
            rendu_lancer,
            rendu_annuler,
            rendu_estimer,
            versions_lister,
            essais_lister,
            rendu::clips_lister,
            rendu::sous_titres_apercu,
            version_revenir,
            sources::sources_importer,
            sources::sources_etat,
            sources::sources_annuler,
            sources::sources_relancer,
            sources::transcription_lire,
            sources::chercher_passages,
            transcription::transcription_ecrire,
            transcription::transcription_revenir,
            transcription::transcription_originale_existe,
            fournisseurs::fournisseurs_lister,
            fournisseurs::fournisseurs_recharger,
            fournisseurs::cle_enregistrer,
            fournisseurs::cle_tester,
            fournisseurs::cle_retirer,
            fournisseurs::budget_lire,
            fournisseurs::plafond_mensuel_ecrire,
            fournisseurs::projet_plafond_ecrire,
            fournisseurs::couts_lire,
            fournisseurs::voix_ecouter,
            outils_generation::generation_preparer,
            outils_generation::generation_etat,
            travail_en_cours
        ])
        .build(tauri::generate_context!())
        .expect("erreur au lancement de Champ Libre")
        .run(|app, evenement| {
            // Aucun agent ni aucun rendu (donc aucun Chrome) ne doit survivre à l'app.
            if let tauri::RunEvent::Exit = evenement {
                if let Some(agents) = app.try_state::<EtatAgents>() {
                    tauri::async_runtime::block_on(agents.fermer_tout());
                }
                if let Some(sources) = app.try_state::<MoteurSources>() {
                    sources.annuler_tout();
                    // Laisse à la fabrication des proxys le temps de tuer FFmpeg.
                    std::thread::sleep(std::time::Duration::from_millis(300));
                }
                if let Some(moteur) = app.try_state::<MoteurRendu>() {
                    tauri::async_runtime::block_on(moteur.fermer_tout());
                }
                if let Some(apercu) = app.try_state::<Apercu>() {
                    tauri::async_runtime::block_on(apercu.arreter());
                }
            }
        });
}

/// `champ mcp` : sert le MCP de Champ sur stdin/stdout, sans démarrer l'interface. L'agent lance ce
/// programme ; il relaie les appels d'outils au cœur par la socket locale (`CHAMP_PORT`, `CHAMP_JETON`).
/// Rien d'autre que du MCP n'est écrit sur stdout : les erreurs vont sur stderr.
pub fn servir_mcp() -> std::process::ExitCode {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("champ mcp : impossible de démarrer : {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    match runtime.block_on(champ_mcp::serveur::servir_stdio_depuis_env()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("champ mcp : {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn etat(config: &Path, reglages: Reglages) -> EtatReglages {
        EtatReglages {
            dossier_config: config.to_path_buf(),
            reglages: Mutex::new(reglages),
            avertissement_lecture: Mutex::new(None),
        }
    }

    #[test]
    fn la_version_est_celle_du_paquet() {
        assert_eq!(version(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn premier_lancement_propose_documents_champ_libre() {
        let e = etat_dossier(
            &etat(Path::new("/c"), Reglages::default()),
            Path::new("/home/a/Documents"),
        )
        .unwrap();
        assert_eq!(e.actuel, None);
        assert_eq!(e.avertissement, None);
        assert_eq!(
            e.propose,
            texte(&Path::new("/home/a/Documents").join("Champ Libre"))
        );
    }

    #[test]
    fn onboarding_neuf_puis_termine_et_installation_existante() {
        let t = tempfile::tempdir().unwrap();
        let e = etat(t.path(), Reglages::default());
        assert!(!onboarding_lire(&e).unwrap());
        onboarding_ecrire(&e).unwrap();
        assert!(onboarding_lire(&e).unwrap());
        assert!(reglages::lire(t.path()).unwrap().onboarding_termine);
        // Installation existante : un dossier de travail suffit, sans rien écrire.
        let ancien = etat(
            Path::new("/c"),
            Reglages {
                dossier_travail: Some(t.path().to_path_buf()),
                ..Reglages::default()
            },
        );
        assert!(onboarding_lire(&ancien).unwrap());
    }

    #[test]
    fn dossier_deja_regle_est_renvoye() {
        let t = tempfile::tempdir().unwrap();
        let r = Reglages {
            dossier_travail: Some(t.path().to_path_buf()),
            ..Reglages::default()
        };
        let e = etat_dossier(&etat(Path::new("/c"), r), Path::new("/d")).unwrap();
        assert_eq!(e.actuel, Some(texte(t.path())));
        assert_eq!(e.avertissement, None);
    }

    #[test]
    fn dossier_disparu_ou_devenu_fichier_revient_a_la_bienvenue() {
        let t = tempfile::tempdir().unwrap();
        let fichier = t.path().join("f");
        std::fs::write(&fichier, "x").unwrap();
        for ancien in [t.path().join("disparu"), fichier] {
            let r = Reglages {
                dossier_travail: Some(ancien.clone()),
                ..Reglages::default()
            };
            let s = etat(Path::new("/c"), r);
            let e = etat_dossier(&s, Path::new("/d")).unwrap();
            assert_eq!(e.actuel, None);
            assert_eq!(e.propose, texte(&ancien));
            assert!(e.avertissement.unwrap().contains("introuvable"));
            // L'ancien chemin reste dans les réglages.
            assert_eq!(s.reglages.lock().unwrap().dossier_travail, Some(ancien));
        }
    }

    #[test]
    fn reglages_illisibles_donnent_un_avertissement_puis_sont_mis_de_cote() {
        let t = tempfile::tempdir().unwrap();
        let config = t.path().join("config");
        std::fs::create_dir(&config).unwrap();
        std::fs::write(config.join("reglages.json"), "oups").unwrap();
        let erreur = reglages::lire(&config).unwrap_err();
        let s = etat(&config, Reglages::default());
        *s.avertissement_lecture.lock().unwrap() = Some(avertissement_de_lecture(&erreur));
        let e = etat_dossier(&s, Path::new("/d")).unwrap();
        assert_eq!(e.actuel, None);
        assert!(e.avertissement.unwrap().contains("n'ont pas pu être lus"));

        choisir_dossier(&s, &t.path().join("Travail").to_string_lossy()).unwrap();
        assert_eq!(
            std::fs::read_to_string(config.join("reglages.json.illisible")).unwrap(),
            "oups"
        );
        assert!(reglages::lire(&config).unwrap().dossier_travail.is_some());
        assert_eq!(
            etat_dossier(&s, Path::new("/d")).unwrap().avertissement,
            None
        );
    }

    #[test]
    fn choisir_prepare_enregistre_et_survit_au_redemarrage() {
        let t = tempfile::tempdir().unwrap();
        let config = t.path().join("config");
        let e = etat(&config, Reglages::default());
        let voulu = t.path().join("Docs").join("Champ Libre");
        let retenu = choisir_dossier(&e, &voulu.to_string_lossy()).unwrap();
        assert!(voulu.join("projets").is_dir());
        assert_eq!(
            e.reglages.lock().unwrap().dossier_travail,
            Some(PathBuf::from(&retenu))
        );
        // « Relance » : on relit depuis le disque.
        let relu = reglages::lire(&config).unwrap();
        assert_eq!(relu.dossier_travail, Some(PathBuf::from(&retenu)));
    }

    #[test]
    fn affichage_par_defaut_ecriture_et_survie_au_redemarrage() {
        let t = tempfile::tempdir().unwrap();
        let config = t.path().join("config");
        let e = etat(&config, Reglages::default());
        assert_eq!(affichage_lire(&e).unwrap(), AffichageProjet::PleinFond);

        let ecrit = affichage_ecrire(&e, AffichageProjet::CoteACote).unwrap();
        assert_eq!(ecrit, AffichageProjet::CoteACote);
        assert_eq!(affichage_lire(&e).unwrap(), AffichageProjet::CoteACote);
        // « Relance » : relu depuis le disque.
        assert_eq!(
            reglages::lire(&config).unwrap().affichage_projet,
            AffichageProjet::CoteACote
        );
    }

    #[test]
    fn affichage_ne_perd_ni_le_dossier_ni_les_champs_inconnus() {
        let t = tempfile::tempdir().unwrap();
        let config = t.path().join("config");
        std::fs::create_dir(&config).unwrap();
        std::fs::write(
            config.join("reglages.json"),
            r#"{"dossier_travail":"/d","futur":[1]}"#,
        )
        .unwrap();
        let e = etat(&config, reglages::lire(&config).unwrap());
        affichage_ecrire(&e, AffichageProjet::CoteACote).unwrap();
        let brut = std::fs::read_to_string(config.join("reglages.json")).unwrap();
        assert!(brut.contains(r#""dossier_travail": "/d""#));
        assert!(brut.contains(r#""futur""#));
        assert!(brut.contains(r#""affichage_projet": "cote_a_cote""#));
    }

    #[test]
    fn affichage_echec_disque_laisse_la_memoire_inchangee() {
        let t = tempfile::tempdir().unwrap();
        // Le « dossier de config » est un fichier : l'écriture échoue.
        let faux = t.path().join("config");
        std::fs::write(&faux, "x").unwrap();
        let e = etat(&faux, Reglages::default());
        assert!(affichage_ecrire(&e, AffichageProjet::CoteACote).is_err());
        assert_eq!(affichage_lire(&e).unwrap(), AffichageProjet::PleinFond);
    }

    #[test]
    fn choisir_refuse_un_fichier_sans_toucher_aux_reglages() {
        let t = tempfile::tempdir().unwrap();
        let config = t.path().join("config");
        let fichier = t.path().join("f");
        std::fs::write(&fichier, "x").unwrap();
        let e = etat(&config, Reglages::default());
        let err = choisir_dossier(&e, &fichier.to_string_lossy()).unwrap_err();
        assert!(err.contains("est un fichier"));
        assert_eq!(e.reglages.lock().unwrap().dossier_travail, None);
        assert!(!config.exists());
    }
}
