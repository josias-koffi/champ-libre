import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { Marque, VueFournisseur, VueFournisseurs, VueModele } from '../../types'
import { Ecoute } from './Ecoute'
import styles from './Marques.module.css'

const AUTRE = '__autre'


/** « Google Gemini TTS » (enregistré dans la marque) désigne-t-il ce fournisseur ? Même règle que côté Rust. */
function correspond(texte: string, f: VueFournisseur): boolean {
  const t = texte.trim().toLowerCase()
  if (!t) return false
  return [f.id.toLowerCase(), f.nom.toLowerCase()].some((x) => x !== '' && (t === x || t.includes(x) || x.includes(t)))
}

type Props = {
  marque: Marque
  onChange: (suite: Partial<Marque>) => void
  /** Ouvre Réglages › Fournisseurs et clés. */
  onOuvrirReglages?: () => void
}

export function SectionVoix({ marque, onChange, onOuvrirReglages }: Props) {
  const voix = marque.voix ?? { fournisseur: '', nom: '' }
  const [fournisseurs, setFournisseurs] = useState<VueFournisseur[]>([])
  const [modeleChoisi, setModeleChoisi] = useState('')
  const [modeAutre, setModeAutre] = useState(false)

  useEffect(() => {
    let vivant = true
    invoke<VueFournisseurs>('fournisseurs_lister')
      .then((v) => {
        if (vivant) setFournisseurs(v?.usages?.find((u) => u.usage === 'voix')?.fournisseurs ?? [])
      })
      .catch(() => {})
    return () => {
      vivant = false
    }
  }, [])

  const connu = fournisseurs.find((f) => correspond(voix.fournisseur, f))
  const valeurFournisseur = connu ? connu.id : modeAutre || voix.fournisseur.trim() !== '' ? AUTRE : ''
  const modeles: VueModele[] = connu ? connu.modeles : []
  const modele = modeles.find((m) => m.id === modeleChoisi) ?? modeles.find((m) => m.voix.length > 0) ?? modeles[0]
  const liste = modele?.voix ?? []
  const nomDansListe = liste.some((v) => v.toLowerCase() === voix.nom.trim().toLowerCase())

  function choisirFournisseur(valeur: string) {
    setModeleChoisi('')
    setModeAutre(valeur === AUTRE)
    if (valeur === '') onChange({ voix: { fournisseur: '', nom: '' } })
    else if (valeur === AUTRE) onChange({ voix: { ...voix, fournisseur: connu ? '' : voix.fournisseur } })
    else onChange({ voix: { fournisseur: valeur, nom: '' } })
  }

  return (
    <section aria-labelledby="titre-voix" className={styles.section}>
      <h2 id="titre-voix" className={styles.sectionTitre}>Voix et ton</h2>
      <label className={styles.etiquetteChamp}>
        Ton
        <textarea
          className={`${styles.champ} ${styles.zone}`}
          placeholder="Tutoiement, phrases courtes, jamais de jargon."
          value={marque.ton ?? ''}
          onChange={(e) => onChange({ ton: e.target.value })}
        />
      </label>
      <div className={styles.rangee}>
        <label className={`${styles.etiquetteChamp} ${styles.champLarge}`}>
          Fournisseur de la voix
          <select className={styles.champ} value={valeurFournisseur} onChange={(e) => choisirFournisseur(e.target.value)}>
            <option value="">Choisir un fournisseur</option>
            {fournisseurs.map((f) => (
              <option key={f.id} value={f.id}>{f.nom}</option>
            ))}
            <option value={AUTRE}>Autre…</option>
          </select>
        </label>
        {valeurFournisseur === AUTRE && (
          <label className={`${styles.etiquetteChamp} ${styles.champLarge}`}>
            Nom du fournisseur
            <input
              className={styles.champ}
              placeholder="Google Gemini TTS"
              value={voix.fournisseur}
              onChange={(e) => onChange({ voix: { ...voix, fournisseur: e.target.value } })}
            />
          </label>
        )}
        {connu && modeles.filter((m) => m.voix.length > 0).length > 1 && (
          <label className={`${styles.etiquetteChamp} ${styles.champLarge}`}>
            Modèle
            <select
              className={styles.champ}
              value={modele?.id ?? ''}
              onChange={(e) => {
                setModeleChoisi(e.target.value)
              }}
            >
              {modeles.filter((m) => m.voix.length > 0).map((m) => (
                <option key={m.id} value={m.id}>{m.nom}</option>
              ))}
            </select>
          </label>
        )}
        <label className={`${styles.etiquetteChamp} ${styles.champLarge}`}>
          Nom de la voix
          {liste.length > 0 ? (
            <select
              className={styles.champ}
              value={voix.nom}
              onChange={(e) => {
                onChange({ voix: { ...voix, nom: e.target.value } })
              }}
            >
              <option value="">Choisir une voix</option>
              {voix.nom.trim() !== '' && !nomDansListe && <option value={voix.nom}>{voix.nom} (hors liste)</option>}
              {liste.map((v) => (
                <option key={v} value={v}>{v}</option>
              ))}
            </select>
          ) : (
            <input
              className={styles.champ}
              placeholder="Algieba"
              value={voix.nom}
              onChange={(e) => {
                onChange({ voix: { ...voix, nom: e.target.value } })
              }}
            />
          )}
        </label>
      </div>
      <Ecoute
        key={`${connu?.id ?? ''}|${modele?.id ?? ''}|${voix.nom}`}
        fournisseur={connu?.id}
        nomFournisseur={connu?.nom}
        modele={modele?.id}
        voix={voix.nom}
        onOuvrirReglages={onOuvrirReglages}
        indice={
          valeurFournisseur === AUTRE ? (
            <span className={styles.note}>Choisis un fournisseur de la liste pour pouvoir écouter la voix.</span>
          ) : undefined
        }
      />
    </section>
  )
}
