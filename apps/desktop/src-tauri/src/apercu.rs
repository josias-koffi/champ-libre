//! Le serveur de l'aperçu côté app : démarré au premier besoin, il sert le lecteur HyperFrames, GSAP et
//! les dossiers des projets ouverts, sur 127.0.0.1 avec un jeton (essai E1). Rien ici ne dépend de la
//! fenêtre Tauri.
//!
//! Montages : `lecteur` (le lecteur `<hyperframes-player>`), `gsap` (les copies de GSAP de HyperFrames)
//! et `p-<id>` par projet (le **dossier du projet entier** : la composition lit `../../sources/…`).
//!
//! # Page hôte
//!
//! Le lecteur `<hyperframes-player>` lit l'iframe de la composition : les deux doivent donc avoir la même
//! origine, ce que la fenêtre de l'app (origine propre à Tauri) ne permet pas. Une page statique
//! (`apercu/hote.html`, [`PAGE_HOTE`]) est donc servie à côté du lecteur, sous le nom `champ-hote.html`
//! (le dossier du lecteur est dans les données de l'app, propres à la personne). L'interface l'affiche dans
//! une `<iframe>` : `<hote>?composition=<URL>&parent=<origine de la fenêtre>[&t=<secondes>]`, et lui parle
//! par `postMessage` (voir l'en-tête de `ui/src/ecrans/projet/apercu/pont.ts`). La page ne répond qu'à
//! la fenêtre parente dont l'origine est celle de `parent`, et ne charge que des compositions de sa propre
//! origine.
//!
//! # GSAP hors ligne
//!
//! Les compositions chargent GSAP depuis `https://cdn.jsdelivr.net/npm/gsap@<v>/dist/…`. Les pages
//! `.html` des projets sont réécrites à la volée : ce préfixe devient `<base>/gsap/gsap@`, servi depuis
//! les copies embarquées par la CLI HyperFrames (3.14.2 et 3.15.0). Le fichier sur le disque n'est jamais
//! modifié, et un rendu (qui n'utilise pas ce serveur) charge toujours le vrai CDN ou son cache. Une
//! version de GSAP que HyperFrames n'embarque pas donne une 404 à l'aperçu.
//!
//! # Runtime HyperFrames
//!
//! Les pages `.html` des projets reçoivent, juste après `<head>`, le runtime HyperFrames local
//! (`lecteur/hyperframe.runtime.iife.js`), sauf si elles le chargent déjà. Sans lui, le lecteur fait
//! avancer l'horloge et GSAP, mais les vidéos restent en pause (image figée, pas de son).
//!
//! # Proxys
//!
//! L'agent écrit toujours `../../sources/x.mp4` dans la composition. Pour une requête sur `sources/<c>`,
//! le serveur sert à la place `proxys/<c>.mp4` quand ce proxy est à jour (`champ_render::proxy`) ; sinon
//! l'original. Le rendu final ne passe pas par ce serveur et repart toujours des originaux.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use champ_apercu::Serveur;
use champ_core::projet::{self, Format};
use champ_render::rendu::nom_de_format;
use serde::Serialize;

use crate::moteur::Fournisseur;
use crate::rendu::{MoteurRendu, Portee};

/// La page hôte du lecteur (voir l'en-tête du module).
pub const PAGE_HOTE: &str = include_str!("../apercu/hote.html");

/// Nom de la page hôte dans le dossier du lecteur.
const NOM_PAGE_HOTE: &str = "champ-hote.html";

/// Préfixe que les compositions utilisent pour GSAP.
const GSAP_CDN: &str = "https://cdn.jsdelivr.net/npm/gsap@";

/// Runtime HyperFrames, livré avec le lecteur (`@hyperframes/player/dist`).
const RUNTIME: &str = "hyperframe.runtime.iife.js";

/// Substitut des montages de projet : `sources/<c>` est servi par son proxy léger s'il est à jour.
fn substitut_proxy(projet: &Path, relatif: &Path) -> Option<PathBuf> {
    let rel_source = relatif.strip_prefix("sources").ok()?;
    champ_render::proxy::est_a_jour(projet, rel_source)
        .then(|| champ_render::proxy::chemin_proxy(projet, rel_source))
        .flatten()
}

/// Une composition à montrer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct CompositionApercu {
    pub format: Format,
    /// URL de `scenes/<format>/index.html` (ou `scenes/index.html` pour le format principal) ; absente si
    /// la composition n'existe pas encore.
    pub url: Option<String>,
    /// Le format est dans `projet.json` (`formats`). Faux : composition trouvée dans `scenes/`, pas
    /// encore déclarée dans le projet.
    pub declare: bool,
}

