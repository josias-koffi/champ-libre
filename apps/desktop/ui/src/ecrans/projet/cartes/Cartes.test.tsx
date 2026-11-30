import { describe, expect, it, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { DemandeChoix, DemandePermission, PropositionPlan } from '../../../types'
import { CarteChoix, CartePermission, CartePlan } from '.'

const PERMISSION: DemandePermission = {
  id_outil: 't1',
  titre: 'Écrire le fichier plan.json',
  genre: 'modifier',
  chemins: ['/home/a/Documents/Champ Libre/Clients/Nova/Formation/montage/versions/plan.json'],
  options: [
    { id: 'une_fois', libelle: 'Autoriser', genre: 'autoriser_une_fois' },
    { id: 'toujours', libelle: 'Toujours', genre: 'autoriser_toujours' },
  ],
}

const PLAN: PropositionPlan = {
  titre: 'Résumé de 3 minutes',
  note: 'Je garde les passages clés.',
  etapes: [
    { libelle: 'Accueil', duree_s: 30, cochee: true },
    { libelle: 'Démo', duree_s: 75, cochee: true },
    { libelle: 'Questions', duree_s: 20, cochee: false },
  ],
}

const CHOIX: DemandeChoix = {
  question: 'Quel format ?',
  options: [
    { libelle: 'Vertical', detail: 'Pour les réseaux' },
    { libelle: 'Horizontal', detail: null },
  ],
  autre_chose: true,
}

describe('CartePermission', () => {
  it('explique en clair et raccourcit le chemin', () => {
    render(<CartePermission demande={PERMISSION} etat="en_attente" raison="C’est hors du projet" onRepondre={vi.fn()} />)
    expect(screen.getByText('L’agent veut écrire')).toBeInTheDocument()
    expect(screen.getByText('…/versions/plan.json')).toBeInTheDocument()
    expect(screen.getByText('C’est hors du projet')).toBeInTheDocument()
  })

  it('envoie autoriser, refuser et toujours', async () => {
    const onRepondre = vi.fn()
    render(<CartePermission demande={PERMISSION} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: 'Autoriser' }))
    await userEvent.click(screen.getByRole('button', { name: 'Refuser' }))
    await userEvent.click(screen.getByRole('button', { name: 'Toujours autoriser' }))
    expect(onRepondre.mock.calls).toEqual([[{ type: 'autoriser' }], [{ type: 'refuser' }], [{ type: 'option', id: 'toujours' }]])
  })

  it('cache « Toujours autoriser » sans option correspondante', () => {
    render(<CartePermission demande={{ ...PERMISSION, options: [] }} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.queryByRole('button', { name: 'Toujours autoriser' })).toBeNull()
  })

  it('se replie une fois répondue', () => {
    render(<CartePermission demande={PERMISSION} etat="repondue" reponse={{ type: 'refuser' }} onRepondre={vi.fn()} />)
    expect(screen.getByText('Refusé')).toBeInTheDocument()
    expect(screen.queryByRole('button')).toBeNull()
  })

  it('indique « Autorisé » pour une option « toujours »', () => {
    render(<CartePermission demande={PERMISSION} etat="repondue" reponse={{ type: 'option', id: 'toujours' }} onRepondre={vi.fn()} />)
    expect(screen.getByText('Toujours autorisé')).toBeInTheDocument()
  })

  it('est grisée sans boutons quand elle a expiré', () => {
    render(<CartePermission demande={PERMISSION} etat="expiree" onRepondre={vi.fn()} />)
    expect(screen.getByText('Sans réponse')).toBeInTheDocument()
    expect(screen.queryByRole('button')).toBeNull()
  })
})

