import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { AffichageProjet, EssaiRendu, InfoApercu, Projet as DonneesProjet, Version } from '../types'
import { Projet } from './Projet'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }))

const CHEMIN = 'Clients/Nova/Formation'
const ORIGINE = 'http://127.0.0.1:4000'
const HOTE = `${ORIGINE}/jeton/lecteur/champ-hote.html`
const COMPOSITION = `${ORIGINE}/jeton/p-0123456789/scenes/16x9/index.html`

const PROJET: DonneesProjet = {
  version: 1,
  nom: 'Formation onboarding',
  formats: ['16:9', '9:16', '4:5'],
  autonomie: 'propose_et_attends',
  fournisseurs_preferes: {},
}

const VERSION = (numero: number): Version => ({
  numero,
  cree_le: '2026-11-20T10:00:00Z',
  origine: 'rendu',
  fichiers: [{ format: '16:9', fichier: '16x9.mp4' }],
})

let ecouteurs: Record<string, ((payload: unknown) => void)[]>
let info: InfoApercu
let versions: Version[]
let essais: EssaiRendu[]
let etatRendu: { pret: boolean }
let affichage: AffichageProjet

function evenement(nom: string, payload: unknown) {
  act(() => ecouteurs[nom]?.forEach((cb) => cb(payload)))
}

const appels = (commande: string) => vi.mocked(invoke).mock.calls.filter(([c]) => c === commande)

beforeEach(() => {
  ecouteurs = {}
  versions = []
  essais = []
  etatRendu = { pret: true }
  affichage = 'cote_a_cote'
  info = {
    pret: true,
    lecteur_js: `${ORIGINE}/jeton/lecteur/hyperframes-player.global.js`,
    hote: HOTE,
    compositions: [
      { format: '16:9', url: COMPOSITION, declare: true },
      { format: '9:16', url: null, declare: true },
      { format: '4:5', url: null, declare: true },
    ],
  }
  vi.mocked(invoke).mockReset()
  vi.mocked(invoke).mockImplementation(async (commande: string, args?: unknown) => {
    switch (commande) {
      case 'projet_lire':
        return PROJET
      case 'reglages_affichage_lire':
        return affichage
      case 'apercu_ouvrir':
        return info
      case 'versions_lister':
        return versions
      case 'essais_lister':
        return essais
      case 'rendu_etat':
        return { pack: [], hyperframes: true, pret: etatRendu.pret }
      case 'rendu_estimer':
        return 90
      case 'media_url':
        return `${ORIGINE}/jeton/p-0123456789/${(args as { cheminRelatif: string }).cheminRelatif}`
      case 'dossier_lister':
      case 'discussion_lire':
        return []
      case 'agent_statut':
        return { tour_en_cours: false, session_ouverte: false, cartes: [] }
      case 'agent_etat':
        return { trouves: [{ genre: 'claude_code', executable: '/usr/bin/claude', version: null }], choisi: 'claude_code', node: true, probleme: null }
      case 'apercu_fermer':
      case 'rendu_lancer':
      case 'rendu_annuler':
      case 'rendu_preparer':
      case 'rendu_preparation_annuler':
      case 'version_revenir':
      case 'ouvrir_dans_gestionnaire':
        return null
      default:
        throw new Error(`commande inconnue : ${commande}`)
    }
  })
  vi.mocked(listen).mockReset()
  vi.mocked(listen).mockImplementation((async (nom: string, cb: (e: { payload: unknown }) => void) => {
    ;(ecouteurs[nom] ??= []).push((payload) => cb({ payload }))
    return () => {}
  }) as unknown as typeof listen)
})

function props() {
  return { chemin: CHEMIN, dossierTravail: '/home/a/Champ Libre', onRetour: vi.fn(), onCheminChange: vi.fn(), onDisparu: vi.fn() }
}

async function ouvrirProjet() {
  const rendu = render(<Projet {...props()} />)
  const iframe = await screen.findByTitle(/Aperçu de la composition/)
  return { ...rendu, iframe: iframe as HTMLIFrameElement }
}

/** Simule un message de la page hôte (bonne fenêtre, bonne origine par défaut). */
function depuisHote(iframe: HTMLIFrameElement, data: unknown, over: { origin?: string; source?: Window | null } = {}) {
  act(() => {
    window.dispatchEvent(
      new MessageEvent('message', {
        data: { champ: 'hote', ...(data as object) },
        origin: over.origin ?? ORIGINE,
        source: over.source === undefined ? iframe.contentWindow : over.source,
      }),
    )
  })
}

