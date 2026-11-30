//! Les cartes : ce que l'agent montre à la personne et dont il attend la réponse.
//!
//! Neuf sortes : une demande de permission (hors de ce que l'autonomie laisse passer), un plan à cocher
//! (`proposer_plan`), un choix entre options (`demander_choix`), une fiche de marque à valider
//! (`marque_proposer`), une règle de marque à retenir (`regle_proposer`, toujours soumise à l'accord), les
//! écarts à la charte relevés avant un rendu complet (« Corriger » ou « Rendre quand même ») et, pour
//! `generer`, trois cartes sur l'argent :
//!
//! - **Coût** : le prix avant le clic. Toujours pour une génération payante, quelle que soit l'autonomie ;
//!   pour une génération gratuite, seulement en « demande-moi tout ». Réponse : `{ generer }`.
//! - **Clé manquante** : aucun fournisseur de l'usage n'a de clé. Chaque option donne le fournisseur, où
//!   trouver la clé et le prix que coûterait la demande. La personne colle sa clé dans la carte : l'interface
//!   appelle `cle_enregistrer`, puis répond `{ fournisseur: "<id>" }` ; « Faire sans » répond
//!   `{ fournisseur: null }`. La clé ne passe jamais par la carte ni par l'agent.
//! - **Plafond** : le plafond du projet ou du mois serait dépassé. La personne peut le relever dans la carte
//!   (commandes `projet_plafond_ecrire` ou `plafond_mensuel_ecrire`), puis répond `{ releve: true }` (le
//!   contrôle est refait), ou « Faire sans » (`{ releve: false }`).

use champ_agent::{ChoixPermission, DemandePermission};
use champ_core::budget::{Apres, Blocage, Montant};
use champ_core::controle::RapportControle;
use champ_mcp::{
    DemandeChoix, DemandeRegle, PropositionMarque, PropositionPlan, ReponseChoix, ReponseMarque,
    ReponsePlan, ReponseRegle, UsageGeneration,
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
    /// Le prix d'une génération, avant l'appel.
    Cout(CarteCout),
    /// Aucune clé pour cet usage : ajouter une clé ou faire sans.
    CleManquante(CarteCleManquante),
    /// Plafond du projet ou du mois dépassé : le relever ou faire sans.
    Plafond(CartePlafond),
}

/// Ce que la personne voit avant qu'une génération parte : le prix, et ce qu'il reste après.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct CarteCout {
    /// Ce qu'on génère.
    pub usage: UsageGeneration,
    /// La demande (image, vidéo) ou le texte à dire (voix).
    pub texte: String,
    /// Pourquoi l'agent le propose.
    pub raison: Option<String>,
    /// Identifiant du fournisseur (nom de son fichier).
    pub fournisseur: String,
    /// Nom à afficher.
    pub nom_fournisseur: String,
    /// Identifiant du modèle chez le fournisseur.
    pub modele: String,
    /// Nom à afficher.
    pub nom_modele: String,
    /// Le prix annoncé (0 $ pour une génération gratuite).
    pub devis: Montant,
    /// Le calcul en clair : « 8 s × 0,08 $/s = 0,64 $ ».
    pub detail: String,
    /// Dépense du projet et du mois si la personne accepte.
    pub apres: Apres,
    /// Plafond mensuel, s'il y en a un.
    pub plafond_mensuel: Option<Montant>,
    /// Plafond du projet, s'il y en a un.
    pub plafond_projet: Option<Montant>,
    /// Durée de la vidéo retenue pour le prix, en secondes.
    pub duree_s: Option<f64>,
    /// Voix retenue (voix seulement).
    pub voix: Option<String>,
    /// Ce que l'app a choisi à la place de la personne, à lui dire (ex. « durée non précisée : 5 s »).
    pub note: Option<String>,
    /// Vidéo avec le son du modèle (`devis` et `detail` en tiennent compte). Faux hors vidéo.
    pub son: bool,
    /// Le prix de l'autre choix (avec / sans son), quand le modèle sait faire les deux : la personne peut
    /// basculer. Absent si le modèle ne fait pas de son, ou hors vidéo.
    pub devis_autre: Option<Montant>,
    /// Le calcul en clair de l'autre choix.
    pub detail_autre: Option<String>,
}

/// Un fournisseur possible quand aucune clé n'est enregistrée.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct OptionCle {
    /// Identifiant du fournisseur : à passer à `cle_enregistrer`, puis à renvoyer dans la réponse.
    pub fournisseur: String,
    /// Nom à afficher.
    pub nom: String,
    /// « Où trouver ma clé ? »
    pub lien: String,
    /// Aide pour trouver la bonne clé.
    pub aide: Option<String>,
    /// Le modèle le moins cher de ce fournisseur pour cet usage.
    pub modele: String,
    /// Nom à afficher.
    pub nom_modele: String,
    /// Ce que cette demande coûterait avec ce modèle.
    pub devis: Montant,
    /// Le calcul en clair.
    pub detail: String,
}

