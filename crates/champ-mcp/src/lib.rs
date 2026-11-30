//! Serveur MCP local qui expose les outils Champ à l'agent.
//!
//! - [`outils`] : les outils, leurs arguments validés et les réponses en texte ;
//! - [`relais`] : côté cœur, la socket locale à jeton où arrivent les appels ;
//! - [`serveur`] : côté `champ mcp`, le MCP en stdio qui relaie au cœur.

pub mod fournisseurs;
pub mod marques;
pub mod outils;
pub mod relais;
pub mod serveur;
pub mod transcription;

pub use fournisseurs::{DemandeGenerer, UsageGeneration};
pub use marques::{DemandeRegle, PropositionMarque, RegleLue, ReponseMarque, ReponseRegle};
pub use outils::{
    AppelOutil, DemandeApercu, DemandeChoix, DemandeLecture, DemandeRendre, DemandeTranscrire,
    EtapePlan, FormatLecture, GenreDemande, OptionChoix, PropositionPlan, QualiteDemandee,
    ReponseChoix, ReponsePlan, SousTitresDemandes,
};
pub use relais::{Gestionnaire, Relais, Reponse};
pub use serveur::{servir, servir_stdio_depuis_env};
pub use transcription::{formater_lecture, MotTranscrit, Transcription};
