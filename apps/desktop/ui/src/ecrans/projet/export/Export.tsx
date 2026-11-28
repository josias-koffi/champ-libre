import { useEffect, useId, useRef, useState } from 'react'
import type { DemandeRendu, EtapeRendu, Format, ProgressionRendu, Qualite, ResultatRendu } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import styles from './Export.module.css'

export type EtatExport =
  | { type: 'choix' }
  | { type: 'en_cours'; progressions: ProgressionRendu[] }
  | { type: 'fini'; resultat: ResultatRendu }
  | { type: 'erreur'; message: string }

export type PropsExport = {
  nomProjet: string
  prochaineVersion: number
  dureeS: number | null
  /** Formats cochés par défaut. */
  formatsProjet: Format[]
  /** Durée estimée en secondes, fournie par l'appelant. */
  estimer: (d: DemandeRendu) => number | null
  etat: EtatExport
  onExporter: (d: DemandeRendu) => void
  onAnnuler: () => void
  onOuvrirDossier: () => void
  onFermer: () => void
}

const FORMATS: { id: Format; usage: string; l: number; h: number }[] = [
  { id: '16:9', usage: 'site, présentation', l: 16, h: 9 },
  { id: '9:16', usage: 'Reels, TikTok, Stories', l: 9, h: 16 },
  { id: '1:1', usage: 'LinkedIn, Instagram', l: 1, h: 1 },
  { id: '4:5', usage: 'Instagram, Facebook', l: 4, h: 5 },
]

const ETAPES: Record<EtapeRendu, string> = {
  preparation: 'Préparation',
  capture: 'Capture des images',
  encodage: 'Encodage',
  fini: 'Terminé',
  echec: 'Échec',
}

function duree(s: number | null): string {
  if (s === null) return ''
  const t = Math.round(s)
  return `${Math.floor(t / 60)}:${String(t % 60).padStart(2, '0')}`
}

function texteEstimation(secondes: number): string {
  if (secondes < 60) return '≈ moins d’une minute'
  return `≈ ${Math.ceil(secondes / 60)} min`
}

const FOCALISABLES = 'button:not([disabled]), input:not([disabled]), [tabindex]:not([tabindex="-1"])'