describe('CartePlan', () => {
  it('montre les étapes cochées par défaut et le total', () => {
    render(<CartePlan proposition={PLAN} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.getByRole('checkbox', { name: /Accueil/ })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: /Questions/ })).not.toBeChecked()
    expect(screen.getByText('0:30')).toBeInTheDocument()
    expect(screen.getByText('1:45')).toBeInTheDocument() // total 30 + 75
  })

  it('met le total à jour quand on coche', async () => {
    render(<CartePlan proposition={PLAN} etat="en_attente" onRepondre={vi.fn()} />)
    await userEvent.click(screen.getByRole('checkbox', { name: /Questions/ }))
    expect(screen.getByText('2:05')).toBeInTheDocument()
  })

  it('montre les timecodes, la cible et signale un dépassement de plus de 10 %', async () => {
    const plan: PropositionPlan = {
      titre: 'Résumé',
      note: null,
      cible_s: 100,
      etapes: [
        { libelle: 'Intro', duree_s: 60, cochee: true, debut_s: 724, source: 'sources/f.mp4' },
        { libelle: 'Fin', duree_s: 40, cochee: true, debut_s: 4324 },
        { libelle: 'Bonus', duree_s: 15, cochee: false },
      ],
    }
    render(<CartePlan proposition={plan} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.getByText('12:04')).toBeInTheDocument()
    expect(screen.getByText('1:12:04')).toBeInTheDocument()
    const total = screen.getByText(/cible 1:40/)
    expect(total).toHaveTextContent('1:40 · cible 1:40')
    expect(total.parentElement?.className).not.toMatch(/totalDepasse/)
    await userEvent.click(screen.getByRole('checkbox', { name: /Bonus/ })) // 115 s > 110 s
    expect(screen.getByText(/cible 1:40/)).toHaveTextContent('1:55 · cible 1:40')
    expect(screen.getByText(/cible 1:40/).parentElement?.className).toMatch(/totalDepasse/)
  })

  it('n’affiche pas de total sans durée', () => {
    const sans = { ...PLAN, etapes: PLAN.etapes.map((e) => ({ ...e, duree_s: null })) }
    render(<CartePlan proposition={sans} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.queryByText('Durée')).toBeNull()
  })

  describe('script', () => {
    const SCRIPT: PropositionPlan = {
      titre: 'Présentation',
      note: null,
      etapes: [
        { libelle: 'Accroche', duree_s: 8, cochee: true, voix_off: 'Bonjour à toutes et à tous.', visuel: 'Plan large du bureau' },
        // 11 mots → 5 s à 2,5 mots par seconde
        { libelle: 'Offre', duree_s: null, cochee: true, voix_off: 'Un outil simple pour monter vos vidéos sans prise de tête.' },
        { libelle: 'Fin', duree_s: 5, cochee: false, voix_off: 'Merci.' },
      ],
    }

    it('montre le script : numéro, ce qu’on voit, le texte dit, durées et total estimé', () => {
      render(<CartePlan proposition={SCRIPT} etat="en_attente" onRepondre={vi.fn()} />)
      expect(screen.getByText('Scène 1')).toBeInTheDocument()
      expect(screen.getByText('Plan large du bureau')).toBeInTheDocument()
      expect(screen.getByText('Bonjour à toutes et à tous.')).toBeInTheDocument()
      expect(screen.getByText('0:08')).toBeInTheDocument()
      expect(screen.getByText('≈ 0:05')).toBeInTheDocument() // 11 mots → 5 s
      expect(screen.getByText('≈ 0:13')).toBeInTheDocument() // total des scènes gardées : 8 + 5
    })

    it('envoie les textes retouchés des scènes gardées', async () => {
      const onRepondre = vi.fn()
      render(<CartePlan proposition={SCRIPT} etat="en_attente" onRepondre={onRepondre} />)
      await userEvent.click(screen.getByRole('button', { name: 'Retoucher la scène 1' }))
      const champ = screen.getByRole('textbox', { name: /Texte dit · scène 1/ })
      await userEvent.clear(champ)
      await userEvent.type(champ, 'Salut !')
      await userEvent.click(screen.getByRole('button', { name: 'Valider' }))
      expect(onRepondre).toHaveBeenCalledWith({
        validee: true,
        etapes_gardees: [0, 1],
        remarque: null,
        retouches: [{ indice: 0, voix_off: 'Salut !' }],
      })
    })

    it('n’envoie aucune retouche si rien n’a changé', async () => {
      const onRepondre = vi.fn()
      render(<CartePlan proposition={SCRIPT} etat="en_attente" onRepondre={onRepondre} />)
      await userEvent.click(screen.getByRole('button', { name: 'Valider' }))
      expect(onRepondre).toHaveBeenCalledWith({ validee: true, etapes_gardees: [0, 1], remarque: null, retouches: [] })
    })

    it('recalcule la durée estimée quand le texte change', async () => {
      render(<CartePlan proposition={SCRIPT} etat="en_attente" onRepondre={vi.fn()} />)
      await userEvent.click(screen.getByRole('button', { name: 'Retoucher la scène 2' }))
      const champ = screen.getByRole('textbox', { name: /Texte dit · scène 2/ })
      await userEvent.clear(champ)
      await userEvent.type(champ, 'Un deux trois quatre cinq')
      expect(screen.getByText('≈ 0:02')).toBeInTheDocument() // 5 mots → 2 s
    })

    it('laisse décocher une scène', async () => {
      const onRepondre = vi.fn()
      render(<CartePlan proposition={SCRIPT} etat="en_attente" onRepondre={onRepondre} />)
      await userEvent.click(screen.getByRole('checkbox', { name: /Accroche/ }))
      await userEvent.click(screen.getByRole('button', { name: 'Valider' }))
      expect(onRepondre).toHaveBeenCalledWith(expect.objectContaining({ etapes_gardees: [1] }))
    })
  })

  it('valide avec les indices cochés', async () => {
    const onRepondre = vi.fn()
    render(<CartePlan proposition={PLAN} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('checkbox', { name: /Démo/ }))
    await userEvent.click(screen.getByRole('checkbox', { name: /Questions/ }))
    await userEvent.click(screen.getByRole('button', { name: 'Valider' }))
    expect(onRepondre).toHaveBeenCalledWith({ validee: true, etapes_gardees: [0, 2], remarque: null, retouches: [] })
  })

  it('désactive Valider sans coche', async () => {
    render(<CartePlan proposition={PLAN} etat="en_attente" onRepondre={vi.fn()} />)
    await userEvent.click(screen.getByRole('checkbox', { name: /Accueil/ }))
    await userEvent.click(screen.getByRole('checkbox', { name: /Démo/ }))
    expect(screen.getByRole('button', { name: 'Valider' })).toBeDisabled()
  })

  it('« Fais autrement » envoie la remarque', async () => {
    const onRepondre = vi.fn()
    render(<CartePlan proposition={PLAN} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: 'Fais autrement' }))
    await userEvent.type(screen.getByRole('textbox'), ' Plus court ')
    await userEvent.click(screen.getByRole('button', { name: 'Envoyer' }))
    expect(onRepondre).toHaveBeenCalledWith({ validee: false, etapes_gardees: [], remarque: 'Plus court', retouches: [] })
  })

  it('« Fais autrement » accepte une remarque vide', async () => {
    const onRepondre = vi.fn()
    render(<CartePlan proposition={PLAN} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: 'Fais autrement' }))
    await userEvent.click(screen.getByRole('button', { name: 'Envoyer' }))
    expect(onRepondre).toHaveBeenCalledWith({ validee: false, etapes_gardees: [], remarque: null, retouches: [] })
  })

  it('se pilote au clavier : Tab, Espace et Entrée', async () => {
    render(<CartePlan proposition={PLAN} etat="en_attente" onRepondre={vi.fn()} />)
    await userEvent.tab()
    const premiere = screen.getByRole('checkbox', { name: /Accueil/ })
    expect(premiere).toHaveFocus()
    await userEvent.keyboard(' ')
    expect(premiere).not.toBeChecked()
    await userEvent.keyboard('{Enter}')
    expect(premiere).toBeChecked()
    await userEvent.tab()
    expect(screen.getByRole('checkbox', { name: /Démo/ })).toHaveFocus()
  })

  it('résume un plan validé', () => {
    render(
      <CartePlan proposition={PLAN} etat="repondue" reponse={{ validee: true, etapes_gardees: [0, 1], remarque: null, retouches: [] }} onRepondre={vi.fn()} />,
    )
    expect(screen.getByText(/2 étapes gardées : Accueil, Démo/)).toBeInTheDocument()
    expect(screen.queryByRole('button')).toBeNull()
    expect(screen.queryByRole('checkbox')).toBeNull()
  })

  it('résume « autre chose »', () => {
    render(
      <CartePlan proposition={PLAN} etat="repondue" reponse={{ validee: false, etapes_gardees: [], remarque: null, retouches: [] }} onRepondre={vi.fn()} />,
    )
    expect(screen.getByText('Tu as demandé autre chose')).toBeInTheDocument()
  })

  it('expirée : sans boutons d’action', () => {
    render(<CartePlan proposition={PLAN} etat="expiree" onRepondre={vi.fn()} />)
    expect(screen.getByText('Sans réponse')).toBeInTheDocument()
    expect(screen.queryByRole('button')).toBeNull()
  })
})

