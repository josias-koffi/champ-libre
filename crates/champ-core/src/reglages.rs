//! Les réglages de l'app : fichier `reglages.json` et dossier de travail.
//!
//! La crate ne choisit pas où vit le fichier : l'app passe le dossier de configuration du système.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::agents::{AgentTrouve, GenreAgent};
use crate::budget::Montant;

/// Nom du fichier de réglages, dans le dossier de configuration.
pub const FICHIER_REGLAGES: &str = "reglages.json";

/// Nom du dossier de travail proposé par défaut, dans Documents.
pub const NOM_DOSSIER_PAR_DEFAUT: &str = "Champ Libre";

/// Sous-dossiers créés dans le dossier de travail.
pub const SOUS_DOSSIERS_TRAVAIL: [&str; 3] = ["projets", "marques", "templates"];

/// Mise en page de l'écran Projet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum AffichageProjet {
    /// L'image occupe tout l'écran, la discussion et la barre flottent par-dessus. Valeur par défaut.
    #[default]
    PleinFond,
    /// La discussion à gauche, l'image délimitée à droite, au rapport exact du format.
    CoteACote,
}

/// Contenu de `reglages.json`.
///
/// Les champs inconnus sont conservés dans [`Reglages::autres`] pour ne rien perdre à la réécriture.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Reglages {
    /// Dossier de travail choisi par la personne (absent tant qu'elle n'a pas choisi).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dossier_travail: Option<PathBuf>,
    /// Mise en page de l'écran Projet (plein fond par défaut).
    #[serde(default)]
    pub affichage_projet: AffichageProjet,
    /// Agent choisi par la personne (absent tant qu'elle n'a pas choisi).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<GenreAgent>,
    /// Plafond de dépense par mois, tous projets confondus. Absent = pas de plafond mensuel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plafond_mensuel: Option<Montant>,
    /// L'onboarding du premier lancement est fait (ou passé) : on ne le montre plus.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub onboarding_termine: bool,
    /// Champs inconnus, conservés tels quels.
    #[serde(flatten)]
    pub autres: Map<String, Value>,
}

/// Erreurs sur les réglages et le dossier de travail.
#[derive(Debug, thiserror::Error)]
pub enum ErreurReglages {
    /// Le JSON est mal formé : le fichier n'est pas touché.
    #[error(
        "{FICHIER_REGLAGES} est invalide à la ligne {ligne}, colonne {colonne} : {message}. \
         Le fichier {} n'a pas été modifié : corrigez-le ou supprimez-le", .chemin.display()
    )]
    JsonInvalide {
        /// Fichier concerné.
        chemin: PathBuf,
        /// Ligne de l'erreur, à partir de 1.
        ligne: usize,
        /// Colonne de l'erreur, à partir de 1.
        colonne: usize,
        /// Détail donné par l'analyseur.
        message: String,
    },
    /// Le JSON est bien formé mais n'a pas la forme attendue.
    #[error("{FICHIER_REGLAGES} ne décrit pas des réglages valides : {0}")]
    ContenuInvalide(String),
    /// Le chemin choisi est vide.
    #[error("le chemin du dossier de travail est vide")]
    CheminVide,
    /// Le chemin choisi est un fichier.
    #[error("« {} » est un fichier, pas un dossier : choisissez un dossier", .0.display())]
    EstUnFichier(PathBuf),
    /// On ne peut pas écrire dans le dossier.
    #[error("impossible d'écrire dans « {} » : {source}. Choisissez un dossier où vous avez le droit d'écrire", .chemin.display())]
    NonInscriptible {
        /// Dossier testé.
        chemin: PathBuf,
        /// Erreur d'origine.
        #[source]
        source: std::io::Error,
    },
    /// Erreur du système de fichiers.
    #[error("{contexte} : {source}")]
    Io {
        /// Ce qu'on essayait de faire.
        contexte: String,
        /// Erreur d'origine.
        #[source]
        source: std::io::Error,
    },
}

fn io(contexte: impl Into<String>) -> impl FnOnce(std::io::Error) -> ErreurReglages {
    let contexte = contexte.into();
    move |source| ErreurReglages::Io { contexte, source }
}

