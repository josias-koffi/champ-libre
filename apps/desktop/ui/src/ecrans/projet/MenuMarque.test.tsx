import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { MenuMarque } from './MenuMarque'
import type { BilanCopie } from '../../types/BilanCopie'
import type { ResumeMarque } from '../../types/ResumeMarque'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

const MARQUES: ResumeMarque[] = [
  { dossier: 'atelier-lumen', nom: 'Atelier Lumen', nb_couleurs: 4, nb_regles_actives: 2 },
  { dossier: 'nord', nom: 'Nord', nb_couleurs: 3, nb_regles_actives: 0 },
]
let liste: ResumeMarque[]
let bilan: BilanCopie | null
let echec: string | null

beforeEach(() => {
  liste = MARQUES
  bilan = { fichiers: ['marque/logo.svg'], manquants: [] }
  echec = null
  vi.mocked(invoke).mockReset()
  vi.mocked(invoke).mockImplementation(async (commande: string) => {
    if (commande === 'marques_lister') return liste
    if (commande === 'projet_rattacher_marque') {
      if (echec) throw new Error(echec)
      return bilan
    }
    throw new Error(`commande inconnue : ${commande}`)
  })
})

function rendre(marque: string | null | undefined, extra: { onOuvrirMarques?: () => void } = {}) {
  const onChange = vi.fn()
  const onErreur = vi.fn()
  render(<MenuMarque projet="projets/p1" marque={marque} onChange={onChange} onErreur={onErreur} {...extra} />)
  return { onChange, onErreur, user: userEvent.setup() }
}

describe('MenuMarque', () => {
  it('affiche le nom de la marque actuelle', async () => {
    rendre('nord')
    expect(await screen.findByRole('button', { name: 'Marque du projet : Nord' })).toBeInTheDocument()
  })

  it('retombe sur le dossier si la marque est inconnue, et dit « Sans marque » sinon', async () => {
    const { unmount } = render(<MenuMarque projet="p" marque="fantome" onChange={vi.fn()} onErreur={vi.fn()} />)
    expect(await screen.findByRole('button', { name: 'Marque du projet : fantome' })).toBeInTheDocument()
    unmount()
    rendre(undefined)
    expect(await screen.findByRole('button', { name: 'Marque du projet : Sans marque' })).toBeInTheDocument()
  })

  it('coche la marque actuelle', async () => {
    const { user } = rendre('nord')
    await user.click(await screen.findByRole('button', { name: /Marque du projet/ }))
    expect(await screen.findByRole('menuitemradio', { name: 'Nord' })).toBeChecked()
    expect(screen.getByRole('menuitemradio', { name: 'Atelier Lumen' })).not.toBeChecked()
  })

  it('rattache la marque choisie par son dossier', async () => {
    const { user, onChange } = rendre(null)
    await user.click(await screen.findByRole('button', { name: /Marque du projet/ }))
    await user.click(await screen.findByRole('menuitemradio', { name: 'Atelier Lumen' }))
    expect(invoke).toHaveBeenCalledWith('projet_rattacher_marque', { projet: 'projets/p1', marque: 'atelier-lumen' })
    await waitFor(() => expect(onChange).toHaveBeenCalledWith('atelier-lumen'))
  })

  it('retire la marque avec « Aucune marque »', async () => {
    bilan = null
    const { user, onChange } = rendre('nord')
    await user.click(await screen.findByRole('button', { name: /Marque du projet/ }))
    await user.click(await screen.findByRole('menuitemradio', { name: 'Aucune marque' }))
    expect(invoke).toHaveBeenCalledWith('projet_rattacher_marque', { projet: 'projets/p1', marque: null })
    await waitFor(() => expect(onChange).toHaveBeenCalledWith(null))
  })

  it('signale les fichiers manquants', async () => {
    bilan = { fichiers: [], manquants: ['logo.svg', 'polices/Plex.woff2'] }
    const { user } = rendre(null)
    await user.click(await screen.findByRole('button', { name: /Marque du projet/ }))
    await user.click(await screen.findByRole('menuitemradio', { name: 'Nord' }))
    expect(await screen.findByRole('status')).toHaveTextContent('2 fichiers de la marque manquent : logo.svg, polices/Plex.woff2')
  })

  it('remonte une erreur sans changer la marque', async () => {
    echec = 'disque plein'
    const { user, onChange, onErreur } = rendre(null)
    await user.click(await screen.findByRole('button', { name: /Marque du projet/ }))
    await user.click(await screen.findByRole('menuitemradio', { name: 'Nord' }))
    await waitFor(() => expect(onErreur).toHaveBeenCalledWith(expect.stringContaining('disque plein')))
    expect(onChange).not.toHaveBeenCalled()
  })

  it('sans marque : le dit et propose d’en créer une', async () => {
    liste = []
    const onOuvrirMarques = vi.fn()
    const { user } = rendre(null, { onOuvrirMarques })
    await user.click(await screen.findByRole('button', { name: /Marque du projet/ }))
    expect(await screen.findByText(/aucune marque/i)).toBeInTheDocument()
    await user.click(screen.getByRole('menuitem', { name: 'Créer une marque' }))
    expect(onOuvrirMarques).toHaveBeenCalled()
  })

  it('sans marque et sans onOuvrirMarques : pas de lien de création', async () => {
    liste = []
    const { user } = rendre(null)
    await user.click(await screen.findByRole('button', { name: /Marque du projet/ }))
    expect(await screen.findByText(/aucune marque/i)).toBeInTheDocument()
    expect(screen.queryByRole('menuitem', { name: 'Créer une marque' })).not.toBeInTheDocument()
  })
})
