import { useCallback, useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { Format, SousTitre } from '../../../types'

type Options = {
  projet: string
  format: Format
  /** Au moins une source est transcrite : sans cela, l'option n'existe pas. */
  disponible: boolean
  /** Change quand il faut recalculer (composition rechargée, transcription enregistrée). */
  version: string | number
}

/** La ligne à montrer au temps `t` : l'intervalle `[debut_s, fin_s[` qui le contient. */
export function ligneAu(sousTitres: SousTitre[], t: number): string[] | null {
  const courant = sousTitres.find((s) => s.debut_s <= t && t < s.fin_s)
  return courant && courant.lignes.length > 0 ? courant.lignes : null
}

/** Sous-titres en surimpression de l'aperçu : désactivés par défaut, calculés sur `scenes/` à l'activation. */
export function useSousTitres({ projet, format, disponible, version }: Options) {
  const [actif, setActif] = useState(false)
  const [sousTitres, setSousTitres] = useState<SousTitre[]>([])

  useEffect(() => {
    if (!actif || !disponible) {
      setSousTitres([])
      return
    }
    let annule = false
    Promise.resolve(invoke<SousTitre[]>('sous_titres_apercu', { projet, format }))
      .then((s) => !annule && setSousTitres(Array.isArray(s) ? s : []))
      .catch(() => !annule && setSousTitres([]))
    return () => {
      annule = true
    }
  }, [actif, disponible, projet, format, version])

  const basculer = useCallback(() => setActif((a) => !a), [])
  return { disponible, actif: actif && disponible, sousTitres, basculer }
}

export type SousTitresApercu = ReturnType<typeof useSousTitres>
