import { useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { Bouton } from '../../composants/Bouton'
import { texteMontant } from '../../composants/montant'
import type { ErreurEcoute, Marque, PayloadPreparationGeneration, ResultatEcoute, VueFournisseur, VueFournisseurs, VueModele } from '../../types'
import { messageErreur } from './outils'
import styles from './Marques.module.css'

const AUTRE = '__autre'


/** « Google Gemini TTS » (enregistré dans la marque) désigne-t-il ce fournisseur ? Même règle que côté Rust. */
function correspond(texte: string, f: VueFournisseur): boolean {
  const t = texte.trim().toLowerCase()
  if (!t) return false
  return [f.id.toLowerCase(), f.nom.toLowerCase()].some((x) => x !== '' && (t === x || t.includes(x) || x.includes(t)))
}

/** L'erreur structurée de `voix_ecouter` ; toute autre forme d'erreur devient `autre` avec son texte. */
function erreurEcoute(e: unknown): ErreurEcoute {
  if (typeof e === 'object' && e !== null && 'genre' in e && 'message' in e) return e as ErreurEcoute
  return { genre: 'autre', message: messageErreur(e), fournisseur: null }
}

type Etat =
  | { genre: 'repos' }
  | { genre: 'attente'; preparation: boolean }
  | { genre: 'accord'; devis: number }
  | { genre: 'pret'; url: string; gratuit: boolean }
  | { genre: 'erreur'; message: string; cle: boolean }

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
  const [etat, setEtat] = useState<Etat>({ genre: 'repos' })
  const [modeAutre, setModeAutre] = useState(false)
  const numero = useRef(0)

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

  // Pendant l'attente d'une écoute, l'app peut préparer ses outils de génération (une seule fois).
  useEffect(() => {
    let fini = false
    let off: (() => void) | undefined
    listen<PayloadPreparationGeneration>('generation:preparation', (ev) => {
      if (ev.payload.etape === 'installation') setEtat((e) => (e.genre === 'attente' ? { genre: 'attente', preparation: true } : e))
    })
      .then((un) => (fini ? un() : (off = un)))
      .catch(() => {})
    return () => {
      fini = true
      off?.()
    }
  }, [])

  const connu = fournisseurs.find((f) => correspond(voix.fournisseur, f))
  const valeurFournisseur = connu ? connu.id : modeAutre || voix.fournisseur.trim() !== '' ? AUTRE : ''
  const modeles: VueModele[] = connu ? connu.modeles : []
  const modele = modeles.find((m) => m.id === modeleChoisi) ?? modeles.find((m) => m.voix.length > 0) ?? modeles[0]
  const liste = modele?.voix ?? []
  const nomDansListe = liste.some((v) => v.toLowerCase() === voix.nom.trim().toLowerCase())

  function reinitialiser() {
    numero.current += 1
    setEtat({ genre: 'repos' })
  }

  function choisirFournisseur(valeur: string) {
    reinitialiser()
    setModeleChoisi('')
    setModeAutre(valeur === AUTRE)
    if (valeur === '') onChange({ voix: { fournisseur: '', nom: '' } })
    else if (valeur === AUTRE) onChange({ voix: { ...voix, fournisseur: connu ? '' : voix.fournisseur } })
    else onChange({ voix: { fournisseur: valeur, nom: '' } })
  }

  async function ecouter(accepter: boolean) {
    if (!connu) return
    const mien = ++numero.current
    setEtat({ genre: 'attente', preparation: false })
    try {
      const r = await invoke<ResultatEcoute>('voix_ecouter', {
        fournisseur: connu.id,
        modele: modele?.id,
        voix: voix.nom.trim(),
        accepter,
      })
      if (mien !== numero.current) return
      if (r.accord_requis) setEtat({ genre: 'accord', devis: r.devis })
      else if (r.url) setEtat({ genre: 'pret', url: r.url, gratuit: r.depuis_cache })
      else setEtat({ genre: 'erreur', message: 'Le son n’est pas arrivé. Réessaie.', cle: false })
    } catch (e) {
      if (mien !== numero.current) return
      const erreur = erreurEcoute(e)
      const cle = erreur.genre === 'cle_manquante'
      setEtat({
        genre: 'erreur',
        cle,
        message: cle ? `Ajoute une clé ${connu.nom} dans Réglages › Fournisseurs et clés.` : erreur.message,
      })
    }
  }

  const attente = etat.genre === 'attente'
  const peutEcouter = !!connu && voix.nom.trim() !== '' && !attente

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
                reinitialiser()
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
                reinitialiser()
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
                reinitialiser()
                onChange({ voix: { ...voix, nom: e.target.value } })
              }}
            />
          )}
        </label>
      </div>
      <div className={styles.rangee}>
        <Bouton taille="petite" disabled={!peutEcouter} onClick={() => void ecouter(false)}>
          {attente ? 'Écoute en cours…' : 'Écouter'}
        </Bouton>
        {valeurFournisseur === AUTRE && (
          <span className={styles.note}>Choisis un fournisseur de la liste pour pouvoir écouter la voix.</span>
        )}
        {etat.genre === 'attente' && (
          <span role="status" className={styles.note}>
            {etat.preparation ? 'Préparation des outils de génération (une seule fois)…' : 'Génération de l’écoute…'}
          </span>
        )}
        {etat.genre === 'accord' && (
          <>
            <span role="status" className={styles.note}>Écouter coûte {texteMontant(etat.devis)}</span>
            <Bouton taille="petite" variante="principal" onClick={() => void ecouter(true)}>Écouter quand même</Bouton>
            <Bouton taille="petite" variante="discret" onClick={reinitialiser}>Annuler</Bouton>
          </>
        )}
      </div>
      {etat.genre === 'pret' && (
        <>
          <audio controls autoPlay src={etat.url} aria-label={`Écoute de la voix ${voix.nom}`} />
          {etat.gratuit && <p className={styles.note}>Écoute déjà faite : rien n’a été dépensé.</p>}
        </>
      )}
      {etat.genre === 'erreur' && (
        <div className={styles.rangee}>
          <p role="alert" className={styles.erreur}>{etat.message}</p>
          {etat.cle && onOuvrirReglages && (
            <Bouton taille="petite" onClick={onOuvrirReglages}>Ouvrir les réglages</Bouton>
          )}
        </div>
      )}
    </section>
  )
}