describe('CarteChoix', () => {
  it('affiche la question, les options et leur détail', () => {
    render(<CarteChoix demande={CHOIX} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.getByRole('group', { name: 'Quel format ?' })).toBeInTheDocument()
    expect(screen.getByText('Pour les réseaux')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Autre chose/ })).toBeInTheDocument()
  })

  it('envoie l’indice de l’option', async () => {
    const onRepondre = vi.fn()
    render(<CarteChoix demande={CHOIX} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: /Horizontal/ }))
    expect(onRepondre).toHaveBeenCalledWith({ choix: 1, autre: null })
  })

  it('« Autre chose » envoie le texte', async () => {
    const onRepondre = vi.fn()
    render(<CarteChoix demande={CHOIX} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: /Autre chose/ }))
    expect(screen.getByRole('button', { name: 'Envoyer' })).toBeDisabled()
    await userEvent.type(screen.getByRole('textbox'), 'Carré')
    await userEvent.click(screen.getByRole('button', { name: 'Envoyer' }))
    expect(onRepondre).toHaveBeenCalledWith({ choix: null, autre: 'Carré' })
  })

  it('masque « Autre chose » si la demande ne le propose pas', () => {
    render(<CarteChoix demande={{ ...CHOIX, autre_chose: false }} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.queryByRole('button', { name: /Autre chose/ })).toBeNull()
  })

  it('répondue : seule l’option choisie reste visible', () => {
    render(<CarteChoix demande={CHOIX} etat="repondue" reponse={{ choix: 0, autre: null }} onRepondre={vi.fn()} />)
    expect(screen.getByText('Vertical')).toBeInTheDocument()
    expect(screen.queryByText('Horizontal')).toBeNull()
    expect(screen.queryByRole('button')).toBeNull()
  })

  it('répondue avec du texte libre', () => {
    render(<CarteChoix demande={CHOIX} etat="repondue" reponse={{ choix: null, autre: 'Carré' }} onRepondre={vi.fn()} />)
    expect(screen.getByText(/Carré/)).toBeInTheDocument()
  })

  it('expirée : sans boutons', () => {
    render(<CarteChoix demande={CHOIX} etat="expiree" onRepondre={vi.fn()} />)
    expect(screen.getByText('Sans réponse')).toBeInTheDocument()
    expect(screen.queryByRole('button')).toBeNull()
  })
})
