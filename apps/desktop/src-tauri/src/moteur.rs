//! Ce que l'app demande au pack d'exécution et à HyperFrames, derrière un trait qu'on remplace dans les
//! tests : jamais de réseau, de Node ni de Chrome réels hors de [`Reel`].

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use champ_render::hyperframes::{self, CommandeHyperframes};
use champ_render::pack::{
    self, Annulation, Chemins, Composant, EtapePack, EtatComposant, EtatPack, Progression,
    RechercheSysteme,
};

/// Une opération asynchrone qui échoue avec une phrase lisible.
pub type Operation = Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;

/// Reçoit l'avancement d'une installation du pack.
pub type RapportPack = Box<dyn Fn(Progression) + Send + Sync>;

/// Accès à Node, FFmpeg, Chrome (le pack) et à HyperFrames.
pub trait Fournisseur: Send + Sync {
    /// État de chaque composant du pack.
    fn etat_pack(&self) -> EtatPack;
    /// Exécutables à lancer : le pack d'abord, sinon ceux de l'ordinateur.
    fn chemins(&self) -> Chemins;
    /// Installe un composant du pack (télécharge, vérifie, extrait).
    fn installer_pack(
        &self,
        composant: Composant,
        rapport: RapportPack,
        annulation: Annulation,
    ) -> Operation;
    /// HyperFrames (ligne de commande et lecteur) est-il installé ?
    fn hyperframes_installe(&self) -> bool;
    /// Installe HyperFrames avec le Node et le npm du pack.
    fn installer_hyperframes(&self) -> Operation;
    /// Comment lancer `hyperframes`.
    fn commande(&self) -> Result<CommandeHyperframes, String>;
    /// Le dossier du lecteur `<hyperframes-player>`, une fois HyperFrames installé.
    fn dossier_lecteur(&self) -> Option<PathBuf>;
    /// Les copies de GSAP de HyperFrames (`gsap@<version>/dist/…`), une fois installé.
    fn dossier_gsap(&self) -> Option<PathBuf>;
}

/// Le vrai fournisseur : dossier de données de l'app, recherche sur l'ordinateur en repli.
pub struct Reel {
    donnees: PathBuf,
    /// `<ressources>/embarques` : HyperFrames livré avec l'installeur, s'il est préparé.
    embarques: Option<PathBuf>,
    systeme: RechercheSysteme,
}

impl Reel {
    pub fn nouveau(donnees: PathBuf) -> Self {
        Self {
            donnees,
            embarques: None,
            systeme: RechercheSysteme::du_systeme(),
        }
    }

    /// Indique le dossier des ressources embarquées (`<ressources>/embarques`). HyperFrames y est utilisé
    /// directement quand la version figée y est ; sinon, installation au premier usage dans les données.
    pub fn avec_embarques(mut self, embarques: Option<PathBuf>) -> Self {
        self.embarques = embarques;
        self
    }

    /// Où HyperFrames est lu : l'embarqué s'il est complet, sinon le dossier de données.
    fn base(&self) -> &Path {
        hyperframes::base(&self.donnees, self.embarques.as_deref())
    }
}

impl Fournisseur for Reel {
    fn etat_pack(&self) -> EtatPack {
        pack::etat(&self.donnees, &self.systeme)
    }

    fn chemins(&self) -> Chemins {
        pack::chemins(&self.donnees, &self.systeme)
    }

    fn installer_pack(
        &self,
        composant: Composant,
        rapport: RapportPack,
        annulation: Annulation,
    ) -> Operation {
        let donnees = self.donnees.clone();
        Box::pin(async move {
            pack::installer(composant, &donnees, rapport, annulation)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn hyperframes_installe(&self) -> bool {
        hyperframes::installe(self.base())
    }

    fn installer_hyperframes(&self) -> Operation {
        if self.hyperframes_installe() {
            // Livré avec l'installeur, ou déjà installé : rien à faire.
            return Box::pin(async { Ok(()) });
        }
        let donnees = self.donnees.clone();
        let chemins = self.chemins();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || hyperframes::installer(&donnees, &chemins))
                .await
                .map_err(|e| format!("l'installation de HyperFrames s'est arrêtée ({e})"))?
                .map_err(|e| e.to_string())
        })
    }

