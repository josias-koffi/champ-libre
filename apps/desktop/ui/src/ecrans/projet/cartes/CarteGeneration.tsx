import { useState } from 'react'
import { Bouton } from '../../../composants/Bouton'
import type { EtapeGeneration, IndiceLot, IssueGeneration, UsageGeneration } from '../../../types'
import { Carte } from './Carte'
import { NOM_USAGE } from './CarteCout'
import styles from './Carte.module.css'

/** Une génération dans le fil : en cours (`fin` vide) ou terminée. */
export type VueGeneration = {
  usage: UsageGeneration
  etape: EtapeGeneration
  message: string | null
  nom_fournisseur: string
  nom_modele: string
  /** Quelle image d'un lot (« Image 2 sur 5 »). */
  lot?: IndiceLot
  fin: {
    issue: IssueGeneration
    fichier: string | null
    message: string | null
  } | null
}

const PRETE: Record<UsageGeneration, string> = {
  video: 'Vidéo prête',
  image: 'Image prête',
  voix: 'Voix prête',
}

export function phraseEtape(e: EtapeGeneration): string {
  switch (e.type) {
    case 'depart':
      return 'Envoi de la demande…'
    case 'en_file':
      return e.position != null ? `En file d'attente (position ${e.position})` : "En file d'attente"
    case 'en_cours':
      return e.pourcent != null ? `Génération en cours… ${Math.round(e.pourcent)} %` : 'Génération en cours…'
    case 'telechargement':
      return 'Téléchargement'
  }
}

function phraseFin(g: NonNullable<VueGeneration['fin']>, usage: UsageGeneration): string {
  if (g.issue === 'reussie') return g.fichier ? `${PRETE[usage]} : ${g.fichier}` : PRETE[usage]
  if (g.issue === 'annulee') return 'Génération arrêtée'
  return g.message ? `Échec : ${g.message}` : 'Échec de la génération'
}

export function CarteGeneration({ generation: g, onArreter }: { generation: VueGeneration; onArreter: () => void }) {
  const [arret, setArret] = useState(false)
  const enTete = `Génération · ${NOM_USAGE[g.usage].toLowerCase()}`
  const etiquette = `Génération ${NOM_USAGE[g.usage].toLowerCase()} · ${g.nom_fournisseur} · ${g.nom_modele}`
  const modele = (
    <p className={styles.resume}>
      {g.lot && (
        <>
          <strong>{`Image ${g.lot.rang} sur ${g.lot.total}`}</strong>
          {' · '}
        </>
      )}
      {g.nom_fournisseur} · {g.nom_modele}
    </p>
  )

  if (g.fin) {
    return (
      <Carte enTete={enTete} etat="repondue" etiquette={etiquette}>
        <p className={styles.resume} role={g.fin.issue === 'echouee' ? 'alert' : 'status'}>
          <strong>{phraseFin(g.fin, g.usage)}</strong>
        </p>
        {modele}
        {g.fin.issue === 'reussie' && g.fin.message && <p className={styles.detail}>{g.fin.message}</p>}
      </Carte>
    )
  }

  const pourcent = g.etape.type === 'en_cours' ? g.etape.pourcent : null
  return (
    <Carte enTete={enTete} etat="en_attente" etiquette={etiquette}>
      <p className={styles.titre} role="status">
        {arret ? 'Arrêt en cours…' : phraseEtape(g.etape)}
      </p>
      {pourcent != null && (
        <progress className={styles.progression} max={100} value={pourcent} aria-label="Avancement" />
      )}
      {modele}
      {g.message && <p className={styles.detail}>{g.message}</p>}
      <div className={styles.actions}>
        <Bouton
          variante="discret"
          taille="petite"
          disabled={arret}
          onClick={() => {
            setArret(true)
            onArreter()
          }}
        >
          Arrêter
        </Bouton>
      </div>
    </Carte>
  )
}

/** « Préparation des outils de génération (une seule fois)… » ; reste après coup en une ligne. */
export function LignePreparation({ etape, message }: { etape: 'installation' | 'pret' | 'echec'; message: string }) {
  return (
    <p className={styles.resume} role={etape === 'echec' ? 'alert' : 'status'}>
      {message}
    </p>
  )
}
