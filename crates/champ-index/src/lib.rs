//! Index SQLite (FTS5) des projets, marques, templates et transcriptions : un simple cache, reconstruit depuis le disque.
//!
//! Le disque fait foi. La base peut être supprimée sans perte : [`Index::reconstruire`] la remplit de
//! nouveau. La crate reçoit seulement un chemin de fichier ; le choix du dossier de cache de l'app se fait
//! au câblage.
//!
//! Les chemins stockés sont relatifs à la racine du dossier de travail, avec `/` comme séparateur sur tous
//! les systèmes.

use std::fs;
use std::path::{Path, PathBuf};

use champ_core::marques::{Marque, DOSSIER_MARQUES, FICHIER_MARQUE};
use champ_core::projet::{self, FICHIER_PROJET};
use champ_core::templates::{Template, DOSSIER_TEMPLATES, FICHIER_TEMPLATE};
use rusqlite::{params, Connection, Transaction};
use serde::{Deserialize, Serialize};

/// Version du schéma. Si la version enregistrée diffère, tout est supprimé puis recréé (c'est un cache).
const VERSION_SCHEMA: i64 = 4;

/// Durée visée d'un passage, en secondes : on coupe à la fin d'une phrase passé le minimum, et de force
/// passé le maximum.
const PASSAGE_MIN_S: f64 = 10.0;
const PASSAGE_MAX_S: f64 = 15.0;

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

/// Une marque trouvée par [`Index::chercher_marques`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResultatMarque {
    /// Dossier de la marque relatif à la racine, séparateur `/` (ex. `marques/atelier-lumen`).
    pub dossier: String,
    /// Nom affiché de la marque.
    pub nom: String,
    /// Extrait de la zone qui correspond, mots trouvés entre `[` et `]`.
    pub extrait: String,
}

/// Un template trouvé par [`Index::chercher_templates`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResultatTemplate {
    /// Dossier du template relatif à la racine, séparateur `/` (ex. `templates/serie-formation`).
    pub dossier: String,
    /// Nom affiché du template.
    pub nom: String,
    /// Extrait de la zone qui correspond, mots trouvés entre `[` et `]`.
    pub extrait: String,
}

/// Un passage de transcription trouvé par [`Index::chercher_passages`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Passage {
    /// Chemin du projet relatif à la racine, séparateur `/`.
    pub chemin_projet: String,
    /// Nom du projet.
    pub nom: String,
    /// Source, relative à `sources/` du projet (ex. `a/b.mp4`).
    pub source: String,
    /// Début du passage dans la source, en secondes.
    pub debut_s: f64,
    /// Extrait du passage, mots trouvés entre `[` et `]`.
    pub extrait: String,
}

/// Sous-ensemble d'une transcription (`champ-transcribe`) : on ne lit que ce qui sert à chercher, sans
/// dépendre de la crate (et de son moteur) ; les champs en plus sont ignorés.
#[derive(Deserialize)]
struct TranscriptionLue {
    mots: Vec<MotLu>,
}

