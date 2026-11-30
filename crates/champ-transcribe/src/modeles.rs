//! Catalogue des modèles whisper.cpp et téléchargement au premier usage (reprise, empreinte, annulation).
//!
//! Les tailles et empreintes SHA-256 viennent des pointeurs LFS de Hugging Face
//! (`https://huggingface.co/api/models/ggerganov/whisper.cpp/tree/main`, champ `lfs.oid`, relevés le 30/11/2026).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Un modèle du catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Modele {
    /// Très petit : réservé aux tests et à la CI.
    #[serde(rename = "tiny")]
    Tiny,
    /// Le modèle par défaut (182 Mo environ).
    #[serde(rename = "small-q5_1")]
    SmallQ51,
    /// Plus juste, mais plus lent que la durée de la vidéo sur une petite machine (514 Mo environ).
    #[serde(rename = "medium-q5_0")]
    MediumQ50,
}

/// Fiche d'un modèle : où le télécharger et comment le vérifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InfoModele {
    pub modele: Modele,
    /// Nom court, celui de `ggml-<nom>.bin`.
    pub nom: &'static str,
    pub url: &'static str,
    /// Taille en octets.
    pub taille: u64,
    /// Empreinte SHA-256 en hexadécimal minuscule.
    pub sha256: &'static str,
}

/// Les modèles connus, dans l'ordre : défaut, option, test.
pub const CATALOGUE: [InfoModele; 3] = [
    InfoModele {
        modele: Modele::SmallQ51,
        nom: "small-q5_1",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin",
        taille: 190_085_487,
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
    },
    InfoModele {
        modele: Modele::MediumQ50,
        nom: "medium-q5_0",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-medium-q5_0.bin",
        taille: 539_212_467,
        sha256: "19fea4b380c3a618ec4723c3eef2eb785ffba0d0538cf43f8f235e7b3b34220f",
    },
    InfoModele {
        modele: Modele::Tiny,
        nom: "tiny",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin",
        taille: 77_691_713,
        sha256: "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21",
    },
];

impl Modele {
    /// Le modèle proposé par défaut.
    pub const DEFAUT: Modele = Modele::SmallQ51;

    pub fn info(self) -> &'static InfoModele {
        CATALOGUE
            .iter()
            .find(|i| i.modele == self)
            .expect("tout modèle est dans le catalogue")
    }

    pub fn nom(self) -> &'static str {
        self.info().nom
    }

    /// Retrouve un modèle par son nom court (`small-q5_1`…).
    pub fn depuis_nom(nom: &str) -> Option<Modele> {
        CATALOGUE.iter().find(|i| i.nom == nom).map(|i| i.modele)
    }
}

impl Default for Modele {
    fn default() -> Self {
        Self::DEFAUT
    }
}

/// Ce qui peut faire échouer un téléchargement. Les messages s'affichent tels quels à la personne.
#[derive(Debug, thiserror::Error)]
pub enum ErreurModele {
    #[error("Le téléchargement du modèle a échoué : {0}")]
    Reseau(String),
    #[error(
        "Le modèle téléchargé est corrompu (empreinte SHA-256 différente). Il a été supprimé : réessayez."
    )]
    Empreinte,
    #[error("Le téléchargement du modèle a été annulé.")]
    Annule,
    #[error("{chemin} : {source}")]
    Io { chemin: PathBuf, source: io::Error },
}

/// Dossier des modèles, dans le dossier de données de l'app.
pub fn dossier_modeles(donnees: &Path) -> PathBuf {
    donnees.join("modeles")
}

/// Chemin du fichier d'un modèle (qu'il soit installé ou non).
pub fn chemin_modele(donnees: &Path, modele: Modele) -> PathBuf {
    dossier_modeles(donnees).join(format!("ggml-{}.bin", modele.nom()))
}

