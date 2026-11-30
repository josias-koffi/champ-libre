import { beforeEach, describe, expect, it, vi } from 'vitest'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import type { CarteCleManquante as DCle, CarteCout as DCout, CartePlafond as DPlafond } from '../../../types'
import { CarteCleManquante, CarteCout, CarteGeneration, CartePlafond, type VueGeneration } from '.'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

const COUT: DCout = {
  usage: 'video',
  texte: "Plan d'ouverture",
  raison: 'Il manque une image pour ouvrir',
  fournisseur: 'sandai',
  nom_fournisseur: 'Sand.ai',
  modele: 'magi-2',
  nom_modele: 'MAGI-2',
  devis: 640_000,
  detail: '8 s × 0,08 $/s = 0,64 $',
  apres: { projet_apres: 1_200_000, mois_apres: 4_760_000 },
  plafond_mensuel: 30_000_000,
  plafond_projet: null,
  duree_s: 8,
  voix: null,
  note: 'Durée non précisée : 8 s',
  son: false,
  devis_autre: null,
  detail_autre: null,
}

const CLE: DCle = {
  usage: 'video',
  texte: "Plan d'ouverture",
  options: [
    {
      fournisseur: 'sandai',
      nom: 'Sand.ai',
      lien: 'https://sand.ai/cles',
      aide: 'Dans Réglages, API.',
      modele: 'magi-2',
      nom_modele: 'MAGI-2',
      devis: 640_000,
      detail: '8 s × 0,08 $/s',
    },
    {
      fournisseur: 'fal',
      nom: 'fal',
      lien: 'https://fal.ai/keys',
      aide: null,
      modele: 'veo',
      nom_modele: 'Veo 3.1 rapide',
      devis: 800_000,
      detail: '8 s × 0,10 $/s',
    },
  ],
}

const PLAFOND_MOIS: DPlafond = {
  blocage: { type: 'mois_depasse', plafond: 30_000_000, deja: 29_760_000, devis: 640_000 },
  message: 'Ce plan dépasserait ton plafond du mois de 0,40 $',
  usage: 'video',
  texte: "Plan d'ouverture",
  raison: null,
  fournisseur: 'sandai',
  nom_fournisseur: 'Sand.ai',
  modele: 'magi-2',
  nom_modele: 'MAGI-2',
  devis: 640_000,
  detail: '8 s × 0,08 $/s = 0,64 $',
  depense_projet: 1_000_000,
  depense_mois: 29_760_000,
  plafond_projet: null,
  plafond_mensuel: 30_000_000,
}

beforeEach(() => {
  vi.mocked(invoke).mockReset()
  vi.mocked(invoke).mockResolvedValue(undefined)
})

