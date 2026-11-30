//! Gravure des sous-titres dans un mp4, par un second passage FFmpeg (lot L4.13).
//!
//! # Pourquoi un second passage
//!
//! HyperFrames rend la composition ; les sous-titres viennent de la transcription et se calculent après
//! coup, sur le film tel qu'il est monté. On les grave donc dans le mp4 fini : FFmpeg lit
//! `<fichier>.mp4`, applique le filtre `ass` (libass), réencode la vidéo en H.264 et **copie l'audio**
//! (`-c:a copy`). La sortie est écrite sous un nom provisoire, puis remplace le mp4.
//!
//! # Qualité
//!
//! HyperFrames 0.9.104 encode en libx264 `yuv420p` : brouillon = `ultrafast`, CRF 28 ; livraison
//! (`delivery`) = `fast`, CRF 15. Le second passage est une deuxième génération : on prend `veryfast`
//! CRF 24 en brouillon et `fast` CRF 14 en livraison, pour une qualité visuelle équivalente.
//!
//! # Style
//!
//! IBM Plex Sans semi-gras (OFL, `polices/`, embarquée dans l'exécutable), blanc, contour graphite léger,
//! en bas dans la zone sûre, deux lignes au plus (pas de retour à la ligne automatique : les lignes sont
//! celles du `.srt`). Le fichier `.ass` est généré à la taille réelle de l'image (`PlayRes` = taille de la
//! vidéo), donc la taille de la police est en pixels. Voir [`Style::pour`].
//!
//! # Chemins
//!
//! Le filtre ne reçoit que des **noms relatifs** (`sous-titres.ass`, `polices`), avec le dossier
//! provisoire comme dossier courant : aucun deux-points ni barre oblique inverse de chemin Windows dans
//! la ligne de filtre. [`echapper_filtre`] reste appliqué, par prudence.
//!
//! # libass
//!
//! Il faut un FFmpeg avec libass (filtres `ass` et `subtitles`). [`verifier_libass`] le contrôle avant le
//! rendu : sinon, l'erreur « gravure des sous-titres indisponible avec ce FFmpeg ».

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use champ_core::projet::Format;
use champ_core::sous_titres::SousTitre;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

use crate::pack::Annulation;
use crate::rendu::Qualite;
use crate::sonde;

/// IBM Plex Sans SemiBold 3.006 (`@ibm/plex-sans@2.0.0`, dépôt IBM/plex), licence SIL OFL 1.1.
const POLICE: &[u8] = include_bytes!("../polices/IBMPlexSans-SemiBold.ttf");
/// Licence de la police, écrite à côté d'elle.
const LICENCE_POLICE: &str = include_str!("../polices/LICENSE.txt");
/// Nom de famille de la police, tel que libass le cherche. La v2.0.0 d'IBM Plex nomme ainsi le semi-gras
/// (« SmBld ») ; « IBM Plex Sans » avec une graisse ne le trouve pas (libass retombe sur une autre police).
const FAMILLE: &str = "IBM Plex Sans SmBld";

const FICHIER_ASS: &str = "sous-titres.ass";
const DOSSIER_POLICES: &str = "polices";

/// Ce qui peut empêcher de graver.
#[derive(Debug, thiserror::Error)]
pub enum ErreurGravure {
    #[error("Gravure des sous-titres indisponible avec ce FFmpeg (il n'a pas libass).")]
    Indisponible,
    #[error("Impossible de lancer FFmpeg ({programme}) : {detail}")]
    Lancement { programme: String, detail: String },
    #[error("La gravure des sous-titres a échoué{} :\n{sortie}", code.map(|c| format!(" (code {c})")).unwrap_or_default())]
    Echec { code: Option<i32>, sortie: String },
    #[error("Gravure annulée.")]
    Annule,
    #[error("{0}")]
    Io(String),
}

/// Réglages d'affichage selon la forme de l'image. Tout est proportionnel à la hauteur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// Taille de la police, en pixels.
    pub taille: f64,
    /// Épaisseur du contour, en pixels.
    pub contour: f64,
    /// Distance du bas de l'image au bas du texte, en pixels.
    pub marge_basse: f64,
    /// Marge à gauche et à droite, en pixels.
    pub marge_laterale: f64,
}

