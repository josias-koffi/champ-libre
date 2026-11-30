import { LienNav } from '../../composants/LienNav'
import { Logo } from '../../composants/Logo'
import { Fournisseurs } from './Fournisseurs'
import styles from './Reglages.module.css'

type Props = {
  /** Retour à l'écran Projets. */
  onRetour: () => void
  onOuvrirMarques?: () => void
  /** Ouvre l'écran Templates. */
  onOuvrirTemplates?: () => void
}

/**
 * Écran « Réglages » : même barre de gauche que Projets et Marques, sous-menu des réglages, contenu qui défile.
 * Dans ce lot, seule la page « Fournisseurs et clés » existe : les autres entrées arrivent plus tard.
 */
export default function Reglages({ onRetour, onOuvrirMarques, onOuvrirTemplates }: Props) {
  return (
    <div className={styles.page}>
      <nav className={styles.barre} aria-label="Navigation principale">
        <Logo />
        <div className={styles.liens}>
          <LienNav
            href="#projets"
            icone="dossier"
            libelle="Projets"
            onClick={(e) => {
              e.preventDefault()
              onRetour()
            }}
          />
          <LienNav
            href="#marques"
            icone="marques"
            libelle="Marques"
            onClick={(e) => {
              e.preventDefault()
              onOuvrirMarques?.()
            }}
          />
          <LienNav
            href="#templates"
            icone="templates"
            libelle="Templates"
            onClick={(e) => {
              e.preventDefault()
              onOuvrirTemplates?.()
            }}
          />
          <LienNav href="#reglages" icone="reglages" libelle="Réglages" actif onClick={(e) => e.preventDefault()} />
        </div>
        <nav className={styles.sousMenu} aria-label="Réglages">
          <h2 className={styles.etiquette}>Réglages</h2>
          <a href="#fournisseurs" className={styles.sousLien} aria-current="page" onClick={(e) => e.preventDefault()}>
            Fournisseurs et clés
          </a>
        </nav>
      </nav>
      <main className={styles.principal}>
        <Fournisseurs />
      </main>
    </div>
  )
}
