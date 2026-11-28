//! Client ACP v1 de Champ : lance l'agent (Claude Code, Codex, Gemini CLI), ouvre une session sur le
//! dossier du projet, relaie le flux de l'agent et ses demandes de permission.
//!
//! La crate ne décide de rien. Les demandes de permission sont transmises à l'[`Ecouteur`] (l'app), qui
//! applique la politique d'autonomie (`champ_core::autonomie::decider`) ou interroge la personne.
//!
//! ```ignore
//! let session = Session::ouvrir(cmd, &dossier, vec![], ecouteur).await?;
//! let fin = session.envoyer("Coupe les silences").await?;
//! session.fermer().await;
//! ```

mod erreur;
mod evenement;
mod session;
mod traduction;

pub use erreur::ErreurAgent;
pub use evenement::{
    ChoixPermission, DemandePermission, EntreePlan, EvenementAgent, FinDeTour, GenreOption,
    InfoAgent, OptionPermission, StatutAgent,
};
pub use session::{CommandeAgent, Ecouteur, ServeurMcp, Session};
