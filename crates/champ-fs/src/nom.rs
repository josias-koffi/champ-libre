//! Validation des noms de dossier, valable sur Mac, Windows et Linux.
//!
//! Les règles de fond viennent de `champ-core` ([`nom_de_dossier_sur`]) ; cette crate
//! y ajoute seulement ses deux règles : aucun espace autour du nom (on n'écrit jamais
//! un autre nom que celui demandé) et pas de point au début (l'élément serait caché).

use champ_core::projet::nom_de_dossier_sur;

use crate::erreur::{ErreurFs, Resultat};

fn refus(nom: &str, raison: &str) -> ErreurFs {
    ErreurFs::NomInvalide {
        nom: nom.to_string(),
        raison: raison.to_string(),
    }
}

/// Vérifie qu'un nom de dossier est valide partout.
pub fn valider_nom(nom: &str) -> Resultat<()> {
    // `nom_de_dossier_sur` rogne les espaces : ici on refuse plutôt que de changer le nom.
    let propre = nom_de_dossier_sur(nom).map_err(|e| refus(nom, &format!("{e}.")))?;
    if propre != nom {
        return Err(refus(
            nom,
            "il ne peut pas commencer ni finir par un espace.",
        ));
    }
    if nom.starts_with('.') {
        return Err(refus(
            nom,
            "un nom qui commence par un point serait caché : choisis-en un autre.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepte_les_noms_courants() {
        for n in [
            "Atelier Lumen",
            "été 2026",
            "v1.2",
            "a-b_c",
            "COM10",
            "CONSOLE",
        ] {
            assert!(valider_nom(n).is_ok(), "{n}");
        }
    }

    #[test]
    fn refuse_les_noms_invalides() {
        for n in [
            "",
            "  ",
            "a<b",
            "a>b",
            "a:b",
            "a\"b",
            "a/b",
            "a\\b",
            "a|b",
            "a?b",
            "a*b",
            "a\u{7}b",
            "fin.",
            "fin ",
            "..",
            ".",
            "CON",
            "con",
            "Nul.txt",
            "COM1",
            "lpt9",
            "AUX.tar.gz",
        ] {
            assert!(valider_nom(n).is_err(), "{n:?}");
        }
        assert!(valider_nom(&"x".repeat(256)).is_err());
    }
}
