import { beforeEach, describe, expect, it, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import type { LigneCout, VueBudget } from '../../types'
import { MenuBudget } from './MenuBudget'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

let budget: VueBudget
let couts: LigneCout[]
const appels = (c: string) => vi.mocked(invoke).mock.calls.filter(([n]) => n === c)

beforeEach(() => {
  budget = { depense_mois: 4_120_000, plafond_mensuel: 30_000_000, plafond_suggere: 30_000_000, projet: { projet: 'Pub/Clip', depense: 1_500_000, plafond: 5_000_000 } }
  couts = [
    { date: '2026-11-29T10:00:00Z', fournisseur: 'fal', modele: 'kling', usage: 'video', devis: 800_000, reel: 750_000, fichier: 'generes/a.mp4', statut: 'reussie' },
    { date: '2026-11-30T09:00:00Z', fournisseur: 'elevenlabs', modele: 'v2', usage: 'voix', devis: 300_000, statut: 'echouee' },
  ]
  vi.mocked(invoke).mockReset()
  vi.mocked(invoke).mockImplementation(async (commande: string, args?: unknown) => {
    const a = (args ?? {}) as Record<string, unknown>
    if (commande === 'budget_lire') return budget
    if (commande === 'couts_lire') return couts
    if (commande === 'projet_plafond_ecrire') {
      budget = { ...budget, projet: { projet: 'Pub/Clip', depense: 1_500_000, plafond: a.montant as number | null } }
      return undefined
    }
    throw new Error(`commande inconnue : ${commande}`)
  })
})

describe('MenuBudget', () => {
  it('montre dépense, plafonds, liste des générations et le lien Réglages', async () => {
    const onOuvrirReglages = vi.fn()
    const u = userEvent.setup()
    render(<MenuBudget projet="Pub/Clip" onOuvrirReglages={onOuvrirReglages} />)
    expect(appels('budget_lire')).toHaveLength(0)
    await u.click(screen.getByRole('button', { name: /Budget/ }))
    expect(await screen.findByText(/5,00 \$ plafond/)).toBeInTheDocument()
    expect(screen.getByText('1,50 $')).toBeInTheDocument()
    expect(screen.getByText(/30,00 \$ plafond mensuel/)).toBeInTheDocument()
    expect(appels('budget_lire')[0][1]).toEqual({ projet: 'Pub/Clip' })
    expect(screen.getByText('fal · kling')).toBeInTheDocument()
    expect(screen.getByText('0,75 $')).toBeInTheDocument()
    expect(screen.getByText(/générés?\/a\.mp4|generes\/a\.mp4/)).toBeInTheDocument()
    expect(screen.getByText(/échouée/)).toBeInTheDocument()
    await u.click(screen.getByRole('button', { name: 'Réglages des fournisseurs' }))
    expect(onOuvrirReglages).toHaveBeenCalled()
  })

  it('modifie puis retire le plafond du projet', async () => {
    const u = userEvent.setup()
    render(<MenuBudget projet="Pub/Clip" />)
    await u.click(screen.getByRole('button', { name: /Budget/ }))
    await u.click(await screen.findByRole('button', { name: 'modifier' }))
    const champ = screen.getByLabelText('Plafond du projet (en dollars)')
    await u.clear(champ)
    await u.type(champ, '10')
    await u.click(screen.getByRole('button', { name: 'Enregistrer' }))
    expect(appels('projet_plafond_ecrire')[0][1]).toEqual({ projet: 'Pub/Clip', montant: 10_000_000 })
    expect(await screen.findByText(/10,00 \$ plafond/)).toBeInTheDocument()
    await u.click(screen.getByRole('button', { name: 'modifier' }))
    await u.click(screen.getByRole('button', { name: 'Aucun plafond' }))
    expect(appels('projet_plafond_ecrire')[1][1]).toEqual({ projet: 'Pub/Clip', montant: null })
    expect(await screen.findByText(/pas de plafond$/)).toBeInTheDocument()
  })
})
