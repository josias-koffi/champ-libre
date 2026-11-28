//! Consignes de l'agent : `AGENTS.md` et `CLAUDE.md` à la racine du dossier de travail (L2.6).
//!
//! Chaque fichier écrit finit par un marqueur HTML qui porte l'empreinte du texte qui le précède.
//! Si l'empreinte ne correspond plus, la personne a modifié le fichier : on n'y touche jamais.

use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

const MODELE_AGENTS: &str = include_str!("consignes/agents.md");
const MODELE_CLAUDE: &str =
    "Les consignes de l'agent sont dans `AGENTS.md`, lis-les d'abord.\n\n@AGENTS.md\n";

const FICHIER_AGENTS: &str = "AGENTS.md";
const FICHIER_CLAUDE: &str = "CLAUDE.md";

const DEBUT_MARQUEUR: &str = "<!-- champ-libre consignes v";
const VERSION_MODELE: u32 = 1;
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

fn traiter(dossier: &Path, nom: &str, corps: &str) -> Result<EtatConsignes, ErreurConsignes> {
    let voulu = avec_marqueur(corps);
    let chemin = dossier.join(nom);
    let actuel = match std::fs::read(&chemin) {
        Ok(octets) => octets,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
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

/// Écrit `AGENTS.md` et `CLAUDE.md` à la racine du dossier de travail, sans écraser ce que la personne a touché.
pub fn ecrire_consignes(dossier_travail: &Path) -> Result<BilanConsignes, ErreurConsignes> {
    if !dossier_travail.is_dir() {
        return Err(ErreurConsignes::DossierIntrouvable(
            dossier_travail.to_path_buf(),
        ));
    }
    Ok(BilanConsignes {
        agents_md: traiter(dossier_travail, FICHIER_AGENTS, MODELE_AGENTS)?,
        claude_md: traiter(dossier_travail, FICHIER_CLAUDE, MODELE_CLAUDE)?,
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
        let b = ecrire_consignes(d.path()).unwrap();
        assert_eq!(b.agents_md, EtatConsignes::AJour);
        assert_eq!(b.claude_md, EtatConsignes::AJour);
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
            "demande_tout",
            "propose_et_attends",
            "fais_et_montre",
            "projet.json",
            ".champ/",
        ] {
            assert!(MODELE_AGENTS.contains(mot), "manque : {mot}");
        }
        assert!(MODELE_AGENTS.lines().count() <= 60);
    }

    #[test]
    fn dossier_inexistant_donne_une_erreur_claire() {
        let d = tempfile::tempdir().unwrap();
        let e = ecrire_consignes(&d.path().join("absent")).unwrap_err();
        assert!(matches!(e, ErreurConsignes::DossierIntrouvable(_)));
        assert!(e.to_string().contains("n'existe pas"));
    }
}
