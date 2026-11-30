import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { AffichageProjet, Entree, Evenement, InfoApercu, Projet as DonneesProjet, Version } from '../types'
import { Projet } from './Projet'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }))

const CHEMIN = 'Clients/Nova/Formation'

const PROJET: DonneesProjet = {
  version: 1,
  nom: 'Formation onboarding',
  formats: ['16:9', '9:16', '4:5'],
  autonomie: 'propose_et_attends',
  fournisseurs_preferes: {},
}

const entree = (nom: string, genre: Entree['genre'], dossier = CHEMIN, taille: number | null = null): Entree => ({
  nom,
  chemin_relatif: `${dossier}/${nom}`,
  genre,
  taille,
  modifie_ms: Date.now() - 5 * 60_000,
})

let contenus: Record<string, Entree[]>
let projetLu: () => Promise<DonneesProjet>
let emettre: (e: Evenement) => void
let desabonner: ReturnType<typeof vi.fn>
let affichageEnregistre: AffichageProjet
let ecouteurs: Record<string, ((payload: unknown) => void)[]>
let infoApercu: InfoApercu
let versions: Version[]

const HOTE = 'http://127.0.0.1:4000/jeton/lecteur/champ-hote.html'
const COMPOSITION_169 = 'http://127.0.0.1:4000/jeton/p-0123456789/scenes/16x9/index.html'


function props(over: Partial<React.ComponentProps<typeof Projet>> = {}) {
  return {
    chemin: CHEMIN,
    dossierTravail: '/home/a/Documents/Champ Libre',
    onRetour: vi.fn(),
    onCheminChange: vi.fn(),
    onDisparu: vi.fn(),
    ...over,
  }
}

beforeEach(() => {
  contenus = {
    [CHEMIN]: [entree('rushes', 'dossier'), entree('plan.txt', 'fichier', CHEMIN, 2048), entree('film.mp4', 'fichier', CHEMIN, 5 * 1024 * 1024)],
    [`${CHEMIN}/rushes`]: [entree('a.mov', 'fichier', `${CHEMIN}/rushes`, 1000)],
  }
  projetLu = async () => PROJET
  affichageEnregistre = 'plein_fond'
  desabonner = vi.fn()
  ecouteurs = {}
  versions = []
  infoApercu = {
    pret: true,
    lecteur_js: 'http://127.0.0.1:4000/jeton/lecteur/hyperframes-player.global.js',
    hote: HOTE,
    compositions: [
      { format: '16:9', url: COMPOSITION_169, declare: true },
      { format: '9:16', url: null, declare: true },
      { format: '4:5', url: null, declare: true },
    ],
  }
  vi.mocked(invoke).mockReset()
  vi.mocked(invoke).mockImplementation(async (commande: string, args?: unknown) => {
    const a = (args ?? {}) as { chemin?: string }
    if (commande === 'projet_lire') return projetLu()
    if (commande === 'dossier_lister') {
      const liste = contenus[a.chemin ?? '']
      if (!liste) throw new Error('Dossier introuvable.')
      return liste
    }
    if (commande === 'ouvrir_dans_gestionnaire') return null
    if (commande === 'discussion_lire') return []
    if (commande === 'agent_statut') return { tour_en_cours: false, session_ouverte: false, cartes: [] }
    if (commande === 'agent_etat') return { trouves: [{ genre: 'claude_code', executable: '/usr/bin/claude', version: null }], choisi: 'claude_code', node: true, probleme: null }
    if (commande === 'marques_lister') return []
    if (commande === 'template_enregistrer') return 'formation-onboarding'
    if (commande === 'projet_autonomie_ecrire' || commande === 'projet_formats_ecrire') return null
    if (commande === 'reglages_affichage_lire') return affichageEnregistre
    if (commande === 'apercu_ouvrir') return infoApercu
    if (commande === 'apercu_fermer') return null
    if (commande === 'versions_lister') return versions
    if (commande === 'essais_lister') return []
    if (commande === 'rendu_etat') return { pack: [], hyperframes: true, pret: true }
    if (commande === 'reglages_affichage_ecrire') {
      affichageEnregistre = (args as { affichage: AffichageProjet }).affichage
      return affichageEnregistre
    }
    throw new Error(`commande inconnue : ${commande}`)
  })
  vi.mocked(listen).mockReset()
  vi.mocked(listen).mockImplementation((async (nom: string, cb: (e: { payload: Evenement }) => void) => {
    if (nom === 'arbre:change') emettre = (payload) => cb({ payload })
    else (ecouteurs[nom] ??= []).push((payload) => cb({ payload: payload as Evenement }))
    return desabonner
  }) as unknown as typeof listen)
})

