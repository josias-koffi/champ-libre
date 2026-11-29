import { Bouton } from '../../../composants/Bouton'
import type { Format } from '../../../types'
import type { EtatEssai } from './useRendu'
import styles from './EssaiCourt.module.css'

const ETAPES: Record<string, string> = {
  preparation: 'préparation',
  capture: 'capture des images',
  encodage: 'encodage',
  fini: 'terminé',
  echec: 'échec',
}

type Props = {
  format: Format
  etat: EtatEssai
  /** Une vidéo est lue à la place de la composition. */
  lectureVideo: boolean
  onLancer: () => void
  onAnnuler: () => void
  onRevenirComposition: () => void
}

/** « Faire un essai de 10 s » : gratuit, rendu sur l'ordinateur ; l'avancement reste discret. */
export function EssaiCourt({ format, etat, lectureVideo, onLancer, onAnnuler, onRevenirComposition }: Props) {
  if (etat.type === 'en_cours') {
    const p = etat.progression
    const pct = p?.fraction === undefined ? null : Math.round(Math.min(1, Math.max(0, p.fraction)) * 100)
    return (
      <div className={styles.essai}>
        <span className={styles.etat} role="status">
          Essai en {etat.format}
          {p ? ` · ${ETAPES[p.etape] ?? p.etape}` : ' · démarrage'}
          {pct === null ? '' : ` · ${pct} %`}
        </span>
        <Bouton taille="petite" variante="discret" onClick={onAnnuler}>
          Annuler l’essai
        </Bouton>
      </div>
    )
  }
  return (
    <div className={styles.essai}>
      <Bouton taille="petite" variante="principal" onClick={onLancer}>
        Faire un essai de 10 s
      </Bouton>
      {lectureVideo ? (
        <Bouton taille="petite" onClick={onRevenirComposition}>
          Revenir à la composition
        </Bouton>
      ) : (
        <span className={styles.aide}>gratuit · rendu sur ton ordinateur · {format}</span>
      )}
      {etat.type === 'erreur' && (
        <span role="alert" className={styles.erreur}>
          {etat.message}
        </span>
      )}
    </div>
  )
}
