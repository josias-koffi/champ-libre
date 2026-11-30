//! Tests de `fournisseurs_lire` et `generer` dans une session : faux SDK (script Node sans réseau), faux coffre
//! en mémoire, jamais d'appel réel. Les cartes sont reçues sur le canal de l'émetteur et reçoivent leur
//! réponse comme le ferait l'interface.

use std::path::PathBuf;
use std::time::Duration;

use champ_core::budget::{self, Montant, StatutCout};
use champ_providers::faux::{FauxServeur, Options};
use tempfile::TempDir;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::tests::etat_de_test_avec;
use super::*;
use crate::cartes::{
    CarteCout, ReponseChoixVoix, ReponseCleManquante, ReponseCout, ReponseCoutLot, ReponsePlafond,
};
use champ_mcp::{DemandeLot, ImageLot, PropositionVoix, VoixProposee};

const DELAI: Duration = Duration::from_secs(20);

fn fichier_fournisseur(adresse: &str) -> String {
    format!(
        r#"nom = "Faux"
description = "Fournisseur d'essai."
site = "https://exemple.test"
protocole = "ai-sdk"
paquet = "fal"
adresse_base = "{adresse}"
prix_verifies_le = "2026-11-30"

[cle]
libelle = "Clé API faux"
lien = "https://exemple.test/cles"
aide = "Elle commence par fx_."

[[modeles]]
id = "ex/image-1"
nom = "Image"
usage = "image"
prix = {{ regle = "par_image", dollars = 0.03 }}

[[modeles]]
id = "ex/image-libre"
nom = "Image libre"
usage = "image"
prix = {{ regle = "gratuit" }}

[[modeles]]
id = "ex/video-1"
nom = "Vidéo"
usage = "video"
prix = {{ regle = "par_seconde", dollars = 0.1 }}
parametres = {{ duree_min_s = 2.0, duree_max_s = 10.0 }}

[[modeles]]
id = "ex/video-son"
nom = "Vidéo sonore"
usage = "video"
prix = {{ regle = "par_seconde", dollars = 0.2 }}
prix_avec_son = {{ regle = "par_seconde", dollars = 0.3 }}
parametres = {{ durees = [4, 8] }}
[modeles.options_fournisseur]
generate_audio = "{{son}}"

[[modeles]]
id = "ex/voix-tts"
nom = "Voix"
usage = "voix"
prix = {{ regle = "par_millier_caracteres", dollars = 0.2 }}
parametres = {{ voix = ["Ana", "Bob"] }}
"#
    )
}

struct Banc {
    _tmp: TempDir,
    projet: PathBuf,
    id: String,
    serveur: FauxServeur,
    fournisseurs: EtatFournisseurs,
    etat: Arc<ProjetEtat>,
    rx: UnboundedReceiver<Sortie>,
    vus: Vec<Sortie>,
}

/// `id` : identifiant du fournisseur (nom du fichier), différent d'un test à l'autre : le faux coffre est
/// partagé par tous les tests du processus.
fn banc(id: &str, autonomie: Autonomie, options: Options) -> Banc {
    champ_secrets::utiliser_faux_coffre();
    crate::generation::faux_sdk::configurer();
    let tmp = TempDir::new().unwrap();
    let travail = tmp.path().join("travail");
    std::fs::create_dir_all(travail.join("fournisseurs")).unwrap();
    let (projet, mut p) = projet::creer_projet(&travail, "Film").unwrap();
    p.autonomie = autonomie;
    projet::ecrire(&projet, &p).unwrap();
    let serveur = FauxServeur::avec(Options {
        polls_en_file: 0,
        ..options
    });
    std::fs::write(
        travail.join(format!("fournisseurs/{id}.toml")),
        fichier_fournisseur(&serveur.adresse),
    )
    .unwrap();
    let fournisseurs =
        EtatFournisseurs::nouveau(tmp.path().join("config"), tmp.path().join("ecoutes"));
    fournisseurs.recharger(Some(&travail));
    assert!(fournisseurs.avertissements().is_empty());
    let (tx, rx) = unbounded_channel();
    let etat = etat_de_test_avec(
        &projet,
        Arc::new(move |s| {
            let _ = tx.send(s);
        }),
    );
    *verrou(&etat.commun.fournisseurs) = Some(fournisseurs.clone());
    Banc {
        _tmp: tmp,
        projet,
        id: id.to_string(),
        serveur,
        fournisseurs,
        etat,
        rx,
        vus: Vec::new(),
    }
}

fn image(texte: &str) -> DemandeGenerer {
    DemandeGenerer {
        usage: UsageGeneration::Image,
        texte: texte.into(),
        fournisseur: None,
        modele: None,
        duree_s: None,
        son: None,
        format: None,
        voix: None,
        images: vec![],
        nom: None,
        raison: Some("Pour l'ouverture.".into()),
    }
}

/// Une image payante : le modèle est imposé, sinon le moins cher (le modèle libre) l'emporterait.
fn payante(texte: &str) -> DemandeGenerer {
    DemandeGenerer {
        modele: Some("ex/image-1".into()),
        ..image(texte)
    }
}

impl Banc {
    fn cle(&self) {
        champ_secrets::enregistrer(&self.id, &self.serveur.cle()).unwrap();
    }

    fn lancer(&self, d: DemandeGenerer) -> tokio::task::JoinHandle<Result<String, String>> {
        let etat = self.etat.clone();
        tokio::spawn(async move {
            let r = etat.appel_outil(AppelOutil::Generer(d)).await;
            r
        })
    }

    async fn attendre(&mut self, ok: impl Fn(&Sortie) -> bool) -> Sortie {
        tokio::time::timeout(DELAI, async {
            loop {
                let s = self.rx.recv().await.expect("canal fermé");
                self.vus.push(s.clone());
                if ok(&s) {
                    return s;
                }
            }
        })
        .await
        .expect("délai dépassé")
    }

    async fn carte(&mut self) -> Carte {
        match self.attendre(|s| matches!(s, Sortie::Carte(_))).await {
            Sortie::Carte(c) => c.carte,
            _ => unreachable!(),
        }
    }

    fn repondre(&self, c: &Carte, r: ReponseCarte) {
        self.etat.repondre(&c.id, r).unwrap();
    }

    fn lignes(&self) -> Vec<budget::LigneCout> {
        budget::lire_journal(&self.projet)
    }

