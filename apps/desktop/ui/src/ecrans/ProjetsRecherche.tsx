import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { ChampRecherche } from '../composants/ChampRecherche'
import type { Resultat } from '../types'
import { decouper } from './ProjetsUtils'
import styles from './Projets.module.css'

type Props = {
  onOuvrirProjet: (chemin: string) => void
}

/** Le champ Chercher de l'en-tête : résultats au fil de la frappe, flèches, Entrée, Échap. */
export function ProjetsRecherche({ onOuvrirProjet }: Props) {
  const idListe = useId()
  const conteneur = useRef<HTMLDivElement>(null)
  const [texte, setTexte] = useState('')
  const [resultats, setResultats] = useState<Resultat[] | null>(null)
  const [erreur, setErreur] = useState<string | null>(null)
  const [actif, setActif] = useState(0)
  const [ouvert, setOuvert] = useState(false)

  useEffect(() => {
    if (texte.trim() === '') {
      setResultats(null)
      setErreur(null)
      return
    }
    let courant = true
    const minuteur = setTimeout(() => {
      invoke<Resultat[]>('chercher', { texte: texte.trim(), limite: 8 })
        .then((r) => {
          if (!courant) return
          setResultats(r)
          setErreur(null)
          setActif(0)
        })
        .catch((e: unknown) => {
          if (!courant) return
          setResultats(null)
          setErreur(String(e))
        })
    }, 200)
    return () => {
      courant = false
      clearTimeout(minuteur)
    }
  }, [texte])

  const visible = ouvert && texte.trim() !== '' && (resultats !== null || erreur !== null)
  const aDesResultats = visible && resultats !== null && resultats.length > 0

  function choisir(r: Resultat) {
    setOuvert(false)
    setTexte('')
    onOuvrirProjet(r.chemin_relatif)
  }

  function surTouche(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      if (ouvert) {
        e.preventDefault()
        setOuvert(false)
      }
    } else if (e.key === 'ArrowDown' && resultats?.length) {
      e.preventDefault()
      setOuvert(true)
      setActif((a) => Math.min(a + 1, resultats.length - 1))
    } else if (e.key === 'ArrowUp' && resultats?.length) {
      e.preventDefault()
      setActif((a) => Math.max(a - 1, 0))
    } else if (e.key === 'Enter' && aDesResultats) {
      e.preventDefault()
      choisir(resultats[actif])
    }
  }

  return (
    <div
      ref={conteneur}
      className={styles.recherche}
      onBlur={(e) => {
        if (!conteneur.current?.contains(e.relatedTarget as Node | null)) setOuvert(false)
      }}
    >
      <ChampRecherche
        libelle="Chercher"
        placeholder="Chercher un projet, une marque, un mot dit dans une vidéo…"
        role="combobox"
        aria-autocomplete="list"
        aria-haspopup="listbox"
        aria-expanded={aDesResultats}
        aria-controls={aDesResultats ? idListe : undefined}
        aria-activedescendant={aDesResultats ? `${idListe}-${actif}` : undefined}
        value={texte}
        onChange={(e) => {
          setTexte(e.target.value)
          setOuvert(true)
        }}
        onFocus={() => setOuvert(true)}
        onKeyDown={surTouche}
      />
      {visible && erreur && (
        <p role="alert" className={styles.resultats}>
          {erreur}
        </p>
      )}
      {visible && resultats?.length === 0 && (
        <p role="status" className={styles.resultats}>
          Aucun résultat pour « {texte.trim()} ».
        </p>
      )}
      {aDesResultats && (
        <ul id={idListe} role="listbox" aria-label="Résultats de la recherche" className={`${styles.resultats} ${styles.listeResultats}`}>
          {resultats.map((r, i) => (
            <li
              key={r.chemin_relatif}
              id={`${idListe}-${i}`}
              role="option"
              aria-selected={i === actif}
              className={`${styles.resultat} ${i === actif ? styles.resultatActif : ''}`}
              onMouseDown={(e) => e.preventDefault()}
              onMouseEnter={() => setActif(i)}
              onClick={() => choisir(r)}
            >
              <span className={styles.resultatNom}>
                {r.nom}
                {r.marque && <span className={styles.resultatMarque}> · {r.marque}</span>}
              </span>
              <span className={styles.resultatExtrait}>
                {decouper(r.extrait).map((m, j) =>
                  m.marque ? <mark key={j}>{m.texte}</mark> : <span key={j}>{m.texte}</span>,
                )}
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}
