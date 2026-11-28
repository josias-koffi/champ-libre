import { useEffect, useState } from 'react'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { estMac } from './systeme'
import styles from './BarreFenetre.module.css'

type Props = {
  /** Remplace la détection du système (tests). */
  mac?: boolean
}

function fenetre() {
  try {
    return getCurrentWindow()
  } catch {
    return null
  }
}

const trait = {
  width: 12,
  height: 12,
  viewBox: '0 0 12 12',
  fill: 'none',
  stroke: 'currentColor',
  strokeWidth: 1,
  strokeLinecap: 'round' as const,
  strokeLinejoin: 'round' as const,
  'aria-hidden': true,
}

function BoutonsFenetre() {
  const [agrandie, setAgrandie] = useState(false)

  useEffect(() => {
    const f = fenetre()
    if (!f) return
    let fini = false
    let desabonner: (() => void) | null = null
    const relire = () => {
      f.isMaximized()
        .then((m) => !fini && setAgrandie(m))
        .catch(() => {})
    }
    relire()
    f.onResized(relire)
      .then((off) => {
        if (fini) off()
        else desabonner = off
      })
      .catch(() => {})
    return () => {
      fini = true
      desabonner?.()
    }
  }, [])

  const agir = (action: 'minimize' | 'toggleMaximize' | 'close') => () => {
    fenetre()
      ?.[action]()
      .catch(() => {})
  }

  return (
    <div role="group" aria-label="Fenêtre" className={styles.boutons}>
      <button type="button" className={styles.bouton} aria-label="Réduire" onClick={agir('minimize')}>
        <svg {...trait}>
          <path d="M2 6h8" />
        </svg>
      </button>
      <button
        type="button"
        className={styles.bouton}
        aria-label={agrandie ? 'Restaurer' : 'Agrandir'}
        onClick={agir('toggleMaximize')}
      >
        {agrandie ? (
          <svg {...trait}>
            <path d="M4 4V2.5A.5.5 0 0 1 4.5 2h5a.5.5 0 0 1 .5.5v5a.5.5 0 0 1-.5.5H8" />
            <rect x="2" y="4" width="6" height="6" rx=".5" />
          </svg>
        ) : (
          <svg {...trait}>
            <rect x="2" y="2" width="8" height="8" rx=".5" />
          </svg>
        )}
      </button>
      <button
        type="button"
        className={`${styles.bouton} ${styles.fermer}`}
        aria-label="Fermer la fenêtre"
        onClick={agir('close')}
      >
        <svg {...trait}>
          <path d="M2.5 2.5l7 7M9.5 2.5l-7 7" />
        </svg>
      </button>
    </div>
  )
}

/**
 * Bande de titre de la fenêtre sans cadre, rendue une seule fois par `App`, au-dessus de tous les écrans.
 * Vide à part les boutons de fenêtre (Windows et Linux, collés à droite) ; macOS y pose ses pastilles
 * natives. Toute la bande fait glisser la fenêtre ; le double-clic agrandit ou restaure (géré par Tauri).
 */
export function BarreFenetre({ mac = estMac() }: Props) {
  return (
    <div className={styles.bande} data-tauri-drag-region="deep" data-systeme={mac ? 'mac' : 'autre'}>
      {!mac && <BoutonsFenetre />}
    </div>
  )
}
