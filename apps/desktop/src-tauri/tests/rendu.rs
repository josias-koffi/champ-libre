//! Tests de la préparation, des rendus, des versions et de l'aperçu, avec un faux `hyperframes` (Node) et
//! un faux fournisseur de pack : aucun vrai rendu, aucun agent, aucun réseau.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use champ_core::projet::{self, Format};
use champ_core::versions::OrigineVersion;
use champ_libre_lib::apercu::Apercu;
use champ_libre_lib::moteur::{FauxFournisseur, Fournisseur};
use champ_libre_lib::rendu::{
    essais_lister, versions_lister, ComposantPrepare, EtapePreparation, MoteurRendu, Portee,
    SortieMoteur,
};
use champ_render::hyperframes::CommandeHyperframes;
use champ_render::rendu::{DemandeRendu, EtapeRendu, GenreRendu, Qualite, ResultatRendu};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

const DELAI: Duration = Duration::from_secs(60);
const CLE: &str = "client/film";

fn faux_hyperframes(env: &[(&str, &str)]) -> CommandeHyperframes {
    CommandeHyperframes {
        programme: PathBuf::from("node"),
        args: vec![format!(
            "{}/../../../crates/champ-render/tests/faux-hyperframes.mjs",
            env!("CARGO_MANIFEST_DIR")
        )],
        env: env
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect(),
    }
}

/// Un projet (`client/film`) avec une composition 16:9, une source et un « lecteur » et un « GSAP » factices.
struct Cadre {
    // Lu seulement par les tests réservés à Unix ; ailleurs, il garde le dossier temporaire en vie.
    #[cfg_attr(not(unix), allow(dead_code))]
    tmp: TempDir,
    projet: PathBuf,
    lecteur: PathBuf,
    gsap: PathBuf,
}

fn cadre() -> Cadre {
    let tmp = TempDir::new().unwrap();
    fs::create_dir_all(tmp.path().join("client")).unwrap();
    let (projet, mut p) = projet::creer_projet(tmp.path().join("client"), "film").unwrap();
    p.formats = vec![Format::Paysage, Format::Vertical];
    projet::ecrire(&projet, &p).unwrap();
    fs::create_dir_all(projet.join("scenes/16x9")).unwrap();
    fs::write(
        projet.join("scenes/16x9/index.html"),
        r#"<script src="https://cdn.jsdelivr.net/npm/gsap@3.15.0/dist/gsap.min.js"></script><video src="../../sources/a.mp4">"#,
    )
    .unwrap();
    fs::create_dir_all(projet.join("sources")).unwrap();
    fs::write(projet.join("sources/a.mp4"), "0123456789").unwrap();
    fs::create_dir_all(projet.join(".champ")).unwrap();
    fs::write(projet.join(".champ/discussion.jsonl"), "secret").unwrap();
    let lecteur = tmp.path().join("lecteur");
    fs::create_dir_all(&lecteur).unwrap();
    fs::write(lecteur.join("hyperframes-player.global.js"), "// lecteur").unwrap();
    let gsap = tmp.path().join("gsap");
    fs::create_dir_all(gsap.join("gsap@3.15.0/dist")).unwrap();
    fs::write(gsap.join("gsap@3.15.0/dist/gsap.min.js"), "// gsap").unwrap();
    Cadre {
        tmp,
        projet,
        lecteur,
        gsap,
    }
}

type Sorties = UnboundedReceiver<SortieMoteur>;

fn moteur(f: &FauxFournisseur) -> (MoteurRendu, Sorties) {
    let (tx, rx) = unbounded_channel();
    let fournisseur: Arc<dyn Fournisseur> = Arc::new(f.clone());
    let m = MoteurRendu::nouveau(
        fournisseur,
        Arc::new(move |s| {
            let _ = tx.send(s);
        }),
    );
    (m, rx)
}