impl Style {
    /// Style pour une image de `largeur` x `hauteur` pixels.
    ///
    /// | image | taille (hauteur) | marge basse | caractères par ligne |
    /// |---|---|---|---|
    /// | 16:9 | 5,5 % | 8 % | 42 |
    /// | 9:16 | 3,7 % (≈ 6,6 % de la largeur : plus grand à l'œil) | 15 % (au-dessus de l'interface des réseaux) | 24 |
    /// | 1:1 | 5 % | 9 % | 30 |
    /// | 4:5 | 4,5 % | 10 % | 30 |
    ///
    /// La taille est ensuite réduite au besoin pour qu'une ligne pleine tienne dans 88 % de la largeur.
    pub fn pour(largeur: u32, hauteur: u32) -> Self {
        let (l, h) = (f64::from(largeur.max(1)), f64::from(hauteur.max(1)));
        let format = format_des_dimensions(largeur, hauteur);
        let (part, marge, cpl) = match format {
            Format::Paysage => (0.055, 0.08, 42.0),
            Format::Vertical => (0.037, 0.15, 24.0),
            Format::Carre => (0.05, 0.09, 30.0),
            Format::Portrait => (0.045, 0.10, 30.0),
        };
        // Largeur moyenne d'un caractère de Plex Sans semi-gras : environ 0,54 em.
        let taille = (h * part).min(0.88 * l / (cpl * 0.54)).round().max(8.0);
        Self {
            taille,
            contour: (taille * 0.055).max(1.0),
            marge_basse: (h * marge).round(),
            marge_laterale: (l * 0.06).round(),
        }
    }
}

/// Le format le plus proche d'une image de cette taille.
pub fn format_des_dimensions(largeur: u32, hauteur: u32) -> Format {
    let r = f64::from(largeur.max(1)) / f64::from(hauteur.max(1));
    [
        (Format::Paysage, 16.0 / 9.0),
        (Format::Vertical, 9.0 / 16.0),
        (Format::Carre, 1.0),
        (Format::Portrait, 4.0 / 5.0),
    ]
    .into_iter()
    .min_by(|a, b| (a.1 - r).abs().total_cmp(&(b.1 - r).abs()))
    .map_or(Format::Paysage, |(f, _)| f)
}

/// Échappe une valeur pour une option de filtre FFmpeg, aux deux niveaux (option, puis graphe de filtres).
///
/// Les `\` sont d'abord changés en `/` (Windows les accepte), puis `\`, `'` et `:` sont échappés pour
/// l'option, puis `\`, `'`, `[`, `]`, `,` et `;` pour le graphe. `C:\a b\x.ass` donne `C\\:/a b/x.ass`.
pub fn echapper_filtre(valeur: &str) -> String {
    fn echapper(s: &str, speciaux: &[char]) -> String {
        let mut sortie = String::with_capacity(s.len() + 4);
        for c in s.chars() {
            if speciaux.contains(&c) {
                sortie.push('\\');
            }
            sortie.push(c);
        }
        sortie
    }
    let droit = valeur.replace('\\', "/");
    let option = echapper(&droit, &['\\', '\'', ':']);
    echapper(&option, &['\\', '\'', '[', ']', ',', ';'])
}

fn temps_ass(s: f64) -> String {
    let cs = (s.max(0.0) * 100.0).round() as u64;
    format!(
        "{}:{:02}:{:02}.{:02}",
        cs / 360_000,
        cs / 6000 % 60,
        cs / 100 % 60,
        cs % 100
    )
}

fn texte_ass(ligne: &str) -> String {
    ligne
        .chars()
        .filter(|c| !matches!(c, '{' | '}' | '\\' | '\n' | '\r'))
        .collect()
}

