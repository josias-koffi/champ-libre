import { describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { invoke } from '@tauri-apps/api/core'
import type { RapportControle } from '../../../types'
import { Export, type PropsExport } from './Export'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

function props(surcharge: Partial<PropsExport> = {}): PropsExport {
  return {
    nomProjet: 'Formation onboarding',
    prochaineVersion: 3,
    dureeS: 176,
    formatsProjet: ['16:9', '9:16'],
    estimer: () => 240,
    etat: { type: 'choix' },
    onExporter: vi.fn(),
    onAnnuler: vi.fn(),
    onOuvrirDossier: vi.fn(),
    onFermer: vi.fn(),
    ...surcharge,
  }
}

describe('Export', () => {
  it('coche les formats du projet et affiche le sous-titre', () => {
    render(<Export {...props()} />)
    expect(screen.getByRole('dialog', { name: 'Exporter' })).toBeInTheDocument()
    expect(screen.getByText('Formation onboarding · version 3 · 2:56')).toBeInTheDocument()
    expect(screen.getByRole('checkbox', { name: /16:9/ })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: /9:16/ })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: /1:1/ })).not.toBeChecked()
    expect(screen.getByText('vers rendus / v3 /')).toBeInTheDocument()
  })

  it('envoie la demande exacte', () => {
    const p = props()
    render(<Export {...p} />)
    fireEvent.click(screen.getByRole('button', { name: 'Exporter 2 fichiers' }))
    expect(p.onExporter).toHaveBeenCalledWith({ genre: { type: 'complet' }, formats: ['16:9', '9:16'], qualite: 'hd1080' })
  })

  it('désactive le bouton sans format', () => {
    render(<Export {...props({ formatsProjet: [] })} />)
    expect(screen.getByRole('button', { name: 'Exporter' })).toBeDisabled()
    expect(screen.getByText('choisis au moins un format')).toBeInTheDocument()
  })

  it('affiche l’estimation', () => {
    render(<Export {...props()} />)
    expect(screen.getByText('≈ 4 min sur ton ordinateur · gratuit')).toBeInTheDocument()
  })

  it('refuse 4K avec 4:5, dans les deux sens', () => {
    render(<Export {...props()} />)
    fireEvent.click(screen.getByRole('checkbox', { name: /4:5/ }))
    expect(screen.getByRole('radio', { name: '4K' })).toBeDisabled()
    expect(screen.getByText(/La 4K n’est pas disponible en 4:5/)).toBeInTheDocument()
    fireEvent.click(screen.getByRole('checkbox', { name: /4:5/ }))
    fireEvent.click(screen.getByRole('radio', { name: '4K' }))
    expect(screen.getByRole('checkbox', { name: /4:5/ })).toBeDisabled()
    expect(screen.getByText(/Le 4:5 n’est pas disponible en 4K/)).toBeInTheDocument()
  })

  it('Échap ferme à l’étape choix seulement', () => {
    const p = props()
    const { rerender } = render(<Export {...p} />)
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' })
    expect(p.onFermer).toHaveBeenCalledTimes(1)
    rerender(<Export {...p} etat={{ type: 'en_cours', progressions: [] }} />)
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' })
    expect(p.onFermer).toHaveBeenCalledTimes(1)
  })

  it('rend la progression et permet d’annuler', () => {
    const p = props({
      etat: {
        type: 'en_cours',
        progressions: [
          { format: '16:9', etape: 'encodage', fraction: 0.5 },
          { format: '9:16', etape: 'preparation' },
        ],
      },
    })
    render(<Export {...p} />)
    const barre = screen.getByRole('progressbar', { name: 'Format 16:9' })
    expect(barre).toHaveAttribute('aria-valuenow', '50')
    expect(screen.getByText('Encodage')).toBeInTheDocument()
    expect(screen.getByText('Préparation')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Annuler' }))
    expect(p.onAnnuler).toHaveBeenCalled()
  })

  it('affiche le résultat et ouvre le dossier', () => {
    const p = props({
      etat: {
        type: 'fini',
        resultat: {
          type: 'version',
          numero: 3,
          cree_le: '2026-11-28',
          origine: 'rendu',
          fichiers: [{ format: '16:9', fichier: 'video-16x9.mp4' }],
        },
      },
    })
    render(<Export {...p} />)
    expect(screen.getByRole('dialog', { name: 'Version 3 prête' })).toBeInTheDocument()
    expect(screen.getByText('video-16x9.mp4')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Ouvrir le dossier' }))
    expect(p.onOuvrirDossier).toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: 'Fermer' }))
    expect(p.onFermer).toHaveBeenCalled()
  })

  it('affiche l’erreur et permet de réessayer', () => {
    const p = props({ etat: { type: 'erreur', message: 'Chrome introuvable' } })
    render(<Export {...p} />)
    expect(screen.getByRole('alert')).toHaveTextContent('Chrome introuvable')
    fireEvent.click(screen.getByRole('button', { name: 'Réessayer' }))
    expect(p.onAnnuler).toHaveBeenCalled()
  })

  describe('sous-titres', () => {
    it('est grisé, avec son aide, quand aucune vidéo n’est transcrite', () => {
      render(<Export {...props()} />)
      expect(screen.getByText('Aucune vidéo transcrite dans ce projet')).toBeInTheDocument()
      expect(screen.getByRole('radio', { name: 'Incrustés' })).toBeDisabled()
      expect(screen.getByRole('radio', { name: 'Sans' })).toHaveAttribute('aria-checked', 'true')
    })

    it('part de « Sans » et envoie le mode choisi', () => {
      const p = props({ transcrit: true })
      render(<Export {...p} />)
      expect(screen.getByText('Tirés de la transcription corrigée')).toBeInTheDocument()
      expect(screen.getByRole('radio', { name: 'Sans' })).toHaveAttribute('aria-checked', 'true')
      fireEvent.click(screen.getByRole('radio', { name: 'Fichier .srt' }))
      fireEvent.click(screen.getByRole('button', { name: 'Exporter 2 fichiers' }))
      expect(p.onExporter).toHaveBeenCalledWith({
        genre: { type: 'complet' },
        formats: ['16:9', '9:16'],
        qualite: 'hd1080',
        sous_titres: 'fichier',
      })
    })

    it('envoie les trois modes', () => {
      for (const [libelle, mode] of [['Incrustés', 'incrustes'], ['Les deux', 'les_deux']] as const) {
        const p = props({ transcrit: true })
        const { unmount } = render(<Export {...p} />)
        fireEvent.click(screen.getByRole('radio', { name: libelle }))
        fireEvent.click(screen.getByRole('button', { name: 'Exporter 2 fichiers' }))
        expect(vi.mocked(p.onExporter).mock.calls[0][0].sous_titres).toBe(mode)
        unmount()
      }
    })
  })

  describe('en plus', () => {
    it('envoie transcription: true quand le résumé est coché', () => {
      const p = props()
      render(<Export {...p} />)
      fireEvent.click(screen.getByRole('checkbox', { name: 'Résumé écrit et transcription' }))
      fireEvent.click(screen.getByRole('button', { name: 'Exporter 2 fichiers' }))
      expect(p.onExporter).toHaveBeenCalledWith({
        genre: { type: 'complet' },
        formats: ['16:9', '9:16'],
        qualite: 'hd1080',
        transcription: true,
      })
    })

    it('cache le bloc des clips quand il n’y en a pas', () => {
      render(<Export {...props()} />)
      expect(screen.queryByText(/Clips ·/)).toBeNull()
    })

    it('liste les clips, tous cochés, et en tient compte dans le compteur, l’estimation et la demande', () => {
      const estimer = vi.fn(() => 120)
      const p = props({ clips: ['intro', 'teaser'], estimer })
      render(<Export {...p} />)
      expect(screen.getByText('Clips · 2')).toBeInTheDocument()
      expect(screen.getByRole('checkbox', { name: 'intro' })).toBeChecked()
      expect(screen.getByRole('checkbox', { name: 'teaser' })).toBeChecked()
      expect(screen.getByRole('button', { name: 'Exporter 4 fichiers' })).toBeInTheDocument()
      expect(estimer).toHaveBeenLastCalledWith(expect.objectContaining({ clips: ['intro', 'teaser'] }))

      fireEvent.click(screen.getByRole('checkbox', { name: 'teaser' }))
      expect(screen.getByRole('button', { name: 'Exporter 3 fichiers' })).toBeInTheDocument()
      fireEvent.click(screen.getByRole('button', { name: 'Exporter 3 fichiers' }))
      expect(p.onExporter).toHaveBeenCalledWith({
        genre: { type: 'complet' },
        formats: ['16:9', '9:16'],
        qualite: 'hd1080',
        clips: ['intro'],
      })
    })
  })

  it('affiche le nom du clip en cours', () => {
    render(
      <Export
        {...props({
          etat: {
            type: 'en_cours',
            progressions: [
              { format: '16:9', etape: 'fini' },
              { format: '9:16', clip: 'teaser', etape: 'capture', fraction: 0.4 },
            ],
          },
        })}
      />,
    )
    expect(screen.getByText('Clip teaser · 9:16')).toBeInTheDocument()
    expect(screen.getByRole('progressbar', { name: 'Clip teaser, format 9:16' })).toHaveAttribute('aria-valuenow', '40')
  })

  it('à la fin : avertissements, annexes et ligne sur le résumé', () => {
    render(
      <Export
        {...props({
          resume: 'pas_de_session',
          etat: {
            type: 'fini',
            resultat: {
              type: 'version',
              numero: 3,
              cree_le: '2026-11-28',
              origine: 'rendu',
              fichiers: [{ format: '16:9', fichier: 'video-16x9.mp4' }],
              annexes: ['video-16x9.srt', 'transcriptions/a.txt'],
              avertissements: ['sous-titres partiels : sources/x.mp4 n’est pas transcrite'],
            },
          },
        })}
      />,
    )
    expect(screen.getByText('video-16x9.srt')).toBeInTheDocument()
    expect(screen.getByText('transcriptions/a.txt')).toBeInTheDocument()
    expect(screen.getByRole('list', { name: 'À savoir' })).toHaveTextContent('sous-titres partiels : sources/x.mp4 n’est pas transcrite')
    expect(screen.getByRole('status')).toHaveTextContent('Pas d’agent en ce moment')
    expect(screen.queryByRole('alert')).toBeNull()
  })
})