/// Lit `reglages.json` dans `dossier_config`. Fichier absent : réglages par défaut.
///
/// # Erreurs
///
/// JSON invalide ou de forme inattendue (le fichier n'est jamais écrasé), erreur disque.
pub fn lire(dossier_config: impl AsRef<Path>) -> Result<Reglages, ErreurReglages> {
    let chemin = dossier_config.as_ref().join(FICHIER_REGLAGES);
    let texte = match fs::read_to_string(&chemin) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Reglages::default()),
        Err(e) => return Err(io(format!("lecture de {}", chemin.display()))(e)),
    };
    let valeur: Value = serde_json::from_str(&texte).map_err(|e| ErreurReglages::JsonInvalide {
        chemin: chemin.clone(),
        ligne: e.line(),
        colonne: e.column(),
        message: e.to_string(),
    })?;
    serde_json::from_value(valeur).map_err(|e| ErreurReglages::ContenuInvalide(e.to_string()))
}

/// Écrit `reglages.json` dans `dossier_config` (créé au besoin), de façon atomique : fichier
/// temporaire dans le même dossier, puis renommage. JSON indenté, saut de ligne final.
pub fn ecrire(dossier_config: impl AsRef<Path>, reglages: &Reglages) -> Result<(), ErreurReglages> {
    let dossier = dossier_config.as_ref();
    let cible = dossier.join(FICHIER_REGLAGES);
    let contexte = format!("écriture de {}", cible.display());
    fs::create_dir_all(dossier).map_err(io(contexte.clone()))?;
    let mut texte = serde_json::to_string_pretty(reglages)
        .map_err(|e| ErreurReglages::ContenuInvalide(e.to_string()))?;
    texte.push('\n');
    let mut temporaire = tempfile::NamedTempFile::new_in(dossier).map_err(io(contexte.clone()))?;
    temporaire
        .write_all(texte.as_bytes())
        .and_then(|()| temporaire.as_file().sync_all())
        .map_err(io(contexte.clone()))?;
    temporaire
        .persist(&cible)
        .map_err(|e| io(contexte)(e.error))?;
    Ok(())
}

/// Suffixe du fichier de réglages mis de côté parce qu'illisible.
pub const SUFFIXE_ILLISIBLE: &str = ".illisible";

/// Si `reglages.json` existe mais ne se lit pas, le renomme en `reglages.json.illisible`
/// (en écrasant un ancien `.illisible`) pour ne jamais le perdre sans trace.
/// Renvoie `true` s'il a été mis de côté.
pub fn mettre_de_cote_si_illisible(
    dossier_config: impl AsRef<Path>,
) -> Result<bool, ErreurReglages> {
    let dossier = dossier_config.as_ref();
    if !matches!(
        lire(dossier),
        Err(ErreurReglages::JsonInvalide { .. } | ErreurReglages::ContenuInvalide(_))
    ) {
        return Ok(false);
    }
    let source = dossier.join(FICHIER_REGLAGES);
    let cible = dossier.join(format!("{FICHIER_REGLAGES}{SUFFIXE_ILLISIBLE}"));
    let contexte = format!("mise de côté de {}", source.display());
    // Sous Windows, `rename` n'écrase pas : on retire l'ancien d'abord.
    match fs::remove_file(&cible) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(io(contexte)(e)),
    }
    fs::rename(&source, &cible).map_err(io(contexte))?;
    Ok(true)
}

impl Reglages {
    /// Faut-il passer l'onboarding ? Oui s'il est marqué fait, ou si un dossier de travail est déjà
    /// choisi : une installation existante n'a rien à se faire imposer.
    pub fn onboarding_fait(&self) -> bool {
        self.onboarding_termine
            || self
                .dossier_travail
                .as_deref()
                .is_some_and(|d| !d.as_os_str().is_empty())
    }
}

/// Choisit l'agent à lancer : le préféré s'il est trouvé, sinon Claude Code, puis Codex, puis Gemini.
pub fn choisir_agent(trouves: &[AgentTrouve], prefere: Option<GenreAgent>) -> Option<&AgentTrouve> {
    prefere
        .into_iter()
        .chain(GenreAgent::TOUS)
        .find_map(|genre| trouves.iter().find(|a| a.genre == genre))
}

/// Dossier de travail proposé : `documents/Champ Libre`.
pub fn dossier_travail_par_defaut(documents: &Path) -> PathBuf {
    documents.join(NOM_DOSSIER_PAR_DEFAUT)
}