/// Vrai si le fichier du modèle est là, à la bonne taille. L'empreinte a été vérifiée au téléchargement.
pub fn est_installe(donnees: &Path, modele: Modele) -> bool {
    fs::metadata(chemin_modele(donnees, modele))
        .map(|m| m.is_file() && m.len() == modele.info().taille)
        .unwrap_or(false)
}

/// Délais et essais ; les tests les raccourcissent.
#[derive(Debug, Clone)]
pub(crate) struct Reglages {
    pub essais: u32,
    pub pause: Duration,
    pub delai_connexion: Duration,
    /// Délai maximal sans recevoir un seul octet.
    pub delai_lecture: Duration,
}

impl Default for Reglages {
    fn default() -> Self {
        Self {
            essais: 4,
            pause: Duration::from_secs(2),
            delai_connexion: Duration::from_secs(20),
            delai_lecture: Duration::from_secs(30),
        }
    }
}

/// Télécharge le modèle dans `<donnees>/modeles/` et rend son chemin. S'il est déjà installé, ne fait rien.
///
/// - `progression(octets_recus, octets_total)` est appelé régulièrement ;
/// - le fichier `.partiel` est conservé en cas de coupure ou d'annulation, et repris (en-tête `Range`) ;
/// - l'empreinte SHA-256 est vérifiée avant le renommage final ; si elle est fausse, le fichier est supprimé.
pub fn telecharger(
    donnees: &Path,
    modele: Modele,
    progression: &(dyn Fn(u64, u64) + Send + Sync),
    annulation: &AtomicBool,
) -> Result<PathBuf, ErreurModele> {
    let info = modele.info();
    telecharger_depuis(
        info.url,
        info.taille,
        info.sha256,
        &chemin_modele(donnees, modele),
        &Reglages::default(),
        progression,
        annulation,
    )
}

pub(crate) fn telecharger_depuis(
    url: &str,
    taille: u64,
    sha256: &str,
    destination: &Path,
    reglages: &Reglages,
    progression: &(dyn Fn(u64, u64) + Send + Sync),
    annulation: &AtomicBool,
) -> Result<PathBuf, ErreurModele> {
    if fs::metadata(destination).is_ok_and(|m| m.is_file() && m.len() == taille) {
        progression(taille, taille);
        return Ok(destination.to_path_buf());
    }
    let io_err = |chemin: &Path| {
        let chemin = chemin.to_path_buf();
        move |source| ErreurModele::Io { chemin, source }
    };
    if let Some(dossier) = destination.parent() {
        fs::create_dir_all(dossier).map_err(io_err(dossier))?;
    }
    let mut nom_partiel = destination.as_os_str().to_owned();
    nom_partiel.push(".partiel");
    let partiel = PathBuf::from(nom_partiel);

    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(reglages.delai_connexion))
        .timeout_recv_response(Some(reglages.delai_lecture))
        .timeout_per_read(Some(reglages.delai_lecture))
        .max_redirects(10)
        // Les statuts 206 et 416 sont traités à la main.
        .http_status_as_error(false)
        .build()
        .new_agent();

    let mut derniere_erreur = String::from("aucune réponse");
    let mut essai = 0;
    while essai < reglages.essais {
        if annulation.load(Ordering::SeqCst) {
            return Err(ErreurModele::Annule);
        }
        let deja = fs::metadata(&partiel).map(|m| m.len()).unwrap_or(0);
        if deja > taille {
            let _ = fs::remove_file(&partiel);
            continue;
        }
        if deja < taille {
            essai += 1;
            match une_tentative(&agent, url, &partiel, deja, taille, progression, annulation) {
                Ok(()) => {}
                Err(ErreurModele::Reseau(e)) => {
                    derniere_erreur = e;
                    if essai < reglages.essais {
                        std::thread::sleep(reglages.pause);
                    }
                    continue;
                }
                Err(autre) => return Err(autre),
            }
        }
        // Fichier supposé complet : vérification, puis renommage.
        progression(taille, taille);
        let obtenue = sha256_fichier(&partiel).map_err(io_err(&partiel))?;
        if !obtenue.eq_ignore_ascii_case(sha256) {
            let _ = fs::remove_file(&partiel);
            return Err(ErreurModele::Empreinte);
        }
        fs::rename(&partiel, destination).map_err(io_err(destination))?;
        return Ok(destination.to_path_buf());
    }
    Err(ErreurModele::Reseau(derniere_erreur))
}