#[derive(Deserialize)]
struct MotLu {
    texte: String,
    debut_s: f64,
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
                 DROP TABLE IF EXISTS passages_fts;
                 DROP TABLE IF EXISTS projets;
                 DROP TABLE IF EXISTS marques_fts;
                 DROP TABLE IF EXISTS marques;
                 DROP TABLE IF EXISTS templates_fts;
                 DROP TABLE IF EXISTS templates;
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
                 CREATE TABLE marques (
                     dossier TEXT PRIMARY KEY,
                     nom TEXT NOT NULL,
                     ton TEXT,
                     regles TEXT NOT NULL,
                     nb_regles_actives INTEGER NOT NULL,
                     couleurs TEXT NOT NULL,
                     polices TEXT NOT NULL,
                     mis_a_jour INTEGER NOT NULL
                 );
                 CREATE VIRTUAL TABLE marques_fts USING fts5(
                     nom, dossier_nom, ton, regles, couleurs, polices,
                     tokenize = 'unicode61 remove_diacritics 2'
                 );
                 CREATE TABLE templates (
                     dossier TEXT PRIMARY KEY,
                     nom TEXT NOT NULL,
                     description TEXT NOT NULL,
                     notes TEXT NOT NULL,
                     emplacements TEXT NOT NULL,
                     mis_a_jour INTEGER NOT NULL
                 );
                 CREATE VIRTUAL TABLE templates_fts USING fts5(
                     nom, dossier_nom, description, notes, emplacements,
                     tokenize = 'unicode61 remove_diacritics 2'
                 );
                 CREATE VIRTUAL TABLE passages_fts USING fts5(
                     chemin_projet UNINDEXED, source UNINDEXED, debut_s UNINDEXED, texte,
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
    /// les dossiers cachés. `racine` est le dossier de travail : les marques sont lues dans
    /// `racine/marques/<dossier>/marque.json` (voir [`Index::reconstruire_marques`]).
    pub fn reconstruire(&mut self, racine: &Path) -> ResultatIndex<()> {
        let mut trouves = Vec::new();
        parcourir(racine, "", &mut trouves)?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM projets_fts", [])?;
        tx.execute("DELETE FROM projets", [])?;
        tx.execute("DELETE FROM passages_fts", [])?;
        for chemin in &trouves {
            let (nom, marque) = lire_projet(&racine.join(chemin), chemin);
            inserer(&tx, chemin, &nom, marque.as_deref())?;
            indexer_passages_projet(&tx, racine, chemin)?;
        }
        remplir_marques(&tx, &racine.join(DOSSIER_MARQUES))?;
        remplir_templates(&tx, &racine.join(DOSSIER_TEMPLATES))?;
        tx.commit()?;
        Ok(())
    }

    /// Vide la table des marques et la remplit depuis `dossier_marques` (le dossier qui contient les
    /// dossiers de marques, normalement `<dossier de travail>/marques`). Les projets ne sont pas touchés.
    /// Un dossier absent donne simplement un index de marques vide. Les marques sont toujours stockées
    /// sous `marques/<dossier>`.
    pub fn reconstruire_marques(&mut self, dossier_marques: &Path) -> ResultatIndex<()> {
        let tx = self.conn.transaction()?;
        remplir_marques(&tx, dossier_marques)?;
        tx.commit()?;
        Ok(())
    }

    /// Indexe (ou met à jour) une marque en relisant son `marque.json` dans `racine/marques/<dossier>`.
    /// `dossier` s'écrit `atelier-lumen` ou `marques/atelier-lumen`. Si le fichier a disparu ou est
    /// illisible, la marque est retirée de l'index, sans erreur.
    pub fn indexer_marque(&mut self, racine: &Path, dossier: &str) -> ResultatIndex<()> {
        let Some(dossier) = dossier_marque(dossier) else {
            return Ok(());
        };
        let fichier = racine
            .join(DOSSIER_MARQUES)
            .join(nom_du_dossier(&dossier))
            .join(FICHIER_MARQUE);
        let tx = self.conn.transaction()?;
        match lire_marque(&fichier) {
            Some(marque) => inserer_marque(&tx, &dossier, &marque)?,
            None => retirer_marque_tx(&tx, &dossier)?,
        }
        tx.commit()?;
        Ok(())
    }

    /// Retire une marque de l'index (`atelier-lumen` ou `marques/atelier-lumen`).
    pub fn retirer_marque(&mut self, dossier: &str) -> ResultatIndex<()> {
        let Some(dossier) = dossier_marque(dossier) else {
            return Ok(());
        };
        let tx = self.conn.transaction()?;
        retirer_marque_tx(&tx, &dossier)?;
        tx.commit()?;
        Ok(())
    }

    /// Vide la table des templates et la remplit depuis `dossier_templates` (normalement
    /// `<dossier de travail>/templates`). Les projets et les marques ne sont pas touchés. Un dossier absent
    /// donne un index de templates vide. Les templates sont toujours stockés sous `templates/<dossier>`.
    pub fn reconstruire_templates(&mut self, dossier_templates: &Path) -> ResultatIndex<()> {
        let tx = self.conn.transaction()?;
        remplir_templates(&tx, dossier_templates)?;
        tx.commit()?;
        Ok(())
    }

    /// Indexe (ou met à jour) un template en relisant son `template.json` dans
    /// `racine/templates/<dossier>`. `dossier` s'écrit `serie-formation` ou `templates/serie-formation`.
    /// Si le fichier a disparu ou est illisible, le template est retiré de l'index, sans erreur.
    pub fn indexer_template(&mut self, racine: &Path, dossier: &str) -> ResultatIndex<()> {
        let Some(dossier) = dossier_template(dossier) else {
            return Ok(());
        };
        let fichier = racine
            .join(DOSSIER_TEMPLATES)
            .join(nom_du_dossier(&dossier))
            .join(FICHIER_TEMPLATE);
        let tx = self.conn.transaction()?;
        match lire_template(&fichier) {
            Some(template) => inserer_template(&tx, &dossier, &template)?,
            None => retirer_template_tx(&tx, &dossier)?,
        }
        tx.commit()?;
        Ok(())
    }

    /// Retire un template de l'index (`serie-formation` ou `templates/serie-formation`).
    pub fn retirer_template(&mut self, dossier: &str) -> ResultatIndex<()> {
        let Some(dossier) = dossier_template(dossier) else {
            return Ok(());
        };
        let tx = self.conn.transaction()?;
        retirer_template_tx(&tx, &dossier)?;
        tx.commit()?;
        Ok(())
    }

    /// Cherche des templates par nom, nom de dossier, description, notes ou emplacements (identifiant,
    /// description, exemple). Mêmes règles de saisie que [`Index::chercher`] : préfixes, accents et casse
    /// ignorés, jamais d'erreur sur une saisie.
    pub fn chercher_templates(
        &self,
        texte: &str,
        limite: usize,
    ) -> ResultatIndex<Vec<ResultatTemplate>> {
        let Some(requete) = requete_fts(texte) else {
            return Ok(Vec::new());
        };
        let mut req = self.conn.prepare(
            "SELECT t.dossier, t.nom, snippet(templates_fts, -1, '[', ']', '…', 12)
             FROM templates_fts
             JOIN templates t ON t.rowid = templates_fts.rowid
             WHERE templates_fts MATCH ?1
             ORDER BY bm25(templates_fts), t.dossier
             LIMIT ?2",
        )?;
        let lignes = req.query_map(params![requete, limite as i64], |l| {
            Ok(ResultatTemplate {
                dossier: l.get(0)?,
                nom: l.get(1)?,
                extrait: l.get(2)?,
            })
        })?;
        Ok(lignes.collect::<Result<_, _>>()?)
    }

    /// Cherche des marques par nom, nom de dossier, ton, texte d'une règle (actives ou non), nom d'une
    /// couleur ou famille de police. Mêmes règles de saisie que [`Index::chercher`] : préfixes, accents et
    /// casse ignorés, jamais d'erreur sur une saisie.
    pub fn chercher_marques(
        &self,
        texte: &str,
        limite: usize,
    ) -> ResultatIndex<Vec<ResultatMarque>> {
        let Some(requete) = requete_fts(texte) else {
            return Ok(Vec::new());
        };
        let mut req = self.conn.prepare(
            "SELECT m.dossier, m.nom, snippet(marques_fts, -1, '[', ']', '…', 12)
             FROM marques_fts
             JOIN marques m ON m.rowid = marques_fts.rowid
             WHERE marques_fts MATCH ?1
             ORDER BY bm25(marques_fts), m.dossier
             LIMIT ?2",
        )?;
        let lignes = req.query_map(params![requete, limite as i64], |l| {
            Ok(ResultatMarque {
                dossier: l.get(0)?,
                nom: l.get(1)?,
                extrait: l.get(2)?,
            })
        })?;
        Ok(lignes.collect::<Result<_, _>>()?)
    }

    /// Projets rattachés à une marque : ceux dont le champ `marque` de `projet.json` vaut le nom du
    /// dossier de la marque (ex. `atelier-lumen`), ou son nom affiché, casse et accents ignorés.
    /// `nom_ou_dossier` accepte le nom affiché, le nom du dossier ou `marques/<dossier>`. Si la marque
    /// n'est pas dans l'index, on compare simplement la valeur donnée. Triés par chemin ; `extrait` est vide.
    pub fn projets_de_la_marque(&self, nom_ou_dossier: &str) -> ResultatIndex<Vec<Resultat>> {
        let saisie = nom_ou_dossier.replace('\\', "/");
        let saisie = saisie.trim_matches('/');
        let saisie = saisie
            .strip_prefix(&format!("{DOSSIER_MARQUES}/"))
            .unwrap_or(saisie);
        let mut valeurs = vec![replier(saisie)];
        let mut req = self.conn.prepare("SELECT dossier, nom FROM marques")?;
        let marques =
            req.query_map([], |l| Ok((l.get::<_, String>(0)?, l.get::<_, String>(1)?)))?;
        for marque in marques {
            let (dossier, nom) = marque?;
            let slug = replier(nom_du_dossier(&dossier));
            let nom = replier(&nom);
            if valeurs.contains(&slug) || valeurs.contains(&nom) {
                valeurs.push(slug);
                valeurs.push(nom);
            }
        }
        let mut req = self.conn.prepare(
            "SELECT chemin_relatif, nom, marque FROM projets
             WHERE marque IS NOT NULL ORDER BY chemin_relatif",
        )?;
        let lignes = req.query_map([], |l| {
            Ok(Resultat {
                chemin_relatif: l.get(0)?,
                nom: l.get(1)?,
                marque: l.get(2)?,
                extrait: String::new(),
            })
        })?;
        let mut trouves = Vec::new();
        for ligne in lignes {
            let ligne = ligne?;
            if ligne
                .marque
                .as_deref()
                .is_some_and(|m| valeurs.contains(&replier(m)))
            {
                trouves.push(ligne);
            }
        }
        Ok(trouves)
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
        indexer_passages_projet(&tx, racine, &chemin)?;
        tx.commit()?;
        Ok(())
    }

    /// Réindexe les passages d'une seule transcription (`source` relative à `sources/`, ex. `clip.mov`),
    /// à la fin d'un travail de transcription. Si le fichier a disparu ou est illisible, les passages de
    /// cette source sont retirés. Sans effet si le projet n'est pas dans l'index.
    pub fn indexer_transcription(
        &mut self,
        racine: &Path,
        chemin_projet: &str,
        source: &str,
    ) -> ResultatIndex<()> {
        let chemin = normaliser(chemin_projet);
        let source = normaliser(source);
        let connu: bool = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM projets WHERE chemin_relatif = ?1)",
            [&chemin],
            |l| l.get(0),
        )?;
        if !connu || source.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        indexer_passages_source(&tx, racine, &chemin, &source)?;
        tx.commit()?;
        Ok(())
    }

    /// Cherche des mots prononcés dans les transcriptions : renvoie les passages (projet, source,
    /// timecode de début, extrait), les plus pertinents d'abord. Mêmes règles de saisie que
    /// [`Index::chercher`] : préfixes, accents et casse ignorés, jamais d'erreur sur une saisie.
    pub fn chercher_passages(&self, texte: &str, limite: usize) -> ResultatIndex<Vec<Passage>> {
        let Some(requete) = requete_fts(texte) else {
            return Ok(Vec::new());
        };
        let mut req = self.conn.prepare(
            "SELECT f.chemin_projet, p.nom, f.source, CAST(f.debut_s AS REAL),
                    snippet(passages_fts, 3, '[', ']', '…', 16)
             FROM passages_fts f
             JOIN projets p ON p.chemin_relatif = f.chemin_projet
             WHERE passages_fts MATCH ?1
             ORDER BY bm25(passages_fts), f.chemin_projet, f.source, CAST(f.debut_s AS REAL)
             LIMIT ?2",
        )?;
        let lignes = req.query_map(params![requete, limite as i64], |l| {
            Ok(Passage {
                chemin_projet: l.get(0)?,
                nom: l.get(1)?,
                source: l.get(2)?,
                debut_s: l.get(3)?,
                extrait: l.get(4)?,
            })
        })?;
        Ok(lignes.collect::<Result<_, _>>()?)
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
        // Les passages suivent le projet : seul le préfixe du chemin change.
        tx.execute(
            "UPDATE passages_fts SET chemin_projet = ?2 || substr(chemin_projet, length(?1) + 1)
             WHERE chemin_projet = ?1
                OR substr(chemin_projet, 1, length(?1) + 1) = ?1 || '/'",
            params![de, vers],
        )?;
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

/// Minuscules et sans accents courants, pour comparer des noms de marque.
fn replier(texte: &str) -> String {
    texte
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'ç' => 'c',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            c => c,
        })
        .collect()
}

