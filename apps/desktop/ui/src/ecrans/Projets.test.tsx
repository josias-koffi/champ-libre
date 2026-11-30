import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { Entree, Noeud, Resultat, ResumeTemplate } from '../types'
import Projets from './Projets'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }))

const dossier = (chemin: string, enfants: Noeud[] = []): Noeud => ({
  nom: chemin.split('/').pop()!,
  chemin_relatif: chemin,
  genre: 'dossier',
  enfants,
})
const projet = (chemin: string): Noeud => ({
  nom: chemin.split('/').pop()!,
  chemin_relatif: chemin,
  genre: 'projet',
  enfants: [],
})

function fixture(): Noeud {
  return dossier('', [
    dossier('Atelier Lumen', [projet('Atelier Lumen/Campagne printemps'), dossier('Atelier Lumen/Vidéos produit')]),
    dossier('Essais'),
    projet('Exemple'),
  ])
}

let racine: Noeud
let resultats: Resultat[] = []
let templates: ResumeTemplate[] = []
const ecouteurs = new Map<string, (ev: { payload: unknown }) => void>()
const echecs = new Map<string, string>()

function entree(chemin: string, genre: Entree['genre'], modifie_ms: number | null = null): Entree {
  return { nom: chemin.split('/').pop()!, chemin_relatif: chemin, genre, taille: null, modifie_ms }
}

function appels(commande: string) {
  return vi.mocked(invoke).mock.calls.filter(([c]) => c === commande)
}

async function emettre(nom: string, charge: unknown) {
  await act(async () => ecouteurs.get(nom)!({ payload: charge }))
}

beforeEach(() => {
  racine = fixture()
  resultats = []
  templates = []
  ecouteurs.clear()
  echecs.clear()
  vi.mocked(invoke).mockReset()
  vi.mocked(listen).mockReset()
  vi.mocked(listen).mockImplementation(async (nom, rappel) => {
    ecouteurs.set(nom, rappel as never)
    return () => ecouteurs.delete(nom)
  })
  vi.mocked(invoke).mockImplementation(async (commande: string, args?: unknown) => {
    const a = (args ?? {}) as Record<string, unknown>
    if (echecs.has(commande)) throw echecs.get(commande)
    switch (commande) {
      case 'agent_etat':
        return Promise.resolve({
          trouves: [{ genre: 'claude_code', executable: '/bin/claude', version: '2.1' }],
          choisi: 'claude_code',
          node: true,
          probleme: null,
        })
      case 'arbre_lire':
        return { racine }
      case 'dossier_lister':
        if (a.chemin === 'Atelier Lumen') {
          return [
            entree('Atelier Lumen/Campagne printemps', 'projet', Date.now() - 2 * 86_400_000),
            entree('Atelier Lumen/Vidéos produit', 'dossier'),
          ]
        }
        return []
      case 'projet_lire':
        return { nom: 'x', formats: ['16:9', '9:16'] }
      case 'chercher':
        return resultats
      case 'templates_lister':
        return templates
      case 'projet_depuis_template':
        return `${a.parent}/${a.nom}`
      case 'template_apercu_url':
        return 'http://127.0.0.1:1/jeton/templates/x/apercu.png'
      case 'dossier_creer':
        return `${a.parent}/${a.nom}`
      case 'element_renommer':
      case 'element_deplacer':
      case 'element_supprimer':
      case 'projet_creer':
        return String(a.chemin ?? `${a.parent}/${a.nom}`)
      case 'ouvrir_dans_gestionnaire':
        return null
    }
    throw new Error(`commande inconnue : ${commande}`)
  })
})

afterEach(() => {
  vi.useRealTimers()
})

const item = (nom: string) => screen.findByRole('treeitem', { name: nom })

