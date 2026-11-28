//! Types Champ échangés avec l'application : événements, permissions, fin de tour.
//!
//! Aucun type ACP brut ne sort de la crate. Tout est sérialisable (`snake_case`, tagué) et exporté vers
//! TypeScript avec la feature `ts`.

use std::path::PathBuf;

use champ_core::autonomie::GenreAction;
use serde::{Deserialize, Serialize};

/// État d'un outil ou d'une étape de plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum StatutAgent {
    /// Pas commencé.
    EnAttente,
    /// En cours.
    EnCours,
    /// Terminé.
    Fait,
    /// Échoué.
    Echec,
}

/// Une étape du plan de l'agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct EntreePlan {
    /// Texte de l'étape.
    pub texte: String,
    /// Où elle en est.
    pub statut: StatutAgent,
}

/// Ce que l'agent fait, vu pendant un tour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum EvenementAgent {
    /// Un morceau de la réponse.
    Texte {
        /// Le morceau.
        morceau: String,
    },
    /// Un morceau de réflexion.
    Pensee {
        /// Le morceau.
        morceau: String,
    },
    /// L'agent lance un outil.
    Outil {
        /// Identifiant de l'appel.
        id: String,
        /// Titre lisible.
        titre: String,
        /// Genre d'action.
        genre: GenreAction,
        /// Où il en est.
        statut: StatutAgent,
        /// Chemins touchés (absolus quand l'agent les donne ainsi).
        chemins: Vec<PathBuf>,
    },
    /// Mise à jour d'un outil déjà annoncé. Seuls les champs changés sont renseignés.
    OutilMaj {
        /// Identifiant de l'appel.
        id: String,
        /// Nouvel état.
        statut: Option<StatutAgent>,
        /// Nouveau titre.
        titre: Option<String>,
        /// Nouveaux chemins.
        chemins: Option<Vec<PathBuf>>,
        /// Sortie en texte (contenu, ou résumé court d'une modification).
        sortie: Option<String>,
    },
    /// Le plan de l'agent (remplace le précédent).
    Plan {
        /// Les étapes.
        entrees: Vec<EntreePlan>,
    },
    /// Champ a repassé la session en mode `default`.
    ModeForce {
        /// Le mode que l'agent avait choisi.
        de: String,
    },
    /// Une erreur côté agent.
    Erreur {
        /// Message lisible.
        message: String,
    },
}

/// Genre d'une option de permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum GenreOption {
    /// Autoriser cette fois.
    AutoriserUneFois,
    /// Autoriser tout le temps.
    AutoriserToujours,
    /// Refuser cette fois.
    RefuserUneFois,
    /// Refuser tout le temps.
    RefuserToujours,
}

/// Une option proposée par l'agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct OptionPermission {
    /// Identifiant à renvoyer.
    pub id: String,
    /// Texte à montrer.
    pub libelle: String,
    /// Genre.
    pub genre: GenreOption,
}

/// L'agent demande la permission d'agir.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DemandePermission {
    /// Identifiant de l'appel d'outil concerné.
    pub id_outil: String,
    /// Titre lisible.
    pub titre: String,
    /// Genre d'action.
    pub genre: GenreAction,
    /// Chemins touchés : ceux de la demande, sinon ceux de l'appel d'outil vu plus tôt.
    pub chemins: Vec<PathBuf>,
    /// Options de l'agent.
    pub options: Vec<OptionPermission>,
}

/// La réponse de l'écouteur à une demande de permission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "id", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ChoixPermission {
    /// Une option précise, par son identifiant.
    Option(String),
    /// Autoriser une fois (repli : la première option « autoriser »).
    Autoriser,
    /// Refuser une fois (repli : la première option « refuser »).
    Refuser,
    /// Annuler la demande (l'agent reçoit `cancelled`).
    Annule,
}

/// Comment un tour s'est terminé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum FinDeTour {
    /// L'agent a fini.
    Termine,
    /// La personne a annulé.
    Annule,
    /// L'agent a refusé de continuer.
    Refus,
    /// Limite de longueur ou de requêtes atteinte.
    LimiteAtteinte,
}

/// Ce que l'agent dit de lui à l'ouverture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct InfoAgent {
    /// Nom.
    pub nom: String,
    /// Version.
    pub version: String,
    /// Version du protocole ACP négociée.
    pub protocole: u16,
}
