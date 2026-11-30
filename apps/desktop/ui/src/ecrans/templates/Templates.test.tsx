import { beforeEach, describe, expect, it, vi } from 'vitest'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import type { ResumeTemplate, Template } from '../../types'
import Templates from './Templates'
import { EnregistrerTemplate } from './EnregistrerTemplate'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

const SERIE: ResumeTemplate = {
  dossier: 'serie',
  nom: 'Série formation',
  description: 'Un épisode de la série',
  formats: ['16:9', '9:16'],
  a_un_apercu: true,
}
const PUB: ResumeTemplate = { dossier: 'pub', nom: 'Pub courte', description: 'Dix secondes', formats: ['9:16'], a_un_apercu: false }

const FICHE: Template = {
  version: 1,
  nom: 'Série formation',
  description: 'Un épisode de la série',
  formats: ['16:9', '9:16'],
  emplacements: [{ id: 'titre', genre: 'texte', description: 'Titre de l’épisode', ou: 'scenes/index.html, #titre' }],
  notes: 'Garder le titre court.',
}

let liste: ResumeTemplate[]
let echecs: Map<string, string>

function appels(commande: string) {
  return vi.mocked(invoke).mock.calls.filter(([c]) => c === commande)
}

beforeEach(() => {
  liste = [SERIE, PUB]
  echecs = new Map()
  vi.mocked(invoke).mockReset()
  vi.mocked(invoke).mockImplementation(async (commande: string, args?: unknown) => {
    const a = (args ?? {}) as Record<string, unknown>
    if (echecs.has(commande)) throw echecs.get(commande)
    switch (commande) {
      case 'templates_lister':
        return liste
      case 'template_lire':
        return { ...FICHE, nom: liste.find((t) => t.dossier === a.dossier)?.nom ?? FICHE.nom }
      case 'template_apercu_url':
        return `http://127.0.0.1:4000/jeton/templates/${String(a.dossier)}/apercu.png?v=1`
      case 'templates_chercher':
        return String(a.texte).includes('dix') ? [{ dossier: 'templates/pub', nom: 'Pub courte', extrait: '[dix] secondes' }] : []
      case 'template_ecrire':
        liste = liste.map((t) => (t.dossier === a.dossier ? { ...t, nom: (a.template as Template).nom } : t))
        return null
      case 'template_supprimer':
        liste = liste.filter((t) => t.dossier !== a.dossier)
        return null
      case 'projet_depuis_template':
        return String(a.nom)
      case 'template_ouvrir_dossier':
      case 'template_enregistrer':
        return commande === 'template_enregistrer' ? 'ma-serie' : null
    }
    throw new Error(`commande inconnue : ${commande}`)
  })
})

