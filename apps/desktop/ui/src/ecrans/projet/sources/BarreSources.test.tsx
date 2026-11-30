import { describe, expect, it, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { source } from './fabrique'
import { BarreSources } from './BarreSources'

const fait = { etat: 'fait' } as const

describe('BarreSources', () => {
  it('ne montre rien quand tout est fini', () => {
    const { container } = render(
      <BarreSources sources={[source('sources/a.mp4', { import: fait, proxy: fait, transcription: fait })]} onAnnuler={vi.fn()} onRelancer={vi.fn()} />,
    )
    expect(container).toBeEmptyDOMElement()
  })

  it('montre la copie avec son pourcentage et permet d’annuler', async () => {
    const onAnnuler = vi.fn()
    render(<BarreSources sources={[source('sources/formation.mp4', { import: { etat: 'en_cours', fraction: 0.42 } })]} onAnnuler={onAnnuler} onRelancer={vi.fn()} />)
    expect(screen.getByText('formation.mp4')).toBeInTheDocument()
    expect(screen.getByText('Copie… 42 %')).toBeInTheDocument()
    expect(screen.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '42')
    await userEvent.click(screen.getByRole('button', { name: 'Annuler' }))
    expect(onAnnuler).toHaveBeenCalledWith('sources/formation.mp4')
  })

  it('dit l’étape de l’aperçu léger et celle de la transcription', () => {
    const { rerender } = render(
      <BarreSources sources={[source('sources/a.mp4', { import: fait, proxy: { etat: 'en_cours', fraction: 0.3 } })]} onAnnuler={vi.fn()} onRelancer={vi.fn()} />,
    )
    expect(screen.getByText('Copie légère pour l’aperçu… 30 %')).toBeInTheDocument()
    rerender(
      <BarreSources sources={[source('sources/a.mp4', { import: fait, proxy: fait, transcription: { etat: 'en_cours', fraction: 0.12 } })]} onAnnuler={vi.fn()} onRelancer={vi.fn()} />,
    )
    expect(screen.getByText('Transcription… 12 %')).toBeInTheDocument()
  })

  it('préfère le détail du moteur (téléchargement du modèle)', () => {
    render(
      <BarreSources
        sources={[source('sources/a.mp4', { import: fait, proxy: fait, transcription: { etat: 'en_cours', fraction: 0 }, detail: 'Téléchargement du modèle de transcription (182 Mo)' })]}
        onAnnuler={vi.fn()}
        onRelancer={vi.fn()}
      />,
    )
    expect(screen.getByText('Téléchargement du modèle de transcription (182 Mo)')).toBeInTheDocument()
  })

  it('compte les autres sources', () => {
    render(
      <BarreSources
        sources={[
          source('sources/a.mp4', { import: { etat: 'en_cours', fraction: 0.1 } }),
          source('sources/b.mp4'),
          source('sources/c.mp4'),
        ]}
        onAnnuler={vi.fn()}
        onRelancer={vi.fn()}
      />,
    )
    expect(screen.getByText('a.mp4')).toBeInTheDocument()
    expect(screen.getByText('+2')).toBeInTheDocument()
  })

  it('montre une erreur calmement avec Réessayer', async () => {
    const onRelancer = vi.fn()
    render(
      <BarreSources
        sources={[source('sources/a.mp4', { import: fait, transcription: { etat: 'erreur', message: 'Le son est illisible.' } })]}
        onAnnuler={vi.fn()}
        onRelancer={onRelancer}
      />,
    )
    expect(screen.getByRole('alert')).toHaveTextContent('a.mp4 : Le son est illisible.')
    expect(screen.queryByRole('button', { name: 'Annuler' })).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Réessayer' }))
    expect(onRelancer).toHaveBeenCalled()
  })
})
