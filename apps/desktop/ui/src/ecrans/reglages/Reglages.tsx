import { useState } from 'react'
import { LienNav } from '../../composants/LienNav'
import { Logo } from '../../composants/Logo'
import { Fournisseurs } from './Fournisseurs'
import { Licences } from './Licences'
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
 * Deux pages : « Fournisseurs et clés » (par défaut) et « Licences ».
 */
export default function Reglages({ onRetour, onOuvrirMarques, onOuvrirTemplates }: Props) {
  const [page, setPage] = useState<'fournisseurs' | 'licences'>('fournisseurs')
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
          <a
            href="#fournisseurs"
            className={styles.sousLien}
            aria-current={page === 'fournisseurs' ? 'page' : undefined}
            onClick={(e) => {
              e.preventDefault()
              setPage('fournisseurs')
            }}
          >
            Fournisseurs et clés
          </a>
          <a
            href="#licences"
            className={styles.sousLien}
            aria-current={page === 'licences' ? 'page' : undefined}
            onClick={(e) => {
              e.preventDefault()
              setPage('licences')
            }}
          >
            Licences
          </a>
        </nav>
      </nav>
      <main className={styles.principal}>
        {page === 'licences' ? <Licences /> : <Fournisseurs />}
      </main>
    </div>
  )
}