function espionner(iframe: HTMLIFrameElement) {
  return vi.spyOn(iframe.contentWindow as Window, 'postMessage').mockImplementation(() => {})
}

describe('aperçu : page hôte et lecteur', () => {
  it('affiche la page hôte dans une iframe, avec la composition du format actif et l’origine de la fenêtre', async () => {
    const { iframe } = await ouvrirProjet()
    const u = new URL(iframe.getAttribute('src') as string)
    expect(u.origin + u.pathname).toBe(HOTE)
    expect(u.searchParams.get('composition')).toBe(COMPOSITION)
    expect(u.searchParams.get('parent')).toBe(window.location.origin)
    expect(appels('apercu_ouvrir')[0]).toEqual(['apercu_ouvrir', { projet: CHEMIN }])
  })

  it('lit et met en pause, avec le timecode hh:mm:ss:ii', async () => {
    const u = userEvent.setup()
    const { iframe } = await ouvrirProjet()
    const envoi = espionner(iframe)
    expect(screen.getByRole('button', { name: 'Lire' })).toBeDisabled()
    expect(screen.getByText('00:00:00:00')).toBeInTheDocument()

    depuisHote(iframe, { type: 'pret', duree: 42 })
    const lire = await screen.findByRole('button', { name: 'Lire' })
    await waitFor(() => expect(lire).toBeEnabled())
    await u.click(lire)
    await waitFor(() => expect(envoi).toHaveBeenLastCalledWith({ champ: 'hote', type: 'lire' }, ORIGINE))

    depuisHote(iframe, { type: 'lecture', enCours: true })
    depuisHote(iframe, { type: 'temps', t: 12.27 })
    expect(await screen.findByText('00:00:12:08')).toBeInTheDocument()
    await u.click(await screen.findByRole('button', { name: 'Pause' }))
    await waitFor(() => expect(envoi).toHaveBeenLastCalledWith({ champ: 'hote', type: 'pause' }, ORIGINE))

    depuisHote(iframe, { type: 'fin' })
    expect(screen.getByRole('button', { name: 'Lire' })).toBeInTheDocument()
  })

  it('Espace lit hors des champs de saisie, mais pas dans la discussion', async () => {
    const u = userEvent.setup()
    const { iframe } = await ouvrirProjet()
    const envoi = espionner(iframe)
    depuisHote(iframe, { type: 'pret', duree: 42 })
    await u.keyboard(' ')
    expect(envoi).toHaveBeenCalledWith({ champ: 'hote', type: 'lire' }, ORIGINE)
    envoi.mockClear()
    await u.click(await screen.findByLabelText("Message à l'agent"))
    await u.keyboard('a b')
    expect(envoi).not.toHaveBeenCalled()
  })

  it('la barre de position se déplace au clavier et à la souris', async () => {
    const { iframe } = await ouvrirProjet()
    const envoi = espionner(iframe)
    depuisHote(iframe, { type: 'pret', duree: 42 })
    const barre = screen.getByRole('slider', { name: 'Position dans la vidéo' })
    // Le message de la page hôte est traité de façon asynchrone : on attend que la durée arrive.
    await waitFor(() => expect(barre).toHaveAttribute('max', '42'))
    await waitFor(() => expect(barre).toBeEnabled())
    fireEvent.change(barre, { target: { value: '7.5' } })
    expect(envoi).toHaveBeenLastCalledWith({ champ: 'hote', type: 'aller', t: 7.5 }, ORIGINE)
    expect(screen.getByText('00:00:07:15')).toBeInTheDocument()
  })

  it('ignore les messages d’une autre origine ou d’une autre fenêtre', async () => {
    const { iframe } = await ouvrirProjet()
    depuisHote(iframe, { type: 'pret', duree: 42 })
    depuisHote(iframe, { type: 'temps', t: 5 }, { origin: 'https://example.org' })
    depuisHote(iframe, { type: 'temps', t: 6 }, { source: window })
    expect(screen.getByText('00:00:00:00')).toBeInTheDocument()
  })

  it('le format actif suit les puces ; sans composition, un état vide clair', async () => {
    const u = userEvent.setup()
    await ouvrirProjet()
    await u.click(screen.getByRole('button', { name: '9:16' }))
    expect(screen.queryByTitle(/Aperçu de la composition/)).not.toBeInTheDocument()
    expect(screen.getByText('Pas encore de composition en 9:16. Demande-la à l’agent.')).toBeInTheDocument()
    await u.click(screen.getByRole('button', { name: '16:9' }))
    expect(await screen.findByTitle(/Aperçu de la composition en 16:9/)).toBeInTheDocument()
  })

  it('en plein fond, un format de plus que le principal se montre dans son guide pointillé', async () => {
    affichage = 'plein_fond'
    info.compositions[1].url = `${ORIGINE}/jeton/p-0123456789/scenes/9x16/index.html`
    const u = userEvent.setup()
    render(<Projet {...props()} />)
    await screen.findByTitle(/Aperçu de la composition en 16:9/)
    await u.click(screen.getByRole('button', { name: '9:16' }))
    const guide = screen.getByTestId('guide')
    expect(within(guide).getByTitle(/Aperçu de la composition en 9:16/)).toBeInTheDocument()
  })

  it('recharge sur apercu:recharger en gardant la position', async () => {
    const { iframe } = await ouvrirProjet()
    const envoi = espionner(iframe)
    depuisHote(iframe, { type: 'pret', duree: 42 })
    depuisHote(iframe, { type: 'temps', t: 12 })
    evenement('apercu:recharger', { projet: 'autre/projet' })
    expect(envoi).not.toHaveBeenCalled()
    evenement('apercu:recharger', { projet: CHEMIN })
    await waitFor(() => expect(envoi).toHaveBeenLastCalledWith({ champ: 'hote', type: 'recharger', t: 12 }, ORIGINE), { timeout: 5000 })
    expect(appels('apercu_ouvrir')).toHaveLength(2)
  })

  it('apercu:afficher recharge, va à l’instant demandé et change de format', async () => {
    const { iframe } = await ouvrirProjet()
    const envoi = espionner(iframe)
    depuisHote(iframe, { type: 'pret', duree: 42 })
    depuisHote(iframe, { type: 'temps', t: 3 })

    evenement('apercu:afficher', { projet: CHEMIN, recharger: true, temps_s: 20, format: null })
    await waitFor(() => expect(envoi).toHaveBeenLastCalledWith({ champ: 'hote', type: 'recharger', t: 20 }, ORIGINE), { timeout: 5000 })

    evenement('apercu:afficher', { projet: CHEMIN, recharger: false, temps_s: 8.5, format: null })
    expect(envoi).toHaveBeenLastCalledWith({ champ: 'hote', type: 'aller', t: 8.5 }, ORIGINE)

    evenement('apercu:afficher', { projet: 'autre', recharger: true, temps_s: 1, format: '9:16' })
    expect(screen.getByRole('button', { name: '16:9' })).toHaveAttribute('aria-pressed', 'true')

    evenement('apercu:afficher', { projet: CHEMIN, recharger: false, temps_s: null, format: '9:16' })
    expect(screen.getByRole('button', { name: '9:16' })).toHaveAttribute('aria-pressed', 'true')
    expect(screen.getByText(/Pas encore de composition en 9:16/)).toBeInTheDocument()
  })

  it('apercu:afficher avec un format reprend l’instant demandé dans la nouvelle page', async () => {
    info.compositions[1].url = `${ORIGINE}/jeton/p-0123456789/scenes/9x16/index.html`
    await ouvrirProjet()
    evenement('apercu:afficher', { projet: CHEMIN, recharger: true, temps_s: 12.5, format: '9:16' })
    const iframe = await screen.findByTitle(/Aperçu de la composition en 9:16/)
    const u = new URL(iframe.getAttribute('src') as string)
    expect(u.searchParams.get('composition')).toContain('9x16')
    expect(u.searchParams.get('t')).toBe('12.500')
  })

  it('une erreur du lecteur est dite', async () => {
    const { iframe } = await ouvrirProjet()
    depuisHote(iframe, { type: 'erreur', message: 'La composition n’a pas pu être lue.' })
    expect(await screen.findByRole('alert')).toHaveTextContent('La composition n’a pas pu être lue.')
  })

  it('F entre dans le plein champ et en ressort, l’aperçu reste pilotable', async () => {
    const u = userEvent.setup()
    const { iframe, container } = await ouvrirProjet()
    await u.keyboard('f')
    expect(container.firstElementChild).toHaveAttribute('data-plein', 'true')
    const envoi = espionner(iframe)
    depuisHote(iframe, { type: 'pret', duree: 42 })
    await u.click(screen.getByRole('button', { name: 'Lire' }))
    expect(envoi).toHaveBeenCalledWith({ champ: 'hote', type: 'lire' }, ORIGINE)
    expect(screen.getByRole('button', { name: 'Exporter' })).toBeEnabled()
    await u.keyboard('f')
    expect(container.firstElementChild).toHaveAttribute('data-plein', 'false')
  })
})

