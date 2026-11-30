import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, renderHook, waitFor } from '@testing-library/react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { DemandeRendu } from '../../../types'
import { EVENEMENT_MESSAGE_PERSONNE } from '../export/demandeResume'
import { useRendu } from './useRendu'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }))

let ecouteurs: Record<string, Array<(p: unknown) => void>>
let session = true
const emettre = (nom: string, payload: unknown) => act(() => ecouteurs[nom]?.forEach((cb) => cb(payload)))
const appels = (c: string) => vi.mocked(invoke).mock.calls.filter(([x]) => x === c)

const VERSION = { numero: 2, cree_le: '2026-11-28', origine: 'rendu' as const, fichiers: [] }
const DEMANDE: DemandeRendu = { genre: { type: 'complet' }, formats: ['16:9'], qualite: 'hd1080', transcription: true }

function monter() {
  return renderHook(() =>
    useRendu({
      projet: 'P',
      format: '16:9',
      dureeS: 60,
      lireVideo: vi.fn().mockResolvedValue(undefined),
      rechargerApercu: vi.fn().mockResolvedValue(undefined),
      revenirComposition: vi.fn(),
      annoncerPreparation: vi.fn(),
    }),
  )
}

beforeEach(() => {
  ecouteurs = {}
  session = true
  vi.mocked(invoke).mockReset()
  vi.mocked(invoke).mockImplementation(async (c: string) => {
    if (c === 'versions_lister' || c === 'essais_lister') return []
    if (c === 'rendu_etat') return { pret: true }
    if (c === 'agent_statut') return { tour_en_cours: false, session_ouverte: session, cartes: [] }
    return null
  })
  vi.mocked(listen).mockReset()
  vi.mocked(listen).mockImplementation((async (nom: string, cb: (e: { payload: unknown }) => void) => {
    ;(ecouteurs[nom] ??= []).push((payload) => cb({ payload }))
    return () => {}
  }) as unknown as typeof listen)
})

describe('useRendu : résumé écrit et progression des clips', () => {
  it('demande le résumé à l’agent quand l’export coché se termine, et le montre dans la discussion', async () => {
    const recus: unknown[] = []
    const ecoute = (e: Event) => recus.push((e as CustomEvent).detail)
    window.addEventListener(EVENEMENT_MESSAGE_PERSONNE, ecoute)
    const { result } = monter()
    await waitFor(() => expect(ecouteurs['rendu:fin']).toBeDefined())
    await act(() => result.current.exporter(DEMANDE))
    expect(appels('rendu_lancer')[0][1]).toEqual({ projet: 'P', demande: DEMANDE })
    emettre('rendu:fin', { projet: 'P', resultat: { type: 'version', ...VERSION } })
    await waitFor(() => expect(result.current.resume).toBe('envoyee'))
    window.removeEventListener(EVENEMENT_MESSAGE_PERSONNE, ecoute)
    expect(appels('agent_envoyer')[0][1]).toEqual({
      projet: 'P',
      texte: 'Écris un résumé écrit de cette vidéo dans rendus/v2/resume.md : quelques paragraphes clairs, à partir de la transcription.',
    })
    expect(recus).toHaveLength(1)
  })

  it('ne demande rien si la case n’était pas cochée', async () => {
    const { result } = monter()
    await waitFor(() => expect(ecouteurs['rendu:fin']).toBeDefined())
    await act(() => result.current.exporter({ ...DEMANDE, transcription: undefined }))
    emettre('rendu:fin', { projet: 'P', resultat: { type: 'version', ...VERSION } })
    await waitFor(() => expect(result.current.exportEtat?.type).toBe('fini'))
    expect(appels('agent_statut')).toHaveLength(0)
    expect(result.current.resume).toBeNull()
  })

  it('reste calme sans session d’agent', async () => {
    session = false
    const { result } = monter()
    await waitFor(() => expect(ecouteurs['rendu:fin']).toBeDefined())
    await act(() => result.current.exporter(DEMANDE))
    emettre('rendu:fin', { projet: 'P', resultat: { type: 'version', ...VERSION } })
    await waitFor(() => expect(result.current.resume).toBe('pas_de_session'))
    expect(appels('agent_envoyer')).toHaveLength(0)
    expect(result.current.exportEtat?.type).toBe('fini')
  })

  it('ajoute une ligne par clip et met à jour la même', async () => {
    const { result } = monter()
    await waitFor(() => expect(ecouteurs['rendu:progression']).toBeDefined())
    await act(() => result.current.exporter({ ...DEMANDE, clips: ['teaser'] }))
    emettre('rendu:progression', { projet: 'P', progression: { format: '16:9', etape: 'capture', fraction: 0.5 } })
    emettre('rendu:progression', { projet: 'P', progression: { format: '9:16', clip: 'teaser', etape: 'capture', fraction: 0.1 } })
    emettre('rendu:progression', { projet: 'P', progression: { format: '9:16', clip: 'teaser', etape: 'capture', fraction: 0.6 } })
    const e = result.current.exportEtat
    expect(e?.type === 'en_cours' && e.progressions.map((p) => [p.format, p.clip, p.fraction])).toEqual([
      ['16:9', undefined, 0.5],
      ['9:16', 'teaser', 0.6],
    ])
  })

  it('l’estimation tient compte des clips, des sous-titres et de la transcription', async () => {
    vi.mocked(invoke).mockImplementation(async (c: string) => (c === 'rendu_estimer' ? 30 : c === 'rendu_etat' ? { pret: true } : []))
    const { result } = monter()
    const d: DemandeRendu = { genre: { type: 'complet' }, formats: ['16:9'], qualite: 'hd1080' }
    act(() => void result.current.estimer(d))
    act(() => void result.current.estimer({ ...d, clips: ['a'], sous_titres: 'incrustes', transcription: true }))
    await waitFor(() => expect(appels('rendu_estimer')).toHaveLength(2))
    expect(appels('rendu_estimer')[1][1]).toMatchObject({ demande: { clips: ['a'], sous_titres: 'incrustes', transcription: true }, dureeS: 60 })
  })
})