/// `atelier-lumen` ou `marques/atelier-lumen` donne `marques/atelier-lumen` ; `None` si vide, caché ou
/// plus profond.
fn dossier_marque(dossier: &str) -> Option<String> {
    let d = normaliser(dossier);
    let d = d.strip_prefix(&format!("{DOSSIER_MARQUES}/")).unwrap_or(&d);
    (!d.is_empty() && !d.contains('/') && !d.starts_with('.'))
        .then(|| format!("{DOSSIER_MARQUES}/{d}"))
}

/// Lit un `marque.json` ; `None` s'il manque ou est illisible.
fn lire_marque(fichier: &Path) -> Option<Marque> {
    let texte = fs::read_to_string(fichier).ok()?;
    serde_json::from_str::<Marque>(&texte).ok()
}

/// Vide les marques et les relit depuis `dossier_marques`. Un dossier absent ou illisible : aucune marque.
fn remplir_marques(tx: &Transaction, dossier_marques: &Path) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM marques_fts", [])?;
    tx.execute("DELETE FROM marques", [])?;
    let Ok(entrees) = fs::read_dir(dossier_marques) else {
        return Ok(());
    };
    let mut noms: Vec<String> = entrees
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|n| !n.starts_with('.'))
        .collect();
    noms.sort();
    for nom in noms {
        if let Some(marque) = lire_marque(&dossier_marques.join(&nom).join(FICHIER_MARQUE)) {
            inserer_marque(tx, &format!("{DOSSIER_MARQUES}/{nom}"), &marque)?;
        }
    }
    Ok(())
}

