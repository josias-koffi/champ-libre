import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, renderHook, waitFor } from '@testing-library/react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { open } from '@tauri-apps/plugin-dialog'
import type { EtatSources } from '../../../types/EtatSources'
import { source } from './fabrique'
import { useSources } from './useSources'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }))

let emettre: (p: EtatSources) => void
const desabonner = vi.fn()
const initial: EtatSources = { projet: 'P', sources: [source('sources/a.mp4', { import: { etat: 'fait' } })] }

beforeEach(() => {
  desabonner.mockReset()
  vi.mocked(open).mockReset()
  vi.mocked(invoke).mockReset()
  vi.mocked(invoke).mockImplementation(async (c: string) => (c === 'sources_etat' ? initial : null))
  vi.mocked(listen).mockReset()
  vi.mocked(listen).mockImplementation((async (_n: string, cb: (e: { payload: EtatSources }) => void) => {
    emettre = (payload) => cb({ payload })
    return desabonner
  }) as unknown as typeof listen)
})

describe('useSources', () => {
  it('lit l’état initial puis suit l’événement, en ignorant les autres projets', async () => {
    const { result, unmount } = renderHook(() => useSources('P'))
    await waitFor(() => expect(result.current.sources).toHaveLength(1))
    expect(invoke).toHaveBeenCalledWith('sources_etat', { projet: 'P' })

    act(() => emettre({ projet: 'Autre', sources: [] }))
    expect(result.current.sources).toHaveLength(1)

    act(() => emettre({ projet: 'P', sources: [source('sources/a.mp4'), source('sources/b.mp4')] }))
    expect(result.current.sources).toHaveLength(2)

    unmount()
    expect(desabonner).toHaveBeenCalled()
  })

  it('importe les fichiers choisis dans le sélecteur natif', async () => {
    vi.mocked(open).mockResolvedValue(['/v/a.mp4', '/v/b.mp3'])
    const { result } = renderHook(() => useSources('P'))
    await act(() => result.current.ajouter())
    const options = vi.mocked(open).mock.calls[0][0]!
    expect(options.multiple).toBe(true)
    expect(options.filters?.map((f) => f.name)).toEqual(['Vidéos', 'Sons', 'Tous les fichiers'])
    expect(invoke).toHaveBeenCalledWith('sources_importer', { projet: 'P', chemins: ['/v/a.mp4', '/v/b.mp3'] })
  })

  it('n’importe rien si le sélecteur est fermé', async () => {
    vi.mocked(open).mockResolvedValue(null)
    const { result } = renderHook(() => useSources('P'))
    await act(() => result.current.ajouter())
    expect(invoke).not.toHaveBeenCalledWith('sources_importer', expect.anything())
  })

  it('annule, relance, et garde le message d’une commande en échec', async () => {
    const { result } = renderHook(() => useSources('P'))
    await act(() => result.current.annuler('sources/a.mp4'))
    expect(invoke).toHaveBeenCalledWith('sources_annuler', { projet: 'P', chemin: 'sources/a.mp4' })
    await act(() => result.current.relancer())
    expect(invoke).toHaveBeenCalledWith('sources_relancer', { projet: 'P' })

    vi.mocked(invoke).mockRejectedValue('Fichier illisible.')
    await act(() => result.current.importer(['/x.mp4']))
    expect(result.current.erreur).toBe('Fichier illisible.')
  })
})
