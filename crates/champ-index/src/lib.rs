//! Index SQLite (FTS5) des projets, marques et transcriptions : un simple cache, reconstruit depuis le disque.
//!
//! Le disque fait foi. La base peut être supprimée sans perte : [`Index::reconstruire`] la remplit de
//! nouveau. La crate reçoit seulement un chemin de fichier ; le choix du dossier de cache de l'app se fait
//! au câblage.
//!
//! Les chemins stockés sont relatifs à la racine du dossier de travail, avec `/` comme séparateur sur tous
//! les systèmes.

use std::fs;
use std::path::{Path, PathBuf};

use champ_core::projet::{self, FICHIER_PROJET};
use rusqlite::{params, Connection, Transaction};
use serde::Serialize;

/// Version du schéma. Si la version enregistrée diffère, tout est supprimé puis recréé (c'est un cache).
const VERSION_SCHEMA: i64 = 1;

/// Erreurs de l'index.
#[derive(Debug, thiserror::Error)]
pub enum ErreurIndex {
    /// Erreur renvoyée par SQLite.
    #[error("erreur de la base d'index : {0}")]
    Base(#[from] rusqlite::Error),
    /// Erreur de lecture sur le disque.
    #[error("lecture impossible de « {chemin} » : {source}")]
    Disque {
        /// Chemin concerné.
        chemin: PathBuf,
        /// Erreur d'origine.
        source: std::io::Error,
    },
}

/// Résultat d'une opération de l'index.
pub type ResultatIndex<T> = Result<T, ErreurIndex>;

/// Un projet trouvé par [`Index::chercher`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Resultat {
    /// Chemin du projet relatif à la racine, séparateur `/`.
    pub chemin_relatif: String,
    /// Nom du projet.
    pub nom: String,
    /// Marque du projet, si elle est renseignée.
    pub marque: Option<String>,
    /// Extrait de la zone qui correspond, mots trouvés entre `[` et `]`.
    pub extrait: String,
}

/// Index de recherche des projets.
pub struct Index {
    conn: Connection,
}

impl Index {
    /// Ouvre (ou crée) l'index dans un fichier, en mode WAL.
    pub fn ouvrir(chemin_fichier: &Path) -> ResultatIndex<Self> {
        Self::ouvrir_version(chemin_fichier, VERSION_SCHEMA)
    }

    /// Crée un index en mémoire (tests).
    pub fn en_memoire() -> ResultatIndex<Self> {
        let conn = Connection::open_in_memory()?;
        Self::preparer(conn, VERSION_SCHEMA)
    }

    fn ouvrir_version(chemin_fichier: &Path, version: i64) -> ResultatIndex<Self> {
        let conn = Connection::open(chemin_fichier)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::preparer(conn, version)
    }

    /// Vérifie la version du schéma ; recrée tout si elle diffère.
    fn preparer(conn: Connection, version: i64) -> ResultatIndex<Self> {
        let enregistree: Option<i64> = conn
            .query_row("SELECT version FROM meta LIMIT 1", [], |l| l.get(0))
            .ok();
        if enregistree != Some(version) {
            conn.execute_batch(
                "DROP TABLE IF EXISTS meta;
                 DROP TABLE IF EXISTS projets_fts;
                 DROP TABLE IF EXISTS transcriptions_fts;
                 DROP TABLE IF EXISTS projets;
                 CREATE TABLE meta (version INTEGER NOT NULL);
                 CREATE TABLE projets (
                     chemin_relatif TEXT PRIMARY KEY,
                     nom TEXT NOT NULL,
                     marque TEXT,
                     dossier_parent TEXT NOT NULL,
                     mis_a_jour INTEGER NOT NULL
                 );
                 CREATE VIRTUAL TABLE projets_fts USING fts5(
                     nom, marque, dossier_parent,
                     tokenize = 'unicode61 remove_diacritics 2'
                 );
                 CREATE VIRTUAL TABLE transcriptions_fts USING fts5(
                     chemin_projet UNINDEXED, source UNINDEXED, texte,
                     tokenize = 'unicode61 remove_diacritics 2'
                 );",
            )?;
            conn.execute("INSERT INTO meta (version) VALUES (?1)", [version])?;
        }
        Ok(Self { conn })
    }

