import { describe, expect, it, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { Bouton } from './Bouton'
import { ChampRecherche } from './ChampRecherche'
import { Icone } from './Icone'
import { LienNav } from './LienNav'
import { Logo } from './Logo'
import { Puce } from './Puce'

describe('composants de base', () => {
  it('Bouton : trois variantes, clic, désactivé', async () => {
    const u = userEvent.setup()
    const clic = vi.fn()
    render(
      <>
        <Bouton variante="principal" onClick={clic}>Oui</Bouton>
        <Bouton variante="fantome">Peut-être</Bouton>
        <Bouton variante="discret" taille="petite">Plus tard</Bouton>
        <Bouton disabled onClick={clic}>Non</Bouton>
      </>,
    )
    await u.click(screen.getByRole('button', { name: 'Oui' }))
    expect(clic).toHaveBeenCalledTimes(1)
    expect(screen.getByRole('button', { name: 'Peut-être' })).toHaveAttribute('type', 'button')
    expect(screen.getByRole('button', { name: 'Plus tard' })).toBeEnabled()
    await u.click(screen.getByRole('button', { name: 'Non' }))
    expect(screen.getByRole('button', { name: 'Non' })).toBeDisabled()
    expect(clic).toHaveBeenCalledTimes(1)
  })

  it('LienNav : aria-current seulement quand actif', () => {
    render(
      <>
        <LienNav href="#a" icone="dossier" libelle="Actif" actif />
        <LienNav href="#b" icone="marques" libelle="Autre" />
      </>,
    )
    expect(screen.getByRole('link', { name: 'Actif' })).toHaveAttribute('aria-current', 'page')
    expect(screen.getByRole('link', { name: 'Autre' })).not.toHaveAttribute('aria-current')
  })

  it('ChampRecherche : libellé accessible et saisie', async () => {
    const u = userEvent.setup()
    render(<ChampRecherche libelle="Chercher" />)
    const champ = screen.getByRole('searchbox', { name: 'Chercher' })
    await u.type(champ, 'lumen')
    expect(champ).toHaveValue('lumen')
  })

  it('Puce : état actif exposé par aria-pressed', () => {
    render(
      <>
        <Puce active>16:9</Puce>
        <Puce>9:16</Puce>
      </>,
    )
    expect(screen.getByRole('button', { name: '16:9' })).toHaveAttribute('aria-pressed', 'true')
    expect(screen.getByRole('button', { name: '9:16' })).toHaveAttribute('aria-pressed', 'false')
  })

  it('Icone : décorative par défaut, nommée si on donne un titre', () => {
    const { container, rerender } = render(<Icone nom="plus" />)
    expect(container.querySelector('svg')).toHaveAttribute('aria-hidden', 'true')
    rerender(<Icone nom="plus" titre="Ajouter" />)
    expect(screen.getByRole('img', { name: 'Ajouter' })).toBeInTheDocument()
  })

  it('Logo : affiche le nom', () => {
    render(<Logo />)
    expect(screen.getByText('Champ Libre')).toBeInTheDocument()
  })
})
