import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { open } from '@tauri-apps/plugin-dialog'
import type { Marque } from '../../types'
import Marques from './Marques'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }))
vi.mock('../projet/discussion/Discussion', () => ({
  Discussion: (p: { cible?: { genre: string; dossier: string } }) => <div data-testid="discussion">{p.cible?.dossier}</div>,
}))

const ecouteurs = new Map<string, (ev: { payload: unknown }) => void>()
let fiche: Marque
let liste: { dossier: string; nom: string; nb_couleurs: number; nb_regles_actives: number; erreur?: string }[]

const appels = (c: string) => vi.mocked(invoke).mock.calls.filter(([n]) => n === c)

function fixture(): Marque {
  return {
    version: 1,
    nom: 'Atelier Lumen',
    couleurs: [
      { nom: 'Forêt', hex: '#1f3d36', role: 'fond' },
      { nom: 'Lin', hex: '#f4efe6', role: 'texte' },
    ],
    polices: [{ famille: 'Work Sans', usage: 'texte', fichiers: [] }],
    ton: 'Tutoiement.',
    regles: [
      { id: 'r1', texte: 'Pas de dégradé', origine: { genre: 'charte', document: 'charte/c.pdf', page: 6 }, active: true, ajoutee_le: '2026-11-01T00:00:00Z' },
      { id: 'r2', texte: 'Pas de musique', origine: { genre: 'appris', projet: 'Campagne' }, active: false, ajoutee_le: '2026-11-02T00:00:00Z' },
    ],
  }
}

beforeEach(() => {
  vi.mocked(invoke).mockReset()
  vi.mocked(open).mockReset()
  ecouteurs.clear()
  vi.mocked(listen).mockImplementation((async (nom: string, cb: (ev: { payload: unknown }) => void) => {
    ecouteurs.set(nom, cb)
    return () => {}
  }) as never)
  fiche = fixture()
  liste = [
    { dossier: 'atelier-lumen', nom: 'Atelier Lumen', nb_couleurs: 2, nb_regles_actives: 1 },
    { dossier: 'cassee', nom: 'cassee', nb_couleurs: 0, nb_regles_actives: 0, erreur: 'JSON invalide' },
  ]
  vi.mocked(invoke).mockImplementation(async (commande: string, args?: unknown) => {
    const a = (args ?? {}) as Record<string, unknown>
    switch (commande) {
      case 'marques_lister':
        return liste
      case 'marque_lire':
        if (a.dossier === 'cassee') throw 'JSON invalide'
        return fiche
      case 'marque_projets':
        return [{ chemin_relatif: 'Pub/Clip', nom: 'Clip', marque: 'Atelier Lumen', extrait: '' }]
      case 'marque_creer':
        liste = [...liste, { dossier: 'nova', nom: 'Nova', nb_couleurs: 0, nb_regles_actives: 0 }]
        return 'nova'
      case 'marque_ecrire':
        fiche = (a.marque as Marque)
        return undefined
      case 'regle_activer':
        fiche = { ...fiche, regles: fiche.regles.map((r) => (r.id === a.id ? { ...r, active: a.active as boolean } : r)) }
        return undefined
      case 'marques_chercher':
        return [{ dossier: 'marques/cassee', nom: 'cassee', extrait: '' }]
      default:
        return undefined
    }
  })
})