/// Insère ou met à jour une marque et sa ligne FTS (même `rowid`). Toutes les règles sont indexées,
/// actives ou non ; le nombre de règles actives est gardé à part.
fn inserer_marque(tx: &Transaction, dossier: &str, marque: &Marque) -> rusqlite::Result<()> {
    let nom = if marque.nom.trim().is_empty() {
        nom_du_dossier(dossier)
    } else {
        marque.nom.trim()
    };
    let ton = marque
        .ton
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let regles = marque
        .regles
        .iter()
        .map(|r| r.texte.trim())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let actives = marque.regles.iter().filter(|r| r.active).count() as i64;
    let couleurs = marque
        .couleurs
        .iter()
        .map(|c| c.nom.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let polices = marque
        .polices
        .iter()
        .map(|p| p.famille.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let maintenant = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    tx.execute(
        "INSERT INTO marques (dossier, nom, ton, regles, nb_regles_actives, couleurs, polices, mis_a_jour)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(dossier) DO UPDATE SET
             nom = ?2, ton = ?3, regles = ?4, nb_regles_actives = ?5,
             couleurs = ?6, polices = ?7, mis_a_jour = ?8",
        params![dossier, nom, ton, regles, actives, couleurs, polices, maintenant],
    )?;
    let rowid: i64 = tx.query_row(
        "SELECT rowid FROM marques WHERE dossier = ?1",
        [dossier],
        |l| l.get(0),
    )?;
    tx.execute("DELETE FROM marques_fts WHERE rowid = ?1", [rowid])?;
    tx.execute(
        "INSERT INTO marques_fts (rowid, nom, dossier_nom, ton, regles, couleurs, polices)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            rowid,
            nom,
            nom_du_dossier(dossier),
            ton.unwrap_or(""),
            regles,
            couleurs,
            polices
        ],
    )?;
    Ok(())
}

fn retirer_marque_tx(tx: &Transaction, dossier: &str) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM marques_fts WHERE rowid IN (SELECT rowid FROM marques WHERE dossier = ?1)",
        [dossier],
    )?;
    tx.execute("DELETE FROM marques WHERE dossier = ?1", [dossier])?;
    Ok(())
}

/// `serie-formation` ou `templates/serie-formation` donne `templates/serie-formation` ; `None` si vide,
/// caché ou plus profond.
fn dossier_template(dossier: &str) -> Option<String> {
    let d = normaliser(dossier);
    let d = d
        .strip_prefix(&format!("{DOSSIER_TEMPLATES}/"))
        .unwrap_or(&d);
    (!d.is_empty() && !d.contains('/') && !d.starts_with('.'))
        .then(|| format!("{DOSSIER_TEMPLATES}/{d}"))
}

/// Lit un `template.json` ; `None` s'il manque ou est illisible.
fn lire_template(fichier: &Path) -> Option<Template> {
    let texte = fs::read_to_string(fichier).ok()?;
    serde_json::from_str::<Template>(&texte).ok()
}

/// Vide les templates et les relit depuis `dossier_templates`. Un dossier absent ou illisible : aucun template.
fn remplir_templates(tx: &Transaction, dossier_templates: &Path) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM templates_fts", [])?;
    tx.execute("DELETE FROM templates", [])?;
    let Ok(entrees) = fs::read_dir(dossier_templates) else {
        return Ok(());
    };
    let mut noms: Vec<String> = entrees
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|n| !n.starts_with('.'))
        .collect();
    noms.sort();
    for nom in noms {
        if let Some(template) = lire_template(&dossier_templates.join(&nom).join(FICHIER_TEMPLATE))
        {
            inserer_template(tx, &format!("{DOSSIER_TEMPLATES}/{nom}"), &template)?;
        }
    }
    Ok(())
}

/// Insère ou met à jour un template et sa ligne FTS (même `rowid`).
fn inserer_template(tx: &Transaction, dossier: &str, template: &Template) -> rusqlite::Result<()> {
    let nom = if template.nom.trim().is_empty() {
        nom_du_dossier(dossier)
    } else {
        template.nom.trim()
    };
    let description = template.description.trim();
    let notes = template.notes.as_deref().map_or("", str::trim);
    let emplacements = template
        .emplacements
        .iter()
        .map(|e| {
            let mut l = format!("{} {}", e.id.trim(), e.description.trim());
            if let Some(x) = e
                .exemple
                .as_deref()
                .map(str::trim)
                .filter(|x| !x.is_empty())
            {
                l.push(' ');
                l.push_str(x);
            }
            l
        })
        .collect::<Vec<_>>()
        .join("\n");
    let maintenant = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    tx.execute(
        "INSERT INTO templates (dossier, nom, description, notes, emplacements, mis_a_jour)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(dossier) DO UPDATE SET
             nom = ?2, description = ?3, notes = ?4, emplacements = ?5, mis_a_jour = ?6",
        params![dossier, nom, description, notes, emplacements, maintenant],
    )?;
    let rowid: i64 = tx.query_row(
        "SELECT rowid FROM templates WHERE dossier = ?1",
        [dossier],
        |l| l.get(0),
    )?;
    tx.execute("DELETE FROM templates_fts WHERE rowid = ?1", [rowid])?;
    tx.execute(
        "INSERT INTO templates_fts (rowid, nom, dossier_nom, description, notes, emplacements)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            rowid,
            nom,
            nom_du_dossier(dossier),
            description,
            notes,
            emplacements
        ],
    )?;
    Ok(())
}

