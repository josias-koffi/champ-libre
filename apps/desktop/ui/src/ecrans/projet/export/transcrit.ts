import type { EtatSource } from '../../../types/EtatSource'

/** Au moins une source a sa transcription faite : les sous-titres ont de quoi s'appuyer. */
export function aUneTranscription(sources: EtatSource[]): boolean {
  return sources.some((s) => s.transcription.etat === 'fait')
}