/// Ce qu'il faut à l'interface pour afficher l'aperçu d'un projet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct InfoApercu {
    /// Le lecteur est installé et les URL sont utilisables. Sinon, la préparation (Node et HyperFrames)
    /// est lancée en fond : écouter `rendu:preparation` (`pret`) puis rappeler `apercu_ouvrir`.
    pub pret: bool,
    /// URL du script du lecteur (`hyperframes-player.global.js`), si `pret`.
    pub lecteur_js: Option<String>,
    /// URL de la page hôte (même origine que le lecteur et les compositions), si `pret`. L'interface
    /// l'affiche dans une `<iframe>` avec `?composition=<URL>&parent=<origine>`.
    pub hote: Option<String>,
    /// Une entrée par format de `projet.json` (dans l'ordre), puis par composition trouvée dans `scenes/`
    /// (16:9, 9:16, 1:1, 4:5) ; vide si pas `pret`.
    pub compositions: Vec<CompositionApercu>,
}

/// Le serveur et les projets montés.
pub struct Apercu {
    moteur: MoteurRendu,
    serveur: tokio::sync::Mutex<Option<Arc<Serveur>>>,
    /// Projets montés : clé du projet → nom du montage.
    ouverts: Mutex<HashMap<String, String>>,
}

/// Nom de montage stable d'un projet : `p-` et 10 chiffres hexadécimaux (FNV-1a du chemin relatif).
pub fn nom_montage(cle: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for o in cle.bytes() {
        h ^= u64::from(o);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("p-{:010x}", h & 0xff_ffff_ffff)
}

/// Chemin relatif sûr (`a/b.mp4`) : ni vide, ni absolu, ni `..`, ni caché, ni séparateur étranger.
fn segments_sains(relatif: &str) -> Result<Vec<&str>, String> {
    let segments: Vec<&str> = relatif.split('/').collect();
    if relatif.is_empty()
        || segments
            .iter()
            .any(|s| s.is_empty() || s.starts_with('.') || s.contains(['\\', ':', '\0']))
    {
        return Err(format!("« {relatif} » n'est pas un chemin du projet."));
    }
    Ok(segments)
}

/// Tout est encodé sauf les lettres, chiffres et `. - _` (le serveur décode chaque segment).
const A_ENCODER: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'.')
    .remove(b'-')
    .remove(b'_');

fn encoder(segment: &str) -> String {
    percent_encoding::utf8_percent_encode(segment, A_ENCODER).to_string()
}

impl Apercu {
    pub fn nouveau(moteur: MoteurRendu) -> Self {
        Self {
            moteur,
            serveur: tokio::sync::Mutex::new(None),
            ouverts: Mutex::new(HashMap::new()),
        }
    }

    async fn serveur(&self) -> Result<Arc<Serveur>, String> {
        let mut garde = self.serveur.lock().await;
        if let Some(s) = garde.as_ref() {
            return Ok(s.clone());
        }
        let s = Arc::new(
            Serveur::demarrer()
                .await
                .map_err(|e| format!("Impossible de démarrer l'aperçu : {e}"))?,
        );
        *garde = Some(s.clone());
        Ok(s)
    }

    /// Monte le lecteur et GSAP (s'ils sont installés) et dépose la page hôte. Rend l'URL du script du
    /// lecteur et celle de la page hôte.
    fn monter_outils(&self, serveur: &Serveur) -> Result<Option<(String, String)>, String> {
        let f: &dyn Fournisseur = &**self.moteur.fournisseur();
        let Some(lecteur) = f.dossier_lecteur() else {
            return Ok(None);
        };
        ecrire_page_hote(&lecteur)?;
        let base = serveur
            .monter("lecteur", &lecteur)
            .map_err(|e| e.to_string())?;
        if let Some(gsap) = f.dossier_gsap() {
            serveur.monter("gsap", &gsap).map_err(|e| e.to_string())?;
        }
        Ok(Some((
            format!("{base}hyperframes-player.global.js"),
            format!("{base}{NOM_PAGE_HOTE}"),
        )))
    }

