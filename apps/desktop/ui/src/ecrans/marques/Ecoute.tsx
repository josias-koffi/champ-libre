import { useEffect, useRef, useState, type ReactNode } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { Bouton } from '../../composants/Bouton'
import { texteMontant } from '../../composants/montant'
import type { ErreurEcoute, PayloadPreparationGeneration, ResultatEcoute } from '../../types'
import { messageErreur } from './outils'
import stylesMarques from './Marques.module.css'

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

/** Les trois classes de mise en page : une rangée, une note, une erreur. Par défaut celles des marques. */
export type ClassesEcoute = { rangee: string; note: string; erreur: string }

type Props = {
  /** Identifiant du fournisseur ; absent : l'écoute est désactivée. */
  fournisseur?: string
  /** Nom à afficher, pour l'aide quand la clé manque. */
  nomFournisseur?: string
  modele?: string
  voix: string
  /** La phrase dite ; absente : la phrase par défaut de l'app. */
  texte?: string | null
  desactive?: boolean
  /** Ajouté dans la rangée du bouton (une aide, par exemple). */
  indice?: ReactNode
  /** Ouvre Réglages › Fournisseurs et clés. */
  onOuvrirReglages?: () => void
  classes?: ClassesEcoute
}

/**
 * Écouter environ cinq secondes d'une voix : `voix_ecouter`, accord demandé si l'écoute est payante, lecteur
 * `<audio>` ensuite, sans coût la seconde fois (cache). Pour repartir de zéro quand la voix change, changer sa `key`.
 */
export function Ecoute({
  fournisseur,
  nomFournisseur,
  modele,
  voix,
  texte,
  desactive,
  indice,
  onOuvrirReglages,
  classes = stylesMarques as ClassesEcoute,
}: Props) {
  const [etat, setEtat] = useState<Etat>({ genre: 'repos' })
  const numero = useRef(0)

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

  function reinitialiser() {
    numero.current += 1
    setEtat({ genre: 'repos' })
  }

  async function ecouter(accepter: boolean) {
    if (!fournisseur) return
    const mien = ++numero.current
    setEtat({ genre: 'attente', preparation: false })
    try {
      const r = await invoke<ResultatEcoute>('voix_ecouter', {
        fournisseur,
        modele,
        voix: voix.trim(),
        ...(texte ? { texte } : {}),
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
        message: cle ? `Ajoute une clé ${nomFournisseur ?? fournisseur} dans Réglages › Fournisseurs et clés.` : erreur.message,
      })
    }
  }

  const attente = etat.genre === 'attente'
  const peutEcouter = !!fournisseur && voix.trim() !== '' && !attente && !desactive

  return (
    <>
      <div className={classes.rangee}>
        <Bouton taille="petite" disabled={!peutEcouter} onClick={() => void ecouter(false)}>
          {attente ? 'Écoute en cours…' : 'Écouter'}
        </Bouton>
        {indice}
        {etat.genre === 'attente' && (
          <span role="status" className={classes.note}>
            {etat.preparation ? 'Préparation des outils de génération (une seule fois)…' : 'Génération de l’écoute…'}
          </span>
        )}
        {etat.genre === 'accord' && (
          <>
            <span role="status" className={classes.note}>Écouter coûte {texteMontant(etat.devis)}</span>
            <Bouton taille="petite" variante="principal" onClick={() => void ecouter(true)}>Écouter quand même</Bouton>
            <Bouton taille="petite" variante="discret" onClick={reinitialiser}>Annuler</Bouton>
          </>
        )}
      </div>
      {etat.genre === 'pret' && (
        <>
          <audio controls autoPlay src={etat.url} aria-label={`Écoute de la voix ${voix}`} />
          {etat.gratuit && <p className={classes.note}>Écoute déjà faite : rien n’a été dépensé.</p>}
        </>
      )}
      {etat.genre === 'erreur' && (
        <div className={classes.rangee}>
          <p role="alert" className={classes.erreur}>{etat.message}</p>
          {etat.cle && onOuvrirReglages && (
            <Bouton taille="petite" onClick={onOuvrirReglages}>Ouvrir les réglages</Bouton>
          )}
        </div>
      )}
    </>
  )
}
