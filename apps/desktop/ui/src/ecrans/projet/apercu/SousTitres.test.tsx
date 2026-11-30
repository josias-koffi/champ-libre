import { beforeEach, describe, expect, it, vi } from 'vitest'
import { render, renderHook, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import type { SousTitre } from '../../../types'
import { BarreLecture, CadreApercu } from './Apercu'
import type { ApercuProjet } from './useApercu'
import { ligneAu, useSousTitres } from './useSousTitres'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

const SOUS_TITRES: SousTitre[] = [
  { debut_s: 1, fin_s: 3, lignes: ['Bonjour', 'et bienvenue'] },
  { debut_s: 4, fin_s: 6, lignes: ['Voici la suite'] },
]

beforeEach(() => {
  vi.mocked(invoke).mockReset()
  vi.mocked(invoke).mockResolvedValue(SOUS_TITRES)
})

describe('ligneAu', () => {
  it('rend la ligne de l’intervalle courant, rien entre deux', () => {
    expect(ligneAu(SOUS_TITRES, 0.5)).toBeNull()
    expect(ligneAu(SOUS_TITRES, 1)).toEqual(['Bonjour', 'et bienvenue'])
    expect(ligneAu(SOUS_TITRES, 3)).toBeNull()
    expect(ligneAu(SOUS_TITRES, 5)).toEqual(['Voici la suite'])
  })
})

describe('useSousTitres', () => {
  const opts = { projet: 'P', format: '16:9' as const, disponible: true, version: 0 }

  it('ne calcule rien tant que l’option est éteinte', () => {
    renderHook(() => useSousTitres(opts))
    expect(invoke).not.toHaveBeenCalled()
  })

  it('charge à l’activation et recalcule quand la version change', async () => {
    const { result, rerender } = renderHook((o) => useSousTitres(o), { initialProps: opts })
    result.current.basculer()
    await waitFor(() => expect(result.current.sousTitres).toEqual(SOUS_TITRES))
    expect(invoke).toHaveBeenCalledWith('sous_titres_apercu', { projet: 'P', format: '16:9' })
    rerender({ ...opts, version: 1 })
    await waitFor(() => expect(vi.mocked(invoke)).toHaveBeenCalledTimes(2))
  })

  it('n’est jamais actif sans transcription', () => {
    const { result } = renderHook(() => useSousTitres({ ...opts, disponible: false }))
    result.current.basculer()
    expect(result.current.actif).toBe(false)
    expect(invoke).not.toHaveBeenCalled()
  })
})

function apercu(temps: number, src: string | null = 'http://hote'): ApercuProjet {
  return {
    media: null,
    src,
    etat: { pret: true, enLecture: false, temps, duree: 10, erreur: null },
    iframeRef: { current: null },
    videoProps: {},
    basculer: vi.fn(),
    aller: vi.fn(),
  } as unknown as ApercuProjet
}

const etatSousTitres = (surcharge = {}) => ({ disponible: true, actif: true, sousTitres: SOUS_TITRES, basculer: vi.fn(), ...surcharge })

describe('surimpression', () => {
  it('montre la ligne courante selon le temps du lecteur', () => {
    const { rerender } = render(<CadreApercu apercu={apercu(2)} format="16:9" sousTitres={etatSousTitres()} />)
    expect(screen.getByText('Bonjour')).toBeInTheDocument()
    expect(screen.getByText('et bienvenue')).toBeInTheDocument()
    rerender(<CadreApercu apercu={apercu(3.5)} format="16:9" sousTitres={etatSousTitres()} />)
    expect(screen.queryByText('Bonjour')).toBeNull()
    rerender(<CadreApercu apercu={apercu(5)} format="16:9" sousTitres={etatSousTitres()} />)
    expect(screen.getByText('Voici la suite')).toBeInTheDocument()
  })

  it('n’existe pas quand l’option est éteinte', () => {
    render(<CadreApercu apercu={apercu(2)} format="16:9" sousTitres={etatSousTitres({ actif: false })} />)
    expect(screen.queryByTestId('sous-titres-apercu')).toBeNull()
  })
})

describe('option dans la barre de lecture', () => {
  it('est cachée sans transcription', () => {
    render(<BarreLecture apercu={apercu(0)} sousTitres={etatSousTitres({ disponible: false })} />)
    expect(screen.queryByRole('button', { name: 'Sous-titres' })).toBeNull()
  })

  it('bascule', async () => {
    const st = etatSousTitres({ actif: false })
    render(<BarreLecture apercu={apercu(0)} sousTitres={st} />)
    const bouton = screen.getByRole('button', { name: 'Sous-titres' })
    expect(bouton).toHaveAttribute('aria-pressed', 'false')
    await userEvent.setup().click(bouton)
    expect(st.basculer).toHaveBeenCalled()
  })

  it('dit pourquoi il est grisé, et montre la marque « CC » sans changer son nom', () => {
    const { rerender } = render(<BarreLecture apercu={apercu(0, null)} sousTitres={etatSousTitres()} />)
    const bouton = screen.getByRole('button', { name: 'Sous-titres' })
    expect(bouton).toBeDisabled()
    expect(bouton).toHaveAttribute('title', 'Pas de composition pour ce format')
    expect(bouton).toHaveTextContent('CC')
    rerender(<BarreLecture apercu={apercu(0)} sousTitres={etatSousTitres()} />)
    expect(screen.getByRole('button', { name: 'Sous-titres' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Sous-titres' })).toHaveAttribute('title', 'Montrer les sous-titres sur l’image')
  })
})
