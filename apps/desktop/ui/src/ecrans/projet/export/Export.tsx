import { useEffect, useId, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { DemandeRendu, RapportControle, EtapeRendu, Format, ModeSousTitres, ProgressionRendu, Qualite, ResultatRendu } from '../../../types'
import { demanderCorrectionEcarts, phraseResume, type EtatResume } from './demandeResume'
import { ListeEcarts, phraseEcarts } from '../cartes'
import { Bouton } from '../../../composants/Bouton'
import { usePiecesExportables } from './useClips'
import styles from './Export.module.css'

export type EtatExport =
  | { type: 'choix' }
  | { type: 'en_cours'; progressions: ProgressionRendu[] }
  | { type: 'fini'; resultat: ResultatRendu }
  | { type: 'erreur'; message: string }

export type PropsExport = {
  nomProjet: string
  /** Chemin du projet : sert au contrôle de la charte avant l'export. Sans lui, pas de contrôle. */
  projet?: string
  prochaineVersion: number
  dureeS: number | null
  /** Formats cochés par défaut. */
  formatsProjet: Format[]
  /** Durée estimée en secondes, fournie par l'appelant. */
  estimer: (d: DemandeRendu) => number | null
  /** Au moins une source est transcrite : les sous-titres sont possibles. */
  transcrit?: boolean
  /** Clips de `scenes/clips/`. */
  clips?: string[]
  /** `scenes/image/index.html` existe. Sans cette valeur, la boîte le demande au projet. */
  image?: boolean
  /** `scenes/carrousel/index.html` existe. Sans cette valeur, la boîte le demande au projet. */
  carrousel?: boolean
  /** Où en est la demande du résumé écrit, une fois la version finie. */
  resume?: EtatResume | null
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

type ChoixSousTitres = 'sans' | ModeSousTitres

const SOUS_TITRES: { id: ChoixSousTitres; libelle: string }[] = [
  { id: 'sans', libelle: 'Sans' },
  { id: 'incrustes', libelle: 'Incrustés' },
  { id: 'fichier', libelle: 'Fichier .srt' },
  { id: 'les_deux', libelle: 'Les deux' },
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
          <Fini resultat={etat.resultat} resume={props.resume ?? null} onOuvrirDossier={props.onOuvrirDossier} onFermer={onFermer} />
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

function Choix({ projet, prochaineVersion, formatsProjet, estimer, transcrit = false, clips = [], image, carrousel, onExporter, onFermer }: PropsExport) {
  // L'image et le carrousel ne sont proposés que si leur composition existe.
  const lues = usePiecesExportables(projet ?? '', projet !== undefined && (image === undefined || carrousel === undefined))
  const imagePresente = image ?? lues.image
  const carrouselPresent = carrousel ?? lues.carrousel
  // Cochés par défaut, comme les clips.
  const [sansImage, setSansImage] = useState(false)
  const [sansCarrousel, setSansCarrousel] = useState(false)
  const avecImage = imagePresente && !sansImage
  const avecCarrousel = carrouselPresent && !sansCarrousel
  const [choisis, setChoisis] = useState<Format[]>(() => FORMATS.map((f) => f.id).filter((f) => formatsProjet.includes(f)))
  const [qualite, setQualite] = useState<Qualite>('hd1080')
  const [sousTitres, setSousTitres] = useState<ChoixSousTitres>('sans')
  const [resume, setResume] = useState(false)
  // Clips décochés ; tout est coché par défaut, y compris un clip qui arrive plus tard.
  const [ecartes, setEcartes] = useState<string[]>([])
  const clipsChoisis = clips.filter((c) => !ecartes.includes(c))
  // Contrôle de la charte : en cours, écarts trouvés (l'export attend la décision), ou erreur discrète.
  const [controle, setControle] = useState(false)
  const [rapport, setRapport] = useState<RapportControle | null>(null)
  const [noteControle, setNoteControle] = useState<string | null>(null)
  const [erreurCorrection, setErreurCorrection] = useState<string | null>(null)
  const vivant = useRef(true)
  useEffect(() => {
    vivant.current = true
    return () => {
      vivant.current = false
    }
  }, [])

  const quatreK = qualite === 'uhd4k'
  const quatreCinq = choisis.includes('4:5')
  const conflit = quatreK || quatreCinq

  function basculer(f: Format) {
    setChoisis((c) => (c.includes(f) ? c.filter((x) => x !== f) : FORMATS.map((x) => x.id).filter((x) => x === f || c.includes(x))))
  }

  // Une campagne : les formats du projet et, en plus, une image et/ou un carrousel.
  const formatsCampagne = FORMATS.map((f) => f.id).filter((f) => formatsProjet.includes(f))
  const enCampagne = (imagePresente || carrouselPresent) && formatsCampagne.length > 0
  const piecesCampagne = formatsCampagne.length + (imagePresente ? 1 : 0) + (carrouselPresent ? 1 : 0)
  const toutCoche =
    formatsCampagne.every((f) => choisis.includes(f)) && (!imagePresente || avecImage) && (!carrouselPresent || avecCarrousel)

  function cocherCampagne() {
    setChoisis(formatsCampagne)
    setSansImage(false)
    setSansCarrousel(false)
    // Le 4:5 n'existe pas en 4K.
    if (formatsCampagne.includes('4:5')) setQualite('hd1080')
  }

  const nFormats = choisis.length
  const n = nFormats + clipsChoisis.length + (avecImage ? 1 : 0) + (avecCarrousel ? 1 : 0)
  const demande: DemandeRendu = { genre: { type: 'complet' }, formats: choisis, qualite }
  if (transcrit && sousTitres !== 'sans') demande.sous_titres = sousTitres
  if (clipsChoisis.length > 0) demande.clips = clipsChoisis
  if (resume) demande.transcription = true
  if (avecImage) demande.image = true
  if (avecCarrousel) demande.carrousel = true
  async function lancer() {
    setNoteControle(null)
    setErreurCorrection(null)
    if (!projet) return onExporter(demande)
    setControle(true)
    let trouve: RapportControle | null = null
    try {
      trouve = await invoke<RapportControle | null>('charte_controler', { projet })
    } catch (e) {
      if (vivant.current) setNoteControle(`Contrôle de la charte impossible : ${e instanceof Error ? e.message : String(e)}`)
    }
    if (!vivant.current) return
    setControle(false)
    if (trouve && trouve.ecarts.length > 0) setRapport(trouve)
    else onExporter(demande)
  }

  async function corriger() {
    if (!projet || !rapport) return
    const echec = await demanderCorrectionEcarts(projet, rapport)
    if (!vivant.current) return
    if (echec === null) onFermer()
    else setErreurCorrection(`Je n’ai pas pu prévenir l’agent : ${echec}`)
  }

  const secondes = n > 0 ? estimer(demande) : null
  const estimation =
    n === 0 ? 'choisis au moins un format' : `${secondes === null ? '≈ durée inconnue' : texteEstimation(secondes)} sur ton ordinateur · gratuit`

  return (
    <div className={styles.corps}>
      {enCampagne && (
        <section className={styles.bloc} aria-labelledby="export-campagne">
          <h3 id="export-campagne" className={styles.etiquette}>
            Toute la campagne
          </h3>
          <p className={styles.aideDiscrete}>
            {piecesCampagne} pièces : {formatsCampagne.join(', ')}
            {imagePresente ? ', image' : ''}
            {carrouselPresent ? ', carrousel' : ''}
          </p>
          <div>
            <Bouton taille="petite" disabled={toutCoche} onClick={cocherCampagne}>
              {toutCoche ? 'Toute la campagne est cochée' : 'Tout cocher'}
            </Bouton>
          </div>
        </section>
      )}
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
          <div className={styles.choixQualite} role="radiogroup" aria-labelledby="export-sous-titres" aria-describedby="export-sous-titres-aide">
            {SOUS_TITRES.map((c) => (
              <button
                key={c.id}
                type="button"
                role="radio"
                aria-checked={(transcrit ? sousTitres : 'sans') === c.id}
                disabled={!transcrit}
                className={styles.pastille}
                onClick={() => setSousTitres(c.id)}
              >
                {c.libelle}
              </button>
            ))}
          </div>
          <p id="export-sous-titres-aide" className={styles.aideDiscrete}>
            {transcrit ? 'Tirés de la transcription corrigée' : 'Aucune vidéo transcrite dans ce projet'}
          </p>
        </section>

        <section className={styles.bloc} aria-labelledby="export-plus">
          <h3 id="export-plus" className={styles.etiquette}>
            En plus
          </h3>
          <label className={styles.ligneCase}>
            <input type="checkbox" className={styles.caseReelle} checked={resume} onChange={() => setResume((r) => !r)} />
            <span className={styles.boite_coche} aria-hidden="true" />
            <span>Résumé écrit et transcription</span>
          </label>
          {imagePresente && (
            <label className={styles.ligneCase}>
              <input type="checkbox" className={styles.caseReelle} checked={avecImage} onChange={() => setSansImage((v) => !v)} />
              <span className={styles.boite_coche} aria-hidden="true" />
              <span>Image</span>
              <span className={styles.aideDiscrete}>image.png, tirée de scenes/image/</span>
            </label>
          )}
          {carrouselPresent && (
            <label className={styles.ligneCase}>
              <input type="checkbox" className={styles.caseReelle} checked={avecCarrousel} onChange={() => setSansCarrousel((v) => !v)} />
              <span className={styles.boite_coche} aria-hidden="true" />
              <span>Carrousel</span>
              <span className={styles.aideDiscrete}>une image par seconde de scenes/carrousel/</span>
            </label>
          )}
          {clips.length > 0 && (
            <div className={styles.clips} role="group" aria-labelledby="export-clips">
              <h4 id="export-clips" className={styles.etiquette}>
                Clips · {clips.length}
              </h4>
              {clips.map((c) => (
                <label key={c} className={styles.ligneCase}>
                  <input
                    type="checkbox"
                    className={styles.caseReelle}
                    checked={!ecartes.includes(c)}
                    onChange={() => setEcartes((e) => (e.includes(c) ? e.filter((x) => x !== c) : [...e, c]))}
                  />
                  <span className={styles.boite_coche} aria-hidden="true" />
                  <span>{c}</span>
                </label>
              ))}
            </div>
          )}
        </section>
      </div>

      {rapport && (
        <section className={styles.bloc} aria-label="Écarts à la charte avant l’export">
          <h3 className={styles.etiquette}>Écarts à la charte · {phraseEcarts(rapport.ecarts.length)}</h3>
          <ListeEcarts ecarts={rapport.ecarts} />
          {erreurCorrection && (
            <p role="alert" className={styles.aide}>
              {erreurCorrection}
            </p>
          )}
          <div className={styles.actions}>
            <Bouton variante="principal" onClick={() => void corriger()}>
              Corriger d’abord
            </Bouton>
            <Bouton onClick={() => onExporter(demande)}>Exporter quand même</Bouton>
          </div>
        </section>
      )}
      {noteControle && (
        <p role="status" className={styles.aideDiscrete}>
          {noteControle}
        </p>
      )}

      <footer className={styles.pied}>
        <div className={styles.infos}>
          <span className={styles.destination}>vers rendus / v{prochaineVersion} /</span>
          <span className={styles.estimation}>{estimation}</span>
        </div>
        <div className={styles.actions}>
          <Bouton onClick={onFermer}>Annuler</Bouton>
          <Bouton variante="principal" disabled={n === 0 || controle || rapport !== null} onClick={() => void lancer()}>
            {n === 0 ? 'Exporter' : `Exporter ${n} ${n > 1 ? 'fichiers' : 'fichier'}`}
          </Bouton>
        </div>
      </footer>
    </div>
  )
}

/** « Image » ou « Carrousel » pour la progression d'une pièce (`piece:image`) ; `null` pour un format ou un clip. */
function nomPiece(clip: string | undefined): string | null {
  if (clip === 'piece:image') return 'Image'
  if (clip === 'piece:carrousel') return 'Carrousel'
  return null
}

function EnCours({ progressions, onAnnuler }: { progressions: ProgressionRendu[]; onAnnuler: () => void }) {
  return (
    <div className={styles.corps}>
      <ul className={styles.liste} aria-label="Avancement du rendu">
        {progressions.map((p) => {
          const pct = Math.round(Math.min(1, Math.max(0, p.etape === 'fini' ? 1 : (p.fraction ?? 0))) * 100)
          const piece = nomPiece(p.clip)
          const nom = piece ? `${piece} · ${p.format}` : p.clip ? `Clip ${p.clip} · ${p.format}` : p.format
          const indetermine = p.fraction === undefined && p.etape !== 'fini'
          return (
            <li key={`${p.clip ?? ''}|${p.format}`} className={styles.ligneProgression}>
              <div className={styles.enteteLigne}>
                <span className={styles.nomFormat}>{nom}</span>
                <span className={p.etape === 'echec' ? styles.echec : styles.etape}>{ETAPES[p.etape]}</span>
              </div>
              <div
                role="progressbar"
                aria-label={piece ? `${piece}, format ${p.format}` : p.clip ? `Clip ${p.clip}, format ${p.format}` : `Format ${p.format}`}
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

function Fini({
  resultat,
  resume,
  onOuvrirDossier,
  onFermer,
}: {
  resultat: ResultatRendu
  resume: EtatResume | null
  onOuvrirDossier: () => void
  onFermer: () => void
}) {
  const fichiers = resultat.type === 'version' ? resultat.fichiers.map((f) => f.fichier) : resultat.fichiers
  const annexes = resultat.type === 'version' ? (resultat.annexes ?? []) : []
  const avertissements = resultat.type === 'version' ? (resultat.avertissements ?? []) : []
  return (
    <div className={styles.corps}>
      <ul className={styles.liste} aria-label="Fichiers produits">
        {fichiers.map((f) => (
          <li key={f} className={styles.fichier}>
            {f}
          </li>
        ))}
        {annexes.map((f) => (
          <li key={f} className={`${styles.fichier} ${styles.annexe}`}>
            {f}
          </li>
        ))}
      </ul>
      {avertissements.length > 0 && (
        <ul className={styles.avertissements} aria-label="À savoir">
          {avertissements.map((a) => (
            <li key={a}>{a}</li>
          ))}
        </ul>
      )}
      {resume && (
        <p role="status" className={styles.aideDiscrete}>
          {phraseResume(resume)}
        </p>
      )}
      <div className={styles.actions}>
        <Bouton onClick={onFermer}>Fermer</Bouton>
        <Bouton variante="principal" data-autofocus onClick={onOuvrirDossier}>
          Ouvrir le dossier
        </Bouton>
      </div>
    </div>
  )
}