    fn commande(&self) -> Result<CommandeHyperframes, String> {
        hyperframes::commande(self.base(), &self.chemins()).map_err(|e| e.to_string())
    }

    fn dossier_lecteur(&self) -> Option<PathBuf> {
        hyperframes::dossier_lecteur(self.base())
    }

    fn dossier_gsap(&self) -> Option<PathBuf> {
        hyperframes::dossier_gsap(self.base())
    }
}

/// Complète Node et npm de la détection de l'agent avec ceux du pack d'exécution, et dit si Node peut
/// être installé à la demande (pack disponible pour cet ordinateur, pas encore téléchargé).
pub fn completer_outils(
    outils: &champ_core::agents::Outils,
    fournisseur: &dyn Fournisseur,
) -> (champ_core::agents::Outils, bool) {
    let chemins = fournisseur.chemins();
    let complet = champ_core::agents::Outils {
        node: outils.node.clone().or(chemins.node),
        npm: outils.npm.clone().or(chemins.npm),
    };
    let installable = matches!(fournisseur.etat_pack().node, EtatComposant::Absent { .. });
    (complet, installable)
}

// ---------------------------------------------------------------------------------------------------
// Faux fournisseur, pour les tests (de la crate et de `tests/`) : aucun réseau, aucun processus.
// ---------------------------------------------------------------------------------------------------

struct Inner {
    etat: Mutex<EtatPack>,
    chemins: Mutex<Chemins>,
    hyperframes: AtomicBool,
    commande: Mutex<Option<CommandeHyperframes>>,
    lecteur: Mutex<Option<PathBuf>>,
    gsap: Mutex<Option<PathBuf>>,
    installations: Mutex<Vec<String>>,
    echec: Mutex<Option<String>>,
}

/// Faux fournisseur : un pack « prêt » ou à installer d'un clic, sans réseau. Les installations sont
/// notées dans [`FauxFournisseur::installations`]. Les copies partagent le même état.
#[derive(Clone)]
pub struct FauxFournisseur {
    inner: Arc<Inner>,
}

fn installe(version: &str) -> EtatComposant {
    EtatComposant::Installe {
        version: version.into(),
    }
}

fn absent() -> EtatComposant {
    EtatComposant::Absent {
        version: "0".into(),
        taille: 100,
    }
}

impl FauxFournisseur {
    /// Rien n'est installé : chaque composant et HyperFrames s'installent à la demande, sans réseau.
    pub fn vide() -> Self {
        Self {
            inner: Arc::new(Inner {
                etat: Mutex::new(EtatPack {
                    plateforme: Some("test".into()),
                    node: absent(),
                    ffmpeg: absent(),
                    chrome: absent(),
                }),
                chemins: Mutex::new(Chemins::default()),
                hyperframes: AtomicBool::new(false),
                commande: Mutex::new(None),
                lecteur: Mutex::new(None),
                gsap: Mutex::new(None),
                installations: Mutex::new(Vec::new()),
                echec: Mutex::new(None),
            }),
        }
    }

    /// Ce que HyperFrames offrira une fois « installé » : la commande, le lecteur et GSAP.
    pub fn avec_hyperframes(
        self,
        commande: CommandeHyperframes,
        lecteur: &Path,
        gsap: &Path,
    ) -> Self {
        *self.inner.commande.lock().unwrap() = Some(commande);
        *self.inner.lecteur.lock().unwrap() = Some(lecteur.to_owned());
        *self.inner.gsap.lock().unwrap() = Some(gsap.to_owned());
        self
    }

