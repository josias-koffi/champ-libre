import { useCallback, useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { open } from '@tauri-apps/plugin-dialog'
import type { EtatSource } from '../../../types/EtatSource'
import type { EtatSources } from '../../../types/EtatSources'

function texte(e: unknown): string {
  if (e instanceof Error) return e.message
  return typeof e === 'string' ? e : 'Une erreur est survenue.'
}

/** Filtres du sélecteur de fichiers natif. */
export const FILTRES_SOURCES = [
  { name: 'Vidéos', extensions: ['mp4', 'mov', 'mkv', 'webm', 'avi', 'm4v'] },
  { name: 'Sons', extensions: ['mp3', 'wav', 'm4a', 'aac', 'flac', 'ogg'] },
  { name: 'Tous les fichiers', extensions: ['*'] },
]

/** Sources du projet : état initial, mises à jour de l'événement `sources`, et les actions. */
export function useSources(projet: string) {
  const [sources, setSources] = useState<EtatSource[]>([])
  const [erreur, setErreur] = useState<string | null>(null)
  const projetCourant = useRef(projet)
  projetCourant.current = projet

  useEffect(() => {
    let fini = false
    let desabonner: (() => void) | null = null
    setSources([])
    setErreur(null)

    // Un événement plus récent que la lecture initiale gagne.
    let recu = false
    Promise.resolve(listen<EtatSources>('sources', (evt) => {
      if (fini || evt.payload.projet !== projet) return
      recu = true
      setSources(evt.payload.sources)
    }))
      .then((off) => {
        if (fini) off?.()
        else desabonner = off ?? null
      })
      .catch(() => {})

    Promise.resolve(invoke<EtatSources>('sources_etat', { projet }))
      .then((e) => {
        if (!fini && !recu && e && e.projet === projet) setSources(e.sources)
      })
      .catch(() => {})

    return () => {
      fini = true
      desabonner?.()
    }
  }, [projet])

  const importer = useCallback(async (chemins: string[]) => {
    if (chemins.length === 0) return
    setErreur(null)
    try {
      await invoke('sources_importer', { projet: projetCourant.current, chemins })
    } catch (e) {
      setErreur(texte(e))
    }
  }, [])

  /** Ouvre le sélecteur de fichiers natif, puis importe ce qui est choisi. */
  const ajouter = useCallback(async () => {
    try {
      const choix = await open({ multiple: true, directory: false, filters: FILTRES_SOURCES })
      if (!choix) return
      await importer(Array.isArray(choix) ? choix : [choix])
    } catch (e) {
      setErreur(texte(e))
    }
  }, [importer])

  const annuler = useCallback(async (chemin: string) => {
    try {
      await invoke('sources_annuler', { projet: projetCourant.current, chemin })
    } catch (e) {
      setErreur(texte(e))
    }
  }, [])

  const relancer = useCallback(async () => {
    setErreur(null)
    try {
      await invoke('sources_relancer', { projet: projetCourant.current })
    } catch (e) {
      setErreur(texte(e))
    }
  }, [])

  return { sources, erreur, importer, ajouter, annuler, relancer }
}

export type Sources = ReturnType<typeof useSources>
