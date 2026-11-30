import type { EtatSource } from '../../../types/EtatSource'
import { resumer } from './avancement'
import styles from './BarreSources.module.css'

type Props = {
  sources: EtatSource[]
  /** Message d'une commande qui a échoué. */
  erreur?: string | null
  onAnnuler: (chemin: string) => void
  onRelancer: () => void
}

/** Ligne fine : où en est le traitement des sources déposées. Rien quand tout est fini. */
export function BarreSources({ sources, erreur, onAnnuler, onRelancer }: Props) {
  const { courante, autres, erreurs } = resumer(sources)
  if (!courante && erreurs.length === 0 && !erreur) return null

  return (
    <div className={styles.barre}>
      {courante && (
        <div className={styles.ligne} role="status" aria-label="Avancement des sources">
          <span className={styles.nom} title={courante.chemin}>
            {courante.nom}
          </span>
          <span className={styles.etape}>{courante.libelle}</span>
          {autres > 0 && <span className={styles.autres}>+{autres}</span>}
          <button type="button" className={styles.lien} onClick={() => onAnnuler(courante.chemin)}>
            Annuler
          </button>
          <div
            className={styles.piste}
            role="progressbar"
            aria-label={`Avancement de ${courante.nom}`}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={courante.fraction === null ? undefined : Math.round(courante.fraction * 100)}
          >
            <div
              className={`${styles.remplissage} ${courante.fraction === null ? styles.indetermine : ''}`}
              style={courante.fraction === null ? undefined : { width: `${Math.round(courante.fraction * 100)}%` }}
            />
          </div>
        </div>
      )}
      {(erreurs.length > 0 || erreur) && (
        <div className={`${styles.ligne} ${styles.ligneErreur}`} role="alert">
          <span className={styles.etape}>
            {erreur ?? (erreurs.length === 1 ? `${erreurs[0].nom} : ${erreurs[0].message}` : `${erreurs.length} sources n’ont pas abouti.`)}
          </span>
          {erreurs.length > 0 && (
            <button type="button" className={styles.lien} onClick={onRelancer}>
              Réessayer
            </button>
          )}
        </div>
      )}
    </div>
  )
}
