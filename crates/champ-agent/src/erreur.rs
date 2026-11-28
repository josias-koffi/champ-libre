//! Erreurs du client ACP.

/// Ce qui peut mal tourner avec l'agent.
#[derive(Debug, thiserror::Error)]
pub enum ErreurAgent {
    /// Le programme de l'agent n'a pas pu être lancé.
    #[error("impossible de lancer l'agent « {programme} » : {detail}")]
    Lancement {
        /// Programme demandé.
        programme: String,
        /// Détail technique.
        detail: String,
    },
    /// L'agent ne répond pas dans le délai.
    #[error("l'agent ne répond pas (délai de {secondes} s dépassé){}", joindre(.stderr))]
    Delai {
        /// Durée attendue.
        secondes: u64,
        /// Dernières lignes d'erreur de l'agent.
        stderr: String,
    },
    /// L'agent ne parle pas le protocole v1.
    #[error("cet agent ne parle pas la bonne version du protocole (version {version} proposée, la 1 est attendue)")]
    ProtocoleRefuse {
        /// Version annoncée par l'agent.
        version: u16,
    },
    /// L'agent demande que la personne se connecte d'abord.
    #[error("l'agent demande de se connecter avant de travailler : ouvrez-le une fois dans un terminal pour vous identifier")]
    AuthRequise,
    /// L'agent s'est arrêté pendant qu'on lui parlait.
    #[error("l'agent s'est arrêté{}", joindre(.stderr))]
    AgentArrete {
        /// Dernières lignes d'erreur de l'agent.
        stderr: String,
    },
    /// L'agent a répondu par une erreur.
    #[error("l'agent a répondu par une erreur : {message}{}", joindre(.stderr))]
    Agent {
        /// Message de l'agent.
        message: String,
        /// Dernières lignes d'erreur de l'agent.
        stderr: String,
    },
    /// La session est déjà fermée.
    #[error("la session avec l'agent est fermée")]
    Fermee,
    /// Le dossier du projet est introuvable.
    #[error("dossier du projet introuvable « {chemin} » : {detail}")]
    Dossier {
        /// Chemin demandé.
        chemin: String,
        /// Détail.
        detail: String,
    },
}

fn joindre(stderr: &str) -> String {
    if stderr.trim().is_empty() {
        String::new()
    } else {
        format!("\nSortie d'erreur de l'agent :\n{stderr}")
    }
}
