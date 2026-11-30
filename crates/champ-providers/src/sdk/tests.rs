//! Tests du protocole stdin/stdout et de l'installation, avec de faux scripts Node et un faux npm (aucun réseau,
//! aucun SDK installé). Les tests contre le vrai SDK et le faux serveur sont dans `tests/sdk_faux.rs`.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::json;

use super::*;
use crate::description::{lire_fournisseur, Usage};

/// `node` du système, ou `None` (le test s'arrête alors en le disant).
fn node() -> Option<PathBuf> {
    let ok = Command::new("node")
        .arg("--version")
        .output()
        .is_ok_and(|s| s.status.success());
    if !ok {
        eprintln!("node absent du PATH : test ignoré");
    }
    ok.then(|| PathBuf::from("node"))
}

fn ecrire_script(dossier: &Path, corps: &str) -> PathBuf {
    let p = dossier.join("faux.mjs");
    fs::write(&p, corps).unwrap();
    p
}

/// Lit la première ligne de l'entrée, comme le vrai script.
const LIRE_REQUETE: &str = r#"
import fs from "node:fs";
let tampon = "";
const requete = await new Promise((ok) => {
  process.stdin.setEncoding("utf8");
  process.stdin.on("data", (d) => { tampon += d; const i = tampon.indexOf("\n"); if (i >= 0) ok(JSON.parse(tampon.slice(0, i))); });
});
const dire = (o) => process.stdout.write(JSON.stringify(o) + "\n");
"#;

fn contexte(delai: Duration) -> Contexte<'static> {
    Contexte {
        fournisseur: "Faux",
        cle: "cle-secrete-1234",
        delai_max: delai,
    }
}

fn lancer_faux(
    corps: &str,
    delai: Duration,
    annulation: &Annulation,
    evenements: &mut Vec<Avancement>,
) -> Option<Result<Resultat, ErreurGeneration>> {
    let node = node()?;
    let t = tempfile::tempdir().unwrap();
    let script = ecrire_script(t.path(), &format!("{LIRE_REQUETE}\n{corps}"));
    let requete = json!({"cle": "cle-secrete-1234", "destination": t.path().join("sortie")});
    Some(lancer(
        &node,
        &script,
        t.path(),
        &requete,
        &contexte(delai),
        &mut |a| evenements.push(a),
        annulation,
    ))
}

#[test]
fn fin_avec_avancement_cout_et_cle_hors_des_arguments() {
    let mut ev = Vec::new();
    let corps = r#"
const arguments_ = JSON.stringify([process.argv, process.env]);
if (arguments_.includes(requete.cle)) { dire({type: "erreur", genre: "autre", message: "la clé est dans argv ou env"}); process.exit(0); }
dire({type: "avancement", etape: "en_cours"});
dire({type: "avancement", etape: "telechargement"});
fs.writeFileSync(requete.destination + ".png", "x");
dire({type: "fin", fichier: requete.destination + ".png", extension: "png", type_mime: "image/png", cout_reel: 0.0391});
"#;
    let Some(r) = lancer_faux(corps, Duration::from_secs(30), &Annulation::new(), &mut ev) else {
        return;
    };
    let r = r.unwrap();
    assert_eq!(r.extension, "png");
    assert_eq!(r.type_mime, "image/png");
    assert_eq!(r.cout_reel, Some(Montant::depuis_dollars(0.0391)));
    assert!(r.fichier.to_string_lossy().ends_with("sortie.png"));
    assert_eq!(
        ev.iter().map(|a| a.etape.clone()).collect::<Vec<_>>(),
        vec![Etape::EnCours { pourcent: None }, Etape::Telechargement]
    );
}

#[test]
fn les_genres_d_erreur_et_la_cle_nettoyee() {
    let cas = [
        ("cle_refusee", "CleRefusee"),
        ("limite", "Limite"),
        ("contenu_refuse", "ContenuRefuse"),
        ("reseau", "Reseau"),
        ("delai", "DelaiDepasse"),
        ("annulee", "Annulee"),
        ("demande", "Demande"),
        ("autre", "ReponseInattendue"),
    ];
    for (genre, attendu) in cas {
        let corps = format!(
            r#"dire({{type: "erreur", genre: "{genre}", message: "échec avec " + requete.cle + " dedans"}});"#
        );
        let mut ev = Vec::new();
        let Some(r) = lancer_faux(&corps, Duration::from_secs(30), &Annulation::new(), &mut ev)
        else {
            return;
        };
        let e = r.unwrap_err();
        let nom = format!("{e:?}");
        assert!(nom.starts_with(attendu), "{genre} -> {nom}");
        assert!(
            !nom.contains("cle-secrete-1234"),
            "{genre} : clé dans {nom}"
        );
        assert!(!e.to_string().contains("cle-secrete-1234"));
    }
}