    fn cartes_vues(&self) -> usize {
        self.vus
            .iter()
            .filter(|s| matches!(s, Sortie::Carte(_)))
            .count()
    }
}

async fn fin(t: tokio::task::JoinHandle<Result<String, String>>) -> Result<String, String> {
    tokio::time::timeout(DELAI, t)
        .await
        .expect("délai dépassé")
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn image_payante_acceptee_range_le_fichier_la_fiche_et_les_journaux() {
    let mut b = banc("gen-ok", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    let appel = b.lancer(payante("Un phare sous la tempête"));

    // Même en « fais et montre », une génération payante montre son prix.
    let carte = b.carte().await;
    let ContenuCarte::Cout(c) = &carte.contenu else {
        panic!("carte de coût attendue : {:?}", carte.contenu)
    };
    assert_eq!(c.fournisseur, "gen-ok");
    assert_eq!(c.modele, "ex/image-1");
    assert_eq!(c.devis, Montant(30_000));
    assert_eq!(c.detail, "1 × 0,03 $/image = 0,03 $");
    assert_eq!(c.apres.projet_apres, Montant(30_000));
    assert_eq!(c.raison.as_deref(), Some("Pour l'ouverture."));
    b.repondre(
        &carte,
        ReponseCarte::Cout(ReponseCout {
            generer: true,
            son: None,
        }),
    );

    let texte = fin(appel).await.unwrap();
    assert!(
        texte.starts_with("Génération terminée avec Image (Faux)"),
        "{texte}"
    );
    let rel = texte
        .split("dans le projet : ")
        .nth(1)
        .and_then(|t| t.split(". ").next())
        .unwrap()
        .to_string();
    assert!(rel.starts_with("sources/genere/"), "{rel}");
    assert!(rel.ends_with("-un-phare-sous-la-tempete.png"), "{rel}");
    assert!(b.projet.join(&rel).is_file());

    // La fiche, à côté, sans la clé.
    let fiche = b
        .projet
        .join(rel.trim_end_matches(".png").to_string() + ".fiche.json");
    let brut = std::fs::read_to_string(&fiche).unwrap();
    assert!(!brut.contains(&b.serveur.cle()));
    let v: serde_json::Value = serde_json::from_str(&brut).unwrap();
    assert_eq!(v["fournisseur"], "gen-ok");
    assert_eq!(v["modele"], "ex/image-1");
    assert_eq!(v["devis"], 30_000);
    assert_eq!(v["demande"]["texte"], "Un phare sous la tempête");

    // Les deux journaux.
    let lignes = b.lignes();
    assert_eq!(lignes.len(), 1);
    assert_eq!(lignes[0].statut, StatutCout::Reussie);
    assert_eq!(lignes[0].devis, Montant(30_000));
    assert_eq!(lignes[0].fichier.as_deref(), Some(rel.as_str()));
    assert_eq!(b.fournisseurs.journal().lire().len(), 1);
    assert_eq!(
        b.fournisseurs.journal().depense_mois_courant(),
        Montant(30_000)
    );

    // L'avancement et la fin sont annoncés.
    b.rx.close();
    while let Some(s) = b.rx.recv().await {
        b.vus.push(s);
    }
    assert!(b
        .vus
        .iter()
        .any(|s| matches!(s, Sortie::Generation(g) if g.etape == EtapeGeneration::Depart && g.projet == "p")));
    assert!(b.vus.iter().any(|s| matches!(
        s,
        Sortie::GenerationFin(f) if f.issue == IssueGeneration::Reussie && f.fichier.as_deref() == Some(rel.as_str())
    )));
    assert_eq!(b.cartes_vues(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn carte_refusee_ne_depense_rien_et_n_appelle_personne() {
    let mut b = banc("gen-refus", Autonomie::DemandeTout, Options::default());
    b.cle();
    let appel = b.lancer(payante("Un phare"));
    let carte = b.carte().await;
    b.repondre(
        &carte,
        ReponseCarte::Cout(ReponseCout {
            generer: false,
            son: None,
        }),
    );
    let texte = fin(appel).await.unwrap();
    assert_eq!(
        texte,
        champ_mcp::fournisseurs::texte_refus(Montant(30_000), "1 × 0,03 $/image = 0,03 $")
    );
    assert!(
        b.serveur.requetes().is_empty(),
        "aucun appel au fournisseur"
    );
    assert!(b.lignes().is_empty());
    assert!(b.fournisseurs.journal().lire().is_empty());
    assert!(!b.projet.join("sources/genere").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn sans_cle_la_carte_propose_chaque_fournisseur_puis_faire_sans() {
    let mut b = banc(
        "gen-sans-cle",
        Autonomie::ProposeEtAttends,
        Options::default(),
    );
    let appel = b.lancer(image("Un phare"));
    let carte = b.carte().await;
    let ContenuCarte::CleManquante(c) = &carte.contenu else {
        panic!("carte de clé attendue : {:?}", carte.contenu)
    };
    // Les fournisseurs livrés avec l'app sont proposés aussi : on cherche le nôtre.
    let o = c
        .options
        .iter()
        .find(|o| o.fournisseur == "gen-sans-cle")
        .expect("notre fournisseur est proposé");
    assert_eq!(o.modele, "ex/image-libre", "le moins cher du fournisseur");
    assert_eq!(o.devis, Montant::ZERO);
    assert_eq!(o.lien, "https://exemple.test/cles");
    assert_eq!(o.aide.as_deref(), Some("Elle commence par fx_."));
    b.repondre(
        &carte,
        ReponseCarte::CleManquante(ReponseCleManquante { fournisseur: None }),
    );
    let texte = fin(appel).await.unwrap();
    assert_eq!(texte, champ_mcp::fournisseurs::texte_faire_sans());
    assert!(b.serveur.requetes().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn la_cle_ajoutee_dans_la_carte_est_verifiee_puis_la_generation_continue() {
    let mut b = banc(
        "gen-cle-ajoutee",
        Autonomie::ProposeEtAttends,
        Options::default(),
    );
    let appel = b.lancer(image("Un phare"));
    let carte = b.carte().await;
    assert!(matches!(carte.contenu, ContenuCarte::CleManquante(_)));
    // L'interface range la clé (commande `cle_enregistrer`), puis répond.
    b.cle();
    b.repondre(
        &carte,
        ReponseCarte::CleManquante(ReponseCleManquante {
            fournisseur: Some("gen-cle-ajoutee".into()),
        }),
    );
    // Le modèle de l'option (le moins cher, gratuit) est celui retenu : gratuit en « propose et attends »
    // → pas de carte de coût, la génération part.
    let texte = fin(appel).await.unwrap();
    assert!(
        texte.starts_with("Clé ajoutée pour Faux. Génération terminée"),
        "{texte}"
    );
    assert!(!texte.contains(&b.serveur.cle()));
    assert_eq!(b.cartes_vues(), 1);
    assert_eq!(b.lignes().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn une_cle_annoncee_mais_absente_du_coffre_est_refusee() {
    let mut b = banc(
        "gen-cle-fantome",
        Autonomie::ProposeEtAttends,
        Options::default(),
    );
    let appel = b.lancer(image("Un phare"));
    let carte = b.carte().await;
    b.repondre(
        &carte,
        ReponseCarte::CleManquante(ReponseCleManquante {
            fournisseur: Some("gen-cle-fantome".into()),
        }),
    );
    let e = fin(appel).await.unwrap_err();
    assert!(e.contains("n'est pas dans le coffre"), "{e}");
    assert!(b.serveur.requetes().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn plafond_depasse_carte_puis_faire_sans_ou_relever() {
    let mut b = banc("gen-plafond", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    let mut p = projet::lire(&b.projet).unwrap();
    p.plafond = Some(Montant(10_000)); // 0,01 $ : le devis (0,03 $) le dépasse.
    projet::ecrire(&b.projet, &p).unwrap();

    // « Faire sans ».
    let appel = b.lancer(payante("Un phare"));
    let carte = b.carte().await;
    let ContenuCarte::Plafond(c) = &carte.contenu else {
        panic!("carte de plafond attendue : {:?}", carte.contenu)
    };
    assert!(matches!(
        c.blocage,
        champ_core::budget::Blocage::ProjetDepasse { .. }
    ));
    assert_eq!(c.devis, Montant(30_000));
    assert_eq!(c.plafond_projet, Some(Montant(10_000)));
    assert!(c.message.contains("plafond du projet"), "{}", c.message);
    b.repondre(
        &carte,
        ReponseCarte::Plafond(ReponsePlafond { releve: false }),
    );
    let texte = fin(appel).await.unwrap();
    assert!(texte.starts_with("Génération bloquée"), "{texte}");
    assert!(b.serveur.requetes().is_empty());

    // La personne relève le plafond dans la carte : le contrôle est refait, puis la carte de coût.
    let appel = b.lancer(payante("Un phare"));
    let carte = b.carte().await;
    assert!(matches!(carte.contenu, ContenuCarte::Plafond(_)));
    crate::fournisseurs::projet_plafond_ecrire_sync(&b.projet, Some(Montant(5_000_000))).unwrap();
    b.repondre(
        &carte,
        ReponseCarte::Plafond(ReponsePlafond { releve: true }),
    );
    let carte = b.carte().await;
    let ContenuCarte::Cout(c) = &carte.contenu else {
        panic!("carte de coût attendue : {:?}", carte.contenu)
    };
    assert_eq!(c.plafond_projet, Some(Montant(5_000_000)));
    b.repondre(
        &carte,
        ReponseCarte::Cout(ReponseCout {
            generer: false,
            son: None,
        }),
    );
    assert!(fin(appel).await.unwrap().contains("préféré ne pas payer"));
}

#[tokio::test(flavor = "multi_thread")]
async fn le_plafond_du_mois_compte_tous_les_projets() {
    let mut b = banc("gen-mois", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    crate::fournisseurs::plafond_mensuel_ecrire_sync(
        &crate::EtatReglages {
            dossier_config: b.fournisseurs.dossier_config().to_path_buf(),
            reglages: Mutex::new(Default::default()),
            avertissement_lecture: Mutex::new(None),
        },
        Some(Montant(20_000)),
    )
    .unwrap();
    let appel = b.lancer(payante("Un phare"));
    let carte = b.carte().await;
    let ContenuCarte::Plafond(c) = &carte.contenu else {
        panic!("{:?}", carte.contenu)
    };
    assert!(matches!(
        c.blocage,
        champ_core::budget::Blocage::MoisDepasse { .. }
    ));
    b.repondre(
        &carte,
        ReponseCarte::Plafond(ReponsePlafond { releve: false }),
    );
    assert!(fin(appel).await.unwrap().starts_with("Génération bloquée"));
}

#[tokio::test(flavor = "multi_thread")]
async fn le_gratuit_suit_l_autonomie() {
    // « Fais et montre » : pas de carte, la génération part.
    let b = banc("gen-gratuit-a", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    let mut d = image("Un phare");
    d.modele = Some("ex/image-libre".into());
    let texte = fin(b.lancer(d.clone())).await.unwrap();
    assert!(texte.contains("(gratuit)"), "{texte}");
    assert_eq!(b.cartes_vues(), 0);
    assert_eq!(b.lignes()[0].devis, Montant::ZERO);

    // « Demande-moi tout » : carte de coût à 0 $.
    let mut b = banc("gen-gratuit-b", Autonomie::DemandeTout, Options::default());
    b.cle();
    let appel = b.lancer(d);
    let carte = b.carte().await;
    let ContenuCarte::Cout(c) = &carte.contenu else {
        panic!("{:?}", carte.contenu)
    };
    assert_eq!(c.devis, Montant::ZERO);
    b.repondre(
        &carte,
        ReponseCarte::Cout(ReponseCout {
            generer: true,
            son: None,
        }),
    );
    assert!(fin(appel).await.unwrap().starts_with("Génération terminée"));
}

#[tokio::test(flavor = "multi_thread")]
async fn video_sans_duree_dit_la_duree_retenue_et_voix_prend_la_premiere() {
    let mut b = banc("gen-video", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    let mut d = image("Un phare");
    d.usage = UsageGeneration::Video;
    let appel = b.lancer(d);
    let carte = b.carte().await;
    let ContenuCarte::Cout(c) = &carte.contenu else {
        panic!("{:?}", carte.contenu)
    };
    assert_eq!(c.duree_s, Some(2.0), "duree_min_s du modèle");
    assert_eq!(c.devis, Montant(200_000));
    assert!(c.note.as_deref().unwrap().contains("2 s"));
    b.repondre(
        &carte,
        ReponseCarte::Cout(ReponseCout {
            generer: false,
            son: None,
        }),
    );
    fin(appel).await.unwrap();

    let mut v = image("Bonjour à tous");
    v.usage = UsageGeneration::Voix;
    let appel = b.lancer(v);
    let carte = b.carte().await;
    let ContenuCarte::Cout(c) = &carte.contenu else {
        panic!("{:?}", carte.contenu)
    };
    assert_eq!(c.voix.as_deref(), Some("Ana"));
    b.repondre(
        &carte,
        ReponseCarte::Cout(ReponseCout {
            generer: false,
            son: None,
        }),
    );
    fin(appel).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn annulation_pendant_la_file_arrete_et_note_la_ligne_annulee() {
    let mut b = banc("gen-annule", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    let appel = b.lancer(payante("LENT : un phare"));
    let carte = b.carte().await;
    b.repondre(
        &carte,
        ReponseCarte::Cout(ReponseCout {
            generer: true,
            son: None,
        }),
    );
    b.attendre(
        |s| matches!(s, Sortie::Generation(g) if matches!(g.etape, EtapeGeneration::EnCours { .. })),
    )
    .await;
    // Ce que fait `EtatAgents::annuler` : le drapeau du tour.
    b.etat.annulation.store(true, Ordering::SeqCst);
    let texte = fin(appel).await.unwrap();
    assert_eq!(texte, champ_mcp::fournisseurs::texte_annulee());
    let lignes = b.lignes();
    assert_eq!(lignes.len(), 1);
    assert_eq!(lignes[0].statut, StatutCout::Annulee);
    assert_eq!(lignes[0].montant_retenu(), Montant::ZERO);
    assert_eq!(b.fournisseurs.journal().lire().len(), 1);
    let fin_vue = b.attendre(|s| matches!(s, Sortie::GenerationFin(_))).await;
    assert!(matches!(fin_vue, Sortie::GenerationFin(f) if f.issue == IssueGeneration::Annulee));
    assert!(
        !b.projet.join("sources/genere").exists()
            || std::fs::read_dir(b.projet.join("sources/genere"))
                .unwrap()
                .next()
                .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn un_echec_du_fournisseur_est_une_erreur_et_une_ligne_echouee() {
    let mut b = banc("gen-echec", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    let appel = b.lancer(payante("ECHEC : un phare"));
    let carte = b.carte().await;
    b.repondre(
        &carte,
        ReponseCarte::Cout(ReponseCout {
            generer: true,
            son: None,
        }),
    );
    let e = fin(appel).await.unwrap_err();
    assert!(e.starts_with("La génération a échoué"), "{e}");
    let lignes = b.lignes();
    assert_eq!(lignes.len(), 1);
    assert_eq!(lignes[0].statut, StatutCout::Echouee);
    assert_eq!(lignes[0].montant_retenu(), Montant::ZERO);
}

#[tokio::test(flavor = "multi_thread")]
async fn inconnu_ou_d_un_autre_usage_donne_une_erreur_claire() {
    let b = banc("gen-erreurs", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    let mut d = image("Un phare");
    d.fournisseur = Some("nimporte".into());
    let e = fin(b.lancer(d.clone())).await.unwrap_err();
    assert!(e.contains("n'existe pas"), "{e}");
    d.fournisseur = Some("gen-erreurs".into());
    d.modele = Some("ex/voix-tts".into());
    let e = fin(b.lancer(d)).await.unwrap_err();
    assert!(e.contains("sert à l'usage « voix »"), "{e}");
}

#[tokio::test(flavor = "multi_thread")]
async fn la_preference_du_projet_choisit_le_modele() {
    let mut b = banc("gen-pref", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    let mut p = projet::lire(&b.projet).unwrap();
    p.fournisseurs_preferes
        .insert("image".into(), "gen-pref/ex/image-1".into());
    projet::ecrire(&b.projet, &p).unwrap();
    let appel = b.lancer(image("Un phare"));
    let carte = b.carte().await;
    let ContenuCarte::Cout(c) = &carte.contenu else {
        panic!("{:?}", carte.contenu)
    };
    assert_eq!(
        c.modele, "ex/image-1",
        "la préférence l'emporte sur le moins cher"
    );
    b.repondre(
        &carte,
        ReponseCarte::Cout(ReponseCout {
            generer: false,
            son: None,
        }),
    );
    fin(appel).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn fournisseurs_lire_dit_la_presence_de_la_cle_jamais_la_cle() {
    let b = banc("gen-lire", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    let texte = b
        .etat
        .appel_outil(AppelOutil::FournisseursLire(None))
        .await
        .unwrap();
    assert!(texte.contains("Faux (clé présente)"), "{texte}");
    assert!(texte.contains("≈ 0,03 $/image"));
    assert!(
        texte.contains("≈ 0,1 $/s") || texte.contains("≈ 0,10 $/s"),
        "{texte}"
    );
    assert!(texte.contains("Voie gratuite"));
    assert!(texte.contains("Budget : ce projet a dépensé 0,00 $"));
    assert!(texte.contains(
        "Propose toujours aussi la voie gratuite. La personne voit le prix avant tout appel."
    ));
    assert!(!texte.contains(&b.serveur.cle()));
    let seul = b
        .etat
        .appel_outil(AppelOutil::FournisseursLire(Some(UsageGeneration::Voix)))
        .await
        .unwrap();
    assert!(
        seul.contains("Voix") && !seul.contains("## Image"),
        "{seul}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn generer_dans_une_session_de_marque_dit_qu_il_n_y_a_pas_de_projet() {
    let tmp = TempDir::new().unwrap();
    let marque = tmp.path().join("marques/acme");
    std::fs::create_dir_all(&marque).unwrap();
    marques::ecrire(&marque, &Marque::nouvelle("Acme")).unwrap();
    let etat = etat_de_test_avec(&marque, Arc::new(|_| {}));
    assert!(etat.session_de_marque);
    let e = etat
        .appel_outil(AppelOutil::Generer(image("Un phare")))
        .await
        .unwrap_err();
    assert!(e.contains("pas de projet"), "{e}");
}

/// La requête reçue par le faux SDK pour ce texte de demande.
fn requete_du_sdk(texte: &str) -> serde_json::Value {
    crate::generation::requetes_du_faux_sdk()
        .into_iter()
        .rev()
        .find(|r| r["texte"] == texte)
        .unwrap_or_else(|| panic!("aucune requête du SDK pour « {texte} »"))
}

fn video_son(texte: &str) -> DemandeGenerer {
    DemandeGenerer {
        usage: UsageGeneration::Video,
        modele: Some("ex/video-son".into()),
        duree_s: Some(4.0),
        ..image(texte)
    }
}

fn cout(carte: &Carte) -> &CarteCout {
    let ContenuCarte::Cout(c) = &carte.contenu else {
        panic!("carte de coût attendue : {:?}", carte.contenu)
    };
    c
}

fn reponse(generer: bool, son: Option<bool>) -> ReponseCarte {
    ReponseCarte::Cout(ReponseCout { generer, son })
}

#[tokio::test(flavor = "multi_thread")]
async fn par_defaut_la_video_est_sans_son_et_la_personne_peut_ajouter_le_son() {
    let mut b = banc("gen-son-ajout", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    let texte = "Un phare qui parle";
    let appel = b.lancer(video_son(texte));
    let carte = b.carte().await;
    let c = cout(&carte);
    assert!(!c.son);
    assert_eq!(c.devis, Montant(800_000));
    assert_eq!(c.detail, "4 s × 0,20 $/s = 0,80 $");
    assert_eq!(c.devis_autre, Some(Montant(1_200_000)));
    assert_eq!(
        c.detail_autre.as_deref(),
        Some("4 s × 0,30 $/s (avec son) = 1,20 $")
    );
    // Elle bascule sur « avec son » et accepte.
    b.repondre(&carte, reponse(true, Some(true)));
    let reponse_agent = fin(appel).await.unwrap();
    assert!(
        reponse_agent.contains("1,20 $") && reponse_agent.contains("avec son"),
        "{reponse_agent}"
    );

    assert_eq!(
        requete_du_sdk(texte)["options_fournisseur"]["generate_audio"],
        true
    );
    let lignes = b.lignes();
    assert_eq!(lignes.len(), 1);
    assert_eq!(lignes[0].son, Some(true));
    assert_eq!(lignes[0].devis, Montant(1_200_000));
    assert_eq!(b.fournisseurs.journal().lire()[0].ligne.son, Some(true));
    let fiche: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            b.projet.join(
                lignes[0]
                    .fichier
                    .as_ref()
                    .unwrap()
                    .replace(".mp4", ".fiche.json"),
            ),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(fiche["demande"]["son"], true);
    assert_eq!(fiche["devis"], 1_200_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn sans_bascule_le_choix_de_la_carte_part_tel_quel() {
    let mut b = banc(
        "gen-son-defaut",
        Autonomie::FaisEtMontre,
        Options::default(),
    );
    b.cle();
    let texte = "Un phare muet";
    let appel = b.lancer(video_son(texte));
    let carte = b.carte().await;
    b.repondre(&carte, reponse(true, None));
    let t = fin(appel).await.unwrap();
    assert!(t.contains("sans son") && t.contains("0,80 $"), "{t}");
    assert_eq!(
        requete_du_sdk(texte)["options_fournisseur"]["generate_audio"],
        false
    );
    assert_eq!(b.lignes()[0].son, Some(false));
}

#[tokio::test(flavor = "multi_thread")]
async fn l_agent_demande_le_son_la_personne_l_enleve() {
    let mut b = banc("gen-son-agent", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    let texte = "Un phare, ambiance";
    // Sans modèle imposé : seuls les modèles avec son restent (le moins cher, « Vidéo », n'en fait pas).
    let mut d = video_son(texte);
    d.modele = None;
    d.son = Some(true);
    let appel = b.lancer(d);
    let carte = b.carte().await;
    let c = cout(&carte);
    assert_eq!(c.modele, "ex/video-son");
    assert!(c.son);
    assert_eq!(c.devis, Montant(1_200_000));
    assert_eq!(c.devis_autre, Some(Montant(800_000)));
    b.repondre(&carte, reponse(true, Some(false)));
    let t = fin(appel).await.unwrap();
    assert!(t.contains("sans son") && t.contains("0,80 $"), "{t}");
    assert_eq!(
        requete_du_sdk(texte)["options_fournisseur"]["generate_audio"],
        false
    );
    let lignes = b.lignes();
    assert_eq!(
        (lignes[0].son, lignes[0].devis),
        (Some(false), Montant(800_000))
    );
    assert_eq!(
        b.fournisseurs.journal().depense_mois_courant(),
        Montant(800_000)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn la_bascule_recontrole_le_budget() {
    let mut b = banc(
        "gen-son-plafond",
        Autonomie::FaisEtMontre,
        Options::default(),
    );
    b.cle();
    // 0,80 $ passe sous le plafond du projet (1 $), pas 1,20 $.
    crate::fournisseurs::projet_plafond_ecrire_sync(&b.projet, Some(Montant(1_000_000))).unwrap();
    let appel = b.lancer(video_son("Un phare cher"));
    let carte = b.carte().await;
    assert_eq!(cout(&carte).devis, Montant(800_000));
    b.repondre(&carte, reponse(true, Some(true)));
    let carte = b.carte().await;
    let ContenuCarte::Plafond(p) = &carte.contenu else {
        panic!("carte de plafond attendue : {:?}", carte.contenu)
    };
    assert_eq!(p.devis, Montant(1_200_000));
    assert!(p.detail.contains("(avec son)"), "{}", p.detail);
    b.repondre(
        &carte,
        ReponseCarte::Plafond(ReponsePlafond { releve: false }),
    );
    let t = fin(appel).await.unwrap();
    assert!(t.starts_with("Génération bloquée"), "{t}");
    assert!(b.serveur.requetes().is_empty());
    assert!(b.lignes().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn sans_cle_avec_son_seuls_les_fournisseurs_avec_son_sont_proposes() {
    let mut b = banc("gen-son-cle", Autonomie::FaisEtMontre, Options::default());
    let mut d = video_son("Un phare");
    d.modele = None;
    d.son = Some(true);
    let appel = b.lancer(d);
    let carte = b.carte().await;
    let ContenuCarte::CleManquante(c) = &carte.contenu else {
        panic!("carte de clé attendue : {:?}", carte.contenu)
    };
    assert!(!c.options.is_empty());
    for o in &c.options {
        assert!(o.detail.contains("(avec son)"), "{o:?}");
    }
    let o = c
        .options
        .iter()
        .find(|o| o.fournisseur == "gen-son-cle")
        .unwrap();
    assert_eq!(o.modele, "ex/video-son");
    b.repondre(
        &carte,
        ReponseCarte::CleManquante(ReponseCleManquante { fournisseur: None }),
    );
    assert!(fin(appel).await.unwrap().contains("faire sans"));
}

// ------------------------------------------------------------------------------- Lot d'images

fn lot(textes: &[&str]) -> DemandeLot {
    DemandeLot {
        images: textes
            .iter()
            .map(|t| ImageLot {
                texte: (*t).into(),
                nom: None,
                images: vec![],
            })
            .collect(),
        format: None,
        fournisseur: None,
        modele: Some("ex/image-1".into()),
        raison: Some("Storyboard du script.".into()),
    }
}

impl Banc {
    fn lancer_lot(&self, l: DemandeLot) -> tokio::task::JoinHandle<Result<String, String>> {
        let etat = self.etat.clone();
        tokio::spawn(async move { etat.appel_outil(AppelOutil::GenererLot(l)).await })
    }

    fn lancer_voix(&self, p: PropositionVoix) -> tokio::task::JoinHandle<Result<String, String>> {
        let etat = self.etat.clone();
        tokio::spawn(async move { etat.appel_outil(AppelOutil::VoixProposer(p)).await })
    }
}

fn reponse_lot(generer: bool, gardees: &[usize]) -> ReponseCarte {
    ReponseCarte::CoutLot(ReponseCoutLot {
        generer,
        gardees: gardees.to_vec(),
    })
}

fn carte_lot(carte: &Carte) -> &crate::cartes::CarteCoutLot {
    let ContenuCarte::CoutLot(c) = &carte.contenu else {
        panic!("carte de coût de lot attendue : {:?}", carte.contenu)
    };
    c
}

#[tokio::test(flavor = "multi_thread")]
async fn lot_accepte_avec_une_image_decochee() {
    let mut b = banc("gen-lot-ok", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    let appel = b.lancer_lot(lot(&["Un phare", "La mer", "Le port"]));

    // Une seule carte pour tout le lot, même en « fais et montre » : c'est payant.
    let carte = b.carte().await;
    let c = carte_lot(&carte);
    assert_eq!(c.fournisseur, "gen-lot-ok");
    assert_eq!(c.modele, "ex/image-1");
    assert_eq!(c.images.len(), 3);
    assert!(c.images.iter().all(|i| i.devis == Montant(30_000)));
    assert_eq!(c.images[1].texte, "La mer");
    assert_eq!(
        c.images
            .iter()
            .map(|i| i.fichier.as_str())
            .collect::<Vec<_>>(),
        ["01", "02", "03"]
    );
    assert_eq!(c.total, Montant(90_000));
    assert_eq!(c.dossier, "sources/genere/storyboard");
    assert_eq!(c.raison.as_deref(), Some("Storyboard du script."));
    b.repondre(&carte, reponse_lot(true, &[0, 2]));

    let texte = fin(appel).await.unwrap();
    assert!(texte.contains("2 image(s) sur 3"), "{texte}");
    assert!(texte.contains("0,06 $"), "{texte}");
    assert!(
        texte.contains("image 1 : sources/genere/storyboard/01.png"),
        "{texte}"
    );
    assert!(
        texte.contains("image 3 : sources/genere/storyboard/03.png"),
        "{texte}"
    );
    assert!(texte.contains("décoché les images 2"), "{texte}");
    let dossier = b.projet.join("sources/genere/storyboard");
    assert!(dossier.join("01.png").is_file() && dossier.join("03.png").is_file());
    assert!(!dossier.join("02.png").exists());

    // Une fiche par image, sans la clé.
    for nom in ["01", "03"] {
        let brut = std::fs::read_to_string(dossier.join(format!("{nom}.fiche.json"))).unwrap();
        assert!(!brut.contains(&b.serveur.cle()));
        let v: serde_json::Value = serde_json::from_str(&brut).unwrap();
        assert_eq!(v["modele"], "ex/image-1");
        assert_eq!(v["devis"], 30_000);
    }
    let fiche3: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dossier.join("03.fiche.json")).unwrap())
            .unwrap();
    assert_eq!(fiche3["demande"]["texte"], "Le port");

    // Une ligne de journal par image générée (projet et app).
    let lignes = b.lignes();
    assert_eq!(lignes.len(), 2);
    assert!(lignes.iter().all(|l| l.statut == StatutCout::Reussie));
    assert_eq!(b.fournisseurs.journal().lire().len(), 2);
    assert_eq!(
        b.fournisseurs.journal().depense_mois_courant(),
        Montant(60_000)
    );

    // « Image 1 sur 2 », « Image 2 sur 2 » : l'indice suit les images gardées.
    b.rx.close();
    while let Some(s) = b.rx.recv().await {
        b.vus.push(s);
    }
    let rangs: Vec<_> = b
        .vus
        .iter()
        .filter_map(|s| match s {
            Sortie::GenerationFin(f) => f.lot.map(|l| (l.rang, l.total, f.issue)),
            _ => None,
        })
        .collect();
    assert_eq!(
        rangs,
        [
            (1, 2, IssueGeneration::Reussie),
            (2, 2, IssueGeneration::Reussie)
        ]
    );
    assert!(b.vus.iter().any(
        |s| matches!(s, Sortie::Generation(g) if g.lot == Some(IndiceLot { rang: 2, total: 2 }))
    ));
    assert_eq!(b.cartes_vues(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn un_second_storyboard_n_ecrase_pas_le_premier() {
    let mut b = banc("gen-lot-deux", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    for dossier in ["storyboard", "storyboard-2"] {
        let appel = b.lancer_lot(lot(&["Un phare", "La mer"]));
        let carte = b.carte().await;
        assert_eq!(
            carte_lot(&carte).dossier,
            format!("sources/genere/{dossier}")
        );
        b.repondre(&carte, reponse_lot(true, &[0, 1]));
        let texte = fin(appel).await.unwrap();
        assert!(
            texte.contains(&format!("sources/genere/{dossier}/02.png")),
            "{texte}"
        );
    }
    assert!(b.projet.join("sources/genere/storyboard/01.png").is_file());
    assert!(b
        .projet
        .join("sources/genere/storyboard-2/01.png")
        .is_file());
    assert_eq!(b.lignes().len(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn lot_refuse_ne_depense_rien() {
    let mut b = banc("gen-lot-refus", Autonomie::DemandeTout, Options::default());
    b.cle();
    let appel = b.lancer_lot(lot(&["Un phare", "La mer"]));
    let carte = b.carte().await;
    b.repondre(&carte, reponse_lot(false, &[0, 1]));
    let texte = fin(appel).await.unwrap();
    assert!(
        texte.contains("préféré ne pas payer") && texte.contains("0,06 $"),
        "{texte}"
    );
    assert!(b.serveur.requetes().is_empty());
    assert!(b.lignes().is_empty());
    assert!(!b.projet.join("sources/genere").exists());

    // Tout décoché : rien non plus.
    let appel = b.lancer_lot(lot(&["Un phare", "La mer"]));
    let carte = b.carte().await;
    b.repondre(&carte, reponse_lot(true, &[]));
    let texte = fin(appel).await.unwrap();
    assert_eq!(texte, champ_mcp::fournisseurs::texte_lot_vide());
    assert!(b.serveur.requetes().is_empty() && b.lignes().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn le_plafond_se_controle_sur_le_total_des_images_gardees() {
    let mut b = banc(
        "gen-lot-plafond",
        Autonomie::FaisEtMontre,
        Options::default(),
    );
    b.cle();
    let mut p = projet::lire(&b.projet).unwrap();
    p.plafond = Some(Montant(70_000)); // 0,07 $ : trois images (0,09 $) le dépassent, deux non.
    projet::ecrire(&b.projet, &p).unwrap();

    // Les trois images gardées : carte Plafond avec le total ; « faire sans » bloque.
    let appel = b.lancer_lot(lot(&["Un phare", "La mer", "Le port"]));
    let carte = b.carte().await;
    assert_eq!(carte_lot(&carte).plafond_projet, Some(Montant(70_000)));
    b.repondre(&carte, reponse_lot(true, &[0, 1, 2]));
    let carte = b.carte().await;
    let ContenuCarte::Plafond(c) = &carte.contenu else {
        panic!("carte de plafond attendue : {:?}", carte.contenu)
    };
    assert_eq!(c.devis, Montant(90_000));
    assert!(matches!(
        c.blocage,
        champ_core::budget::Blocage::ProjetDepasse { .. }
    ));
    b.repondre(
        &carte,
        ReponseCarte::Plafond(ReponsePlafond { releve: false }),
    );
    let texte = fin(appel).await.unwrap();
    assert!(texte.starts_with("Génération bloquée"), "{texte}");
    assert!(b.serveur.requetes().is_empty() && b.lignes().is_empty());

    // Deux images gardées : le total passe, pas de carte Plafond.
    let appel = b.lancer_lot(lot(&["Un phare", "La mer", "Le port"]));
    let carte = b.carte().await;
    b.repondre(&carte, reponse_lot(true, &[0, 2]));
    let texte = fin(appel).await.unwrap();
    assert!(texte.contains("2 image(s) sur 3"), "{texte}");
    assert_eq!(b.cartes_vues(), 3);
    assert_eq!(b.lignes().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn arreter_au_milieu_ne_lance_pas_le_reste() {
    let mut b = banc("gen-lot-arret", Autonomie::FaisEtMontre, Options::default());
    b.cle();
    let appel = b.lancer_lot(lot(&["Un phare", "LENT : la mer", "Le port"]));
    let carte = b.carte().await;
    b.repondre(&carte, reponse_lot(true, &[0, 1, 2]));
    b.attendre(|s| {
        matches!(s, Sortie::Generation(g) if g.lot.is_some_and(|l| l.rang == 2)
            && matches!(g.etape, EtapeGeneration::EnCours { .. }))
    })
    .await;
    b.etat.annulation.store(true, Ordering::SeqCst);
    let texte = fin(appel).await.unwrap();
    assert!(texte.contains("1 image(s) sur 3"), "{texte}");
    assert!(
        texte.contains("image 1 : sources/genere/storyboard/01.png"),
        "{texte}"
    );
    assert!(
        texte.contains("arrêté le lot")
            && texte.contains("images 3 n'ont ni été générées ni payées"),
        "{texte}"
    );
    // Image 1 réussie, image 2 annulée (ligne), image 3 jamais lancée (pas de ligne).
    let lignes = b.lignes();
    assert_eq!(lignes.len(), 2);
    assert_eq!(lignes[0].statut, StatutCout::Reussie);
    assert_eq!(lignes[1].statut, StatutCout::Annulee);
    assert!(b.projet.join("sources/genere/storyboard/01.png").is_file());
    assert!(!b.projet.join("sources/genere/storyboard/03.png").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn lot_sans_cle_montre_le_devis_du_lot_puis_faire_sans() {
    let mut b = banc(
        "gen-lot-sans-cle",
        Autonomie::ProposeEtAttends,
        Options::default(),
    );
    let appel = b.lancer_lot(lot(&["Un phare", "La mer", "Le port"]));
    let carte = b.carte().await;
    let ContenuCarte::CleManquante(c) = &carte.contenu else {
        panic!("carte de clé attendue : {:?}", carte.contenu)
    };
    assert_eq!(c.texte, "Storyboard de 3 images");
    let o = c
        .options
        .iter()
        .find(|o| o.fournisseur == "gen-lot-sans-cle")
        .expect("notre fournisseur est proposé");
    assert_eq!(o.devis, Montant(90_000));
    assert!(o.detail.starts_with("3 images ×"), "{}", o.detail);
    b.repondre(
        &carte,
        ReponseCarte::CleManquante(ReponseCleManquante { fournisseur: None }),
    );
    assert_eq!(
        fin(appel).await.unwrap(),
        champ_mcp::fournisseurs::texte_faire_sans()
    );
    assert!(b.serveur.requetes().is_empty() && b.lignes().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn lot_dans_une_session_de_marque_dit_qu_il_n_y_a_pas_de_projet() {
    let tmp = TempDir::new().unwrap();
    let marque = tmp.path().join("marques/acme");
    std::fs::create_dir_all(&marque).unwrap();
    marques::ecrire(&marque, &Marque::nouvelle("Acme")).unwrap();
    let etat = etat_de_test_avec(&marque, Arc::new(|_| {}));
    let e = etat
        .appel_outil(AppelOutil::GenererLot(lot(&["Un phare"])))
        .await
        .unwrap_err();
    assert!(e.contains("pas de projet"), "{e}");
}

// ------------------------------------------------------------------------------------ Choix de voix

fn voix(id: &str, nom: &str) -> VoixProposee {
    VoixProposee {
        fournisseur: id.into(),
        voix: nom.into(),
        modele: None,
        pourquoi: Some(format!("{nom} est posée.")),
    }
}

fn carte_voix(carte: &Carte) -> &crate::cartes::CarteChoixVoix {
    let ContenuCarte::ChoixVoix(c) = &carte.contenu else {
        panic!("carte de choix de voix attendue : {:?}", carte.contenu)
    };
    c
}

#[tokio::test(flavor = "multi_thread")]
async fn voix_proposer_la_personne_choisit_sans_rien_generer() {
    let mut b = banc("gen-voix", Autonomie::FaisEtMontre, Options::default());
    let appel = b.lancer_voix(PropositionVoix {
        voix: vec![
            voix("gen-voix", "Ana"),
            VoixProposee {
                modele: Some("ex/voix-tts".into()),
                ..voix("Faux", "Bob")
            },
            voix("inconnu", "Zed"),
        ],
        texte_essai: Some("Bienvenue.".into()),
    });
    let carte = b.carte().await;
    let c = carte_voix(&carte);
    assert_eq!(c.voix.len(), 3);
    assert_eq!(c.texte_essai.as_deref(), Some("Bienvenue."));
    assert_eq!(c.preselection, None);
    assert!(
        c.voix[0].connu
            && c.voix[0].fournisseur == "gen-voix"
            && c.voix[0].nom_fournisseur == "Faux"
    );
    // Le nom du fournisseur suffit ; le modèle est reconnu.
    assert!(c.voix[1].connu && c.voix[1].fournisseur == "gen-voix");
    assert_eq!(c.voix[1].nom_modele.as_deref(), Some("Voix"));
    assert!(!c.voix[2].connu);
    assert_eq!(c.voix[0].pourquoi.as_deref(), Some("Ana est posée."));
    b.repondre(
        &carte,
        ReponseCarte::ChoixVoix(ReponseChoixVoix {
            choix: Some(1),
            autres: false,
        }),
    );
    let texte = fin(appel).await.unwrap();
    assert!(
        texte.contains("« Bob »") && texte.contains("fournisseur « gen-voix »"),
        "{texte}"
    );
    assert!(
        texte.contains("ex/voix-tts") && texte.contains("Rien n'a été généré"),
        "{texte}"
    );
    assert!(b.serveur.requetes().is_empty() && b.lignes().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn voix_proposer_la_personne_veut_d_autres_voix() {
    let mut b = banc(
        "gen-voix-autres",
        Autonomie::FaisEtMontre,
        Options::default(),
    );
    let appel = b.lancer_voix(PropositionVoix {
        voix: vec![voix("gen-voix-autres", "Ana")],
        texte_essai: None,
    });
    let carte = b.carte().await;
    b.repondre(
        &carte,
        ReponseCarte::ChoixVoix(ReponseChoixVoix {
            choix: None,
            autres: true,
        }),
    );
    assert_eq!(
        fin(appel).await.unwrap(),
        champ_mcp::fournisseurs::texte_autres_voix()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn voix_proposer_preselectionne_la_voix_de_la_marque() {
    let mut b = banc(
        "gen-voix-marque",
        Autonomie::FaisEtMontre,
        Options::default(),
    );
    let travail = b.projet.parent().unwrap().to_path_buf();
    let dossier = travail.join("marques/acme");
    std::fs::create_dir_all(&dossier).unwrap();
    let mut m = Marque::nouvelle("Acme");
    m.voix = Some(champ_core::marques::Voix {
        fournisseur: "Faux".into(),
        nom: "Bob".into(),
    });
    marques::ecrire(&dossier, &m).unwrap();
    let mut p = projet::lire(&b.projet).unwrap();
    p.marque = Some("acme".into());
    projet::ecrire(&b.projet, &p).unwrap();

    // Dans la liste : présélectionnée à sa place.
    let appel = b.lancer_voix(PropositionVoix {
        voix: vec![
            voix("gen-voix-marque", "Ana"),
            voix("gen-voix-marque", "bob"),
        ],
        texte_essai: None,
    });
    let carte = b.carte().await;
    let c = carte_voix(&carte);
    assert_eq!(c.voix.len(), 2);
    assert_eq!(c.preselection, Some(1));
    assert!(c.voix[1].marque && !c.voix[0].marque);
    b.repondre(
        &carte,
        ReponseCarte::ChoixVoix(ReponseChoixVoix {
            choix: Some(1),
            autres: false,
        }),
    );
    assert!(fin(appel).await.unwrap().contains("« bob »"));

    // Absente de la liste : ajoutée en tête.
    let appel = b.lancer_voix(PropositionVoix {
        voix: vec![voix("gen-voix-marque", "Ana")],
        texte_essai: None,
    });
    let carte = b.carte().await;
    let c = carte_voix(&carte);
    assert_eq!(c.voix.len(), 2);
    assert_eq!(c.preselection, Some(0));
    assert!(c.voix[0].marque && c.voix[0].voix == "Bob" && c.voix[0].connu);
    b.repondre(
        &carte,
        ReponseCarte::ChoixVoix(ReponseChoixVoix {
            choix: None,
            autres: true,
        }),
    );
    fin(appel).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn voix_proposer_reste_permis_dans_une_session_de_marque() {
    let tmp = TempDir::new().unwrap();
    let marque = tmp.path().join("marques/acme");
    std::fs::create_dir_all(&marque).unwrap();
    marques::ecrire(&marque, &Marque::nouvelle("Acme")).unwrap();
    let (tx, mut rx) = unbounded_channel();
    let etat = etat_de_test_avec(
        &marque,
        Arc::new(move |s| {
            let _ = tx.send(s);
        }),
    );
    *verrou(&etat.commun.fournisseurs) = Some(EtatFournisseurs::nouveau(
        tmp.path().join("config"),
        tmp.path().join("ecoutes"),
    ));
    let e2 = etat.clone();
    let appel = tokio::spawn(async move {
        e2.appel_outil(AppelOutil::VoixProposer(PropositionVoix {
            voix: vec![voix("gemini", "Algieba")],
            texte_essai: None,
        }))
        .await
    });
    let carte = loop {
        if let Sortie::Carte(c) = rx.recv().await.unwrap() {
            break c.carte;
        }
    };
    assert!(matches!(carte.contenu, ContenuCarte::ChoixVoix(_)));
    etat.repondre(
        &carte.id,
        ReponseCarte::ChoixVoix(ReponseChoixVoix {
            choix: None,
            autres: true,
        }),
    )
    .unwrap();
    assert!(fin(appel).await.is_ok());
}
