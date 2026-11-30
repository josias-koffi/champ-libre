import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { BilanCopie } from '../../types/BilanCopie'
import type { ResumeMarque } from '../../types/ResumeMarque'
import styles from './MenuMarque.module.css'

type Props = {
  /** Chemin du projet, comme pour les autres commandes de projet. */
  projet: string
  /** Nom de dossier de la marque actuelle. */
  marque: string | null | undefined
  /** La marque a été rattachée (ou retirée) : met à jour l'état du projet. */
  onChange: (marque: string | null) => void
  /** Une erreur à afficher comme les autres erreurs de menu. */
  onErreur: (message: string) => void
  /** Ouvre l'écran Marques ; sans cette prop, le lien « Créer une marque » est masqué. */
  onOuvrirMarques?: () => void
}

/** Menu de la marque du projet : bouton, puis les marques et « Aucune marque ». */
export function MenuMarque({ projet, marque, onChange, onErreur, onOuvrirMarques }: Props) {
  const [ouvert, setOuvert] = useState(false)
  const [marques, setMarques] = useState<ResumeMarque[]>([])
  const [enCours, setEnCours] = useState(false)
  const [manquants, setManquants] = useState<string[]>([])
  const id = useId()
  const racine = useRef<HTMLDivElement>(null)
  const bouton = useRef<HTMLButtonElement>(null)
  const panneau = useRef<HTMLDivElement>(null)

  function charger() {
    invoke<ResumeMarque[]>('marques_lister')
      .then((l) => setMarques(Array.isArray(l) ? l : []))
      .catch(() => setMarques([]))
  }

  // Au montage, pour afficher le nom de la marque ; à chaque ouverture, pour une liste à jour.
  useEffect(charger, [])
  useEffect(() => {
    if (ouvert) charger()
  }, [ouvert])

  // À l'ouverture, le focus va sur le choix en vigueur (ou le premier).
  useEffect(() => {
    if (!ouvert) return
    const items = panneau.current?.querySelectorAll<HTMLElement>('button')
    const coche = panneau.current?.querySelector<HTMLElement>('[aria-checked="true"]')
    ;(coche ?? items?.[0])?.focus()
    // Seulement à l'ouverture.
  }, [ouvert])

  useEffect(() => {
    if (!ouvert) return
    const surClic = (e: MouseEvent) => {
      if (!racine.current?.contains(e.target as Node)) setOuvert(false)
    }
    document.addEventListener('mousedown', surClic)
    return () => document.removeEventListener('mousedown', surClic)
  }, [ouvert])

  const actuelle = marque ? marques.find((m) => m.dossier === marque) : undefined
  const libelle = marque ? (actuelle?.nom ?? marque) : 'Sans marque'

  function fermer(rendreFocus: boolean) {
    setOuvert(false)
    if (rendreFocus) bouton.current?.focus()
  }

  function surTouche(e: KeyboardEvent<HTMLDivElement>) {
    if (e.key === 'Escape') {
      e.preventDefault()
      e.stopPropagation()
      fermer(true)
      return
    }
    if (e.key === 'Tab') {
      setOuvert(false)
      return
    }
    const items = Array.from(panneau.current?.querySelectorAll<HTMLElement>('button') ?? [])
    const n = items.length
    const actuel = items.findIndex((el) => el === document.activeElement)
    let cible: number | null = null
    if (e.key === 'ArrowDown') cible = (actuel + 1) % n
    else if (e.key === 'ArrowUp') cible = (actuel - 1 + n) % n
    else if (e.key === 'Home') cible = 0
    else if (e.key === 'End') cible = n - 1
    if (cible !== null) {
      e.preventDefault()
      items[cible]?.focus()
    }
  }

  function surToucheBouton(e: KeyboardEvent<HTMLButtonElement>) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      setOuvert(true)
    }
  }

  async function choisir(choix: string | null) {
    fermer(true)
    if (enCours || choix === (marque ?? null)) return
    setEnCours(true)
    setManquants([])
    try {
      const bilan = await invoke<BilanCopie | null>('projet_rattacher_marque', { projet, marque: choix })
      onChange(choix)
      if (bilan && bilan.manquants.length > 0) setManquants(bilan.manquants)
    } catch (e) {
      onErreur(`La marque n'a pas pu être changée : ${String(e)}`)
    } finally {
      setEnCours(false)
    }
  }

  const pluriel = manquants.length > 1
  return (
    <div ref={racine} className={styles.racine}>
      <button
        ref={bouton}
        type="button"
        className={styles.bouton}
        aria-haspopup="menu"
        aria-expanded={ouvert}
        aria-controls={ouvert ? `${id}-menu` : undefined}
        aria-label={`Marque du projet : ${libelle}`}
        onClick={() => setOuvert((o) => !o)}
        onKeyDown={surToucheBouton}
      >
        <span className={styles.nom}>{libelle}</span>
        <span aria-hidden="true" className={styles.chevron}>
          {'▾'}
        </span>
      </button>
      {manquants.length > 0 && !ouvert && (
        <p role="status" className={styles.avertissement}>
          {pluriel ? `${manquants.length} fichiers de la marque manquent` : '1 fichier de la marque manque'} :{' '}
          {manquants.join(', ')}
        </p>
      )}
      {ouvert && (
        <div ref={panneau} id={`${id}-menu`} role="menu" aria-label="Marque du projet" className={styles.panneau} onKeyDown={surTouche}>
          {marques.length === 0 ? (
            <>
              <p className={styles.vide}>Tu n'as encore aucune marque.</p>
              {onOuvrirMarques && (
                <button
                  type="button"
                  role="menuitem"
                  tabIndex={-1}
                  className={styles.item}
                  onClick={() => {
                    fermer(false)
                    onOuvrirMarques()
                  }}
                >
                  Créer une marque
                </button>
              )}
            </>
          ) : (
            <>
              {marques.map((m) => (
                <button
                  key={m.dossier}
                  type="button"
                  role="menuitemradio"
                  aria-checked={m.dossier === marque}
                  tabIndex={-1}
                  disabled={enCours}
                  className={styles.item}
                  onClick={() => void choisir(m.dossier)}
                >
                  <span aria-hidden="true" className={styles.coche}>
                    {m.dossier === marque ? '●' : ''}
                  </span>
                  <span>
                    {m.nom}
                    {m.erreur && <span className={styles.illisible}> (fiche illisible)</span>}
                  </span>
                </button>
              ))}
              <button
                type="button"
                role="menuitemradio"
                aria-checked={!marque}
                tabIndex={-1}
                disabled={enCours}
                className={styles.item}
                onClick={() => void choisir(null)}
              >
                <span aria-hidden="true" className={styles.coche}>
                  {!marque ? '●' : ''}
                </span>
                Aucune marque
              </button>
            </>
          )}
        </div>
      )}
    </div>
  )
}
