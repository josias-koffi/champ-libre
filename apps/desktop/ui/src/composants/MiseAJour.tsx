import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { check, type Update } from '@tauri-apps/plugin-updater'
import { relaunch } from '@tauri-apps/plugin-process'
import { Bouton } from './Bouton'
import styles from './MiseAJour.module.css'

type Etat = 'propose' | 'attente' | 'installation' | 'echec'

/**
 * Bandeau discret « Nouvelle version X.Y.Z ». La vérification se fait une fois, après le chargement, sans
 * rien bloquer ; hors ligne ou en erreur, on ne montre rien. L'installation relance l'app : elle est refusée
 * tant qu'un rendu, une préparation d'outils ou une génération tourne (`travail_en_cours`).
 *
 * `verifier` : faux en développement (pas de vérification), vrai sinon ; les tests le forcent.
 */
export function MiseAJour({ verifier = !import.meta.env.DEV }: { verifier?: boolean }) {
  const [maj, setMaj] = useState<Update | null>(null)
  const [etat, setEtat] = useState<Etat>('propose')
  const [masque, setMasque] = useState(false)

  useEffect(() => {
    if (!verifier) return
    let vivant = true
    check()
      .then((u) => {
        if (vivant && u) setMaj(u)
      })
      .catch(() => {})
    return () => {
      vivant = false
    }
  }, [verifier])

  if (!maj || masque) return null

  async function installer() {
    if (!maj) return
    try {
      // En cas de doute (commande en erreur), on n'installe pas : mieux vaut attendre.
      const occupe = await invoke<boolean>('travail_en_cours').catch(() => true)
      if (occupe) {
        setEtat('attente')
        return
      }
      setEtat('installation')
      await maj.downloadAndInstall()
      await relaunch()
    } catch {
      setEtat('echec')
    }
  }

  const message = {
    propose: `Nouvelle version ${maj.version}`,
    attente: 'Un rendu est en cours : la mise à jour attendra la fin',
    installation: 'Installation en cours, l’app va se relancer…',
    echec: 'La mise à jour n’a pas pu être installée. Réessaie plus tard.',
  }[etat]

  return (
    <div role="status" className={styles.bandeau}>
      <span>{message}</span>
      {etat !== 'installation' && (
        <>
          {etat !== 'echec' && (
            <Bouton variante="principal" taille="petite" onClick={() => void installer()}>
              Installer et relancer
            </Bouton>
          )}
          <Bouton variante="discret" taille="petite" onClick={() => setMasque(true)}>
            {etat === 'echec' ? 'Fermer' : 'Plus tard'}
          </Bouton>
        </>
      )}
    </div>
  )
}
