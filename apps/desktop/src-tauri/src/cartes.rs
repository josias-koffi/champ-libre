//! Les cartes : ce que l'agent montre à la personne et dont il attend la réponse.
//!
//! Six sortes : une demande de permission (hors de ce que l'autonomie laisse passer), un plan à cocher
//! (`proposer_plan`), un choix entre options (`demander_choix`), une fiche de marque à valider
//! (`marque_proposer`), une règle de marque à retenir (`regle_proposer`, toujours soumise à l'accord) et les
//! écarts à la charte relevés avant un rendu complet (« Corriger » ou « Rendre quand même »).

use champ_agent::{ChoixPermission, DemandePermission};
use champ_core::controle::RapportControle;
use champ_mcp::{
    DemandeChoix, DemandeRegle, PropositionMarque, PropositionPlan, ReponseChoix, ReponseMarque,
    ReponsePlan, ReponseRegle,
};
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
    /// L'agent propose la fiche d'une marque.
    Marque(PropositionMarque),
    /// L'agent propose une règle à ajouter à la marque.
    Regle(DemandeRegle),
    /// Couleurs et polices hors charte, avant un rendu complet.
    Ecarts(RapportControle),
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
    /// Réponse à une fiche de marque.
    Marque(ReponseMarque),
    /// Réponse à une règle.
    Regle(ReponseRegle),
    /// Réponse aux écarts à la charte.
    Ecarts(ReponseEcarts),
}

/// Ce que la personne décide devant des écarts à la charte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct ReponseEcarts {
    /// `true` : « Rendre quand même ». `false` : « Corriger » (les écarts partent à l'agent).
    pub rendre_quand_meme: bool,
}

impl ContenuCarte {
    /// Nom du genre, pour les messages d'erreur.
    pub fn genre(&self) -> &'static str {
        match self {
            Self::Permission(_) => "une permission",
            Self::Plan(_) => "un plan",
            Self::Choix(_) => "un choix",
            Self::Marque(_) => "une fiche de marque",
            Self::Regle(_) => "une règle de marque",
            Self::Ecarts(_) => "des écarts à la charte",
        }
    }

    /// La réponse est-elle du bon genre pour cette carte ?
    pub fn accepte(&self, reponse: &ReponseCarte) -> bool {
        matches!(
            (self, reponse),
            (Self::Permission(_), ReponseCarte::Permission(_))
                | (Self::Plan(_), ReponseCarte::Plan(_))
                | (Self::Choix(_), ReponseCarte::Choix(_))
                | (Self::Marque(_), ReponseCarte::Marque(_))
                | (Self::Regle(_), ReponseCarte::Regle(_))
                | (Self::Ecarts(_), ReponseCarte::Ecarts(_))
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contenus() -> Vec<ContenuCarte> {
        vec![
            ContenuCarte::Marque(PropositionMarque {
                nom: "Acme".into(),
                couleurs: vec![],
                polices: vec![],
                logo: None,
                ton: None,
                voix: None,
                regles: vec![],
                note: None,
            }),
            ContenuCarte::Regle(DemandeRegle {
                texte: "Pas de rouge".into(),
                raison: None,
            }),
            ContenuCarte::Ecarts(RapportControle::default()),
        ]
    }

    fn reponses() -> Vec<ReponseCarte> {
        vec![
            ReponseCarte::Marque(ReponseMarque {
                validee: true,
                fiche: None,
                remarque: None,
            }),
            ReponseCarte::Regle(ReponseRegle {
                retenue: true,
                texte: None,
            }),
            ReponseCarte::Ecarts(ReponseEcarts {
                rendre_quand_meme: false,
            }),
        ]
    }

    #[test]
    fn chaque_nouvelle_carte_accepte_sa_reponse_et_seulement_elle() {
        for (i, c) in contenus().iter().enumerate() {
            for (j, r) in reponses().iter().enumerate() {
                assert_eq!(c.accepte(r), i == j, "{} / {j}", c.genre());
            }
            assert!(!c.accepte(&ReponseCarte::Choix(ReponseChoix {
                choix: None,
                autre: None
            })));
        }
    }
}
