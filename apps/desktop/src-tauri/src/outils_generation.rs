//! Les outils de génération : le Vercel AI SDK (un script Node et ses paquets npm) que `champ-providers`
//! lance pour parler aux fournisseurs. Même schéma que HyperFrames : installés une seule fois, dans le
//! dossier de données de l'app, avec le Node et le npm du pack d'exécution.
//!
//! # Pour l'interface
//!
//! - `generation_etat() -> EtatGeneration` : `pret` (le SDK est installé et configuré) et `en_preparation` ;
//! - `generation_preparer()` : installe ce qui manque en tâche de fond (Node du pack d'abord, événement
//!   `rendu:preparation`, puis les paquets npm) et rend la main ;
//! - événement `generation:preparation` : [`PayloadPreparationGeneration`] (`installation`, `pret` ou `echec`).
//!
//! Sans rien faire de l'interface, la première génération (ou écoute de voix) lance la préparation seule
//! et reprend ensuite : la carte d'avancement dit « Préparation des outils de génération ».

use std::sync::{Arc, Mutex};

use champ_providers::{configurer_sdk, etat_sdk, installer_sdk, EnvironnementSdk};
use champ_render::pack::Annulation;
use serde::Serialize;

use crate::moteur::Fournisseur;
use crate::rendu::{MoteurRendu, Portee};

/// Où en est la préparation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EtapePreparationGeneration {
    /// Installation des paquets npm : pas de pourcentage.
    Installation,
    /// Les outils sont prêts.
    Pret,
    /// L'installation a échoué ; `message` dit pourquoi.
    Echec,
}

/// `generation:preparation`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PayloadPreparationGeneration {
    pub etape: EtapePreparationGeneration,
    /// Une phrase simple à afficher.
    pub message: String,
}

/// Ce que `generation_etat` rend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct EtatGeneration {
    /// Les outils sont installés et configurés : une génération peut partir sans rien télécharger.
    pub pret: bool,
    /// Une préparation tourne en ce moment.
    pub en_preparation: bool,
}

/// Reçoit `generation:preparation`.
pub type Emetteur = Arc<dyn Fn(PayloadPreparationGeneration) + Send + Sync>;

struct Interne {
    donnees: std::path::PathBuf,
    fournisseur: Arc<dyn Fournisseur>,
    moteur: MoteurRendu,
    emettre: Emetteur,
    /// Une seule installation à la fois ; les autres attendent la fin puis constatent que c'est fait.
    verrou: tokio::sync::Mutex<()>,
    en_preparation: Mutex<bool>,
    configure: Mutex<bool>,
}

/// Installation et configuration du SDK. Se copie à peu de frais (état partagé).
#[derive(Clone)]
pub struct OutilsGeneration {
    c: Arc<Interne>,
}

impl OutilsGeneration {
    pub fn nouveau(
        donnees: std::path::PathBuf,
        fournisseur: Arc<dyn Fournisseur>,
        moteur: MoteurRendu,
        emettre: Emetteur,
    ) -> Self {
        Self {
            c: Arc::new(Interne {
                donnees,
                fournisseur,
                moteur,
                emettre,
                verrou: tokio::sync::Mutex::new(()),
                en_preparation: Mutex::new(false),
                configure: Mutex::new(false),
            }),
        }
    }

    fn annoncer(&self, etape: EtapePreparationGeneration, message: &str) {
        (self.c.emettre)(PayloadPreparationGeneration {
            etape,
            message: message.to_string(),
        });
    }

    /// Au démarrage : si le SDK est déjà installé et que le Node du pack est là, le configure.
    pub fn configurer_si_installe(&self) -> bool {
        if !etat_sdk(&self.c.donnees) {
            return false;
        }
        let Some(node) = self.c.fournisseur.chemins().node else {
            return false;
        };
        configurer_sdk(EnvironnementSdk::pour(&self.c.donnees, node));
        *self.c.configure.lock().unwrap_or_else(|e| e.into_inner()) = true;
        true
    }

    /// Installé et configuré ?
    pub fn etat(&self) -> EtatGeneration {
        EtatGeneration {
            pret: *self.c.configure.lock().unwrap_or_else(|e| e.into_inner())
                && etat_sdk(&self.c.donnees),
            en_preparation: *self
                .c
                .en_preparation
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        }
    }

    /// Prépare ce qui manque : le Node du pack, puis les paquets npm, puis la configuration. Rend `Ok` quand
    /// tout est prêt ; sinon un événement `echec` est émis et l'erreur est renvoyée.
    pub async fn assurer(&self) -> Result<(), String> {
        let _seul = self.c.verrou.lock().await;
        if self.etat().pret {
            return Ok(());
        }
        *self
            .c
            .en_preparation
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = true;
        let resultat = self.preparer().await;
        *self
            .c
            .en_preparation
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = false;
        match &resultat {
            Ok(()) => self.annoncer(
                EtapePreparationGeneration::Pret,
                "Les outils de génération sont prêts.",
            ),
            Err(m) => self.annoncer(EtapePreparationGeneration::Echec, m),
        }
        resultat
    }

    async fn preparer(&self) -> Result<(), String> {
        if !etat_sdk(&self.c.donnees) {
            self.c
                .moteur
                .assurer(Portee::Generation, &Annulation::new())
                .await?;
        }
        let chemins = self.c.fournisseur.chemins();
        let (Some(node), npm) = (chemins.node, chemins.npm) else {
            return Err(
                "Node est introuvable : il est nécessaire aux outils de génération.".into(),
            );
        };
        if !etat_sdk(&self.c.donnees) {
            let npm =
                npm.ok_or("npm est introuvable : il est nécessaire aux outils de génération.")?;
            self.annoncer(
                EtapePreparationGeneration::Installation,
                "Installation des outils de génération (première fois, un instant)…",
            );
            let donnees = self.c.donnees.clone();
            let node_installation = node.clone();
            tokio::task::spawn_blocking(move || installer_sdk(&donnees, &node_installation, &npm))
                .await
                .map_err(|e| {
                    format!("l'installation des outils de génération s'est arrêtée ({e})")
                })?
                .map_err(|e| e.to_string())?;
        }
        configurer_sdk(EnvironnementSdk::pour(&self.c.donnees, node));
        *self.c.configure.lock().unwrap_or_else(|e| e.into_inner()) = true;
        Ok(())
    }

    /// Lance la préparation en tâche de fond et rend la main. Sans effet si une préparation tourne déjà.
    pub fn preparer_en_fond(&self) {
        if self.etat().en_preparation {
            return;
        }
        let outils = self.clone();
        tauri::async_runtime::spawn(async move {
            // Les échecs sont déjà annoncés par l'événement `echec`.
            let _ = outils.assurer().await;
        });
    }

    /// Pour un fil bloquant (la génération) : prépare et attend.
    pub fn assurer_bloquant(&self) -> Result<(), String> {
        tauri::async_runtime::block_on(self.assurer())
    }
}

/// Installe ce qui manque en tâche de fond ; l'avancement arrive par `generation:preparation`.
#[tauri::command]
pub fn generation_preparer(outils: tauri::State<'_, OutilsGeneration>) {
    outils.preparer_en_fond();
}

/// Les outils de génération sont-ils prêts ?
#[tauri::command]
pub fn generation_etat(outils: tauri::State<'_, OutilsGeneration>) -> EtatGeneration {
    outils.etat()
}
