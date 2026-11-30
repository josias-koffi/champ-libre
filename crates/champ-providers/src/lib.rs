//! Fournisseurs de génération (vidéo, image, voix, transcription) : description par fichiers TOML,
//! catalogue et devis avant appel. Les protocoles (le code qui parle à chaque fournisseur) vivent ailleurs.

pub mod catalogue;
pub mod description;
pub mod devis;

pub use catalogue::{AvertissementFichier, Catalogue, INTEGRES};
pub use description::{
    lire_fournisseur, Cle, ErreurDescription, Fournisseur, Modele, Parametres, Protocole,
    RegleDePrix, Usage,
};
pub use devis::{devis, DemandeDevis, Devis, ErreurDevis};
