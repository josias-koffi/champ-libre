use super::*;
use std::fs;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

struct Rep {
    statut: u16,
    entetes: String,
    corps: Vec<u8>,
}

impl Rep {
    fn entete(&self, nom: &str) -> Option<String> {
        let nom = nom.to_ascii_lowercase();
        self.entetes.lines().find_map(|l| {
            let (n, v) = l.split_once(':')?;
            (n.to_ascii_lowercase() == nom).then(|| v.trim().to_owned())
        })
    }
}

async fn requete(s: &Serveur, methode: &str, chemin: &str, extra: &str) -> Rep {
    let mut c = TcpStream::connect(("127.0.0.1", s.port())).await.unwrap();
    let r = format!("{methode} {chemin} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n{extra}\r\n");
    c.write_all(r.as_bytes()).await.unwrap();
    let mut tout = Vec::new();
    c.read_to_end(&mut tout).await.unwrap();
    let coupe = tout.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let tete = String::from_utf8_lossy(&tout[..coupe]).into_owned();
    let (premiere, entetes) = tete.split_once("\r\n").unwrap_or((&tete, ""));
    Rep {
        statut: premiere.split(' ').nth(1).unwrap().parse().unwrap(),
        entetes: entetes.to_owned(),
        corps: tout[coupe + 4..].to_vec(),
    }
}

async fn get(s: &Serveur, chemin: &str) -> Rep {
    requete(s, "GET", chemin, "").await
}

fn url(s: &Serveur, reste: &str) -> String {
    format!("/{}/{}", s.jeton(), reste)
}

async fn avec_projet() -> (Serveur, tempfile::TempDir) {
    let t = tempfile::tempdir().unwrap();
    fs::write(t.path().join("a.txt"), "0123456789").unwrap();
    fs::write(t.path().join("page.html"), "<p>é</p>").unwrap();
    fs::create_dir_all(t.path().join(".champ")).unwrap();
    fs::write(t.path().join(".champ/discussion.jsonl"), "secret").unwrap();
    fs::write(t.path().join(".cache"), "x").unwrap();
    fs::create_dir_all(t.path().join("sans-index")).unwrap();
    fs::create_dir_all(t.path().join("avec-index")).unwrap();
    fs::write(t.path().join("avec-index/index.html"), "accueil").unwrap();
    fs::write(t.path().join("sans-index/f.txt"), "f").unwrap();
    let s = Serveur::demarrer().await.unwrap();
    s.monter("projet", t.path()).unwrap();
    (s, t)
}