    /// Vide l'index et le remplit depuis le disque, en une transaction.
    ///
    /// Un dossier est un projet s'il contient `projet.json`. On ne descend pas dans un projet et on ignore
    /// les dossiers cachés.
    pub fn reconstruire(&mut self, racine: &Path) -> ResultatIndex<()> {
        let mut trouves = Vec::new();
        parcourir(racine, "", &mut trouves)?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM projets_fts", [])?;
        tx.execute("DELETE FROM projets", [])?;
        for chemin in &trouves {
            let (nom, marque) = lire_projet(&racine.join(chemin), chemin);
            inserer(&tx, chemin, &nom, marque.as_deref())?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Indexe (ou met à jour) un projet en relisant son `projet.json`. Si le fichier n'existe plus, le
    /// projet est retiré de l'index.
    pub fn indexer_projet(&mut self, racine: &Path, chemin_relatif: &str) -> ResultatIndex<()> {
        let chemin = normaliser(chemin_relatif);
        if chemin.is_empty() {
            return Ok(());
        }
        let dossier = racine.join(&chemin);
        if !dossier.join(FICHIER_PROJET).is_file() {
            return self.retirer(&chemin);
        }
        let (nom, marque) = lire_projet(&dossier, &chemin);
        let tx = self.conn.transaction()?;
        inserer(&tx, &chemin, &nom, marque.as_deref())?;
        tx.commit()?;
        Ok(())
    }

    /// Retire un projet, et tout ce qui est dessous : un dossier supprimé emporte ses projets.
    pub fn retirer(&mut self, chemin_relatif: &str) -> ResultatIndex<()> {
        let chemin = normaliser(chemin_relatif);
        let tx = self.conn.transaction()?;
        retirer_sous(&tx, &chemin)?;
        tx.commit()?;
        Ok(())
    }

    /// Renomme ou déplace un dossier : tous les chemins dessous changent de préfixe. Les projets
    /// concernés sont relus dans `racine` (à leur nouvel emplacement) pour rafraîchir nom et marque ; ceux
    /// qu'on ne peut pas relire gardent leurs valeurs.
    pub fn renommer(&mut self, racine: &Path, de: &str, vers: &str) -> ResultatIndex<()> {
        let de = normaliser(de);
        let vers = normaliser(vers);
        if de.is_empty() || vers.is_empty() || de == vers {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        let concernes: Vec<(String, String, Option<String>)> = {
            let mut req = tx.prepare(
                "SELECT chemin_relatif, nom, marque FROM projets
                 WHERE chemin_relatif = ?1
                    OR substr(chemin_relatif, 1, length(?1) + 1) = ?1 || '/'",
            )?;
            let lignes = req.query_map([&de], |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?)))?;
            lignes.collect::<Result<_, _>>()?
        };
        retirer_sous(&tx, &de)?;
        for (ancien, nom, marque) in concernes {
            let nouveau = format!("{vers}{}", &ancien[de.len()..]);
            let dossier = racine.join(&nouveau);
            if dossier.join(FICHIER_PROJET).is_file() {
                let (n, m) = lire_projet(&dossier, &nouveau);
                inserer(&tx, &nouveau, &n, m.as_deref())?;
            } else {
                inserer(&tx, &nouveau, &nom, marque.as_deref())?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Cherche des projets. Chaque mot de la saisie est un terme préfixe (« camp print » trouve
    /// « Campagne printemps ») ; accents et casse sont ignorés. La saisie est toujours traitée comme du
    /// texte : aucune saisie ne provoque d'erreur. Résultats triés par pertinence.
    pub fn chercher(&self, texte: &str, limite: usize) -> ResultatIndex<Vec<Resultat>> {
        let Some(requete) = requete_fts(texte) else {
            return Ok(Vec::new());
        };
        let mut req = self.conn.prepare(
            "SELECT p.chemin_relatif, p.nom, p.marque,
                    snippet(projets_fts, -1, '[', ']', '…', 12)
             FROM projets_fts
             JOIN projets p ON p.rowid = projets_fts.rowid
             WHERE projets_fts MATCH ?1
             ORDER BY bm25(projets_fts), p.chemin_relatif
             LIMIT ?2",
        )?;
        let lignes = req.query_map(params![requete, limite as i64], |l| {
            Ok(Resultat {
                chemin_relatif: l.get(0)?,
                nom: l.get(1)?,
                marque: l.get(2)?,
                extrait: l.get(3)?,
            })
        })?;
        Ok(lignes.collect::<Result<_, _>>()?)
    }
}

/// Transforme la saisie en requête FTS5 : chaque mot devient un terme entre guillemets, avec préfixe.
fn requete_fts(texte: &str) -> Option<String> {
    let termes: Vec<String> = texte
        .split_whitespace()
        .filter(|m| m.chars().any(char::is_alphanumeric))
        .map(|m| format!("\"{}\"*", m.replace('"', "\"\"")))
        .collect();
    (!termes.is_empty()).then(|| termes.join(" "))
}

/// Chemin relatif propre : séparateurs `/`, sans `/` en bout.
fn normaliser(chemin: &str) -> String {
    chemin.replace('\\', "/").trim_matches('/').to_string()
}

fn nom_du_dossier(chemin: &str) -> &str {
    chemin.rsplit('/').next().unwrap_or(chemin)
}

fn parent_de(chemin: &str) -> &str {
    chemin.rsplit_once('/').map_or("", |(p, _)| p)
}

/// Lit nom et marque via `champ-core` ; en cas d'absence ou d'erreur de lecture, le nom est celui du dossier.
fn lire_projet(dossier: &Path, chemin: &str) -> (String, Option<String>) {
    let (nom, marque) = projet::lire(dossier).map_or((None, None), |p| (Some(p.nom), p.marque));
    let nom = nom
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| nom_du_dossier(chemin).to_string());
    let marque = marque.filter(|m| !m.trim().is_empty());
    (nom, marque)
}

/// Parcourt le disque : liste les chemins relatifs des projets, triés.
fn parcourir(dossier: &Path, prefixe: &str, trouves: &mut Vec<String>) -> ResultatIndex<()> {
    let erreur = |source| ErreurIndex::Disque {
        chemin: dossier.to_path_buf(),
        source,
    };
    let mut enfants = Vec::new();
    for entree in fs::read_dir(dossier).map_err(erreur)? {
        let entree = entree.map_err(erreur)?;
        // `file_type` ne suit pas les liens symboliques : pas de boucle possible.
        if !entree.file_type().map_err(erreur)?.is_dir() {
            continue;
        }
        let Some(nom) = entree.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if nom.starts_with('.') {
            continue;
        }
        enfants.push((nom, entree.path()));
    }
    enfants.sort();
    for (nom, chemin) in enfants {
        let relatif = if prefixe.is_empty() {
            nom
        } else {
            format!("{prefixe}/{nom}")
        };
        if chemin.join(FICHIER_PROJET).is_file() {
            trouves.push(relatif);
        } else if let Err(e) = parcourir(&chemin, &relatif, trouves) {
            // Un sous-dossier illisible (droits) ne doit pas faire échouer tout l'index.
            if !matches!(&e, ErreurIndex::Disque { source, .. } if source.kind() == std::io::ErrorKind::PermissionDenied)
            {
                return Err(e);
            }
        }
    }
    Ok(())
}

/// Insère ou met à jour un projet et sa ligne FTS (même `rowid`).
fn inserer(
    tx: &Transaction,
    chemin: &str,
    nom: &str,
    marque: Option<&str>,
) -> rusqlite::Result<()> {
    let parent = parent_de(chemin);
    let maintenant = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    tx.execute(
        "INSERT INTO projets (chemin_relatif, nom, marque, dossier_parent, mis_a_jour)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(chemin_relatif) DO UPDATE SET
             nom = ?2, marque = ?3, dossier_parent = ?4, mis_a_jour = ?5",
        params![chemin, nom, marque, parent, maintenant],
    )?;
    let rowid: i64 = tx.query_row(
        "SELECT rowid FROM projets WHERE chemin_relatif = ?1",
        [chemin],
        |l| l.get(0),
    )?;
    tx.execute("DELETE FROM projets_fts WHERE rowid = ?1", [rowid])?;
    tx.execute(
        "INSERT INTO projets_fts (rowid, nom, marque, dossier_parent) VALUES (?1, ?2, ?3, ?4)",
        params![rowid, nom, marque.unwrap_or(""), parent],
    )?;
    Ok(())
}

/// Retire le chemin et tout ce qui est dessous.
fn retirer_sous(tx: &Transaction, chemin: &str) -> rusqlite::Result<()> {
    let condition = "chemin_relatif = ?1 OR substr(chemin_relatif, 1, length(?1) + 1) = ?1 || '/'";
    tx.execute(
        &format!(
            "DELETE FROM projets_fts WHERE rowid IN (SELECT rowid FROM projets WHERE {condition})"
        ),
        [chemin],
    )?;
    tx.execute(&format!("DELETE FROM projets WHERE {condition}"), [chemin])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn projet(racine: &Path, chemin: &str, json: &str) {
        let d = racine.join(chemin);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(FICHIER_PROJET), json).unwrap();
    }

    fn arbre() -> TempDir {
        let t = TempDir::new().unwrap();
        let r = t.path();
        projet(
            r,
            "acme/Campagne",
            r#"{"nom":"Campagne printemps","marque":"Acme","autre":1}"#,
        );
        projet(r, "acme/ecole", r#"{"nom":"École de danse"}"#);
        projet(r, "solo", r#"{"nom":"Film seul"}"#);
        projet(r, "cassé", "{pas du json");
        projet(r, "sans-nom", r#"{"marque":"X"}"#);
        // imbriqué dans un projet : ignoré
        projet(r, "solo/dedans", r#"{"nom":"Intrus"}"#);
        // dossier caché : ignoré
        projet(r, ".cache/fantome", r#"{"nom":"Fantôme"}"#);
        t
    }

    fn index(t: &TempDir) -> Index {
        let mut i = Index::en_memoire().unwrap();
        i.reconstruire(t.path()).unwrap();
        i
    }

    fn chemins(i: &Index, q: &str) -> Vec<String> {
        i.chercher(q, 20)
            .unwrap()
            .into_iter()
            .map(|r| r.chemin_relatif)
            .collect()
    }

    #[test]
    fn reconstruction_imbriques_et_json_invalide() {
        let t = arbre();
        let i = index(&t);
        assert_eq!(chemins(&i, "intrus"), Vec::<String>::new());
        assert_eq!(chemins(&i, "fantome"), Vec::<String>::new());
        // json invalide : nom du dossier
        let r = i.chercher("cassé", 5).unwrap();
        assert_eq!(r[0].nom, "cassé");
        // nom manquant : `champ-core` refuse le fichier, on retombe sur le nom du dossier (marque perdue)
        let r = i.chercher("sans", 5).unwrap();
        assert_eq!(r[0].nom, "sans-nom");
        assert_eq!(r[0].marque, None);
        let n: i64 = i
            .conn
            .query_row("SELECT count(*) FROM projets", [], |l| l.get(0))
            .unwrap();
        assert_eq!(n, 5);
    }

    #[test]
    fn recherche_par_prefixe_et_par_client() {
        let i = index(&arbre());
        assert_eq!(chemins(&i, "camp print"), ["acme/Campagne"]);
        assert_eq!(chemins(&i, "Acme").len(), 2); // marque + dossier parent
        let r = i.chercher("camp", 5).unwrap();
        assert!(r[0].extrait.contains("[Camp"), "{}", r[0].extrait);
        assert!(i.chercher("", 5).unwrap().is_empty());
        assert!(i.chercher("   ", 5).unwrap().is_empty());
    }

    #[test]
    fn accents_ignores() {
        let i = index(&arbre());
        assert_eq!(chemins(&i, "ecole"), ["acme/ecole"]);
        assert_eq!(chemins(&i, "ÉCOLE"), ["acme/ecole"]);
    }

    #[test]
    fn saisies_hostiles() {
        let i = index(&arbre());
        for q in [
            "\"",
            "*",
            "NEAR(",
            "a OR",
            ":",
            "^",
            "(",
            ")",
            "AND",
            "OR NOT",
            "nom:camp",
            "\"camp",
            "camp*",
            "-camp",
            "NEAR(a b)",
            "a AND",
            "''",
            "\\",
            "%",
            "x\"y",
            "🙂",
            "{",
            "[",
        ] {
            i.chercher(q, 10).unwrap_or_else(|e| panic!("{q:?} : {e}"));
        }
        // « OR » est du texte : il faut aussi le trouver (ET entre les mots).
        assert!(chemins(&i, "camp OR").is_empty());
    }

    #[test]
    fn retrait_dun_dossier_parent() {
        let t = arbre();
        let mut i = index(&t);
        i.retirer("acme").unwrap();
        assert!(chemins(&i, "campagne").is_empty());
        assert!(chemins(&i, "ecole").is_empty());
        assert_eq!(chemins(&i, "film"), ["solo"]);
        let n: i64 = i
            .conn
            .query_row("SELECT count(*) FROM projets_fts", [], |l| l.get(0))
            .unwrap();
        assert_eq!(n, 3);
    }

    #[test]
    fn retrait_ne_touche_pas_un_nom_voisin() {
        let t = TempDir::new().unwrap();
        projet(t.path(), "ab/p", r#"{"nom":"Un"}"#);
        projet(t.path(), "abc/p", r#"{"nom":"Deux"}"#);
        let mut i = index(&t);
        i.retirer("ab").unwrap();
        assert_eq!(chemins(&i, "deux"), ["abc/p"]);
    }

    #[test]
    fn renommage_dun_dossier_client() {
        let t = arbre();
        let mut i = index(&t);
        fs::rename(t.path().join("acme"), t.path().join("globex")).unwrap();
        i.renommer(t.path(), "acme", "globex").unwrap();
        assert_eq!(chemins(&i, "camp"), ["globex/Campagne"]);
        assert_eq!(chemins(&i, "globex").len(), 2); // trouvé par le dossier parent
        assert_eq!(chemins(&i, "ecole"), ["globex/ecole"]);
        assert!(i
            .chercher("acme", 5)
            .unwrap()
            .iter()
            .all(|r| r.marque.as_deref() == Some("Acme")));
        assert_eq!(chemins(&i, "acme"), ["globex/Campagne"]); // la marque reste « Acme »
    }

    #[test]
    fn indexation_incrementale() {
        let t = arbre();
        let mut i = index(&t);
        projet(t.path(), "neuf", r#"{"nom":"Nouveauté"}"#);
        i.indexer_projet(t.path(), "neuf").unwrap();
        assert_eq!(chemins(&i, "nouv"), ["neuf"]);
        projet(t.path(), "neuf", r#"{"nom":"Rebaptisé"}"#);
        i.indexer_projet(t.path(), "neuf").unwrap();
        assert!(chemins(&i, "nouv").is_empty());
        assert_eq!(chemins(&i, "rebap"), ["neuf"]);
        fs::remove_dir_all(t.path().join("neuf")).unwrap();
        i.indexer_projet(t.path(), "neuf").unwrap();
        assert!(chemins(&i, "rebap").is_empty());
    }

    #[test]
    fn changement_de_version_reconstruit() {
        let t = arbre();
        let fichier = t.path().join("cache.db");
        {
            let mut i = Index::ouvrir_version(&fichier, 1).unwrap();
            i.reconstruire(t.path()).unwrap();
            assert!(!i.chercher("film", 5).unwrap().is_empty());
        }
        {
            // même version : le contenu est conservé
            let i = Index::ouvrir_version(&fichier, 1).unwrap();
            assert!(!i.chercher("film", 5).unwrap().is_empty());
        }
        let i = Index::ouvrir_version(&fichier, 2).unwrap();
        assert!(i.chercher("film", 5).unwrap().is_empty());
        let v: i64 = i
            .conn
            .query_row("SELECT version FROM meta", [], |l| l.get(0))
            .unwrap();
        assert_eq!(v, 2);
    }
}