export function Export(props: PropsExport) {
  const { nomProjet, prochaineVersion, dureeS, etat, onFermer } = props
  const idTitre = useId()
  const boite = useRef<HTMLDivElement>(null)

  useEffect(() => {
    const precedent = document.activeElement as HTMLElement | null
    const premier = boite.current?.querySelector<HTMLElement>('[data-autofocus]') ?? boite.current
    premier?.focus()
    return () => precedent?.focus?.()
  }, [etat.type])

  function surTouche(e: React.KeyboardEvent) {
    if (e.key === 'Escape' && etat.type === 'choix') {
      e.stopPropagation()
      e.preventDefault()
      onFermer()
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

  const sousTitre = [nomProjet, `version ${prochaineVersion}`, duree(dureeS)].filter(Boolean).join(' · ')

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
          <h2 id={idTitre} className={styles.titre}>
            {etat.type === 'fini' ? `Version ${versionFinie(etat.resultat, prochaineVersion)} prête` : 'Exporter'}
          </h2>
          <span className={styles.sousTitre}>{sousTitre}</span>
        </header>
        {etat.type === 'choix' && <Choix {...props} />}
        {etat.type === 'en_cours' && <EnCours progressions={etat.progressions} onAnnuler={props.onAnnuler} />}
        {etat.type === 'fini' && (
          <Fini resultat={etat.resultat} onOuvrirDossier={props.onOuvrirDossier} onFermer={onFermer} />
        )}
        {etat.type === 'erreur' && (
          <div className={styles.corps}>
            <p role="alert" className={styles.erreur}>
              {etat.message}
            </p>
            <div className={styles.actions}>
              <Bouton onClick={onFermer}>Fermer</Bouton>
              <Bouton variante="principal" data-autofocus onClick={props.onAnnuler}>
                Réessayer
              </Bouton>
            </div>
          </div>
        )}
      </div>
    </div>
  )
}

function versionFinie(r: ResultatRendu, repli: number): number {
  return r.type === 'version' ? r.numero : repli
}

function Choix({ prochaineVersion, formatsProjet, estimer, onExporter, onFermer }: PropsExport) {
  const [choisis, setChoisis] = useState<Format[]>(() => FORMATS.map((f) => f.id).filter((f) => formatsProjet.includes(f)))
  const [qualite, setQualite] = useState<Qualite>('hd1080')

  const quatreK = qualite === 'uhd4k'
  const quatreCinq = choisis.includes('4:5')
  const conflit = quatreK || quatreCinq

  function basculer(f: Format) {
    setChoisis((c) => (c.includes(f) ? c.filter((x) => x !== f) : FORMATS.map((x) => x.id).filter((x) => x === f || c.includes(x))))
  }

  const n = choisis.length
  const demande: DemandeRendu = { genre: { type: 'complet' }, formats: choisis, qualite }
  const secondes = n > 0 ? estimer(demande) : null
  const estimation =
    n === 0 ? 'choisis au moins un format' : `${secondes === null ? '≈ durée inconnue' : texteEstimation(secondes)} sur ton ordinateur · gratuit`

  return (
    <div className={styles.corps}>
      <section className={styles.bloc} aria-labelledby="export-formats">
        <h3 id="export-formats" className={styles.etiquette}>
          Formats · l’agent recadre sur la personne
        </h3>
        <div className={styles.formats}>
          {FORMATS.map((f) => {
            const coche = choisis.includes(f.id)
            const desactive = f.id === '4:5' && quatreK && !coche
            const grand = 100
            const largeur = f.l >= f.h ? grand : Math.round((grand * f.l) / f.h)
            const hauteur = f.l >= f.h ? Math.round((grand * f.h) / f.l) : grand
            return (
              <label key={f.id} className={`${styles.format} ${coche ? styles.formatActif : ''} ${desactive ? styles.formatInactif : ''}`}>
                <input
                  type="checkbox"
                  className={styles.caseReelle}
                  checked={coche}
                  disabled={desactive}
                  onChange={() => basculer(f.id)}
                />
                <span className={styles.zoneVignette}>
                  <span className={styles.vignette} style={{ width: largeur * 0.9, height: hauteur * 0.9 }} aria-hidden="true">
                    <svg viewBox="0 0 60 90" className={styles.silhouette}>
                      <path d="M2 90c0-20 7-30 18-33-7-4-10-11-10-19 0-12 9-20 20-20s20 8 20 20c0 8-3 15-10 19 11 3 18 13 18 33z" fill="#0b0807" />
                    </svg>
                  </span>
                </span>
                <span className={styles.nomFormat}>{f.id}</span>
                <span className={styles.usage}>{f.usage}</span>
              </label>
            )
          })}
        </div>
      </section>

      <div className={styles.options}>
        <section className={styles.bloc} aria-labelledby="export-qualite">
          <h3 id="export-qualite" className={styles.etiquette}>
            Qualité
          </h3>
          <div className={styles.choixQualite} role="radiogroup" aria-labelledby="export-qualite">
            <button
              type="button"
              role="radio"
              aria-checked={qualite === 'hd1080'}
              className={styles.pastille}
              onClick={() => setQualite('hd1080')}
            >
              1080p
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={quatreK}
              disabled={quatreCinq}
              className={styles.pastille}
              onClick={() => setQualite('uhd4k')}
            >
              4K
            </button>
          </div>
          {conflit && (
            <p className={styles.aide}>
              {quatreCinq ? 'La 4K n’est pas disponible en 4:5.' : 'Le 4:5 n’est pas disponible en 4K.'}{' '}
              {quatreCinq ? 'Décoche le 4:5 pour choisir la 4K.' : 'Repasse en 1080p pour exporter en 4:5.'}
            </p>
          )}
        </section>

        <section className={styles.bloc} aria-labelledby="export-sous-titres">
          <h3 id="export-sous-titres" className={styles.etiquette}>
            Sous-titres
          </h3>
          <label className={`${styles.ligneBientot}`}>
            <input type="checkbox" className={styles.caseReelle} disabled />
            <span className={styles.boite_coche} aria-hidden="true" />
            <span>Sous-titres</span>
            <span className={styles.bientot}>bientôt</span>
          </label>
        </section>

        <section className={styles.bloc} aria-labelledby="export-plus">
          <h3 id="export-plus" className={styles.etiquette}>
            En plus
          </h3>
          <label className={styles.ligneBientot}>
            <input type="checkbox" className={styles.caseReelle} disabled />
            <span className={styles.boite_coche} aria-hidden="true" />
            <span>Résumé écrit et transcription</span>
            <span className={styles.bientot}>bientôt</span>
          </label>
        </section>
      </div>

      <footer className={styles.pied}>
        <div className={styles.infos}>
          <span className={styles.destination}>vers rendus / v{prochaineVersion} /</span>
          <span className={styles.estimation}>{estimation}</span>
        </div>
        <div className={styles.actions}>
          <Bouton onClick={onFermer}>Annuler</Bouton>
          <Bouton variante="principal" disabled={n === 0} onClick={() => onExporter(demande)}>
            {n === 0 ? 'Exporter' : `Exporter ${n} ${n > 1 ? 'fichiers' : 'fichier'}`}
          </Bouton>
        </div>
      </footer>
    </div>
  )
}

function EnCours({ progressions, onAnnuler }: { progressions: ProgressionRendu[]; onAnnuler: () => void }) {
  return (
    <div className={styles.corps}>
      <ul className={styles.liste} aria-label="Avancement du rendu">
        {progressions.map((p) => {
          const pct = Math.round(Math.min(1, Math.max(0, p.etape === 'fini' ? 1 : (p.fraction ?? 0))) * 100)
          const indetermine = p.fraction === undefined && p.etape !== 'fini'
          return (
            <li key={p.format} className={styles.ligneProgression}>
              <div className={styles.enteteLigne}>
                <span className={styles.nomFormat}>{p.format}</span>
                <span className={p.etape === 'echec' ? styles.echec : styles.etape}>{ETAPES[p.etape]}</span>
              </div>
              <div
                role="progressbar"
                aria-label={`Format ${p.format}`}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={indetermine ? undefined : pct}
                aria-valuetext={`${ETAPES[p.etape]}${indetermine ? '' : `, ${pct} %`}`}
                className={`${styles.piste} ${p.etape === 'echec' ? styles.pisteEchec : ''}`}
              >
                <span className={styles.remplissage} style={{ width: `${indetermine ? 30 : pct}%` }} />
              </div>
              {p.etape === 'echec' && p.message && <span className={styles.message}>{p.message}</span>}
            </li>
          )
        })}
      </ul>
      <div className={styles.actions}>
        <Bouton data-autofocus onClick={onAnnuler}>
          Annuler
        </Bouton>
      </div>
    </div>
  )
}

function Fini({ resultat, onOuvrirDossier, onFermer }: { resultat: ResultatRendu; onOuvrirDossier: () => void; onFermer: () => void }) {
  const fichiers = resultat.type === 'version' ? resultat.fichiers.map((f) => f.fichier) : resultat.fichiers
  return (
    <div className={styles.corps}>
      <ul className={styles.liste} aria-label="Fichiers produits">
        {fichiers.map((f) => (
          <li key={f} className={styles.fichier}>
            {f}
          </li>
        ))}
      </ul>
      <div className={styles.actions}>
        <Bouton onClick={onFermer}>Fermer</Bouton>
        <Bouton variante="principal" data-autofocus onClick={onOuvrirDossier}>
          Ouvrir le dossier
        </Bouton>
      </div>
    </div>
  )
}
