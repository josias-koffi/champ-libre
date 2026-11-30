import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Icone } from '../../composants/Icone'
import styles from './Templates.module.css'

/** L'aperçu d'un template (`apercu.png`), ou un cadre neutre s'il n'en a pas ou s'il ne se charge pas. */
export function ApercuTemplate({ dossier, aUnApercu, nom }: { dossier: string; aUnApercu: boolean; nom: string }) {
  const [url, setUrl] = useState<string | null>(null)

  useEffect(() => {
    setUrl(null)
    if (!aUnApercu) return
    let actif = true
    invoke<string>('template_apercu_url', { dossier })
      .then((u) => actif && setUrl(u))
      .catch(() => {})
    return () => {
      actif = false
    }
  }, [dossier, aUnApercu])

  return (
    <div className={styles.apercu} data-testid="apercu-template">
      {url ? (
        <img src={url} alt={`Aperçu de ${nom}`} className={styles.image} onError={() => setUrl(null)} />
      ) : (
        <span className={styles.cadreNeutre} aria-hidden="true">
          <Icone nom="templates" taille={28} />
        </span>
      )}
    </div>
  )
}