#[tokio::test]
async fn jeton_et_base() {
    let s = Serveur::demarrer().await.unwrap();
    assert_eq!(s.jeton().len(), 64);
    assert!(s.jeton().bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(
        s.base(),
        format!("http://127.0.0.1:{}/{}", s.port(), s.jeton())
    );
    let autre = Serveur::demarrer().await.unwrap();
    assert_ne!(s.jeton(), autre.jeton());
}

#[tokio::test]
async fn monter_rend_url_et_valide() {
    let (s, t) = avec_projet().await;
    assert_eq!(
        s.monter("lecteur", t.path()).unwrap(),
        format!("{}/lecteur/", s.base())
    );
    assert!(matches!(
        s.monter("Mauvais", t.path()),
        Err(ErreurApercu::NomInvalide(_))
    ));
    assert!(matches!(
        s.monter("", t.path()),
        Err(ErreurApercu::NomInvalide(_))
    ));
    assert!(matches!(
        s.monter("a/b", t.path()),
        Err(ErreurApercu::NomInvalide(_))
    ));
    assert!(matches!(
        s.monter("x", &t.path().join("absent")),
        Err(ErreurApercu::DossierIntrouvable { .. })
    ));
    assert!(matches!(
        s.monter("x", &t.path().join("a.txt")),
        Err(ErreurApercu::PasUnDossier(_))
    ));
}

#[tokio::test]
async fn fichier_entier_et_entetes() {
    let (s, _t) = avec_projet().await;
    let r = get(&s, &url(&s, "projet/a.txt")).await;
    assert_eq!(r.statut, 200);
    assert_eq!(r.corps, b"0123456789");
    assert_eq!(r.entete("content-length").unwrap(), "10");
    assert_eq!(r.entete("accept-ranges").unwrap(), "bytes");
    assert_eq!(r.entete("cache-control").unwrap(), "no-store");
}

#[tokio::test]
async fn plages() {
    let (s, _t) = avec_projet().await;
    let u = url(&s, "projet/a.txt");
    for (r, attendu, cr) in [
        ("bytes=2-4", "234", "bytes 2-4/10"),
        ("bytes=7-", "789", "bytes 7-9/10"),
        ("bytes=-3", "789", "bytes 7-9/10"),
        ("bytes=5-999", "56789", "bytes 5-9/10"),
    ] {
        let rep = requete(&s, "GET", &u, &format!("Range: {r}\r\n")).await;
        assert_eq!(rep.statut, 206, "{r}");
        assert_eq!(rep.corps, attendu.as_bytes(), "{r}");
        assert_eq!(rep.entete("content-range").unwrap(), cr);
        assert_eq!(
            rep.entete("content-length").unwrap(),
            attendu.len().to_string()
        );
    }
    for r in [
        "bytes=10-",
        "bytes=20-30",
        "bytes=5-2",
        "bytes=-0",
        "octets=1-2",
        "bytes=a-b",
    ] {
        let rep = requete(&s, "GET", &u, &format!("Range: {r}\r\n")).await;
        assert_eq!(rep.statut, 416, "{r}");
        assert_eq!(rep.entete("content-range").unwrap(), "bytes */10");
    }
}

#[tokio::test]
async fn head_sans_corps() {
    let (s, _t) = avec_projet().await;
    let r = requete(&s, "HEAD", &url(&s, "projet/a.txt"), "").await;
    assert_eq!(r.statut, 200);
    assert!(r.corps.is_empty());
    assert_eq!(r.entete("content-length").unwrap(), "10");
    let r = requete(&s, "HEAD", &url(&s, "projet/a.txt"), "Range: bytes=0-1\r\n").await;
    assert_eq!(r.statut, 206);
    assert!(r.corps.is_empty());
}

#[tokio::test]
async fn autre_methode_405() {
    let (s, _t) = avec_projet().await;
    for m in ["POST", "PUT", "DELETE"] {
        assert_eq!(
            requete(&s, m, &url(&s, "projet/a.txt"), "Content-Length: 0\r\n")
                .await
                .statut,
            405
        );
    }
}

#[tokio::test]
async fn types_mime() {
    let t = tempfile::tempdir().unwrap();
    let s = Serveur::demarrer().await.unwrap();
    s.monter("m", t.path()).unwrap();
    for (ext, attendu) in [
        ("html", "text/html; charset=utf-8"),
        ("js", "text/javascript; charset=utf-8"),
        ("mjs", "text/javascript; charset=utf-8"),
        ("css", "text/css; charset=utf-8"),
        ("json", "application/json; charset=utf-8"),
        ("svg", "image/svg+xml"),
        ("png", "image/png"),
        ("jpg", "image/jpeg"),
        ("webp", "image/webp"),
        ("gif", "image/gif"),
        ("woff2", "font/woff2"),
        ("ttf", "font/ttf"),
        ("otf", "font/otf"),
        ("mp4", "video/mp4"),
        ("webm", "video/webm"),
        ("mov", "video/quicktime"),
        ("m4a", "audio/mp4"),
        ("mp3", "audio/mpeg"),
        ("wav", "audio/wav"),
        ("ogg", "audio/ogg"),
        ("vtt", "text/vtt; charset=utf-8"),
        ("srt", "text/plain; charset=utf-8"),
        ("xyz", "application/octet-stream"),
    ] {
        fs::write(t.path().join(format!("f.{ext}")), "x").unwrap();
        let r = get(&s, &url(&s, &format!("m/f.{ext}"))).await;
        assert_eq!(r.entete("content-type").unwrap(), attendu, "{ext}");
    }
}

#[tokio::test]
async fn jeton_faux_ou_absent() {
    let (s, _t) = avec_projet().await;
    assert_eq!(
        get(&s, &format!("/{}/projet/a.txt", "0".repeat(64)))
            .await
            .statut,
        404
    );
    assert_eq!(get(&s, "/projet/a.txt").await.statut, 404);
    assert_eq!(get(&s, "/").await.statut, 404);
    assert_eq!(get(&s, &format!("/{}", &s.jeton()[..63])).await.statut, 404);
    assert_eq!(get(&s, &url(&s, "inconnu/a.txt")).await.statut, 404);
}

#[tokio::test]
async fn chemins_dangereux() {
    let (s, t) = avec_projet().await;
    fs::write(
        t.path().parent().unwrap().join("dehors-apercu.txt"),
        "dehors",
    )
    .ok();
    for c in [
        "projet/../dehors-apercu.txt",
        "projet/%2e%2e/dehors-apercu.txt",
        "projet/%2E%2E%2Fdehors-apercu.txt",
        "projet/..%2fdehors-apercu.txt",
        "projet/a%00.txt",
        "projet/%5C..%5Cx",
        "projet//a.txt",
        "projet/sans-index/",
        "projet/.cache",
        "projet/%2Ecache",
        "projet/.champ/discussion.jsonl",
        "projet/%2echamp/discussion.jsonl",
        "projet/.champ",
        "projet/%ff.txt",
        "projet/C:/windows",
    ] {
        assert_eq!(get(&s, &url(&s, c)).await.statut, 404, "{c}");
    }
    let _ = fs::remove_file(t.path().parent().unwrap().join("dehors-apercu.txt"));
}

#[cfg(unix)]
#[tokio::test]
async fn lien_symbolique_sortant() {
    let (s, t) = avec_projet().await;
    let dehors = tempfile::tempdir().unwrap();
    fs::write(dehors.path().join("secret.txt"), "secret").unwrap();
    std::os::unix::fs::symlink(dehors.path().join("secret.txt"), t.path().join("lien.txt"))
        .unwrap();
    std::os::unix::fs::symlink(dehors.path(), t.path().join("lien-dossier")).unwrap();
    std::os::unix::fs::symlink(t.path().join(".champ"), t.path().join("lien-champ")).unwrap();
    std::os::unix::fs::symlink(t.path().join("a.txt"), t.path().join("lien-interne.txt")).unwrap();
    assert_eq!(get(&s, &url(&s, "projet/lien.txt")).await.statut, 404);
    assert_eq!(
        get(&s, &url(&s, "projet/lien-dossier/secret.txt"))
            .await
            .statut,
        404
    );
    assert_eq!(
        get(&s, &url(&s, "projet/lien-champ/discussion.jsonl"))
            .await
            .statut,
        404
    );
    // Un lien qui reste dans le dossier monté est permis.
    assert_eq!(
        get(&s, &url(&s, "projet/lien-interne.txt")).await.statut,
        200
    );
}

#[tokio::test]
async fn sert_la_marque_copiee_dans_le_projet() {
    // Une page `scenes/16x9/index.html` cite `../../marque/...` : le dossier `marque/` du projet
    // doit être servi au même titre que `scenes/`.
    let t = tempfile::tempdir().unwrap();
    fs::create_dir_all(t.path().join("scenes/16x9")).unwrap();
    fs::create_dir_all(t.path().join("marque/polices")).unwrap();
    fs::write(t.path().join("scenes/16x9/index.html"), "<p>x</p>").unwrap();
    fs::write(t.path().join("marque/logo.svg"), "<svg/>").unwrap();
    fs::write(t.path().join("marque/polices.css"), "@font-face{}").unwrap();
    fs::write(t.path().join("marque/polices/Syne.woff2"), "w").unwrap();
    let s = Serveur::demarrer().await.unwrap();
    s.monter("projet", t.path()).unwrap();
    for (chemin, mime) in [
        ("projet/marque/logo.svg", "image/svg+xml"),
        ("projet/marque/polices.css", "text/css; charset=utf-8"),
        ("projet/marque/polices/Syne.woff2", "font/woff2"),
    ] {
        let r = get(&s, &url(&s, chemin)).await;
        assert_eq!(r.statut, 200, "{chemin}");
        assert_eq!(r.entete("content-type").unwrap(), mime, "{chemin}");
    }
}

#[tokio::test]
async fn dossiers_et_index() {
    let (s, _t) = avec_projet().await;
    let r = get(&s, &url(&s, "projet/avec-index")).await;
    assert_eq!((r.statut, r.corps.as_slice()), (200, &b"accueil"[..]));
    let r = get(&s, &url(&s, "projet/avec-index/")).await;
    assert_eq!(r.statut, 200);
    assert_eq!(get(&s, &url(&s, "projet/sans-index")).await.statut, 404);
    assert_eq!(
        get(&s, &url(&s, "projet/sans-index/f.txt")).await.statut,
        200
    );
    // Racine du montage sans index.html
    assert_eq!(get(&s, &url(&s, "projet/")).await.statut, 404);
}

#[tokio::test]
async fn pourcent_decode_et_utf8() {
    let (s, t) = avec_projet().await;
    fs::write(t.path().join("mon fichier é.txt"), "ok").unwrap();
    let r = get(&s, &url(&s, "projet/mon%20fichier%20%C3%A9.txt")).await;
    assert_eq!((r.statut, r.corps.as_slice()), (200, &b"ok"[..]));
}

#[tokio::test]
async fn montage_demontage_et_deux_montages() {
    let (s, _t) = avec_projet().await;
    let autre = tempfile::tempdir().unwrap();
    fs::write(autre.path().join("lecteur.js"), "//").unwrap();
    s.monter("lecteur", autre.path()).unwrap();
    assert_eq!(get(&s, &url(&s, "lecteur/lecteur.js")).await.statut, 200);
    assert_eq!(get(&s, &url(&s, "projet/a.txt")).await.statut, 200);
    assert_eq!(get(&s, &url(&s, "projet/lecteur.js")).await.statut, 404);
    s.demonter("lecteur");
    assert_eq!(get(&s, &url(&s, "lecteur/lecteur.js")).await.statut, 404);
    assert_eq!(get(&s, &url(&s, "projet/a.txt")).await.statut, 200);
    s.demonter("inconnu");
    // Remonter ailleurs sous le même nom remplace le montage.
    s.monter("projet", autre.path()).unwrap();
    assert_eq!(get(&s, &url(&s, "projet/a.txt")).await.statut, 404);
    assert_eq!(get(&s, &url(&s, "projet/lecteur.js")).await.statut, 200);
}

#[tokio::test]
async fn fichier_modifie_est_relu() {
    let (s, t) = avec_projet().await;
    fs::write(t.path().join("a.txt"), "neuf").unwrap();
    assert_eq!(get(&s, &url(&s, "projet/a.txt")).await.corps, b"neuf");
}

#[tokio::test]
async fn gros_fichier_par_morceaux() {
    let t = tempfile::tempdir().unwrap();
    let taille: u64 = 48 * 1024 * 1024;
    {
        let mut f = std::fs::File::create(t.path().join("gros.mp4")).unwrap();
        let bloc: Vec<u8> = (0..1024 * 1024).map(|i| (i % 251) as u8).collect();
        for _ in 0..48 {
            std::io::Write::write_all(&mut f, &bloc).unwrap();
        }
    }
    let s = Serveur::demarrer().await.unwrap();
    s.monter("v", t.path()).unwrap();
    let u = url(&s, "v/gros.mp4");

    // Plage au milieu : seuls les octets demandés arrivent.
    let debut = 30 * 1024 * 1024 + 7;
    let r = requete(
        &s,
        "GET",
        &u,
        &format!("Range: bytes={debut}-{}\r\n", debut + 999),
    )
    .await;
    assert_eq!(r.statut, 206);
    assert_eq!(r.corps.len(), 1000);
    let attendu: Vec<u8> = (debut..debut + 1000)
        .map(|i| ((i % (1024 * 1024)) % 251) as u8)
        .collect();
    assert_eq!(r.corps, attendu);

    // Fichier entier lu au fil de l'eau par le client.
    let mut c = TcpStream::connect(("127.0.0.1", s.port())).await.unwrap();
    c.write_all(format!("GET {u} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let (mut total, mut tampon, mut entete) = (0u64, vec![0u8; 256 * 1024], Vec::new());
    let mut vu_entete = false;
    loop {
        let n = c.read(&mut tampon).await.unwrap();
        if n == 0 {
            break;
        }
        if vu_entete {
            total += n as u64;
        } else {
            entete.extend_from_slice(&tampon[..n]);
            if let Some(p) = entete.windows(4).position(|w| w == b"\r\n\r\n") {
                vu_entete = true;
                total += (entete.len() - p - 4) as u64;
            }
        }
    }
    assert_eq!(total, taille);
}

#[tokio::test]
async fn requetes_concurrentes_et_keep_alive() {
    let (s, _t) = avec_projet().await;
    let port = s.port();
    let u = url(&s, "projet/a.txt");
    let mut taches = Vec::new();
    for _ in 0..40 {
        let u = u.clone();
        taches.push(tokio::spawn(async move {
            let mut c = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            // Deux requêtes sur la même connexion.
            for _ in 0..2 {
                c.write_all(format!("GET {u} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes())
                    .await
                    .unwrap();
                let mut tout = Vec::new();
                while !tout.ends_with(b"0123456789") {
                    let mut b = [0u8; 1024];
                    let n = c.read(&mut b).await.unwrap();
                    assert!(n > 0, "connexion fermée trop tôt");
                    tout.extend_from_slice(&b[..n]);
                }
                assert!(tout.starts_with(b"HTTP/1.1 200"));
            }
        }));
    }
    for t in taches {
        t.await.unwrap();
    }
}

#[tokio::test]
async fn arret_ferme_le_port() {
    let (s, _t) = avec_projet().await;
    let port = s.port();
    s.arreter().await;
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
}

#[tokio::test]
async fn arret_au_drop() {
    let s = Serveur::demarrer().await.unwrap();
    let port = s.port();
    drop(s);
    for _ in 0..50 {
        if TcpStream::connect(("127.0.0.1", port)).await.is_err() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("le serveur écoute encore après le Drop");
}

#[tokio::test]
async fn reecriture_des_pages_html_d_un_montage() {
    let t = tempfile::tempdir().unwrap();
    fs::write(
        t.path().join("c.html"),
        "<script src=\"https://cdn.jsdelivr.net/npm/gsap@3.15.0/dist/gsap.min.js\"></script>é",
    )
    .unwrap();
    fs::write(
        t.path().join("c.js"),
        "https://cdn.jsdelivr.net/npm/gsap@3.15.0",
    )
    .unwrap();
    let s = Serveur::demarrer().await.unwrap();
    s.monter("p", t.path()).unwrap();
    // Sans règle : page telle quelle.
    let r = get(&s, &url(&s, "p/c.html")).await;
    assert!(String::from_utf8_lossy(&r.corps).contains("cdn.jsdelivr.net/npm/gsap@"));
    s.reecrire_html(
        "p",
        vec![(
            "https://cdn.jsdelivr.net/npm/gsap@".into(),
            format!("{}/gsap/gsap@", s.base()),
        )],
    );
    let r = get(&s, &url(&s, "p/c.html")).await;
    assert_eq!(r.statut, 200);
    let corps = String::from_utf8(r.corps.clone()).unwrap();
    assert!(corps.contains(&format!("{}/gsap/gsap@3.15.0/dist/gsap.min.js", s.base())));
    assert!(corps.ends_with('é'));
    assert_eq!(r.entete("content-length").unwrap(), corps.len().to_string());
    assert!(r.entete("content-type").unwrap().starts_with("text/html"));
    // HEAD : même longueur, pas de corps. Fichier non HTML : inchangé.
    let h = requete(&s, "HEAD", &url(&s, "p/c.html"), "").await;
    assert_eq!(h.entete("content-length").unwrap(), corps.len().to_string());
    assert!(h.corps.is_empty());
    let js = get(&s, &url(&s, "p/c.js")).await;
    assert_eq!(js.corps, b"https://cdn.jsdelivr.net/npm/gsap@3.15.0");
    // Montage inconnu : sans effet.
    s.reecrire_html("inconnu", vec![("a".into(), "b".into())]);
}

/// Substitut d'essai qui suit la convention des proxys : `sources/<c>` → `proxys/<c>.mp4`, tant que
/// `proxys/<c>.json` contient la taille actuelle de la source.
fn substitut_proxys() -> Substitut {
    Arc::new(|racine, rel| {
        let c = rel.strip_prefix("sources").ok()?;
        let mut mp4 = racine.join("proxys").join(c).into_os_string();
        mp4.push(".mp4");
        let mut json = racine.join("proxys").join(c).into_os_string();
        json.push(".json");
        let taille = fs::metadata(racine.join(rel)).ok()?.len().to_string();
        (fs::read_to_string(json).ok()? == taille).then(|| PathBuf::from(mp4))
    })
}

async fn projet_avec_video() -> (tempfile::TempDir, Serveur) {
    let t = tempfile::tempdir().unwrap();
    fs::create_dir_all(t.path().join("sources/sous")).unwrap();
    fs::create_dir_all(t.path().join("proxys/sous")).unwrap();
    fs::write(t.path().join("sources/sous/x.mov"), b"ORIGINAL-LOURD").unwrap();
    let s = Serveur::demarrer().await.unwrap();
    s.monter("p", t.path()).unwrap();
    s.substituer("p", Some(substitut_proxys()));
    (t, s)
}

#[tokio::test]
async fn substitut_sert_le_proxy_a_jour() {
    let (t, s) = projet_avec_video().await;
    // Pas encore de proxy : l'original.
    let r = get(&s, &url(&s, "p/sources/sous/x.mov")).await;
    assert_eq!(r.corps, b"ORIGINAL-LOURD");
    assert_eq!(r.entete("content-type").unwrap(), "video/quicktime");

    fs::write(t.path().join("proxys/sous/x.mov.mp4"), b"0123456789").unwrap();
    fs::write(t.path().join("proxys/sous/x.mov.json"), "14").unwrap();
    let r = get(&s, &url(&s, "p/sources/sous/x.mov")).await;
    assert_eq!(r.statut, 200);
    assert_eq!(r.corps, b"0123456789");
    assert_eq!(r.entete("content-type").unwrap(), "video/mp4");
    assert_eq!(r.entete("content-length").unwrap(), "10");

    // Range sur le proxy.
    let r = requete(
        &s,
        "GET",
        &url(&s, "p/sources/sous/x.mov"),
        "Range: bytes=2-4\r\n",
    )
    .await;
    assert_eq!(r.statut, 206);
    assert_eq!(r.corps, b"234");
    assert_eq!(r.entete("content-range").unwrap(), "bytes 2-4/10");

    // Le fichier proxy reste servi tel quel, et les autres fichiers ne changent pas.
    let r = get(&s, &url(&s, "p/proxys/sous/x.mov.mp4")).await;
    assert_eq!(r.corps, b"0123456789");

    // Source modifiée : proxy périmé, retour à l'original.
    fs::write(t.path().join("sources/sous/x.mov"), b"ORIGINAL-MODIFIE").unwrap();
    let r = get(&s, &url(&s, "p/sources/sous/x.mov")).await;
    assert_eq!(r.corps, b"ORIGINAL-MODIFIE");
    assert_eq!(r.entete("content-type").unwrap(), "video/quicktime");

    // Substitut retiré : l'original, même avec un proxy à jour.
    fs::write(t.path().join("proxys/sous/x.mov.json"), "16").unwrap();
    s.substituer("p", None);
    let r = get(&s, &url(&s, "p/sources/sous/x.mov")).await;
    assert_eq!(r.corps, b"ORIGINAL-MODIFIE");
}

#[tokio::test]
async fn substitut_ne_sort_pas_du_projet() {
    let (t, s) = projet_avec_video().await;
    let dehors = tempfile::tempdir().unwrap();
    fs::write(dehors.path().join("secret.mp4"), b"SECRET").unwrap();
    fs::write(t.path().join(".cache-secret"), b"CACHE").unwrap();
    // Substitut malveillant : un chemin hors du projet, puis un fichier caché du projet.
    let hors = dehors.path().join("secret.mp4");
    s.substituer("p", Some(Arc::new(move |_, _| Some(hors.clone()))));
    let r = get(&s, &url(&s, "p/sources/sous/x.mov")).await;
    assert_eq!(r.corps, b"ORIGINAL-LOURD");
    let cache = t.path().join(".cache-secret");
    s.substituer("p", Some(Arc::new(move |_, _| Some(cache.clone()))));
    let r = get(&s, &url(&s, "p/sources/sous/x.mov")).await;
    assert_eq!(r.corps, b"ORIGINAL-LOURD");
    // Un lien symbolique de proxys/ vers l'extérieur ne passe pas non plus.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            dehors.path().join("secret.mp4"),
            t.path().join("proxys/sous/x.mov.mp4"),
        )
        .unwrap();
        fs::write(t.path().join("proxys/sous/x.mov.json"), "14").unwrap();
        s.substituer("p", Some(substitut_proxys()));
        let r = get(&s, &url(&s, "p/sources/sous/x.mov")).await;
        assert_eq!(r.corps, b"ORIGINAL-LOURD");
    }
    // Une requête directe hors du projet reste refusée.
    let r = get(&s, &url(&s, "p/../secret.mp4")).await;
    assert_eq!(r.statut, 404);
}

#[tokio::test]
async fn injection_en_tete_des_pages_html() {
    let t = tempfile::tempdir().unwrap();
    fs::write(
        t.path().join("c.html"),
        "<!doctype html><html><HEAD lang=\"fr\"><title>x</title></HEAD><body><header>h</header></body></html>",
    )
    .unwrap();
    fs::write(t.path().join("sans-tete.html"), "<div>rien</div>").unwrap();
    fs::write(
        t.path().join("deja.html"),
        "<head><script src=\"x/hyperframe.runtime.iife.js\"></script></head>",
    )
    .unwrap();
    let s = Serveur::demarrer().await.unwrap();
    s.monter("p", t.path()).unwrap();
    let frag = "<script src=\"/r/hyperframe.runtime.iife.js\"></script>";
    s.injecter_en_tete("p", Some((frag.into(), "hyperframe.runtime".into())));
    let corps = |r: Rep| String::from_utf8(r.corps).unwrap();
    // Juste après la balise <head …>, casse ignorée ; <header> n'est pas pris pour <head>.
    let c = corps(get(&s, &url(&s, "p/c.html")).await);
    assert!(
        c.starts_with(&format!(
            "<!doctype html><html><HEAD lang=\"fr\">{frag}<title>"
        )),
        "{c}"
    );
    assert_eq!(c.matches("hyperframe.runtime").count(), 1);
    // Sans <head> : au début.
    assert!(corps(get(&s, &url(&s, "p/sans-tete.html")).await).starts_with(frag));
    // La page charge déjà le runtime : inchangée.
    let d = corps(get(&s, &url(&s, "p/deja.html")).await);
    assert_eq!(d.matches("hyperframe.runtime").count(), 1);
    // Retirée : page telle quelle.
    s.injecter_en_tete("p", None);
    assert!(!corps(get(&s, &url(&s, "p/c.html")).await).contains("hyperframe.runtime"));
}
