import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import App from './App'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }))
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    minimize: vi.fn(async () => {}),
    toggleMaximize: vi.fn(async () => {}),
    close: vi.fn(async () => {}),
    isMaximized: vi.fn(async () => false),
    onResized: vi.fn(async () => () => {}),
  }),
}))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }))

const RACINE = {
  nom: 'Champ Libre',
  chemin_relatif: '',
  genre: 'dossier',
  enfants: [
    {
      nom: 'Pub',
      chemin_relatif: 'Pub',
      genre: 'dossier',
      enfants: [{ nom: 'Clip', chemin_relatif: 'Pub/Clip', genre: 'projet', enfants: [] }],
    },
  ],
}

let affichageSim = 'plein_fond'
let projetEnErreur = false

const PROPOSE = '/home/a/Documents/Champ Libre'

function simuler(
  actuel: string | null,
  choisir?: (chemin: string) => Promise<string>,
  extra: { propose?: string; avertissement?: string; onboardingFait?: boolean } = {},
) {
  const { onboardingFait = true, ...dossierExtra } = extra
  vi.mocked(invoke).mockImplementation(async (commande: string, args?: unknown) => {
    if (commande === 'version') return '0.1.0'
    if (commande === 'dossier_travail_lire') return { actuel, propose: PROPOSE, avertissement: null, ...dossierExtra }
    if (commande === 'onboarding_etat') return onboardingFait
    if (commande === 'dossier_travail_choisir') {
      const { chemin } = args as { chemin: string }
      return choisir ? choisir(chemin) : chemin
    }
    if (commande === 'arbre_lire') return { racine: RACINE }
    if (commande === 'dossier_lister') return []
    if (commande === 'projet_lire') {
      if (projetEnErreur) throw 'Projet illisible.'
      return { nom: 'Clip', formats: ['16:9'] }
    }
    if (commande === 'marques_lister') return []
    if (commande === 'templates_lister') return []
    if (commande === 'projet_creer') return 'Pub/Ma vidéo'
    if (commande === 'discussion_lire') return []
    if (commande === 'agent_statut') return { tour_en_cours: false, session_ouverte: false, cartes: [] }
    if (commande === 'fournisseurs_lister') return { usages: [], avertissements: [], coffre_indisponible: null, dossier_fichiers: null }
    if (commande === 'budget_lire') return { depense_mois: 0, plafond_mensuel: null, plafond_suggere: 30_000_000, projet: null }
    if (commande === 'generation_etat') return { pret: true, en_preparation: false }
    if (commande === 'reglages_affichage_lire') return affichageSim
    throw new Error(`commande inconnue : ${commande}`)
  })
}