describe('écran Projets', () => {
  it('a une navigation principale avec Projets en page courante', async () => {
    render(<Projets />)
    const nav = screen.getByRole('navigation', { name: 'Navigation principale' })
    const actif = within(nav).getByRole('link', { name: 'Projets' })
    expect(actif).toHaveAttribute('aria-current', 'page')
    for (const nom of ['Marques', 'Templates', 'Réglages']) {
      expect(within(nav).getByRole('link', { name: nom })).not.toHaveAttribute('aria-current')
    }
    expect(await within(nav).findByText('Agent : Claude Code')).toBeInTheDocument()
    await item('Essais')
  })

  it('a un champ de recherche libellé et les boutons de création', async () => {
    render(<Projets />)
    expect(screen.getByRole('combobox', { name: 'Chercher' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Nouveau dossier' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Nouveau projet' })).toBeInTheDocument()
    expect(screen.getByText('Documents / Champ Libre')).toBeInTheDocument()
    await item('Essais')
  })

  it('affiche les quatre points de départ, cliquables', async () => {
    render(<Projets />)
    const zone = screen.getByRole('region', { name: 'Commencer' })
    const boutons = within(zone).getAllByRole('button')
    expect(boutons).toHaveLength(4)
    for (const b of boutons) {
      expect(b).not.toHaveAttribute('aria-disabled')
      expect(b).not.toHaveTextContent('bientôt')
    }
    await item('Essais')
  })

  it.each([
    ['Partir d’une vidéo', 'video', 'Ma vidéo', 'Dépose ta vidéo avec + ou dis ce que tu veux en faire'],
    ['Partir d’une idée ou d’un texte', 'texte', 'Mon idée', 'Colle ton brief, ton article ou une phrase…'],
    ['Faire une campagne', 'campagne', 'Ma campagne', 'Décris ta campagne : le message, le public, les réseaux…'],
  ])('« %s » crée le projet avec le départ « %s » et l’ouvre avec son invite', async (titre, depart, nom, invite) => {
    const u = userEvent.setup()
    const ouvrir = vi.fn()
    render(<Projets onOuvrirProjet={ouvrir} />)
    await u.click(await item('Essais'))
    await u.click(within(screen.getByRole('region', { name: 'Commencer' })).getByRole('button', { name: new RegExp(titre) }))
    const boite = screen.getByRole('dialog', { name: 'Nouveau projet' })
    // Nom proposé, dossier courant.
    expect(within(boite).getByRole('textbox', { name: 'Nom du projet' })).toHaveValue(nom)
    await u.click(within(boite).getByRole('button', { name: 'Créer le projet' }))
    expect(invoke).toHaveBeenCalledWith('projet_creer', { parent: 'Essais', nom, depart })
    expect(ouvrir).toHaveBeenCalledWith(`Essais/${nom}`, invite)
  })

  it('« Nouveau projet » ne note aucun départ et n’impose aucune invite', async () => {
    const u = userEvent.setup()
    const ouvrir = vi.fn()
    render(<Projets onOuvrirProjet={ouvrir} />)
    await u.click(await item('Essais'))
    await u.click(screen.getByRole('button', { name: 'Nouveau projet' }))
    await u.type(screen.getByRole('textbox', { name: 'Nom du projet' }), 'Clip{Enter}')
    expect(invoke).toHaveBeenCalledWith('projet_creer', { parent: 'Essais', nom: 'Clip' })
    expect(ouvrir).toHaveBeenCalledWith('Essais/Clip')
  })

  it('« Partir d’un template » fait choisir le template, puis nomme le projet', async () => {
    const u = userEvent.setup()
    const ouvrir = vi.fn()
    templates = [
      { dossier: 'serie', nom: 'Série formation', description: 'Un épisode', formats: ['16:9'], a_un_apercu: false },
      { dossier: 'pub', nom: 'Pub courte', description: '', formats: ['9:16'], a_un_apercu: false },
    ]
    render(<Projets onOuvrirProjet={ouvrir} />)
    await u.click(await item('Essais'))
    await u.click(screen.getByRole('button', { name: /Partir d’un template/ }))
    const choix = await screen.findByRole('dialog', { name: 'Choisis un template' })
    await u.click(await within(choix).findByRole('button', { name: /Série formation/ }))
    const boite = screen.getByRole('dialog', { name: 'Nouveau projet depuis « Série formation »' })
    const champ = within(boite).getByRole('textbox', { name: 'Nom du projet' })
    await u.clear(champ)
    await u.type(champ, 'Épisode 2')
    await u.click(within(boite).getByRole('button', { name: 'Créer le projet' }))
    expect(invoke).toHaveBeenCalledWith('projet_depuis_template', { dossier: 'serie', parent: 'Essais', nom: 'Épisode 2' })
    expect(ouvrir).toHaveBeenCalledWith('Essais/Épisode 2', 'Donne le nouveau contenu : textes, images, vidéos…')
  })

  it('« Partir d’un template » sans template explique quoi faire', async () => {
    const u = userEvent.setup()
    templates = []
    render(<Projets />)
    await item('Essais')
    await u.click(screen.getByRole('button', { name: /Partir d’un template/ }))
    const choix = await screen.findByRole('dialog', { name: 'Choisis un template' })
    expect(await within(choix).findByText(/Tu n’as pas encore de template : enregistre un projet réussi comme template depuis son en-tête/)).toBeInTheDocument()
    expect(appels('projet_depuis_template')).toHaveLength(0)
  })

  it('le lien Templates de la barre ouvre l’écran Templates', async () => {
    const u = userEvent.setup()
    const ouvrir = vi.fn()
    render(<Projets onOuvrirTemplates={ouvrir} />)
    await u.click(screen.getByRole('link', { name: 'Templates' }))
    expect(ouvrir).toHaveBeenCalled()
    await item('Essais')
  })

  it('charge l’arbre réel au montage, sans attendre index:pret', async () => {
    render(<Projets />)
    const arbre = await screen.findByRole('tree')
    // L'arbre peut s'afficher avant ses entrées (machine de CI lente) : on attend la première.
    const lumen = await within(arbre).findByRole('treeitem', { name: 'Atelier Lumen' })
    expect(appels('arbre_lire')).toHaveLength(1)
    expect(lumen).toHaveAttribute('aria-expanded', 'false')
    expect(within(arbre).getByRole('treeitem', { name: 'Essais' })).toHaveAttribute('aria-expanded', 'false')
    expect(within(arbre).getByRole('treeitem', { name: 'Exemple' })).not.toHaveAttribute('aria-expanded')
    expect(within(arbre).queryByText('Campagne printemps')).not.toBeInTheDocument()
    expect(screen.getByText('synchro avec le disque')).toBeInTheDocument()
    expect(ecouteurs.has('arbre:change')).toBe(true)
  })

  it('déplie, sélectionne et montre le contenu du dossier', async () => {
    const u = userEvent.setup()
    render(<Projets />)
    const lumen = await item('Atelier Lumen')
    await u.click(lumen)
    expect(lumen).toHaveAttribute('aria-expanded', 'true')
    expect(lumen).toHaveAttribute('aria-selected', 'true')
    const arbre = screen.getByRole('tree')
    expect(within(arbre).getByRole('treeitem', { name: 'Campagne printemps' })).toBeInTheDocument()

    const contenu = screen.getByRole('region', { name: 'Contenu du dossier' })
    expect(within(contenu).getByRole('heading', { level: 1, name: 'Atelier Lumen' })).toBeInTheDocument()
    expect(within(contenu).getByText('1 projet · 1 dossier')).toBeInTheDocument()
    expect(await within(contenu).findByText('16:9 9:16 · il y a 2 j')).toBeInTheDocument()
    expect(appels('dossier_lister').at(-1)![1]).toEqual({ chemin: 'Atelier Lumen' })

    await u.click(within(lumen).getByText('Atelier Lumen').previousElementSibling!.previousElementSibling!)
    expect(lumen).toHaveAttribute('aria-expanded', 'false')
  })

  it('montre un dossier vide', async () => {
    const u = userEvent.setup()
    render(<Projets />)
    await u.click(await item('Essais'))
    expect(screen.getByText(/Ce dossier est vide/)).toBeInTheDocument()
  })

  it('crée un dossier : nom saisi en place, Entrée valide', async () => {
    const u = userEvent.setup()
    render(<Projets />)
    await u.click(await item('Atelier Lumen'))
    await u.click(screen.getByRole('button', { name: 'Nouveau dossier' }))
    const champ = screen.getByRole('textbox', { name: 'Nom du nouveau dossier' })
    expect(champ).toHaveValue('Nouveau dossier')
    expect(champ).toHaveFocus()
    await u.clear(champ)
    await u.type(champ, 'Rushes{Enter}')
    expect(invoke).toHaveBeenCalledWith('dossier_creer', { parent: 'Atelier Lumen', nom: 'Rushes' })
    await waitFor(() => expect(screen.queryByRole('textbox')).not.toBeInTheDocument())
  })

  it('Échap annule la création sans rien envoyer', async () => {
    const u = userEvent.setup()
    render(<Projets />)
    await item('Essais')
    await u.click(screen.getByRole('button', { name: 'Nouveau dossier' }))
    await u.keyboard('{Escape}')
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument()
    expect(appels('dossier_creer')).toHaveLength(0)
  })

  it('renomme en place avec F2', async () => {
    const u = userEvent.setup()
    render(<Projets />)
    await u.click(await item('Atelier Lumen'))
    await u.keyboard('{F2}')
    const champ = screen.getByRole('textbox', { name: 'Nouveau nom de « Atelier Lumen »' })
    await u.clear(champ)
    await u.type(champ, 'Lumen{Enter}')
    expect(invoke).toHaveBeenCalledWith('element_renommer', { chemin: 'Atelier Lumen', nouveauNom: 'Lumen' })
  })

  it('renomme par double-clic sur un dossier, Échap annule', async () => {
    const u = userEvent.setup()
    render(<Projets />)
    await u.dblClick(await item('Essais'))
    expect(screen.getByRole('textbox', { name: /Nouveau nom de « Essais »/ })).toBeInTheDocument()
    await u.keyboard('{Escape}')
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument()
    expect(appels('element_renommer')).toHaveLength(0)
  })

  it('supprime après confirmation dans l’app, jamais window.confirm', async () => {
    const u = userEvent.setup()
    const confirmer = vi.spyOn(window, 'confirm')
    render(<Projets />)
    await u.click(await item('Essais'))
    await u.click(screen.getByRole('button', { name: 'Supprimer' }))
    const boite = screen.getByRole('dialog')
    expect(boite).toHaveAttribute('aria-modal', 'true')
    expect(boite).toHaveTextContent('« Essais » ira dans la corbeille de l’ordinateur. Tu pourras l’y retrouver.')
    expect(screen.getByRole('button', { name: 'Annuler' })).toHaveFocus()

    await u.click(screen.getByRole('button', { name: 'Annuler' }))
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(appels('element_supprimer')).toHaveLength(0)

    await u.click(screen.getByRole('button', { name: 'Supprimer' }))
    await u.click(screen.getByRole('button', { name: 'Mettre à la corbeille' }))
    expect(invoke).toHaveBeenCalledWith('element_supprimer', { chemin: 'Essais' })
    expect(confirmer).not.toHaveBeenCalled()
  })

  it('Suppr ouvre la confirmation, Échap l’annule, le focus est piégé', async () => {
    const u = userEvent.setup()
    render(<Projets />)
    const essais = await item('Essais')
    await u.click(essais)
    await u.keyboard('{Delete}')
    const boite = screen.getByRole('dialog')
    await u.tab()
    expect(boite).toContainElement(document.activeElement as HTMLElement)
    await u.tab()
    await u.tab()
    expect(boite).toContainElement(document.activeElement as HTMLElement)
    await u.keyboard('{Escape}')
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(appels('element_supprimer')).toHaveLength(0)
  })

  it('affiche l’erreur d’une opération telle quelle, sans toucher à l’état', async () => {
    const u = userEvent.setup()
    echecs.set('element_supprimer', 'Impossible d’envoyer « Essais » à la corbeille.')
    render(<Projets />)
    await u.click(await item('Essais'))
    await u.click(screen.getByRole('button', { name: 'Supprimer' }))
    await u.click(screen.getByRole('button', { name: 'Mettre à la corbeille' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Impossible d’envoyer « Essais » à la corbeille.')
    expect(screen.getByRole('treeitem', { name: 'Essais' })).toBeInTheDocument()
  })

  it('arbre:change relit l’arbre et garde la sélection', async () => {
    const u = userEvent.setup()
    render(<Projets />)
    await u.click(await item('Atelier Lumen'))
    racine = dossier('', [...fixture().enfants, dossier('Nouveau depuis Finder')])
    await emettre('arbre:change', { type: 'cree', chemin: 'Nouveau depuis Finder' })
    await waitFor(() => expect(screen.getByRole('treeitem', { name: 'Nouveau depuis Finder' })).toBeInTheDocument())
    expect(appels('arbre_lire')).toHaveLength(2)
    expect(screen.getByRole('treeitem', { name: 'Atelier Lumen' })).toHaveAttribute('aria-selected', 'true')
    expect(screen.getByRole('heading', { level: 1, name: 'Atelier Lumen' })).toBeInTheDocument()
  })

  it('regroupe une rafale d’événements en une seule relecture', async () => {
    render(<Projets />)
    await item('Essais')
    await emettre('arbre:change', { type: 'rescanner' })
    await emettre('arbre:change', { type: 'rescanner' })
    await emettre('arbre:change', { type: 'rescanner' })
    await waitFor(() => expect(appels('arbre_lire')).toHaveLength(2))
    await new Promise((r) => setTimeout(r, 250))
    expect(appels('arbre_lire')).toHaveLength(2)
  })

  it('suit le renommage externe du dossier sélectionné et des dossiers dépliés', async () => {
    const u = userEvent.setup()
    render(<Projets />)
    await u.click(await item('Atelier Lumen'))
    racine = dossier('', [
      dossier('Lumen', [projet('Lumen/Campagne printemps'), dossier('Lumen/Vidéos produit')]),
      dossier('Essais'),
      projet('Exemple'),
    ])
    await emettre('arbre:change', { type: 'renomme', de: 'Atelier Lumen', vers: 'Lumen' })
    const renomme = await screen.findByRole('treeitem', { name: 'Lumen' })
    expect(renomme).toHaveAttribute('aria-selected', 'true')
    expect(renomme).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByRole('heading', { level: 1, name: 'Lumen' })).toBeInTheDocument()
    expect(screen.getByRole('treeitem', { name: 'Campagne printemps' })).toBeInTheDocument()
  })

  it('revient au dossier parent quand le dossier sélectionné disparaît', async () => {
    const u = userEvent.setup()
    render(<Projets />)
    await u.click(await item('Essais'))
    racine = dossier('', [fixture().enfants[0], projet('Exemple')])
    await emettre('arbre:change', { type: 'supprime', chemin: 'Essais' })
    await waitFor(() => expect(screen.queryByRole('treeitem', { name: 'Essais' })).not.toBeInTheDocument())
    expect(screen.getByRole('heading', { level: 1, name: 'Projets' })).toBeInTheDocument()
  })

  it('affiche index:erreur discrètement', async () => {
    render(<Projets />)
    await item('Essais')
    await emettre('index:erreur', 'index illisible')
    expect(screen.getByRole('status')).toHaveTextContent('Recherche indisponible : index illisible')
  })

  it('Ctrl+N ouvre la fenêtre Nouveau projet, crée puis ouvre le projet', async () => {
    const u = userEvent.setup()
    const ouvrir = vi.fn()
    render(<Projets onOuvrirProjet={ouvrir} />)
    await u.click(await item('Essais'))
    await u.keyboard('{Control>}n{/Control}')
    const boite = screen.getByRole('dialog', { name: 'Nouveau projet' })
    expect(within(boite).getByRole('textbox', { name: 'Nom du projet' })).toHaveFocus()
    await u.type(within(boite).getByRole('textbox'), 'Clip')
    await u.click(within(boite).getByRole('button', { name: 'Créer le projet' }))
    expect(invoke).toHaveBeenCalledWith('projet_creer', { parent: 'Essais', nom: 'Clip' })
    expect(ouvrir).toHaveBeenCalledWith('Essais/Clip')
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('Nouveau projet : une erreur reste dans la fenêtre', async () => {
    const u = userEvent.setup()
    echecs.set('projet_creer', 'Un projet porte déjà ce nom.')
    render(<Projets />)
    await item('Essais')
    await u.click(screen.getByRole('button', { name: 'Nouveau projet' }))
    await u.type(screen.getByRole('textbox', { name: 'Nom du projet' }), 'Clip{Enter}')
    expect(await screen.findByRole('alert')).toHaveTextContent('Un projet porte déjà ce nom.')
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })

  it('clavier dans l’arbre : flèches, droite déplie, gauche replie ou remonte, Entrée ouvre', async () => {
    const u = userEvent.setup()
    const ouvrir = vi.fn()
    render(<Projets onOuvrirProjet={ouvrir} />)
    const lumen = await item('Atelier Lumen')
    act(() => lumen.focus())
    await u.keyboard('{ArrowDown}')
    expect(screen.getByRole('treeitem', { name: 'Essais' })).toHaveFocus()
    await u.keyboard('{ArrowUp}')
    expect(lumen).toHaveFocus()

    await u.keyboard('{ArrowRight}')
    expect(lumen).toHaveAttribute('aria-expanded', 'true')
    await u.keyboard('{ArrowRight}')
    const campagne = screen.getByRole('treeitem', { name: 'Campagne printemps' })
    expect(campagne).toHaveFocus()
    await u.keyboard('{Enter}')
    expect(ouvrir).toHaveBeenCalledWith('Atelier Lumen/Campagne printemps')

    await u.keyboard('{ArrowLeft}')
    expect(lumen).toHaveFocus()
    await u.keyboard('{ArrowLeft}')
    expect(lumen).toHaveAttribute('aria-expanded', 'false')

    await u.keyboard('{Enter}')
    expect(lumen).toHaveAttribute('aria-selected', 'true')
    expect(screen.getByRole('heading', { level: 1, name: 'Atelier Lumen' })).toBeInTheDocument()
  })

  it('double-clic sur un projet de l’arbre l’ouvre', async () => {
    const u = userEvent.setup()
    const ouvrir = vi.fn()
    render(<Projets onOuvrirProjet={ouvrir} />)
    await u.dblClick(await item('Exemple'))
    expect(ouvrir).toHaveBeenCalledWith('Exemple')
  })

  it('ouvre le dossier dans le gestionnaire de fichiers', async () => {
    const u = userEvent.setup()
    render(<Projets />)
    await u.click(await item('Essais'))
    await u.click(screen.getByRole('button', { name: 'Ouvrir dans le gestionnaire de fichiers' }))
    expect(invoke).toHaveBeenCalledWith('ouvrir_dans_gestionnaire', { chemin: 'Essais' })
  })

  it('déplace par glisser-déposer et refuse de déposer sur soi-même', async () => {
    const u = userEvent.setup()
    render(<Projets />)
    await u.click(await item('Atelier Lumen'))
    const source = screen.getByRole('treeitem', { name: 'Vidéos produit' })
    const essais = screen.getByRole('treeitem', { name: 'Essais' })
    fireEvent.dragStart(source)
    expect(fireEvent.dragOver(essais)).toBe(false) // préventDefault : dépôt permis
    fireEvent.drop(essais)
    expect(invoke).toHaveBeenCalledWith('element_deplacer', {
      chemin: 'Atelier Lumen/Vidéos produit',
      nouveauParent: 'Essais',
    })

    vi.mocked(invoke).mockClear()
    const lumen = screen.getByRole('treeitem', { name: 'Atelier Lumen' })
    fireEvent.dragStart(lumen)
    expect(fireEvent.dragOver(lumen)).toBe(true) // refusé
    expect(fireEvent.dragOver(source)).toBe(true) // dessous aussi
    fireEvent.drop(lumen)
    expect(appels('element_deplacer')).toHaveLength(0)
  })
})

describe('recherche', () => {
  beforeEach(() => {
    resultats = [
      { chemin_relatif: 'Atelier Lumen/Campagne printemps', nom: 'Campagne printemps', marque: 'Lumen', extrait: 'la [lumière] du matin <img src=x>' },
      { chemin_relatif: 'Exemple', nom: 'Exemple', marque: null, extrait: 'un [lum]inaire' },
    ]
  })

  async function installer() {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    const u = userEvent.setup({ advanceTimers: vi.advanceTimersByTime })
    const ouvrir = vi.fn()
    render(<Projets onOuvrirProjet={ouvrir} />)
    await screen.findByRole('treeitem', { name: 'Essais' })
    return { u, ouvrir, champ: screen.getByRole('combobox', { name: 'Chercher' }) }
  }

  it('attend l’anti-rebond, rend le <mark> sans HTML, Entrée ouvre', async () => {
    const { u, ouvrir, champ } = await installer()
    await u.type(champ, 'lum')
    expect(appels('chercher')).toHaveLength(0)
    await act(() => vi.advanceTimersByTimeAsync(220))
    expect(appels('chercher')).toHaveLength(1)
    expect(appels('chercher')[0][1]).toEqual({ texte: 'lum', limite: 8 })

    const liste = await screen.findByRole('listbox')
    const options = within(liste).getAllByRole('option')
    expect(options).toHaveLength(2)
    expect(options[0]).toHaveAttribute('aria-selected', 'true')
    expect(options[0].querySelector('mark')).toHaveTextContent('lumière')
    // Le HTML de l'extrait reste du texte : aucune balise n'est créée.
    expect(options[0].querySelector('img')).toBeNull()
    expect(options[0]).toHaveTextContent('<img src=x>')

    await u.keyboard('{Enter}')
    expect(ouvrir).toHaveBeenCalledWith('Atelier Lumen/Campagne printemps')
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument()
  })

  it('flèches pour naviguer, Échap ferme', async () => {
    const { u, ouvrir, champ } = await installer()
    await u.type(champ, 'lum')
    await act(() => vi.advanceTimersByTimeAsync(220))
    await screen.findByRole('listbox')
    await u.keyboard('{ArrowDown}')
    expect(screen.getAllByRole('option')[1]).toHaveAttribute('aria-selected', 'true')
    expect(champ).toHaveAttribute('aria-activedescendant', screen.getAllByRole('option')[1].id)
    await u.keyboard('{Enter}')
    expect(ouvrir).toHaveBeenCalledWith('Exemple')

    await u.type(champ, 'lum')
    await act(() => vi.advanceTimersByTimeAsync(220))
    await screen.findByRole('listbox')
    await u.keyboard('{Escape}')
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument()
  })

  it('saisie vide : rien n’est cherché ni affiché', async () => {
    const { u, champ } = await installer()
    await u.type(champ, '   ')
    await act(() => vi.advanceTimersByTimeAsync(400))
    expect(appels('chercher')).toHaveLength(0)
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument()
  })
})
