//! Coffre des clés des fournisseurs.
//!
//! Les clés vivent dans le coffre du système : Trousseau macOS, Gestionnaire d'identification
//! Windows, Secret Service sous Linux. Elles ne sont jamais écrites dans un fichier et jamais
//! données à l'agent : seul le cœur les lit, au moment d'appeler un fournisseur.
//!
//! Sans coffre disponible, on le dit (voir [`ErreurCoffre::Indisponible`]) : il n'y a aucun
//! repli en clair sur le disque.

use std::fmt;

use zeroize::Zeroizing;

/// Nom de service fixe sous lequel toutes les clés sont rangées.
pub const SERVICE: &str = "fr.champlibre.app";

/// Ce qu'il faut faire quand le coffre du système est absent ou verrouillé.
#[cfg(target_os = "linux")]
const AIDE: &str = "installe ou déverrouille le trousseau de ton bureau (GNOME Keyring, KWallet)";
#[cfg(target_os = "macos")]
const AIDE: &str = "déverrouille le Trousseau d'accès de ta session macOS";
#[cfg(target_os = "windows")]
const AIDE: &str = "vérifie que le Gestionnaire d'identification de Windows est disponible";
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
const AIDE: &str = "ce système n'a pas de coffre de clés pris en charge";

#[derive(Debug, thiserror::Error)]
pub enum ErreurCoffre {
    #[error("Le coffre de clés du système est indisponible ({detail}). Pour corriger : {aide}.")]
    Indisponible { detail: String, aide: &'static str },
    #[error("Le coffre de clés a refusé l'accès ({detail}). Déverrouille-le puis réessaie.")]
    AccesRefuse { detail: String },
    #[error("Erreur du coffre de clés : {0}")]
    Plateforme(String),
    #[error("Clé invalide : {0}.")]
    CleInvalide(&'static str),
}

pub type Resultat<T> = Result<T, ErreurCoffre>;

impl From<keyring::Error> for ErreurCoffre {
    fn from(e: keyring::Error) -> Self {
        use keyring::Error as E;
        match e {
            E::NoDefaultStore => ErreurCoffre::Indisponible {
                detail: "aucun coffre n'a pu être ouvert".into(),
                aide: AIDE,
            },
            // Sous Linux, un Secret Service absent ou verrouillé remonte souvent ici.
            E::NoStorageAccess(err) => ErreurCoffre::AccesRefuse {
                detail: err.to_string(),
            },
            E::PlatformFailure(err) => ErreurCoffre::Plateforme(err.to_string()),
            autre => ErreurCoffre::Plateforme(autre.to_string()),
        }
    }
}

/// Une clé de fournisseur. Ne s'affiche jamais en clair : pas de `Display`, pas de
/// `Serialize`, `Debug` masqué, mémoire effacée à la libération.
#[derive(Clone)]
pub struct Cle(Zeroizing<String>);

impl Cle {
    /// Accès explicite à la valeur, à n'utiliser qu'au moment d'appeler le fournisseur.
    pub fn exposer(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Cle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Cle(***)")
    }
}

/// Aperçu sûr pour l'interface : « …a1b2 » (4 derniers caractères seulement).
/// Une clé de 8 caractères ou moins est entièrement masquée.
pub fn apercu(cle: &Cle) -> String {
    let c: Vec<char> = cle.exposer().chars().collect();
    if c.len() <= 8 {
        return "••••".to_string();
    }
    format!("…{}", c[c.len() - 4..].iter().collect::<String>())
}

fn compte(fournisseur: &str) -> String {
    format!("fournisseur:{fournisseur}")
}

fn valider(brute: &str) -> Resultat<Zeroizing<String>> {
    let nette = Zeroizing::new(brute.trim().to_string());
    if nette.is_empty() {
        return Err(ErreurCoffre::CleInvalide("la clé est vide"));
    }
    if nette.contains(['\n', '\r']) {
        return Err(ErreurCoffre::CleInvalide(
            "la clé contient un retour à la ligne",
        ));
    }
    Ok(nette)
}

/// Range la clé (espaces de bord retirés). Remplace une clé existante.
pub fn enregistrer(fournisseur: &str, cle: &str) -> Resultat<()> {
    let nette = valider(cle)?;
    fond::poser(&compte(fournisseur), &nette)
}

/// Lit la clé ; `None` si elle n'est pas rangée.
pub fn lire(fournisseur: &str) -> Resultat<Option<Cle>> {
    Ok(fond::lire(&compte(fournisseur))?.map(|s| Cle(Zeroizing::new(s))))
}

/// Retire la clé ; pas d'erreur si elle n'y était pas.
pub fn retirer(fournisseur: &str) -> Resultat<()> {
    fond::retirer(&compte(fournisseur))
}

/// Une clé est-elle rangée pour ce fournisseur ?
pub fn presente(fournisseur: &str) -> Resultat<bool> {
    Ok(lire(fournisseur)?.is_some())
}

/// Bascule ce processus sur un faux coffre en mémoire (tests uniquement).
#[cfg(any(test, feature = "faux"))]
pub fn utiliser_faux_coffre() {
    fond::FAUX_ACTIF.store(true, std::sync::atomic::Ordering::SeqCst);
}

mod fond {
    use super::{ErreurCoffre, Resultat, SERVICE};
    use keyring::{Entry, Error};

    #[cfg(any(test, feature = "faux"))]
    pub(super) static FAUX_ACTIF: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    #[cfg(any(test, feature = "faux"))]
    static FAUX: std::sync::Mutex<Option<std::collections::HashMap<String, String>>> =
        std::sync::Mutex::new(None);

    #[cfg(any(test, feature = "faux"))]
    fn faux(
    ) -> Option<std::sync::MutexGuard<'static, Option<std::collections::HashMap<String, String>>>>
    {
        if !FAUX_ACTIF.load(std::sync::atomic::Ordering::SeqCst) {
            return None;
        }
        let mut g = FAUX.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(Default::default);
        Some(g)
    }

    fn entree(compte: &str) -> Resultat<Entry> {
        Entry::new(SERVICE, compte).map_err(Into::into)
    }

    pub(super) fn poser(compte: &str, valeur: &str) -> Resultat<()> {
        #[cfg(any(test, feature = "faux"))]
        if let Some(mut g) = faux() {
            g.as_mut().unwrap().insert(compte.into(), valeur.into());
            return Ok(());
        }
        entree(compte)?.set_password(valeur).map_err(Into::into)
    }

    pub(super) fn lire(compte: &str) -> Resultat<Option<String>> {
        #[cfg(any(test, feature = "faux"))]
        if let Some(g) = faux() {
            return Ok(g.as_ref().unwrap().get(compte).cloned());
        }
        match entree(compte)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(ErreurCoffre::from(e)),
        }
    }

    pub(super) fn retirer(compte: &str) -> Resultat<()> {
        #[cfg(any(test, feature = "faux"))]
        if let Some(mut g) = faux() {
            g.as_mut().unwrap().remove(compte);
            return Ok(());
        }
        match entree(compte)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Les tests partagent le faux coffre du processus : un fournisseur distinct par test.

    #[test]
    fn cycle_enregistrer_lire_retirer() {
        utiliser_faux_coffre();
        let f = "t-cycle";
        assert!(!presente(f).unwrap());
        assert!(lire(f).unwrap().is_none());
        enregistrer(f, "sk-abc123").unwrap();
        assert!(presente(f).unwrap());
        assert_eq!(lire(f).unwrap().unwrap().exposer(), "sk-abc123");
        retirer(f).unwrap();
        assert!(!presente(f).unwrap());
        retirer(f).unwrap(); // absente : pas d'erreur
    }

    #[test]
    fn remplace_une_cle_existante() {
        utiliser_faux_coffre();
        enregistrer("t-remplace", "une").unwrap();
        enregistrer("t-remplace", "deux").unwrap();
        assert_eq!(lire("t-remplace").unwrap().unwrap().exposer(), "deux");
    }

    #[test]
    fn cle_vide_refusee() {
        utiliser_faux_coffre();
        for v in ["", "   ", "\t\n"] {
            assert!(matches!(
                enregistrer("t-vide", v),
                Err(ErreurCoffre::CleInvalide(_))
            ));
        }
        assert!(!presente("t-vide").unwrap());
    }

    #[test]
    fn espaces_de_bord_nettoyes() {
        utiliser_faux_coffre();
        enregistrer("t-espaces", "  sk-xyz \n").unwrap();
        assert_eq!(lire("t-espaces").unwrap().unwrap().exposer(), "sk-xyz");
    }

    #[test]
    fn retour_a_la_ligne_refuse() {
        utiliser_faux_coffre();
        assert!(matches!(
            enregistrer("t-ligne", "sk-ab\ncd"),
            Err(ErreurCoffre::CleInvalide(_))
        ));
        assert!(!presente("t-ligne").unwrap());
    }

    #[test]
    fn apercu_montre_quatre_caracteres() {
        let cle = Cle(Zeroizing::new("sk-proj-secret-a1b2".into()));
        assert_eq!(apercu(&cle), "…a1b2");
        let courte = Cle(Zeroizing::new("abcd".into()));
        assert_eq!(apercu(&courte), "••••");
    }

    #[test]
    fn debug_masque() {
        let cle = Cle(Zeroizing::new("sk-tres-secret".into()));
        let s = format!("{cle:?}");
        assert!(!s.contains("secret"));
        assert_eq!(s, "Cle(***)");
    }

    #[test]
    fn aide_dans_le_message_indisponible() {
        let e = ErreurCoffre::from(keyring::Error::NoDefaultStore);
        let msg = e.to_string();
        assert!(msg.contains("indisponible"));
        assert!(msg.contains(AIDE));
    }

    /// Essai à la main avec le vrai coffre du système :
    /// `cargo test -p champ-secrets -- --ignored`
    #[test]
    #[ignore = "utilise le vrai coffre du système"]
    fn vrai_coffre() {
        let f = "essai-champ-secrets";
        let r = (|| -> Resultat<()> {
            enregistrer(f, "  cle-d-essai-1234 ")?;
            assert_eq!(lire(f)?.unwrap().exposer(), "cle-d-essai-1234");
            assert!(presente(f)?);
            Ok(())
        })();
        let _ = retirer(f);
        assert!(!presente(f).unwrap_or(false));
        r.unwrap();
    }
}
