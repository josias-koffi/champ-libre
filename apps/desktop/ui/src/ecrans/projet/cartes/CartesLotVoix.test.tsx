import { beforeEach, describe, expect, it, vi } from 'vitest'
import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import type { CarteChoixVoix as DVoix, CarteCoutLot as DLot, ResultatEcoute } from '../../../types'
import { CarteChoixVoix, CarteCoutLot, CarteGeneration, type VueGeneration } from '.'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }))

const image = (n: number, texte: string, devis = 30_000) => ({
  texte,
  fichier: String(n).padStart(2, '0'),
  references: 0,
  devis,
  detail: '1 × 0,03 $/image = 0,03 $',
})

const LOT: DLot = {
  raison: 'Storyboard du script',
  fournisseur: 'fal',
  nom_fournisseur: 'fal',
  modele: 'flux',
  nom_modele: 'Flux',
  images: [image(1, 'Un phare à l’aube'), image(2, 'La mer'), image(3, 'Le port')],
  total: 90_000,
  depense_projet: 1_000_000,
  depense_mois: 4_000_000,
  plafond_projet: null,
  plafond_mensuel: 30_000_000,
  dossier: 'sources/genere/storyboard',
}

describe('CarteCoutLot', () => {
  it('montre chaque image avec son prix et le total', () => {
    render(<CarteCoutLot carte={LOT} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.getByText('Storyboard : 3 images')).toBeInTheDocument()
    expect(screen.getByText('Un phare à l’aube')).toBeInTheDocument()
    expect(screen.getAllByText('0,03 $')).toHaveLength(3)
    expect(screen.getByLabelText('Total : 0,09 $')).toBeInTheDocument()
    expect(screen.getByText('Après ça, ce mois-ci 4,09 $ / 30,00 $')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Générer les 3 images' })).toBeEnabled()
  })

  it('décocher une image met le total à jour et la réponse porte les images gardées', async () => {
    const onRepondre = vi.fn()
    render(<CarteCoutLot carte={LOT} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('checkbox', { name: /La mer/ }))
    expect(screen.getByLabelText('Total : 0,06 $')).toBeInTheDocument()
    expect(screen.getByText('Après ça, ce mois-ci 4,06 $ / 30,00 $')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Générer les 2 images' }))
    expect(onRepondre).toHaveBeenCalledWith({ generer: true, gardees: [0, 2] })
  })

  it('tout décocher bloque « Générer » ; « Faire sans » ne dépense rien', async () => {
    const onRepondre = vi.fn()
    render(<CarteCoutLot carte={LOT} etat="en_attente" onRepondre={onRepondre} />)
    for (const c of screen.getAllByRole('checkbox')) await userEvent.click(c)
    expect(screen.getByLabelText('Total : 0,00 $')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Générer/ })).toBeDisabled()
    await userEvent.click(screen.getByRole('button', { name: 'Faire sans' }))
    expect(onRepondre).toHaveBeenCalledWith({ generer: false, gardees: [] })
  })

  it('prévient quand les images gardées dépasseraient un plafond', async () => {
    render(<CarteCoutLot carte={{ ...LOT, plafond_projet: 1_060_000 }} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.getByText(/dépasserait un plafond/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('checkbox', { name: /La mer/ }))
    expect(screen.queryByText(/dépasserait un plafond/)).toBeNull()
  })

  it('une fois répondue : « 2 images générées · 0,06 $ »', () => {
    const { rerender } = render(
      <CarteCoutLot carte={LOT} etat="repondue" reponse={{ generer: true, gardees: [0, 2] }} onRepondre={vi.fn()} />,
    )
    expect(screen.getByText(/2 images générées/)).toBeInTheDocument()
    expect(screen.getByText(/0,06 \$/)).toBeInTheDocument()
    rerender(<CarteCoutLot carte={LOT} etat="repondue" reponse={{ generer: false, gardees: [] }} onRepondre={vi.fn()} />)
    expect(screen.getByText('Tu as préféré faire sans')).toBeInTheDocument()
  })
})

describe('CarteGeneration dans un lot', () => {
  it('dit « Image 2 sur 5 »', () => {
    const g: VueGeneration = {
      usage: 'image',
      etape: { type: 'en_cours', pourcent: null },
      message: null,
      nom_fournisseur: 'fal',
      nom_modele: 'Flux',
      lot: { rang: 2, total: 5 },
      fin: null,
    }
    render(<CarteGeneration generation={g} onArreter={vi.fn()} />)
    expect(screen.getByText('Image 2 sur 5')).toBeInTheDocument()
  })
})

const VOIX: DVoix = {
  voix: [
    { fournisseur: 'gemini', nom_fournisseur: 'Gemini', connu: true, voix: 'Algieba', modele: null, nom_modele: null, pourquoi: 'Chaude et posée.', marque: false },
    { fournisseur: 'gemini', nom_fournisseur: 'Gemini', connu: true, voix: 'Puck', modele: 'tts', nom_modele: 'TTS', pourquoi: null, marque: true },
    { fournisseur: 'inconnu', nom_fournisseur: 'inconnu', connu: false, voix: 'Zed', modele: null, nom_modele: null, pourquoi: null, marque: false },
  ],
  texte_essai: 'Bienvenue dans cette formation.',
  preselection: 1,
}

const resultat = (suite: Partial<ResultatEcoute>): ResultatEcoute => ({
  accord_requis: false,
  devis: 0,
  detail: '',
  fournisseur: 'gemini',
  nom_fournisseur: 'Gemini',
  modele: 'tts',
  nom_modele: 'TTS',
  url: 'http://127.0.0.1:1/son.wav',
  depuis_cache: false,
  ...suite,
})

let ecoute: (args: Record<string, unknown>) => ResultatEcoute

beforeEach(() => {
  vi.mocked(invoke).mockReset()
  ecoute = () => resultat({})
  vi.mocked(invoke).mockImplementation((async (commande: string, args?: unknown) => {
    if (commande === 'voix_ecouter') return ecoute((args ?? {}) as Record<string, unknown>)
    return undefined
  }) as never)
})

const ecoutes = () => vi.mocked(invoke).mock.calls.filter(([n]) => n === 'voix_ecouter')

describe('CarteChoixVoix', () => {
  it('présélectionne la voix de la marque et la choisit', async () => {
    const onRepondre = vi.fn()
    render(<CarteChoixVoix carte={VOIX} etat="en_attente" onRepondre={onRepondre} />)
    expect(screen.getByText('Choisis une voix')).toBeInTheDocument()
    expect(screen.getByText(/Bienvenue dans cette formation/)).toBeInTheDocument()
    expect(screen.getByText('Chaude et posée.')).toBeInTheDocument()
    expect(screen.getByText(/voix de la marque/)).toBeInTheDocument()
    expect(screen.getByRole('radio', { name: 'Puck · Gemini' })).toBeChecked()
    await userEvent.click(screen.getByRole('button', { name: 'Choisir cette voix' }))
    expect(onRepondre).toHaveBeenCalledWith({ choix: 1, autres: false })
  })

  it('choisir une autre voix, ou demander d’autres voix', async () => {
    const onRepondre = vi.fn()
    render(<CarteChoixVoix carte={VOIX} etat="en_attente" onRepondre={onRepondre} />)
    await userEvent.click(screen.getByRole('radio', { name: 'Algieba · Gemini' }))
    await userEvent.click(screen.getByRole('button', { name: 'Choisir cette voix' }))
    expect(onRepondre).toHaveBeenLastCalledWith({ choix: 0, autres: false })
    await userEvent.click(screen.getByRole('button', { name: 'Aucune, propose d’autres voix' }))
    expect(onRepondre).toHaveBeenLastCalledWith({ choix: null, autres: true })
  })

  it('sans présélection, « Choisir » attend un choix', () => {
    render(<CarteChoixVoix carte={{ ...VOIX, preselection: null }} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.getByRole('button', { name: 'Choisir cette voix' })).toBeDisabled()
  })

  it('écoute gratuite : lecteur audio avec le texte d’essai, sans accord', async () => {
    render(<CarteChoixVoix carte={VOIX} etat="en_attente" onRepondre={vi.fn()} />)
    const ligne = screen.getByText('Algieba', { selector: 'strong' }).closest('li') as HTMLElement
    await userEvent.click(within(ligne).getByRole('button', { name: 'Écouter' }))
    expect(await screen.findByLabelText('Écoute de la voix Algieba')).toHaveAttribute('src', 'http://127.0.0.1:1/son.wav')
    expect(ecoutes()).toHaveLength(1)
    expect(ecoutes()[0][1]).toMatchObject({
      fournisseur: 'gemini',
      voix: 'Algieba',
      texte: 'Bienvenue dans cette formation.',
      accepter: false,
    })
  })

  it('écoute payante : prix montré, accord demandé, puis lecture', async () => {
    ecoute = (a) => (a.accepter ? resultat({ devis: 1000 }) : resultat({ accord_requis: true, devis: 1000, url: null }))
    render(<CarteChoixVoix carte={VOIX} etat="en_attente" onRepondre={vi.fn()} />)
    const ligne = screen.getByText('Puck', { selector: 'strong' }).closest('li') as HTMLElement
    await userEvent.click(within(ligne).getByRole('button', { name: 'Écouter' }))
    expect(await within(ligne).findByText(/Écouter coûte 0,001 \$/)).toBeInTheDocument()
    expect(screen.queryByLabelText('Écoute de la voix Puck')).toBeNull()
    await userEvent.click(within(ligne).getByRole('button', { name: 'Écouter quand même' }))
    expect(await screen.findByLabelText('Écoute de la voix Puck')).toBeInTheDocument()
    expect(ecoutes().map(([, a]) => (a as { accepter: boolean }).accepter)).toEqual([false, true])
    expect(ecoutes()[1][1]).toMatchObject({ modele: 'tts' })
  })

  it('un fournisseur inconnu ne s’écoute pas', () => {
    render(<CarteChoixVoix carte={VOIX} etat="en_attente" onRepondre={vi.fn()} />)
    expect(screen.getAllByRole('button', { name: 'Écouter' })).toHaveLength(2)
    expect(screen.getByText(/pas d’écoute possible/)).toBeInTheDocument()
  })

  it('une fois répondue : « Voix choisie : Puck »', () => {
    const { rerender } = render(
      <CarteChoixVoix carte={VOIX} etat="repondue" reponse={{ choix: 1, autres: false }} onRepondre={vi.fn()} />,
    )
    expect(screen.getByText('Voix choisie : Puck')).toBeInTheDocument()
    rerender(<CarteChoixVoix carte={VOIX} etat="repondue" reponse={{ choix: null, autres: true }} onRepondre={vi.fn()} />)
    expect(screen.getByText('Tu as demandé d’autres voix')).toBeInTheDocument()
  })
})
