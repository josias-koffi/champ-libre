//! Tests du pack d'exécution, sans réseau : un petit serveur HTTP local sert de fausses archives.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::manifeste::{
    ArchiveManifeste, ComposantManifeste, FormatArchive, Manifeste, PlateformeManifeste,
};
use super::*;

// ---------------------------------------------------------------------------------------------
// Serveur HTTP de test

#[derive(Default)]
struct Serveur {
    /// Combien de réponses seront coupées à mi-fichier avant de servir normalement (`usize::MAX` : toujours).
    coupures: AtomicUsize,
    /// En-têtes `Range` reçus.
    ranges: Mutex<Vec<String>>,
    requetes: AtomicUsize,
}

fn lancer_serveur(fichiers: BTreeMap<String, Vec<u8>>, serveur: Arc<Serveur>) -> String {
    let ecoute = TcpListener::bind("127.0.0.1:0").unwrap();
    let adresse = ecoute.local_addr().unwrap();
    thread::spawn(move || {
        for flux in ecoute.incoming() {
            let Ok(mut flux) = flux else { continue };
            let fichiers = fichiers.clone();
            let serveur = serveur.clone();
            thread::spawn(move || {
                let mut lecteur = BufReader::new(flux.try_clone().unwrap());
                let mut ligne = String::new();
                lecteur.read_line(&mut ligne).unwrap();
                let chemin = ligne.split_whitespace().nth(1).unwrap_or("/").to_owned();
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
                let Some(corps) = fichiers.get(&chemin) else {
                    let _ = flux.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    return;
                };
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
                let coupe = {
                    let restantes = serveur.coupures.load(Ordering::SeqCst);
                    if restantes > 0 {
                        if restantes != usize::MAX {
                            serveur.coupures.fetch_sub(1, Ordering::SeqCst);
                        }
                        true
                    } else {
                        false
                    }
                };
                if coupe {
                    // On n'envoie que la moitié, puis on ferme brutalement.
                    let _ = flux.write_all(&utile[..utile.len() / 2]);
                    let _ = flux.flush();
                } else {
                    let _ = flux.write_all(utile);
                }
            });
        }
    });
    format!("http://127.0.0.1:{}", adresse.port())
}

// ---------------------------------------------------------------------------------------------
// Fabrication d'archives

/// Contenu type : `racine/bin/outil` exécutable, `racine/LICENSE`, `racine/bin/lien` (lien vers `../LICENSE`),
/// et un fichier aléatoire pour faire du volume.
fn contenu_test(volume: usize) -> Vec<(&'static str, Vec<u8>, u32)> {
    let mut bruit = Vec::with_capacity(volume);
    let mut x: u32 = 12345;
    for _ in 0..volume {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        bruit.push((x >> 24) as u8);
    }
    vec![
        ("racine/bin/outil", b"#!/bin/sh\necho ok\n".to_vec(), 0o755),
        ("racine/LICENSE", b"licence".to_vec(), 0o644),
        ("racine/donnees.bin", bruit, 0o644),
    ]
}

fn tar_brut(volume: usize, avec_lien: bool, mauvais_nom: Option<&str>) -> Vec<u8> {
    let mut b = tar::Builder::new(Vec::new());
    for (nom, donnees, mode) in contenu_test(volume) {
        let mut h = tar::Header::new_gnu();
        h.set_size(donnees.len() as u64);
        h.set_mode(mode);
        h.set_cksum();
        b.append_data(&mut h, nom, donnees.as_slice()).unwrap();
    }
    if avec_lien {
        let mut h = tar::Header::new_gnu();
        h.set_entry_type(tar::EntryType::Symlink);
        h.set_size(0);
        h.set_mode(0o777);
        b.append_link(&mut h, "racine/bin/lien", "../LICENSE")
            .unwrap();
    }
    if let Some(nom) = mauvais_nom {
        // `set_path` refuse « .. » : on écrit le nom à la main dans l'en-tête.
        let mut h = tar::Header::new_gnu();
        h.set_size(3);
        h.set_mode(0o644);
        h.as_old_mut().name[..nom.len()].copy_from_slice(nom.as_bytes());
        h.set_cksum();
        b.append(&h, &b"mal"[..]).unwrap();
    }
    b.into_inner().unwrap()
}

