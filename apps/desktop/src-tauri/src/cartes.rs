//! Les cartes : ce que l'agent montre à la personne et dont il attend la réponse.
//!
//! Trois sortes : une demande de permission (hors de ce que l'autonomie laisse passer), un plan à cocher
//! (`proposer_plan`) et un choix entre options (`demander_choix`).

use champ_agent::{ChoixPermission, DemandePermission};
use champ_mcp::{DemandeChoix, PropositionPlan, ReponseChoix, ReponsePlan};
use serde::{Deserialize, Serialize};

/// Le contenu d'une carte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "type", content = "contenu", rename_all = "snake_case")]
#[ts(export)]
pub enum ContenuCarte {
    /// L'agent demande la permission d'agir.
    Permission(DemandePermission),
    /// L'agent propose un plan.
    Plan(PropositionPlan),
    /// L'agent demande de choisir entre des options.
    Choix(DemandeChoix),
}

/// Une carte montrée à la personne.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct Carte {
    /// Identifiant, à renvoyer avec la réponse.
    pub id: String,
    /// Ce que la carte demande.
    pub contenu: ContenuCarte,
}

/// La réponse de la personne : son genre doit correspondre à celui de la carte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "type", content = "reponse", rename_all = "snake_case")]
#[ts(export)]
pub enum ReponseCarte {
    /// Réponse à une demande de permission.
    Permission(ChoixPermission),
    /// Réponse à un plan.
    Plan(ReponsePlan),
    /// Réponse à un choix.
    Choix(ReponseChoix),
}

impl ContenuCarte {
    /// Nom du genre, pour les messages d'erreur.
    pub fn genre(&self) -> &'static str {
        match self {
            Self::Permission(_) => "une permission",
            Self::Plan(_) => "un plan",
            Self::Choix(_) => "un choix",
        }
    }

    /// La réponse est-elle du bon genre pour cette carte ?
    pub fn accepte(&self, reponse: &ReponseCarte) -> bool {
        matches!(
            (self, reponse),
            (Self::Permission(_), ReponseCarte::Permission(_))
                | (Self::Plan(_), ReponseCarte::Plan(_))
                | (Self::Choix(_), ReponseCarte::Choix(_))
        )
    }
}