describe('aperçu : préparation', () => {
  it('aperçu pas prêt : bandeau, progression, puis réouverture quand tout est prêt', async () => {
    info = { pret: false, lecteur_js: null, hote: null, compositions: [] }
    render(<Projet {...props()} />)
    expect(await screen.findByText('Je prépare le rendu sur ton ordinateur (une seule fois).')).toBeInTheDocument()
    evenement('rendu:preparation', {
      composant: 'chrome',
      etape: 'telechargement',
      recus: 52_428_800,
      total: 104_857_600,
      message: 'Téléchargement',
    })
    expect(await screen.findByText(/Chrome · 50 Mo reçus sur 100 Mo/)).toBeInTheDocument()
    expect(screen.getByRole('progressbar', { name: 'Préparation du rendu' })).toHaveAttribute('aria-valuenow', '50')

    info = { ...info, pret: true, hote: HOTE, compositions: [{ format: '16:9', url: COMPOSITION, declare: true }] }
    evenement('rendu:preparation', { composant: null, etape: 'pret', recus: 0, total: 0, message: 'Prêt' })
    expect(await screen.findByTitle(/Aperçu de la composition/)).toBeInTheDocument()
    expect(screen.queryByText(/Je prépare le rendu/)).not.toBeInTheDocument()
    expect(appels('apercu_ouvrir')).toHaveLength(2)
  })

  it('la préparation s’annule', async () => {
    const u = userEvent.setup()
    info = { pret: false, lecteur_js: null, hote: null, compositions: [] }
    render(<Projet {...props()} />)
    evenement('rendu:preparation', { composant: 'node', etape: 'telechargement', recus: 10, total: 100, message: '' })
    await u.click(await screen.findByRole('button', { name: 'Annuler' }))
    expect(appels('rendu_preparation_annuler')).toHaveLength(1)
    expect(screen.queryByText(/Je prépare le rendu/)).not.toBeInTheDocument()
  })

  it('un échec est dit clairement, avec « Réessayer »', async () => {
    const u = userEvent.setup()
    info = { pret: false, lecteur_js: null, hote: null, compositions: [] }
    render(<Projet {...props()} />)
    evenement('rendu:preparation', {
      composant: 'chrome',
      etape: 'echec',
      recus: 0,
      total: 0,
      message: 'Le téléchargement de Chrome a échoué.',
    })
    const alerte = await screen.findByRole('alert')
    expect(alerte).toHaveTextContent('La préparation du rendu a échoué.')
    expect(alerte).toHaveTextContent('Le téléchargement de Chrome a échoué.')
    await u.click(within(alerte).getByRole('button', { name: 'Réessayer' }))
    expect(appels('rendu_preparer')).toHaveLength(1)
    expect(await screen.findByText(/Je prépare le rendu/)).toBeInTheDocument()
  })

  it('un essai quand le rendu n’est pas prêt montre tout de suite le bandeau', async () => {
    const u = userEvent.setup()
    etatRendu = { pret: false }
    await ouvrirProjet()
    await u.click(screen.getByRole('button', { name: 'Faire un essai de 10 s' }))
    expect(await screen.findByText(/Je prépare le rendu sur ton ordinateur/)).toBeInTheDocument()
    expect(appels('rendu_lancer')).toHaveLength(1)
  })
})

