import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { VueBudget, VueFournisseurs } from '../../types'
import Reglages from './Reglages'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }))

const ecouteurs = new Map<string, (ev: { payload: unknown }) => void>()
let vue: VueFournisseurs
let budget: VueBudget
let generation: { pret: boolean; en_preparation: boolean }
let reponseCle: (a: Record<string, unknown>) => unknown

const appels = (c: string) => vi.mocked(invoke).mock.calls.filter(([n]) => n === c)

function fixture(): VueFournisseurs {
  const modele = (id: string, nom: string, prix: string) => ({
    id, nom, description: null, prix, gratuit: false, gratuit_jusqu_a: null,
    duree_min_s: null, duree_max_s: null, formats: [], voix: [],
  })
  return {
    usages: [
      {
        usage: 'video',
        titre: 'Vidéo',
        voie_gratuite: { libelle: 'Composer avec tes images et du texte animé', detail: 'Rien à payer.' },
        fournisseurs: [
          {
            id: 'fal', nom: 'fal', description: 'Modèles vidéo', site: 'https://fal.ai', prix_verifies_le: '2026-11-30',
            libelle_cle: 'Clé API fal', lien_cle: 'https://fal.ai/keys', aide_cle: 'Commence par fal-.',
            cle_presente: false, apercu_cle: null, modeles: [
              modele('kling', 'Kling', '≈ 0,08 $/s sans son, 0,12 $/s avec son'),
              modele('wan', 'Wan', '≈ 0,04 $/s, vidéo seule'),
            ],
          },
        ],
      },
      {
        usage: 'voix',
        titre: 'Voix',
        voie_gratuite: { libelle: 'Voix du système', detail: 'Intégrée.' },
        fournisseurs: [
          {
            id: 'elevenlabs', nom: 'ElevenLabs', description: 'Voix', site: 'https://elevenlabs.io', prix_verifies_le: '2026-11-30',
            libelle_cle: 'Clé API ElevenLabs', lien_cle: 'https://elevenlabs.io/k', aide_cle: null,
            cle_presente: true, apercu_cle: '…a1b2', modeles: [modele('v2', 'Multilingue', '≈ 0,30 $/1000 car.')],
          },
        ],
      },
    ],
    avertissements: [],
    coffre_indisponible: null,
    dossier_fichiers: '/home/a/Champ Libre/fournisseurs',
  }
}

function rendre() {
  const onRetour = vi.fn()
  render(<Reglages onRetour={onRetour} />)
  return { onRetour, user: userEvent.setup() }
}

beforeEach(() => {
  vi.mocked(invoke).mockReset()
  ecouteurs.clear()
  vi.mocked(listen).mockImplementation((async (nom: string, cb: (ev: { payload: unknown }) => void) => {
    ecouteurs.set(nom, cb)
    return () => {}
  }) as never)
  vue = fixture()
  budget = { depense_mois: 4_120_000, plafond_mensuel: 30_000_000, plafond_suggere: 30_000_000, projet: null }
  generation = { pret: true, en_preparation: false }
  reponseCle = (a) => ({ fournisseur: a.fournisseur, cle_presente: true, apercu: '…zzzz' })
  vi.mocked(invoke).mockImplementation(async (commande: string, args?: unknown) => {
    const a = (args ?? {}) as Record<string, unknown>
    switch (commande) {
      case 'fournisseurs_lister':
      case 'fournisseurs_recharger':
        return vue
      case 'budget_lire':
        return budget
      case 'generation_etat':
        return generation
      case 'cle_enregistrer': {
        const r = reponseCle(a)
        if (r instanceof Error) throw (r as Error & { erreur: unknown }).erreur
        vue = { ...vue, usages: vue.usages.map((u) => ({ ...u, fournisseurs: u.fournisseurs.map((f) => (f.id === a.fournisseur ? { ...f, cle_presente: true, apercu_cle: '…zzzz' } : f)) })) }
        return r
      }
      case 'cle_retirer':
        vue = { ...vue, usages: vue.usages.map((u) => ({ ...u, fournisseurs: u.fournisseurs.map((f) => (f.id === a.fournisseur ? { ...f, cle_presente: false, apercu_cle: null } : f)) })) }
        return { fournisseur: a.fournisseur, cle_presente: false, apercu: null }
      case 'plafond_mensuel_ecrire':
        budget = { ...budget, plafond_mensuel: a.montant as number | null }
        return undefined
      default:
        return undefined
    }
  })
})

function refus(erreur: unknown) {
  const e = new Error('refus') as Error & { erreur: unknown }
  e.erreur = erreur
  return e
}