    /// Monte le dossier du projet (idempotent) et règle la réécriture de GSAP. Rend l'URL de base du montage.
    fn monter_projet(
        &self,
        serveur: &Serveur,
        cle: &str,
        dossier: &Path,
    ) -> Result<String, String> {
        let nom = nom_montage(cle);
        let base = serveur.monter(&nom, dossier).map_err(|e| e.to_string())?;
        let regles = if self.moteur.fournisseur().dossier_gsap().is_some() {
            vec![(
                GSAP_CDN.to_owned(),
                format!("{}/gsap/gsap@", serveur.base()),
            )]
        } else {
            Vec::new()
        };
        serveur.reecrire_html(&nom, regles);
        // Le lecteur n'ajoute pas toujours le runtime HyperFrames à la composition : sans lui, l'horloge
        // avance mais personne ne pilote les vidéos (image figée, pas de son). On charge la copie locale.
        let runtime = self
            .moteur
            .fournisseur()
            .dossier_lecteur()
            .is_some_and(|d| d.join(RUNTIME).is_file());
        serveur.injecter_en_tete(
            &nom,
            runtime.then(|| {
                (
                    format!(
                        "<script src=\"{}/lecteur/{RUNTIME}\"></script>",
                        serveur.base()
                    ),
                    "hyperframe.runtime".to_owned(),
                )
            }),
        );
        serveur.substituer(&nom, Some(Arc::new(substitut_proxy)));
        self.ouverts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(cle.to_owned(), nom);
        Ok(base)
    }

    /// Ouvre l'aperçu d'un projet. Si HyperFrames n'est pas encore installé, lance la préparation en fond
    /// et rend `pret: false` (voir [`InfoApercu::pret`]).
    pub async fn ouvrir(&self, cle: &str, dossier: &Path) -> Result<InfoApercu, String> {
        if !self.moteur.fournisseur().hyperframes_installe() {
            self.moteur.preparer_en_fond(Portee::Apercu);
            return Ok(InfoApercu {
                pret: false,
                lecteur_js: None,
                hote: None,
                compositions: Vec::new(),
            });
        }
        let serveur = self.serveur().await?;
        let Some((lecteur_js, hote)) = self.monter_outils(&serveur)? else {
            return Err("Le lecteur HyperFrames est introuvable.".into());
        };
        let base = self.monter_projet(&serveur, cle, dossier)?;
        let projet = projet::lire(dossier).map_err(|e| e.to_string())?;
        let compositions = formats_a_montrer(dossier, &projet.formats)
            .into_iter()
            .map(|(format, declare, principal)| CompositionApercu {
                format,
                declare,
                url: composition_de(dossier, format, principal).map(|rel| format!("{base}{rel}")),
            })
            .collect();
        Ok(InfoApercu {
            pret: true,
            lecteur_js: Some(lecteur_js),
            hote: Some(hote),
            compositions,
        })
    }

    /// Ferme l'aperçu d'un projet : son montage disparaît (sans effet s'il n'était pas ouvert).
    pub async fn fermer(&self, cle: &str) {
        let nom = self
            .ouverts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(cle);
        if let (Some(nom), Some(s)) = (nom, self.serveur.lock().await.as_ref()) {
            s.demonter(&nom);
        }
    }

    /// URL pour lire un fichier du projet (une vidéo d'une version ou d'un essai, par exemple) ; le
    /// fichier doit exister. Monte le projet au besoin.
    pub async fn media_url(
        &self,
        cle: &str,
        dossier: &Path,
        chemin_relatif: &str,
    ) -> Result<String, String> {
        let segments = segments_sains(chemin_relatif)?;
        if !dossier.join(chemin_relatif).is_file() {
            return Err(format!(
                "« {chemin_relatif} » est introuvable dans le projet."
            ));
        }
        let serveur = self.serveur().await?;
        let base = self.monter_projet(&serveur, cle, dossier)?;
        let encode: Vec<String> = segments.into_iter().map(encoder).collect();
        Ok(format!("{base}{}", encode.join("/")))
    }

    /// URL d'un fichier du cache des écoutes de voix (`fichier` : son nom dans `dossier`). Monte `dossier`
    /// sous le nom `ecoutes` (idempotent).
    pub async fn url_ecoute(&self, dossier: &Path, fichier: &str) -> Result<String, String> {
        let segments = segments_sains(fichier)?;
        if !dossier.join(fichier).is_file() {
            return Err(format!("« {fichier} » est introuvable."));
        }
        let serveur = self.serveur().await?;
        let base = serveur
            .monter("ecoutes", dossier)
            .map_err(|e| e.to_string())?;
        let encode: Vec<String> = segments.into_iter().map(encoder).collect();
        Ok(format!("{base}{}", encode.join("/")))
    }

    /// URL de l'aperçu (`apercu.png`) d'un template. Monte `templates_dir` sous le nom `templates`
    /// (idempotent). `dossier` est un nom de dossier de template, pas un chemin.
    pub async fn url_apercu_template(
        &self,
        templates_dir: &Path,
        dossier: &str,
    ) -> Result<String, String> {
        let serveur = self.serveur().await?;
        url_apercu_template(&serveur, templates_dir, dossier)
    }