fn retirer_template_tx(tx: &Transaction, dossier: &str) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM templates_fts WHERE rowid IN (SELECT rowid FROM templates WHERE dossier = ?1)",
        [dossier],
    )?;
    tx.execute("DELETE FROM templates WHERE dossier = ?1", [dossier])?;
    Ok(())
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
    tx.execute(
        "DELETE FROM passages_fts
         WHERE chemin_projet = ?1 OR substr(chemin_projet, 1, length(?1) + 1) = ?1 || '/'",
        [chemin],
    )?;
    Ok(())
}

/// Remplace tous les passages d'un projet par ceux des transcriptions présentes sur le disque.
fn indexer_passages_projet(tx: &Transaction, racine: &Path, chemin: &str) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM passages_fts WHERE chemin_projet = ?1",
        [chemin],
    )?;
    let dossier = racine.join(chemin).join("transcriptions");
    let mut sources = Vec::new();
    lister_transcriptions(&dossier, "", &mut sources);
    for source in sources {
        indexer_passages_source(tx, racine, chemin, &source)?;
    }
    Ok(())
}

/// Liste les sources transcrites (`a/b.mp4` pour `a/b.mp4.json`), en ignorant les dossiers cachés
/// (`.travail/`). Un dossier illisible est simplement sauté.
fn lister_transcriptions(dossier: &Path, prefixe: &str, sources: &mut Vec<String>) {
    let Ok(entrees) = fs::read_dir(dossier) else {
        return;
    };
    let mut noms: Vec<(String, bool)> = entrees
        .flatten()
        .filter_map(|e| {
            let nom = e.file_name().to_str()?.to_string();
            let type_ = e.file_type().ok()?;
            (!nom.starts_with('.') && (type_.is_dir() || type_.is_file()))
                .then(|| (nom, type_.is_dir()))
        })
        .collect();
    noms.sort();
    for (nom, est_dossier) in noms {
        let relatif = if prefixe.is_empty() {
            nom.clone()
        } else {
            format!("{prefixe}/{nom}")
        };
        if est_dossier {
            lister_transcriptions(&dossier.join(&nom), &relatif, sources);
        } else if let Some(source) = relatif.strip_suffix(".json").filter(|s| !s.is_empty()) {
            sources.push(source.to_string());
        }
    }
}

/// Remplace les passages d'une source. Fichier absent, illisible ou corrompu : plus de passages pour
/// cette source, sans erreur.
fn indexer_passages_source(
    tx: &Transaction,
    racine: &Path,
    chemin: &str,
    source: &str,
) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM passages_fts WHERE chemin_projet = ?1 AND source = ?2",
        [chemin, source],
    )?;
    let fichier = racine
        .join(chemin)
        .join("transcriptions")
        .join(format!("{source}.json"));
    let Some(lue) = fs::read(&fichier)
        .ok()
        .and_then(|o| serde_json::from_slice::<TranscriptionLue>(&o).ok())
    else {
        return Ok(());
    };
    for (debut, texte) in decouper(&lue.mots) {
        tx.execute(
            "INSERT INTO passages_fts (chemin_projet, source, debut_s, texte) VALUES (?1, ?2, ?3, ?4)",
            params![chemin, source, debut, texte],
        )?;
    }
    Ok(())
}