describe('écran Projet', () => {
  it('« Enregistrer comme template » ouvre la boîte, enregistre et renvoie vers Templates', async () => {
    const u = userEvent.setup()
    const templates = vi.fn()
    render(<Projet {...props({ onOuvrirTemplates: templates })} />)
    await screen.findByRole('heading', { level: 1, name: 'Formation onboarding' })
    await u.click(screen.getByRole('button', { name: 'Enregistrer comme template' }))
    const boite = screen.getByRole('dialog', { name: 'Enregistrer comme template' })
    expect(within(boite).getByRole('textbox', { name: 'Nom du template' })).toHaveValue('Formation onboarding')
    await u.click(within(boite).getByRole('button', { name: 'Enregistrer le template' }))
    expect(invoke).toHaveBeenCalledWith('template_enregistrer', {
      projet: CHEMIN,
      nom: 'Formation onboarding',
      description: '',
      emplacements: [],
      notes: null,
      apercu: null,
    })
    await u.click(await screen.findByRole('button', { name: 'Voir mes templates' }))
    expect(templates).toHaveBeenCalled()
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('la discussion vide prend l’invite du point de départ', async () => {
    render(<Projet {...props({ invite: 'Colle ton brief, ton article ou une phrase…' })} />)
    await screen.findByRole('heading', { level: 1 })
    expect(await screen.findByPlaceholderText('Colle ton brief, ton article ou une phrase…')).toBeInTheDocument()
  })

  it('affiche le nom, le fil d’Ariane et les formats du projet', async () => {
    const p = props()
    render(<Projet {...p} />)
    expect(await screen.findByRole('heading', { level: 1, name: 'Formation onboarding' })).toBeInTheDocument()
    const ariane = screen.getByRole('navigation', { name: "Fil d'Ariane" })
    for (const seg of ['Documents', 'Champ Libre', 'Clients', 'Nova']) {
      expect(within(ariane).getByRole('button', { name: seg })).toBeInTheDocument()
    }
    expect(within(ariane).getByText('Formation')).toHaveAttribute('aria-current', 'page')
    await userEvent.setup().click(within(ariane).getByRole('button', { name: 'Nova' }))
    expect(p.onRetour).toHaveBeenCalled()

    const formats = screen.getByRole('group', { name: "Format de l'image" })
    expect(within(formats).getAllByRole('button').map((b) => b.textContent)).toEqual(['16:9', '9:16', '4:5', '+'])
    expect(screen.getByText('00:00:00:00')).toBeInTheDocument()
  })

  it('montre les commandes désactivées et la discussion vide', async () => {
    render(<Projet {...props()} />)
    await screen.findByRole('heading', { level: 1 })
    expect(screen.getByRole('button', { name: /Autonomie de l.agent : Propose et attends/ })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Exporter' })).toBeEnabled()
    expect(await screen.findByText(/Dis à l’agent ce que tu veux faire/)).toBeInTheDocument()
    expect(screen.getByLabelText("Message à l'agent")).toBeEnabled()
    expect(screen.getByRole('tab', { name: /Timeline/ })).toHaveAttribute('aria-disabled', 'true')
    expect(screen.getByRole('tab', { name: 'Versions' })).not.toHaveAttribute('aria-disabled')
  })

  it('« Ouvrir le dossier » appelle le gestionnaire', async () => {
    render(<Projet {...props()} />)
    await userEvent.setup().click(await screen.findByRole('button', { name: 'Ouvrir le dossier' }))
    expect(invoke).toHaveBeenCalledWith('ouvrir_dans_gestionnaire', { chemin: CHEMIN })
  })

  it('plein fond par défaut : image sur tout l’écran, quatre coins, aucun cadre délimité', async () => {
    render(<Projet {...props()} />)
    const fond = await screen.findByTestId('image-fond')
    expect(screen.getByTestId('coins').children).toHaveLength(4)
    expect(fond).toBeInTheDocument()
    expect(screen.queryByTestId('zone-image')).not.toBeInTheDocument()
    expect(screen.queryByTestId('guide')).not.toBeInTheDocument()
    expect(screen.getByRole('radio', { name: 'Plein fond' })).toHaveAttribute('aria-checked', 'true')
    expect(screen.getByRole('radio', { name: 'Côte à côte' })).toHaveAttribute('aria-checked', 'false')
    expect(invoke).toHaveBeenCalledWith('reglages_affichage_lire')
  })

  it('plein fond : un autre format s’affiche en guide pointillé au bon rapport', async () => {
    const u = userEvent.setup()
    render(<Projet {...props()} />)
    await screen.findByTestId('image-fond')
    await u.click(screen.getByRole('button', { name: '9:16' }))
    const guide = screen.getByTestId('guide')
    expect(guide).toHaveAttribute('data-format', '9:16')
    expect(guide.style.aspectRatio).toBe(`${9 / 16}`)
    expect(within(guide).getByText('9:16')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: '9:16' })).toHaveAttribute('aria-pressed', 'true')
    await u.click(screen.getByRole('button', { name: '4:5' }))
    expect(screen.getByTestId('guide').style.aspectRatio).toBe('0.8')
    await u.click(screen.getByRole('button', { name: '16:9' }))
    expect(screen.queryByTestId('guide')).not.toBeInTheDocument()
  })

  it('basculer vers côte à côte enregistre le choix et change la mise en page', async () => {
    const u = userEvent.setup()
    render(<Projet {...props()} />)
    await screen.findByTestId('image-fond')
    await u.click(screen.getByRole('radio', { name: 'Côte à côte' }))
    expect(invoke).toHaveBeenCalledWith('reglages_affichage_ecrire', { affichage: 'cote_a_cote' })
    expect(affichageEnregistre).toBe('cote_a_cote')
    expect(screen.queryByTestId('image-fond')).not.toBeInTheDocument()
    expect(screen.getByTestId('zone-image')).toBeInTheDocument()
    expect(screen.getByRole('radio', { name: 'Côte à côte' })).toHaveAttribute('aria-checked', 'true')
    // Le cadre suit le rapport exact du format.
    await u.click(screen.getByRole('button', { name: '9:16' }))
    expect(screen.getByRole('group', { name: /format 9:16/ }).style.aspectRatio).toBe(`${9 / 16}`)
    await u.click(screen.getByRole('radio', { name: 'Plein fond' }))
    expect(affichageEnregistre).toBe('plein_fond')
    expect(screen.getByTestId('image-fond')).toBeInTheDocument()
  })

  it('le choix enregistré est relu au lancement', async () => {
    affichageEnregistre = 'cote_a_cote'
    render(<Projet {...props()} />)
    const cadre = await screen.findByRole('group', { name: /Image, format 16:9/ })
    expect(cadre.style.aspectRatio).toBe(`${16 / 9}`)
    expect(screen.queryByTestId('image-fond')).not.toBeInTheDocument()
  })

  it('si le réglage ne se lit pas, plein fond', async () => {
    vi.mocked(invoke).mockImplementation(async (commande: string) => {
      if (commande === 'projet_lire') return PROJET
      if (commande === 'dossier_lister') return []
      throw new Error('boum')
    })
    render(<Projet {...props()} />)
    expect(await screen.findByTestId('image-fond')).toBeInTheDocument()
  })

  it('un choix qui ne s’enregistre pas est signalé', async () => {
    const u = userEvent.setup()
    render(<Projet {...props()} />)
    await screen.findByTestId('image-fond')
    const base = vi.mocked(invoke).getMockImplementation() as (c: string, a?: unknown) => Promise<unknown>
    vi.mocked(invoke).mockImplementation(async (c: string, a?: unknown) => {
      if (c === 'reglages_affichage_ecrire') throw 'disque plein'
      return base(c, a as never)
    })
    await u.click(screen.getByRole('radio', { name: 'Côte à côte' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('disque plein')
  })

  for (const mode of ['plein_fond', 'cote_a_cote'] as const) {
    const attendu = (e: AffichageProjet) => (e === 'plein_fond' ? 'image-fond' : 'zone-image')

    it(`plein champ (${mode}) : replie la discussion, Échap et le bouton en sortent`, async () => {
      affichageEnregistre = mode
      const u = userEvent.setup()
      render(<Projet {...props()} />)
      await u.click(await screen.findByRole('button', { name: 'Plein champ' }))
      expect(screen.queryByRole('region', { name: 'Discussion' })).not.toBeInTheDocument()
      expect(screen.queryByRole('tablist')).not.toBeInTheDocument()
      expect(screen.getByTestId(attendu(mode))).toBeInTheDocument()
      expect(screen.getByRole('button', { name: /Exporter/ })).toBeInTheDocument()

      await u.keyboard('{Escape}')
      expect(screen.getByRole('region', { name: 'Discussion' })).toBeInTheDocument()

      await u.click(screen.getByRole('button', { name: 'Plein champ' }))
      await u.click(screen.getByRole('button', { name: 'Quitter le plein champ' }))
      expect(screen.getByRole('region', { name: 'Discussion' })).toBeInTheDocument()
    })

    it(`la bande de fenêtre n'est pas dans l'écran (${mode}), même en plein champ`, async () => {
      affichageEnregistre = mode
      const u = userEvent.setup()
      render(<Projet {...props()} />)
      await screen.findByTestId(attendu(mode))
      expect(screen.queryByRole('group', { name: 'Fenêtre' })).not.toBeInTheDocument()
      await u.click(screen.getByRole('button', { name: 'Plein champ' }))
      expect(screen.queryByRole('group', { name: 'Fenêtre' })).not.toBeInTheDocument()
    })
  }

  it('tiroir Fichiers : liste, entre dans un sous-dossier, revient, ouvre un fichier', async () => {
    const u = userEvent.setup()
    render(<Projet {...props()} />)
    const panneau = await screen.findByRole('tabpanel')
    expect(await within(panneau).findByText('plan.txt')).toBeInTheDocument()
    expect(within(panneau).getByText('2 Ko')).toBeInTheDocument()
    expect(within(panneau).getByText('5 Mo')).toBeInTheDocument()
    expect(within(panneau).getAllByText('il y a 5 min').length).toBeGreaterThan(0)

    await u.click(within(panneau).getByRole('button', { name: /rushes/ }))
    expect(await within(panneau).findByText('a.mov')).toBeInTheDocument()
    expect(within(panneau).queryByText('plan.txt')).not.toBeInTheDocument()
    expect(invoke).toHaveBeenCalledWith('dossier_lister', { chemin: `${CHEMIN}/rushes` })

    await u.dblClick(within(panneau).getByText('a.mov'))
    expect(invoke).toHaveBeenCalledWith('ouvrir_dans_gestionnaire', { chemin: `${CHEMIN}/rushes/a.mov` })

    await u.click(within(panneau).getByRole('button', { name: 'Dossier parent' }))
    expect(await within(panneau).findByText('plan.txt')).toBeInTheDocument()
  })

  it('l’onglet Fichiers ouvre et ferme le tiroir', async () => {
    const u = userEvent.setup()
    render(<Projet {...props()} />)
    const onglet = await screen.findByRole('tab', { name: 'Fichiers' })
    expect(onglet).toHaveAttribute('aria-selected', 'true')
    await u.click(onglet)
    expect(screen.queryByRole('tabpanel')).not.toBeInTheDocument()
    await u.click(onglet)
    expect(await screen.findByRole('tabpanel')).toBeInTheDocument()
  })

  it('arbre:change sous le dossier affiché relit le tiroir', async () => {
    render(<Projet {...props()} />)
    expect(await screen.findByText('plan.txt')).toBeInTheDocument()
    contenus[CHEMIN] = [...contenus[CHEMIN], entree('nouveau.srt', 'fichier')]
    await emettre({ type: 'cree', chemin: `${CHEMIN}/nouveau.srt` })
    expect(await screen.findByText('nouveau.srt')).toBeInTheDocument()
  })

  it('un événement étranger ne relit rien', async () => {
    render(<Projet {...props()} />)
    await screen.findByText('plan.txt')
    const avant = vi.mocked(invoke).mock.calls.length
    await emettre({ type: 'cree', chemin: 'Autre/x' })
    await new Promise((r) => setTimeout(r, 300))
    expect(vi.mocked(invoke).mock.calls.length).toBe(avant)
  })

  it('projet_modifie relit le projet', async () => {
    render(<Projet {...props()} />)
    await screen.findByRole('heading', { name: 'Formation onboarding' })
    projetLu = async () => ({ ...PROJET, nom: 'Nouveau nom' })
    await emettre({ type: 'projet_modifie', chemin_projet: CHEMIN })
    expect(await screen.findByRole('heading', { name: 'Nouveau nom' })).toBeInTheDocument()
  })

  it('renommer un parent appelle onCheminChange avec le nouveau chemin', async () => {
    const p = props()
    render(<Projet {...p} />)
    await screen.findByRole('heading', { level: 1 })
    await emettre({ type: 'renomme', de: 'Clients/Nova', vers: 'Clients/Nova SA' })
    expect(p.onCheminChange).toHaveBeenCalledWith('Clients/Nova SA/Formation')
  })

  it('supprimer le projet ou un parent appelle onDisparu avec un message', async () => {
    const p = props()
    render(<Projet {...p} />)
    await screen.findByRole('heading', { level: 1 })
    await emettre({ type: 'supprime', chemin: 'Clients' })
    expect(p.onDisparu).toHaveBeenCalledWith(
      'Le projet « Formation onboarding » a été supprimé ou déplacé hors du dossier de travail.',
    )
  })

  it('rescanner : relit tout, et si le projet a disparu, onDisparu', async () => {
    const p = props()
    render(<Projet {...p} />)
    await screen.findByRole('heading', { level: 1 })
    projetLu = async () => {
      throw new Error('Projet introuvable.')
    }
    await emettre({ type: 'rescanner' })
    await waitFor(() => expect(p.onDisparu).toHaveBeenCalled())
  })

  it('se désabonne au démontage', async () => {
    const { unmount } = render(<Projet {...props()} />)
    await screen.findByRole('heading', { level: 1 })
    await waitFor(() => expect(listen).toHaveBeenCalled())
    unmount()
    await waitFor(() => expect(desabonner).toHaveBeenCalled())
  })

  it('affiche l’erreur de projet_lire', async () => {
    projetLu = async () => {
      throw 'Le fichier projet.json est illisible.'
    }
    const p = props()
    render(<Projet {...p} />)
    expect(await screen.findByRole('alert')).toHaveTextContent('Le fichier projet.json est illisible.')
    await userEvent.setup().click(screen.getByRole('button', { name: 'Retour aux projets' }))
    expect(p.onRetour).toHaveBeenCalled()
  })

  describe('menu d’autonomie', () => {
    const bouton = () => screen.getByRole('button', { name: /Autonomie de l.agent/ })
    const appelsEcriture = () => vi.mocked(invoke).mock.calls.filter(([c]) => c === 'projet_autonomie_ecrire')

    async function ouvrir() {
      const user = userEvent.setup()
      render(<Projet {...props()} />)
      await screen.findByRole('heading', { level: 1 })
      return user
    }

    it('s’ouvre avec les trois niveaux, leur explication et le niveau en vigueur coché', async () => {
      const user = await ouvrir()
      expect(bouton()).toHaveAttribute('aria-haspopup', 'menu')
      expect(bouton()).toHaveAttribute('aria-expanded', 'false')
      await user.click(bouton())
      expect(bouton()).toHaveAttribute('aria-expanded', 'true')
      const items = within(screen.getByRole('menu')).getAllByRole('menuitemradio')
      expect(items.map((i) => i.textContent)).toEqual([
        'Demande-moi toutChaque choix passe par toi : plan, style, chaque génération.',
        '●Propose et attendsIl agit seul sur les demandes simples et claires, demande pour les vrais choix et pour tout ce qui coûte.',
        'Fais et montre-moiIl enchaîne jusqu’à l’essai, sous un plafond de dépense que tu fixes.',
      ])
      expect(items.map((i) => i.getAttribute('aria-checked'))).toEqual(['false', 'true', 'false'])
      expect(items[1]).toHaveFocus()
    })

    it('écrit le choix, ferme le menu et rend le focus au bouton', async () => {
      const user = await ouvrir()
      await user.click(bouton())
      await user.click(screen.getByRole('menuitemradio', { name: 'Fais et montre-moi' }))
      expect(appelsEcriture()).toEqual([['projet_autonomie_ecrire', { chemin: CHEMIN, autonomie: 'fais_et_montre' }]])
      expect(screen.queryByRole('menu')).not.toBeInTheDocument()
      expect(bouton()).toHaveTextContent('Fais et montre-moi')
      expect(bouton()).toHaveFocus()
    })

    it('revient en arrière et le dit si l’écriture échoue', async () => {
      const user = await ouvrir()
      const base = vi.mocked(invoke).getMockImplementation() as (c: string, a?: unknown) => Promise<unknown>
      vi.mocked(invoke).mockImplementation(async (commande: string, args?: unknown) => {
        if (commande === 'projet_autonomie_ecrire') throw new Error('disque plein')
        return base(commande, args as never)
      })
      await user.click(bouton())
      await user.click(screen.getByRole('menuitemradio', { name: 'Demande-moi tout' }))
      expect(await screen.findByRole('alert')).toHaveTextContent('disque plein')
      expect(bouton()).toHaveTextContent('Propose et attends')
    })

    it('se manœuvre au clavier : flèches, Entrée, Échap', async () => {
      const user = await ouvrir()
      bouton().focus()
      await user.keyboard('{ArrowDown}')
      const items = screen.getAllByRole('menuitemradio')
      expect(items[1]).toHaveFocus()
      await user.keyboard('{ArrowDown}')
      expect(items[2]).toHaveFocus()
      await user.keyboard('{ArrowDown}')
      expect(items[0]).toHaveFocus()
      await user.keyboard('{ArrowUp}')
      expect(items[2]).toHaveFocus()
      await user.keyboard('{Escape}')
      expect(screen.queryByRole('menu')).not.toBeInTheDocument()
      expect(bouton()).toHaveFocus()
      expect(appelsEcriture()).toHaveLength(0)

      await user.keyboard('{ArrowDown}{ArrowUp}{Enter}')
      expect(appelsEcriture()).toEqual([['projet_autonomie_ecrire', { chemin: CHEMIN, autonomie: 'demande_tout' }]])
    })

    it('ne réécrit rien quand on rechoisit le niveau en vigueur', async () => {
      const user = await ouvrir()
      await user.click(bouton())
      await user.click(screen.getByRole('menuitemradio', { name: 'Propose et attends' }))
      expect(appelsEcriture()).toHaveLength(0)
    })

    it('suit un projet.json modifié sur le disque', async () => {
      await ouvrir()
      projetLu = async () => ({ ...PROJET, autonomie: 'fais_et_montre' })
      await emettre({ type: 'projet_modifie', chemin_projet: CHEMIN })
      await waitFor(() => expect(bouton()).toHaveTextContent('Fais et montre-moi'))
    })

    it('fonctionne aussi en côte à côte', async () => {
      affichageEnregistre = 'cote_a_cote'
      const user = await ouvrir()
      await user.click(bouton())
      expect(screen.getAllByRole('menuitemradio')).toHaveLength(3)
    })
  })

  describe('marque', () => {
    it('affiche la marque du projet et la change dans l\'en-tête', async () => {
      projetLu = async () => ({ ...PROJET, marque: 'nord' })
      const base = vi.mocked(invoke).getMockImplementation() as (c: string, a?: unknown) => Promise<unknown>
      vi.mocked(invoke).mockImplementation(async (c: string, a?: unknown) => {
        if (c === 'marques_lister') return [{ dossier: 'nord', nom: 'Nord', nb_couleurs: 3, nb_regles_actives: 0 }]
        if (c === 'projet_rattacher_marque') return null
        return base(c, a)
      })
      const user = userEvent.setup()
      render(<Projet {...props()} />)
      await user.click(await screen.findByRole('button', { name: 'Marque du projet : Nord' }))
      await user.click(await screen.findByRole('menuitemradio', { name: 'Aucune marque' }))
      expect(invoke).toHaveBeenCalledWith('projet_rattacher_marque', { projet: CHEMIN, marque: null })
      expect(await screen.findByRole('button', { name: 'Marque du projet : Sans marque' })).toBeInTheDocument()
    })
  })

  describe('formats', () => {
    const COMPOSITION_916 = 'http://127.0.0.1:4000/jeton/p-0123456789/scenes/9x16/index.html'
    const groupe = () => screen.getByRole('group', { name: "Format de l'image" })
    const plus = () => screen.getByRole('button', { name: 'Ajouter un format' })
    const appelsFormats = () => vi.mocked(invoke).mock.calls.filter(([c]) => c === 'projet_formats_ecrire')

    beforeEach(() => {
      projetLu = async () => ({ ...PROJET, formats: ['16:9'] })
      infoApercu = {
        ...infoApercu,
        compositions: [
          { format: '16:9', url: COMPOSITION_169, declare: true },
          { format: '9:16', url: COMPOSITION_916, declare: false },
        ],
      }
    })

    async function ouvrir() {
      const user = userEvent.setup()
      render(<Projet {...props()} />)
      await screen.findByTitle(/Aperçu de la composition en 16:9/)
      return user
    }

    it('montre une composition trouvée comme puce discrète, sélectionnable', async () => {
      const user = await ouvrir()
      const puce = await within(groupe()).findByRole('button', { name: '9:16' })
      expect(puce).toHaveAttribute('title', 'Composition trouvée dans scenes/, pas encore dans le projet')
      expect(within(groupe()).getByRole('button', { name: '16:9' })).not.toHaveAttribute('title')
      await user.click(puce)
      expect(puce).toHaveAttribute('aria-pressed', 'true')
      expect(await screen.findByTitle(/Aperçu de la composition en 9:16/)).toBeInTheDocument()
    })

    it('fait apparaître la puce quand l’agent crée une composition (apercu:recharger)', async () => {
      infoApercu = { ...infoApercu, compositions: [{ format: '16:9', url: COMPOSITION_169, declare: true }] }
      await ouvrir()
      expect(within(groupe()).queryByRole('button', { name: '9:16' })).not.toBeInTheDocument()
      infoApercu = {
        ...infoApercu,
        compositions: [
          { format: '16:9', url: COMPOSITION_169, declare: true },
          { format: '9:16', url: COMPOSITION_916, declare: false },
        ],
      }
      act(() => ecouteurs['apercu:recharger']?.forEach((cb) => cb({ projet: CHEMIN } as never)))
      expect(await within(groupe()).findByRole('button', { name: '9:16' })).toBeInTheDocument()
    })

    it('ajoute un format au projet par le menu « + »', async () => {
      const user = await ouvrir()
      await user.click(plus())
      const items = within(screen.getByRole('menu')).getAllByRole('menuitemcheckbox')
      expect(items.map((i) => i.getAttribute('aria-checked'))).toEqual(['true', 'false', 'false', 'false'])
      expect(items[0]).toHaveAccessibleDescription('Format principal')
      expect(items[1]).toHaveAccessibleDescription('Reels, TikTok, Stories')
      await user.click(screen.getByRole('menuitemcheckbox', { name: '1:1' }))
      expect(appelsFormats()).toEqual([['projet_formats_ecrire', { chemin: CHEMIN, formats: ['16:9', '1:1'] }]])
      // Déclaré : la puce n'est plus pointillée et le menu le coche.
      expect(within(groupe()).getByRole('button', { name: '1:1' })).not.toHaveAttribute('title')
      expect(screen.getByRole('menuitemcheckbox', { name: '1:1' })).toHaveAttribute('aria-checked', 'true')
    })

    it('ajouter un format sans composition affiche l’état vide', async () => {
      const user = await ouvrir()
      await user.click(plus())
      await user.click(screen.getByRole('menuitemcheckbox', { name: '4:5' }))
      await user.click(within(groupe()).getByRole('button', { name: '4:5' }))
      expect(await screen.findByText('Pas encore de composition en 4:5. Demande-la à l’agent.')).toBeInTheDocument()
    })

    it('retire un format, mais pas le format principal', async () => {
      projetLu = async () => ({ ...PROJET, formats: ['16:9', '9:16'] })
      const user = await ouvrir()
      await user.click(plus())
      const principal = screen.getByRole('menuitemcheckbox', { name: '16:9' })
      expect(principal).toHaveAttribute('aria-disabled', 'true')
      await user.click(principal)
      expect(appelsFormats()).toHaveLength(0)
      await user.click(screen.getByRole('menuitemcheckbox', { name: '9:16' }))
      expect(appelsFormats()).toEqual([['projet_formats_ecrire', { chemin: CHEMIN, formats: ['16:9'] }]])
    })

    it('revient en arrière et le dit si l’écriture échoue', async () => {
      const user = await ouvrir()
      const base = vi.mocked(invoke).getMockImplementation() as (c: string, a?: unknown) => Promise<unknown>
      vi.mocked(invoke).mockImplementation(async (commande: string, args?: unknown) => {
        if (commande === 'projet_formats_ecrire') throw new Error('disque plein')
        return base(commande, args as never)
      })
      await user.click(plus())
      await user.click(screen.getByRole('menuitemcheckbox', { name: '1:1' }))
      expect(await screen.findByRole('alert')).toHaveTextContent('disque plein')
      expect(screen.getByRole('menuitemcheckbox', { name: '1:1' })).toHaveAttribute('aria-checked', 'false')
      expect(within(groupe()).queryByRole('button', { name: '1:1' })).not.toBeInTheDocument()
    })

    it('se manœuvre au clavier et se ferme avec Échap', async () => {
      const user = await ouvrir()
      plus().focus()
      await user.keyboard('{ArrowDown}')
      const items = screen.getAllByRole('menuitemcheckbox')
      expect(items[0]).toHaveFocus()
      await user.keyboard('{ArrowDown}')
      expect(items[1]).toHaveFocus()
      await user.keyboard('{Escape}')
      expect(screen.queryByRole('menu')).not.toBeInTheDocument()
      expect(plus()).toHaveFocus()
    })
  })
})
