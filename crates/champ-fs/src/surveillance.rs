//! Surveillance du dossier de travail : le disque change, l'app est prévenue.
//!
//! [`Surveillance::demarrer`] observe la racine (récursivement) avec
//! `notify-debouncer-full`, qui regroupe les rafales d'événements et recolle les
//! renommages. Les événements bruts sont ensuite filtrés (fichiers cachés,
//! temporaires, proxys) puis traduits en [`Evenement`], aux chemins **relatifs**
//! à la racine, séparés par `/`.
//!
//! Une simple modification du contenu d'un fichier ordinaire n'émet rien :
//! l'arbre ne montre que des dossiers et des projets. Seule celle d'un
//! `projet.json` donne [`Evenement::ProjetModifie`].
//!
//! Tout changement (création, suppression, renommage, contenu) d'un fichier sous `<projet>/scenes/`
//! donne en plus [`Evenement::CompositionModifiee`] : l'aperçu se recharge. Un projet est un dossier
//! qui contient `projet.json`. Une rafale d'écritures de l'agent tient dans un lot du debouncer :
//! un seul événement par projet et par lot.

use std::path::Path;
use std::time::Duration;

use champ_core::projet::FICHIER_PROJET;
use notify_debouncer_full::notify::event::{EventKind, ModifyKind, RenameMode};
use notify_debouncer_full::notify::{Event, RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{new_debouncer, DebounceEventResult, Debouncer, RecommendedCache};
use serde::{Deserialize, Serialize};

use crate::erreur::{ErreurFs, Resultat};
use crate::racine::Racine;

/// Délai de regroupement des événements du disque.
pub const DELAI_REGROUPEMENT: Duration = Duration::from_millis(300);

/// Ce qui a changé sur le disque, aux chemins relatifs à la racine (`/`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Evenement {
    /// Un fichier ou un dossier est apparu.
    Cree {
        /// Son chemin relatif.
        chemin: String,
    },
    /// Un fichier ou un dossier a disparu.
    Supprime {
        /// Son ancien chemin relatif.
        chemin: String,
    },
    /// Un élément a changé de nom ou de dossier.
    Renomme {
        /// L'ancien chemin relatif.
        de: String,
        /// Le nouveau chemin relatif.
        vers: String,
    },
    /// Le `projet.json` d'un projet a été créé, modifié ou supprimé.
    ProjetModifie {
        /// Le dossier du projet (`""` pour la racine).
        chemin_projet: String,
    },
    /// Un fichier de la composition (`<projet>/scenes/…`) a été créé, modifié, renommé ou supprimé.
    CompositionModifiee {
        /// Le dossier du projet, relatif à la racine (`""` pour la racine).
        projet: String,
    },
    /// Trop de changements, erreur du système ou événement incompréhensible :
    /// l'app doit tout relire.
    Rescanner,
}

/// Surveillance en cours. Elle s'arrête quand on la lâche (`drop`).
pub struct Surveillance {
    debouncer: Debouncer<RecommendedWatcher, RecommendedCache>,
}

impl std::fmt::Debug for Surveillance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Surveillance").finish_non_exhaustive()
    }
}

impl Surveillance {
    /// Démarre la surveillance récursive de `racine`.
    ///
    /// `rappel` est appelé, depuis un fil de la surveillance, une fois par
    /// événement de chaque lot (sans doublon dans un même lot). Il doit rester
    /// court : pour un travail long, transmettre l'événement à un autre fil.
    pub fn demarrer(
        racine: &Racine,
        rappel: impl Fn(Evenement) + Send + 'static,
    ) -> Resultat<Surveillance> {
        let racine_proprietaire = racine.clone();
        let mut debouncer = new_debouncer(
            DELAI_REGROUPEMENT,
            None,
            move |resultat: DebounceEventResult| {
                let evenements = match resultat {
                    Ok(lot) => {
                        let bruts: Vec<Event> = lot.into_iter().map(|e| e.event).collect();
                        convertir(&racine_proprietaire, &bruts)
                    }
                    // Erreur du watcher (file saturée, dossier disparu...) : tout relire.
                    Err(_) => vec![Evenement::Rescanner],
                };
                for e in evenements {
                    rappel(e);
                }
            },
        )
        .map_err(|e| ErreurFs::Surveillance(e.to_string()))?;
        debouncer
            .watch(racine.chemin(), RecursiveMode::Recursive)
            .map_err(|e| ErreurFs::Surveillance(e.to_string()))?;
        Ok(Surveillance { debouncer })
    }

