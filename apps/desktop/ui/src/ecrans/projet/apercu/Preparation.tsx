import { Bouton } from '../../../composants/Bouton'
import type { EtatPreparation } from './useApercu'
import styles from './Preparation.module.css'

const NOMS: Record<string, string> = { node: 'Node', ffmpeg: 'FFmpeg', chrome: 'Chrome', hyperframes: 'HyperFrames' }

function mo(octets: number): string {
  const m = octets / (1024 * 1024)
  return `${m >= 10 ? Math.round(m) : m.toFixed(1).replace('.', ',')} Mo`
}

type Props = {
  etat: EtatPreparation
  onAnnuler: () => void
  onReessayer: () => void
}

/** Bandeau sobre : le rendu se prépare sur l'ordinateur, une seule fois. */
export function Preparation({ etat, onAnnuler, onReessayer }: Props) {
  if (etat.type === 'echec') {
    return (
      <div className={styles.bandeau} role="alert">
        <p className={styles.titre}>La préparation du rendu a échoué.</p>
        <p className={styles.detail}>{etat.message}</p>
        <div className={styles.actions}>
          <Bouton taille="petite" variante="principal" onClick={onReessayer}>
            Réessayer
          </Bouton>
        </div>
      </div>
    )
  }
  const connu = etat.total > 0
  const pct = connu ? Math.min(100, Math.round((etat.recus / etat.total) * 100)) : 0
  const composant = etat.composant ? NOMS[etat.composant] : null
  return (
    <div className={styles.bandeau} role="status">
      <p className={styles.titre}>Je prépare le rendu sur ton ordinateur (une seule fois).</p>
      <p className={styles.detail}>
        {composant ? `${composant} · ` : ''}
        {connu ? `${mo(etat.recus)} reçus sur ${mo(etat.total)}` : etat.message || 'en cours…'}
      </p>
      <div
        role="progressbar"
        aria-label="Préparation du rendu"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={connu ? pct : undefined}
        className={styles.piste}
      >
        <span className={styles.remplissage} style={{ width: `${connu ? pct : 30}%` }} />
      </div>
      <div className={styles.actions}>
        <Bouton taille="petite" onClick={onAnnuler}>
          Annuler
        </Bouton>
      </div>
    </div>
  )
}