describe('écran Templates', () => {
  it('liste les templates en vignettes, avec aperçu si le template en a un', async () => {
    render(<Templates dossierTravail="/home/a/Champ Libre" onRetour={vi.fn()} />)
    const grille = await screen.findByRole('list', { name: 'Templates' })
    const vignettes = within(grille).getAllByRole('button')
    expect(vignettes.map((v) => v.getAttribute('aria-label'))).toEqual(['Série formation', 'Pub courte'])
    expect(await within(vignettes[0]).findByRole('img', { name: 'Aperçu de Série formation' })).toHaveAttribute(
      'src',
      'http://127.0.0.1:4000/jeton/templates/serie/apercu.png?v=1',
    )
    // Sans aperçu : un cadre neutre, pas d'image et pas de demande d'URL.
    expect(within(vignettes[1]).queryByRole('img')).not.toBeInTheDocument()
    expect(appels('template_apercu_url')).toHaveLength(1)
    expect(within(vignettes[1]).getByText('Dix secondes')).toBeInTheDocument()
    expect(within(vignettes[0]).getByText('16:9 · 9:16')).toBeInTheDocument()
  })

  it('a la barre de navigation avec Templates actif', async () => {
    const retour = vi.fn()
    const marques = vi.fn()
    const u = userEvent.setup()
    render(<Templates onRetour={retour} onOuvrirMarques={marques} />)
    const nav = screen.getByRole('navigation', { name: 'Navigation principale' })
    expect(within(nav).getByRole('link', { name: 'Templates' })).toHaveAttribute('aria-current', 'page')
    await u.click(within(nav).getByRole('link', { name: 'Projets' }))
    await u.click(within(nav).getByRole('link', { name: 'Marques' }))
    expect(retour).toHaveBeenCalled()
    expect(marques).toHaveBeenCalled()
    await screen.findByRole('list', { name: 'Templates' })
  })

  it('sans template, dit comment en avoir un', async () => {
    liste = []
    render(<Templates onRetour={vi.fn()} />)
    expect(await screen.findByText(/Tu n’as pas encore de template : enregistre un projet réussi comme template depuis son en-tête/)).toBeInTheDocument()
  })

  it('cherche par texte', async () => {
    const u = userEvent.setup()
    render(<Templates onRetour={vi.fn()} />)
    await screen.findByRole('list', { name: 'Templates' })
    await u.type(screen.getByRole('searchbox', { name: 'Chercher un template' }), 'dix')
    await waitFor(() => expect(screen.getAllByRole('button', { name: /Série formation|Pub courte/ })).toHaveLength(1))
    expect(screen.getByRole('button', { name: 'Pub courte' })).toBeInTheDocument()
    expect(invoke).toHaveBeenCalledWith('templates_chercher', { texte: 'dix' })
    await u.clear(screen.getByRole('searchbox'))
    await waitFor(() => expect(screen.getByRole('button', { name: 'Série formation' })).toBeInTheDocument())
  })

  it('montre le détail : description, formats, emplacements, notes, chemin ; ouvre le dossier', async () => {
    const u = userEvent.setup()
    render(<Templates dossierTravail="/home/a/Champ Libre" onRetour={vi.fn()} />)
    await u.click(await screen.findByRole('button', { name: 'Série formation' }))
    const detail = await screen.findByRole('complementary', { name: 'Détail du template' })
    expect(await within(detail).findByRole('textbox', { name: 'Nom' })).toHaveValue('Série formation')
    expect(within(detail).getByRole('textbox', { name: 'Description' })).toHaveValue('Un épisode de la série')
    expect(within(detail).getByRole('textbox', { name: 'Notes' })).toHaveValue('Garder le titre court.')
    expect(within(detail).getByText('Formats : 16:9 · 9:16')).toBeInTheDocument()
    expect(within(detail).getByText('Titre de l’épisode')).toBeInTheDocument()
    expect(within(detail).getByText('/home/a/Champ Libre/templates/serie')).toBeInTheDocument()
    await u.click(within(detail).getByRole('button', { name: 'Ouvrir le dossier' }))
    expect(invoke).toHaveBeenCalledWith('template_ouvrir_dossier', { dossier: 'serie' })
  })

  it('modifie le nom, la description et les notes', async () => {
    const u = userEvent.setup()
    render(<Templates onRetour={vi.fn()} />)
    await u.click(await screen.findByRole('button', { name: 'Série formation' }))
    const detail = await screen.findByRole('complementary', { name: 'Détail du template' })
    const enregistrer = within(detail).getByRole('button', { name: 'Enregistrer les modifications' })
    const nom = await within(detail).findByRole('textbox', { name: 'Nom' })
    expect(enregistrer).toBeDisabled()
    await u.clear(nom)
    await u.type(nom, 'Série 2')
    const notes = within(detail).getByRole('textbox', { name: 'Notes' })
    await u.clear(notes)
    expect(enregistrer).toBeEnabled()
    await u.click(enregistrer)
    expect(invoke).toHaveBeenCalledWith('template_ecrire', {
      dossier: 'serie',
      template: { ...FICHE, nom: 'Série 2', notes: undefined },
    })
    expect(await within(detail).findByText('Modifications enregistrées.')).toBeInTheDocument()
    // La liste est relue : la vignette porte le nouveau nom.
    expect(await screen.findByRole('button', { name: 'Série 2' })).toBeInTheDocument()
  })

  it('crée un projet depuis le template choisi et l’ouvre avec l’invite', async () => {
    const u = userEvent.setup()
    const ouvrir = vi.fn()
    render(<Templates onRetour={vi.fn()} onOuvrirProjet={ouvrir} />)
    await u.click(await screen.findByRole('button', { name: 'Pub courte' }))
    await u.click(await screen.findByRole('button', { name: 'Nouveau projet depuis ce template' }))
    const boite = await screen.findByRole('dialog', { name: 'Nouveau projet depuis « Pub courte »' })
    const champ = within(boite).getByRole('textbox', { name: 'Nom du projet' })
    await u.clear(champ)
    await u.type(champ, 'Pub de printemps')
    await u.click(within(boite).getByRole('button', { name: 'Créer le projet' }))
    expect(invoke).toHaveBeenCalledWith('projet_depuis_template', { dossier: 'pub', parent: '', nom: 'Pub de printemps' })
    expect(ouvrir).toHaveBeenCalledWith('Pub de printemps', 'Donne le nouveau contenu : textes, images, vidéos…')
  })

  it('supprime après une confirmation dans l’app', async () => {
    const u = userEvent.setup()
    render(<Templates onRetour={vi.fn()} />)
    await u.click(await screen.findByRole('button', { name: 'Pub courte' }))
    await u.click(await screen.findByRole('button', { name: 'Supprimer' }))
    const boite = screen.getByRole('dialog', { name: 'Supprimer « Pub courte » ?' })
    expect(appels('template_supprimer')).toHaveLength(0)
    // Annuler ne supprime rien.
    await u.click(within(boite).getByRole('button', { name: 'Annuler' }))
    expect(appels('template_supprimer')).toHaveLength(0)
    await u.click(screen.getByRole('button', { name: 'Supprimer' }))
    await u.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Mettre à la corbeille' }))
    expect(invoke).toHaveBeenCalledWith('template_supprimer', { dossier: 'pub' })
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Pub courte' })).not.toBeInTheDocument())
    expect(screen.queryByRole('complementary', { name: 'Détail du template' })).not.toBeInTheDocument()
  })
})

