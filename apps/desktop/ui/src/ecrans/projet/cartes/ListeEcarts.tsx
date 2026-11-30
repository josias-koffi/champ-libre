import { useMemo } from 'react'
import type { Ecart } from '../../../types'
import { PastilleCouleur } from '../../../composants/PastilleCouleur'
import styles from './Carte.module.css'

type Groupe = { cle: string; ecart: Ecart; emplacements: Ecart[] }

/** Les écarts regroupés par valeur (une couleur ou une police), dans l'ordre d'apparition. */
export function grouperEcarts(ecarts: Ecart[]): Groupe[] {
  const groupes = new Map<string, Groupe>()
  for (const e of ecarts) {
    const cle = `${e.genre}|${e.valeur_normalisee}`
    const g = groupes.get(cle)
    if (g) g.emplacements.push(e)
    else groupes.set(cle, { cle, ecart: e, emplacements: [e] })
  }
  return [...groupes.values()]
}

export function phraseEcarts(n: number): string {
  return `${n} ${n > 1 ? 'écarts' : 'écart'}`
}

function emplacement(e: Ecart): string {
  return e.fichier ? `${e.fichier}, ligne ${e.ligne}` : `ligne ${e.ligne}`
}

/** La liste des écarts à la charte, groupée par valeur : pastille ou nom, endroits, suggestion. */
export function ListeEcarts({ ecarts }: { ecarts: Ecart[] }) {
  const groupes = useMemo(() => grouperEcarts(ecarts), [ecarts])
  return (
    <ul className={styles.ecarts} aria-label="Écarts à la charte">
      {groupes.map((g) => {
        const suggestion = g.emplacements.find((e) => e.suggestion)?.suggestion
        const couleur = g.ecart.genre === 'couleur'
        return (
          <li key={g.cle} className={styles.groupeEcart}>
            <div className={styles.valeurEcart}>
              {couleur && <PastilleCouleur hex={g.ecart.valeur_normalisee} />}
              <span className={couleur ? styles.mono : styles.nomPolice}>
                {couleur ? g.ecart.valeur_normalisee : g.ecart.valeur_normalisee || g.ecart.valeur}
              </span>
              <span className={styles.compte}>
                {g.emplacements.length} {g.emplacements.length > 1 ? 'endroits' : 'endroit'}
              </span>
            </div>
            <ul className={styles.endroits}>
              {g.emplacements.map((e, i) => (
                <li key={i}>{emplacement(e)}</li>
              ))}
            </ul>
            {suggestion && <p className={styles.suggestion}>la plus proche : {suggestion}</p>}
          </li>
        )
      })}
    </ul>
  )
}
