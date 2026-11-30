//! Consignes de l'agent (L2.6, L3.8) : `AGENTS.md` et `CLAUDE.md` à la racine du dossier de travail, le guide
//! HyperFrames dans `.champ-libre/hyperframes.md` et la skill `.claude/skills/hyperframes/SKILL.md`.
//!
//! Chaque fichier écrit finit par un marqueur HTML qui porte l'empreinte du texte qui le précède.
//! Si l'empreinte ne correspond plus, la personne a modifié le fichier : on n'y touche jamais.

use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

const MODELE_AGENTS: &str = include_str!("consignes/agents.md");
const MODELE_CLAUDE: &str =
    "Les consignes de l'agent sont dans `AGENTS.md`, lis-les d'abord.\n\n@AGENTS.md\n";

const MODELE_GUIDE_HYPERFRAMES: &str = include_str!("consignes/hyperframes.md");
const MODELE_SKILL_HYPERFRAMES: &str = include_str!("consignes/skill-hyperframes.md");

const FICHIER_AGENTS: &str = "AGENTS.md";
const FICHIER_CLAUDE: &str = "CLAUDE.md";
/// Dossier caché : invisible dans l'arborescence de l'app, lisible par tous les agents.
const FICHIER_GUIDE_HYPERFRAMES: &str = ".champ-libre/hyperframes.md";
const FICHIER_SKILL_HYPERFRAMES: &str = ".claude/skills/hyperframes/SKILL.md";

const DEBUT_MARQUEUR: &str = "<!-- champ-libre consignes v";
const VERSION_MODELE: u32 = 5;
const SEPARATEUR_EMPREINTE: &str = " · empreinte ";

/// Ce qui s'est passé pour un fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EtatConsignes {
    /// Le fichier n'existait pas : il vient d'être écrit.
    Ecrites,
    /// Le fichier est celui de l'app, déjà à jour.
    AJour,
    /// Le fichier est celui de l'app, mais ancien : il a été remplacé.
    MisesAJour,
    /// La personne l'a modifié ou écrit : on n'y a pas touché.
    GardeesCarModifiees,
}

/// Bilan, fichier par fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BilanConsignes {
    pub agents_md: EtatConsignes,
    pub claude_md: EtatConsignes,
    /// `.champ-libre/hyperframes.md`.
    pub guide_hyperframes: EtatConsignes,
    /// `.claude/skills/hyperframes/SKILL.md`.
    pub skill_hyperframes: EtatConsignes,
}

#[derive(Debug, thiserror::Error)]
pub enum ErreurConsignes {
    #[error("le dossier de travail « {} » n'existe pas", .0.display())]
    DossierIntrouvable(PathBuf),
    #[error("{contexte} : {source}")]
    Io {
        contexte: String,
        #[source]
        source: std::io::Error,
    },
}

fn io(contexte: impl Into<String>) -> impl FnOnce(std::io::Error) -> ErreurConsignes {
    let contexte = contexte.into();
    move |source| ErreurConsignes::Io { contexte, source }
}

fn empreinte(octets: &[u8]) -> String {
    Sha256::digest(octets)
        .iter()
        .map(|o| format!("{o:02x}"))
        .collect()
}

/// Texte complet à écrire : le corps (fins de ligne `\n`), puis le marqueur.
fn avec_marqueur(corps: &str) -> String {
    let corps = corps.replace("\r\n", "\n");
    let marqueur = format!(
        "{DEBUT_MARQUEUR}{VERSION_MODELE}{SEPARATEUR_EMPREINTE}{} -->\n",
        empreinte(corps.as_bytes())
    );
    format!("{corps}{marqueur}")
}