    /// Tout est déjà installé (pack et HyperFrames).
    pub fn pret(commande: CommandeHyperframes, lecteur: &Path, gsap: &Path) -> Self {
        let f = Self::vide().avec_hyperframes(commande, lecteur, gsap);
        *f.inner.etat.lock().unwrap() = EtatPack {
            plateforme: Some("test".into()),
            node: installe("1"),
            ffmpeg: installe("1"),
            chrome: installe("1"),
        };
        *f.inner.chemins.lock().unwrap() = Chemins {
            node: Some(PathBuf::from("node")),
            npm: Some(PathBuf::from("npm")),
            ffmpeg: Some(PathBuf::from("ffmpeg")),
            ffprobe: Some(PathBuf::from("ffprobe")),
            chrome: Some(PathBuf::from("chrome")),
        };
        f.inner.hyperframes.store(true, Ordering::SeqCst);
        f
    }

    /// Les installations faites, dans l'ordre : `node`, `ffmpeg`, `chrome`, `hyperframes`.
    pub fn installations(&self) -> Vec<String> {
        self.inner.installations.lock().unwrap().clone()
    }

    /// Fait échouer l'installation de ce composant (`node`, `ffmpeg`, `chrome`, `hyperframes`).
    pub fn faire_echouer(&self, composant: &str) {
        *self.inner.echec.lock().unwrap() = Some(composant.to_owned());
    }
}

impl Inner {
    fn doit_echouer(&self, composant: &str) -> bool {
        self.echec.lock().unwrap().as_deref() == Some(composant)
    }

    fn noter(&self, composant: Composant) {
        self.installations
            .lock()
            .unwrap()
            .push(composant.dossier().to_owned());
        let mut etat = self.etat.lock().unwrap();
        let mut ch = self.chemins.lock().unwrap();
        match composant {
            Composant::Node => {
                etat.node = installe("1");
                ch.node = Some(PathBuf::from("node"));
                ch.npm = Some(PathBuf::from("npm"));
            }
            Composant::Ffmpeg => {
                etat.ffmpeg = installe("1");
                ch.ffmpeg = Some(PathBuf::from("ffmpeg"));
                ch.ffprobe = Some(PathBuf::from("ffprobe"));
            }
            Composant::Chrome => {
                etat.chrome = installe("1");
                ch.chrome = Some(PathBuf::from("chrome"));
            }
        }
    }
}

impl Fournisseur for FauxFournisseur {
    fn etat_pack(&self) -> EtatPack {
        self.inner.etat.lock().unwrap().clone()
    }

    fn chemins(&self) -> Chemins {
        self.inner.chemins.lock().unwrap().clone()
    }

    fn installer_pack(
        &self,
        composant: Composant,
        rapport: RapportPack,
        annulation: Annulation,
    ) -> Operation {
        let inner = self.inner.clone();
        Box::pin(async move {
            if inner.doit_echouer(composant.dossier()) {
                return Err(format!(
                    "Le téléchargement de {} a échoué : faux.",
                    composant.nom()
                ));
            }
            for (etape, recus) in [
                (EtapePack::Telechargement, 50),
                (EtapePack::Telechargement, 100),
                (EtapePack::Verification, 100),
                (EtapePack::Extraction, 100),
            ] {
                if annulation.est_annulee() {
                    return Err("Le téléchargement a été annulé.".into());
                }
                rapport(Progression {
                    composant,
                    etape,
                    octets_recus: recus,
                    octets_total: 100,
                });
            }
            inner.noter(composant);
            rapport(Progression {
                composant,
                etape: EtapePack::Termine,
                octets_recus: 100,
                octets_total: 100,
            });
            Ok(())
        })
    }

    fn hyperframes_installe(&self) -> bool {
        self.inner.hyperframes.load(Ordering::SeqCst)
    }

    fn installer_hyperframes(&self) -> Operation {
        let inner = self.inner.clone();
        Box::pin(async move {
            if inner.doit_echouer("hyperframes") {
                return Err("L'installation de HyperFrames a échoué : faux.".into());
            }
            inner
                .installations
                .lock()
                .unwrap()
                .push("hyperframes".into());
            inner.hyperframes.store(true, Ordering::SeqCst);
            Ok(())
        })
    }