/// Prépare le dossier de travail : le crée s'il manque (avec ses parents), puis `projets/`,
/// `marques/` et `templates/` s'ils manquent. Ne touche jamais au contenu existant.
/// Renvoie le chemin canonique (sans préfixe `\\?\` sous Windows).
///
/// # Erreurs
///
/// Chemin vide, chemin qui est un fichier, dossier où l'on ne peut pas écrire, erreur disque.
pub fn preparer_dossier_travail(chemin: impl AsRef<Path>) -> Result<PathBuf, ErreurReglages> {
    let chemin = chemin.as_ref();
    if chemin.as_os_str().is_empty() {
        return Err(ErreurReglages::CheminVide);
    }
    if chemin.is_file() {
        return Err(ErreurReglages::EstUnFichier(chemin.to_path_buf()));
    }
    fs::create_dir_all(chemin).map_err(|source| {
        if source.kind() == std::io::ErrorKind::PermissionDenied {
            ErreurReglages::NonInscriptible {
                chemin: chemin.to_path_buf(),
                source,
            }
        } else {
            ErreurReglages::Io {
                contexte: format!("création du dossier {}", chemin.display()),
                source,
            }
        }
    })?;
    // Test d'écriture : un fichier temporaire, supprimé aussitôt à sa fermeture.
    tempfile::Builder::new()
        .prefix(".champ-test-")
        .tempfile_in(chemin)
        .map_err(|source| ErreurReglages::NonInscriptible {
            chemin: chemin.to_path_buf(),
            source,
        })?;
    for sous in SOUS_DOSSIERS_TRAVAIL {
        let d = chemin.join(sous);
        fs::create_dir_all(&d).map_err(io(format!("création du dossier {}", d.display())))?;
    }
    dunce::canonicalize(chemin).map_err(io(format!("lecture du chemin {}", chemin.display())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fichier_absent_donne_les_defauts() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(lire(t.path()).unwrap(), Reglages::default());
        assert_eq!(lire(t.path().join("absent")).unwrap(), Reglages::default());
    }

    #[test]
    fn aller_retour_et_dossier_cree() {
        let t = tempfile::tempdir().unwrap();
        let config = t.path().join("a").join("config");
        let r = Reglages {
            dossier_travail: Some(PathBuf::from("/x/Champ Libre")),
            ..Reglages::default()
        };
        ecrire(&config, &r).unwrap();
        assert_eq!(lire(&config).unwrap(), r);
        let brut = fs::read_to_string(config.join(FICHIER_REGLAGES)).unwrap();
        assert!(brut.ends_with("}\n"));
        assert_eq!(fs::read_dir(&config).unwrap().count(), 1);
    }

    #[test]
    fn champs_inconnus_conserves() {
        let t = tempfile::tempdir().unwrap();
        fs::write(
            t.path().join(FICHIER_REGLAGES),
            r#"{"theme":"sombre","futur":{"a":[1]}}"#,
        )
        .unwrap();
        let mut r = lire(t.path()).unwrap();
        assert_eq!(r.dossier_travail, None);
        r.dossier_travail = Some(PathBuf::from("/d"));
        ecrire(t.path(), &r).unwrap();
        let v: Value =
            serde_json::from_str(&fs::read_to_string(t.path().join(FICHIER_REGLAGES)).unwrap())
                .unwrap();
        assert_eq!(v["theme"], json!("sombre"));
        assert_eq!(v["futur"], json!({"a":[1]}));
        assert_eq!(v["dossier_travail"], json!("/d"));
    }

    #[test]
    fn affichage_projet_par_defaut_puis_aller_retour_en_snake_case() {
        let t = tempfile::tempdir().unwrap();
        // Absent du fichier : plein fond.
        fs::write(t.path().join(FICHIER_REGLAGES), r#"{"theme":"sombre"}"#).unwrap();
        let mut r = lire(t.path()).unwrap();
        assert_eq!(r.affichage_projet, AffichageProjet::PleinFond);

        r.affichage_projet = AffichageProjet::CoteACote;
        ecrire(t.path(), &r).unwrap();
        let v: Value =
            serde_json::from_str(&fs::read_to_string(t.path().join(FICHIER_REGLAGES)).unwrap())
                .unwrap();
        assert_eq!(v["affichage_projet"], json!("cote_a_cote"));
        assert_eq!(v["theme"], json!("sombre"));
        assert_eq!(
            lire(t.path()).unwrap().affichage_projet,
            AffichageProjet::CoteACote
        );

        // Valeur inconnue : le fichier est jugé invalide, jamais écrasé.
        fs::write(
            t.path().join(FICHIER_REGLAGES),
            r#"{"affichage_projet":"autre"}"#,
        )
        .unwrap();
        assert!(matches!(
            lire(t.path()).unwrap_err(),
            ErreurReglages::ContenuInvalide(_)
        ));
    }

    #[test]
    fn json_invalide_ne_touche_pas_au_fichier() {
        let t = tempfile::tempdir().unwrap();
        let texte = "{\n  \"dossier_travail\": \n  oups\n}";
        fs::write(t.path().join(FICHIER_REGLAGES), texte).unwrap();
        let e = lire(t.path()).unwrap_err();
        assert!(matches!(e, ErreurReglages::JsonInvalide { ligne: 3, .. }));
        assert!(e.to_string().contains("n'a pas été modifié"));
        assert_eq!(
            fs::read_to_string(t.path().join(FICHIER_REGLAGES)).unwrap(),
            texte
        );

        fs::write(t.path().join(FICHIER_REGLAGES), r#"{"dossier_travail":3}"#).unwrap();
        assert!(matches!(
            lire(t.path()).unwrap_err(),
            ErreurReglages::ContenuInvalide(_)
        ));
    }

    #[test]
    fn fichier_illisible_mis_de_cote() {
        let t = tempfile::tempdir().unwrap();
        // Rien à mettre de côté : absent, puis valide.
        assert!(!mettre_de_cote_si_illisible(t.path()).unwrap());
        fs::write(t.path().join(FICHIER_REGLAGES), "{}").unwrap();
        assert!(!mettre_de_cote_si_illisible(t.path()).unwrap());

        let ill = t.path().join("reglages.json.illisible");
        fs::write(&ill, "tout ancien").unwrap();
        fs::write(t.path().join(FICHIER_REGLAGES), "oups").unwrap();
        assert!(mettre_de_cote_si_illisible(t.path()).unwrap());
        assert!(!t.path().join(FICHIER_REGLAGES).exists());
        assert_eq!(fs::read_to_string(&ill).unwrap(), "oups");
    }

    #[test]
    fn plafond_mensuel_absent_puis_aller_retour() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join(FICHIER_REGLAGES), r#"{"theme":"sombre"}"#).unwrap();
        let mut r = lire(t.path()).unwrap();
        assert_eq!(r.plafond_mensuel, None);
        ecrire(t.path(), &r).unwrap();
        let brut = fs::read_to_string(t.path().join(FICHIER_REGLAGES)).unwrap();
        assert!(!brut.contains("plafond"));

        r.plafond_mensuel = Some(crate::budget::PLAFOND_MENSUEL_SUGGERE);
        ecrire(t.path(), &r).unwrap();
        let brut = fs::read_to_string(t.path().join(FICHIER_REGLAGES)).unwrap();
        assert!(brut.contains(r#""plafond_mensuel": 30000000"#));
        assert!(brut.contains("sombre"));
        assert_eq!(
            lire(t.path()).unwrap().plafond_mensuel,
            Some(Montant(30_000_000))
        );
    }

    #[test]
    fn onboarding_absent_puis_termine_et_ancienne_installation() {
        let t = tempfile::tempdir().unwrap();
        // Ancien fichier sans le champ : pas fait tant qu'aucun dossier n'est choisi.
        fs::write(t.path().join(FICHIER_REGLAGES), r#"{"theme":"sombre"}"#).unwrap();
        let mut r = lire(t.path()).unwrap();
        assert!(!r.onboarding_termine && !r.onboarding_fait());
        ecrire(t.path(), &r).unwrap();
        assert!(!fs::read_to_string(t.path().join(FICHIER_REGLAGES))
            .unwrap()
            .contains("onboarding"));

        r.onboarding_termine = true;
        ecrire(t.path(), &r).unwrap();
        let relu = lire(t.path()).unwrap();
        assert!(relu.onboarding_termine && relu.onboarding_fait());

        // Installation existante : un dossier de travail suffit.
        let ancienne = Reglages {
            dossier_travail: Some(PathBuf::from("/d")),
            ..Reglages::default()
        };
        assert!(!ancienne.onboarding_termine && ancienne.onboarding_fait());
    }

    #[test]
    fn dossier_par_defaut() {
        assert_eq!(
            dossier_travail_par_defaut(Path::new("/home/a/Documents")),
            Path::new("/home/a/Documents").join("Champ Libre")
        );
    }

    #[test]
    fn preparation_cree_dossier_parents_et_sous_dossiers() {
        let t = tempfile::tempdir().unwrap();
        let voulu = t.path().join("x").join("y").join("Champ Libre");
        let retenu = preparer_dossier_travail(&voulu).unwrap();
        assert_eq!(retenu, dunce::canonicalize(&voulu).unwrap());
        for d in SOUS_DOSSIERS_TRAVAIL {
            assert!(voulu.join(d).is_dir(), "{d}");
        }
        assert!(!voulu.join("AGENTS.md").exists());
        // Pas de fichier de test oublié.
        assert_eq!(fs::read_dir(&voulu).unwrap().count(), 3);
    }

    #[test]
    fn preparation_respecte_le_contenu_existant() {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join("projets").join("client")).unwrap();
        fs::write(t.path().join("projets").join("client").join("a.txt"), "a").unwrap();
        fs::write(t.path().join("notes.md"), "mes notes").unwrap();
        preparer_dossier_travail(t.path()).unwrap();
        preparer_dossier_travail(t.path()).unwrap();
        assert_eq!(
            fs::read_to_string(t.path().join("projets/client/a.txt")).unwrap(),
            "a"
        );
        assert_eq!(
            fs::read_to_string(t.path().join("notes.md")).unwrap(),
            "mes notes"
        );
        assert!(t.path().join("marques").is_dir());
        assert!(t.path().join("templates").is_dir());
    }

    #[test]
    fn preparation_refuse_un_fichier_et_un_chemin_vide() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("fichier");
        fs::write(&f, "x").unwrap();
        let e = preparer_dossier_travail(&f).unwrap_err();
        assert!(matches!(e, ErreurReglages::EstUnFichier(_)));
        assert!(e.to_string().contains("est un fichier"));
        // Un fichier au milieu du chemin : impossible à créer, erreur claire.
        assert!(preparer_dossier_travail(f.join("sous")).is_err());
        assert!(matches!(
            preparer_dossier_travail("").unwrap_err(),
            ErreurReglages::CheminVide
        ));
    }

    #[cfg(unix)]
    #[test]
    fn preparation_refuse_un_dossier_non_inscriptible() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("lecture");
        fs::create_dir(&d).unwrap();
        fs::set_permissions(&d, fs::Permissions::from_mode(0o555)).unwrap();
        let resultat = preparer_dossier_travail(&d);
        fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
        // Root passe outre les droits : on ne vérifie que si le refus a eu lieu.
        if let Err(e) = resultat {
            assert!(matches!(e, ErreurReglages::NonInscriptible { .. }));
            assert!(e.to_string().contains("impossible d'écrire"));
        }
    }

    fn agent(genre: GenreAgent) -> AgentTrouve {
        AgentTrouve {
            genre,
            executable: PathBuf::from("x"),
            version: None,
        }
    }

    #[test]
    fn choix_de_l_agent() {
        let tous = [
            agent(GenreAgent::Gemini),
            agent(GenreAgent::Codex),
            agent(GenreAgent::ClaudeCode),
        ];
        let genre = |a: Option<&AgentTrouve>| a.map(|a| a.genre);
        // Ordre par défaut : Claude Code, Codex, Gemini.
        assert_eq!(
            genre(choisir_agent(&tous, None)),
            Some(GenreAgent::ClaudeCode)
        );
        assert_eq!(
            genre(choisir_agent(&tous[..2], None)),
            Some(GenreAgent::Codex)
        );
        assert_eq!(
            genre(choisir_agent(&tous[..1], None)),
            Some(GenreAgent::Gemini)
        );
        // Le préféré passe avant, s'il est là.
        assert_eq!(
            genre(choisir_agent(&tous, Some(GenreAgent::Gemini))),
            Some(GenreAgent::Gemini)
        );
        // Préféré absent : on retombe sur l'ordre par défaut.
        assert_eq!(
            genre(choisir_agent(&tous[..2], Some(GenreAgent::ClaudeCode))),
            Some(GenreAgent::Codex)
        );
        assert!(choisir_agent(&[], Some(GenreAgent::Codex)).is_none());
    }

    #[test]
    fn reglages_sans_le_champ_agent_et_aller_retour() {
        let t = tempfile::tempdir().unwrap();
        fs::write(
            t.path().join(FICHIER_REGLAGES),
            r#"{"dossier_travail":"/d","affichage_projet":"plein_fond"}"#,
        )
        .unwrap();
        let mut r = lire(t.path()).unwrap();
        assert_eq!(r.agent, None);
        ecrire(t.path(), &r).unwrap();
        let brut = fs::read_to_string(t.path().join(FICHIER_REGLAGES)).unwrap();
        assert!(!brut.contains("agent"));

        r.agent = Some(GenreAgent::Codex);
        ecrire(t.path(), &r).unwrap();
        let brut = fs::read_to_string(t.path().join(FICHIER_REGLAGES)).unwrap();
        assert!(brut.contains(r#""agent": "codex""#));
        assert_eq!(lire(t.path()).unwrap().agent, Some(GenreAgent::Codex));
    }
}