#[test]
fn script_qui_s_arrete_sans_resultat() {
    let mut ev = Vec::new();
    let corps = r#"console.error("boum " + requete.cle); process.exit(3);"#;
    let Some(r) = lancer_faux(corps, Duration::from_secs(30), &Annulation::new(), &mut ev) else {
        return;
    };
    let e = r.unwrap_err();
    assert!(
        matches!(e, ErreurGeneration::ReponseInattendue { .. }),
        "{e:?}"
    );
    assert!(e.to_string().contains("boum"));
    assert!(!e.to_string().contains("cle-secrete-1234"));
}

#[test]
fn annulation_ferme_l_entree_et_le_script_repond() {
    let mut ev = Vec::new();
    let corps = r#"
dire({type: "avancement", etape: "en_cours"});
process.stdin.on("end", () => { dire({type: "erreur", genre: "annulee", message: "annulée"}); process.exit(0); });
setTimeout(() => {}, 60000);
"#;
    let annulation = Annulation::new();
    let a = annulation.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        a.annuler();
    });
    let debut = Instant::now();
    let Some(r) = lancer_faux(corps, Duration::from_secs(30), &annulation, &mut ev) else {
        return;
    };
    assert_eq!(r.unwrap_err(), ErreurGeneration::Annulee);
    assert!(
        debut.elapsed() < Duration::from_secs(3),
        "{:?}",
        debut.elapsed()
    );
}

#[test]
fn annulation_tue_un_script_sourd() {
    let mut ev = Vec::new();
    let corps = r#"setTimeout(() => {}, 60000);"#;
    let annulation = Annulation::new();
    let a = annulation.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        a.annuler();
    });
    let debut = Instant::now();
    let Some(r) = lancer_faux(corps, Duration::from_secs(30), &annulation, &mut ev) else {
        return;
    };
    assert_eq!(r.unwrap_err(), ErreurGeneration::Annulee);
    let duree = debut.elapsed();
    assert!(
        duree >= DELAI_ARRET && duree < Duration::from_secs(8),
        "{duree:?}"
    );
}

fn fournisseur_de_test() -> Fournisseur {
    lire_fournisseur(
        "faux",
        "faux.toml",
        r#"nom = "Faux"
site = "https://exemple.test"
protocole = "ai-sdk"
paquet = "fal"
adresse_base = "http://127.0.0.1:1"
prix_verifies_le = "2026-11-30"
[cle]
libelle = "Clé"
lien = "https://exemple.test/cles"

[[modeles]]
id = "fal-ai/kling-video/v2.6/pro/text-to-video"
nom = "Vidéo"
usage = "video"
prix = { regle = "par_seconde", dollars = 0.07 }
prix_avec_son = { regle = "par_seconde", dollars = 0.14 }
parametres = { durees = [5, 10], voix = ["Ana"] }
[modeles.options_fournisseur]
duration = "{duree}"
aspect_ratio = "{format}"
generate_audio = "{son}"
imbrique = { texte = "{texte}", nombre = "{duree_nombre}", voix = "{voix}" }
"#,
    )
    .unwrap()
}

#[test]
fn la_requete_porte_les_options_substituees() {
    let f = fournisseur_de_test();
    let m = &f.modeles[0];
    let reglages = Reglages::pour(Usage::Video);
    let demande = DemandeGeneration {
        duree_s: Some(5.0),
        texte: "un plan".into(),
        ..DemandeGeneration::pour(Usage::Video, "un plan")
    };
    let appel = Appel {
        fournisseur: &f,
        modele: m,
        cle: "k",
        demande: &demande,
        destination: Path::new("/tmp/x/clip"),
        reglages: &reglages,
    };
    let r = construire_requete(&appel).unwrap();
    assert_eq!(r["paquet"], "fal");
    assert_eq!(r["usage"], "video");
    // Chemin rendu absolu à la façon du système (sous Windows : « D:\tmp\x\clip »).
    let attendu = super::absolu(Path::new("/tmp/x/clip")).unwrap();
    assert_eq!(r["destination"], attendu.to_string_lossy().as_ref());
    assert_eq!(r["cle"], "k");
    let o = &r["options_fournisseur"];
    assert_eq!(o["duration"], "5");
    assert_eq!(o["generate_audio"], false, "sans son par défaut");
    assert!(o.get("aspect_ratio").is_none(), "pas de format : clé omise");
    assert_eq!(o["imbrique"]["texte"], "un plan");
    assert_eq!(o["imbrique"]["nombre"], 5);
    assert_eq!(o["imbrique"]["voix"], "Ana", "voix par défaut du modèle");
    assert_eq!(r["delai_s"], 900.0);
}

#[test]
fn le_son_demande_remplace_le_gabarit() {
    let f = fournisseur_de_test();
    let reglages = Reglages::pour(Usage::Video);
    let demande = DemandeGeneration {
        duree_s: Some(5.0),
        son: Some(true),
        ..DemandeGeneration::pour(Usage::Video, "un plan")
    };
    let appel = Appel {
        fournisseur: &f,
        modele: &f.modeles[0],
        cle: "k",
        demande: &demande,
        destination: Path::new("/tmp/x/clip"),
        reglages: &reglages,
    };
    let r = construire_requete(&appel).unwrap();
    assert_eq!(r["options_fournisseur"]["generate_audio"], true);
}