/// Sépare le corps du marqueur et dit si l'empreinte correspond au corps.
/// `None` : pas de marqueur lisible.
fn corps_si_intact(contenu: &[u8]) -> Option<&[u8]> {
    let texte = std::str::from_utf8(contenu).ok()?;
    let sans_fin = texte.strip_suffix('\n').unwrap_or(texte);
    let debut_ligne = sans_fin.rfind('\n').map_or(0, |i| i + 1);
    let ligne = &sans_fin[debut_ligne..];
    let reste = ligne.strip_prefix(DEBUT_MARQUEUR)?.strip_suffix(" -->")?;
    let (_version, attendue) = reste.split_once(SEPARATEUR_EMPREINTE)?;
    let corps = &contenu[..debut_ligne];
    (empreinte(corps) == attendue).then_some(corps)
}

fn ecrire_atomique(dossier: &Path, nom: &str, texte: &str) -> Result<(), ErreurConsignes> {
    let contexte = format!("écriture de {nom}");
    let mut temporaire = tempfile::NamedTempFile::new_in(dossier).map_err(io(contexte.clone()))?;
    temporaire
        .write_all(texte.as_bytes())
        .map_err(io(contexte.clone()))?;
    temporaire
        .as_file()
        .sync_all()
        .map_err(io(contexte.clone()))?;
    temporaire
        .persist(dossier.join(nom))
        .map_err(|e| ErreurConsignes::Io {
            contexte,
            source: e.error,
        })?;
    Ok(())
}

/// `nom` est un chemin relatif au dossier de travail, avec des `/` ; les dossiers manquants sont créés.
fn traiter(racine: &Path, nom: &str, corps: &str) -> Result<EtatConsignes, ErreurConsignes> {
    let voulu = avec_marqueur(corps);
    let chemin = nom.split('/').fold(racine.to_path_buf(), |c, p| c.join(p));
    let dossier = chemin.parent().unwrap_or(racine);
    let nom = chemin
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(nom)
        .to_owned();
    let nom = nom.as_str();
    let actuel = match std::fs::read(&chemin) {
        Ok(octets) => octets,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(dossier)
                .map_err(io(format!("création de {}", dossier.display())))?;
            ecrire_atomique(dossier, nom, &voulu)?;
            return Ok(EtatConsignes::Ecrites);
        }
        Err(e) => return Err(io(format!("lecture de {nom}"))(e)),
    };
    if actuel == voulu.as_bytes() {
        return Ok(EtatConsignes::AJour);
    }
    if corps_si_intact(&actuel).is_none() {
        return Ok(EtatConsignes::GardeesCarModifiees);
    }
    ecrire_atomique(dossier, nom, &voulu)?;
    Ok(EtatConsignes::MisesAJour)
}