describe('Réglages › Fournisseurs et clés', () => {
  it('liste les usages, la voie gratuite avant les fournisseurs, et le budget', async () => {
    rendre()
    const video = await screen.findByRole('region', { name: 'Vidéo' })
    const cartes = within(video).getAllByRole('listitem').filter((li) => li.getAttribute('aria-label'))
    expect(cartes.map((c) => c.getAttribute('aria-label'))).toEqual([
      'Voie gratuite : Composer avec tes images et du texte animé',
      'fal',
    ])
    expect(within(video).getByText('Kling')).toBeInTheDocument()
    expect(within(video).getByText('≈ 0,08 $/s sans son, 0,12 $/s avec son')).toBeInTheDocument()
    expect(within(video).getByText('≈ 0,04 $/s, vidéo seule')).toBeInTheDocument()
    expect(screen.getByRole('region', { name: 'Voix' })).toBeInTheDocument()
    expect(screen.getByText(/Clé ajoutée ✓ · …a1b2/)).toBeInTheDocument()
    expect(screen.getByText(/4,12 \$/)).toBeInTheDocument()
    expect(screen.getByText(/30,00 \$ plafond mensuel/)).toBeInTheDocument()
    expect(screen.getByText('Outils de génération prêts')).toBeInTheDocument()
    expect(screen.getByText(/vérifiés chez chaque fournisseur/)).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Réglages' })).toHaveAttribute('aria-current', 'page')
  })

  it('ajoute une clé : le champ est masqué, vidé après succès', async () => {
    const { user } = rendre()
    await user.click(await screen.findByRole('button', { name: 'Ajouter une clé fal' }))
    const champ = screen.getByLabelText('Clé API fal')
    expect(champ).toHaveAttribute('type', 'password')
    expect(screen.getByRole('link', { name: 'Où trouver ma clé ?' })).toHaveAttribute('href', 'https://fal.ai/keys')
    expect(screen.getByText(/Commence par fal-/)).toBeInTheDocument()
    await user.type(champ, 'secret-123')
    await user.click(screen.getByRole('button', { name: 'Tester et enregistrer' }))
    expect(appels('cle_enregistrer')[0][1]).toEqual({ fournisseur: 'fal', cle: 'secret-123' })
    expect(await screen.findByText(/Clé ajoutée ✓ · …zzzz/)).toBeInTheDocument()
    expect(screen.queryByLabelText('Clé API fal')).not.toBeInTheDocument()
    expect(document.body.textContent).not.toContain('secret-123')
  })

  it('clé refusée : message, pas de bouton pour forcer ; Annuler vide le champ', async () => {
    reponseCle = () => refus({ genre: 'refusee', message: 'Le fournisseur refuse cette clé.', peut_forcer: false })
    const { user } = rendre()
    await user.click(await screen.findByRole('button', { name: 'Ajouter une clé fal' }))
    await user.type(screen.getByLabelText('Clé API fal'), 'mauvaise')
    await user.click(screen.getByRole('button', { name: 'Tester et enregistrer' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Le fournisseur refuse cette clé.')
    expect(screen.queryByRole('button', { name: 'Enregistrer quand même' })).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Annuler' }))
    await user.click(screen.getByRole('button', { name: 'Ajouter une clé fal' }))
    expect(screen.getByLabelText('Clé API fal')).toHaveValue('')
  })

  it('fournisseur injoignable : « Enregistrer quand même » rappelle sans test', async () => {
    let n = 0
    reponseCle = (a) => {
      if (n++ === 0 || !a.sansTest) return refus({ genre: 'injoignable', message: 'Fournisseur injoignable.', peut_forcer: true })
      return { fournisseur: a.fournisseur, cle_presente: true, apercu: '…zzzz' }
    }
    const { user } = rendre()
    await user.click(await screen.findByRole('button', { name: 'Ajouter une clé fal' }))
    await user.type(screen.getByLabelText('Clé API fal'), 'abc')
    await user.click(screen.getByRole('button', { name: 'Tester et enregistrer' }))
    await user.click(await screen.findByRole('button', { name: 'Enregistrer quand même' }))
    await waitFor(() => expect(appels('cle_enregistrer')).toHaveLength(2))
    expect(appels('cle_enregistrer')[1][1]).toEqual({ fournisseur: 'fal', cle: 'abc', sansTest: true })
    expect(await screen.findByText(/Clé ajoutée ✓ · …zzzz/)).toBeInTheDocument()
  })

  it('retire une clé', async () => {
    const { user } = rendre()
    await user.click(await screen.findByRole('button', { name: 'Retirer la clé ElevenLabs' }))
    expect(appels('cle_retirer')[0][1]).toEqual({ fournisseur: 'elevenlabs' })
    expect(await screen.findByRole('button', { name: 'Ajouter une clé ElevenLabs' })).toBeInTheDocument()
  })

  it('teste une clé rangée', async () => {
    const { user } = rendre()
    await user.click(await screen.findByRole('button', { name: 'Tester la clé ElevenLabs' }))
    expect(appels('cle_tester')[0][1]).toEqual({ fournisseur: 'elevenlabs' })
    expect(await screen.findByText('La clé fonctionne.')).toBeInTheDocument()
  })

  it('modifie puis retire le plafond mensuel', async () => {
    const { user } = rendre()
    await user.click(await screen.findByRole('button', { name: 'modifier' }))
    const champ = screen.getByLabelText('Plafond mensuel (en dollars)')
    expect(champ).toHaveValue('30')
    await user.clear(champ)
    await user.type(champ, '12,5')
    await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
    expect(appels('plafond_mensuel_ecrire')[0][1]).toEqual({ montant: 12_500_000 })
    expect(await screen.findByText(/12,50 \$ plafond mensuel/)).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'modifier' }))
    await user.click(screen.getByRole('button', { name: 'Pas de plafond' }))
    expect(appels('plafond_mensuel_ecrire')[1][1]).toEqual({ montant: null })
    expect(await screen.findByText(/pas de plafond/)).toBeInTheDocument()
  })

  it('sans plafond : propose le suggéré sans l’imposer', async () => {
    budget = { ...budget, plafond_mensuel: null }
    const { user } = rendre()
    expect(await screen.findByText(/Tu peux en fixer un : 30,00 \$/)).toBeInTheDocument()
    expect(appels('plafond_mensuel_ecrire')).toHaveLength(0)
    await user.click(screen.getByRole('button', { name: 'fixer un plafond' }))
    expect(screen.getByLabelText('Plafond mensuel (en dollars)')).toHaveValue('30')
  })

  it('coffre indisponible : bandeau clair', async () => {
    vue = { ...vue, coffre_indisponible: 'Déverrouille ton trousseau.' }
    rendre()
    expect(await screen.findByText(/coffre de ton système n’est pas disponible/)).toBeInTheDocument()
    expect(screen.getByText(/Déverrouille ton trousseau/)).toBeInTheDocument()
  })

  it('avertissements repliables, dossier et recharger', async () => {
    vue = { ...vue, avertissements: [{ fichier: 'cassé.json', erreur: 'JSON invalide' }] }
    const { user } = rendre()
    expect(await screen.findByText(/1 fichier de fournisseur ignoré/)).toBeInTheDocument()
    expect(screen.getByText(/JSON invalide/)).toBeInTheDocument()
    expect(screen.getByText(/\/home\/a\/Champ Libre\/fournisseurs/)).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Recharger' }))
    expect(appels('fournisseurs_recharger')).toHaveLength(1)
  })

  it('outils non préparés : « Préparer maintenant » puis événement', async () => {
    generation = { pret: false, en_preparation: false }
    const { user } = rendre()
    await user.click(await screen.findByRole('button', { name: 'Préparer maintenant' }))
    expect(appels('generation_preparer')).toHaveLength(1)
    expect(screen.getByText(/Préparation des outils/)).toBeInTheDocument()
    act(() => ecouteurs.get('generation:preparation')?.({ payload: { etape: 'pret', message: 'Prêt.' } }))
    expect(await screen.findByText('Outils de génération prêts')).toBeInTheDocument()
  })

  it('la navigation de gauche ramène à Projets', async () => {
    const { user, onRetour } = rendre()
    await user.click(await screen.findByRole('link', { name: 'Projets' }))
    expect(onRetour).toHaveBeenCalled()
  })
})

describe('Réglages › Licences', () => {
  it('le sous-menu bascule vers Licences et revient aux fournisseurs', async () => {
    const { user } = rendre()
    await screen.findByRole('region', { name: 'Vidéo' })
    expect(screen.getByRole('link', { name: 'Fournisseurs et clés' })).toHaveAttribute('aria-current', 'page')
    await user.click(screen.getByRole('link', { name: 'Licences' }))
    expect(await screen.findByRole('heading', { level: 1, name: 'Licences' })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Licences' })).toHaveAttribute('aria-current', 'page')
    expect(screen.queryByRole('region', { name: 'Vidéo' })).toBeNull()
    expect(await screen.findByText('Les licences sont jointes à l’installeur.')).toBeInTheDocument()
    await user.click(screen.getByRole('link', { name: 'Fournisseurs et clés' }))
    expect(await screen.findByRole('region', { name: 'Vidéo' })).toBeInTheDocument()
  })
})
