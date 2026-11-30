import { beforeEach, describe, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { demanderResume, EVENEMENT_MESSAGE_PERSONNE, texteDemandeResume } from './demandeResume'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

const statut = (session_ouverte: boolean) => ({ tour_en_cours: false, session_ouverte, cartes: [] })

beforeEach(() => vi.mocked(invoke).mockReset())

describe('demanderResume', () => {
  it('envoie la demande à l’agent et la montre dans la discussion', async () => {
    vi.mocked(invoke).mockImplementation(async (c: string) => (c === 'agent_statut' ? statut(true) : undefined))
    const recus: unknown[] = []
    const ecoute = (e: Event) => recus.push((e as CustomEvent).detail)
    window.addEventListener(EVENEMENT_MESSAGE_PERSONNE, ecoute)
    expect(await demanderResume('P', 4)).toBe('envoyee')
    window.removeEventListener(EVENEMENT_MESSAGE_PERSONNE, ecoute)
    expect(texteDemandeResume(4)).toBe(
      'Écris un résumé écrit de cette vidéo dans rendus/v4/resume.md : quelques paragraphes clairs, à partir de la transcription.',
    )
    expect(invoke).toHaveBeenCalledWith('agent_envoyer', { projet: 'P', texte: texteDemandeResume(4) })
    expect(recus).toEqual([{ projet: 'P', texte: texteDemandeResume(4) }])
  })

  it('ne fait rien sans session ouverte', async () => {
    vi.mocked(invoke).mockResolvedValue(statut(false))
    expect(await demanderResume('P', 1)).toBe('pas_de_session')
    expect(invoke).not.toHaveBeenCalledWith('agent_envoyer', expect.anything())
  })

  it('reste calme si l’envoi échoue, sans l’annoncer dans la discussion', async () => {
    vi.mocked(invoke).mockResolvedValueOnce(statut(true)).mockRejectedValueOnce(new Error('tour en cours'))
    const ecoute = vi.fn()
    window.addEventListener(EVENEMENT_MESSAGE_PERSONNE, ecoute)
    expect(await demanderResume('P', 2)).toBe('echec')
    window.removeEventListener(EVENEMENT_MESSAGE_PERSONNE, ecoute)
    expect(ecoute).not.toHaveBeenCalled()
  })
})
