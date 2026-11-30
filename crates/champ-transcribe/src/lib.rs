//! Transcription locale des vidéos sources (essai E4) : audio extrait par FFmpeg, découpé en morceaux,
//! transcrit morceau par morceau avec un contexte vierge, puis recollé en mots horodatés.
//!
//! Le moteur réel (whisper.cpp, feature `whisper`) est derrière le trait [`Moteur`] ; tout le reste se teste
//! avec le [`FauxMoteur`]. Les modèles se téléchargent au premier usage (module [`modeles`]).

pub mod audio;
pub mod decoupe;
pub mod garde_fous;
pub mod modeles;
pub mod moteur;
pub mod travail;
#[cfg(feature = "whisper")]
pub mod whisper;

use serde::{Deserialize, Serialize};

pub use audio::{extraire_audio, s16le_vers_f32, ErreurAudio, FREQUENCE};
pub use decoupe::decouper;
pub use moteur::{ErreurMoteur, FauxMoteur, ModeFaux, Moteur, SortieMoteur};
pub use travail::{empreinte_source, transcrire, transcrire_audio, Empreinte, Erreur, Progression};
#[cfg(feature = "whisper")]
pub use whisper::MoteurWhisper;

/// Un mot et ses temps, en secondes depuis le début de la source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Mot {
    pub texte: String,
    pub debut_s: f64,
    pub fin_s: f64,
    /// Probabilité donnée par le moteur, entre 0 et 1.
    pub proba: f32,
}

/// La transcription complète d'une source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Transcription {
    /// Code de langue (`fr`, `en`…), `und` si inconnue.
    pub langue: String,
    pub modele: String,
    pub duree_s: f64,
    pub mots: Vec<Mot>,
}