fn tar_gz(volume: usize, avec_lien: bool, mauvais_nom: Option<&str>) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    e.write_all(&tar_brut(volume, avec_lien, mauvais_nom))
        .unwrap();
    e.finish().unwrap()
}

fn tar_xz(volume: usize) -> Vec<u8> {
    let mut w =
        lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1)).unwrap();
    w.write_all(&tar_brut(volume, true, None)).unwrap();
    w.finish().unwrap()
}

fn zip_test(volume: usize, mauvais_nom: Option<&str>) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (nom, donnees, mode) in contenu_test(volume) {
        let o = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .unix_permissions(mode);
        z.start_file(nom, o).unwrap();
        z.write_all(&donnees).unwrap();
    }
    if let Some(nom) = mauvais_nom {
        let o = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        z.start_file(nom, o).unwrap();
        z.write_all(b"mal").unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn sha(octets: &[u8]) -> String {
    Sha256::digest(octets)
        .iter()
        .map(|o| format!("{o:02x}"))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Aides

const PLAT: &str = "linux-x64";

fn manifeste_pour(
    version: &str,
    base: &str,
    chemin: &str,
    octets: &[u8],
    format: FormatArchive,
) -> Manifeste {
    let archive = ArchiveManifeste {
        url: format!("{base}{chemin}"),
        miroirs: vec![],
        sha256: sha(octets),
        format,
        taille: octets.len() as u64,
        racine: Some("racine".into()),
        executables: BTreeMap::from([("node".to_owned(), "bin/outil".to_owned())]),
    };
    let composant = |v: &str, a: Vec<ArchiveManifeste>| ComposantManifeste {
        version: v.to_owned(),
        licence: "test".into(),
        source: "test".into(),
        plateformes: BTreeMap::from([(
            PLAT.to_owned(),
            PlateformeManifeste {
                indisponible: None,
                archives: a,
            },
        )]),
    };
    Manifeste {
        node: composant(version, vec![archive]),
        ffmpeg: composant("1", vec![]),
        chrome: composant("1", vec![]),
    }
}

fn reglages() -> Reglages {
    Reglages {
        essais: 3,
        pause: Duration::from_millis(10),
        delai_connexion: Duration::from_secs(5),
        delai_lecture: Duration::from_secs(5),
    }
}

fn installer_test(
    m: &Manifeste,
    donnees: &Path,
    annulation: &Annulation,
    journal: &Mutex<Vec<Progression>>,
) -> Result<(), ErreurPack> {
    installer_avec(
        m,
        Some(PLAT),
        Composant::Node,
        donnees,
        &reglages(),
        &|p| journal.lock().unwrap().push(p),
        annulation,
    )
}

fn simple(octets: Vec<u8>, format: FormatArchive) -> (Manifeste, Arc<Serveur>, tempfile::TempDir) {
    let serveur = Arc::new(Serveur::default());
    let base = lancer_serveur(
        BTreeMap::from([("/a".to_owned(), octets.clone())]),
        serveur.clone(),
    );
    (
        manifeste_pour("1.0.0", &base, "/a", &octets, format),
        serveur,
        tempfile::tempdir().unwrap(),
    )
}

fn pack_vide() -> Mutex<Vec<Progression>> {
    Mutex::new(Vec::new())
}

fn contenu_pack(donnees: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(donnees.join("pack"))
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

// ---------------------------------------------------------------------------------------------
// Tests

#[test]
fn installation_complete_tar_gz() {
    let (m, _s, d) = simple(tar_gz(300_000, true, None), FormatArchive::TarGz);
    let journal = pack_vide();
    installer_test(&m, d.path(), &Annulation::new(), &journal).unwrap();

    let dossier = d.path().join("pack/node-1.0.0");
    assert_eq!(fs::read(dossier.join("LICENSE")).unwrap(), b"licence");
    assert!(dossier.join("bin/outil").is_file());
    assert!(
        !dossier.join("racine").exists(),
        "la racine doit être retirée"
    );
    // Rien d'autre dans le pack : ni temporaire, ni archive.
    assert_eq!(contenu_pack(d.path()), [".telechargements", "node-1.0.0"]);
    assert_eq!(
        fs::read_dir(d.path().join("pack/.telechargements"))
            .unwrap()
            .count(),
        0
    );

    let j = journal.lock().unwrap();
    assert_eq!(j.first().map(|p| p.etape), Some(EtapePack::Telechargement));
    assert_eq!(j.last().map(|p| p.etape), Some(EtapePack::Termine));
    assert!(j.iter().any(|p| p.etape == EtapePack::Extraction));
    assert!(j
        .iter()
        .all(|p| p.composant == Composant::Node && p.octets_total > 0));
    // L'avancement ne recule jamais pendant le téléchargement.
    let recus: Vec<u64> = j
        .iter()
        .filter(|p| p.etape == EtapePack::Telechargement)
        .map(|p| p.octets_recus)
        .collect();
    assert!(recus.windows(2).all(|w| w[0] <= w[1]));
}

#[test]
fn installation_tar_xz_et_zip() {
    let (m, _s, d) = simple(tar_xz(200_000), FormatArchive::TarXz);
    installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap();
    assert_eq!(
        fs::read(d.path().join("pack/node-1.0.0/LICENSE")).unwrap(),
        b"licence"
    );

    let (m, _s, d) = simple(zip_test(200_000, None), FormatArchive::Zip);
    installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap();
    assert_eq!(
        fs::read(d.path().join("pack/node-1.0.0/LICENSE")).unwrap(),
        b"licence"
    );
}

#[cfg(unix)]
#[test]
fn droits_d_execution_et_liens_gardes() {
    use std::os::unix::fs::PermissionsExt;
    for (octets, format) in [
        (tar_gz(1000, true, None), FormatArchive::TarGz),
        (zip_test(1000, None), FormatArchive::Zip),
    ] {
        let (m, _s, d) = simple(octets, format);
        installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap();
        let dossier = d.path().join("pack/node-1.0.0");
        let mode = |p: &str| fs::metadata(dossier.join(p)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode("bin/outil") & 0o111, 0o111, "{format:?}");
        assert_eq!(mode("LICENSE") & 0o111, 0, "{format:?}");
        if format == FormatArchive::TarGz {
            assert_eq!(
                fs::read_link(dossier.join("bin/lien")).unwrap(),
                Path::new("../LICENSE")
            );
        }
    }
}

#[test]
fn empreinte_fausse_rien_d_installe() {
    let (mut m, _s, d) = simple(tar_gz(1000, false, None), FormatArchive::TarGz);
    m.node.plateformes.get_mut(PLAT).unwrap().archives[0].sha256 = "0".repeat(64);
    let err = installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap_err();
    assert!(matches!(err, ErreurPack::Empreinte { .. }), "{err}");
    assert!(err.to_string().contains("Node"));
    assert!(err.to_string().contains("corrompu"));
    assert_eq!(contenu_pack(d.path()), [".telechargements"]);
    assert_eq!(
        fs::read_dir(d.path().join("pack/.telechargements"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn reprise_apres_coupure() {
    let octets = tar_gz(600_000, false, None);
    let (m, s, d) = simple(octets, FormatArchive::TarGz);
    s.coupures.store(1, Ordering::SeqCst);
    installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap();
    assert!(d.path().join("pack/node-1.0.0/bin/outil").is_file());
    let ranges = s.ranges.lock().unwrap();
    assert_eq!(ranges.len(), 1, "une seule reprise attendue : {ranges:?}");
    assert!(s.requetes.load(Ordering::SeqCst) >= 2);
}

#[test]
fn coupures_sans_fin_gardent_le_partiel_puis_la_reprise_finit() {
    let octets = tar_gz(600_000, false, None);
    let (m, s, d) = simple(octets, FormatArchive::TarGz);
    s.coupures.store(usize::MAX, Ordering::SeqCst);
    let err = installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap_err();
    assert!(matches!(err, ErreurPack::Telechargement { .. }), "{err}");
    assert!(err
        .to_string()
        .starts_with("Le téléchargement de Node a échoué"));
    let partiels: Vec<_> = fs::read_dir(d.path().join("pack/.telechargements"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(partiels.len(), 1, "le partiel doit rester");
    assert!(partiels[0].metadata().unwrap().len() > 0);
    assert!(!d.path().join("pack/node-1.0.0").exists());

    // Plus tard, le réseau revient : on reprend le fichier partiel.
    s.coupures.store(0, Ordering::SeqCst);
    s.ranges.lock().unwrap().clear();
    installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap();
    assert!(!s.ranges.lock().unwrap().is_empty());
    assert!(d.path().join("pack/node-1.0.0/bin/outil").is_file());
}

#[test]
fn annulation_pendant_le_telechargement() {
    // Beaucoup de volume, pour avoir plusieurs rapports avant la fin.
    let (m, _s, d) = simple(tar_gz(4_000_000, false, None), FormatArchive::TarGz);
    let annulation = Annulation::new();
    let a2 = annulation.clone();
    let err = installer_avec(
        &m,
        Some(PLAT),
        Composant::Node,
        d.path(),
        &reglages(),
        &move |p| {
            if p.octets_recus > 0 {
                a2.annuler();
            }
        },
        &annulation,
    )
    .unwrap_err();
    assert!(matches!(err, ErreurPack::Annule { .. }), "{err}");
    assert!(err.to_string().contains("annulé"));
    assert!(!d.path().join("pack/node-1.0.0").exists());
    assert!(contenu_pack(d.path())
        .iter()
        .all(|n| n.starts_with(".telechargements")));
}

#[test]
fn zip_slip_refuse() {
    for (octets, format) in [
        (zip_test(100, Some("../evil.txt")), FormatArchive::Zip),
        (
            zip_test(100, Some("racine/../../evil.txt")),
            FormatArchive::Zip,
        ),
        (
            zip_test(100, Some("/tmp/evil-champ.txt")),
            FormatArchive::Zip,
        ),
        (
            tar_gz(100, false, Some("../evil.txt")),
            FormatArchive::TarGz,
        ),
        (
            tar_gz(100, false, Some("racine/../../evil.txt")),
            FormatArchive::TarGz,
        ),
    ] {
        let (m, _s, d) = simple(octets, format);
        let err = installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap_err();
        assert!(
            matches!(err, ErreurPack::CheminDangereux { .. }),
            "{format:?}: {err}"
        );
        assert!(err.to_string().contains("dangereux"));
        assert!(!d.path().join("evil.txt").exists());
        assert!(!d.path().join("pack/evil.txt").exists());
        assert!(!d.path().parent().unwrap().join("evil.txt").exists());
        assert!(!Path::new("/tmp/evil-champ.txt").exists());
        assert!(!d.path().join("pack/node-1.0.0").exists());
        assert!(
            contenu_pack(d.path())
                .iter()
                .all(|n| n.starts_with(".telechargements")),
            "{:?}",
            contenu_pack(d.path())
        );
    }
}

#[test]
fn exe_manquant_dans_l_archive_refuse() {
    let (mut m, _s, d) = simple(zip_test(100, None), FormatArchive::Zip);
    m.node.plateformes.get_mut(PLAT).unwrap().archives[0]
        .executables
        .insert("node".into(), "bin/absent".into());
    let err = installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap_err();
    assert!(matches!(err, ErreurPack::Installation { .. }), "{err}");
    assert_eq!(contenu_pack(d.path()), [".telechargements"]);
}

#[test]
fn nouvelle_version_remplace_l_ancienne() {
    let d = tempfile::tempdir().unwrap();
    let serveur = Arc::new(Serveur::default());
    let v1 = zip_test(100, None);
    let v2 = tar_gz(100, false, None);
    let base = lancer_serveur(
        BTreeMap::from([("/1".to_owned(), v1.clone()), ("/2".to_owned(), v2.clone())]),
        serveur,
    );
    let m1 = manifeste_pour("1.0.0", &base, "/1", &v1, FormatArchive::Zip);
    installer_test(&m1, d.path(), &Annulation::new(), &pack_vide()).unwrap();
    // Une installation abandonnée traîne, et un autre composant est présent : ils ne doivent pas bouger sauf l'abandonnée.
    fs::create_dir_all(d.path().join("pack/.installation-node-xyz")).unwrap();
    fs::create_dir_all(d.path().join("pack/ffmpeg-9.0.2")).unwrap();
    assert!(d.path().join("pack/node-1.0.0").exists());

    let m2 = manifeste_pour("2.0.0", &base, "/2", &v2, FormatArchive::TarGz);
    installer_test(&m2, d.path(), &Annulation::new(), &pack_vide()).unwrap();
    assert_eq!(
        contenu_pack(d.path()),
        [".telechargements", "ffmpeg-9.0.2", "node-2.0.0"]
    );

    // Si l'installation échoue, l'ancienne version reste.
    let mut m3 = manifeste_pour("3.0.0", &base, "/2", &v2, FormatArchive::TarGz);
    m3.node.plateformes.get_mut(PLAT).unwrap().archives[0].sha256 = "1".repeat(64);
    installer_test(&m3, d.path(), &Annulation::new(), &pack_vide()).unwrap_err();
    assert!(d.path().join("pack/node-2.0.0/bin/outil").is_file());
    assert!(!d.path().join("pack/node-3.0.0").exists());
}

#[test]
fn deja_installe_ne_retelecharge_pas() {
    let (m, s, d) = simple(zip_test(100, None), FormatArchive::Zip);
    installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap();
    let avant = s.requetes.load(Ordering::SeqCst);
    installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap();
    assert_eq!(s.requetes.load(Ordering::SeqCst), avant);
}

#[test]
fn http_404_est_une_erreur_claire() {
    let (mut m, _s, d) = simple(zip_test(100, None), FormatArchive::Zip);
    m.node.plateformes.get_mut(PLAT).unwrap().archives[0]
        .url
        .push_str("-inconnu");
    let err = installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap_err();
    assert!(err.to_string().contains("404"), "{err}");
}

#[test]
fn repli_sur_l_adresse_d_origine_quand_le_miroir_echoue() {
    let (mut m, s, d) = simple(tar_gz(1000, false, None), FormatArchive::TarGz);
    let a = &mut m.node.plateformes.get_mut(PLAT).unwrap().archives[0];
    a.miroirs = vec![a.url.replace("/a", "/miroir-absent")];
    installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap();
    // Un seul essai sur le miroir : un 404 ne se réessaie pas (miroir pas encore publié). Puis l'origine répond.
    assert_eq!(s.requetes.load(Ordering::SeqCst), 2);
    assert!(!contenu_pack(d.path()).is_empty());
}

#[test]
fn le_miroir_sert_d_abord_et_l_origine_n_est_pas_touchee() {
    let octets = tar_gz(1000, false, None);
    let miroir = Arc::new(Serveur::default());
    let origine = Arc::new(Serveur::default());
    let base_m = lancer_serveur(
        BTreeMap::from([("/m".to_owned(), octets.clone())]),
        miroir.clone(),
    );
    let base_o = lancer_serveur(
        BTreeMap::from([("/a".to_owned(), octets.clone())]),
        origine.clone(),
    );
    let mut m = manifeste_pour("1.0.0", &base_o, "/a", &octets, FormatArchive::TarGz);
    m.node.plateformes.get_mut(PLAT).unwrap().archives[0].miroirs = vec![format!("{base_m}/m")];
    let d = tempfile::tempdir().unwrap();
    installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap();
    assert_eq!(miroir.requetes.load(Ordering::SeqCst), 1);
    assert_eq!(origine.requetes.load(Ordering::SeqCst), 0);
}

#[test]
fn un_miroir_qui_sert_d_autres_octets_est_ecarte() {
    let octets = tar_gz(1000, false, None);
    let faux = tar_gz(1500, false, None);
    let miroir = Arc::new(Serveur::default());
    let base_m = lancer_serveur(BTreeMap::from([("/m".to_owned(), faux)]), miroir.clone());
    let (mut m, s, d) = simple(octets, FormatArchive::TarGz);
    m.node.plateformes.get_mut(PLAT).unwrap().archives[0].miroirs = vec![format!("{base_m}/m")];
    installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap();
    assert_eq!(miroir.requetes.load(Ordering::SeqCst), 1);
    assert_eq!(s.requetes.load(Ordering::SeqCst), 1);
}

#[test]
fn echec_quand_toutes_les_adresses_echouent() {
    let (mut m, _s, d) = simple(zip_test(100, None), FormatArchive::Zip);
    let a = &mut m.node.plateformes.get_mut(PLAT).unwrap().archives[0];
    a.miroirs = vec![a.url.replace("/a", "/m1"), a.url.replace("/a", "/m2")];
    a.url.push_str("-inconnu");
    let err = installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap_err();
    assert!(matches!(err, ErreurPack::Telechargement { .. }), "{err}");
    assert!(err.to_string().contains("404"), "{err}");
    assert_eq!(contenu_pack(d.path()), [".telechargements"]);
}

#[test]
fn l_empreinte_est_verifiee_meme_si_toutes_les_adresses_servent_le_meme_faux_fichier() {
    let (mut m, s, d) = simple(tar_gz(1000, false, None), FormatArchive::TarGz);
    let a = &mut m.node.plateformes.get_mut(PLAT).unwrap().archives[0];
    a.sha256 = "0".repeat(64);
    a.miroirs = vec![a.url.clone()];
    let err = installer_test(&m, d.path(), &Annulation::new(), &pack_vide()).unwrap_err();
    assert!(matches!(err, ErreurPack::Empreinte { .. }), "{err}");
    assert_eq!(s.requetes.load(Ordering::SeqCst), 2);
    assert_eq!(contenu_pack(d.path()), [".telechargements"]);
}

#[test]
fn plateforme_non_disponible() {
    let (m, _s, d) = simple(zip_test(100, None), FormatArchive::Zip);
    for plateforme in [None, Some("linux-arm64")] {
        let err = installer_avec(
            &m,
            plateforme,
            Composant::Node,
            d.path(),
            &reglages(),
            &|_| {},
            &Annulation::new(),
        )
        .unwrap_err();
        assert!(matches!(err, ErreurPack::NonDisponible { .. }));
        assert!(err.to_string().contains("pas disponible"));
        // Pas de dossier créé.
        assert!(!d.path().join("pack").exists());
    }
    // Une plateforme marquée « indisponible » dans le manifeste l'est aussi.
    let mut m2 = m.clone();
    m2.node.plateformes.get_mut(PLAT).unwrap().indisponible = Some("absent".into());
    assert!(matches!(
        installer_test(&m2, d.path(), &Annulation::new(), &pack_vide()),
        Err(ErreurPack::NonDisponible { .. })
    ));
    let sys = RechercheSysteme::default();
    let etat = etat_avec(&m2, Some(PLAT), d.path(), &sys);
    assert!(matches!(etat.node, EtatComposant::NonDisponible { .. }));
    let etat = etat_avec(&m, Some("linux-arm64"), d.path(), &sys);
    assert!(matches!(etat.node, EtatComposant::NonDisponible { .. }));
    assert_eq!(etat_avec(&m, None, d.path(), &sys).plateforme, None);
}

#[cfg(unix)]
fn faux_binaire(dossier: &Path, nom: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(dossier).unwrap();
    let p = dossier.join(nom);
    fs::write(&p, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    p
}

#[cfg(unix)]
#[test]
fn chemins_et_etat_pack_puis_systeme() {
    let d = tempfile::tempdir().unwrap();
    let bin = d.path().join("systeme");
    let sys_node = faux_binaire(&bin, "node");
    let sys_ffmpeg = faux_binaire(&bin, "ffmpeg");
    let sys_chrome = faux_binaire(&bin, "chromium");
    let systeme = RechercheSysteme {
        path: vec![bin.clone()],
        ..Default::default()
    };
    let donnees = d.path().join("donnees");
    let (m, _s, _) = simple(zip_test(100, None), FormatArchive::Zip);

    // Rien d'installé : repli sur le système, sauf npm et ffprobe introuvables.
    let c = chemins_avec(&m, Some(PLAT), &donnees, &systeme);
    assert_eq!(c.node, Some(sys_node.clone()));
    assert_eq!(c.ffmpeg, Some(sys_ffmpeg.clone()));
    assert_eq!(c.chrome, Some(sys_chrome.clone()));
    assert_eq!((c.npm, c.ffprobe), (None, None));
    let e = etat_avec(&m, Some(PLAT), &donnees, &systeme);
    assert!(
        matches!(&e.node, EtatComposant::ReplieSysteme { chemin } if chemin == &sys_node.to_string_lossy())
    );
    // Aucun faux ffmpeg dans la définition de test : « absent » n'apparaît que sans repli.
    let e_vide = etat_avec(&m, Some(PLAT), &donnees, &RechercheSysteme::default());
    assert!(matches!(e_vide.node, EtatComposant::Absent { ref version, .. } if version == "1.0.0"));

    // Installé : le pack passe avant le système.
    installer_test(&m, &donnees, &Annulation::new(), &pack_vide()).unwrap();
    let c = chemins_avec(&m, Some(PLAT), &donnees, &systeme);
    assert_eq!(c.node, Some(donnees.join("pack/node-1.0.0/bin/outil")));
    assert_eq!(c.ffmpeg, Some(sys_ffmpeg));
    let e = etat_avec(&m, Some(PLAT), &donnees, &systeme);
    assert_eq!(
        e.node,
        EtatComposant::Installe {
            version: "1.0.0".into()
        }
    );

    // Un pack amputé d'un exécutable n'est pas « installé ».
    fs::remove_file(donnees.join("pack/node-1.0.0/bin/outil")).unwrap();
    let c = chemins_avec(&m, Some(PLAT), &donnees, &systeme);
    assert_eq!(c.node, Some(sys_node));
}

#[test]
fn types_serialises_en_snake_case() {
    let e = EtatComposant::Absent {
        version: "1".into(),
        taille: 5,
    };
    assert_eq!(
        serde_json::to_string(&e).unwrap(),
        r#"{"etat":"absent","version":"1","taille":5}"#
    );
    let e = EtatComposant::ReplieSysteme {
        chemin: "/x".into(),
    };
    assert_eq!(
        serde_json::to_string(&e).unwrap(),
        r#"{"etat":"replie_systeme","chemin":"/x"}"#
    );
    assert_eq!(
        serde_json::to_string(&Composant::Ffmpeg).unwrap(),
        "\"ffmpeg\""
    );
    assert_eq!(
        serde_json::to_string(&EtapePack::Telechargement).unwrap(),
        "\"telechargement\""
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn installer_asynchrone_refuse_une_plateforme_non_geree_sans_reseau() {
    // `installer` passe par le vrai manifeste : sur la plateforme courante il ne doit rien faire
    // d'autre ici que d'être appelable ; on ne le lance que si la plateforme n'est pas gérée.
    if plateforme_courante().is_none() {
        let d = tempfile::tempdir().unwrap();
        let err = installer(Composant::Node, d.path(), |_| {}, Annulation::new())
            .await
            .unwrap_err();
        assert!(matches!(err, ErreurPack::NonDisponible { .. }));
    }
}

/// Vrai téléchargement de Node (≈ 30 à 55 Mo) : `cargo test -p champ-render -- --ignored`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "télécharge Node depuis nodejs.org"]
async fn vrai_telechargement_de_node() {
    let d = tempfile::tempdir().unwrap();
    let dernier = Arc::new(Mutex::new(None));
    let d2 = dernier.clone();
    installer(
        Composant::Node,
        d.path(),
        move |p| *d2.lock().unwrap() = Some(p),
        Annulation::new(),
    )
    .await
    .unwrap();
    let c = chemins(d.path(), &RechercheSysteme::default());
    let node = c.node.expect("node installé");
    assert!(node.starts_with(d.path()));
    let sortie = std::process::Command::new(&node)
        .arg("--version")
        .output()
        .unwrap();
    let version = String::from_utf8_lossy(&sortie.stdout).trim().to_owned();
    assert_eq!(version, format!("v{}", manifeste().node.version));
    assert_eq!(
        dernier.lock().unwrap().as_ref().unwrap().etape,
        EtapePack::Termine
    );
    assert!(c.npm.is_some());
}

#[test]
fn le_manifeste_embarque_fige_node_24() {
    assert!(manifeste().node.version.starts_with("24."));
}