/// Écrit le script `.ass` pour une vidéo de `largeur` x `hauteur` pixels.
pub fn ecrire_ass(sous_titres: &[SousTitre], largeur: u32, hauteur: u32) -> String {
    let s = Style::pour(largeur, hauteur);
    let mut ass = String::new();
    let _ = write!(
        ass,
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {largeur}\nPlayResY: {hauteur}\nWrapStyle: 2\nScaledBorderAndShadow: yes\n\n\
         [V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
         Style: Defaut,{FAMILLE},{},&H00FFFFFF,&H00FFFFFF,&H40101114,&H00000000,0,0,0,0,100,100,0,0,1,{:.1},0,2,{},{},{},1\n\n\
         [Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        s.taille, s.contour, s.marge_laterale, s.marge_laterale, s.marge_basse
    );
    for st in sous_titres {
        let texte: Vec<String> = st.lignes.iter().map(|l| texte_ass(l)).collect();
        let _ = writeln!(
            ass,
            "Dialogue: 0,{},{},Defaut,,0,0,0,,{}",
            temps_ass(st.debut_s),
            temps_ass(st.fin_s),
            texte.join("\\N")
        );
    }
    ass
}

fn masquer(commande: &mut Command) {
    #[cfg(windows)]
    commande.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    #[cfg(not(windows))]
    let _ = commande;
}

/// Le FFmpeg a-t-il libass (filtres `ass` et `subtitles`) ?
///
/// # Erreurs
///
/// [`ErreurGravure::Indisponible`] sans libass ; [`ErreurGravure::Lancement`] si FFmpeg ne se lance pas.
pub async fn verifier_libass(ffmpeg: &Path) -> Result<(), ErreurGravure> {
    let mut c = Command::new(ffmpeg);
    c.args(["-hide_banner", "-filters"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    masquer(&mut c);
    let sortie = c.output().await.map_err(|e| ErreurGravure::Lancement {
        programme: ffmpeg.display().to_string(),
        detail: e.to_string(),
    })?;
    if filtres_libass(&String::from_utf8_lossy(&sortie.stdout)) {
        Ok(())
    } else {
        Err(ErreurGravure::Indisponible)
    }
}

/// La sortie de `ffmpeg -filters` liste-t-elle `ass` et `subtitles` ?
fn filtres_libass(sortie: &str) -> bool {
    let a = |nom: &str| {
        sortie
            .lines()
            .any(|l| l.split_whitespace().nth(1) == Some(nom))
    };
    a("ass") && a("subtitles")
}

/// Grave `sous_titres` dans `mp4` (remplacé en cas de succès, intact sinon).
///
/// `progression` reçoit une fraction de 0 à 1. `ffprobe` donne la taille et la durée du film.
///
/// # Erreurs
///
/// Voir [`ErreurGravure`].
pub async fn graver(
    ffmpeg: &Path,
    ffprobe: &Path,
    mp4: &Path,
    sous_titres: &[SousTitre],
    qualite: Qualite,
    progression: impl Fn(f32),
    annulation: &Annulation,
) -> Result<(), ErreurGravure> {
    let infos = sonde::sonder(ffprobe, mp4).map_err(|e| ErreurGravure::Io(e.to_string()))?;
    let (Some(l), Some(h)) = (infos.largeur, infos.hauteur) else {
        return Err(ErreurGravure::Io(
            "Le rendu n'a pas d'image : impossible de graver des sous-titres.".into(),
        ));
    };
    let travail = tempfile::tempdir().map_err(|e| ErreurGravure::Io(e.to_string()))?;
    let polices = travail.path().join(DOSSIER_POLICES);
    let io = |e: std::io::Error| ErreurGravure::Io(e.to_string());
    fs::create_dir_all(&polices).map_err(io)?;
    fs::write(polices.join("IBMPlexSans-SemiBold.ttf"), POLICE).map_err(io)?;
    fs::write(polices.join("LICENSE.txt"), LICENCE_POLICE).map_err(io)?;
    fs::write(
        travail.path().join(FICHIER_ASS),
        ecrire_ass(sous_titres, l, h),
    )
    .map_err(io)?;

    let dossier = mp4.parent().unwrap_or(Path::new("."));
    let provisoire: PathBuf = dossier.join(format!(
        ".{}.grave.mp4",
        mp4.file_stem()
            .map_or_else(|| "film".to_string(), |s| s.to_string_lossy().into_owned())
    ));
    let (preset, crf) = match qualite {
        Qualite::Brouillon => ("veryfast", "24"),
        Qualite::Hd1080 | Qualite::Uhd4k => ("fast", "14"),
    };
    let filtre = format!(
        "ass={}:fontsdir={}",
        echapper_filtre(FICHIER_ASS),
        echapper_filtre(DOSSIER_POLICES)
    );
    let mut c = Command::new(ffmpeg);
    c.current_dir(travail.path())
        .args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error"])
        .args(["-progress", "pipe:1", "-nostats", "-i"])
        .arg(mp4)
        .args(["-map", "0:v:0", "-map", "0:a?", "-vf", &filtre])
        .args(["-c:v", "libx264", "-preset", preset, "-crf", crf])
        .args([
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "copy",
            "-movflags",
            "+faststart",
        ])
        .arg(&provisoire)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    masquer(&mut c);
    let mut enfant = c.spawn().map_err(|e| ErreurGravure::Lancement {
        programme: ffmpeg.display().to_string(),
        detail: e.to_string(),
    })?;
    let stdout = enfant.stdout.take().expect("stdout demandé");
    let mut stderr = enfant.stderr.take().expect("stderr demandé");
    let erreurs = tokio::spawn(async move {
        let mut t = String::new();
        let _ = stderr.read_to_string(&mut t).await;
        t
    });
    let mut lignes = BufReader::new(stdout).lines();
    let duree_us = infos.duree.max(0.001) * 1e6;
    let annule = loop {
        tokio::select! {
            l = lignes.next_line() => match l {
                Ok(Some(l)) => {
                    if let Some(us) = l.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
                        progression(((us / duree_us) as f32).clamp(0.0, 1.0));
                    }
                }
                _ => break false,
            },
            () = tokio::time::sleep(Duration::from_millis(100)) => {
                if annulation.est_annulee() { break true; }
            }
        }
    };
    if annule {
        let _ = enfant.kill().await;
        let _ = fs::remove_file(&provisoire);
        return Err(ErreurGravure::Annule);
    }
    let statut = enfant.wait().await.map_err(io)?;
    let sortie = erreurs.await.unwrap_or_default();
    if !statut.success() {
        let _ = fs::remove_file(&provisoire);
        return Err(ErreurGravure::Echec {
            code: statut.code(),
            sortie: sortie.trim().to_string(),
        });
    }
    if fs::metadata(&provisoire).map_or(true, |m| m.len() == 0) {
        let _ = fs::remove_file(&provisoire);
        return Err(ErreurGravure::Echec {
            code: None,
            sortie: "FFmpeg n'a rien écrit.".into(),
        });
    }
    fs::rename(&provisoire, mp4).map_err(io)?;
    progression(1.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echappement_des_chemins_windows_et_speciaux() {
        assert_eq!(echapper_filtre("sous-titres.ass"), "sous-titres.ass");
        assert_eq!(echapper_filtre("polices"), "polices");
        // Barres inverses changées en `/`, deux-points échappé aux deux niveaux.
        assert_eq!(
            echapper_filtre(r"C:\Users\moi\x.ass"),
            r"C\\:/Users/moi/x.ass"
        );
        assert_eq!(echapper_filtre("a'b"), r"a\\\'b");
        assert_eq!(echapper_filtre("a,b;c[d]"), r"a\,b\;c\[d\]");
        assert_eq!(echapper_filtre("/tmp/a b/x.ass"), "/tmp/a b/x.ass");
    }

    #[test]
    fn style_selon_le_format() {
        let p = Style::pour(1920, 1080);
        assert_eq!(p.taille, 59.0);
        assert_eq!(p.marge_basse, 86.0);
        let v = Style::pour(1080, 1920);
        assert_eq!(v.taille, 71.0);
        assert!(v.taille > p.taille, "plus grand en vertical");
        assert!(v.marge_basse > p.marge_basse);
        // 24 caractères tiennent dans 88 % de la largeur.
        assert!(24.0 * 0.54 * v.taille <= 0.88 * 1080.0 + 1.0);
        let c = Style::pour(1080, 1080);
        assert!(30.0 * 0.54 * c.taille <= 0.88 * 1080.0 + 1.0);
        // 4K : tout suit la hauteur.
        assert_eq!(Style::pour(3840, 2160).taille, 119.0);
    }

    #[test]
    fn format_le_plus_proche() {
        assert_eq!(format_des_dimensions(1920, 1080), Format::Paysage);
        assert_eq!(format_des_dimensions(1080, 1920), Format::Vertical);
        assert_eq!(format_des_dimensions(1080, 1080), Format::Carre);
        assert_eq!(format_des_dimensions(1080, 1350), Format::Portrait);
    }

    #[test]
    fn script_ass() {
        let ass = ecrire_ass(
            &[SousTitre {
                debut_s: 1.5,
                fin_s: 3661.25,
                lignes: vec!["Salut {x} \\N".into(), "deux".into()],
            }],
            1920,
            1080,
        );
        assert!(ass.contains("PlayResY: 1080"));
        assert!(ass.contains("Style: Defaut,IBM Plex Sans SmBld,59,"));
        assert!(ass.contains("Dialogue: 0,0:00:01.50,1:01:01.25,Defaut,,0,0,0,,Salut x N\\Ndeux"));
    }

    #[test]
    fn detection_de_libass() {
        let avec = " ... ass               V->V       Render ASS subtitles.\n ... subtitles         V->V       Render text subtitles.\n";
        let sans = " ... null              V->V       Pass.\n TSC allpass A->A x\n";
        assert!(filtres_libass(avec));
        assert!(!filtres_libass(sans));
        assert!(!filtres_libass(" ... ass V->V x\n"));
    }
}