describe('CarteCout', () => {
  it('montre le prix avant le clic, le détail, la note et la dépense du mois', () => {
    render(<CarteCout carte={COUT} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.getByLabelText('Prix : 0,64 $')).toBeInTheDocument()
    expect(screen.getByText("Plan d'ouverture")).toBeInTheDocument()
    expect(screen.getByText('Sand.ai · MAGI-2 · 8 s · sans son')).toBeInTheDocument()
    expect(screen.getByText('8 s × 0,08 $/s = 0,64 $')).toBeInTheDocument()
    expect(screen.getByText('Durée non précisée : 8 s')).toBeInTheDocument()
    expect(screen.getByText('Après ça, ce mois-ci 4,76 $ / 30,00 $')).toBeInTheDocument()
  })

  it('envoie générer ou faire sans', async () => {
    const onRepondre = vi.fn()
    render(<CarteCout carte={COUT} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: 'Générer' }))
    await userEvent.click(screen.getByRole('button', { name: 'Faire sans finalement' }))
    expect(onRepondre.mock.calls).toEqual([[{ generer: true }], [{ generer: false }]])
  })

  it("dit « sans son » pour une vidéo, et pas de choix si le modèle ne fait pas de son", () => {
    render(<CarteCout carte={COUT} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.getByText('Sand.ai · MAGI-2 · 8 s · sans son')).toBeInTheDocument()
    expect(screen.queryByRole('checkbox')).toBeNull()
  })

  it('laisse choisir le son : prix, détail et dépense du mois suivent, et le choix part avec la réponse', async () => {
    const onRepondre = vi.fn()
    const carte: DCout = {
      ...COUT,
      plafond_projet: 5_000_000,
      devis: 800_000,
      detail: '8 s × 0,10 $/s = 0,80 $',
      devis_autre: 1_200_000,
      detail_autre: '8 s × 0,15 $/s (avec son) = 1,20 $',
      apres: { projet_apres: 1_200_000, mois_apres: 4_760_000 },
    }
    render(<CarteCout carte={carte} etat="en_attente" onRepondre={onRepondre} />)
    const interrupteur = screen.getByRole('checkbox', { name: 'Avec le son du modèle (+0,05 $/s)' })
    expect(interrupteur).not.toBeChecked()
    expect(screen.getByLabelText('Prix : 0,80 $')).toBeInTheDocument()

    await userEvent.click(interrupteur)
    expect(interrupteur).toBeChecked()
    expect(screen.getByLabelText('Prix : 1,20 $')).toBeInTheDocument()
    expect(screen.getByText('8 s × 0,15 $/s (avec son) = 1,20 $')).toBeInTheDocument()
    expect(screen.getByText('Sand.ai · MAGI-2 · 8 s · avec son')).toBeInTheDocument()
    expect(screen.getByText('Après ça, ce mois-ci 5,16 $ / 30,00 $')).toBeInTheDocument()
    expect(screen.getByText('Après ça, dans ce projet 1,60 $ / 5,00 $')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Générer' }))
    expect(onRepondre).toHaveBeenLastCalledWith({ generer: true, son: true })

    // Revenir au choix de départ : la réponse ne porte plus de `son`.
    await userEvent.click(interrupteur)
    expect(screen.getByLabelText('Prix : 0,80 $')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Générer' }))
    expect(onRepondre).toHaveBeenLastCalledWith({ generer: true })
  })

  it("part du son demandé par l'agent, et la personne peut l'enlever", async () => {
    const onRepondre = vi.fn()
    const carte: DCout = {
      ...COUT,
      son: true,
      devis: 1_200_000,
      detail: '8 s × 0,15 $/s (avec son) = 1,20 $',
      devis_autre: 800_000,
      detail_autre: '8 s × 0,10 $/s = 0,80 $',
    }
    render(<CarteCout carte={carte} etat="en_attente" onRepondre={onRepondre} />)
    const interrupteur = screen.getByRole('checkbox', { name: 'Avec le son du modèle (+0,05 $/s)' })
    expect(interrupteur).toBeChecked()
    await userEvent.click(interrupteur)
    expect(screen.getByLabelText('Prix : 0,80 $')).toBeInTheDocument()
    expect(screen.getByText('Après ça, ce mois-ci 4,36 $ / 30,00 $')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Générer' }))
    expect(onRepondre).toHaveBeenLastCalledWith({ generer: true, son: false })
  })

  it('une fois répondue, rappelle le prix et le son choisis', () => {
    const carte: DCout = { ...COUT, devis_autre: 960_000, detail_autre: '…' }
    render(
      <CarteCout carte={carte} etat="repondue" reponse={{ generer: true, son: true }} onRepondre={vi.fn()} />,
    )
    expect(screen.getByText(/0,96 \$ · avec son/)).toBeInTheDocument()
  })

  it('montre aussi le plafond du projet et « Gratuit »', () => {
    render(
      <CarteCout carte={{ ...COUT, devis: 0, plafond_projet: 5_000_000 }} etat="en_attente" onRepondre={vi.fn()} />,
    )
    expect(screen.getByLabelText('Prix : Gratuit')).toBeInTheDocument()
    expect(screen.getByText('Après ça, dans ce projet 1,20 $ / 5,00 $')).toBeInTheDocument()
  })

  it('se replie une fois répondue, et grise quand elle a expiré', () => {
    const { rerender } = render(
      <CarteCout carte={COUT} etat="repondue" reponse={{ generer: true }} onRepondre={vi.fn()} />,
    )
    expect(screen.getByText('Génération lancée')).toBeInTheDocument()
    expect(screen.getByText(/0,64 \$/)).toBeInTheDocument()
    rerender(<CarteCout carte={COUT} etat="repondue" reponse={{ generer: false }} onRepondre={vi.fn()} />)
    expect(screen.getByText('Tu as préféré faire sans')).toBeInTheDocument()
    rerender(<CarteCout carte={COUT} etat="expiree" onRepondre={vi.fn()} />)
    expect(screen.getByText('Sans réponse')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Générer' })).toBeNull()
  })
})

describe('CarteCleManquante', () => {
  it('liste les fournisseurs avec le prix, et « Faire sans »', async () => {
    const onRepondre = vi.fn()
    render(<CarteCleManquante carte={CLE} etat="en_attente" onRepondre={onRepondre} />)
    expect(screen.getByText('Ajouter une clé Sand.ai')).toBeInTheDocument()
    expect(screen.getByText('Veo 3.1 rapide · ce plan coûterait 0,80 $')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: /Faire sans/ }))
    expect(onRepondre).toHaveBeenCalledWith({ fournisseur: null })
  })

  async function ouvrirSaisie() {
    await userEvent.click(screen.getByRole('button', { name: /Ajouter une clé Sand\.ai/ }))
    return screen.getByLabelText('Ta clé Sand.ai')
  }

  it('range la clé : la réponse ne porte que le fournisseur, le champ est vidé', async () => {
    const onRepondre = vi.fn()
    const { container } = render(<CarteCleManquante carte={CLE} etat="en_attente" onRepondre={onRepondre} />)
    const champ = await ouvrirSaisie()
    expect(champ).toHaveAttribute('type', 'password')
    expect(screen.getByText(/Rangée dans le coffre de ton système/)).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Où trouver ma clé ?' })).toHaveAttribute('href', 'https://sand.ai/cles')
    await userEvent.type(champ, 'sk-secret-123')
    await userEvent.click(screen.getByRole('button', { name: 'Tester et enregistrer' }))
    await waitFor(() => expect(onRepondre).toHaveBeenCalledWith({ fournisseur: 'sandai' }))
    expect(invoke).toHaveBeenCalledWith('cle_enregistrer', {
      fournisseur: 'sandai',
      cle: 'sk-secret-123',
      sansTest: false,
    })
    expect(JSON.stringify(onRepondre.mock.calls)).not.toContain('sk-secret')
    expect(champ).toHaveValue('')
    expect(container.textContent).not.toContain('sk-secret')
    expect(screen.getByText('Clé valide, enregistrée')).toBeInTheDocument()
  })

  it('« Où trouver ma clé ? » ouvre le lien par le système', async () => {
    render(<CarteCleManquante carte={CLE} etat="en_attente" onRepondre={vi.fn()} />)
    await ouvrirSaisie()
    await userEvent.click(screen.getByRole('link', { name: 'Où trouver ma clé ?' }))
    expect(invoke).toHaveBeenCalledWith('plugin:opener|open_url', { url: 'https://sand.ai/cles' })
  })

  it('montre la clé refusée sans proposer de forcer', async () => {
    vi.mocked(invoke).mockRejectedValue({ genre: 'refusee', message: 'Sand.ai refuse cette clé.', peut_forcer: false })
    const onRepondre = vi.fn()
    render(<CarteCleManquante carte={CLE} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.type(await ouvrirSaisie(), 'mauvaise')
    await userEvent.click(screen.getByRole('button', { name: 'Tester et enregistrer' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Sand.ai refuse cette clé.')
    expect(screen.queryByRole('button', { name: 'Enregistrer quand même' })).toBeNull()
    expect(onRepondre).not.toHaveBeenCalled()
  })

  it('propose « Enregistrer quand même » quand le réseau manque, et rappelle sans test', async () => {
    vi.mocked(invoke).mockRejectedValueOnce({ genre: 'injoignable', message: 'Pas de réseau.', peut_forcer: true })
    const onRepondre = vi.fn()
    render(<CarteCleManquante carte={CLE} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.type(await ouvrirSaisie(), 'cle-x')
    await userEvent.click(screen.getByRole('button', { name: 'Tester et enregistrer' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Enregistrer quand même' }))
    await waitFor(() => expect(onRepondre).toHaveBeenCalledWith({ fournisseur: 'sandai' }))
    expect(invoke).toHaveBeenLastCalledWith('cle_enregistrer', { fournisseur: 'sandai', cle: 'cle-x', sansTest: true })
  })

  it('« Retour » revient à la liste et efface la clé', async () => {
    render(<CarteCleManquante carte={CLE} etat="en_attente" onRepondre={vi.fn()} />)
    await userEvent.type(await ouvrirSaisie(), 'abc')
    await userEvent.click(screen.getByRole('button', { name: 'Retour' }))
    expect(screen.getByText('Ajouter une clé fal')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: /Ajouter une clé Sand\.ai/ }))
    expect(screen.getByLabelText('Ta clé Sand.ai')).toHaveValue('')
  })

  it('se replie sur le résultat', () => {
    const { rerender } = render(
      <CarteCleManquante carte={CLE} etat="repondue" reponse={{ fournisseur: 'sandai' }} onRepondre={vi.fn()} />,
    )
    expect(screen.getByText('Clé valide, enregistrée')).toBeInTheDocument()
    rerender(<CarteCleManquante carte={CLE} etat="repondue" reponse={{ fournisseur: null }} onRepondre={vi.fn()} />)
    expect(screen.getByText('Tu as préféré faire sans')).toBeInTheDocument()
  })
})

describe('CartePlafond', () => {
  it('propose un plafond au dollar supérieur et relève le plafond du mois', async () => {
    const onRepondre = vi.fn()
    render(<CartePlafond carte={PLAFOND_MOIS} projet="Clients/Nova" etat="en_attente" onRepondre={onRepondre} />)
    expect(screen.getByText('Ce plan dépasserait ton plafond du mois de 0,40 $')).toBeInTheDocument()
    expect(screen.getByText(/29,76 \$ · plafond 30,00 \$/)).toBeInTheDocument()
    const champ = screen.getByLabelText(/Nouveau plafond du mois/)
    expect(champ).toHaveValue('31')
    await userEvent.click(screen.getByRole('button', { name: 'Relever le plafond' }))
    await waitFor(() => expect(onRepondre).toHaveBeenCalledWith({ releve: true }))
    expect(invoke).toHaveBeenCalledWith('plafond_mensuel_ecrire', { montant: 31_000_000 })
  })

  it('relève le plafond du projet avec le chemin du projet', async () => {
    const onRepondre = vi.fn()
    const carte: DPlafond = {
      ...PLAFOND_MOIS,
      blocage: { type: 'projet_depasse', plafond: 5_000_000, deja: 4_800_000, devis: 640_000 },
    }
    render(<CartePlafond carte={carte} projet="Clients/Nova" etat="en_attente" onRepondre={onRepondre} />)
    const champ = screen.getByLabelText(/Nouveau plafond du projet/)
    expect(champ).toHaveValue('6')
    await userEvent.clear(champ)
    await userEvent.type(champ, '7,50')
    await userEvent.click(screen.getByRole('button', { name: 'Relever le plafond' }))
    await waitFor(() => expect(onRepondre).toHaveBeenCalledWith({ releve: true }))
    expect(invoke).toHaveBeenCalledWith('projet_plafond_ecrire', { projet: 'Clients/Nova', montant: 7_500_000 })
  })

  it('refuse un montant trop bas ou illisible, sans rien écrire', async () => {
    const onRepondre = vi.fn()
    render(<CartePlafond carte={PLAFOND_MOIS} projet="p" etat="en_attente" onRepondre={onRepondre} />)
    const champ = screen.getByLabelText(/Nouveau plafond du mois/)
    await userEvent.clear(champ)
    await userEvent.type(champ, '30')
    await userEvent.click(screen.getByRole('button', { name: 'Relever le plafond' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Il faut au moins 30,40 $')
    await userEvent.clear(champ)
    await userEvent.type(champ, 'beaucoup')
    await userEvent.click(screen.getByRole('button', { name: 'Relever le plafond' }))
    expect(screen.getByRole('alert')).toHaveTextContent('Écris un montant')
    expect(invoke).not.toHaveBeenCalled()
    expect(onRepondre).not.toHaveBeenCalled()
  })

  it('reste ouverte si le plafond ne s’écrit pas', async () => {
    vi.mocked(invoke).mockRejectedValue('disque plein')
    const onRepondre = vi.fn()
    render(<CartePlafond carte={PLAFOND_MOIS} projet="p" etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: 'Relever le plafond' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('disque plein')
    expect(onRepondre).not.toHaveBeenCalled()
  })

  it('« Faire sans » répond sans relever', async () => {
    const onRepondre = vi.fn()
    render(<CartePlafond carte={PLAFOND_MOIS} projet="p" etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('button', { name: 'Faire sans' }))
    expect(onRepondre).toHaveBeenCalledWith({ releve: false })
    expect(invoke).not.toHaveBeenCalled()
  })
})

describe('CarteGeneration', () => {
  const base: VueGeneration = {
    usage: 'video',
    etape: { type: 'en_cours', pourcent: 40 },
    message: null,
    nom_fournisseur: 'Sand.ai',
    nom_modele: 'MAGI-2',
    fin: null,
  }

  it('dit où en est la génération et laisse arrêter', async () => {
    const onArreter = vi.fn()
    const { rerender } = render(<CarteGeneration generation={base} onArreter={onArreter} />)
    expect(screen.getByText('Génération en cours… 40 %')).toBeInTheDocument()
    expect(screen.getByText('Sand.ai · MAGI-2')).toBeInTheDocument()
    rerender(<CarteGeneration generation={{ ...base, etape: { type: 'en_file', position: 3 } }} onArreter={onArreter} />)
    expect(screen.getByText("En file d'attente (position 3)")).toBeInTheDocument()
    rerender(<CarteGeneration generation={{ ...base, etape: { type: 'telechargement' } }} onArreter={onArreter} />)
    expect(screen.getByText('Téléchargement')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Arrêter' }))
    expect(onArreter).toHaveBeenCalledTimes(1)
    expect(screen.getByRole('button', { name: 'Arrêter' })).toBeDisabled()
  })

  it('se fige sur la fin', () => {
    const { rerender } = render(
      <CarteGeneration
        generation={{ ...base, usage: 'image', fin: { issue: 'reussie', fichier: 'sources/genere/a.png', message: '0,04 $' } }}
        onArreter={vi.fn()}
      />,
    )
    expect(screen.getByText('Image prête : sources/genere/a.png')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Arrêter' })).toBeNull()
    rerender(
      <CarteGeneration generation={{ ...base, fin: { issue: 'annulee', fichier: null, message: null } }} onArreter={vi.fn()} />,
    )
    expect(screen.getByText('Génération arrêtée')).toBeInTheDocument()
    rerender(
      <CarteGeneration generation={{ ...base, fin: { issue: 'echouee', fichier: null, message: 'quota' } }} onArreter={vi.fn()} />,
    )
    expect(screen.getByRole('alert')).toHaveTextContent('Échec : quota')
  })
})