describe('App', () => {
  it('Templates : s’ouvre depuis Projets, Marques et Réglages, et revient', async () => {
    const u = userEvent.setup()
    simuler('/home/a/Documents/Champ Libre')
    render(<App />)
    await u.click(await screen.findByRole('link', { name: 'Templates' }))
    expect(await screen.findByText(/Tu n’as pas encore de template/)).toBeInTheDocument()
    await u.click(screen.getByRole('link', { name: 'Marques' }))
    await u.click(await screen.findByRole('link', { name: 'Templates' }))
    expect(await screen.findByRole('heading', { name: 'Templates' })).toBeInTheDocument()
    await u.click(screen.getByRole('link', { name: 'Réglages' }))
    await u.click(await screen.findByRole('link', { name: 'Templates' }))
    expect(await screen.findByRole('heading', { name: 'Templates' })).toBeInTheDocument()
    await u.click(screen.getByRole('link', { name: 'Projets' }))
    expect(await screen.findByRole('button', { name: 'Nouveau projet' })).toBeInTheDocument()
  })

  it('un point de départ crée le projet, l’ouvre et suggère quoi dire', async () => {
    const u = userEvent.setup()
    simuler('/home/a/Documents/Champ Libre')
    render(<App />)
    await u.click(await screen.findByRole('button', { name: /Partir d’une vidéo/ }))
    await u.click(screen.getByRole('button', { name: 'Créer le projet' }))
    expect(invoke).toHaveBeenCalledWith('projet_creer', { parent: '', nom: 'Ma vidéo', depart: 'video' })
    expect(await screen.findByPlaceholderText('Dépose ta vidéo avec + ou dis ce que tu veux en faire')).toBeInTheDocument()
  })

  it('Marques : ouvre l’écran depuis Projets et revient', async () => {
    const u = userEvent.setup()
    simuler('/home/a/Documents/Champ Libre')
    render(<App />)
    await u.click(await screen.findByRole('link', { name: 'Marques' }))
    expect(await screen.findByText('Pas encore de marque.')).toBeInTheDocument()
    await u.click(screen.getByRole('link', { name: 'Projets' }))
    expect(await screen.findByRole('button', { name: 'Nouveau projet' })).toBeInTheDocument()
  })

  it('Réglages : s’ouvre depuis Projets et depuis Marques, et revient', async () => {
    const u = userEvent.setup()
    simuler('/home/a/Documents/Champ Libre')
    render(<App />)
    await u.click(await screen.findByRole('link', { name: 'Réglages' }))
    expect(await screen.findByRole('heading', { level: 1, name: 'Fournisseurs et clés' })).toBeInTheDocument()
    await u.click(screen.getByRole('link', { name: 'Marques' }))
    expect(await screen.findByText('Pas encore de marque.')).toBeInTheDocument()
    await u.click(screen.getByRole('link', { name: 'Réglages' }))
    expect(await screen.findByRole('heading', { level: 1, name: 'Fournisseurs et clés' })).toBeInTheDocument()
    await u.click(screen.getByRole('link', { name: 'Projets' }))
    expect(await screen.findByRole('button', { name: 'Nouveau projet' })).toBeInTheDocument()
  })

  beforeEach(() => {
    vi.mocked(invoke).mockReset()
    vi.mocked(open).mockReset()
    affichageSim = 'plein_fond'
    projetEnErreur = false
  })

  it('dossier déjà réglé : va directement à Projets', async () => {
    simuler('/home/a/Documents/Champ Libre')
    render(<App />)
    expect(await screen.findByRole('navigation', { name: 'Navigation principale' })).toBeInTheDocument()
    expect(await screen.findByText('v0.1.0')).toBeInTheDocument()
    expect(screen.getByText('Documents / Champ Libre')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Commencer/ })).not.toBeInTheDocument()
  })

  it('premier lancement : affiche la bienvenue et le dossier proposé', async () => {
    simuler(null)
    render(<App />)
    expect(await screen.findByRole('heading', { level: 1, name: 'Champ libre.' })).toBeInTheDocument()
    expect(screen.getByText(PROPOSE)).toBeInTheDocument()
    expect(screen.getByText(/Pas de compte à créer/)).toBeInTheDocument()
    expect(screen.queryByRole('navigation')).not.toBeInTheDocument()
  })

  it('changer ouvre le sélecteur et met à jour le chemin', async () => {
    const u = userEvent.setup()
    simuler(null)
    vi.mocked(open).mockResolvedValue('/mnt/disque/Videos')
    render(<App />)
    await u.click(await screen.findByRole('button', { name: 'changer' }))
    expect(open).toHaveBeenCalledWith(expect.objectContaining({ directory: true }))
    expect(await screen.findByText('/mnt/disque/Videos')).toBeInTheDocument()
    expect(screen.queryByText(PROPOSE)).not.toBeInTheDocument()
  })

  it('annuler le sélecteur garde le chemin', async () => {
    const u = userEvent.setup()
    simuler(null)
    vi.mocked(open).mockResolvedValue(null)
    render(<App />)
    await u.click(await screen.findByRole('button', { name: 'changer' }))
    expect(screen.getByText(PROPOSE)).toBeInTheDocument()
  })

  it('Commencer retient le dossier choisi et ouvre Projets', async () => {
    const u = userEvent.setup()
    simuler(null)
    vi.mocked(open).mockResolvedValue('/mnt/disque/Videos')
    render(<App />)
    await u.click(await screen.findByRole('button', { name: 'changer' }))
    await u.click(screen.getByRole('button', { name: /Commencer/ }))
    expect(invoke).toHaveBeenCalledWith('dossier_travail_choisir', { chemin: '/mnt/disque/Videos' })
    expect(await screen.findByRole('navigation', { name: 'Navigation principale' })).toBeInTheDocument()
    expect(screen.getByText('disque / Videos')).toBeInTheDocument()
  })

  it('une erreur s’affiche sous le bouton et on reste sur la bienvenue', async () => {
    const u = userEvent.setup()
    simuler(null, async () => {
      throw 'impossible d’écrire dans ce dossier'
    })
    render(<App />)
    await u.click(await screen.findByRole('button', { name: /Commencer/ }))
    expect(await screen.findByRole('alert')).toHaveTextContent('impossible d’écrire dans ce dossier')
    expect(screen.getByRole('heading', { level: 1, name: 'Champ libre.' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Commencer/ })).toBeEnabled()
  })

  it('réglages illisibles : la bienvenue montre l’avertissement', async () => {
    simuler(null, undefined, { avertissement: 'Tes réglages n’ont pas pu être lus (erreur ligne 3).' })
    render(<App />)
    expect(await screen.findByRole('status')).toHaveTextContent('Tes réglages n’ont pas pu être lus')
    expect(screen.getByRole('button', { name: /Commencer/ })).toBeEnabled()
  })

  it('dossier disparu : bienvenue avec l’ancien chemin et l’avertissement', async () => {
    simuler(null, undefined, { propose: '/ancien/Champ Libre', avertissement: 'Le dossier « /ancien/Champ Libre » est introuvable.' })
    render(<App />)
    expect(await screen.findByRole('status')).toHaveTextContent('introuvable')
    expect(screen.getByText('/ancien/Champ Libre')).toBeInTheDocument()
    expect(screen.queryByRole('navigation')).not.toBeInTheDocument()
  })

  it('ouvrir un projet affiche l’écran Projet ; le fil d’Ariane ramène à Projets avec la sélection', async () => {
    const u = userEvent.setup()
    simuler('/home/a/Documents/Champ Libre')
    render(<App />)
    await u.click(await screen.findByRole('treeitem', { name: 'Pub' }))
    await u.dblClick(screen.getByRole('treeitem', { name: 'Clip' }))
    expect(await screen.findByRole('heading', { level: 1, name: 'Clip' })).toBeInTheDocument()
    expect(screen.queryByRole('navigation', { name: 'Navigation principale' })).not.toBeInTheDocument()

    const ariane = screen.getByRole('navigation', { name: "Fil d'Ariane" })
    await u.click(within(ariane).getByRole('button', { name: 'Pub' }))
    expect(await screen.findByRole('heading', { level: 1, name: 'Pub' })).toBeInTheDocument()
    expect(screen.getByRole('treeitem', { name: 'Pub' })).toHaveAttribute('aria-selected', 'true')
    expect(screen.getByRole('treeitem', { name: 'Clip' })).toBeInTheDocument()
  })

  it('un projet ouvert qui disparaît du disque ramène à Projets avec un message', async () => {
    const u = userEvent.setup()
    const { listen } = await import('@tauri-apps/api/event')
    let emettre: ((e: { payload: unknown }) => void) | null = null
    vi.mocked(listen).mockImplementation(async (nom, rappel) => {
      if (nom === 'arbre:change') emettre = rappel as (e: { payload: unknown }) => void
      return () => {}
    })
    simuler('/home/a/Documents/Champ Libre')
    render(<App />)
    await u.click(await screen.findByRole('treeitem', { name: 'Pub' }))
    await u.dblClick(screen.getByRole('treeitem', { name: 'Clip' }))
    await screen.findByRole('heading', { level: 1, name: 'Clip' })

    await act(async () => emettre?.({ payload: { type: 'supprime', chemin: 'Pub/Clip' } }))
    expect(await screen.findByRole('navigation', { name: 'Navigation principale' })).toBeInTheDocument()
    expect(screen.getByText(/a été supprimé/)).toBeInTheDocument()
    await u.click(screen.getByRole('button', { name: 'Fermer le message' }))
    expect(screen.queryByText(/a été supprimé/)).not.toBeInTheDocument()
  })

  describe('bande de fenêtre', () => {
    const bande = () => screen.getAllByRole('group', { name: 'Fenêtre' })

    async function ouvrirProjet() {
      const u = userEvent.setup()
      simuler('/home/a/Documents/Champ Libre')
      render(<App />)
      await u.click(await screen.findByRole('treeitem', { name: 'Pub' }))
      await u.dblClick(screen.getByRole('treeitem', { name: 'Clip' }))
      return u
    }

    it('chargement : la bande est déjà là, une seule fois', () => {
      vi.mocked(invoke).mockImplementation(() => new Promise(() => {}))
      const { container } = render(<App />)
      expect(bande()).toHaveLength(1)
      expect(container.querySelector('[data-tauri-drag-region]')).toBeInTheDocument()
    })

    it('Bienvenue et Projets', async () => {
      simuler(null)
      const { unmount } = render(<App />)
      await screen.findByRole('heading', { level: 1, name: 'Champ libre.' })
      expect(bande()).toHaveLength(1)
      unmount()

      simuler('/home/a/Documents/Champ Libre')
      render(<App />)
      await screen.findByRole('navigation', { name: 'Navigation principale' })
      expect(bande()).toHaveLength(1)
    })

    it('Projet : plein fond, côte à côte, plein champ', async () => {
      const u = await ouvrirProjet()
      await screen.findByTestId('image-fond')
      expect(bande()).toHaveLength(1)
      await u.click(screen.getByRole('button', { name: 'Plein champ' }))
      expect(bande()).toHaveLength(1)
      await u.keyboard('{Escape}')
      await u.click(screen.getByRole('radio', { name: 'Côte à côte' }))
      expect(await screen.findByTestId('zone-image')).toBeInTheDocument()
      expect(bande()).toHaveLength(1)
      await u.click(screen.getByRole('button', { name: 'Plein champ' }))
      expect(bande()).toHaveLength(1)
    })

    it('Projet en erreur', async () => {
      projetEnErreur = true
      await ouvrirProjet()
      await screen.findByRole('button', { name: 'Retour aux projets' })
      expect(bande()).toHaveLength(1)
    })
  })
})