describe('Export : image et carrousel', () => {
  it('ne propose rien sans composition', () => {
    render(<Export {...props({ image: false, carrousel: false })} />)
    expect(screen.queryByRole('checkbox', { name: /^Image/ })).toBeNull()
    expect(screen.queryByRole('checkbox', { name: /^Carrousel/ })).toBeNull()
  })

  it('propose les deux cases, cochées, et les met dans la demande', () => {
    const p = props({ image: true, carrousel: true })
    render(<Export {...p} />)
    expect(screen.getByRole('checkbox', { name: /^Image/ })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: /^Carrousel/ })).toBeChecked()
    fireEvent.click(screen.getByRole('button', { name: 'Exporter 4 fichiers' }))
    expect(p.onExporter).toHaveBeenCalledWith({
      genre: { type: 'complet' },
      formats: ['16:9', '9:16'],
      qualite: 'hd1080',
      image: true,
      carrousel: true,
    })
  })

  it('une case décochée sort de la demande', () => {
    const p = props({ image: true, carrousel: true })
    render(<Export {...p} />)
    fireEvent.click(screen.getByRole('checkbox', { name: /^Image/ }))
    fireEvent.click(screen.getByRole('button', { name: 'Exporter 3 fichiers' }))
    expect(p.onExporter).toHaveBeenCalledWith({ genre: { type: 'complet' }, formats: ['16:9', '9:16'], qualite: 'hd1080', carrousel: true })
  })

  it('résume la campagne et la coche d’un clic', () => {
    const p = props({ image: true, carrousel: true })
    render(<Export {...p} />)
    expect(screen.getByRole('heading', { name: 'Toute la campagne' })).toBeInTheDocument()
    expect(screen.getByText('4 pièces : 16:9, 9:16, image, carrousel')).toBeInTheDocument()
    // Tout est déjà coché : le bouton le dit.
    expect(screen.getByRole('button', { name: 'Toute la campagne est cochée' })).toBeDisabled()
    fireEvent.click(screen.getByRole('checkbox', { name: /^Image/ }))
    fireEvent.click(screen.getByRole('checkbox', { name: /^Carrousel/ }))
    fireEvent.click(screen.getByRole('checkbox', { name: /9:16/ }))
    fireEvent.click(screen.getByRole('button', { name: 'Tout cocher' }))
    expect(screen.getByRole('checkbox', { name: /^Image/ })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: /^Carrousel/ })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: /9:16/ })).toBeChecked()
    fireEvent.click(screen.getByRole('button', { name: 'Exporter 4 fichiers' }))
    expect(p.onExporter).toHaveBeenCalledWith({
      genre: { type: 'complet' },
      formats: ['16:9', '9:16'],
      qualite: 'hd1080',
      image: true,
      carrousel: true,
    })
  })

  it('« Tout cocher » repasse en 1080p quand la campagne a du 4:5', () => {
    render(<Export {...props({ formatsProjet: ['16:9', '4:5'], image: true })} />)
    fireEvent.click(screen.getByRole('checkbox', { name: /4:5/ }))
    fireEvent.click(screen.getByRole('radio', { name: '4K' }))
    fireEvent.click(screen.getByRole('button', { name: 'Tout cocher' }))
    expect(screen.getByRole('radio', { name: '1080p' })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: /4:5/ })).toBeChecked()
  })

  it('pas de résumé de campagne sans image ni carrousel', () => {
    render(<Export {...props({ image: false, carrousel: false })} />)
    expect(screen.queryByRole('heading', { name: 'Toute la campagne' })).toBeNull()
  })

  it('on peut exporter l’image seule, sans vidéo', () => {
    const p = props({ formatsProjet: [], image: true, carrousel: false })
    render(<Export {...p} />)
    fireEvent.click(screen.getByRole('button', { name: 'Exporter 1 fichier' }))
    expect(p.onExporter).toHaveBeenCalledWith({ genre: { type: 'complet' }, formats: [], qualite: 'hd1080', image: true })
  })

  it('demande au projet ce qui existe quand l’appelant ne le dit pas', async () => {
    vi.mocked(invoke).mockReset()
    vi.mocked(invoke).mockImplementation(async (c: string) => (c === 'clips_lister' ? { clips: [], image: true, carrousel: false } : null))
    render(<Export {...props({ projet: 'Formation' })} />)
    expect(await screen.findByRole('checkbox', { name: /^Image/ })).toBeChecked()
    expect(screen.queryByRole('checkbox', { name: /^Carrousel/ })).toBeNull()
    expect(invoke).toHaveBeenCalledWith('clips_lister', { projet: 'Formation' })
  })

  it('la progression nomme l’image et le carrousel', () => {
    render(
      <Export
        {...props({
          etat: {
            type: 'en_cours',
            progressions: [
              { format: '1:1', clip: 'piece:image', etape: 'fini' },
              { format: '4:5', clip: 'piece:carrousel', etape: 'capture', fraction: 0.1 },
            ],
          },
        })}
      />,
    )
    expect(screen.getByText('Image · 1:1')).toBeInTheDocument()
    expect(screen.getByRole('progressbar', { name: 'Carrousel, format 4:5' })).toHaveAttribute('aria-valuenow', '10')
  })
})

