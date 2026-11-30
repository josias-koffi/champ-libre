import type { Etape } from '../../../types/Etape'
import type { EtatSource } from '../../../types/EtatSource'

const attente: Etape = { etat: 'attente' }

/** Une source de test : tout en attente sauf ce qu'on précise. */
export function source(chemin: string, reste: Partial<EtatSource> = {}): EtatSource {
  return { chemin, infos: null, import: attente, proxy: attente, transcription: attente, detail: null, ...reste }
}