    /// Arrête la surveillance et attend la fin de son fil (équivaut à un `drop`,
    /// mais sans équivoque).
    pub fn arreter(self) {
        self.debouncer.stop();
    }
}

/// Dit si un chemin relatif (`/`) doit être ignoré.
///
/// Sont ignorés :
/// - tout composant caché (commençant par `.`) : `.champ/`, `.git`, `.DS_Store`.
///   Cela couvre aussi les fichiers temporaires de l'écriture atomique de
///   `projet.json` par `champ-core` (`tempfile::NamedTempFile::new_in`), nommés
///   `.tmpXXXXXX` ;
/// - tout ce qui est sous un dossier `proxys/` ;
/// - les fichiers temporaires : `~$*`, `*.tmp`, `*.swp`, `*~`, `*.part`,
///   `*.crdownload` (insensible à la casse).
///
/// `projet.json` n'est jamais pris pour un temporaire, mais reste ignoré s'il
/// se trouve dans un dossier caché ou sous `proxys/`. La racine (`""`) n'est
/// jamais ignorée.
pub fn est_ignore(relatif: &str) -> bool {
    let segments: Vec<&str> = relatif.split('/').filter(|s| !s.is_empty()).collect();
    let Some((nom, parents)) = segments.split_last() else {
        return false;
    };
    if segments.iter().any(|s| s.starts_with('.')) {
        return true;
    }
    if parents.contains(&"proxys") {
        return true;
    }
    if *nom == FICHIER_PROJET {
        return false;
    }
    let nom = nom.to_lowercase();
    nom.starts_with("~$")
        || nom.ends_with('~')
        || [".tmp", ".swp", ".part", ".crdownload"]
            .iter()
            .any(|ext| nom.ends_with(ext))
}

/// Dossier d'un chemin relatif (`""` pour la racine).
fn dossier_de(relatif: &str) -> &str {
    relatif.rsplit_once('/').map_or("", |(d, _)| d)
}

fn est_fichier_projet(relatif: &str) -> bool {
    relatif.rsplit('/').next() == Some(FICHIER_PROJET)
}

/// Événement pour un chemin qui apparaît ou disparaît (`None` : ignoré).
fn apparition(relatif: String, cree: bool) -> Option<Evenement> {
    if est_ignore(&relatif) {
        None
    } else if est_fichier_projet(&relatif) {
        Some(Evenement::ProjetModifie {
            chemin_projet: dossier_de(&relatif).to_string(),
        })
    } else if cree {
        Some(Evenement::Cree { chemin: relatif })
    } else {
        Some(Evenement::Supprime { chemin: relatif })
    }
}

/// Traduit les événements bruts d'un lot du debouncer, sans doublon, dans l'ordre.
///
/// Fonction pure (hors lecture des chemins) : testée avec des événements
/// construits à la main.
pub fn convertir(racine: &Racine, bruts: &[Event]) -> Vec<Evenement> {
    let mut sortie: Vec<Evenement> = Vec::new();
    for brut in bruts {
        for e in convertir_un(racine, brut) {
            if !sortie.contains(&e) {
                sortie.push(e);
            }
        }
    }
    sortie
}

