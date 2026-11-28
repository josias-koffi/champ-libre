//! Traduction des types ACP vers les types Champ. Fonctions pures.

use std::path::PathBuf;

use agent_client_protocol::v1::schema::{
    ContentBlock, PermissionOptionKind, PlanEntryStatus, SessionUpdate, StopReason,
    ToolCallContent, ToolCallLocation, ToolCallStatus, ToolKind,
};
use champ_core::autonomie::GenreAction;

use crate::evenement::{EntreePlan, EvenementAgent, FinDeTour, GenreOption, StatutAgent};

/// Taille maximale du texte de sortie d'un outil, en caractères.
const SORTIE_MAX: usize = 2000;

pub(crate) fn genre(kind: Option<ToolKind>) -> GenreAction {
    match kind {
        Some(ToolKind::Read) => GenreAction::Lire,
        Some(ToolKind::Search) => GenreAction::Chercher,
        Some(ToolKind::Think) => GenreAction::Reflechir,
        Some(ToolKind::Edit) => GenreAction::Modifier,
        Some(ToolKind::Move) => GenreAction::Deplacer,
        Some(ToolKind::Delete) => GenreAction::Supprimer,
        Some(ToolKind::Execute) => GenreAction::Executer,
        Some(ToolKind::Fetch) => GenreAction::Recuperer,
        _ => GenreAction::Autre,
    }
}

pub(crate) fn statut(s: ToolCallStatus) -> StatutAgent {
    match s {
        ToolCallStatus::InProgress => StatutAgent::EnCours,
        ToolCallStatus::Completed => StatutAgent::Fait,
        ToolCallStatus::Failed => StatutAgent::Echec,
        _ => StatutAgent::EnAttente,
    }
}

fn statut_plan(s: &PlanEntryStatus) -> StatutAgent {
    match *s {
        PlanEntryStatus::InProgress => StatutAgent::EnCours,
        PlanEntryStatus::Completed => StatutAgent::Fait,
        _ => StatutAgent::EnAttente,
    }
}

pub(crate) fn genre_option(k: PermissionOptionKind) -> GenreOption {
    match k {
        PermissionOptionKind::AllowOnce => GenreOption::AutoriserUneFois,
        PermissionOptionKind::AllowAlways => GenreOption::AutoriserToujours,
        PermissionOptionKind::RejectOnce => GenreOption::RefuserUneFois,
        _ => GenreOption::RefuserToujours,
    }
}

pub(crate) fn fin_de_tour(s: StopReason) -> FinDeTour {
    match s {
        StopReason::Cancelled => FinDeTour::Annule,
        StopReason::Refusal => FinDeTour::Refus,
        StopReason::MaxTokens | StopReason::MaxTurnRequests => FinDeTour::LimiteAtteinte,
        _ => FinDeTour::Termine,
    }
}

pub(crate) fn chemins(locations: &[ToolCallLocation]) -> Vec<PathBuf> {
    locations.iter().map(|l| l.path.clone()).collect()
}

fn tronquer(mut s: String) -> String {
    if s.chars().count() > SORTIE_MAX {
        s = s.chars().take(SORTIE_MAX).collect::<String>() + "…";
    }
    s
}

/// Texte lisible du contenu d'un outil : texte brut, ou résumé court d'un diff. `None` si rien à montrer.
pub(crate) fn sortie(contenu: &[ToolCallContent]) -> Option<String> {
    let mut morceaux = Vec::new();
    for c in contenu {
        match c {
            ToolCallContent::Content(c) => {
                if let ContentBlock::Text(t) = &c.content {
                    morceaux.push(t.text.clone());
                }
            }
            ToolCallContent::Diff(d) => {
                let nom = d.path.file_name().map_or_else(
                    || d.path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                let ajoutees = d.new_text.lines().count();
                morceaux.push(match &d.old_text {
                    Some(ancien) => format!(
                        "{nom} : {} ligne(s) avant, {ajoutees} après",
                        ancien.lines().count()
                    ),
                    None => format!("{nom} : nouveau fichier, {ajoutees} ligne(s)"),
                });
            }
            _ => {}
        }
    }
    if morceaux.is_empty() {
        None
    } else {
        Some(tronquer(morceaux.join("\n")))
    }
}

/// Texte d'un bloc de contenu (seul le texte est relayé).
fn texte(c: &ContentBlock) -> Option<String> {
    match c {
        ContentBlock::Text(t) => Some(t.text.clone()),
        _ => None,
    }
}

/// Traduit une mise à jour de session. `None` pour ce qui n'intéresse pas Champ (mises à jour inconnues,
/// messages de la personne, commandes disponibles…).
pub(crate) fn evenement(u: &SessionUpdate) -> Option<EvenementAgent> {
    match u {
        SessionUpdate::AgentMessageChunk(c) => {
            texte(&c.content).map(|morceau| EvenementAgent::Texte { morceau })
        }
        SessionUpdate::AgentThoughtChunk(c) => {
            texte(&c.content).map(|morceau| EvenementAgent::Pensee { morceau })
        }
        SessionUpdate::ToolCall(t) => Some(EvenementAgent::Outil {
            id: t.tool_call_id.0.to_string(),
            titre: t.title.clone(),
            genre: genre(Some(t.kind)),
            statut: statut(t.status),
            chemins: chemins(&t.locations),
        }),
        SessionUpdate::ToolCallUpdate(u) => {
            let f = &u.fields;
            Some(EvenementAgent::OutilMaj {
                id: u.tool_call_id.0.to_string(),
                statut: f.status.map(statut),
                titre: f.title.clone(),
                chemins: f.locations.as_deref().map(chemins),
                sortie: f.content.as_deref().and_then(sortie),
            })
        }
        SessionUpdate::Plan(p) => Some(EvenementAgent::Plan {
            entrees: p
                .entries
                .iter()
                .map(|e| EntreePlan {
                    texte: e.content.clone(),
                    statut: statut_plan(&e.status),
                })
                .collect(),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genres() {
        assert_eq!(genre(Some(ToolKind::Read)), GenreAction::Lire);
        assert_eq!(genre(Some(ToolKind::Execute)), GenreAction::Executer);
        assert_eq!(genre(Some(ToolKind::Other)), GenreAction::Autre);
        assert_eq!(genre(None), GenreAction::Autre);
    }

    #[test]
    fn fins() {
        assert_eq!(fin_de_tour(StopReason::EndTurn), FinDeTour::Termine);
        assert_eq!(fin_de_tour(StopReason::Cancelled), FinDeTour::Annule);
        assert_eq!(fin_de_tour(StopReason::Refusal), FinDeTour::Refus);
        assert_eq!(
            fin_de_tour(StopReason::MaxTokens),
            FinDeTour::LimiteAtteinte
        );
    }
}
