/** Éditeur de la transcription d'une source (lot L4, tâche L4.12) : le texte se corrige comme un document. */
import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { Transcription } from '../../../types/Transcription'
import { Bouton } from '../../../composants/Bouton'
import { aligner, normaliser, paragraphes, timecode, type Paragraphe } from './alignement'
import styles from './EditeurTranscription.module.css'

export type PropsEditeurTranscription = {
  /** Chemin relatif du projet. */
  projet: string
  /** Source dont on corrige la transcription, ex. `sources/formation.mp4`. */
  source: string
  onFermer: () => void
}

/** Confiance en dessous de laquelle un mot est signalé « à vérifier ». */
const PROBA_DOUTEUSE = 0.5
const FOCALISABLES = 'button:not([disabled]), input:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'

type Chargement = { etat: 'chargement' } | { etat: 'erreur'; message: string } | { etat: 'pret' }
type Demande = null | 'fermer' | 'revenir'

function message(e: unknown): string {
  return typeof e === 'string' ? e : e instanceof Error ? e.message : 'Une erreur est survenue.'
}

function paragraphesDe(t: Transcription): Paragraphe[] {
  const p = paragraphes(t.mots)
  return p.length > 0 ? p : [{ debut_s: 0, mots: [], texte: '' }]
}