fn convertir_un(racine: &Racine, brut: &Event) -> Vec<Evenement> {
    if brut.need_rescan() {
        return vec![Evenement::Rescanner];
    }
    // Un chemin hors racine ne devrait pas arriver : on relit tout.
    let mut relatifs = Vec::with_capacity(brut.paths.len());
    for p in &brut.paths {
        match relatif_de(racine, p) {
            Some(r) => relatifs.push(r),
            None => return vec![Evenement::Rescanner],
        }
    }
    let compositions = match brut.kind {
        EventKind::Create(_)
        | EventKind::Remove(_)
        | EventKind::Modify(ModifyKind::Name(_) | ModifyKind::Data(_) | ModifyKind::Any) => {
            compositions_touchees(racine, &relatifs)
        }
        _ => Vec::new(),
    };
    let mut it = relatifs.into_iter();
    let mut sortie = match brut.kind {
        EventKind::Create(_) => it
            .filter_map(|r| apparition(r, true))
            .flat_map(|e| avec_projet_deja_la(racine, e))
            .collect(),
        EventKind::Remove(_) => it.filter_map(|r| apparition(r, false)).collect(),
        EventKind::Modify(ModifyKind::Name(mode)) => match mode {
            RenameMode::Both => match (it.next(), it.next()) {
                (Some(de), Some(vers)) => renommage(de, vers),
                _ => vec![Evenement::Rescanner],
            },
            RenameMode::From => it.filter_map(|r| apparition(r, false)).collect(),
            RenameMode::To => it.filter_map(|r| apparition(r, true)).collect(),
            // Sens inconnu : le debouncer n'a pas su recoller, on relit.
            _ => vec![Evenement::Rescanner],
        },
        // Contenu modifié : seul `projet.json` compte.
        EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Any) => it
            .filter(|r| !est_ignore(r) && est_fichier_projet(r))
            .map(|r| Evenement::ProjetModifie {
                chemin_projet: dossier_de(&r).to_string(),
            })
            .collect(),
        // Accès, métadonnées, autres : rien à montrer.
        _ => Vec::new(),
    };
    for e in compositions {
        if !sortie.contains(&e) {
            sortie.push(e);
        }
    }
    sortie
}

/// Les projets dont `scenes/` est touché par ces chemins relatifs (sans doublon).
fn compositions_touchees(racine: &Racine, relatifs: &[String]) -> Vec<Evenement> {
    let mut sortie: Vec<Evenement> = Vec::new();
    for r in relatifs {
        if est_ignore(r) {
            continue;
        }
        let Some(projet) = projet_de_composition(racine, r) else {
            continue;
        };
        let e = Evenement::CompositionModifiee { projet };
        if !sortie.contains(&e) {
            sortie.push(e);
        }
    }
    sortie
}

/// Le projet dont `relatif` est `scenes` ou un élément de `scenes/…` : le dossier parent de `scenes`
/// doit contenir `projet.json` (lu sur le disque).
fn projet_de_composition(racine: &Racine, relatif: &str) -> Option<String> {
    let segments: Vec<&str> = relatif.split('/').filter(|s| !s.is_empty()).collect();
    (0..segments.len())
        .filter(|&i| segments[i] == "scenes")
        .find_map(|i| {
            let mut absolu = racine.chemin().to_path_buf();
            absolu.extend(&segments[..i]);
            absolu
                .join(FICHIER_PROJET)
                .is_file()
                .then(|| segments[..i].join("/"))
        })
}

/// Un dossier créé peut déjà contenir son `projet.json` : le système n'observe un
/// nouveau sous-dossier qu'après coup, et le fichier écrit juste après sa création
/// passe alors inaperçu. On regarde donc le disque et on ajoute `ProjetModifie`.
fn avec_projet_deja_la(racine: &Racine, e: Evenement) -> Vec<Evenement> {
    if let Evenement::Cree { chemin } = &e {
        let mut absolu = racine.chemin().to_path_buf();
        absolu.extend(chemin.split('/'));
        if absolu.join(FICHIER_PROJET).is_file() {
            let projet = Evenement::ProjetModifie {
                chemin_projet: chemin.clone(),
            };
            return vec![e, projet];
        }
    }
    vec![e]
}

/// Un renommage dont un côté est ignoré, ou touche `projet.json`, retombe sur
/// une suppression et/ou une création.
fn renommage(de: String, vers: String) -> Vec<Evenement> {
    let simple = |r: &str| !est_ignore(r) && !est_fichier_projet(r);
    if simple(&de) && simple(&vers) {
        if de == vers {
            return Vec::new();
        }
        return vec![Evenement::Renomme { de, vers }];
    }
    [apparition(de, false), apparition(vers, true)]
        .into_iter()
        .flatten()
        .collect()
}

