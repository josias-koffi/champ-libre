//! Arborescence du dossier de travail : lecture et opérations sur le disque.
//!
//! Cette crate montre les dossiers tels qu'ils sont sur l'ordinateur et permet de
//! les organiser (créer, renommer, déplacer, supprimer). Le disque fait foi.
//!
//! - [`Racine`] : le dossier de travail. Tout chemin passe par elle et ne peut
//!   jamais en sortir.
//! - [`arbre`] : [`scanner`] (dossiers et projets) et [`lister`] (un niveau,
//!   fichiers compris).
//! - [`operations`] : [`creer_dossier`], [`renommer`], [`deplacer`], [`supprimer`].
//!
//! - [`surveillance`] : [`Surveillance`], qui prévient quand le disque change
//!   ([`Evenement`], chemins relatifs, déjà filtrés et regroupés).
//!
//! Tous les chemins échangés sont **relatifs à la racine**, séparés par `/` sur
//! les trois systèmes. La racine elle-même s'écrit `""`.

pub mod arbre;
pub mod erreur;
pub mod import;
pub mod nom;
pub mod operations;
pub mod racine;
pub mod surveillance;

pub use arbre::{lister, scanner, Arbre, Entree, GenreEntree, GenreNoeud, Noeud};
pub use erreur::{ErreurFs, Resultat};
pub use import::{importer, Annulation};
pub use operations::{creer_dossier, deplacer, renommer, supprimer};
pub use racine::Racine;
pub use surveillance::{Evenement, Surveillance};