describe('Enregistrer comme template', () => {
  it('enregistre le projet avec nom, description et notes, emplacements vides', async () => {
    const u = userEvent.setup()
    const templates = vi.fn()
    render(<EnregistrerTemplate projet="Pub/Clip" nomProjet="Clip" onFermer={vi.fn()} onOuvrirTemplates={templates} />)
    const boite = screen.getByRole('dialog', { name: 'Enregistrer comme template' })
    expect(within(boite).getByText(/l’agent peut les décrire pour toi, demande-lui/)).toBeInTheDocument()
    const nom = within(boite).getByRole('textbox', { name: 'Nom du template' })
    expect(nom).toHaveValue('Clip')
    await u.clear(nom)
    await u.type(nom, 'Clip modèle')
    await u.type(within(boite).getByRole('textbox', { name: 'Description' }), 'Un clip court')
    await u.type(within(boite).getByRole('textbox', { name: /Notes/ }), 'Garder le rythme')
    await u.click(within(boite).getByRole('button', { name: 'Enregistrer le template' }))
    expect(invoke).toHaveBeenCalledWith('template_enregistrer', {
      projet: 'Pub/Clip',
      nom: 'Clip modèle',
      description: 'Un clip court',
      emplacements: [],
      notes: 'Garder le rythme',
      apercu: null,
    })
    const succes = await screen.findByRole('dialog', { name: 'Template enregistré' })
    expect(within(succes).getByRole('status')).toHaveTextContent('« Clip modèle » est enregistré dans tes templates.')
    await u.click(within(succes).getByRole('button', { name: 'Voir mes templates' }))
    expect(templates).toHaveBeenCalled()
  })

  it('garde la boîte ouverte avec l’erreur si l’enregistrement échoue', async () => {
    const u = userEvent.setup()
    echecs.set('template_enregistrer', 'Un template porte déjà ce nom.')
    render(<EnregistrerTemplate projet="Clip" nomProjet="Clip" onFermer={vi.fn()} />)
    await u.click(screen.getByRole('button', { name: 'Enregistrer le template' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Un template porte déjà ce nom.')
    expect(screen.getByRole('dialog', { name: 'Enregistrer comme template' })).toBeInTheDocument()
  })
})