/// Découpe les mots en passages de 10 à 15 s : on coupe à la fin d'une phrase passé 10 s, et de force
/// à 15 s. Renvoie (début, texte) ; les mots vides sont ignorés.
fn decouper(mots: &[MotLu]) -> Vec<(f64, String)> {
    let mut passages = Vec::new();
    let mut debut = 0.0;
    let mut texte = String::new();
    for mot in mots {
        let t = mot.texte.trim();
        if t.is_empty() || !mot.debut_s.is_finite() {
            continue;
        }
        if !texte.is_empty() && mot.debut_s - debut >= PASSAGE_MAX_S {
            passages.push((debut, std::mem::take(&mut texte)));
        }
        if texte.is_empty() {
            debut = mot.debut_s;
        } else {
            texte.push(' ');
        }
        texte.push_str(t);
        if mot.debut_s - debut >= PASSAGE_MIN_S && t.ends_with(['.', '!', '?', '…']) {
            passages.push((debut, std::mem::take(&mut texte)));
        }
    }
    if !texte.is_empty() {
        passages.push((debut, texte));
    }
    passages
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

    fn transcription(racine: &Path, projet_: &str, fichier: &str, mots: &[(&str, f64)]) {
        let chemin = racine.join(projet_).join("transcriptions").join(fichier);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        let mots: Vec<String> = mots
            .iter()
            .map(|(t, d)| {
                format!(
                    r#"{{"texte":"{t}","debut_s":{d},"fin_s":{},"proba":0.9}}"#,
                    d + 0.3
                )
            })
            .collect();
        let json = format!(
            r#"{{"langue":"fr","modele":"small-q5_1","duree_s":60.0,"mots":[{}]}}"#,
            mots.join(",")
        );
        fs::write(chemin, json).unwrap();
    }

    fn avec_passages() -> TempDir {
        let t = arbre();
        let r = t.path();
        transcription(
            r,
            "acme/Campagne",
            "clip.mov.json",
            &[
                (" Bonjour", 0.0),
                (" à", 0.5),
                (" toute", 1.0),
                (" l'équipe.", 1.5),
                (" Merci", 20.0),
                (" beaucoup", 20.5),
            ],
        );
        transcription(
            r,
            "solo",
            "a/b.mp4.json",
            &[("Tarif", 3.0), ("annuel", 3.5)],
        );
        // corrompue, travail caché, fichier non json : ignorés
        let c = r.join("solo/transcriptions");
        fs::write(c.join("cassee.mp4.json"), "{pas du json").unwrap();
        fs::create_dir_all(c.join(".travail")).unwrap();
        fs::write(
            c.join(".travail/morceau.json"),
            r#"{"mots":[{"texte":"secret","debut_s":0.0}]}"#,
        )
        .unwrap();
        fs::write(c.join("notes.txt"), "secret").unwrap();
        t
    }

    fn passages(i: &Index, q: &str) -> Vec<(String, String, f64)> {
        i.chercher_passages(q, 20)
            .unwrap()
            .into_iter()
            .map(|p| (p.chemin_projet, p.source, p.debut_s))
            .collect()
    }

    #[test]
    fn passages_indexes_et_accent_ignore() {
        let i = index(&avec_passages());
        let p = i.chercher_passages("equipe", 5).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].chemin_projet, "acme/Campagne");
        assert_eq!(p[0].nom, "Campagne printemps");
        assert_eq!(p[0].source, "clip.mov");
        assert_eq!(p[0].debut_s, 0.0);
        assert!(p[0].extrait.contains("[équipe"), "{}", p[0].extrait);
        // coupé à la fin de phrase seulement après 10 s : ici 20 s sépare les deux groupes
        assert_eq!(
            passages(&i, "merci"),
            [("acme/Campagne".into(), "clip.mov".into(), 20.0)]
        );
        assert_eq!(
            passages(&i, "TARIF"),
            [("solo".into(), "a/b.mp4".into(), 3.0)]
        );
        assert!(i.chercher_passages("", 5).unwrap().is_empty());
        for q in ["\"", "NEAR(", "*", "a OR"] {
            i.chercher_passages(q, 5).unwrap();
        }
    }

    #[test]
    fn corrompue_et_travail_ignores() {
        let i = index(&avec_passages());
        assert!(passages(&i, "secret").is_empty());
        assert!(passages(&i, "pas").is_empty());
        // le projet reste trouvable et ses autres transcriptions aussi
        assert_eq!(chemins(&i, "film"), ["solo"]);
        assert_eq!(passages(&i, "annuel").len(), 1);
    }

    #[test]
    fn decoupe_en_passages() {
        let mots: Vec<MotLu> = (0..40)
            .map(|n| MotLu {
                texte: format!("m{n}"),
                debut_s: f64::from(n),
            })
            .collect();
        let p = decouper(&mots);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0].0, 0.0);
        assert_eq!(p[1].0, 15.0);
        assert_eq!(p[2].0, 30.0);
        // fin de phrase après 10 s : coupe plus tôt
        let mots = vec![
            MotLu {
                texte: "a".into(),
                debut_s: 0.0,
            },
            MotLu {
                texte: "fin.".into(),
                debut_s: 11.0,
            },
            MotLu {
                texte: "b".into(),
                debut_s: 12.0,
            },
        ];
        let p = decouper(&mots);
        assert_eq!(p, [(0.0, "a fin.".into()), (12.0, "b".into())]);
    }

    #[test]
    fn passages_suivent_renommage_et_retrait() {
        let t = avec_passages();
        let mut i = index(&t);
        fs::rename(t.path().join("acme"), t.path().join("globex")).unwrap();
        i.renommer(t.path(), "acme", "globex").unwrap();
        assert_eq!(
            passages(&i, "equipe"),
            [("globex/Campagne".into(), "clip.mov".into(), 0.0)]
        );
        i.retirer("globex").unwrap();
        assert!(passages(&i, "equipe").is_empty());
        assert_eq!(passages(&i, "tarif").len(), 1);
    }

    #[test]
    fn indexer_transcription_seule_et_projet() {
        let t = avec_passages();
        let mut i = index(&t);
        let r = t.path();
        transcription(
            r,
            "solo",
            "a/b.mp4.json",
            &[("Nouveau", 1.0), ("texte", 1.5)],
        );
        // pas encore réindexé
        assert_eq!(passages(&i, "tarif").len(), 1);
        i.indexer_transcription(r, "solo", "a/b.mp4").unwrap();
        assert!(passages(&i, "tarif").is_empty());
        assert_eq!(passages(&i, "nouveau").len(), 1);
        // fichier corrompu : les anciens passages de la source disparaissent, sans erreur
        fs::write(r.join("solo/transcriptions/a/b.mp4.json"), "x").unwrap();
        i.indexer_transcription(r, "solo", "a/b.mp4").unwrap();
        assert!(passages(&i, "nouveau").is_empty());
        // projet inconnu : sans effet
        i.indexer_transcription(r, "absent", "x.mp4").unwrap();
        // indexer_projet relit tout
        transcription(r, "solo", "z.mp4.json", &[("zebre", 0.0)]);
        i.indexer_projet(r, "solo").unwrap();
        assert_eq!(passages(&i, "zebre").len(), 1);
        assert_eq!(passages(&i, "equipe").len(), 1);
    }

    fn marque(racine: &Path, dossier: &str, json: &str) {
        let d = racine.join(DOSSIER_MARQUES).join(dossier);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(FICHIER_MARQUE), json).unwrap();
    }

    const LUMEN: &str = r##"{"nom":"Atelier Lumen","ton":"Chaleureux, direct, jamais familier",
        "couleurs":[{"nom":"Bleu nuit","hex":"#112233","role":"fond"}],
        "polices":[{"famille":"IBM Plex Sans","usage":"texte"}],
        "regles":[
          {"id":"r1","texte":"Jamais de rouge","origine":{"genre":"manuelle"},"active":true,"ajoutee_le":"2026-11-01T10:00:00Z"},
          {"id":"r2","texte":"Logo toujours en haut à gauche","origine":{"genre":"manuelle"},"active":false,"ajoutee_le":"2026-11-01T10:00:00Z"}
        ]}"##;
    const BORNE: &str = r#"{"nom":"Maison Borne","ton":"Sobre et précis"}"#;

    fn avec_marques() -> TempDir {
        let t = TempDir::new().unwrap();
        let r = t.path();
        marque(r, "atelier-lumen", LUMEN);
        marque(r, "maison-borne", BORNE);
        marque(r, "cassee", "{pas du json");
        marque(r, ".cachee", BORNE);
        projet(
            r,
            "projets/a",
            r#"{"nom":"Lancement","marque":"atelier-lumen"}"#,
        );
        projet(
            r,
            "projets/b",
            r#"{"nom":"Interview","marque":"Atelier Lumen"}"#,
        );
        projet(r, "projets/c", r#"{"nom":"Autre","marque":"maison-borne"}"#);
        projet(r, "projets/d", r#"{"nom":"Sans marque"}"#);
        t
    }

    fn marques(i: &Index, q: &str) -> Vec<String> {
        i.chercher_marques(q, 20)
            .unwrap()
            .into_iter()
            .map(|r| r.dossier)
            .collect()
    }

    #[test]
    fn marques_reconstruction_et_recherche() {
        let t = avec_marques();
        let i = index(&t);
        let n: i64 = i
            .conn
            .query_row("SELECT count(*) FROM marques", [], |l| l.get(0))
            .unwrap();
        assert_eq!(n, 2); // fiche illisible et dossier caché ignorés
                          // par nom, avec préfixes
        assert_eq!(marques(&i, "atelier lum"), ["marques/atelier-lumen"]);
        assert_eq!(marques(&i, "BORNE"), ["marques/maison-borne"]);
        // par nom de dossier
        assert_eq!(marques(&i, "lumen"), ["marques/atelier-lumen"]);
        // par mot du ton
        assert_eq!(marques(&i, "chaleureux"), ["marques/atelier-lumen"]);
        assert_eq!(marques(&i, "precis"), ["marques/maison-borne"]);
        // par mot d'une règle, active ou non
        assert_eq!(marques(&i, "rouge"), ["marques/atelier-lumen"]);
        assert_eq!(marques(&i, "gauche"), ["marques/atelier-lumen"]);
        // couleur et police
        assert_eq!(marques(&i, "bleu nuit"), ["marques/atelier-lumen"]);
        assert_eq!(marques(&i, "plex"), ["marques/atelier-lumen"]);
        let r = i.chercher_marques("rouge", 5).unwrap();
        assert_eq!(r[0].nom, "Atelier Lumen");
        assert!(r[0].extrait.contains("[rouge]"), "{}", r[0].extrait);
        // projets et marques restent séparés : un projet n'est pas une marque, et la recherche de projets
        // ne trouve une marque qu'à travers le champ `marque` d'un projet
        assert!(marques(&i, "lancement").is_empty());
        assert_eq!(chemins(&i, "borne"), ["projets/c"]);
    }

    #[test]
    fn marques_accents_prefixes_et_saisies() {
        let i = index(&avec_marques());
        assert_eq!(marques(&i, "PRÉCIS"), ["marques/maison-borne"]);
        assert_eq!(marques(&i, "sob"), ["marques/maison-borne"]);
        assert_eq!(marques(&i, "logo haut"), ["marques/atelier-lumen"]);
        assert!(i.chercher_marques("", 5).unwrap().is_empty());
        assert!(i.chercher_marques("   ", 5).unwrap().is_empty());
        for q in [
            "\"",
            "*",
            "NEAR(",
            "a OR",
            ":",
            "(",
            "AND",
            "nom:lumen",
            "🙂",
        ] {
            i.chercher_marques(q, 10)
                .unwrap_or_else(|e| panic!("{q:?} : {e}"));
        }
    }

    #[test]
    fn marques_reindexation_et_retrait() {
        let t = avec_marques();
        let mut i = index(&t);
        marque(
            t.path(),
            "maison-borne",
            r#"{"nom":"Maison Borne","ton":"Vif"}"#,
        );
        // pas encore réindexé
        assert_eq!(marques(&i, "sobre").len(), 1);
        i.indexer_marque(t.path(), "maison-borne").unwrap();
        assert!(marques(&i, "sobre").is_empty());
        assert_eq!(marques(&i, "vif"), ["marques/maison-borne"]);
        // nouvelle marque, avec le préfixe `marques/` accepté
        marque(t.path(), "neuve", r#"{"nom":"Neuve"}"#);
        i.indexer_marque(t.path(), "marques/neuve").unwrap();
        assert_eq!(marques(&i, "neuve"), ["marques/neuve"]);
        // fiche devenue illisible : retirée sans erreur
        fs::write(t.path().join("marques/neuve").join(FICHIER_MARQUE), "{x").unwrap();
        i.indexer_marque(t.path(), "neuve").unwrap();
        assert!(marques(&i, "neuve").is_empty());
        // dossier supprimé
        fs::remove_dir_all(t.path().join("marques/atelier-lumen")).unwrap();
        i.indexer_marque(t.path(), "atelier-lumen").unwrap();
        assert!(marques(&i, "lumen").is_empty());
        // retrait explicite
        i.retirer_marque("marques/maison-borne").unwrap();
        assert!(marques(&i, "borne").is_empty());
        // un chemin profond ou vide est ignoré
        i.indexer_marque(t.path(), "").unwrap();
        i.indexer_marque(t.path(), "a/b").unwrap();
        i.retirer_marque("a/b").unwrap();
        let n: i64 = i
            .conn
            .query_row("SELECT count(*) FROM marques_fts", [], |l| l.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn reconstruire_marques_depuis_un_autre_dossier() {
        let t = TempDir::new().unwrap();
        let ailleurs = TempDir::new().unwrap();
        projet(t.path(), "p", r#"{"nom":"Projet"}"#);
        let d = ailleurs.path().join("x");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(FICHIER_MARQUE), BORNE).unwrap();
        let mut i = index(&t);
        assert!(marques(&i, "borne").is_empty());
        i.reconstruire_marques(ailleurs.path()).unwrap();
        assert_eq!(marques(&i, "borne"), ["marques/x"]);
        assert_eq!(chemins(&i, "projet"), ["p"]); // les projets restent
                                                  // dossier absent : plus de marques, sans erreur
        i.reconstruire_marques(&t.path().join("absent")).unwrap();
        assert!(marques(&i, "borne").is_empty());
    }

    #[test]
    fn projets_de_la_marque() {
        let i = index(&avec_marques());
        let chemins_de = |q: &str| -> Vec<String> {
            i.projets_de_la_marque(q)
                .unwrap()
                .into_iter()
                .map(|r| r.chemin_relatif)
                .collect()
        };
        // le dossier, le nom affiché et le chemin donnent le même résultat (a : dossier, b : nom affiché)
        for q in [
            "atelier-lumen",
            "Atelier Lumen",
            "marques/atelier-lumen",
            "ATELIER-LUMEN",
        ] {
            assert_eq!(chemins_de(q), ["projets/a", "projets/b"], "{q}");
        }
        assert_eq!(chemins_de("maison-borne"), ["projets/c"]);
        assert_eq!(chemins_de("Maison Borne"), ["projets/c"]);
        assert!(chemins_de("inconnue").is_empty());
        assert!(chemins_de("").is_empty());
    }

    #[test]
    fn ancien_cache_v2_recree() {
        let t = avec_marques();
        let fichier = t.path().join("vieux.db");
        {
            // cache v2 : ni table ni FTS des marques
            let conn = Connection::open(&fichier).unwrap();
            conn.execute_batch(
                "CREATE TABLE meta (version INTEGER NOT NULL);
                 INSERT INTO meta (version) VALUES (2);
                 CREATE TABLE projets (
                     chemin_relatif TEXT PRIMARY KEY, nom TEXT NOT NULL, marque TEXT,
                     dossier_parent TEXT NOT NULL, mis_a_jour INTEGER NOT NULL);
                 CREATE VIRTUAL TABLE projets_fts USING fts5(nom, marque, dossier_parent);
                 CREATE VIRTUAL TABLE passages_fts USING fts5(
                     chemin_projet UNINDEXED, source UNINDEXED, debut_s UNINDEXED, texte);
                 INSERT INTO projets VALUES ('vieux', 'Vieux', NULL, '', 0);",
            )
            .unwrap();
        }
        let mut i = Index::ouvrir(&fichier).unwrap();
        let v: i64 = i
            .conn
            .query_row("SELECT version FROM meta", [], |l| l.get(0))
            .unwrap();
        assert_eq!(v, 4);
        assert!(chemins(&i, "vieux").is_empty()); // recréé vide
        assert!(i.chercher_marques("lumen", 5).unwrap().is_empty());
        i.reconstruire(t.path()).unwrap();
        assert_eq!(marques(&i, "lumen"), ["marques/atelier-lumen"]);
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

    fn template(racine: &Path, dossier: &str, json: &str) {
        let d = racine.join(DOSSIER_TEMPLATES).join(dossier);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(FICHIER_TEMPLATE), json).unwrap();
    }

    fn templates(i: &Index, q: &str) -> Vec<String> {
        i.chercher_templates(q, 20)
            .unwrap()
            .into_iter()
            .map(|r| r.dossier)
            .collect()
    }

    const SERIE: &str = r#"{"nom":"Série formation","description":"Un épisode de formation",
        "notes":"Titre court, jamais plus de deux lignes",
        "emplacements":[
          {"id":"titre","genre":"texte","description":"Titre de l'épisode","ou":"scenes/index.html, #titre","exemple":"Épisode 1"},
          {"id":"photo","genre":"media","description":"Portrait de l'intervenant","ou":"scenes/index.html, #photo"}
        ]}"#;

    #[test]
    fn templates_reconstruction_recherche_et_reindexation() {
        let t = TempDir::new().unwrap();
        let r = t.path();
        template(r, "serie-formation", SERIE);
        template(r, "autre", r#"{"nom":"Teaser","description":"Bref"}"#);
        template(r, "casse", "{pas du json");
        template(r, ".cache", SERIE);
        let mut i = index(&t);
        // nom, description, notes, emplacements (id, description, exemple), nom de dossier
        for q in [
            "serie",
            "série",
            "formation",
            "deux lignes",
            "portrait",
            "intervenant",
            "episode",
            "phot",
        ] {
            assert_eq!(templates(&i, q), ["templates/serie-formation"], "{q}");
        }
        assert_eq!(templates(&i, "teaser"), ["templates/autre"]);
        assert!(templates(&i, "casse").is_empty());
        assert!(templates(&i, "").is_empty());
        assert!(templates(&i, "\"(*").is_empty());
        // les templates ne se mélangent ni aux marques ni aux projets
        assert!(marques(&i, "teaser").is_empty());
        assert!(chemins(&i, "teaser").is_empty());

        // modification
        template(r, "autre", r#"{"nom":"Teaser","description":"Vertical"}"#);
        assert_eq!(templates(&i, "bref"), ["templates/autre"]);
        i.indexer_template(r, "templates/autre").unwrap();
        assert!(templates(&i, "bref").is_empty());
        assert_eq!(templates(&i, "vertical"), ["templates/autre"]);
        // fiche illisible : retirée sans erreur
        fs::write(r.join("templates/autre").join(FICHIER_TEMPLATE), "{x").unwrap();
        i.indexer_template(r, "autre").unwrap();
        assert!(templates(&i, "teaser").is_empty());
        // dossier supprimé
        fs::remove_dir_all(r.join("templates/serie-formation")).unwrap();
        i.indexer_template(r, "serie-formation").unwrap();
        assert!(templates(&i, "serie").is_empty());
        // un chemin profond ou vide est ignoré
        i.indexer_template(r, "").unwrap();
        i.indexer_template(r, "a/b").unwrap();
        i.retirer_template("a/b").unwrap();
        // retrait explicite et reconstruction partielle
        template(r, "neuf", r#"{"nom":"Neuf"}"#);
        i.reconstruire_templates(&r.join("templates")).unwrap();
        assert_eq!(templates(&i, "neuf"), ["templates/neuf"]);
        i.retirer_template("neuf").unwrap();
        assert!(templates(&i, "neuf").is_empty());
        let n: i64 = i
            .conn
            .query_row("SELECT count(*) FROM templates_fts", [], |l| l.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }
}
