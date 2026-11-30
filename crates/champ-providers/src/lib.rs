//! Fournisseurs de génération (vidéo, image, voix, transcription) : description par fichiers TOML,
//! catalogue et devis avant appel. Les appels passent par le Vercel AI SDK (script Node, voir [`sdk`]) ;
//! le coffre, le catalogue, les prix, le devis et le test de clé restent en Rust.

pub mod catalogue;
pub mod description;
pub mod devis;
#[cfg(any(test, feature = "faux"))]
pub mod faux;
pub mod generation;
mod http;
pub mod sdk;

pub use catalogue::{AvertissementFichier, Catalogue, INTEGRES};
pub use description::{
    lire_fournisseur, Cle, ErreurDescription, Fournisseur, Modele, Paquet, Parametres, Protocole,
    RegleDePrix, Usage,
};
pub use description::{EntreeDuree, Entrees, FormeDuree};
pub use devis::{devis, DemandeDevis, Devis, ErreurDevis};
pub use generation::{
    generer, generer_avec, generer_dans, tester_cle, Annulation, Avancement, DemandeGeneration,
    ErreurGeneration, Etape, Reglages, Resultat,
};
pub use sdk::{
    configurer_sdk, dossier_sdk, etat_sdk, installer_sdk, EnvironnementSdk, ErreurInstallationSdk,
};
