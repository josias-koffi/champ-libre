import { invoke } from '@tauri-apps/api/core'
import type { StatutSession } from '../../../types'

/** Ce qu'il est advenu de la demande du résumé écrit à l'agent. */
export type EtatResume = 'envoyee' | 'pas_de_session' | 'echec'

/** Événement de la fenêtre : un message de la personne parti hors de la discussion, à y montrer. */
export const EVENEMENT_MESSAGE_PERSONNE = 'champ:message-personne'

export type DetailMessagePersonne = { projet: string; texte: string }

export function texteDemandeResume(numero: number): string {
  return `Écris un résumé écrit de cette vidéo dans rendus/v${numero}/resume.md : quelques paragraphes clairs, à partir de la transcription.`
}

/**
 * Demande à l'agent le résumé écrit d'une version qui vient d'être rendue, par le chemin de l'envoi normal
 * (`agent_envoyer`), puis la montre dans la discussion. Sans session ouverte, ne fait rien : ce n'est pas une erreur.
 */
export async function demanderResume(projet: string, numero: number): Promise<EtatResume> {
  try {
    const statut = await invoke<StatutSession>('agent_statut', { projet })
    if (!statut?.session_ouverte) return 'pas_de_session'
    const texte = texteDemandeResume(numero)
    await invoke('agent_envoyer', { projet, texte })
    window.dispatchEvent(new CustomEvent<DetailMessagePersonne>(EVENEMENT_MESSAGE_PERSONNE, { detail: { projet, texte } }))
    return 'envoyee'
  } catch {
    return 'echec'
  }
}

export function phraseResume(etat: EtatResume): string {
  switch (etat) {
    case 'envoyee':
      return 'J’ai demandé le résumé écrit à l’agent : il arrive dans la discussion.'
    case 'pas_de_session':
      return 'Pas d’agent en ce moment. Demande le résumé écrit dans la discussion quand tu veux.'
    case 'echec':
      return 'Le résumé écrit n’a pas pu être demandé. Tu peux le demander dans la discussion.'
  }
}