describe('essai de 10 s', () => {
  it('lance l’essai du format actif, montre l’avancement puis lit le résultat', async () => {
    const u = userEvent.setup()
    await ouvrirProjet()
    expect(screen.getByText(/gratuit · rendu sur ton ordinateur/)).toBeInTheDocument()
    await u.click(screen.getByRole('button', { name: 'Faire un essai de 10 s' }))
    expect(appels('rendu_lancer')).toEqual([
      ['rendu_lancer', { projet: CHEMIN, demande: { genre: { type: 'essai', secondes: 10 }, formats: ['16:9'], qualite: 'hd1080' } }],
    ])
    expect(await screen.findByText(/Essai en 16:9/)).toBeInTheDocument()

    evenement('rendu:progression', { projet: 'autre', progression: { format: '16:9', etape: 'encodage', fraction: 0.9 } })
    evenement('rendu:progression', { projet: CHEMIN, progression: { format: '16:9', etape: 'capture', fraction: 0.4 } })
    expect(screen.getByText('Essai en 16:9 · capture des images · 40 %')).toBeInTheDocument()

    essais = [{ fichier: 'rendus/essais/20261128T101500Z-16x9.mp4', cree_le: '2026-11-28T10:15:00Z', format: '16:9' }]
    evenement('rendu:fin', { projet: CHEMIN, resultat: { type: 'essai', fichiers: ['rendus/essais/20261128T101500Z-16x9.mp4'] } })
    const video = await screen.findByLabelText(/Vidéo lue : rendus\/essais\/20261128T101500Z-16x9.mp4/)
    expect(appels('media_url')).toEqual([
      ['media_url', { projet: CHEMIN, cheminRelatif: 'rendus/essais/20261128T101500Z-16x9.mp4' }],
    ])
    expect(video).toHaveAttribute('src', `${ORIGINE}/jeton/p-0123456789/rendus/essais/20261128T101500Z-16x9.mp4`)
    expect(screen.queryByTitle(/Aperçu de la composition/)).not.toBeInTheDocument()

    await u.click(screen.getByRole('button', { name: 'Revenir à la composition' }))
    expect(await screen.findByTitle(/Aperçu de la composition en 16:9/)).toBeInTheDocument()
  })

  it('la vidéo se pilote avec les mêmes commandes', async () => {
    const u = userEvent.setup()
    await ouvrirProjet()
    await u.click(screen.getByRole('button', { name: 'Faire un essai de 10 s' }))
    evenement('rendu:fin', { projet: CHEMIN, resultat: { type: 'essai', fichiers: ['rendus/essais/x-16x9.mp4'] } })
    const video = (await screen.findByLabelText(/Vidéo lue/)) as HTMLVideoElement
    Object.defineProperty(video, 'duration', { value: 10, configurable: true })
    fireEvent.loadedMetadata(video)
    Object.defineProperty(video, 'currentTime', { value: 2.5, writable: true, configurable: true })
    fireEvent.timeUpdate(video)
    expect(screen.getByText('00:00:02:15')).toBeInTheDocument()
    fireEvent.play(video)
    expect(screen.getByRole('button', { name: 'Pause' })).toBeInTheDocument()
  })

  it('un échec de rendu est dit, une annulation non', async () => {
    const u = userEvent.setup()
    await ouvrirProjet()
    await u.click(screen.getByRole('button', { name: 'Faire un essai de 10 s' }))
    evenement('rendu:erreur', { projet: CHEMIN, message: 'Chrome ne répond plus.', annule: false, version: null })
    expect(await screen.findByRole('alert')).toHaveTextContent('Chrome ne répond plus.')

    await u.click(screen.getByRole('button', { name: 'Faire un essai de 10 s' }))
    await u.click(await screen.findByRole('button', { name: 'Annuler l’essai' }))
    expect(appels('rendu_annuler')).toEqual([['rendu_annuler', { projet: CHEMIN }]])
    evenement('rendu:erreur', { projet: CHEMIN, message: 'Annulé.', annule: true, version: null })
    expect(await screen.findByRole('button', { name: 'Faire un essai de 10 s' })).toBeInTheDocument()
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
  })
})

