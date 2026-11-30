//! Fournisseurs de génération (vidéo, image, voix, transcription) : description par fichiers TOML,
//! catalogue et devis avant appel. Les protocoles (le code qui parle à chaque fournisseur) vivent ailleurs.

pub mod catalogue;
pub mod description;
pub mod devis;
#[cfg(any(test, feature = "faux"))]
pub mod faux;
pub mod generation;
pub mod protocoles;
#[cfg(test)]
mod tests_generation;

pub use catalogue::{AvertissementFichier, Catalogue, INTEGRES};
pub use description::{
    lire_fournisseur, Cle, ErreurDescription, Fournisseur, Modele, Parametres, Protocole,
    RegleDePrix, Usage,
};
pub use description::{EntreeDuree, Entrees, FormeDuree};
pub use devis::{devis, DemandeDevis, Devis, ErreurDevis};
pub use generation::{
    generer, generer_avec, tester_cle, Annulation, Avancement, DemandeGeneration, ErreurGeneration,
    Etape, Reglages, Resultat,
};
