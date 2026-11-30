import { useState } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { Marque, ResultatEcoute, VueFournisseurs } from '../../types'
import { SectionVoix } from './Voix'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }))

const ecouteurs = new Map<string, (ev: { payload: unknown }) => void>()
const appels = (c: string) => vi.mocked(invoke).mock.calls.filter(([n]) => n === c)

function modele(id: string, voix: string[]) {
  return { id, nom: id, description: null, prix: '', gratuit: false, gratuit_jusqu_a: null, duree_min_s: null, duree_max_s: null, formats: [], voix }
}
function fournisseur(id: string, nom: string, voix: string[]) {
  return {
    id, nom, description: '', site: '', prix_verifies_le: '2026-11-30', libelle_cle: '', lien_cle: '', aide_cle: null,
    cle_presente: true, apercu_cle: null, modeles: [modele(`${id}/tts`, voix)],
  }
}
const vue = {
  usages: [
    {
      usage: 'voix', titre: 'Voix', voie_gratuite: {},
      fournisseurs: [fournisseur('google', 'Google Gemini TTS', ['Algieba', 'Puck']), fournisseur('autrefour', 'Autre Four', [])],
    },
  ],
  avertissements: [], coffre_indisponible: null, dossier_fichiers: null,
} as unknown as VueFournisseurs

const resultat = (suite: Partial<ResultatEcoute>): ResultatEcoute => ({
  accord_requis: false, devis: 0, detail: '', fournisseur: 'google', nom_fournisseur: 'Google Gemini TTS',
  modele: 'google/tts', nom_modele: 'tts', url: 'http://127.0.0.1:1/son.wav', depuis_cache: false, ...suite,
})

let ecoute: (args: Record<string, unknown>) => Promise<ResultatEcoute>

function Hote({ debut, onOuvrirReglages }: { debut: Marque['voix']; onOuvrirReglages?: () => void }) {
  const [marque, setMarque] = useState<Marque>({
    version: 1, nom: 'M', couleurs: [], polices: [], regles: [], voix: debut,
  })
  return (
    <>
      <SectionVoix marque={marque} onChange={(s) => setMarque((m) => ({ ...m, ...s }))} onOuvrirReglages={onOuvrirReglages} />
      <output data-testid="voix">{JSON.stringify(marque.voix)}</output>
    </>
  )
}

beforeEach(() => {
  vi.mocked(invoke).mockReset()
  ecouteurs.clear()
  vi.mocked(listen).mockImplementation((async (nom: string, cb: (ev: { payload: unknown }) => void) => {
    ecouteurs.set(nom, cb)
    return () => {}
  }) as never)
  ecoute = async () => resultat({})
  vi.mocked(invoke).mockImplementation((async (commande: string, args?: unknown) => {
    if (commande === 'fournisseurs_lister') return vue
    if (commande === 'voix_ecouter') return ecoute((args ?? {}) as Record<string, unknown>)
    return undefined
  }) as never)
})