/// Aucun fournisseur de l'usage n'a de clé.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct CarteCleManquante {
    /// Ce qu'on génère.
    pub usage: UsageGeneration,
    /// La demande ou le texte à dire.
    pub texte: String,
    /// Un fournisseur par entrée, avec le devis de cette demande.
    pub options: Vec<OptionCle>,
}

/// La génération dépasserait un plafond.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct CartePlafond {
    /// Quel plafond, et de combien.
    pub blocage: Blocage,
    /// Le même constat, en phrase.
    pub message: String,
    /// Ce qu'on génère.
    pub usage: UsageGeneration,
    /// La demande ou le texte à dire.
    pub texte: String,
    /// Pourquoi l'agent le propose.
    pub raison: Option<String>,
    /// Identifiant du fournisseur.
    pub fournisseur: String,
    /// Nom à afficher.
    pub nom_fournisseur: String,
    /// Identifiant du modèle.
    pub modele: String,
    /// Nom à afficher.
    pub nom_modele: String,
    /// Le prix de la génération.
    pub devis: Montant,
    /// Le calcul en clair.
    pub detail: String,
    /// Déjà dépensé dans le projet.
    pub depense_projet: Montant,
    /// Déjà dépensé ce mois-ci, tous projets.
    pub depense_mois: Montant,
    /// Plafond du projet, s'il y en a un.
    pub plafond_projet: Option<Montant>,
    /// Plafond mensuel, s'il y en a un.
    pub plafond_mensuel: Option<Montant>,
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
    /// Réponse à une carte de coût.
    Cout(ReponseCout),
    /// Réponse à une carte de clé manquante.
    CleManquante(ReponseCleManquante),
    /// Réponse à une carte de plafond.
    Plafond(ReponsePlafond),
}

/// La personne a vu le prix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct ReponseCout {
    /// `true` : générer. `false` : pas de génération, rien n'est dépensé.
    pub generer: bool,
    /// Le choix de la personne si elle a basculé avec / sans son ; absent : celui de la carte.
    #[serde(default)]
    #[ts(optional)]
    pub son: Option<bool>,
}

/// Ce que la personne a fait d'une carte de clé manquante.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct ReponseCleManquante {
    /// `Some(id)` : l'interface a rangé la clé de ce fournisseur (`cle_enregistrer`) ; le cœur la
    /// retrouve dans le coffre. `None` : « Faire sans ».
    pub fournisseur: Option<String>,
}

/// Ce que la personne a fait d'une carte de plafond.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct ReponsePlafond {
    /// `true` : le plafond a été relevé dans la carte, le contrôle est refait. `false` : « Faire sans ».
    pub releve: bool,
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
            Self::Cout(_) => "un coût",
            Self::CleManquante(_) => "une clé manquante",
            Self::Plafond(_) => "un plafond dépassé",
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
                | (Self::Cout(_), ReponseCarte::Cout(_))
                | (Self::CleManquante(_), ReponseCarte::CleManquante(_))
                | (Self::Plafond(_), ReponseCarte::Plafond(_))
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
            ContenuCarte::CleManquante(CarteCleManquante {
                usage: UsageGeneration::Image,
                texte: "Un phare".into(),
                options: vec![],
            }),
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
            ReponseCarte::CleManquante(ReponseCleManquante { fournisseur: None }),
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
            assert!(!c.accepte(&ReponseCarte::Cout(ReponseCout {
                generer: true,
                son: None
            })));
            assert!(!c.accepte(&ReponseCarte::Plafond(ReponsePlafond { releve: true })));
        }
    }

    #[test]
    fn les_reponses_de_cout_et_de_plafond_ne_vont_qu_a_leur_carte() {
        let cout = ContenuCarte::Cout(CarteCout {
            usage: UsageGeneration::Voix,
            texte: "Bonjour".into(),
            raison: None,
            fournisseur: "f".into(),
            nom_fournisseur: "F".into(),
            modele: "m".into(),
            nom_modele: "M".into(),
            devis: Montant(1_000),
            detail: "7 caractères".into(),
            apres: Apres {
                projet_apres: Montant(1_000),
                mois_apres: Montant(1_000),
            },
            plafond_mensuel: None,
            plafond_projet: None,
            duree_s: None,
            voix: None,
            note: None,
            son: false,
            devis_autre: None,
            detail_autre: None,
        });
        assert!(cout.accepte(&ReponseCarte::Cout(ReponseCout {
            generer: false,
            son: None
        })));
        assert!(!cout.accepte(&ReponseCarte::Plafond(ReponsePlafond { releve: false })));
        assert_eq!(cout.genre(), "un coût");
    }
}