#[test]
fn sans_configuration_ni_installation_les_outils_sont_absents() {
    let f = fournisseur_de_test();
    let reglages = Reglages::pour(Usage::Video);
    let demande = DemandeGeneration::pour(Usage::Video, "x");
    let appel = Appel {
        fournisseur: &f,
        modele: &f.modeles[0],
        cle: "k",
        demande: &demande,
        destination: Path::new("/tmp/x/clip"),
        reglages: &reglages,
    };
    let e = generer(None, &appel, &mut |_| {}, &Annulation::new()).unwrap_err();
    assert_eq!(e, ErreurGeneration::OutilsAbsents);
    assert_eq!(
        e.to_string(),
        "Je dois d'abord préparer les outils de génération (une seule fois)."
    );
    let t = tempfile::tempdir().unwrap();
    let env = EnvironnementSdk::pour(t.path(), PathBuf::from("node"));
    let e = generer(Some(&env), &appel, &mut |_| {}, &Annulation::new()).unwrap_err();
    assert_eq!(e, ErreurGeneration::OutilsAbsents);
}

#[test]
fn l_empreinte_suit_les_versions_figees() {
    let e = empreinte();
    assert_eq!(e.len(), 16);
    assert!(e.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(e, empreinte());
    for v in ["\"ai\": \"7.0.185\"", "\"@ai-sdk/fal\": \"3.0.89\""] {
        assert!(PACKAGE_JSON.contains(v), "{v}");
    }
    assert!(!PACKAGE_JSON.contains('^') && !PACKAGE_JSON.contains('~'));
}

/// Faux `npm` : il note ses arguments et crée l'arborescence d'une installation réussie.
#[cfg(unix)]
fn faux_npm(dossier: &Path, reussit: bool) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dossier.join("npm");
    let corps = if reussit {
        "echo \"$*\" > args.txt\npwd > cwd.txt\necho \"$PATH\" > path.txt\nmkdir -p node_modules/ai\n: > node_modules/ai/package.json\n"
    } else {
        "echo 'réseau coupé' >&2\nexit 1\n"
    };
    fs::write(&p, format!("#!/bin/sh\n{corps}")).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    p
}

#[cfg(unix)]
#[test]
fn installation_atomique_nettoyage_et_arguments() {
    let t = tempfile::tempdir().unwrap();
    let donnees = t.path().join("donnees");
    fs::create_dir_all(donnees.join("ai-sdk-ancienne/node_modules")).unwrap();
    let npm = faux_npm(t.path(), true);
    let node = t.path().join("bin").join("node");
    assert!(!etat_sdk(&donnees));
    installer_sdk(&donnees, &node, &npm).unwrap();
    assert!(etat_sdk(&donnees));
    assert!(!donnees.join("ai-sdk-ancienne").exists());
    let dossier = dossier_sdk(&donnees);
    assert_eq!(
        fs::read_to_string(dossier.join("generer.mjs")).unwrap(),
        SCRIPT
    );
    assert_eq!(
        fs::read_to_string(dossier.join("package.json")).unwrap(),
        PACKAGE_JSON
    );
    assert_eq!(
        fs::read_to_string(dossier.join("package-lock.json")).unwrap(),
        PACKAGE_LOCK
    );
    let args = fs::read_to_string(dossier.join("args.txt")).unwrap();
    assert_eq!(args.trim(), "ci --ignore-scripts --no-audit --no-fund");
    let path = fs::read_to_string(dossier.join("path.txt")).unwrap();
    assert!(path.starts_with(&format!("{}/bin:", t.path().display())));
    assert!(!donnees
        .join(format!(".{}.installation", nom_dossier()))
        .exists());
}

#[cfg(unix)]
#[test]
fn echec_de_npm_laisse_l_etat_precedent() {
    let t = tempfile::tempdir().unwrap();
    let donnees = t.path().join("donnees");
    let node = t.path().join("bin").join("node");
    installer_sdk(&donnees, &node, &faux_npm(t.path(), true)).unwrap();
    let marqueur = dossier_sdk(&donnees).join("marqueur");
    fs::write(&marqueur, "ok").unwrap();
    let ko = faux_npm(t.path(), false);
    let e = installer_sdk(&donnees, &node, &ko).unwrap_err();
    assert!(e
        .to_string()
        .starts_with("L'installation des outils de génération a échoué"));
    assert!(e.to_string().contains("réseau coupé"));
    assert!(marqueur.exists() && etat_sdk(&donnees));
    assert!(!donnees
        .join(format!(".{}.installation", nom_dossier()))
        .exists());
}