describe('Voix de la marque', () => {
  it('choisit le fournisseur puis la voix dans les listes', async () => {
    const u = userEvent.setup()
    render(<Hote debut={undefined} />)
    await screen.findByRole('option', { name: 'Google Gemini TTS' })
    await u.selectOptions(screen.getByLabelText('Fournisseur de la voix'), 'google')
    await u.selectOptions(screen.getByLabelText('Nom de la voix'), 'Algieba')
    expect(screen.getByTestId('voix')).toHaveTextContent('{"fournisseur":"google","nom":"Algieba"}')
  })

  it('une voix sans liste connue reste un champ libre', async () => {
    const u = userEvent.setup()
    render(<Hote debut={{ fournisseur: 'autrefour', nom: '' }} />)
    await screen.findByRole('option', { name: 'Autre Four' })
    await u.type(screen.getByLabelText('Nom de la voix'), 'Zed')
    expect(screen.getByTestId('voix')).toHaveTextContent('"nom":"Zed"')
  })

  it('écoute gratuite : l’audio apparaît avec l’url, sans demander d’accord', async () => {
    const u = userEvent.setup()
    render(<Hote debut={{ fournisseur: 'google', nom: 'Algieba' }} />)
    await screen.findByRole('option', { name: 'Google Gemini TTS' })
    await u.click(screen.getByRole('button', { name: 'Écouter' }))
    const audio = await screen.findByLabelText('Écoute de la voix Algieba')
    expect(audio).toHaveAttribute('src', 'http://127.0.0.1:1/son.wav')
    expect(appels('voix_ecouter')).toHaveLength(1)
    expect(appels('voix_ecouter')[0][1]).toMatchObject({ fournisseur: 'google', voix: 'Algieba', accepter: false })
  })

  it('écoute payante : demande l’accord, rappelle avec accepter, ou annule', async () => {
    const u = userEvent.setup()
    ecoute = async (a) => (a.accepter ? resultat({ devis: 1000 }) : resultat({ accord_requis: true, devis: 1000, url: null }))
    render(<Hote debut={{ fournisseur: 'google', nom: 'Algieba' }} />)
    await screen.findByRole('option', { name: 'Google Gemini TTS' })
    await u.click(screen.getByRole('button', { name: 'Écouter' }))
    expect(await screen.findByText(/Écouter coûte 0,001 \$/)).toBeInTheDocument()
    expect(screen.queryByLabelText('Écoute de la voix Algieba')).not.toBeInTheDocument()
    await u.click(screen.getByRole('button', { name: 'Annuler' }))
    expect(screen.queryByText(/Écouter coûte/)).not.toBeInTheDocument()
    await u.click(screen.getByRole('button', { name: 'Écouter' }))
    await u.click(await screen.findByRole('button', { name: 'Écouter quand même' }))
    expect(await screen.findByLabelText('Écoute de la voix Algieba')).toBeInTheDocument()
    const derniers = appels('voix_ecouter').map(([, a]) => (a as { accepter: boolean }).accepter)
    expect(derniers).toEqual([false, false, true])
  })

  it('affiche la préparation des outils pendant l’attente', async () => {
    const u = userEvent.setup()
    let fin: (r: ResultatEcoute) => void = () => {}
    ecoute = () => new Promise((r) => (fin = r))
    render(<Hote debut={{ fournisseur: 'google', nom: 'Algieba' }} />)
    await screen.findByRole('option', { name: 'Google Gemini TTS' })
    await u.click(screen.getByRole('button', { name: 'Écouter' }))
    act(() => ecouteurs.get('generation:preparation')?.({ payload: { etape: 'installation', message: '…' } }))
    expect(await screen.findByText('Préparation des outils de génération (une seule fois)…')).toBeInTheDocument()
    await act(async () => fin(resultat({})))
    await screen.findByLabelText('Écoute de la voix Algieba')
  })

  it('clé manquante : message clair et lien vers les réglages', async () => {
    const u = userEvent.setup()
    const ouvrir = vi.fn()
    ecoute = async () => {
      throw {
        genre: 'cle_manquante',
        message: "Aucune clé n'est rangée pour Google Gemini TTS : ajoute-la d'abord (réglages des fournisseurs).",
        fournisseur: 'google',
      }
    }
    render(<Hote debut={{ fournisseur: 'google', nom: 'Algieba' }} onOuvrirReglages={ouvrir} />)
    await screen.findByRole('option', { name: 'Google Gemini TTS' })
    await u.click(screen.getByRole('button', { name: 'Écouter' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Ajoute une clé Google Gemini TTS dans Réglages › Fournisseurs et clés.')
    await u.click(screen.getByRole('button', { name: 'Ouvrir les réglages' }))
    expect(ouvrir).toHaveBeenCalled()
  })

  it('plafond atteint : le message de l’app est affiché tel quel', async () => {
    const u = userEvent.setup()
    ecoute = async () => {
      throw { genre: 'plafond', message: 'Le plafond mensuel est atteint.', fournisseur: 'google' }
    }
    render(<Hote debut={{ fournisseur: 'google', nom: 'Algieba' }} />)
    await screen.findByRole('option', { name: 'Google Gemini TTS' })
    await u.click(screen.getByRole('button', { name: 'Écouter' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Le plafond mensuel est atteint.')
  })

  it('une erreur de genre autre n’ouvre pas les réglages, même si le texte parle de clé', async () => {
    const u = userEvent.setup()
    ecoute = async () => {
      throw { genre: 'autre', message: "Aucune clé n'est valide pour cette voix.", fournisseur: null }
    }
    render(<Hote debut={{ fournisseur: 'google', nom: 'Algieba' }} onOuvrirReglages={vi.fn()} />)
    await screen.findByRole('option', { name: 'Google Gemini TTS' })
    await u.click(screen.getByRole('button', { name: 'Écouter' }))
    expect(await screen.findByRole('alert')).toHaveTextContent("Aucune clé n'est valide pour cette voix.")
    expect(screen.queryByRole('button', { name: 'Ouvrir les réglages' })).toBeNull()
  })

  it('garde une valeur inconnue sans la perdre', async () => {
    render(<Hote debut={{ fournisseur: 'Fournisseur maison', nom: 'Zoé' }} />)
    await screen.findByRole('option', { name: 'Google Gemini TTS' })
    expect(screen.getByLabelText('Fournisseur de la voix')).toHaveValue('__autre')
    expect(screen.getByLabelText('Nom du fournisseur')).toHaveValue('Fournisseur maison')
    expect(screen.getByLabelText('Nom de la voix')).toHaveValue('Zoé')
    expect(screen.getByRole('button', { name: 'Écouter' })).toBeDisabled()
    expect(screen.getByTestId('voix')).toHaveTextContent('{"fournisseur":"Fournisseur maison","nom":"Zoé"}')
  })

  it('garde une voix hors liste du fournisseur connu', async () => {
    render(<Hote debut={{ fournisseur: 'Google Gemini TTS', nom: 'Vieille' }} />)
    await waitFor(() => expect(screen.getByLabelText('Fournisseur de la voix')).toHaveValue('google'))
    expect(screen.getByRole('option', { name: 'Vieille (hors liste)' })).toBeInTheDocument()
  })
})
