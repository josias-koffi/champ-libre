import { describe, expect, it, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { PropositionCampagne } from '../../../types'
import { CarteCampagne } from '.'

const PROPOSITION: PropositionCampagne = {
  titre: 'Lancement de printemps',
  brief: "Annoncer l'offre de printemps.",
  note: 'À ajuster.',
  pieces: [
    { genre: 'video', libelle: 'Film principal', format: '16:9', duree_s: 45, detail: 'Le tour du produit.' },
    { genre: 'format', libelle: 'Version story', format: '9:16', duree_s: 30 },
    { genre: 'format', libelle: 'Version carrée', format: '1:1', duree_s: 30 },
    { genre: 'carrousel', libelle: 'Les 5 points', format: '4:5', diapositives: 5 },
    { genre: 'image', libelle: 'Visuel', format: '1:1' },
  ],
}

describe('CarteCampagne', () => {
  it('groupe les pièces, toutes cochées, avec leurs détails', () => {
    render(<CarteCampagne proposition={PROPOSITION} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.getByText('Lancement de printemps')).toBeInTheDocument()
    expect(screen.getByText("Annoncer l'offre de printemps.")).toBeInTheDocument()
    for (const g of ['Vidéo', 'Formats réseaux', 'Carrousel', 'Image']) {
      expect(screen.getByRole('heading', { name: g })).toBeInTheDocument()
    }
    expect(screen.getAllByRole('checkbox')).toHaveLength(5)
    for (const c of screen.getAllByRole('checkbox')) expect(c).toBeChecked()
    expect(screen.getByText('16:9 · 0:45')).toBeInTheDocument()
    expect(screen.getByText('4:5 · 5 diapositives')).toBeInTheDocument()
    expect(screen.getByText('Le tour du produit.')).toBeInTheDocument()
  })

  it('« Tout valider » garde toutes les pièces, même décochées', async () => {
    const onRepondre = vi.fn()
    render(<CarteCampagne proposition={PROPOSITION} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('checkbox', { name: /Version story/ }))
    await userEvent.click(screen.getByRole('button', { name: 'Tout valider' }))
    expect(onRepondre).toHaveBeenCalledWith({ validee: true, gardees: [0, 1, 2, 3, 4], remarque: null })
  })

  it('« Valider la sélection » envoie les pièces cochées', async () => {
    const onRepondre = vi.fn()
    render(<CarteCampagne proposition={PROPOSITION} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('checkbox', { name: /Version story/ }))
    await userEvent.click(screen.getByRole('checkbox', { name: /Visuel/ }))
    await userEvent.click(screen.getByRole('button', { name: 'Valider la sélection' }))
    expect(onRepondre).toHaveBeenCalledWith({ validee: true, gardees: [0, 2, 3], remarque: null })
  })

  it('ne valide pas la sélection quand tout est décoché', async () => {
    render(<CarteCampagne proposition={PROPOSITION} etat="en_attente" onRepondre={vi.fn()} />)
    for (const c of screen.getAllByRole('checkbox')) await userEvent.click(c)
    expect(screen.getByRole('button', { name: 'Valider la sélection' })).toBeDisabled()
  })

  it('« Pas comme ça » envoie la remarque', async () => {
    const onRepondre = vi.fn()
    render(<CarteCampagne proposition={PROPOSITION} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: 'Pas comme ça' }))
    await userEvent.type(screen.getByLabelText(/Dis-moi ce que tu veux/), ' Plus court ')
    await userEvent.click(screen.getByRole('button', { name: 'Envoyer' }))
    expect(onRepondre).toHaveBeenCalledWith({ validee: false, gardees: [], remarque: 'Plus court' })
  })

  it('une fois répondue, résume : 4 pièces sur 5', () => {
    render(
      <CarteCampagne
        proposition={PROPOSITION}
        etat="repondue"
        reponse={{ validee: true, gardees: [0, 2, 3, 4], remarque: null }}
        onRepondre={vi.fn()}
      />,
    )
    expect(screen.getByText('Campagne validée')).toBeInTheDocument()
    expect(screen.getByText(/4 pièces sur 5/)).toBeInTheDocument()
    expect(screen.queryByRole('button')).toBeNull()
  })

  it('refusée, rappelle la remarque', () => {
    render(
      <CarteCampagne
        proposition={PROPOSITION}
        etat="repondue"
        reponse={{ validee: false, gardees: [], remarque: 'Plus court' }}
        onRepondre={vi.fn()}
      />,
    )
    expect(screen.getByText(/Plus court/)).toBeInTheDocument()
  })
})