describe('Marques', () => {
  it('liste les marques, montre l’erreur d’une fiche illisible, ouvre la première', async () => {
    render(<Marques dossierTravail="/home/a/Documents/Champ Libre" onRetour={() => {}} />)
    expect(await screen.findByRole('textbox', { name: 'Nom de la marque' })).toHaveValue('Atelier Lumen')
    expect(screen.getByText('2 couleurs · 1 règle active')).toBeInTheDocument()
    expect(screen.getByText('Fiche illisible : JSON invalide')).toBeInTheDocument()
    expect(screen.getByText('Documents / Champ Libre / marques / atelier-lumen')).toBeInTheDocument()
    expect(screen.getByText('lue dans la charte dans c.pdf, page 6')).toBeInTheDocument()
    expect(screen.getByText('apprise dans « Campagne »')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Clip' })).toBeInTheDocument()
  })

  it('la recherche filtre la liste', async () => {
    const u = userEvent.setup()
    render(<Marques onRetour={() => {}} />)
    await screen.findByRole('textbox', { name: 'Nom de la marque' })
    await u.type(screen.getByRole('searchbox', { name: 'Chercher une marque' }), 'cass')
    await waitFor(() => expect(screen.queryByText('2 couleurs · 1 règle active')).not.toBeInTheDocument())
    expect(appels('marques_chercher').at(-1)![1]).toEqual({ texte: 'cass' })
  })

  it('refuse un hex invalide, enregistre un hex valide', async () => {
    const u = userEvent.setup()
    render(<Marques onRetour={() => {}} />)
    const hex = await screen.findByRole('textbox', { name: 'Valeur de la couleur 1' })
    await u.clear(hex)
    await u.type(hex, 'vert')
    expect(await screen.findByRole('alert')).toHaveTextContent('n’est pas une couleur')
    expect(screen.getByRole('button', { name: 'Enregistrer' })).toBeDisabled()
    await u.clear(hex)
    await u.type(hex, '#ABCDEF')
    await u.click(screen.getByRole('button', { name: 'Enregistrer' }))
    await waitFor(() => expect(appels('marque_ecrire')).toHaveLength(1))
    const envoye = appels('marque_ecrire')[0][1] as { dossier: string; marque: Marque }
    expect(envoye.dossier).toBe('atelier-lumen')
    expect(envoye.marque.couleurs[0].hex).toBe('#abcdef')
  })

  it('montre l’erreur de validation renvoyée par le cœur', async () => {
    const u = userEvent.setup()
    const base = vi.mocked(invoke).getMockImplementation()!
    vi.mocked(invoke).mockImplementation(async (c: string, a?: unknown) => {
      if (c === 'marque_ecrire') throw 'trop de polices'
      return base(c, a as never)
    })
    render(<Marques onRetour={() => {}} />)
    const nom = await screen.findByRole('textbox', { name: 'Nom de la marque' })
    await u.type(nom, ' 2')
    await u.click(screen.getByRole('button', { name: 'Enregistrer' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('trop de polices')
  })

  it('un interrupteur de règle appelle regle_activer', async () => {
    const u = userEvent.setup()
    render(<Marques onRetour={() => {}} />)
    const inter = await screen.findByRole('switch', { name: /Pas de musique/ })
    expect(inter).toHaveAttribute('aria-checked', 'false')
    await u.click(inter)
    await waitFor(() => expect(inter).toHaveAttribute('aria-checked', 'true'))
    expect(appels('regle_activer')[0][1]).toEqual({ dossier: 'atelier-lumen', id: 'r2', active: true })
    await u.click(screen.getByRole('switch', { name: /Pas de dégradé/ }))
    expect(appels('regle_activer')[1][1]).toEqual({ dossier: 'atelier-lumen', id: 'r1', active: false })
  })

  it('ajoute une règle à la main (id suivant, origine manuelle)', async () => {
    const u = userEvent.setup()
    render(<Marques onRetour={() => {}} />)
    await u.type(await screen.findByRole('textbox', { name: 'Nouvelle règle' }), 'Jamais de rouge')
    await u.click(screen.getByRole('button', { name: 'Ajouter la règle' }))
    await waitFor(() => expect(appels('marque_ecrire')).toHaveLength(1))
    const m = (appels('marque_ecrire')[0][1] as { marque: Marque }).marque
    expect(m.regles[2]).toMatchObject({ id: 'r3', texte: 'Jamais de rouge', origine: { genre: 'manuelle' }, active: true })
  })

  it('nouvelle marque : création, import, lancement de l’agent, discussion affichée', async () => {
    const u = userEvent.setup()
    vi.mocked(open).mockResolvedValue(['/tmp/charte.pdf'])
    render(<Marques onRetour={() => {}} />)
    await screen.findByRole('textbox', { name: 'Nom de la marque' })
    await u.click(screen.getByRole('button', { name: '+ Nouvelle marque' }))
    const dialogue = await screen.findByRole('dialog')
    await u.type(within(dialogue).getByLabelText('Nom de la marque'), 'Nova')
    await u.click(within(dialogue).getByRole('button', { name: 'Choisir des fichiers' }))
    await u.type(within(dialogue).getByLabelText(/Adresse du site/), 'https://nova.fr')
    await u.click(within(dialogue).getByRole('button', { name: 'Créer la marque' }))
    await waitFor(() => expect(appels('marque_lancer_import')).toHaveLength(1))
    expect(appels('marque_creer')[0][1]).toEqual({ nom: 'Nova' })
    expect(appels('marque_importer')[0][1]).toEqual({ dossier: 'nova', fichiers: ['/tmp/charte.pdf'] })
    expect(appels('marque_lancer_import')[0][1]).toEqual({ dossier: 'nova', adresse: 'https://nova.fr' })
    expect(await screen.findByTestId('discussion')).toHaveTextContent('nova')
  })

  it('nouvelle marque sans fichier ni adresse : pas d’agent', async () => {
    const u = userEvent.setup()
    render(<Marques onRetour={() => {}} />)
    await screen.findByRole('textbox', { name: 'Nom de la marque' })
    await u.click(screen.getByRole('button', { name: '+ Nouvelle marque' }))
    await u.type(within(await screen.findByRole('dialog')).getByLabelText('Nom de la marque'), 'Nova')
    await u.click(screen.getByRole('button', { name: 'Créer la marque' }))
    await waitFor(() => expect(appels('marque_creer')).toHaveLength(1))
    expect(appels('marque_lancer_import')).toHaveLength(0)
  })

  it('ajouter des fichiers propose de relancer l’agent', async () => {
    const u = userEvent.setup()
    vi.mocked(open).mockResolvedValue(['/tmp/logo.svg'])
    vi.mocked(invoke).mockImplementation(async (c: string) => {
      if (c === 'marque_importer') return [{ genre: 'logo', chemin: 'logo.svg', famille: null }]
      if (c === 'marques_lister') return liste
      if (c === 'marque_lire') return fiche
      return []
    })
    render(<Marques onRetour={() => {}} />)
    await u.click(await screen.findByRole('button', { name: 'Ajouter des fichiers à la charte' }))
    await u.click(await screen.findByRole('button', { name: /Relancer l’agent/ }))
    await waitFor(() => expect(appels('marque_lancer_import')[0][1]).toEqual({ dossier: 'atelier-lumen' }))
  })

  it('relit la fiche à la fin d’un tour de l’agent', async () => {
    render(<Marques onRetour={() => {}} />)
    await screen.findByRole('textbox', { name: 'Nom de la marque' })
    await waitFor(() => expect(ecouteurs.has('agent:fin')).toBe(true))
    fiche = { ...fiche, nom: 'Lumen v2' }
    await act(async () => ecouteurs.get('agent:fin')!({ payload: { projet: 'marques/atelier-lumen', fin: 'termine' } }))
    await waitFor(() => expect(screen.getByRole('textbox', { name: 'Nom de la marque' })).toHaveValue('Lumen v2'))
  })

  it('le lien Projets revient en arrière', async () => {
    const u = userEvent.setup()
    const retour = vi.fn()
    render(<Marques onRetour={retour} />)
    await u.click(await screen.findByRole('link', { name: 'Projets' }))
    expect(retour).toHaveBeenCalled()
  })
})