async fn attendre(
    rx: &mut Sorties,
    vus: &mut Vec<SortieMoteur>,
    ok: impl Fn(&SortieMoteur) -> bool,
) {
    tokio::time::timeout(DELAI, async {
        loop {
            let s = rx.recv().await.expect("canal fermé");
            vus.push(s.clone());
            if ok(&s) {
                return;
            }
        }
    })
    .await
    .expect("délai dépassé : sortie attendue jamais reçue");
}

fn demande(genre: GenreRendu, formats: &[Format]) -> DemandeRendu {
    DemandeRendu {
        genre,
        formats: formats.to_vec(),
        qualite: Qualite::Hd1080,
        note: None,
        sous_titres: None,
        clips: Vec::new(),
        transcription: false,
        image: false,
        carrousel: false,
    }
}

fn est_fin(s: &SortieMoteur) -> bool {
    matches!(s, SortieMoteur::Fin(_) | SortieMoteur::Erreur(_))
}

#[cfg(unix)]
fn vivant(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

// ------------------------------------------------------------------------------------------ Rendus

#[tokio::test(flavor = "multi_thread")]
async fn essai_puis_rendu_complet_puis_versions() {
    let c = cadre();
    let f = FauxFournisseur::pret(faux_hyperframes(&[]), &c.lecteur, &c.gsap);
    let (m, mut rx) = moteur(&f);
    let mut vus = Vec::new();

    // Essai : progression, puis fin avec un fichier dans rendus/essais/.
    m.lancer(
        CLE,
        &c.projet,
        demande(GenreRendu::Essai { secondes: 10 }, &[Format::Paysage]),
    )
    .unwrap();
    attendre(&mut rx, &mut vus, est_fin).await;
    let progressions: Vec<_> = vus
        .iter()
        .filter_map(|s| match s {
            SortieMoteur::Progression(p) => Some(p.clone()),
            _ => None,
        })
        .collect();
    assert!(progressions.iter().all(|p| p.projet == CLE));
    assert!(progressions
        .iter()
        .any(|p| p.progression.etape == EtapeRendu::Capture));
    assert!(progressions
        .iter()
        .any(|p| p.progression.etape == EtapeRendu::Fini));
    let Some(SortieMoteur::Fin(fin)) = vus.last() else {
        panic!("fin attendue, vu : {:?}", vus.last())
    };
    let ResultatRendu::Essai { fichiers } = &fin.resultat else {
        panic!("un essai était attendu")
    };
    assert_eq!(fichiers.len(), 1);
    assert!(c.projet.join(&fichiers[0]).is_file());
    assert!(
        !m.rendu_en_cours(CLE),
        "le rendu doit être libéré avant la fin"
    );

    // Les essais se listent, avec leur format.
    let essais = essais_lister(&c.projet).unwrap();
    assert_eq!(essais.len(), 1);
    assert_eq!(essais[0].fichier, fichiers[0]);
    assert_eq!(essais[0].format, Some(Format::Paysage));
    assert!(essais[0].cree_le.contains('T'));
    assert!(versions_lister(&c.projet).unwrap().is_empty());

    // Rendu complet : une version, avec son fichier.
    vus.clear();
    fs::create_dir_all(c.projet.join("scenes/9x16")).unwrap();
    fs::write(c.projet.join("scenes/9x16/index.html"), "<html></html>").unwrap();
    m.lancer(
        CLE,
        &c.projet,
        demande(GenreRendu::Complet, &[Format::Paysage, Format::Vertical]),
    )
    .unwrap();
    attendre(&mut rx, &mut vus, est_fin).await;
    let Some(SortieMoteur::Fin(fin)) = vus.last() else {
        panic!("fin attendue, vu : {:?}", vus.last())
    };
    let ResultatRendu::Version(v) = &fin.resultat else {
        panic!("une version était attendue")
    };
    assert_eq!(v.numero, 1);
    assert_eq!(v.fichiers.len(), 2);
    let versions = versions_lister(&c.projet).unwrap();
    assert_eq!(versions.len(), 1);
    assert!(c.projet.join("rendus/v1/16x9.mp4").is_file());

    // Revenir à la v1 : la sauvegarde de l'état actuel est la v2.
    fs::write(c.projet.join("scenes/16x9/index.html"), "<p>modifié</p>").unwrap();
    let sauvegarde = m.revenir(CLE, &c.projet, 1).await.unwrap();
    assert_eq!(sauvegarde.numero, 2);
    assert_eq!(sauvegarde.origine, OrigineVersion::Sauvegarde);
    assert!(fs::read_to_string(c.projet.join("scenes/16x9/index.html"))
        .unwrap()
        .contains("gsap"));
    assert_eq!(versions_lister(&c.projet).unwrap().len(), 2);
    assert!(m
        .revenir(CLE, &c.projet, 99)
        .await
        .unwrap_err()
        .contains("99"));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn un_second_rendu_est_refuse_et_l_annulation_ne_laisse_aucun_processus() {
    let c = cadre();
    let pid = c.tmp.path().join("pid.txt");
    let f = FauxFournisseur::pret(
        faux_hyperframes(&[("FAUX_HF", "lent"), ("FAUX_HF_PID", pid.to_str().unwrap())]),
        &c.lecteur,
        &c.gsap,
    );
    let (m, mut rx) = moteur(&f);
    let mut vus = Vec::new();
    let d = demande(GenreRendu::Complet, &[Format::Paysage]);
    m.lancer(CLE, &c.projet, d.clone()).unwrap();

    // Refus immédiat d'un second rendu du même projet ; un autre projet reste possible.
    let e = m.lancer(CLE, &c.projet, d.clone()).unwrap_err();
    assert!(e.contains("déjà en cours"), "{e}");
    assert!(m.rendu_en_cours(CLE));
    // Revenir à une version est refusé pendant un rendu.
    assert!(m
        .revenir(CLE, &c.projet, 1)
        .await
        .unwrap_err()
        .contains("rendu est en cours"));
    // Aucun format : refus clair.
    assert!(m
        .lancer("autre", &c.projet, demande(GenreRendu::Complet, &[]))
        .unwrap_err()
        .contains("format"));

    // On attend que le faux ait lancé son « Chrome », puis on annule.
    tokio::time::timeout(DELAI, async {
        while fs::read_to_string(&pid).unwrap_or_default().is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("le faux hyperframes n'a pas démarré");
    let petit: u32 = fs::read_to_string(&pid).unwrap().trim().parse().unwrap();
    assert!(vivant(petit));
    m.annuler(CLE);
    attendre(&mut rx, &mut vus, est_fin).await;
    let Some(SortieMoteur::Erreur(e)) = vus.last() else {
        panic!("erreur attendue, vu : {:?}", vus.last())
    };
    assert!(e.annule, "{e:?}");
    assert_eq!(e.projet, CLE);
    assert!(e.version.is_none());
    // Plus de rendu, plus de processus, plus de version vide.
    assert!(!m.rendu_en_cours(CLE));
    tokio::time::timeout(DELAI, async {
        while vivant(petit) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("le processus du faux Chrome survit");
    assert!(versions_lister(&c.projet).unwrap().is_empty());
    // On peut relancer.
    m.lancer(CLE, &c.projet, d).unwrap();
    m.fermer_tout().await;
    assert!(!m.rendu_en_cours(CLE));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn fermer_l_app_annule_les_rendus_en_cours() {
    let c = cadre();
    let pid = c.tmp.path().join("pid.txt");
    let f = FauxFournisseur::pret(
        faux_hyperframes(&[("FAUX_HF", "lent"), ("FAUX_HF_PID", pid.to_str().unwrap())]),
        &c.lecteur,
        &c.gsap,
    );
    let (m, _rx) = moteur(&f);
    m.lancer(
        CLE,
        &c.projet,
        demande(GenreRendu::Complet, &[Format::Paysage]),
    )
    .unwrap();
    tokio::time::timeout(DELAI, async {
        while fs::read_to_string(&pid).unwrap_or_default().is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    let petit: u32 = fs::read_to_string(&pid).unwrap().trim().parse().unwrap();
    tokio::time::timeout(DELAI, m.fermer_tout()).await.unwrap();
    tokio::time::timeout(DELAI, async {
        while vivant(petit) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("un processus survit à la fermeture");
}

#[tokio::test(flavor = "multi_thread")]
async fn un_echec_de_rendu_arrive_en_erreur_avec_le_message() {
    let c = cadre();
    let f = FauxFournisseur::pret(
        faux_hyperframes(&[("FAUX_HF", "echec")]),
        &c.lecteur,
        &c.gsap,
    );
    let (m, mut rx) = moteur(&f);
    let mut vus = Vec::new();
    m.lancer(
        CLE,
        &c.projet,
        demande(GenreRendu::Complet, &[Format::Paysage]),
    )
    .unwrap();
    attendre(&mut rx, &mut vus, est_fin).await;
    let Some(SortieMoteur::Erreur(e)) = vus.last() else {
        panic!("erreur attendue")
    };
    assert!(!e.annule);
    assert!(e.message.contains("Chrome crashed"), "{}", e.message);
}

// ---------------------------------------------------------------------------------- Préparation

#[tokio::test(flavor = "multi_thread")]
async fn la_preparation_enchaine_node_ffmpeg_chrome_puis_hyperframes() {
    let c = cadre();
    let f = FauxFournisseur::vide().avec_hyperframes(faux_hyperframes(&[]), &c.lecteur, &c.gsap);
    let (m, mut rx) = moteur(&f);
    assert!(!m.etat().pret);
    assert!(!m.etat().hyperframes);
    let mut vus = Vec::new();
    m.preparer_en_fond(Portee::Rendu);
    attendre(
        &mut rx,
        &mut vus,
        |s| matches!(s, SortieMoteur::Preparation(p) if p.etape == EtapePreparation::Pret),
    )
    .await;
    assert_eq!(
        f.installations(),
        ["node", "ffmpeg", "chrome", "hyperframes"]
    );
    // Ordre des composants « terminés » vus par l'interface.
    let finis: Vec<_> = vus
        .iter()
        .filter_map(|s| match s {
            SortieMoteur::Preparation(p) if p.etape == EtapePreparation::Termine => p.composant,
            _ => None,
        })
        .collect();
    assert_eq!(
        finis,
        [
            ComposantPrepare::Node,
            ComposantPrepare::Ffmpeg,
            ComposantPrepare::Chrome,
            ComposantPrepare::Hyperframes
        ]
    );
    // Il y a eu de la progression en octets.
    assert!(vus.iter().any(|s| matches!(s,
        SortieMoteur::Preparation(p) if p.etape == EtapePreparation::Telechargement && p.recus == 50 && p.total == 100)));
    assert!(m.etat().pret && m.etat().hyperframes);

    // Déjà prêt : rien de plus n'est installé. La première préparation annonce `Pret` juste avant de
    // se terminer : on attend qu'elle ait fini, sinon le second appel serait ignoré (machine lente).
    tokio::time::timeout(DELAI, async {
        while m.preparation_en_cours(Portee::Rendu) {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("la première préparation ne se termine pas");
    vus.clear();
    m.preparer_en_fond(Portee::Rendu);
    attendre(
        &mut rx,
        &mut vus,
        |s| matches!(s, SortieMoteur::Preparation(p) if p.etape == EtapePreparation::Pret),
    )
    .await;
    assert_eq!(f.installations().len(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn une_preparation_qui_echoue_s_arrete_et_le_dit() {
    let c = cadre();
    let f = FauxFournisseur::vide().avec_hyperframes(faux_hyperframes(&[]), &c.lecteur, &c.gsap);
    f.faire_echouer("chrome");
    let (m, mut rx) = moteur(&f);
    let mut vus = Vec::new();
    m.preparer_en_fond(Portee::Rendu);
    attendre(
        &mut rx,
        &mut vus,
        |s| matches!(s, SortieMoteur::Preparation(p) if p.etape == EtapePreparation::Echec),
    )
    .await;
    let Some(SortieMoteur::Preparation(p)) = vus.last() else {
        unreachable!()
    };
    assert_eq!(p.composant, Some(ComposantPrepare::Chrome));
    assert!(p.message.contains("Chrome"));
    assert_eq!(f.installations(), ["node", "ffmpeg"]);
    assert!(!m.etat().pret);
}

#[tokio::test(flavor = "multi_thread")]
async fn lancer_un_rendu_prepare_d_abord_ce_qui_manque() {
    let c = cadre();
    let f = FauxFournisseur::vide().avec_hyperframes(faux_hyperframes(&[]), &c.lecteur, &c.gsap);
    let (m, mut rx) = moteur(&f);
    let mut vus = Vec::new();
    m.lancer(
        CLE,
        &c.projet,
        demande(GenreRendu::Essai { secondes: 5 }, &[Format::Paysage]),
    )
    .unwrap();
    attendre(&mut rx, &mut vus, est_fin).await;
    assert!(
        matches!(vus.last(), Some(SortieMoteur::Fin(_))),
        "{:?}",
        vus.last()
    );
    assert_eq!(
        f.installations(),
        ["node", "ffmpeg", "chrome", "hyperframes"]
    );
    // La préparation s'est annoncée avant le premier événement de rendu.
    let premiere_prog = vus
        .iter()
        .position(|s| matches!(s, SortieMoteur::Progression(_)))
        .unwrap();
    let pret = vus
        .iter()
        .position(
            |s| matches!(s, SortieMoteur::Preparation(p) if p.etape == EtapePreparation::Pret),
        )
        .unwrap();
    assert!(pret < premiere_prog);
}

// -------------------------------------------------------------------------------------- Aperçu

struct Rep {
    statut: u16,
    corps: String,
}

/// GET minimal sur une URL `http://127.0.0.1:<port>/…`.
async fn get(url: &str, extra: &str) -> Rep {
    let reste = url.strip_prefix("http://127.0.0.1:").expect("URL locale");
    let (port, chemin) = reste.split_once('/').unwrap();
    let mut s = TcpStream::connect(("127.0.0.1", port.parse::<u16>().unwrap()))
        .await
        .unwrap();
    let requete = format!("GET /{chemin} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n{extra}\r\n");
    s.write_all(requete.as_bytes()).await.unwrap();
    let mut tout = Vec::new();
    s.read_to_end(&mut tout).await.unwrap();
    let coupe = tout.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let tete = String::from_utf8_lossy(&tout[..coupe]).into_owned();
    Rep {
        statut: tete.split(' ').nth(1).unwrap().parse().unwrap(),
        corps: String::from_utf8_lossy(&tout[coupe + 4..]).into_owned(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn l_apercu_sert_la_composition_le_lecteur_et_gsap_hors_ligne() {
    let c = cadre();
    let f = FauxFournisseur::pret(faux_hyperframes(&[]), &c.lecteur, &c.gsap);
    let (m, _rx) = moteur(&f);
    let apercu = Apercu::nouveau(m);

    let info = apercu.ouvrir(CLE, &c.projet).await.unwrap();
    assert!(info.pret);
    let lecteur = info.lecteur_js.unwrap();
    assert!(lecteur.ends_with("/lecteur/hyperframes-player.global.js"));
    let r = get(&lecteur, "").await;
    assert_eq!((r.statut, r.corps.as_str()), (200, "// lecteur"));

    // Une entrée par format de projet.json : 16:9 présent, 9:16 absent.
    assert_eq!(info.compositions.len(), 2);
    assert_eq!(info.compositions[0].format, Format::Paysage);
    assert_eq!(info.compositions[1].format, Format::Vertical);
    assert_eq!(info.compositions[1].url, None);
    let url = info.compositions[0].url.clone().unwrap();
    assert!(
        url.contains("/p-") && url.ends_with("/scenes/16x9/index.html"),
        "{url}"
    );
    let page = get(&url, "").await;
    assert_eq!(page.statut, 200);
    // GSAP est servi localement : plus de CDN dans la page.
    assert!(!page.corps.contains("cdn.jsdelivr.net"), "{}", page.corps);
    let base = lecteur.split("/lecteur/").next().unwrap();
    let gsap_url = format!("{base}/gsap/gsap@3.15.0/dist/gsap.min.js");
    assert!(page.corps.contains(&gsap_url), "{}", page.corps);
    let g = get(&gsap_url, "").await;
    assert_eq!((g.statut, g.corps.as_str()), (200, "// gsap"));
    // Le fichier sur le disque n'est pas modifié.
    assert!(fs::read_to_string(c.projet.join("scenes/16x9/index.html"))
        .unwrap()
        .contains("cdn.jsdelivr.net"));
    // Les sources voisines (`../../sources/…`) passent ; `.champ/` jamais.
    let source = url.replace("scenes/16x9/index.html", "sources/a.mp4");
    assert_eq!(get(&source, "").await.statut, 200);
    let secret = url.replace("scenes/16x9/index.html", ".champ/discussion.jsonl");
    assert_eq!(get(&secret, "").await.statut, 404);

    // La composition du format principal peut être `scenes/index.html`.
    fs::remove_file(c.projet.join("scenes/16x9/index.html")).unwrap();
    fs::write(c.projet.join("scenes/index.html"), "<p>général</p>").unwrap();
    let info = apercu.ouvrir(CLE, &c.projet).await.unwrap();
    assert!(info.compositions[0]
        .url
        .as_ref()
        .unwrap()
        .ends_with("/scenes/index.html"));

    // Fermé : le montage disparaît.
    apercu.fermer(CLE).await;
    assert_eq!(get(&url, "").await.statut, 404);
    apercu.arreter().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn media_url_sert_les_videos_des_versions_avec_range() {
    let c = cadre();
    let f = FauxFournisseur::pret(faux_hyperframes(&[]), &c.lecteur, &c.gsap);
    let (m, mut rx) = moteur(&f);
    let apercu = Apercu::nouveau(m.clone());
    let mut vus = Vec::new();
    m.lancer(
        CLE,
        &c.projet,
        demande(GenreRendu::Complet, &[Format::Paysage]),
    )
    .unwrap();
    attendre(&mut rx, &mut vus, est_fin).await;

    let url = apercu
        .media_url(CLE, &c.projet, "rendus/v1/16x9.mp4")
        .await
        .unwrap();
    let r = get(&url, "Range: bytes=0-3\r\n").await;
    assert_eq!(r.statut, 206);
    assert_eq!(r.corps, "FAUX");
    // Refus : chemin hors projet, caché, ou fichier absent.
    for mauvais in [
        "../x.mp4",
        ".champ/discussion.jsonl",
        "/etc/passwd",
        "rendus/v9/x.mp4",
        "",
    ] {
        assert!(
            apercu.media_url(CLE, &c.projet, mauvais).await.is_err(),
            "{mauvais}"
        );
    }
    apercu.arreter().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ouvrir_l_apercu_sans_hyperframes_lance_la_preparation_sans_ffmpeg_ni_chrome() {
    let c = cadre();
    let f = FauxFournisseur::vide().avec_hyperframes(faux_hyperframes(&[]), &c.lecteur, &c.gsap);
    let (m, mut rx) = moteur(&f);
    let apercu = Apercu::nouveau(m);
    let info = apercu.ouvrir(CLE, &c.projet).await.unwrap();
    assert!(!info.pret);
    assert!(info.lecteur_js.is_none() && info.compositions.is_empty());
    let mut vus = Vec::new();
    attendre(
        &mut rx,
        &mut vus,
        |s| matches!(s, SortieMoteur::Preparation(p) if p.etape == EtapePreparation::Pret),
    )
    .await;
    // Pour le lecteur, Node et HyperFrames suffisent.
    assert_eq!(f.installations(), ["node", "hyperframes"]);
    // Rappelé une fois prêt : les URL sont là.
    let info = apercu.ouvrir(CLE, &c.projet).await.unwrap();
    assert!(info.pret && info.lecteur_js.is_some());
    apercu.arreter().await;
}