fn relatif_de(racine: &Racine, absolu: &Path) -> Option<String> {
    // Sous Windows, `notify` rapporte `C:\...` alors qu'une racine canonicalisée
    // à la std serait `\\?\C:\...` : on normalise (la racine l'est via `dunce`).
    let absolu = dunce::simplified(absolu);
    if racine.est_racine(absolu) {
        return Some(String::new());
    }
    racine.relatif(absolu).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify_debouncer_full::notify::event::Flag;
    use notify_debouncer_full::notify::event::{CreateKind, DataChange, MetadataKind, RemoveKind};
    use std::fs;
    use std::sync::mpsc::{channel, Receiver};
    use std::time::Instant;

    // ---------- Filtre ----------

    #[test]
    fn filtre_ignore_les_caches() {
        for c in [
            ".champ",
            ".champ/x.json",
            "a/.git/HEAD",
            ".DS_Store",
            "a/b/.tmpAb12Cd",
        ] {
            assert!(est_ignore(c), "{c}");
        }
    }

    #[test]
    fn filtre_ignore_les_proxys_et_temporaires() {
        for c in [
            "p/proxys/a.mp4",
            "p/proxys/x/y",
            "a/~$doc.docx",
            "a/b.tmp",
            "a/B.TMP",
            "a/b.swp",
            "a/notes~",
            "a/v.part",
            "a/v.crdownload",
        ] {
            assert!(est_ignore(c), "{c}");
        }
    }

    #[test]
    fn filtre_laisse_passer_le_reste() {
        for c in [
            "",
            "a",
            "a/b",
            "a/projet.json",
            "projet.json",
            "a/proxys",
            "a/photo.png",
        ] {
            assert!(!est_ignore(c), "{c}");
        }
        // Mais pas un projet.json dans un dossier caché ou sous proxys.
        assert!(est_ignore(".champ/projet.json"));
        assert!(est_ignore("p/proxys/projet.json"));
    }

    #[cfg(windows)]
    #[test]
    fn chemins_unc_normalises() {
        let (_t, r) = racine();
        let unc = Path::new(r"\\?\").join(r.chemin()).join("a");
        let e = Event::new(EventKind::Create(CreateKind::Folder)).add_path(unc);
        assert_eq!(convertir(&r, &[e]), vec![cree("a")]);
    }

    // ---------- Conversion ----------

    fn racine() -> (tempfile::TempDir, Racine) {
        let t = tempfile::tempdir().unwrap();
        let r = Racine::ouvrir(t.path()).unwrap();
        (t, r)
    }

    fn brut(r: &Racine, kind: EventKind, chemins: &[&str]) -> Event {
        let mut e = Event::new(kind);
        for c in chemins {
            e = e.add_path(r.chemin().join(c));
        }
        e
    }

    fn cree(c: &str) -> Evenement {
        Evenement::Cree { chemin: c.into() }
    }
    fn supprime(c: &str) -> Evenement {
        Evenement::Supprime { chemin: c.into() }
    }

    #[test]
    fn conversion_creation_suppression_renommage() {
        let (_t, r) = racine();
        let lot = [
            brut(&r, EventKind::Create(CreateKind::Folder), &["a/b"]),
            brut(&r, EventKind::Remove(RemoveKind::Folder), &["c"]),
            brut(
                &r,
                EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
                &["d", "x/e"],
            ),
        ];
        assert_eq!(
            convertir(&r, &lot),
            vec![
                cree("a/b"),
                supprime("c"),
                Evenement::Renomme {
                    de: "d".into(),
                    vers: "x/e".into()
                }
            ]
        );
    }

    #[test]
    fn conversion_renommage_a_un_seul_cote() {
        let (_t, r) = racine();
        let from = brut(
            &r,
            EventKind::Modify(ModifyKind::Name(RenameMode::From)),
            &["a"],
        );
        let to = brut(
            &r,
            EventKind::Modify(ModifyKind::Name(RenameMode::To)),
            &["b"],
        );
        assert_eq!(convertir(&r, &[from, to]), vec![supprime("a"), cree("b")]);
    }

    #[test]
    fn conversion_renommage_vers_ou_depuis_un_cache() {
        let (_t, r) = racine();
        let both = |a: &str, b: &str| {
            brut(
                &r,
                EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
                &[a, b],
            )
        };
        assert_eq!(convertir(&r, &[both("a", ".b")]), vec![supprime("a")]);
        assert_eq!(convertir(&r, &[both(".a", "b")]), vec![cree("b")]);
        assert!(convertir(&r, &[both(".a", ".b")]).is_empty());
    }

    #[test]
    fn conversion_ecriture_atomique_du_projet() {
        let (_t, r) = racine();
        // temporaire `.tmpXXXX` renommé en projet.json
        let lot = [
            brut(&r, EventKind::Create(CreateKind::File), &["p/.tmpAb12Cd"]),
            brut(
                &r,
                EventKind::Modify(ModifyKind::Data(DataChange::Any)),
                &["p/.tmpAb12Cd"],
            ),
            brut(
                &r,
                EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
                &["p/.tmpAb12Cd", "p/projet.json"],
            ),
        ];
        assert_eq!(
            convertir(&r, &lot),
            vec![Evenement::ProjetModifie {
                chemin_projet: "p".into()
            }]
        );
    }

    #[test]
    fn conversion_projet_json_a_la_racine_et_modification() {
        let (_t, r) = racine();
        let m = brut(
            &r,
            EventKind::Modify(ModifyKind::Data(DataChange::Content)),
            &["projet.json"],
        );
        assert_eq!(
            convertir(&r, &[m]),
            vec![Evenement::ProjetModifie {
                chemin_projet: String::new()
            }]
        );
    }

    #[test]
    fn conversion_modification_ordinaire_ne_dit_rien() {
        let (_t, r) = racine();
        let lot = [
            brut(
                &r,
                EventKind::Modify(ModifyKind::Data(DataChange::Content)),
                &["a/video.mp4"],
            ),
            brut(
                &r,
                EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any)),
                &["a"],
            ),
            brut(
                &r,
                EventKind::Access(notify_debouncer_full::notify::event::AccessKind::Any),
                &["a"],
            ),
        ];
        assert!(convertir(&r, &lot).is_empty());
    }

    #[test]
    fn conversion_ignore_caches_et_proxys() {
        let (_t, r) = racine();
        let lot = [
            brut(&r, EventKind::Create(CreateKind::Folder), &[".champ"]),
            brut(&r, EventKind::Create(CreateKind::File), &["p/proxys/a.mp4"]),
            brut(&r, EventKind::Create(CreateKind::File), &["a/.DS_Store"]),
        ];
        assert!(convertir(&r, &lot).is_empty());
    }

    #[test]
    fn conversion_dedoublonne() {
        let (_t, r) = racine();
        let c = brut(&r, EventKind::Create(CreateKind::Folder), &["a"]);
        assert_eq!(convertir(&r, &[c.clone(), c.clone(), c]), vec![cree("a")]);
        let rs = brut(&r, EventKind::Other, &["a"]).set_flag(Flag::Rescan);
        assert_eq!(convertir(&r, &[rs.clone(), rs]), vec![Evenement::Rescanner]);
    }

    #[test]
    fn conversion_cas_a_relire() {
        let (_t, r) = racine();
        // hors racine
        let dehors = Event::new(EventKind::Create(CreateKind::Any)).add_path("/ailleurs/x".into());
        assert_eq!(convertir(&r, &[dehors]), vec![Evenement::Rescanner]);
        // renommage sans sens connu, ou incomplet
        let autre = brut(
            &r,
            EventKind::Modify(ModifyKind::Name(RenameMode::Any)),
            &["a"],
        );
        assert_eq!(convertir(&r, &[autre]), vec![Evenement::Rescanner]);
        let boiteux = brut(
            &r,
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            &["a"],
        );
        assert_eq!(convertir(&r, &[boiteux]), vec![Evenement::Rescanner]);
    }

    #[test]
    fn la_racine_elle_meme_n_est_pas_hors_racine() {
        let (_t, r) = racine();
        let e = brut(&r, EventKind::Remove(RemoveKind::Folder), &[""]);
        assert_eq!(convertir(&r, &[e]), vec![supprime("")]);
    }

    fn compo(p: &str) -> Evenement {
        Evenement::CompositionModifiee { projet: p.into() }
    }

    fn projet_avec_scenes(r: &Racine, p: &str) {
        fs::create_dir_all(r.chemin().join(p).join("scenes/16x9")).unwrap();
        fs::write(r.chemin().join(p).join(FICHIER_PROJET), "{}").unwrap();
    }

    #[test]
    fn conversion_scenes_donne_composition_modifiee_sans_doublon() {
        let (_t, r) = racine();
        projet_avec_scenes(&r, "c/p");
        let lot = [
            brut(
                &r,
                EventKind::Create(CreateKind::File),
                &["c/p/scenes/16x9/index.html"],
            ),
            brut(
                &r,
                EventKind::Modify(ModifyKind::Data(DataChange::Content)),
                &["c/p/scenes/16x9/index.html"],
            ),
            brut(
                &r,
                EventKind::Remove(RemoveKind::File),
                &["c/p/scenes/9x16/index.html"],
            ),
        ];
        assert_eq!(
            convertir(&r, &lot),
            vec![
                cree("c/p/scenes/16x9/index.html"),
                compo("c/p"),
                supprime("c/p/scenes/9x16/index.html")
            ]
        );
    }

    #[test]
    fn conversion_scenes_renommage_et_dossier_scenes() {
        let (_t, r) = racine();
        projet_avec_scenes(&r, "p");
        let rn = brut(
            &r,
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            &["p/scenes/a.html", "p/scenes/b.html"],
        );
        let dossier = brut(&r, EventKind::Remove(RemoveKind::Folder), &["p/scenes"]);
        let evts = convertir(&r, &[rn, dossier]);
        assert!(evts.contains(&compo("p")));
        assert_eq!(evts.iter().filter(|e| **e == compo("p")).count(), 1);
    }

    #[test]
    fn conversion_scenes_ignore_caches_temporaires_et_non_projets() {
        let (_t, r) = racine();
        projet_avec_scenes(&r, "p");
        fs::create_dir_all(r.chemin().join("simple/scenes")).unwrap();
        let lot = [
            brut(
                &r,
                EventKind::Create(CreateKind::File),
                &["p/scenes/.cache"],
            ),
            brut(
                &r,
                EventKind::Create(CreateKind::File),
                &["p/scenes/x.html.tmp"],
            ),
            brut(
                &r,
                EventKind::Create(CreateKind::File),
                &["p/sources/scenes.txt"],
            ),
            // Dossier sans projet.json : pas un projet.
            brut(
                &r,
                EventKind::Create(CreateKind::File),
                &["simple/scenes/a.html"],
            ),
            // Simple lecture ou métadonnées : rien.
            brut(
                &r,
                EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any)),
                &["p/scenes/a.html"],
            ),
        ];
        let evts = convertir(&r, &lot);
        assert!(
            !evts
                .iter()
                .any(|e| matches!(e, Evenement::CompositionModifiee { .. })),
            "{evts:?}"
        );
    }

    #[test]
    fn conversion_scenes_du_projet_a_la_racine() {
        let (_t, r) = racine();
        fs::create_dir_all(r.chemin().join("scenes")).unwrap();
        fs::write(r.chemin().join(FICHIER_PROJET), "{}").unwrap();
        let e = brut(
            &r,
            EventKind::Create(CreateKind::File),
            &["scenes/index.html"],
        );
        assert!(convertir(&r, &[e]).contains(&compo("")));
    }

    #[test]
    fn serialisation_pour_l_interface() {
        let j = serde_json::to_string(&Evenement::Renomme {
            de: "a".into(),
            vers: "b".into(),
        })
        .unwrap();
        assert_eq!(j, r#"{"type":"renomme","de":"a","vers":"b"}"#);
        let j = serde_json::to_string(&Evenement::Rescanner).unwrap();
        assert_eq!(j, r#"{"type":"rescanner"}"#);
        let j = serde_json::to_string(&compo("a/b")).unwrap();
        assert_eq!(j, r#"{"type":"composition_modifiee","projet":"a/b"}"#);
    }

    // ---------- Intégration sur le vrai disque ----------

    /// Attente maximale d'un événement attendu.
    const ATTENTE: Duration = Duration::from_secs(5);
    /// Silence qui vaut « rien n'a été émis » (un peu plus que le regroupement).
    const SILENCE: Duration = Duration::from_millis(1200);

    struct Banc {
        _t: tempfile::TempDir,
        racine: Racine,
        rx: Receiver<Evenement>,
        _surveillance: Surveillance,
    }

    fn banc() -> Banc {
        let t = tempfile::tempdir().unwrap();
        let racine = Racine::ouvrir(t.path()).unwrap();
        let (tx, rx) = channel();
        let s = Surveillance::demarrer(&racine, move |e| {
            let _ = tx.send(e);
        })
        .unwrap();
        Banc {
            _t: t,
            racine,
            rx,
            _surveillance: s,
        }
    }

    impl Banc {
        fn chemin(&self, rel: &str) -> std::path::PathBuf {
            self.racine.chemin().join(rel)
        }

        /// Reçoit des événements jusqu'à ce que `ok` soit satisfait par ceux
        /// reçus (ou échoue après `ATTENTE`). Renvoie tout ce qui a été reçu.
        fn attendre(&self, ok: impl Fn(&[Evenement]) -> bool) -> Vec<Evenement> {
            let fin = Instant::now() + ATTENTE;
            let mut recus = Vec::new();
            while !ok(&recus) {
                let reste = fin.saturating_duration_since(Instant::now());
                match self.rx.recv_timeout(reste) {
                    Ok(e) => recus.push(e),
                    Err(_) => panic!("événement attendu non reçu, reçus : {recus:?}"),
                }
            }
            recus
        }

        /// Vide les événements restants (laisse le disque se calmer).
        fn vider(&self) {
            while self.rx.recv_timeout(SILENCE).is_ok() {}
        }
    }

    /// Un renommage arrive sous des formes variables selon le système.
    ///
    /// On accepte `Renomme` (inotify, ou FSEvents et Windows quand le debouncer
    /// recolle les deux côtés), `Supprime` plus `Cree` (côtés non recollés,
    /// FSEvents regroupe parfois) et `Rescanner`, équivalent pour l'app.
    fn renommage_vu(recus: &[Evenement], de: &str, vers: &str) -> bool {
        recus.contains(&Evenement::Rescanner)
            || recus.contains(&Evenement::Renomme {
                de: de.into(),
                vers: vers.into(),
            })
            || (recus.contains(&supprime(de)) && recus.contains(&cree(vers)))
    }

    #[test]
    fn integration_creer_renommer_deplacer_supprimer() {
        let b = banc();

        fs::create_dir(b.chemin("a")).unwrap();
        b.attendre(|r| r.contains(&cree("a")) || r.contains(&Evenement::Rescanner));
        b.vider();

        fs::rename(b.chemin("a"), b.chemin("b")).unwrap();
        // FSEvents fusionne parfois la création toute récente de `a` et son renommage :
        // seul « `b` créé » arrive. Cas de test (création puis renommage en quelques ms).
        b.attendre(|r| {
            renommage_vu(r, "a", "b") || (cfg!(target_os = "macos") && r.contains(&cree("b")))
        });
        b.vider();

        fs::create_dir(b.chemin("autre")).unwrap();
        b.vider();
        fs::rename(b.chemin("b"), b.chemin("autre/b")).unwrap();
        b.attendre(|r| renommage_vu(r, "b", "autre/b"));
        b.vider();

        fs::remove_dir(b.chemin("autre/b")).unwrap();
        b.attendre(|r| r.contains(&supprime("autre/b")) || r.contains(&Evenement::Rescanner));
    }

    #[test]
    fn integration_projet_cree_puis_modifie() {
        let b = banc();
        fs::create_dir(b.chemin("p")).unwrap();
        fs::write(b.chemin("p/projet.json"), "{}").unwrap();
        let attendu = Evenement::ProjetModifie {
            chemin_projet: "p".into(),
        };
        b.attendre(|r| r.contains(&attendu) || r.contains(&Evenement::Rescanner));
        b.vider();

        fs::write(b.chemin("p/projet.json"), r#"{"a":1}"#).unwrap();
        b.attendre(|r| r.contains(&attendu) || r.contains(&Evenement::Rescanner));
    }

    #[test]
    fn integration_ecriture_atomique_comme_champ_core() {
        let b = banc();
        fs::create_dir(b.chemin("p")).unwrap();
        b.vider();
        // Même technique que champ-core : temporaire dans le dossier, puis `persist`.
        let mut tmp = tempfile::NamedTempFile::new_in(b.chemin("p")).unwrap();
        std::io::Write::write_all(&mut tmp, b"{}").unwrap();
        tmp.persist(b.chemin("p/projet.json")).unwrap();
        let recus = b.attendre(|r| {
            r.contains(&Evenement::ProjetModifie {
                chemin_projet: "p".into(),
            }) || r.contains(&Evenement::Rescanner)
        });
        // Le temporaire caché ne doit jamais apparaître.
        assert!(!recus.iter().any(|e| matches!(
            e,
            Evenement::Cree { chemin } | Evenement::Supprime { chemin } if chemin.contains(".tmp")
        )));
    }

    #[test]
    fn integration_fichier_cache_et_contenu_ne_disent_rien() {
        let b = banc();
        fs::write(b.chemin("ordinaire.txt"), "1").unwrap();
        b.attendre(|r| r.contains(&cree("ordinaire.txt")) || r.contains(&Evenement::Rescanner));
        b.vider();

        fs::write(b.chemin(".cache"), "x").unwrap();
        fs::create_dir(b.chemin(".champ")).unwrap();
        fs::write(b.chemin(".champ/etat.json"), "x").unwrap();
        fs::write(b.chemin("note.tmp"), "x").unwrap();
        fs::write(b.chemin("ordinaire.txt"), "2").unwrap(); // simple modification
        let recus: Vec<_> = std::iter::from_fn(|| b.rx.recv_timeout(SILENCE).ok()).collect();
        // `Rescanner` serait toléré (débordement), tout le reste est un bruit à filtrer.
        // macOS : FSEvents cumule les indicateurs d'un fichier créé peu avant, donc sa simple
        // modification peut revenir en « créé ». Sans conséquence : l'interface relit le dossier.
        let tolere = |e: &Evenement| {
            *e == Evenement::Rescanner || (cfg!(target_os = "macos") && *e == cree("ordinaire.txt"))
        };
        assert!(recus.iter().all(tolere), "reçus : {recus:?}");
    }

    #[test]
    fn integration_rafale_dans_scenes_un_seul_evenement() {
        let b = banc();
        fs::create_dir_all(b.chemin("p/scenes/16x9")).unwrap();
        fs::write(b.chemin("p/projet.json"), "{}").unwrap();
        b.vider();

        // L'agent écrit plusieurs fois de suite, vite.
        for i in 0..5 {
            fs::write(b.chemin("p/scenes/16x9/index.html"), format!("<p>{i}</p>")).unwrap();
        }
        fs::write(b.chemin("p/scenes/16x9/style.css"), "a{}").unwrap();
        let recus = b.attendre(|r| r.contains(&compo("p")) || r.contains(&Evenement::Rescanner));
        let reste: Vec<_> = std::iter::from_fn(|| b.rx.recv_timeout(SILENCE).ok()).collect();
        let nb = recus
            .iter()
            .chain(&reste)
            .filter(|e| **e == compo("p"))
            .count();
        if !recus.contains(&Evenement::Rescanner) && !reste.contains(&Evenement::Rescanner) {
            // Le système découpe la rafale en autant de lots qu'il veut (trois vus sur un runner
            // Linux chargé) : on vérifie seulement qu'elle est vue et qu'elle ne donne pas un
            // événement par écriture. Le dédoublonnage dans un lot est testé par
            // `conversion_scenes_donne_composition_modifiee_sans_doublon`.
            assert!((1..=3).contains(&nb), "reçus : {recus:?} puis {reste:?}");
        }

        // Une suppression compte aussi.
        b.vider();
        fs::remove_file(b.chemin("p/scenes/16x9/style.css")).unwrap();
        b.attendre(|r| r.contains(&compo("p")) || r.contains(&Evenement::Rescanner));
    }

    #[test]
    fn arreter_et_drop_ne_bloquent_pas() {
        let b = banc();
        let Banc { _surveillance, .. } = b;
        _surveillance.arreter();
        let b = banc();
        drop(b);
    }
}
