//! Erreurs de la crate, avec des messages clairs pour une personne.

use std::io;

/// Résultat des opérations de la crate.
pub type Resultat<T> = Result<T, ErreurFs>;

/// Ce qui peut mal se passer en lisant ou en modifiant l'arborescence.
#[derive(Debug, thiserror::Error)]
pub enum ErreurFs {
    /// Le chemin est absolu, contient `..` ou n'est pas utilisable.
    #[error("Ce chemin n'est pas valide : « {0} ».")]
    CheminInvalide(String),

    /// Le chemin sortirait du dossier de travail (y compris par un lien symbolique).
    #[error("Ce chemin sort du dossier de travail : « {0} ».")]
    HorsRacine(String),

    /// On ne touche pas au dossier de travail lui-même.
    #[error("Le dossier de travail lui-même ne peut pas être renommé, déplacé ou supprimé.")]
    RacineProtegee,

    /// Rien n'existe à cet endroit.
    #[error("« {0} » est introuvable.")]
    Introuvable(String),

    /// Un élément porte déjà ce nom à cet endroit.
    #[error("{genre} « {nom} » existe déjà ici.")]
    DejaExistant {
        /// « Un dossier » ou « Un fichier ».
        genre: &'static str,
        /// Le nom en conflit.
        nom: String,
    },

    /// Le nom ne serait pas accepté sur tous les systèmes.
    #[error("Le nom « {nom} » ne convient pas : {raison}")]
    NomInvalide {
        /// Le nom refusé.
        nom: String,
        /// Pourquoi, en une phrase.
        raison: String,
    },

    /// On ne peut pas ranger un dossier dans lui-même.
    #[error("Un dossier ne peut pas être déplacé dans lui-même ni dans un de ses sous-dossiers.")]
    DeplacementDansSoiMeme,

    /// Un dossier était attendu.
    #[error("« {0} » n'est pas un dossier.")]
    PasUnDossier(String),

    /// Un fichier était attendu (on n'importe pas un dossier).
    #[error("« {0} » n'est pas un fichier : seuls les fichiers peuvent être importés.")]
    PasUnFichier(String),

    /// La personne a annulé l'opération en cours.
    #[error("L'opération a été annulée.")]
    Annule,

    /// La corbeille du système a refusé l'élément.
    #[error("Impossible de mettre « {chemin} » à la corbeille : {detail}")]
    Corbeille {
        /// Le chemin concerné.
        chemin: String,
        /// Le message du système.
        detail: String,
    },

    /// La surveillance du dossier de travail n'a pas pu démarrer.
    #[error("Impossible de surveiller le dossier de travail : {0}")]
    Surveillance(String),

    /// Erreur du système de fichiers.
    #[error("Erreur de lecture ou d'écriture ({contexte}) : {source}")]
    Io {
        /// Ce qu'on essayait de faire.
        contexte: String,
        /// L'erreur d'origine.
        #[source]
        source: io::Error,
    },
}

impl ErreurFs {
    pub(crate) fn io(contexte: impl Into<String>, source: io::Error) -> Self {
        Self::Io {
            contexte: contexte.into(),
            source,
        }
    }
}
