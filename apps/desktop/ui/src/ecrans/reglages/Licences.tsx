import { useEffect, useMemo, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { ChampRecherche } from '../../composants/ChampRecherche'
import type { Licence } from '../../types'
import { messageErreur } from './erreurs'
import styles from './Reglages.module.css'

const GROUPES: { id: string; titre: string; detail: string }[] = [
  { id: 'app', titre: 'Application', detail: 'Les bibliothèques Rust compilées dans Champ Libre.' },
  { id: 'interface', titre: 'Interface', detail: 'Les paquets de l’interface.' },
  { id: 'embarque', titre: 'Joints à l’installeur', detail: 'HyperFrames, les adaptateurs de l’agent et leurs dépendances.' },
  { id: 'telecharge', titre: 'Téléchargés au premier usage', detail: 'Pas dans l’installeur : Node.js, FFmpeg et Chrome sont téléchargés chez leur éditeur.' },
]

const sansAccent = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()

/** « Licences » : celle de Champ Libre, puis les composants tiers par groupe, avec recherche et lecture du texte. */
export function Licences() {
  const [liste, setListe] = useState<Licence[] | null>(null)
  const [recherche, setRecherche] = useState('')
  const [ouverte, setOuverte] = useState<{ licence: Licence; texte: string } | null>(null)
  const [erreur, setErreur] = useState<string | null>(null)

  useEffect(() => {
    let actif = true
    invoke<Licence[]>('licences_lire')
      .then((l) => actif && setListe(Array.isArray(l) ? l : []))
      .catch((e) => {
        if (!actif) return
        setListe([])
        setErreur(messageErreur(e))
      })
    return () => {
      actif = false
    }
  }, [])

  async function lire(licence: Licence) {
    if (!licence.fichier) return
    try {
      const texte = await invoke<string>('licence_texte', { fichier: licence.fichier })
      setOuverte({ licence, texte })
      setErreur(null)
    } catch (e) {
      setErreur(messageErreur(e))
    }
  }

  const champLibre = liste?.find((l) => l.groupe === 'app' && l.nom === 'Champ Libre')
  const filtre = sansAccent(recherche.trim())
  const groupes = useMemo(
    () =>
      GROUPES.map((g) => ({
        ...g,
        elements: (liste ?? []).filter(
          (l) =>
            l.groupe === g.id &&
            l !== champLibre &&
            (filtre === '' || sansAccent(`${l.nom} ${l.licence}`).includes(filtre)),
        ),
      })).filter((g) => g.elements.length > 0),
    [liste, champLibre, filtre],
  )

  return (
    <div className={styles.contenu}>
      <h1 className={styles.titre}>Licences</h1>
      <section className={styles.bloc} aria-labelledby="licence-champ-libre">
        <h2 id="licence-champ-libre" className={styles.usageTitre}>
          Champ Libre
        </h2>
        <p className={styles.intro}>
          Champ Libre est un logiciel libre, distribué sous la licence GNU Affero General Public License version 3 (AGPL v3).
        </p>
        {champLibre?.fichier && (
          <div className={styles.rangee}>
            <button type="button" className={styles.lien} onClick={() => void lire(champLibre)}>
              Lire la licence de Champ Libre
            </button>
          </div>
        )}
      </section>
      {erreur && (
        <p role="alert" className={styles.erreur}>
          {erreur}
        </p>
      )}
      {ouverte && (
        <section className={styles.bloc} aria-label={`Texte de la licence : ${ouverte.licence.nom}`}>
          <div className={styles.rangee}>
            <h2 className={styles.usageTitre}>{ouverte.licence.nom}</h2>
            <button type="button" className={styles.lien} onClick={() => setOuverte(null)}>
              Fermer
            </button>
          </div>
          <pre className={styles.texteLicence} tabIndex={0}>
            {ouverte.texte}
          </pre>
        </section>
      )}
      {liste === null && !erreur && <p className={styles.note}>Lecture des licences…</p>}
      {liste !== null && liste.length === 0 && <p className={styles.intro}>Les licences sont jointes à l’installeur.</p>}
      {liste !== null && liste.length > 0 && (
        <>
          <p className={styles.intro}>
            Champ Libre s’appuie sur ces composants. Clique sur l’un d’eux pour lire sa licence.
          </p>
          <ChampRecherche
            libelle="Chercher un composant ou une licence"
            placeholder="Chercher un composant ou une licence"
            value={recherche}
            onChange={(e) => setRecherche(e.target.value)}
          />
          {groupes.length === 0 && <p className={styles.note}>Aucun composant ne correspond.</p>}
          {groupes.map((g) => (
            <section key={g.id} className={styles.usage} aria-labelledby={`licences-${g.id}`}>
              <h3 id={`licences-${g.id}`} className={styles.usageTitre}>
                {g.titre} ({g.elements.length})
              </h3>
              <p className={styles.note}>{g.detail}</p>
              <ul className={styles.listeLicences}>
                {g.elements.map((l) => (
                  <li key={`${l.nom}@${l.version}`} className={styles.ligneLicence}>
                    {l.fichier ? (
                      <button type="button" className={styles.lien} onClick={() => void lire(l)}>
                        {l.nom}
                        {l.version && ` ${l.version}`}
                      </button>
                    ) : (
                      <span>
                        {l.nom}
                        {l.version && ` ${l.version}`}
                      </span>
                    )}
                    <span className={styles.note}>{l.licence}</span>
                  </li>
                ))}
              </ul>
            </section>
          ))}
        </>
      )}
    </div>
  )
}