    /// Arrête le serveur (à la fermeture de l'app).
    pub async fn arreter(&self) {
        let s = self.serveur.lock().await.take();
        if let Some(s) = s.and_then(|s| Arc::try_unwrap(s).ok()) {
            s.arreter().await;
        }
    }
}

/// URL de `<templates_dir>/<dossier>/apercu.png` sur `serveur`. Elle porte la date de l'image pour que
/// l'interface la recharge quand elle change.
fn url_apercu_template(
    serveur: &Serveur,
    templates_dir: &Path,
    dossier: &str,
) -> Result<String, String> {
    const FICHIER: &str = "apercu.png";
    if dossier.contains('/') {
        return Err(format!("« {dossier} » n'est pas un nom de template."));
    }
    let relatif = format!("{dossier}/{FICHIER}");
    let segments = segments_sains(&relatif)?;
    let modifie = std::fs::metadata(templates_dir.join(dossier).join(FICHIER))
        .map_err(|_| format!("Le template « {dossier} » n'a pas d'aperçu."))?
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis());
    let base = serveur
        .monter("templates", templates_dir)
        .map_err(|e| e.to_string())?;
    let encode: Vec<String> = segments.into_iter().map(encoder).collect();
    Ok(format!("{base}{}?v={modifie}", encode.join("/")))
}

/// Dépose la page hôte dans le dossier du lecteur (réécrite seulement si elle diffère).
fn ecrire_page_hote(dossier_lecteur: &Path) -> Result<(), String> {
    let cible = dossier_lecteur.join(NOM_PAGE_HOTE);
    if std::fs::read_to_string(&cible).is_ok_and(|actuelle| actuelle == PAGE_HOTE) {
        return Ok(());
    }
    std::fs::write(&cible, PAGE_HOTE)
        .map_err(|e| format!("Impossible de préparer la page de l'aperçu : {e}"))
}

/// Les quatre formats, dans l'ordre de détection.
const TOUS_LES_FORMATS: [Format; 4] = [
    Format::Paysage,
    Format::Vertical,
    Format::Carre,
    Format::Portrait,
];

/// Les formats à montrer : ceux de `projet.json` d'abord (le premier est le principal), puis ceux dont
/// `scenes/<fmt>/index.html` existe. Chaque entrée : (format, déclaré, principal).
fn formats_a_montrer(dossier: &Path, declares: &[Format]) -> Vec<(Format, bool, bool)> {
    let mut res: Vec<(Format, bool, bool)> = Vec::new();
    for (i, &f) in declares.iter().enumerate() {
        if !res.iter().any(|(g, _, _)| *g == f) {
            res.push((f, true, i == 0));
        }
    }
    for f in TOUS_LES_FORMATS {
        let present = dossier
            .join(format!("scenes/{}/index.html", nom_de_format(f)))
            .is_file();
        if present && !res.iter().any(|(g, _, _)| *g == f) {
            res.push((f, false, false));
        }
    }
    res
}

