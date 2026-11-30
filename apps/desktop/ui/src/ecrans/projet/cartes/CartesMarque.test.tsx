import { describe, expect, it, vi } from 'vitest'
import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { DemandeRegle, PropositionMarque, RapportControle } from '../../../types'
import { CarteEcarts, CarteMarque, CarteRegle } from '.'

const FICHE: PropositionMarque = {
  nom: 'Atelier Lumen',
  couleurs: [
    { nom: 'Graphite', hex: '#141110', role: 'fond' },
    { nom: 'Tungstène', hex: '#e9a23b', role: 'accent' },
    { nom: 'Marqueur', hex: '#7fb6c9', role: 'second' },
  ],
  polices: [{ famille: 'Syne', usage: 'titres', fichiers: [] }],
  logo: 'logo/lumen.svg',
  ton: 'direct',
  regles: [
    { texte: 'Jamais de rouge', document: 'charte.pdf', page: 4 },
    { texte: 'Logo en haut à gauche' },
  ],
  note: 'Lu dans la charte de 2024.',
}

describe('CarteMarque', () => {
  it('montre la fiche lue', () => {
    render(<CarteMarque proposition={FICHE} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.getByLabelText('Nom de la marque')).toHaveValue('Atelier Lumen')
    expect(screen.getByLabelText('Nom de la couleur 2')).toHaveValue('Tungstène')
    expect(screen.getByLabelText('Hex de la couleur 2')).toHaveValue('#e9a23b')
    expect(screen.getByLabelText('Rôle de la couleur 3')).toHaveDisplayValue('secondaire')
    expect(screen.getByLabelText('Famille de la police 1')).toHaveValue('Syne')
    expect(screen.getByLabelText('Usage de la police 1')).toHaveDisplayValue('titres')
    expect(screen.getByText('logo/lumen.svg')).toBeInTheDocument()
    expect(screen.getByLabelText('Ton')).toHaveValue('direct')
    expect(screen.getByText('Jamais de rouge')).toBeInTheDocument()
    expect(screen.getByText('charte, page 4')).toBeInTheDocument()
    expect(screen.getByText('Lu dans la charte de 2024.')).toBeInTheDocument()
  })

  it('valide la proposition telle quelle', async () => {
    const onRepondre = vi.fn()
    render(<CarteMarque proposition={FICHE} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: 'Valider la fiche' }))
    expect(onRepondre).toHaveBeenCalledWith({ validee: true, fiche: FICHE, remarque: null })
  })

  it('envoie la fiche corrigée', async () => {
    const onRepondre = vi.fn()
    render(<CarteMarque proposition={FICHE} etat="en_attente" onRepondre={onRepondre} />)
    const u = userEvent.setup()
    await u.clear(screen.getByLabelText('Nom de la marque'))
    await u.type(screen.getByLabelText('Nom de la marque'), 'Lumen')
    await u.clear(screen.getByLabelText('Hex de la couleur 2'))
    await u.type(screen.getByLabelText('Hex de la couleur 2'), '#E9A23C')
    await u.selectOptions(screen.getByLabelText('Rôle de la couleur 3'), 'autre')
    await u.click(screen.getByRole('button', { name: 'Retirer la couleur 1' }))
    await u.click(screen.getByRole('button', { name: 'Retirer la règle 2' }))
    await u.clear(screen.getByLabelText('Famille de la police 1'))
    await u.type(screen.getByLabelText('Famille de la police 1'), 'Syne Bold')
    await u.selectOptions(screen.getByLabelText('Usage de la police 1'), 'texte')
    await u.clear(screen.getByLabelText('Ton'))
    await u.type(screen.getByLabelText('Ton'), 'chaleureux')
    await u.click(screen.getByRole('button', { name: 'Valider la fiche' }))
    expect(onRepondre).toHaveBeenCalledWith({
      validee: true,
      remarque: null,
      fiche: {
        ...FICHE,
        nom: 'Lumen',
        couleurs: [
          { nom: 'Tungstène', hex: '#e9a23c', role: 'accent' },
          { nom: 'Marqueur', hex: '#7fb6c9', role: 'autre' },
        ],
        polices: [{ famille: 'Syne Bold', usage: 'texte', fichiers: [] }],
        ton: 'chaleureux',
        regles: [FICHE.regles[0]],
      },
    })
  })

  it('refuse un hex invalide', async () => {
    render(<CarteMarque proposition={FICHE} etat="en_attente" onRepondre={vi.fn()} />)
    const hex = screen.getByLabelText('Hex de la couleur 1')
    await userEvent.clear(hex)
    await userEvent.type(hex, '#12')
    expect(hex).toHaveAttribute('aria-invalid', 'true')
    expect(screen.getByRole('alert')).toHaveTextContent('#rrggbb')
    expect(screen.getByRole('button', { name: 'Valider la fiche' })).toBeDisabled()
  })

  it('« Pas comme ça » envoie la remarque, facultative', async () => {
    const onRepondre = vi.fn()
    render(<CarteMarque proposition={FICHE} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: 'Pas comme ça' }))
    await userEvent.type(screen.getByLabelText(/Dis-moi ce qui ne va pas/), ' Trop de couleurs ')
    await userEvent.click(screen.getByRole('button', { name: 'Envoyer' }))
    expect(onRepondre).toHaveBeenCalledWith({ validee: false, fiche: null, remarque: 'Trop de couleurs' })
  })

  it('se replie une fois répondue, ou grisée si expirée', () => {
    const { rerender } = render(
      <CarteMarque proposition={FICHE} etat="repondue" reponse={{ validee: true, fiche: FICHE, remarque: null }} onRepondre={vi.fn()} />,
    )
    expect(screen.getByText('Fiche validée')).toBeInTheDocument()
    expect(screen.queryByRole('button')).toBeNull()
    rerender(<CarteMarque proposition={FICHE} etat="expiree" onRepondre={vi.fn()} />)
    expect(screen.getByText('Sans réponse')).toBeInTheDocument()
    expect(screen.queryByRole('button')).toBeNull()
  })
})

