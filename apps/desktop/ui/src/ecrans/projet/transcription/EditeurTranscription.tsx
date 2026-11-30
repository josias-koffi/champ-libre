/** Éditeur de la transcription d'une source (lot L4, tâche L4.12) : squelette, remplacé par la tâche. */
export type PropsEditeurTranscription = {
  /** Chemin relatif du projet. */
  projet: string
  /** Source dont on corrige la transcription, ex. `sources/formation.mp4`. */
  source: string
  onFermer: () => void
}

export function EditeurTranscription({ source, onFermer }: PropsEditeurTranscription) {
  return (
    <div role="dialog" aria-label={`Transcription de ${source}`}>
      <button type="button" onClick={onFermer}>
        Fermer
      </button>
    </div>
  )
}