/// Écrit les consignes dans le dossier de travail, sans écraser ce que la personne a touché.
pub fn ecrire_consignes(dossier_travail: &Path) -> Result<BilanConsignes, ErreurConsignes> {
    if !dossier_travail.is_dir() {
        return Err(ErreurConsignes::DossierIntrouvable(
            dossier_travail.to_path_buf(),
        ));
    }
    Ok(BilanConsignes {
        agents_md: traiter(dossier_travail, FICHIER_AGENTS, MODELE_AGENTS)?,
        claude_md: traiter(dossier_travail, FICHIER_CLAUDE, MODELE_CLAUDE)?,
        guide_hyperframes: traiter(
            dossier_travail,
            FICHIER_GUIDE_HYPERFRAMES,
            MODELE_GUIDE_HYPERFRAMES,
        )?,
        skill_hyperframes: traiter(
            dossier_travail,
            FICHIER_SKILL_HYPERFRAMES,
            MODELE_SKILL_HYPERFRAMES,
        )?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lire(d: &Path, nom: &str) -> String {
        std::fs::read_to_string(d.join(nom)).unwrap()
    }

    #[test]
    fn absent_est_ecrit_puis_a_jour() {
        let d = tempfile::tempdir().unwrap();
        let b = ecrire_consignes(d.path()).unwrap();
        assert_eq!(b.agents_md, EtatConsignes::Ecrites);
        assert_eq!(b.claude_md, EtatConsignes::Ecrites);
        assert_eq!(b.guide_hyperframes, EtatConsignes::Ecrites);
        assert_eq!(b.skill_hyperframes, EtatConsignes::Ecrites);
        let b = ecrire_consignes(d.path()).unwrap();
        assert_eq!(b.agents_md, EtatConsignes::AJour);
        assert_eq!(b.claude_md, EtatConsignes::AJour);
        assert_eq!(b.guide_hyperframes, EtatConsignes::AJour);
        assert_eq!(b.skill_hyperframes, EtatConsignes::AJour);
        let agents = lire(d.path(), FICHIER_AGENTS);
        assert!(agents.lines().last().unwrap().starts_with(DEBUT_MARQUEUR));
        assert!(!agents.contains('\r'));
    }

    #[test]
    fn fichier_modifie_est_garde() {
        let d = tempfile::tempdir().unwrap();
        ecrire_consignes(d.path()).unwrap();
        let modifie = format!(
            "{}\nMa règle à moi.\n",
            lire(d.path(), FICHIER_AGENTS).trim_end()
        );
        std::fs::write(d.path().join(FICHIER_AGENTS), &modifie).unwrap();
        let b = ecrire_consignes(d.path()).unwrap();
        assert_eq!(b.agents_md, EtatConsignes::GardeesCarModifiees);
        assert_eq!(b.claude_md, EtatConsignes::AJour);
        assert_eq!(lire(d.path(), FICHIER_AGENTS), modifie);
    }

    #[test]
    fn corps_modifie_avec_marqueur_garde() {
        let d = tempfile::tempdir().unwrap();
        ecrire_consignes(d.path()).unwrap();
        let modifie = lire(d.path(), FICHIER_AGENTS).replace("Tu proposes", "Tu imposes");
        std::fs::write(d.path().join(FICHIER_AGENTS), &modifie).unwrap();
        let b = ecrire_consignes(d.path()).unwrap();
        assert_eq!(b.agents_md, EtatConsignes::GardeesCarModifiees);
        assert_eq!(lire(d.path(), FICHIER_AGENTS), modifie);
    }

    #[test]
    fn marqueur_supprime_est_garde() {
        let d = tempfile::tempdir().unwrap();
        ecrire_consignes(d.path()).unwrap();
        let agents = lire(d.path(), FICHIER_AGENTS);
        let sans: String = agents
            .lines()
            .filter(|l| !l.starts_with(DEBUT_MARQUEUR))
            .map(|l| format!("{l}\n"))
            .collect();
        std::fs::write(d.path().join(FICHIER_AGENTS), &sans).unwrap();
        let b = ecrire_consignes(d.path()).unwrap();
        assert_eq!(b.agents_md, EtatConsignes::GardeesCarModifiees);
        assert_eq!(lire(d.path(), FICHIER_AGENTS), sans);
    }

    #[test]
    fn fichier_de_la_personne_sans_marqueur_est_garde() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join(FICHIER_CLAUDE), "Mes consignes.\n").unwrap();
        let b = ecrire_consignes(d.path()).unwrap();
        assert_eq!(b.claude_md, EtatConsignes::GardeesCarModifiees);
        assert_eq!(lire(d.path(), FICHIER_CLAUDE), "Mes consignes.\n");
    }

    #[test]
    fn ancienne_version_intacte_est_mise_a_jour() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            d.path().join(FICHIER_AGENTS),
            avec_marqueur("# Ancien texte\n"),
        )
        .unwrap();
        let b = ecrire_consignes(d.path()).unwrap();
        assert_eq!(b.agents_md, EtatConsignes::MisesAJour);
        assert_eq!(lire(d.path(), FICHIER_AGENTS), avec_marqueur(MODELE_AGENTS));
        assert_eq!(
            ecrire_consignes(d.path()).unwrap().agents_md,
            EtatConsignes::AJour
        );
    }

    #[test]
    fn claude_md_renvoie_a_agents_md() {
        let d = tempfile::tempdir().unwrap();
        ecrire_consignes(d.path()).unwrap();
        assert!(lire(d.path(), FICHIER_CLAUDE)
            .lines()
            .any(|l| l == "@AGENTS.md"));
    }

    #[test]
    fn le_texte_cite_outils_et_niveaux() {
        for mot in [
            "projet_lire",
            "proposer_plan",
            "demander_choix",
            "transcription_lire",
            "demande_tout",
            "propose_et_attends",
            "fais_et_montre",
            "projet.json",
            ".champ/",
        ] {
            assert!(MODELE_AGENTS.contains(mot), "manque : {mot}");
        }
        assert!(MODELE_AGENTS.lines().count() <= 165);
    }

    #[test]
    fn agents_md_explique_la_generation() {
        for mot in [
            "## Générer (image, vidéo, voix)",
            "fournisseurs_lire",
            "generer",
            "voie gratuite",
            "raison",
            "sans insister",
            "sources/genere/",
            "../../sources/genere/",
            "essai court",
        ] {
            assert!(MODELE_AGENTS.contains(mot), "manque : {mot}");
        }
        // Le fichier reste court : la section ne dépasse pas une quinzaine de lignes.
        let section = MODELE_AGENTS
            .split("## Générer (image, vidéo, voix)")
            .nth(1)
            .and_then(|s| s.split("\n## ").next())
            .unwrap();
        assert!(
            section.lines().count() <= 16,
            "{} lignes",
            section.lines().count()
        );
    }

    #[test]
    fn agents_md_explique_les_marques() {
        for mot in [
            "## Marques",
            "marque_lire",
            "marque_proposer",
            "regle_proposer",
            "../../marque/logo.svg",
            "../../marque/polices.css",
            "charte/",
            "marques/",
            "N'invente jamais",
        ] {
            assert!(MODELE_AGENTS.contains(mot), "manque : {mot}");
        }
    }

    #[test]
    fn agents_md_explique_la_composition() {
        for mot in [
            "scenes/16x9",
            "scenes/9x16",
            "scenes/1x1",
            "scenes/4x5",
            "sources/",
            "rendre",
            "apercu_afficher",
            ".champ-libre/hyperframes.md",
        ] {
            assert!(MODELE_AGENTS.contains(mot), "manque : {mot}");
        }
    }

    #[test]
    fn agents_md_explique_partir_d_une_video() {
        for mot in [
            "## Partir d'une vidéo",
            "transcriptions/",
            "cible_s",
            "debut_s",
            "data-media-start",
            "scenes/clips/<nom>/index.html",
            "rendus/vN/clips/",
            "resume.md",
            "../../sources/x.mp4",
        ] {
            assert!(MODELE_AGENTS.contains(mot), "manque : {mot}");
        }
        assert!(!MODELE_AGENTS.contains("proxys/"));
    }

    #[test]
    fn agents_md_explique_texte_campagne_et_template() {
        for mot in [
            "## Partir d'une idée ou d'un texte",
            "voix_off",
            "generer_lot",
            "voix_proposer",
            "usage voix",
            "voie gratuite",
            "## Faire une campagne",
            "proposer_campagne",
            "scenes/carrousel/",
            "scenes/image/",
            "un seul `rendre` complet",
            "## Partir d'un template",
            "template_lire",
            "au lieu de le forcer",
            "template_proposer",
        ] {
            assert!(MODELE_AGENTS.contains(mot), "manque : {mot}");
        }
    }

    #[test]
    fn le_guide_explique_image_et_carrousel() {
        for mot in [
            "## 15. Image et carrousel",
            "scenes/carrousel/index.html",
            "1080×1350",
            "une seconde par diapositive",
            "milieu de la seconde",
        ] {
            assert!(MODELE_GUIDE_HYPERFRAMES.contains(mot), "manque : {mot}");
        }
    }

    #[test]
    fn les_quatre_fichiers_sont_crees_aux_bons_endroits() {
        let d = tempfile::tempdir().unwrap();
        ecrire_consignes(d.path()).unwrap();
        for chemin in [
            "AGENTS.md",
            "CLAUDE.md",
            ".champ-libre/hyperframes.md",
            ".claude/skills/hyperframes/SKILL.md",
        ] {
            let texte = lire(d.path(), chemin);
            assert!(
                texte.lines().last().unwrap().starts_with(DEBUT_MARQUEUR),
                "marqueur absent de {chemin}"
            );
            assert!(corps_si_intact(texte.as_bytes()).is_some(), "{chemin}");
        }
    }

    #[test]
    fn la_skill_a_un_frontmatter_valide_en_tete() {
        let d = tempfile::tempdir().unwrap();
        ecrire_consignes(d.path()).unwrap();
        let skill = lire(d.path(), FICHIER_SKILL_HYPERFRAMES);
        let mut lignes = skill.lines();
        assert_eq!(lignes.next(), Some("---"));
        let entete: Vec<&str> = lignes.by_ref().take_while(|l| *l != "---").collect();
        assert!(entete.contains(&"name: hyperframes"));
        let description = entete
            .iter()
            .find_map(|l| l.strip_prefix("description: "))
            .expect("description manquante");
        assert!(description.len() > 40 && description.contains("À utiliser"));
        assert!(skill.contains(".champ-libre/hyperframes.md"));
        assert!(skill.lines().last().unwrap().starts_with(DEBUT_MARQUEUR));
    }

    #[test]
    fn longueurs_dans_les_limites() {
        let guide = MODELE_GUIDE_HYPERFRAMES.lines().count();
        assert!((150..=350).contains(&guide), "guide : {guide} lignes");
        assert!(MODELE_SKILL_HYPERFRAMES.lines().count() <= 60);
    }

    #[test]
    fn fichiers_modifies_gardes_pour_guide_et_skill() {
        let d = tempfile::tempdir().unwrap();
        ecrire_consignes(d.path()).unwrap();
        for chemin in [FICHIER_GUIDE_HYPERFRAMES, FICHIER_SKILL_HYPERFRAMES] {
            let modifie = format!("{}\nMa note.\n", lire(d.path(), chemin).trim_end());
            std::fs::write(d.path().join(chemin), &modifie).unwrap();
        }
        let b = ecrire_consignes(d.path()).unwrap();
        assert_eq!(b.guide_hyperframes, EtatConsignes::GardeesCarModifiees);
        assert_eq!(b.skill_hyperframes, EtatConsignes::GardeesCarModifiees);
        assert_eq!(b.agents_md, EtatConsignes::AJour);
        assert!(lire(d.path(), FICHIER_GUIDE_HYPERFRAMES).ends_with("Ma note.\n"));
    }

    #[test]
    fn guide_et_skill_anciens_et_intacts_sont_mis_a_jour() {
        let d = tempfile::tempdir().unwrap();
        for chemin in [FICHIER_GUIDE_HYPERFRAMES, FICHIER_SKILL_HYPERFRAMES] {
            let p = d.path().join(chemin);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, avec_marqueur("ancien\n")).unwrap();
        }
        let b = ecrire_consignes(d.path()).unwrap();
        assert_eq!(b.guide_hyperframes, EtatConsignes::MisesAJour);
        assert_eq!(b.skill_hyperframes, EtatConsignes::MisesAJour);
        assert_eq!(
            lire(d.path(), FICHIER_GUIDE_HYPERFRAMES),
            avec_marqueur(MODELE_GUIDE_HYPERFRAMES)
        );
    }

    #[test]
    fn dossier_inexistant_donne_une_erreur_claire() {
        let d = tempfile::tempdir().unwrap();
        let e = ecrire_consignes(&d.path().join("absent")).unwrap_err();
        assert!(matches!(e, ErreurConsignes::DossierIntrouvable(_)));
        assert!(e.to_string().contains("n'existe pas"));
    }
}