    fn commande(&self) -> Result<CommandeHyperframes, String> {
        if !self.hyperframes_installe() {
            return Err("HyperFrames n'est pas encore installé.".into());
        }
        self.inner
            .commande
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "faux HyperFrames non configuré".to_string())
    }

    fn dossier_lecteur(&self) -> Option<PathBuf> {
        self.hyperframes_installe()
            .then(|| self.inner.lecteur.lock().unwrap().clone())
            .flatten()
    }

    fn dossier_gsap(&self) -> Option<PathBuf> {
        self.hyperframes_installe()
            .then(|| self.inner.gsap.lock().unwrap().clone())
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use champ_core::agents::Outils;

    /// Une arborescence HyperFrames minimale (CLI et lecteur) sous `<racine>/hyperframes-<version>/`.
    fn poser_hyperframes(racine: &Path) {
        let modules = racine
            .join(format!("hyperframes-{}", hyperframes::VERSION_HYPERFRAMES))
            .join("node_modules");
        for fichier in [
            "hyperframes/bin/hyperframes.mjs",
            "@hyperframes/player/dist/hyperframes-player.global.js",
        ] {
            let chemin = modules.join(fichier);
            std::fs::create_dir_all(chemin.parent().unwrap()).unwrap();
            std::fs::write(chemin, "").unwrap();
        }
    }

    #[test]
    fn hyperframes_embarque_present_est_utilise_sans_installation() {
        let t = tempfile::tempdir().unwrap();
        let donnees = t.path().join("donnees");
        let embarques = t.path().join("embarques");
        poser_hyperframes(&embarques);
        let r = Reel::nouveau(donnees.clone()).avec_embarques(Some(embarques.clone()));
        assert!(r.hyperframes_installe());
        assert!(r.dossier_lecteur().unwrap().starts_with(&embarques));
        assert!(r.dossier_gsap().is_none() || r.dossier_gsap().unwrap().starts_with(&embarques));
        // « Installer » ne fait rien et ne crée rien dans les données.
        tauri::async_runtime::block_on(r.installer_hyperframes()).unwrap();
        assert!(!donnees.exists());
    }

    #[test]
    fn hyperframes_embarque_absent_utilise_le_dossier_de_donnees() {
        let t = tempfile::tempdir().unwrap();
        let donnees = t.path().join("donnees");
        let embarques = t.path().join("embarques");
        // Ressources non préparées : seul un `.gitkeep`.
        std::fs::create_dir_all(&embarques).unwrap();
        std::fs::write(embarques.join(".gitkeep"), "").unwrap();
        let r = Reel::nouveau(donnees.clone()).avec_embarques(Some(embarques));
        assert!(!r.hyperframes_installe());
        assert!(r.dossier_lecteur().is_none());
        // Installé dans les données (ancien comportement) : il est utilisé.
        poser_hyperframes(&donnees);
        assert!(r.hyperframes_installe());
        assert!(r.dossier_lecteur().unwrap().starts_with(&donnees));
        // Sans ressources du tout : pareil.
        let r = Reel::nouveau(donnees.clone());
        assert!(r.hyperframes_installe());
    }

    #[test]
    fn les_outils_de_l_agent_sont_completes_par_le_pack() {
        let f = FauxFournisseur::vide();
        // Rien d'installé : Node est installable à la demande.
        let (o, installable) = completer_outils(&Outils::default(), &f);
        assert_eq!(o, Outils::default());
        assert!(installable);
        // Après installation, le Node du pack sert à l'agent.
        tauri::async_runtime::block_on(f.installer_pack(
            Composant::Node,
            Box::new(|_| {}),
            Annulation::new(),
        ))
        .unwrap();
        let (o, installable) = completer_outils(&Outils::default(), &f);
        assert_eq!(o.node, Some(PathBuf::from("node")));
        assert_eq!(o.npm, Some(PathBuf::from("npm")));
        assert!(!installable);
        // Le Node de l'ordinateur reste prioritaire.
        let chez_moi = Outils {
            node: Some(PathBuf::from("/usr/bin/node")),
            npm: None,
        };
        let (o, _) = completer_outils(&chez_moi, &f);
        assert_eq!(o.node, Some(PathBuf::from("/usr/bin/node")));
        assert_eq!(o.npm, Some(PathBuf::from("npm")));
    }
}