describe('export', () => {
  it('ouvre la boîte avec les formats, la prochaine version et la durée lue dans le lecteur', async () => {
    const u = userEvent.setup()
    versions = [VERSION(1), VERSION(3)]
    const { iframe } = await ouvrirProjet()
    depuisHote(iframe, { type: 'pret', duree: 42 })
    await waitFor(() => expect(appels('versions_lister')).toHaveLength(1))
    await u.click(screen.getByRole('button', { name: 'Exporter' }))
    const boite = await screen.findByRole('dialog', { name: 'Exporter' })
    expect(boite).toHaveTextContent('Formation onboarding · version 4 · 0:42')
    expect(within(boite).getByText(/vers rendus \/ v4/)).toBeInTheDocument()
    expect(within(boite).getByRole('button', { name: 'Exporter 3 fichiers' })).toBeEnabled()
    // L'estimation vient du cœur, une seule fois par demande.
    await waitFor(() => expect(within(boite).getByText(/≈ 2 min/)).toBeInTheDocument())
    expect(appels('rendu_estimer')[0][1]).toMatchObject({
      projet: CHEMIN,
      dureeS: 42,
      demande: { genre: { type: 'complet' }, formats: ['16:9', '9:16', '4:5'], qualite: 'hd1080' },
    })
  })

  it('envoie la demande, suit la progression, annonce la fin et ouvre le dossier de la version', async () => {
    const u = userEvent.setup()
    versions = [VERSION(1)]
    const { iframe } = await ouvrirProjet()
    depuisHote(iframe, { type: 'pret', duree: 42 })
    await u.click(screen.getByRole('button', { name: 'Exporter' }))
    const boite = await screen.findByRole('dialog')
    await u.click(within(boite).getByRole('checkbox', { name: /9:16/ }))
    await u.click(within(boite).getByRole('checkbox', { name: /4:5/ }))
    await u.click(within(boite).getByRole('button', { name: 'Exporter 1 fichier' }))
    expect(appels('rendu_lancer')).toEqual([
      ['rendu_lancer', { projet: CHEMIN, demande: { genre: { type: 'complet' }, formats: ['16:9'], qualite: 'hd1080' } }],
    ])
    evenement('rendu:progression', { projet: CHEMIN, progression: { format: '16:9', etape: 'capture', fraction: 0.5 } })
    expect(await screen.findByRole('progressbar', { name: 'Format 16:9' })).toHaveAttribute('aria-valuenow', '50')

    versions = [VERSION(1), VERSION(2)]
    evenement('rendu:fin', {
      projet: CHEMIN,
      resultat: { type: 'version', ...VERSION(2) },
    })
    expect(await screen.findByRole('heading', { name: 'Version 2 prête' })).toBeInTheDocument()
    await u.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Ouvrir le dossier' }))
    expect(appels('ouvrir_dans_gestionnaire')).toContainEqual(['ouvrir_dans_gestionnaire', { chemin: `${CHEMIN}/rendus/v2` }])
    await waitFor(() => expect(appels('versions_lister').length).toBeGreaterThan(1))
  })

  it('« Réessayer » après un échec revient au choix', async () => {
    const u = userEvent.setup()
    await ouvrirProjet()
    await u.click(screen.getByRole('button', { name: 'Exporter' }))
    await u.click(await screen.findByRole('button', { name: 'Exporter 3 fichiers' }))
    evenement('rendu:erreur', { projet: CHEMIN, message: 'Le disque est plein.', annule: false, version: null })
    expect(await screen.findByText('Le disque est plein.')).toBeInTheDocument()
    await u.click(screen.getByRole('button', { name: 'Réessayer' }))
    expect(await screen.findByRole('button', { name: 'Exporter 3 fichiers' })).toBeInTheDocument()
  })

  it('annuler un export en cours arrête le rendu et revient au choix', async () => {
    const u = userEvent.setup()
    await ouvrirProjet()
    await u.click(screen.getByRole('button', { name: 'Exporter' }))
    await u.click(await screen.findByRole('button', { name: 'Exporter 3 fichiers' }))
    const boite = await screen.findByRole('dialog')
    await u.click(within(boite).getByRole('button', { name: 'Annuler' }))
    expect(appels('rendu_annuler')).toEqual([['rendu_annuler', { projet: CHEMIN }]])
    evenement('rendu:erreur', { projet: CHEMIN, message: 'Annulé.', annule: true, version: null })
    expect(await screen.findByRole('button', { name: 'Exporter 3 fichiers' })).toBeInTheDocument()
  })
})