fn sha256_fichier(chemin: &Path) -> io::Result<String> {
    let mut f = File::open(chemin)?;
    let mut h = Sha256::new();
    let mut tampon = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut tampon)?;
        if n == 0 {
            break;
        }
        h.update(&tampon[..n]);
    }
    Ok(h.finalize().iter().map(|o| format!("{o:02x}")).collect())
}

/// Une requête (avec `Range` si `deja > 0`). `Ok` : le fichier a la taille attendue.
fn une_tentative(
    agent: &ureq::Agent,
    url: &str,
    partiel: &Path,
    deja: u64,
    taille: u64,
    progression: &(dyn Fn(u64, u64) + Send + Sync),
    annulation: &AtomicBool,
) -> Result<(), ErreurModele> {
    let echec = |e: &dyn std::fmt::Display| ErreurModele::Reseau(e.to_string());
    let mut requete = agent.get(url);
    if deja > 0 {
        requete = requete.header("Range", format!("bytes={deja}-"));
    }
    let mut reponse = requete.call().map_err(|e| echec(&e))?;
    let reprise = match reponse.status().as_u16() {
        200 => false,
        206 => {
            // Le serveur doit reprendre exactement là où on s'est arrêtés.
            let debut = reponse
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("bytes "))
                .and_then(|v| v.split(['-', '/']).next())
                .and_then(|v| v.parse::<u64>().ok());
            if debut != Some(deja) {
                let _ = fs::remove_file(partiel);
                return Err(echec(&"reprise refusée par le serveur"));
            }
            true
        }
        416 => {
            // Le fichier partiel ne correspond plus : on repart de zéro.
            let _ = fs::remove_file(partiel);
            return Err(echec(&"reprise impossible, nouveau départ"));
        }
        s => return Err(echec(&format!("le serveur a répondu {s}"))),
    };
    let mut fichier = if reprise {
        OpenOptions::new().append(true).open(partiel)
    } else {
        File::create(partiel)
    }
    .map_err(|e| echec(&e))?;
    let mut recus = if reprise { deja } else { 0 };
    let mut dernier_rapport = recus;
    let mut lecteur = reponse.body_mut().as_reader();
    let mut tampon = vec![0u8; 64 * 1024];
    loop {
        if annulation.load(Ordering::SeqCst) {
            return Err(ErreurModele::Annule);
        }
        let n = lecteur.read(&mut tampon).map_err(|e| echec(&e))?;
        if n == 0 {
            break;
        }
        fichier.write_all(&tampon[..n]).map_err(|e| echec(&e))?;
        recus += n as u64;
        if recus - dernier_rapport >= 256 * 1024 {
            dernier_rapport = recus;
            progression(recus, taille);
        }
    }
    fichier.flush().map_err(|e| echec(&e))?;
    if recus < taille {
        return Err(echec(&format!(
            "connexion coupée après {recus} octets sur {taille}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Serveur {
        /// Réponses à couper à mi-fichier avant de servir normalement.
        coupures: AtomicUsize,
        ranges: Mutex<Vec<String>>,
        requetes: AtomicUsize,
    }

    /// Sert `corps` sur `/modele.bin`, avec `Range` ; rend l'URL.
    fn lancer_serveur(corps: Vec<u8>, serveur: Arc<Serveur>) -> String {
        let ecoute = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = ecoute.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for flux in ecoute.incoming() {
                let Ok(mut flux) = flux else { continue };
                let corps = corps.clone();
                let serveur = serveur.clone();
                std::thread::spawn(move || {
                    let mut lecteur = BufReader::new(flux.try_clone().unwrap());
                    let mut ligne = String::new();
                    lecteur.read_line(&mut ligne).unwrap();
                    let mut range = None;
                    loop {
                        let mut h = String::new();
                        if lecteur.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                            break;
                        }
                        if let Some(v) = h.to_ascii_lowercase().strip_prefix("range: bytes=") {
                            range = Some(v.trim().trim_end_matches('-').parse::<usize>().unwrap());
                            serveur.ranges.lock().unwrap().push(h.trim().to_owned());
                        }
                    }
                    serveur.requetes.fetch_add(1, Ordering::SeqCst);
                    let debut = range.unwrap_or(0).min(corps.len());
                    let utile = &corps[debut..];
                    let entete = if range.is_some() {
                        format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
                            utile.len(), debut, corps.len() - 1, corps.len()
                        )
                    } else {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            utile.len()
                        )
                    };
                    let _ = flux.write_all(entete.as_bytes());
                    let restantes = serveur.coupures.load(Ordering::SeqCst);
                    let coupe = restantes > 0
                        && serveur
                            .coupures
                            .compare_exchange(
                                restantes,
                                restantes - 1,
                                Ordering::SeqCst,
                                Ordering::SeqCst,
                            )
                            .is_ok();
                    if coupe {
                        let _ = flux.write_all(&utile[..utile.len() / 2]);
                    } else {
                        let _ = flux.write_all(utile);
                    }
                    let _ = flux.flush();
                });
            }
        });
        format!("http://127.0.0.1:{port}/modele.bin")
    }

    fn contenu(n: usize) -> Vec<u8> {
        let mut x: u32 = 777;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                (x >> 24) as u8
            })
            .collect()
    }

    fn empreinte(o: &[u8]) -> String {
        Sha256::digest(o)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn vite() -> Reglages {
        Reglages {
            essais: 3,
            pause: Duration::from_millis(10),
            delai_connexion: Duration::from_secs(5),
            delai_lecture: Duration::from_secs(5),
        }
    }

    fn rien(_: u64, _: u64) {}

    #[test]
    fn catalogue_coherent() {
        for m in [Modele::Tiny, Modele::SmallQ51, Modele::MediumQ50] {
            let i = m.info();
            assert_eq!(i.modele, m);
            assert_eq!(
                i.url,
                format!(
                    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{}.bin",
                    i.nom
                )
            );
            assert_eq!(i.sha256.len(), 64);
            assert!(i.sha256.chars().all(|c| c.is_ascii_hexdigit()));
            assert_eq!(Modele::depuis_nom(i.nom), Some(m));
        }
        assert_eq!(Modele::default(), Modele::SmallQ51);
        assert_eq!(
            serde_json::to_string(&Modele::SmallQ51).unwrap(),
            "\"small-q5_1\""
        );
    }

    #[test]
    fn chemin_et_installation() {
        let d = tempfile::tempdir().unwrap();
        let c = chemin_modele(d.path(), Modele::Tiny);
        assert_eq!(c, d.path().join("modeles").join("ggml-tiny.bin"));
        assert!(!est_installe(d.path(), Modele::Tiny));
        fs::create_dir_all(c.parent().unwrap()).unwrap();
        fs::write(&c, b"trop court").unwrap();
        assert!(!est_installe(d.path(), Modele::Tiny));
    }

    #[test]
    fn telechargement_complet() {
        let corps = contenu(600_000);
        let serveur = Arc::new(Serveur::default());
        let url = lancer_serveur(corps.clone(), serveur.clone());
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("modeles").join("ggml-x.bin");
        let dernier = AtomicUsize::new(0);
        let p = telecharger_depuis(
            &url,
            corps.len() as u64,
            &empreinte(&corps),
            &dest,
            &vite(),
            &|recus, total| {
                assert_eq!(total, 600_000);
                dernier.store(recus as usize, Ordering::SeqCst);
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(p, dest);
        assert_eq!(fs::read(&dest).unwrap(), corps);
        assert_eq!(dernier.load(Ordering::SeqCst), 600_000);
        assert!(!d.path().join("modeles/ggml-x.bin.partiel").exists());

        // Déjà installé : aucune nouvelle requête.
        let avant = serveur.requetes.load(Ordering::SeqCst);
        telecharger_depuis(
            &url,
            corps.len() as u64,
            &empreinte(&corps),
            &dest,
            &vite(),
            &rien,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(serveur.requetes.load(Ordering::SeqCst), avant);
    }

    #[test]
    fn reprise_apres_coupure_et_depuis_un_partiel() {
        let corps = contenu(600_000);
        let serveur = Arc::new(Serveur::default());
        serveur.coupures.store(1, Ordering::SeqCst);
        let url = lancer_serveur(corps.clone(), serveur.clone());
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("ggml-x.bin");
        // Un partiel laissé par une session précédente.
        fs::write(d.path().join("ggml-x.bin.partiel"), &corps[..1000]).unwrap();
        telecharger_depuis(
            &url,
            corps.len() as u64,
            &empreinte(&corps),
            &dest,
            &vite(),
            &rien,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(fs::read(&dest).unwrap(), corps);
        let ranges = serveur.ranges.lock().unwrap();
        assert_eq!(ranges[0].to_ascii_lowercase(), "range: bytes=1000-");
        // La coupure a provoqué une seconde reprise, plus loin.
        assert_eq!(ranges.len(), 2);
        assert_ne!(ranges[1].to_ascii_lowercase(), "range: bytes=1000-");
    }

    #[test]
    fn empreinte_fausse_supprime_le_fichier() {
        let corps = contenu(50_000);
        let serveur = Arc::new(Serveur::default());
        let url = lancer_serveur(corps.clone(), serveur);
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("ggml-x.bin");
        let r = telecharger_depuis(
            &url,
            corps.len() as u64,
            &"0".repeat(64),
            &dest,
            &vite(),
            &rien,
            &AtomicBool::new(false),
        );
        assert!(matches!(r, Err(ErreurModele::Empreinte)), "{r:?}");
        assert!(!dest.exists());
        assert!(!d.path().join("ggml-x.bin.partiel").exists());
    }

    #[test]
    fn annulation_garde_le_partiel() {
        let corps = contenu(2_000_000);
        let serveur = Arc::new(Serveur::default());
        let url = lancer_serveur(corps.clone(), serveur);
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("ggml-x.bin");
        let annulation = AtomicBool::new(false);
        let r = telecharger_depuis(
            &url,
            corps.len() as u64,
            &empreinte(&corps),
            &dest,
            &vite(),
            // On annule dès le premier rapport de progression.
            &|_, _| annulation.store(true, Ordering::SeqCst),
            &annulation,
        );
        assert!(matches!(r, Err(ErreurModele::Annule)), "{r:?}");
        assert!(!dest.exists());
        assert!(d.path().join("ggml-x.bin.partiel").exists());

        // Déjà annulé avant le départ : aucune requête.
        let r = telecharger_depuis(
            "http://127.0.0.1:1/x",
            1,
            "",
            &d.path().join("autre.bin"),
            &vite(),
            &rien,
            &AtomicBool::new(true),
        );
        assert!(matches!(r, Err(ErreurModele::Annule)));
    }

    #[test]
    fn serveur_injoignable() {
        let d = tempfile::tempdir().unwrap();
        let r = telecharger_depuis(
            "http://127.0.0.1:1/x",
            10,
            &"0".repeat(64),
            &d.path().join("m.bin"),
            &vite(),
            &rien,
            &AtomicBool::new(false),
        );
        assert!(matches!(r, Err(ErreurModele::Reseau(_))), "{r:?}");
    }
}