describe('Export : contrôle de la charte', () => {
  const RAPPORT: RapportControle = {
    fichiers_controles: ['scenes/a.html'],
    ecarts: [{ genre: 'couleur', valeur: '#f00', valeur_normalisee: '#ff0000', fichier: 'scenes/a.html', ligne: 4, suggestion: 'Tungstène #e9a23b' }],
  }
  const DEMANDE = { genre: { type: 'complet' }, formats: ['16:9', '9:16'], qualite: 'hd1080' }

  function repondre(charte: () => Promise<unknown>) {
    vi.mocked(invoke).mockReset()
    vi.mocked(invoke).mockImplementation(async (c: string) => {
      if (c === 'charte_controler') return charte()
      return null
    })
  }

  it('exporte directement sans marque', async () => {
    repondre(async () => null)
    const p = props({ projet: 'Clients/Nova' })
    render(<Export {...p} />)
    fireEvent.click(screen.getByRole('button', { name: 'Exporter 2 fichiers' }))
    await waitFor(() => expect(p.onExporter).toHaveBeenCalledWith(DEMANDE))
    expect(invoke).toHaveBeenCalledWith('charte_controler', { projet: 'Clients/Nova' })
  })

  it('exporte directement sans écart', async () => {
    repondre(async () => ({ ecarts: [], fichiers_controles: ['a'] }))
    const p = props({ projet: 'P' })
    render(<Export {...p} />)
    fireEvent.click(screen.getByRole('button', { name: 'Exporter 2 fichiers' }))
    await waitFor(() => expect(p.onExporter).toHaveBeenCalledTimes(1))
  })

  it('montre les écarts et n’exporte pas avant la décision', async () => {
    repondre(async () => RAPPORT)
    const p = props({ projet: 'P' })
    render(<Export {...p} />)
    fireEvent.click(screen.getByRole('button', { name: 'Exporter 2 fichiers' }))
    expect(await screen.findByText('scenes/a.html, ligne 4')).toBeInTheDocument()
    expect(screen.getByText('la plus proche : Tungstène #e9a23b')).toBeInTheDocument()
    expect(p.onExporter).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: 'Exporter quand même' }))
    expect(p.onExporter).toHaveBeenCalledWith(DEMANDE)
  })

  it('« Corriger d’abord » prévient l’agent et n’exporte pas', async () => {
    repondre(async () => RAPPORT)
    const p = props({ projet: 'P' })
    const recu: string[] = []
    const ecoute = (e: Event) => recu.push((e as CustomEvent<{ texte: string }>).detail.texte)
    window.addEventListener('champ:message-personne', ecoute)
    render(<Export {...p} />)
    fireEvent.click(screen.getByRole('button', { name: 'Exporter 2 fichiers' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Corriger d’abord' }))
    await waitFor(() => expect(p.onFermer).toHaveBeenCalled())
    window.removeEventListener('champ:message-personne', ecoute)
    expect(invoke).toHaveBeenCalledWith('agent_envoyer', { projet: 'P', texte: expect.stringContaining('scenes/a.html, ligne 4') })
    expect(recu).toHaveLength(1)
    expect(p.onExporter).not.toHaveBeenCalled()
  })

  it('une erreur du contrôle n’empêche pas l’export', async () => {
    repondre(async () => {
      throw new Error('boom')
    })
    const p = props({ projet: 'P' })
    render(<Export {...p} />)
    fireEvent.click(screen.getByRole('button', { name: 'Exporter 2 fichiers' }))
    await waitFor(() => expect(p.onExporter).toHaveBeenCalledTimes(1))
  })

  it('sans chemin de projet, pas de contrôle', () => {
    vi.mocked(invoke).mockReset()
    const p = props()
    render(<Export {...p} />)
    fireEvent.click(screen.getByRole('button', { name: 'Exporter 2 fichiers' }))
    expect(p.onExporter).toHaveBeenCalledTimes(1)
    expect(invoke).not.toHaveBeenCalled()
  })
})