describe('tiroir Versions', () => {
  beforeEach(() => {
    versions = [VERSION(1), VERSION(2)]
    essais = [{ fichier: 'rendus/essais/x-16x9.mp4', cree_le: '2026-11-28T10:15:00Z', format: '16:9' }]
  })

  it('liste les versions et les essais, relus à chaque fin de rendu', async () => {
    const u = userEvent.setup()
    await ouvrirProjet()
    await u.click(screen.getByRole('tab', { name: 'Versions' }))
    const liste = await screen.findByRole('list', { name: 'Versions' })
    expect(within(liste).getAllByRole('listitem').map((li) => li.getAttribute('aria-label'))).toEqual(['Version 2', 'Version 1'])
    expect(screen.getByRole('button', { name: /Essais \(1\)/ })).toBeInTheDocument()
    expect(appels('versions_lister')).toEqual([['versions_lister', { projet: CHEMIN }]])
    expect(appels('essais_lister')).toEqual([['essais_lister', { projet: CHEMIN }]])

    versions = [VERSION(1), VERSION(2), VERSION(3)]
    evenement('rendu:fin', { projet: CHEMIN, resultat: { type: 'version', ...VERSION(3) } })
    expect(await screen.findByRole('listitem', { name: 'Version 3' })).toBeInTheDocument()
  })

  it('lit un mp4 dans l’aperçu', async () => {
    const u = userEvent.setup()
    await ouvrirProjet()
    await u.click(screen.getByRole('tab', { name: 'Versions' }))
    const v1 = await screen.findByRole('listitem', { name: 'Version 1' })
    await u.click(within(v1).getByRole('button', { name: 'Lire en 16:9' }))
    expect(appels('media_url')).toEqual([['media_url', { projet: CHEMIN, cheminRelatif: 'rendus/v1/16x9.mp4' }]])
    expect(await screen.findByLabelText('Vidéo lue : rendus/v1/16x9.mp4')).toBeInTheDocument()
    expect(within(v1).getByRole('button', { name: 'Lire en 16:9' })).toHaveAttribute('aria-pressed', 'true')
  })

  it('revient à une version, relit les listes et recharge l’aperçu', async () => {
    const u = userEvent.setup()
    const { iframe } = await ouvrirProjet()
    depuisHote(iframe, { type: 'pret', duree: 42 })
    await u.click(screen.getByRole('tab', { name: 'Versions' }))
    const v1 = await screen.findByRole('listitem', { name: 'Version 1' })
    await u.click(within(v1).getByRole('button', { name: 'Revenir à cette version' }))
    versions = [VERSION(1), VERSION(2), VERSION(3)]
    await u.click(within(v1).getByRole('button', { name: 'Revenir à la v1' }))
    expect(appels('version_revenir')).toEqual([['version_revenir', { projet: CHEMIN, numero: 1 }]])
    expect(await screen.findByRole('listitem', { name: 'Version 3' })).toBeInTheDocument()
    expect(await screen.findByText(/Retour à la v1 fait/)).toBeInTheDocument()
    await waitFor(() => expect(appels('apercu_ouvrir').length).toBeGreaterThan(1))
  })

  it('un retour qui échoue le dit dans le tiroir', async () => {
    const u = userEvent.setup()
    await ouvrirProjet()
    await u.click(screen.getByRole('tab', { name: 'Versions' }))
    const v1 = await screen.findByRole('listitem', { name: 'Version 1' })
    const base = vi.mocked(invoke).getMockImplementation() as (c: string, a?: unknown) => Promise<unknown>
    vi.mocked(invoke).mockImplementation(async (c: string, a?: unknown) => {
      if (c === 'version_revenir') throw 'Un rendu est en cours : attends sa fin.'
      return base(c, a as never)
    })
    await u.click(within(v1).getByRole('button', { name: 'Revenir à cette version' }))
    await u.click(within(v1).getByRole('button', { name: 'Revenir à la v1' }))
    expect(await within(v1).findByRole('alert')).toHaveTextContent('Un rendu est en cours')
  })

  it('le dossier d’une version s’ouvre dans le gestionnaire', async () => {
    const u = userEvent.setup()
    await ouvrirProjet()
    await u.click(screen.getByRole('tab', { name: 'Versions' }))
    await u.click(await screen.findByRole('button', { name: 'Ouvrir le dossier de la v2' }))
    expect(appels('ouvrir_dans_gestionnaire')).toEqual([['ouvrir_dans_gestionnaire', { chemin: `${CHEMIN}/rendus/v2` }]])
  })
})
