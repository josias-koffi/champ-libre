import { useCallback, useEffect, useRef, useState, type RefObject, type SyntheticEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { Format, InfoApercu, PayloadAfficher, PayloadPreparation, PayloadRecharger } from '../../../types'
import { envoyerCommande, lireMessage, origineDe, urlHote, type CommandeHote } from './pont'

export type EtatLecteur = {
  /** La composition (ou la vidéo) est chargée : on peut lire et se déplacer. */
  pret: boolean
  enLecture: boolean
  temps: number
  duree: number | null
  /** Un message clair si la composition n'a pas pu être lue. */
  erreur: string | null
}

const INITIAL: EtatLecteur = { pret: false, enLecture: false, temps: 0, duree: null, erreur: null }

/** Une vidéo (essai ou version) lue à la place de la composition. */
export type Media = { chemin: string; url: string }

/** La préparation du rendu : en cours (avec son avancement) ou échouée. */
export type EtatPreparation =
  | { type: 'en_cours'; composant: PayloadPreparation['composant']; recus: number; total: number; message: string }
  | { type: 'echec'; message: string }

type Options = {
  /** Chemin relatif du projet. */
  projet: string
  /** Format actif. */
  format: Format
  /** L'agent demande de passer à ce format. */
  onFormat: (f: Format) => void
}

export type ApercuProjet = {
  info: InfoApercu | null
  /** Échec d'ouverture de l'aperçu. */
  erreur: string | null
  preparation: EtatPreparation | null
  /** URL de la composition du format actif, absente tant qu'elle n'existe pas. */
  composition: string | null
  /** URL de la page hôte à mettre dans l'iframe. */
  src: string | null
  media: Media | null
  etat: EtatLecteur
  /** Durée de la composition (pas celle de la vidéo lue), pour l'estimation de l'export. */
  dureeComposition: number | null
  /** Augmente à chaque rechargement de la composition : de quoi recalculer ce qui en dépend. */
  rechargements: number
  iframeRef: RefObject<HTMLIFrameElement | null>
  videoProps: {
    ref: RefObject<HTMLVideoElement | null>
    src: string | undefined
    onLoadedMetadata: (e: SyntheticEvent<HTMLVideoElement>) => void
    onDurationChange: (e: SyntheticEvent<HTMLVideoElement>) => void
    onTimeUpdate: (e: SyntheticEvent<HTMLVideoElement>) => void
    onPlay: () => void
    onPause: () => void
    onEnded: () => void
    onError: () => void
  }
  basculer: () => void
  aller: (t: number) => void
  /** Lit un fichier du projet (essai, version) à la place de la composition. */
  lireVideo: (chemin: string) => Promise<void>
  revenirComposition: () => void
  /** Rouvre l'aperçu (après une préparation, ou pour réessayer). */
  rouvrir: () => void
  /** Recharge la composition en gardant la position. */
  recharger: () => Promise<void>
  /** Efface l'échec de préparation affiché. */
  fermerPreparation: () => void
  /** Montre la préparation en cours avant même le premier événement. */
  annoncerPreparation: () => void
}

const dureeFinie = (d: number): number | null => (Number.isFinite(d) && d > 0 ? d : null)

function texteErreur(e: unknown): string {
  if (e instanceof Error) return e.message
  return typeof e === 'string' ? e : 'Une erreur est survenue.'
}

/**
 * Tout l'aperçu d'un projet : ouverture auprès du cœur, page hôte (composition), vidéo d'un essai ou d'une
 * version, état de lecture commun, préparation du rendu, événements `apercu:*` et `rendu:preparation`.
 */
export function useApercu({ projet, format, onFormat }: Options): ApercuProjet {
  const [info, setInfo] = useState<InfoApercu | null>(null)
  const [erreur, setErreur] = useState<string | null>(null)
  const [preparation, setPreparation] = useState<EtatPreparation | null>(null)
  const [media, setMedia] = useState<Media | null>(null)
  const [etat, setEtat] = useState<EtatLecteur>(INITIAL)
  const [dureeComposition, setDureeComposition] = useState<number | null>(null)
  const [src, setSrc] = useState<string | null>(null)
  const [rechargements, setRechargements] = useState(0)

  const iframeRef = useRef<HTMLIFrameElement>(null)
  const videoRef = useRef<HTMLVideoElement>(null)
  /** Dernière position connue de la composition : reprise après un changement de format ou une vidéo. */
  const tempsRef = useRef(0)
  const courant = useRef({ projet, format, onFormat, info, media, src, etat })
  courant.current = { projet, format, onFormat, info, media, src, etat }

  const ouvrirAupres = useCallback(
    () =>
      invoke<InfoApercu>('apercu_ouvrir', { projet })
        .then((i) => {
          setInfo(i)
          setErreur(null)
          // HyperFrames n'est pas encore là : le cœur a lancé sa préparation en fond.
          if (!i.pret) setPreparation((p) => p ?? { type: 'en_cours', composant: null, recus: 0, total: 0, message: '' })
          return i
        })
        .catch((e: unknown) => {
          setErreur(texteErreur(e))
          return null
        }),
    [projet],
  )

  // Ouverture à l'arrivée sur le projet, fermeture en le quittant.
  useEffect(() => {
    let annule = false
    setInfo(null)
    setErreur(null)
    setMedia(null)
    tempsRef.current = 0
    void ouvrirAupres().then((i) => {
      if (annule && i) invoke('apercu_fermer', { projet })?.catch?.(() => {})
    })
    return () => {
      annule = true
      invoke('apercu_fermer', { projet })?.catch?.(() => {})
    }
  }, [projet, ouvrirAupres])

  const composition = info?.pret ? (info.compositions.find((c) => c.format === format)?.url ?? null) : null
  const hote = info?.pret ? info.hote : null

  // L'iframe de la page hôte : une URL par composition ; on y reprend là où on en était.
  useEffect(() => {
    if (!hote || !composition || media) {
      setSrc(null)
      return
    }
    setSrc(urlHote(hote, composition, window.location.origin, tempsRef.current))
    setEtat({ ...INITIAL, temps: tempsRef.current })
    setDureeComposition(null)
  }, [hote, composition, media])

  // Retours de la page hôte.
  useEffect(() => {
    if (!src) return
    const origine = origineDe(src)
    const surMessage = (e: MessageEvent) => {
      const m = lireMessage(e, iframeRef.current?.contentWindow ?? null, origine)
      if (!m) return
      switch (m.type) {
        case 'pret':
          setDureeComposition(m.duree > 0 ? m.duree : null)
          setEtat((s) => ({ ...s, pret: true, erreur: null, duree: m.duree > 0 ? m.duree : s.duree }))
          break
        case 'duree':
          setDureeComposition(m.duree > 0 ? m.duree : null)
          setEtat((s) => ({ ...s, duree: m.duree > 0 ? m.duree : null }))
          break
        case 'temps':
          tempsRef.current = m.t
          setEtat((s) => ({ ...s, temps: m.t }))
          break
        case 'lecture':
          setEtat((s) => ({ ...s, enLecture: m.enCours }))
          break
        case 'fin':
          setEtat((s) => ({ ...s, enLecture: false }))
          break
        case 'erreur':
          setEtat((s) => ({ ...s, erreur: m.message }))
          break
        case 'hote':
          break
      }
    }
    window.addEventListener('message', surMessage)
    return () => window.removeEventListener('message', surMessage)
  }, [src])

  const commande = useCallback((c: CommandeHote) => {
    const s = courant.current.src
    if (!s) return
    envoyerCommande(iframeRef.current?.contentWindow ?? null, origineDe(s), c)
  }, [])

  const basculer = useCallback(() => {
    const { media: m, etat: e } = courant.current
    if (m) {
      const v = videoRef.current
      if (!v) return
      if (v.paused) void v.play()?.catch?.(() => {})
      else v.pause()
      return
    }
    commande({ type: e.enLecture ? 'pause' : 'lire' })
  }, [commande])

  const aller = useCallback(
    (t: number) => {
      const borne = Math.max(0, t)
      setEtat((s) => ({ ...s, temps: borne }))
      if (courant.current.media) {
        if (videoRef.current) videoRef.current.currentTime = borne
        return
      }
      tempsRef.current = borne
      commande({ type: 'aller', t: borne })
    },
    [commande],
  )

  const recharger = useCallback(async () => {
    const { info: i, media: m } = courant.current
    if (!i?.pret) return
    // Une composition a pu apparaître : on relit les URL avant de recharger la page.
    await ouvrirAupres()
    setRechargements((n) => n + 1)
    if (!m) commande({ type: 'recharger', t: tempsRef.current })
  }, [commande, ouvrirAupres])

  const revenirComposition = useCallback(() => {
    setMedia(null)
    setEtat({ ...INITIAL, temps: tempsRef.current })
  }, [])

  const lireVideo = useCallback(
    async (chemin: string) => {
      const url = await invoke<string>('media_url', { projet, cheminRelatif: chemin })
      setEtat({ ...INITIAL })
      setMedia({ chemin, url })
    },
    [projet],
  )

  // Événements du cœur.
  useEffect(() => {
    let fini = false
    const offs: UnlistenFn[] = []
    const abonner = (nom: string, f: (payload: never) => void) => {
      void listen(nom, (e) => f(e.payload as never)).then((off) => {
        if (fini) off()
        else offs.push(off)
      })
    }
    abonner('apercu:recharger', (p: PayloadRecharger) => {
      if (p.projet === courant.current.projet) void recharger()
    })
    abonner('apercu:afficher', (p: PayloadAfficher) => {
      if (p.projet !== courant.current.projet) return
      const { format: actif, media: m, onFormat: surFormat } = courant.current
      if (p.temps_s !== null) tempsRef.current = Math.max(0, p.temps_s)
      if (m) setMedia(null)
      if (p.format && p.format !== actif) {
        // Autre format : une autre composition, donc une autre page (qui reprend à `temps_s`).
        surFormat(p.format)
        if (p.recharger) void ouvrirAupres()
        return
      }
      if (p.recharger) {
        void recharger()
      } else if (p.temps_s !== null && !m) {
        aller(p.temps_s)
      }
    })
    abonner('rendu:preparation', (p: PayloadPreparation) => {
      if (p.etape === 'pret') {
        setPreparation(null)
        if (!courant.current.info?.pret) void ouvrirAupres()
      } else if (p.etape === 'echec') {
        setPreparation({ type: 'echec', message: p.message })
      } else {
        setPreparation({ type: 'en_cours', composant: p.composant, recus: p.recus, total: p.total, message: p.message })
      }
    })
    return () => {
      fini = true
      offs.forEach((off) => off())
    }
  }, [recharger, ouvrirAupres, aller])

  const videoProps: ApercuProjet['videoProps'] = {
    ref: videoRef,
    src: media?.url,
    // `currentTarget` n'existe que pendant l'événement : on lit la valeur avant de l'enfermer dans la mise à jour.
    onLoadedMetadata: (e) => {
      const duree = dureeFinie(e.currentTarget.duration)
      setEtat((s) => ({ ...s, pret: true, duree }))
    },
    onDurationChange: (e) => {
      const duree = dureeFinie(e.currentTarget.duration)
      setEtat((s) => ({ ...s, duree }))
    },
    onTimeUpdate: (e) => {
      const temps = e.currentTarget.currentTime
      setEtat((s) => ({ ...s, temps }))
    },
    onPlay: () => setEtat((s) => ({ ...s, enLecture: true })),
    onPause: () => setEtat((s) => ({ ...s, enLecture: false })),
    onEnded: () => setEtat((s) => ({ ...s, enLecture: false })),
    onError: () => setEtat((s) => ({ ...s, erreur: 'Cette vidéo n’a pas pu être lue.' })),
  }

  return {
    info,
    erreur,
    preparation,
    composition,
    src,
    media,
    etat,
    dureeComposition,
    rechargements,
    iframeRef,
    videoProps,
    basculer,
    aller,
    lireVideo,
    revenirComposition,
    rouvrir: () => void ouvrirAupres(),
    recharger,
    fermerPreparation: () => setPreparation(null),
    annoncerPreparation: () =>
      setPreparation((p) => (p?.type === 'en_cours' ? p : { type: 'en_cours', composant: null, recus: 0, total: 0, message: '' })),
  }
}