export function EditeurTranscription({ projet, source, onFermer }: PropsEditeurTranscription) {
  const idTitre = useId()
  const boite = useRef<HTMLDivElement>(null)
  const [chargement, setChargement] = useState<Chargement>({ etat: 'chargement' })
  const [transcription, setTranscription] = useState<Transcription | null>(null)
  const [aOriginal, setAOriginal] = useState(false)
  const [textes, setTextes] = useState<string[]>([])
  const [edition, setEdition] = useState<number | null>(null)
  const [demande, setDemande] = useState<Demande>(null)
  const [enCours, setEnCours] = useState(false)
  const [info, setInfo] = useState<string | null>(null)
  const [erreur, setErreur] = useState<string | null>(null)
  const [recherche, setRecherche] = useState<string | null>(null)

  const nom = source.split('/').pop() ?? source
  const base = useMemo(() => (transcription ? paragraphesDe(transcription) : []), [transcription])

  const appliquer = useCallback((t: Transcription) => {
    setTranscription(t)
    setTextes(paragraphesDe(t).map((p) => p.texte))
    setEdition(null)
  }, [])

  useEffect(() => {
    let vivant = true
    setChargement({ etat: 'chargement' })
    Promise.all([
      invoke<Transcription>('transcription_lire', { projet, source }),
      invoke<boolean>('transcription_originale_existe', { projet, source }).catch(() => false),
    ]).then(
      ([t, original]) => {
        if (!vivant) return
        appliquer(t)
        setAOriginal(original)
        setChargement({ etat: 'pret' })
      },
      (e: unknown) => vivant && setChargement({ etat: 'erreur', message: message(e) }),
    )
    return () => {
      vivant = false
    }
  }, [projet, source, appliquer])

  useEffect(() => {
    const precedent = document.activeElement as HTMLElement | null
    boite.current?.focus()
    return () => precedent?.focus?.()
  }, [])

  const modifie = useMemo(
    () => base.some((p, i) => normaliser(textes[i] ?? '') !== normaliser(p.texte)),
    [base, textes],
  )

  const enregistrer = useCallback(async (): Promise<boolean> => {
    if (!transcription || !modifie || enCours) return false
    setEnCours(true)
    setErreur(null)
    setInfo(null)
    try {
      const mots = aligner(transcription.mots, textes.join(' '), transcription.duree_s)
      await invoke('transcription_ecrire', { projet, source, mots })
      appliquer({
        ...transcription,
        mots: mots.map((m) => ({ texte: m.texte, debut_s: m.debut_s, fin_s: m.fin_s, proba: m.proba ?? 1 })),
      })
      setAOriginal(true)
      setInfo('Transcription enregistrée.')
      return true
    } catch (e) {
      setErreur(message(e))
      return false
    } finally {
      setEnCours(false)
    }
  }, [transcription, modifie, enCours, textes, projet, source, appliquer])

  async function revenir() {
    setDemande(null)
    setErreur(null)
    setInfo(null)
    setEnCours(true)
    try {
      appliquer(await invoke<Transcription>('transcription_revenir', { projet, source }))
      setAOriginal(false)
      setInfo('Texte d’origine rétabli.')
    } catch (e) {
      setErreur(message(e))
    } finally {
      setEnCours(false)
    }
  }

  function demanderFermeture() {
    if (modifie) setDemande('fermer')
    else onFermer()
  }

  async function enregistrerEtFermer() {
    if (await enregistrer()) onFermer()
    else setDemande(null)
  }

  function surTouche(e: React.KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
      e.preventDefault()
      e.stopPropagation()
      void enregistrer()
      return
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
      e.preventDefault()
      e.stopPropagation()
      setRecherche((r) => (r === null ? '' : null))
      return
    }
    if (e.key === 'Escape') {
      e.preventDefault()
      e.stopPropagation()
      if (demande) setDemande(null)
      else if (recherche !== null) setRecherche(null)
      else demanderFermeture()
      return
    }
    if (e.key !== 'Tab' || !boite.current) return
    const liste = Array.from(boite.current.querySelectorAll<HTMLElement>(FOCALISABLES))
    if (liste.length === 0) return
    const actif = document.activeElement
    if (e.shiftKey && (actif === liste[0] || actif === boite.current)) {
      e.preventDefault()
      liste[liste.length - 1].focus()
    } else if (!e.shiftKey && actif === liste[liste.length - 1]) {
      e.preventDefault()
      liste[0].focus()
    }
  }

  const requete = (recherche ?? '').trim().toLowerCase()
  const trouves = requete ? textes.filter((t) => t.toLowerCase().includes(requete)).length : 0

  return (
    <div className={styles.voile}>
      <div
        ref={boite}
        role="dialog"
        aria-modal="true"
        aria-labelledby={idTitre}
        tabIndex={-1}
        className={styles.boite}
        onKeyDown={surTouche}
      >
        <header className={styles.entete}>
          <div className={styles.titres}>
            <h2 id={idTitre} className={styles.titre}>
              Transcription · {nom}
            </h2>
            {transcription && (
              <span className={styles.sousTitre}>
                {transcription.langue} · {transcription.mots.length} mots
                {modifie ? ' · modifications non enregistrées' : ''}
              </span>
            )}
          </div>
          <div className={styles.actions}>
            {aOriginal && (
              <Bouton variante="discret" disabled={enCours} onClick={() => setDemande('revenir')}>
                Revenir au texte d’origine
              </Bouton>
            )}
            <Bouton onClick={demanderFermeture}>Annuler</Bouton>
            <Bouton variante="principal" disabled={!modifie || enCours} onClick={() => void enregistrer()}>
              {enCours ? 'Enregistrement…' : 'Enregistrer'}
            </Bouton>
          </div>
        </header>

        {demande === 'fermer' && (
          <div role="alertdialog" aria-label="Modifications non enregistrées" className={styles.avis}>
            <p>Des modifications ne sont pas enregistrées.</p>
            <div className={styles.actions}>
              <Bouton variante="principal" onClick={() => void enregistrerEtFermer()}>
                Enregistrer et fermer
              </Bouton>
              <Bouton onClick={onFermer}>Fermer sans enregistrer</Bouton>
              <Bouton variante="discret" onClick={() => setDemande(null)}>
                Continuer à corriger
              </Bouton>
            </div>
          </div>
        )}
        {demande === 'revenir' && (
          <div role="alertdialog" aria-label="Revenir au texte d’origine" className={styles.avis}>
            <p>Revenir au texte d’origine remplace toutes tes corrections.</p>
            <div className={styles.actions}>
              <Bouton variante="principal" onClick={() => void revenir()}>
                Revenir au texte d’origine
              </Bouton>
              <Bouton variante="discret" onClick={() => setDemande(null)}>
                Garder mes corrections
              </Bouton>
            </div>
          </div>
        )}
        {erreur && (
          <p role="alert" className={styles.erreur}>
            {erreur}
          </p>
        )}
        {info && !erreur && (
          <p role="status" className={styles.info}>
            {info}
          </p>
        )}

        {recherche !== null && (
          <div className={styles.recherche}>
            <input
              type="search"
              autoFocus
              aria-label="Chercher dans la transcription"
              placeholder="Chercher dans le texte"
              value={recherche}
              onChange={(e) => setRecherche(e.target.value)}
              className={styles.champ}
            />
            <span className={styles.compte} aria-live="polite">
              {requete ? `${trouves} paragraphe${trouves > 1 ? 's' : ''}` : ''}
            </span>
          </div>
        )}

        {chargement.etat === 'chargement' && <p className={styles.attente}>Chargement de la transcription…</p>}
        {chargement.etat === 'erreur' && (
          <p role="alert" className={styles.erreur}>
            {chargement.message}
          </p>
        )}
        {chargement.etat === 'pret' && (
          <div className={styles.texte}>
            {base.map((p, i) => {
              const tc = timecode(p.debut_s)
              const modifieIci = normaliser(textes[i] ?? '') !== normaliser(p.texte)
              const hors = requete !== '' && !(textes[i] ?? '').toLowerCase().includes(requete)
              return (
                <div key={`${p.debut_s}-${i}`} className={`${styles.paragraphe} ${hors ? styles.estompe : ''}`}>
                  <span className={styles.temps} aria-hidden="true">
                    {tc}
                  </span>
                  {edition === i ? (
                    <textarea
                      autoFocus
                      aria-label={`Paragraphe à ${tc}`}
                      className={styles.zone}
                      rows={Math.max(2, Math.ceil((textes[i] ?? '').length / 70))}
                      value={textes[i] ?? ''}
                      onChange={(e) => setTextes((t) => t.map((x, n) => (n === i ? e.target.value : x)))}
                      onBlur={() => setEdition((e) => (e === i ? null : e))}
                    />
                  ) : (
                    <p
                      tabIndex={0}
                      data-paragraphe={i}
                      className={`${styles.lecture} ${modifieIci ? styles.change : ''}`}
                      onFocus={() => setEdition(i)}
                      onClick={() => setEdition(i)}
                    >
                      {modifieIci || p.mots.length === 0
                        ? textes[i] || ' '
                        : p.mots.map((m, n) => (
                            <span key={n}>
                              {n > 0 ? ' ' : ''}
                              {m.proba < PROBA_DOUTEUSE ? (
                                <span className={styles.douteux} title="à vérifier" data-douteux="">
                                  {m.texte.trim()}
                                </span>
                              ) : (
                                m.texte.trim()
                              )}
                            </span>
                          ))}
                    </p>
                  )}
                </div>
              )
            })}
          </div>
        )}
        <p className={styles.aide}>Ctrl/Cmd+S enregistre · Ctrl/Cmd+F cherche · Échap ferme</p>
      </div>
    </div>
  )
}
