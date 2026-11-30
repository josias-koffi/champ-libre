import { useCallback, useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type {
  DemandeRendu,
  EssaiRendu,
  EtatRendu,
  Format,
  PayloadRenduErreur,
  PayloadRenduFin,
  PayloadRenduProgression,
  ProgressionRendu,
  Version,
} from '../../../types'
import type { EtatExport } from '../export/Export'
import { demanderResume, type EtatResume } from '../export/demandeResume'
import type { Essai } from '../versions/TiroirVersions'

/** Où en est l'essai court du format actif. */
export type EtatEssai =
  | { type: 'repos' }
  | { type: 'en_cours'; format: Format; progression: ProgressionRendu | null }
  | { type: 'erreur'; message: string }

type Options = {
  /** Chemin relatif du projet. */
  projet: string
  format: Format
  /** Durée de la composition, lue dans le lecteur. */
  dureeS: number | null
  /** Un essai fini ou une vidéo de version se lit dans l'aperçu. */
  lireVideo: (chemin: string) => Promise<void>
  /** Une composition vient de changer (retour à une version). */
  rechargerApercu: () => Promise<void>
  revenirComposition: () => void
  /** Le rendu a besoin de se préparer : montrer le bandeau tout de suite. */
  annoncerPreparation: () => void
}

function texte(e: unknown): string {
  if (e instanceof Error) return e.message
  return typeof e === 'string' ? e : 'Une erreur est survenue.'
}

const cleDemande = (d: DemandeRendu) => JSON.stringify([d.genre, d.formats, d.qualite, d.sous_titres, d.clips, d.transcription])

export function useRendu({ projet, format, dureeS, lireVideo, rechargerApercu, revenirComposition, annoncerPreparation }: Options) {
  const [versions, setVersions] = useState<Version[]>([])
  const [essais, setEssais] = useState<EssaiRendu[]>([])
  const [essai, setEssai] = useState<EtatEssai>({ type: 'repos' })
  const [exportEtat, setExportEtat] = useState<EtatExport | null>(null)
  const [, setVersionEstimations] = useState(0)
  const estimations = useRef(new Map<string, number>())
  const demandees = useRef(new Set<string>())
  /** Ce qui a été lancé : les événements `rendu:*` ne disent pas qui les a demandés. */
  const lancement = useRef<'essai' | 'export' | null>(null)
  /** La personne a coché « Résumé écrit et transcription » pour l'export en cours. */
  const resumeVoulu = useRef(false)
  const [resume, setResume] = useState<EtatResume | null>(null)
  const courant = useRef({ projet, dureeS, lireVideo })
  courant.current = { projet, dureeS, lireVideo }

  const rafraichir = useCallback(async () => {
    try {
      const [v, e] = await Promise.all([
        invoke<Version[]>('versions_lister', { projet }),
        invoke<EssaiRendu[]>('essais_lister', { projet }),
      ])
      setVersions(v)
      setEssais(e)
    } catch {
      // Les listes restent celles d'avant : ce n'est pas une raison d'alerter.
    }
  }, [projet])

  useEffect(() => {
    void rafraichir()
    estimations.current.clear()
    demandees.current.clear()
  }, [rafraichir])

  // Événements de rendu.
  useEffect(() => {
    let fini = false
    const offs: UnlistenFn[] = []
    const abonner = (nom: string, f: (payload: never) => void) => {
      void listen(nom, (e) => f(e.payload as never)).then((off) => {
        if (fini) off()
        else offs.push(off)
      })
    }
    abonner('rendu:progression', (p: PayloadRenduProgression) => {
      if (p.projet !== courant.current.projet) return
      if (lancement.current === 'essai') {
        setEssai({ type: 'en_cours', format: p.progression.format, progression: p.progression })
      } else if (lancement.current === 'export') {
        setExportEtat((s) => {
          if (s?.type !== 'en_cours') return s
          // Un format, ou un clip dans un format : la ligne garde sa place, une nouvelle s'ajoute à la fin.
          const meme = (x: ProgressionRendu) => x.format === p.progression.format && x.clip === p.progression.clip
          const connue = s.progressions.some(meme)
          const toutes = connue
            ? s.progressions.map((x) => (meme(x) ? p.progression : x))
            : [...s.progressions, p.progression]
          return { type: 'en_cours', progressions: toutes }
        })
      }
    })
    abonner('rendu:fin', (p: PayloadRenduFin) => {
      if (p.projet !== courant.current.projet) return
      void rafraichir()
      lancement.current = null
      if (p.resultat.type === 'essai') {
        setEssai({ type: 'repos' })
        const fichier = p.resultat.fichiers[0]
        if (fichier) {
          courant.current.lireVideo(fichier).catch((e: unknown) => setEssai({ type: 'erreur', message: texte(e) }))
        }
      } else {
        setExportEtat((s) => (s ? { type: 'fini', resultat: p.resultat } : s))
        if (resumeVoulu.current && p.resultat.type === 'version') {
          resumeVoulu.current = false
          void demanderResume(p.projet, p.resultat.numero).then(setResume)
        }
      }
    })
    abonner('rendu:erreur', (p: PayloadRenduErreur) => {
      if (p.projet !== courant.current.projet) return
      void rafraichir()
      const etait = lancement.current
      lancement.current = null
      resumeVoulu.current = false
      if (etait === 'essai') {
        setEssai(p.annule ? { type: 'repos' } : { type: 'erreur', message: p.message })
      } else if (etait === 'export') {
        setExportEtat((s) => (s ? (p.annule ? { type: 'choix' } : { type: 'erreur', message: p.message }) : s))
      }
    })
    return () => {
      fini = true
      offs.forEach((off) => off())
    }
  }, [rafraichir])

  async function lancer(genre: 'essai' | 'export', demande: DemandeRendu): Promise<string | null> {
    lancement.current = genre
    try {
      const etat = await invoke<EtatRendu>('rendu_etat')
      if (!etat.pret) annoncerPreparation()
    } catch {
      // Sans l'état, on tente quand même : le cœur prépare ce qui manque.
    }
    try {
      await invoke('rendu_lancer', { projet, demande })
      return null
    } catch (e) {
      lancement.current = null
      return texte(e)
    }
  }

  async function lancerEssai() {
    if (essai.type === 'en_cours') return
    setEssai({ type: 'en_cours', format, progression: null })
    const echec = await lancer('essai', { genre: { type: 'essai', secondes: 10 }, formats: [format], qualite: 'hd1080' })
    if (echec) setEssai({ type: 'erreur', message: echec })
  }

  function annuler() {
    void invoke('rendu_annuler', { projet }).catch(() => {})
  }

  async function exporter(demande: DemandeRendu) {
    resumeVoulu.current = demande.transcription === true
    setResume(null)
    setExportEtat({
      type: 'en_cours',
      progressions: demande.formats.map((f) => ({ format: f, etape: 'preparation' })),
    })
    const echec = await lancer('export', demande)
    if (echec) {
      resumeVoulu.current = false
      setExportEtat({ type: 'erreur', message: echec })
    }
  }

  /** « Annuler » de la boîte d'export : arrête le rendu en cours ; après une erreur, revient au choix. */
  function annulerExport() {
    if (exportEtat?.type === 'en_cours') annuler()
    else setExportEtat({ type: 'choix' })
  }

  /**
   * Estimation du temps de rendu : calculée par le cœur (`rendu_estimer`) et gardée en cache ; la première
   * demande rend `null`, puis la boîte se met à jour quand la réponse arrive.
   */
  const estimer = (d: DemandeRendu): number | null => {
    const cle = cleDemande(d)
    const connue = estimations.current.get(cle)
    if (connue !== undefined) return connue
    const duree = courant.current.dureeS
    if (duree === null || demandees.current.has(cle)) return null
    demandees.current.add(cle)
    queueMicrotask(() => {
      invoke<number>('rendu_estimer', { projet: courant.current.projet, demande: d, dureeS: duree })
        .then((s) => {
          estimations.current.set(cle, s)
          setVersionEstimations((v) => v + 1)
        })
        .catch(() => {})
    })
    return null
  }

  async function revenir(numero: number): Promise<void> {
    await invoke('version_revenir', { projet, numero })
    await rafraichir()
    revenirComposition()
    await rechargerApercu()
  }

  const prochaineVersion = versions.reduce((m, v) => Math.max(m, v.numero), 0) + 1
  const essaisTiroir: Essai[] = essais.flatMap((e) =>
    e.format ? [{ fichier: e.fichier, cree_le: e.cree_le, format: e.format }] : [],
  )

  return {
    versions,
    essais: essaisTiroir,
    essai,
    exportEtat,
    resume,
    prochaineVersion,
    lancerEssai,
    annulerRendu: annuler,
    ouvrirExport: () => setExportEtat({ type: 'choix' }),
    fermerExport: () => setExportEtat(null),
    exporter,
    annulerExport,
    estimer,
    revenir,
    effacerErreurEssai: () => setEssai((s) => (s.type === 'erreur' ? { type: 'repos' } : s)),
  }
}
