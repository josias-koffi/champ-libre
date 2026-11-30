import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Bouton } from '../../composants/Bouton'
import { ChampRecherche } from '../../composants/ChampRecherche'
import { LienNav } from '../../composants/LienNav'
import { Logo } from '../../composants/Logo'
import type { ResultatMarque, ResumeMarque } from '../../types'
import { Discussion } from '../projet/discussion/Discussion'
import { cleDeSession } from '../projet/discussion/cible'
import { Fiche } from './Fiche'
import { NouvelleMarque } from './NouvelleMarque'
import { messageErreur } from './outils'
import styles from './Marques.module.css'

type Props = {
  dossierTravail?: string | null
  /** Retour à l'écran Projets. */
  onRetour: () => void
  onOuvrirProjet?: (chemin: string) => void
  /** Ouvre l'écran Réglages. */
  onOuvrirReglages?: () => void
  /** Ouvre l'écran Templates. */
  onOuvrirTemplates?: () => void
}

/**
 * Écran « Tes marques » : la liste à gauche, la fiche de la marque choisie au milieu (seule partie qui défile), la
 * discussion de l'agent de cette marque à droite, toujours là : elle relit son journal à chaque visite.
 */
export default function Marques({ dossierTravail = null, onRetour, onOuvrirProjet, onOuvrirReglages, onOuvrirTemplates }: Props) {
  const [marques, setMarques] = useState<ResumeMarque[] | null>(null)
  const [erreur, setErreur] = useState<string | null>(null)
  const [choisie, setChoisie] = useState<string | null>(null)
  const [recherche, setRecherche] = useState('')
  const [trouvees, setTrouvees] = useState<Set<string> | null>(null)
  const [nouvelle, setNouvelle] = useState(false)
  const choisieRef = useRef(choisie)
  choisieRef.current = choisie

  const lireListe = useCallback(async () => {
    try {
      const liste = await invoke<ResumeMarque[]>('marques_lister')
      setMarques(liste)
      setErreur(null)
      setChoisie((c) => (c && liste.some((m) => m.dossier === c) ? c : (liste[0]?.dossier ?? null)))
    } catch (e) {
      setErreur(messageErreur(e))
    }
  }, [])

  useEffect(() => {
    void lireListe()
  }, [lireListe])

  useEffect(() => {
    const texte = recherche.trim()
    if (texte === '') {
      setTrouvees(null)
      return
    }
    let actif = true
    invoke<ResultatMarque[]>('marques_chercher', { texte })
      .then((r) => actif && setTrouvees(new Set(r.map((x) => x.dossier.replace(/^marques\//, '')))))
      .catch(() => actif && setTrouvees(null))
    return () => {
      actif = false
    }
  }, [recherche])

  const visibles = useMemo(
    () => (marques ?? []).filter((m) => trouvees === null || trouvees.has(m.dossier)),
    [marques, trouvees],
  )

  async function lancerImport(dossier: string, adresse?: string) {
    setErreur(null)
    try {
      await invoke<string>('marque_lancer_import', adresse ? { dossier, adresse } : { dossier })
    } catch (e) {
      setErreur(messageErreur(e))
    }
  }

  return (
    <div className={styles.page}>
      <nav className={styles.barre} aria-label="Navigation principale">
        <Logo />
        <div className={styles.liens}>
          <LienNav
            href="#projets"
            icone="dossier"
            libelle="Projets"
            onClick={(e) => {
              e.preventDefault()
              onRetour()
            }}
          />
          <LienNav href="#marques" icone="marques" libelle="Marques" actif onClick={(e) => e.preventDefault()} />
          <LienNav
            href="#templates"
            icone="templates"
            libelle="Templates"
            onClick={(e) => {
              e.preventDefault()
              onOuvrirTemplates?.()
            }}
          />
          <LienNav
            href="#reglages"
            icone="reglages"
            libelle="Réglages"
            onClick={(e) => {
              e.preventDefault()
              onOuvrirReglages?.()
            }}
          />
        </div>
        <div className={styles.listeBloc}>
          <h2 className={styles.etiquette}>Tes marques</h2>
          <ChampRecherche libelle="Chercher une marque" placeholder="Chercher une marque" value={recherche} onChange={(e) => setRecherche(e.target.value)} />
          <ul className={styles.liste}>
            {visibles.map((m) => (
              <li key={m.dossier}>
                <button
                  type="button"
                  className={`${styles.ligne} ${m.dossier === choisie ? styles.ligneActive : ''}`}
                  aria-current={m.dossier === choisie ? 'true' : undefined}
                  onClick={() => setChoisie(m.dossier)}
                >
                  <span>{m.nom}</span>
                  {m.erreur ? (
                    <span className={styles.ligneErreur}>Fiche illisible : {m.erreur}</span>
                  ) : (
                    <span className={styles.ligneSous}>
                      {m.nb_couleurs} couleur{m.nb_couleurs > 1 ? 's' : ''} · {m.nb_regles_actives} règle
                      {m.nb_regles_actives > 1 ? 's' : ''} active{m.nb_regles_actives > 1 ? 's' : ''}
                    </span>
                  )}
                </button>
              </li>
            ))}
          </ul>
          {marques && visibles.length === 0 && (
            <p className={styles.note} style={{ padding: '0 10px' }}>
              {trouvees ? 'Aucune marque ne correspond.' : 'Pas encore de marque.'}
            </p>
          )}
          <button type="button" className={styles.nouvelle} onClick={() => setNouvelle(true)}>
            + Nouvelle marque
          </button>
        </div>
      </nav>

      <main className={styles.principal}>
        {erreur && (
          <p role="alert" className={styles.erreur}>
            {erreur}
          </p>
        )}
        {choisie ? (
          <div className={styles.defilement}>
          <Fiche
            key={choisie}
            dossier={choisie}
            dossierTravail={dossierTravail}
            onModifiee={lireListe}
            onLancerImport={() => void lancerImport(choisie)}
            onOuvrirProjet={onOuvrirProjet}
            onOuvrirReglages={onOuvrirReglages}
          />
          </div>
        ) : (
          <div className={styles.fiche}>
            <h1 className={styles.titre} style={{ fontSize: 28 }}>Tes marques</h1>
            <p className={styles.vide}>
              {marques === null ? 'Lecture des marques…' : 'Une marque garde ta charte : couleurs, polices, logo, ton et règles.'}
            </p>
            {marques !== null && <div><Bouton variante="principal" onClick={() => setNouvelle(true)}>Nouvelle marque</Bouton></div>}
          </div>
        )}
        {choisie && (
          <aside className={styles.discussion} aria-label="Discussion avec l’agent">
            <div className={styles.discussionEntete}>
              <h2>Agent de la marque</h2>
            </div>
            <Discussion
              key={choisie}
              className={styles.discussionCorps}
              projet={cleDeSession({ genre: 'marque', dossier: choisie })}
              cible={{ genre: 'marque', dossier: choisie }}
              placeholder="Dis à l’agent ce qu’il doit changer dans la charte…"
            />
          </aside>
        )}
      </main>

      {nouvelle && (
        <NouvelleMarque
          onFermer={() => setNouvelle(false)}
          onCree={(dossier, lancer) => {
            setNouvelle(false)
            setChoisie(dossier)
            setRecherche('')
            void lireListe().then(() => setChoisie(dossier))
            if (lancer) void lancerImport(dossier, lancer.adresse)
          }}
        />
      )}
    </div>
  )
}
