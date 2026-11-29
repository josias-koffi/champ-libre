import { describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen } from '@testing-library/react'
import { Export, type PropsExport } from './Export'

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

  it('désactive les options « bientôt »', () => {
    render(<Export {...props()} />)
    expect(screen.getByRole('checkbox', { name: /Résumé écrit et transcription/ })).toBeDisabled()
    expect(screen.getByRole('checkbox', { name: /^Sous-titres/ })).toBeDisabled()
    expect(screen.getAllByText('bientôt')).toHaveLength(2)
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
})