/// Chemin relatif (au projet, encodé pour une URL) de la composition d'un format : `scenes/<fmt>/index.html`,
/// ou `scenes/index.html` pour le format principal.
fn composition_de(dossier: &Path, format: Format, principal: bool) -> Option<String> {
    let propre = format!("scenes/{}/index.html", nom_de_format(format));
    if dossier.join(&propre).is_file() {
        return Some(propre);
    }
    let general = "scenes/index.html";
    (principal && dossier.join(general).is_file()).then(|| general.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_nom_de_montage_est_stable_et_valide() {
        let a = nom_montage("client/film");
        assert_eq!(a, nom_montage("client/film"));
        assert_ne!(a, nom_montage("client/autre"));
        assert_eq!(a.len(), 12);
        assert!(a.starts_with("p-"));
        assert!(a[2..].bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn la_page_hote_charge_le_lecteur_et_parle_par_post_message() {
        assert!(PAGE_HOTE.contains(r#"<script src="hyperframes-player.global.js">"#));
        for attendu in [
            "postMessage",
            "e.source !== window.parent",
            "e.origin !== parentOrigine",
            "memeOrigine",
        ] {
            assert!(PAGE_HOTE.contains(attendu), "{attendu}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn la_page_hote_est_servie_avec_le_lecteur_a_la_meme_origine() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let lecteur = tempfile::tempdir().unwrap();
        std::fs::write(
            lecteur.path().join("hyperframes-player.global.js"),
            "// lecteur",
        )
        .unwrap();
        ecrire_page_hote(lecteur.path()).unwrap();
        // Idempotent.
        ecrire_page_hote(lecteur.path()).unwrap();

        let serveur = Serveur::demarrer().await.unwrap();
        let base = serveur.monter("lecteur", lecteur.path()).unwrap();
        let hote = format!("{base}{NOM_PAGE_HOTE}");
        let get = |url: String| async move {
            let reste = url.strip_prefix("http://127.0.0.1:").unwrap().to_owned();
            let (port, chemin) = reste.split_once('/').unwrap();
            let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port.parse::<u16>().unwrap()))
                .await
                .unwrap();
            let requete = format!("GET /{chemin} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
            s.write_all(requete.as_bytes()).await.unwrap();
            let mut tout = String::new();
            s.read_to_string(&mut tout).await.unwrap();
            tout
        };
        // Avec ses paramètres, comme l'interface la demande.
        let page = get(format!(
            "{hote}?composition=http%3A%2F%2Fx&parent=tauri%3A%2F%2Flocalhost"
        ))
        .await;
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        assert!(page.contains("hyperframes-player.global.js"));
        assert!(page.contains("text/html"));
        // Le script du lecteur est à côté : même origine.
        let js = get(format!("{base}hyperframes-player.global.js")).await;
        assert!(js.starts_with("HTTP/1.1 200"), "{js}");
        serveur.arreter().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn l_apercu_d_un_template_est_servi() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let t = tempfile::tempdir().unwrap();
        let dossier = t.path().join("serie formation");
        std::fs::create_dir_all(&dossier).unwrap();
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];
        std::fs::write(dossier.join("apercu.png"), png).unwrap();
        std::fs::create_dir_all(t.path().join("sans")).unwrap();

        let serveur = Serveur::demarrer().await.unwrap();
        // Refus : pas d'aperçu, chemin au lieu d'un nom, remontée.
        assert!(url_apercu_template(&serveur, t.path(), "sans").is_err());
        assert!(url_apercu_template(&serveur, t.path(), "a/b").is_err());
        assert!(url_apercu_template(&serveur, t.path(), "..").is_err());

        let url = url_apercu_template(&serveur, t.path(), "serie formation").unwrap();
        assert!(url.contains("serie%20formation/apercu.png?v="), "{url}");
        let reste = url.strip_prefix("http://127.0.0.1:").unwrap();
        let (port, chemin) = reste.split_once('/').unwrap();
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port.parse::<u16>().unwrap()))
            .await
            .unwrap();
        let requete = format!("GET /{chemin} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
        s.write_all(requete.as_bytes()).await.unwrap();
        let mut tout = Vec::new();
        s.read_to_end(&mut tout).await.unwrap();
        let texte = String::from_utf8_lossy(&tout);
        assert!(texte.starts_with("HTTP/1.1 200"), "{texte}");
        assert!(texte.to_lowercase().contains("image/png"), "{texte}");
        assert!(tout.ends_with(&png[8..]));
        serveur.arreter().await;
    }

    #[test]
    fn les_formats_a_montrer_sont_declares_puis_detectes_dans_l_ordre() {
        let t = tempfile::tempdir().unwrap();
        for dossier in ["4x5", "9x16", "1x1"] {
            let d = t.path().join("scenes").join(dossier);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("index.html"), "<html></html>").unwrap();
        }
        // 1:1 est déclaré en premier : principal, et il reste devant les détectés.
        let res = formats_a_montrer(t.path(), &[Format::Carre, Format::Paysage]);
        assert_eq!(
            res,
            vec![
                (Format::Carre, true, true),
                (Format::Paysage, true, false),
                (Format::Vertical, false, false),
                (Format::Portrait, false, false),
            ]
        );
        // Rien de déclaré en double, et un dossier sans index.html n'est pas une composition.
        std::fs::remove_file(t.path().join("scenes/9x16/index.html")).unwrap();
        let res = formats_a_montrer(t.path(), &[Format::Paysage, Format::Paysage]);
        assert_eq!(
            res,
            vec![
                (Format::Paysage, true, true),
                (Format::Carre, false, false),
                (Format::Portrait, false, false),
            ]
        );
    }

    #[test]
    fn les_chemins_de_media_sont_filtres() {
        assert!(segments_sains("rendus/v1/16x9.mp4").is_ok());
        for mauvais in [
            "", "/a", "a//b", "../a", "a/../b", ".champ/x", "a\\b", "c:/x", "a/",
        ] {
            assert!(segments_sains(mauvais).is_err(), "{mauvais}");
        }
        assert_eq!(encoder("é a.mp4"), "%C3%A9%20a.mp4");
    }
}
