import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { EXEMPLES } from '../sources/useExemples'
import { Discussion } from './Discussion'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }))

beforeEach(() => {
  vi.mocked(invoke).mockReset()
  vi.mocked(invoke).mockImplementation(async (c: string) => {
    if (c === 'discussion_lire') return []
    if (c === 'agent_statut') return { tour_en_cours: false, session_ouverte: false, cartes: [] }
    if (c === 'agent_etat')
      return { trouves: [{ genre: 'claude_code', executable: '/usr/bin/claude', version: null }], choisi: 'claude_code', node: true, probleme: null }
    return null
  })
  vi.mocked(listen).mockReset()
  vi.mocked(listen).mockImplementation((async () => vi.fn()) as unknown as typeof listen)
})

afterEach(() => vi.unstubAllGlobals())

describe('Discussion : exemples et bouton d’ajout', () => {
  it('propose un exemple dans la discussion vide, puis revient au texte simple dès qu’on écrit', async () => {
    render(<Discussion projet="P" />)
    const champ = await screen.findByLabelText("Message à l'agent")
    expect(champ).toHaveAttribute('placeholder', EXEMPLES[0])
    await userEvent.type(champ, 'a')
    expect(champ).toHaveAttribute('placeholder', 'Dis ce que tu veux…')
  })

  it('garde le texte simple si le mouvement est réduit', async () => {
    vi.stubGlobal('matchMedia', (q: string) => ({ matches: q.includes('reduce'), media: q }))
    render(<Discussion projet="P" />)
    expect(await screen.findByPlaceholderText('Dis ce que tu veux…')).toBeInTheDocument()
  })

  it('montre « Ajouter une vidéo » seulement si on sait l’ouvrir', async () => {
    const onAjouter = vi.fn()
    const { rerender } = render(<Discussion projet="P" onAjouter={onAjouter} />)
    await userEvent.click(await screen.findByRole('button', { name: 'Ajouter une vidéo' }))
    expect(onAjouter).toHaveBeenCalled()
    rerender(<Discussion projet="P" />)
    expect(screen.queryByRole('button', { name: 'Ajouter une vidéo' })).not.toBeInTheDocument()
  })
})