describe('CarteRegle', () => {
  const DEMANDE: DemandeRegle = { texte: 'Jamais de rouge', raison: 'Tu as retiré le rouge deux fois.' }

  it('montre la règle et la raison', () => {
    render(<CarteRegle demande={DEMANDE} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.getByText('Je retiens ça pour la marque ?')).toBeInTheDocument()
    expect(screen.getByLabelText('La règle')).toHaveValue('Jamais de rouge')
    expect(screen.getByText('Tu as retiré le rouge deux fois.')).toBeInTheDocument()
  })

  it('retient sans texte si elle n’est pas modifiée', async () => {
    const onRepondre = vi.fn()
    render(<CarteRegle demande={DEMANDE} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: 'Oui, retiens-le' }))
    expect(onRepondre).toHaveBeenCalledWith({ retenue: true, texte: null })
  })

  it('retient le texte modifié', async () => {
    const onRepondre = vi.fn()
    render(<CarteRegle demande={DEMANDE} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.type(screen.getByLabelText('La règle'), ' sur fond clair')
    await userEvent.click(screen.getByRole('button', { name: 'Oui, retiens-le' }))
    expect(onRepondre).toHaveBeenCalledWith({ retenue: true, texte: 'Jamais de rouge sur fond clair' })
  })

  it('« Non, juste ici » ne retient rien', async () => {
    const onRepondre = vi.fn()
    render(<CarteRegle demande={DEMANDE} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: 'Non, juste ici' }))
    expect(onRepondre).toHaveBeenCalledWith({ retenue: false, texte: null })
  })

  it('résume la réponse', () => {
    render(<CarteRegle demande={DEMANDE} etat="repondue" reponse={{ retenue: true, texte: null }} onRepondre={vi.fn()} />)
    expect(screen.getByText('Règle retenue').parentElement).toHaveTextContent('Règle retenue : Jamais de rouge')
  })
})

describe('CarteEcarts', () => {
  const RAPPORT: RapportControle = {
    fichiers_controles: ['scenes/a.html', 'scenes/b.html'],
    ecarts: [
      { genre: 'couleur', valeur: 'rgb(255, 0, 0)', valeur_normalisee: '#ff0000', fichier: 'scenes/a.html', ligne: 12, suggestion: 'Tungstène #e9a23b' },
      { genre: 'couleur', valeur: '#FF0000', valeur_normalisee: '#ff0000', fichier: 'scenes/b.html', ligne: 3 },
      { genre: 'police', valeur: '"Arial"', valeur_normalisee: 'Arial', fichier: 'scenes/a.html', ligne: 20, suggestion: 'Syne' },
    ],
  }

  it('groupe par valeur, avec fichier, ligne et suggestion', () => {
    render(<CarteEcarts rapport={RAPPORT} etat="en_attente" onRepondre={vi.fn()} />)
    const liste = screen.getByRole('list', { name: 'Écarts à la charte' })
    expect(within(liste).getAllByText('#ff0000')).toHaveLength(1)
    expect(within(liste).getByText('2 endroits')).toBeInTheDocument()
    expect(within(liste).getByText('scenes/a.html, ligne 12')).toBeInTheDocument()
    expect(within(liste).getByText('scenes/b.html, ligne 3')).toBeInTheDocument()
    expect(within(liste).getByText('la plus proche : Tungstène #e9a23b')).toBeInTheDocument()
    expect(within(liste).getByText('Arial')).toBeInTheDocument()
    expect(within(liste).getByText('la plus proche : Syne')).toBeInTheDocument()
    expect(within(liste).getAllByTestId('pastille-couleur')).toHaveLength(1)
  })

  it('envoie « corriger d’abord » et « rendre quand même »', async () => {
    const onRepondre = vi.fn()
    render(<CarteEcarts rapport={RAPPORT} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: 'Corriger d’abord' }))
    await userEvent.click(screen.getByRole('button', { name: 'Rendre quand même' }))
    expect(onRepondre.mock.calls).toEqual([[{ rendre_quand_meme: false }], [{ rendre_quand_meme: true }]])
  })

  it('résume la réponse', () => {
    const { rerender } = render(
      <CarteEcarts rapport={RAPPORT} etat="repondue" reponse={{ rendre_quand_meme: true }} onRepondre={vi.fn()} />,
    )
    expect(screen.getByText('Rendu lancé malgré 3 écarts')).toBeInTheDocument()
    rerender(<CarteEcarts rapport={RAPPORT} etat="repondue" reponse={{ rendre_quand_meme: false }} onRepondre={vi.fn()} />)
    expect(screen.getByText('Tu corriges d’abord')).toBeInTheDocument()
  })
})
