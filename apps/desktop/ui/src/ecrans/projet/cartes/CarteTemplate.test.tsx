import { describe, expect, it, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { PropositionTemplate } from '../../../types'
import { CarteTemplate } from '.'

const PROPOSITION: PropositionTemplate = {
  nom: 'Épisode de la formation',
  description: 'Un épisode vertical avec titre et photo.',
  emplacements: [
    {
      id: 'titre',
      genre: 'texte',
      description: "Titre de l'épisode",
      ou: 'scenes/9x16/index.html, #titre',
      exemple: 'Bienvenue',
    },
    { id: 'photo', genre: 'media', description: 'Photo de fond', ou: 'scenes/9x16/index.html, #photo' },
  ],
  notes: 'Titre : 40 caractères au plus.',
}

describe('CarteTemplate', () => {
  it('montre la proposition, modifiable', () => {
    render(<CarteTemplate proposition={PROPOSITION} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.getByText("Je l'enregistre comme template ?")).toBeInTheDocument()
    expect(screen.getByLabelText('Nom du template')).toHaveValue('Épisode de la formation')
    expect(screen.getByLabelText('Description')).toHaveValue('Un épisode vertical avec titre et photo.')
    expect(screen.getByLabelText("Identifiant de l'emplacement 1")).toHaveValue('titre')
    expect(screen.getByLabelText("Genre de l'emplacement 2")).toHaveDisplayValue('média')
    expect(screen.getByLabelText("Où est l'emplacement 1")).toHaveValue('scenes/9x16/index.html, #titre')
    expect(screen.getByLabelText("Exemple de l'emplacement 1")).toHaveValue('Bienvenue')
    expect(screen.getByLabelText('Notes')).toHaveValue('Titre : 40 caractères au plus.')
  })

  it('enregistre la proposition telle quelle', async () => {
    const onRepondre = vi.fn()
    render(<CarteTemplate proposition={PROPOSITION} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: 'Oui, enregistre-le' }))
    expect(onRepondre).toHaveBeenCalledWith({
      enregistre: true,
      template: PROPOSITION,
      dossier: null,
      remarque: null,
    })
  })

  it('envoie le template corrigé : nom, description, emplacement retiré ou changé, notes', async () => {
    const onRepondre = vi.fn()
    render(<CarteTemplate proposition={PROPOSITION} etat="en_attente" onRepondre={onRepondre} />)
    const u = userEvent.setup()
    await u.clear(screen.getByLabelText('Nom du template'))
    await u.type(screen.getByLabelText('Nom du template'), 'Épisode vertical')
    await u.clear(screen.getByLabelText('Description'))
    await u.type(screen.getByLabelText('Description'), 'Pour les épisodes.')
    await u.selectOptions(screen.getByLabelText("Genre de l'emplacement 1"), 'duree')
    await u.clear(screen.getByLabelText("Exemple de l'emplacement 1"))
    await u.click(screen.getByRole('button', { name: "Retirer l'emplacement 2" }))
    await u.clear(screen.getByLabelText('Notes'))
    await u.click(screen.getByRole('button', { name: 'Oui, enregistre-le' }))
    expect(onRepondre).toHaveBeenCalledWith({
      enregistre: true,
      dossier: null,
      remarque: null,
      template: {
        nom: 'Épisode vertical',
        description: 'Pour les épisodes.',
        emplacements: [
          {
            id: 'titre',
            genre: 'duree',
            description: "Titre de l'épisode",
            ou: 'scenes/9x16/index.html, #titre',
            exemple: undefined,
          },
        ],
        notes: undefined,
      },
    })
  })

  it('refuse un nom vide et un identifiant en double', async () => {
    render(<CarteTemplate proposition={PROPOSITION} etat="en_attente" onRepondre={vi.fn()} />)
    const u = userEvent.setup()
    const bouton = screen.getByRole('button', { name: 'Oui, enregistre-le' })
    await u.clear(screen.getByLabelText('Nom du template'))
    expect(bouton).toBeDisabled()
    await u.type(screen.getByLabelText('Nom du template'), 'X')
    expect(bouton).toBeEnabled()
    await u.clear(screen.getByLabelText("Identifiant de l'emplacement 2"))
    await u.type(screen.getByLabelText("Identifiant de l'emplacement 2"), 'titre')
    expect(screen.getByRole('alert')).toHaveTextContent('déjà pris')
    expect(bouton).toBeDisabled()
  })

  it('refuse sans rien enregistrer', async () => {
    const onRepondre = vi.fn()
    render(<CarteTemplate proposition={PROPOSITION} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: 'Non, pas cette fois' }))
    expect(onRepondre).toHaveBeenCalledWith({ enregistre: false, template: null, dossier: null, remarque: null })
  })

  it('résume la réponse une fois répondue', () => {
    const { rerender } = render(
      <CarteTemplate
        proposition={PROPOSITION}
        etat="repondue"
        reponse={{ enregistre: true, template: { ...PROPOSITION, nom: 'Épisode vertical' }, dossier: 'episode-vertical' }}
        onRepondre={vi.fn()}
      />,
    )
    expect(screen.getByText('Template enregistré')).toBeInTheDocument()
    expect(screen.getByText(/Épisode vertical/)).toBeInTheDocument()
    rerender(
      <CarteTemplate proposition={PROPOSITION} etat="repondue" reponse={{ enregistre: false }} onRepondre={vi.fn()} />,
    )
    expect(screen.getByText('Pas cette fois')).toBeInTheDocument()
    expect(screen.queryByRole('button')).toBeNull()
  })
})
