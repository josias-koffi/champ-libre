import { useCallback, useEffect, useMemo, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Bouton } from '../../composants/Bouton'
import { ChampRecherche } from '../../composants/ChampRecherche'
import { LienNav } from '../../composants/LienNav'
import { Logo } from '../../composants/Logo'
import { Modale } from '../../composants/Modale'
import modale from '../../composants/Modale.module.css'
import type { ResultatTemplate, ResumeTemplate } from '../../types'
import { INVITE_TEMPLATE } from '../departs'
import { ApercuTemplate } from './ApercuTemplate'
import { Detail } from './Detail'
import { ProjetDepuisTemplate } from './ProjetDepuisTemplate'
import styles from './Templates.module.css'

type Props = {
  dossierTravail?: string | null
  /** Retour à l'écran Projets. */
  onRetour: () => void
  onOuvrirMarques?: () => void
  onOuvrirReglages?: () => void
  /** Ouvre le projet créé, avec l'invite de la discussion. */
  onOuvrirProjet?: (chemin: string, invite?: string) => void
}

/**
 * Écran « Templates » : les vidéos enregistrées comme modèles (même structure, contenu qui change).
 * La grille à gauche, la fiche du template choisi à droite ; chacune défile chez soi.
 */
export default function Templates({ dossierTravail = null, onRetour, onOuvrirMarques, onOuvrirReglages, onOuvrirProjet }: Props) {
  const [liste, setListe] = useState<ResumeTemplate[] | null>(null)
  const [erreur, setErreur] = useState<string | null>(null)
  const [choisi, setChoisi] = useState<string | null>(null)
  const [recherche, setRecherche] = useState('')
  const [trouves, setTrouves] = useState<Set<string> | null>(null)
  const [nouveauProjet, setNouveauProjet] = useState(false)
  const [aSupprimer, setASupprimer] = useState<ResumeTemplate | null>(null)

  const lire = useCallback(async () => {
    try {
      const l = await invoke<ResumeTemplate[]>('templates_lister')
      setListe(l)
      setErreur(null)
      setChoisi((c) => (c && l.some((t) => t.dossier === c) ? c : null))
    } catch (e) {
      setErreur(String(e))
    }
  }, [])

  useEffect(() => {
    void lire()
  }, [lire])

  useEffect(() => {
    const texte = recherche.trim()
    if (texte === '') {
      setTrouves(null)
      return
    }
    let actif = true
    invoke<ResultatTemplate[]>('templates_chercher', { texte })
      .then((r) => actif && setTrouves(new Set(r.map((x) => x.dossier.replace(/^templates\//, '')))))
      .catch(() => actif && setTrouves(null))
    return () => {
      actif = false
    }
  }, [recherche])

  const visibles = useMemo(() => (liste ?? []).filter((t) => trouves === null || trouves.has(t.dossier)), [liste, trouves])
  const courant = liste?.find((t) => t.dossier === choisi) ?? null

  async function supprimer() {
    const t = aSupprimer
    setASupprimer(null)
    if (!t) return
    try {
      await invoke('template_supprimer', { dossier: t.dossier })
      await lire()
    } catch (e) {
      setErreur(String(e))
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
          <LienNav
            href="#marques"
            icone="marques"
            libelle="Marques"
            onClick={(e) => {
              e.preventDefault()
              onOuvrirMarques?.()
            }}
          />
          <LienNav href="#templates" icone="templates" libelle="Templates" actif onClick={(e) => e.preventDefault()} />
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
      </nav>

      <main className={styles.principal}>
        <section className={styles.liste} aria-label="Tes templates">
          <header className={styles.entete}>
            <div>
              <h1 className={styles.titre}>Templates</h1>
              <p className={styles.sous}>Les vidéos enregistrées comme modèles : même structure, contenu qui change.</p>
            </div>
            <ChampRecherche
              className={styles.recherche}
              libelle="Chercher un template"
              placeholder="Chercher un template"
              value={recherche}
              onChange={(e) => setRecherche(e.target.value)}
            />
          </header>
          {erreur && (
            <p role="alert" className={styles.erreur}>
              {erreur}
            </p>
          )}
          <div className={styles.defilement}>
            {liste === null ? (
              !erreur && (
                <p role="status" className={styles.vide}>
                  Lecture des templates…
                </p>
              )
            ) : liste.length === 0 ? (
              <p className={styles.vide}>
                Tu n’as pas encore de template : enregistre un projet réussi comme template depuis son en-tête.
              </p>
            ) : visibles.length === 0 ? (
              <p className={styles.vide}>Aucun template ne correspond.</p>
            ) : (
              <ul className={styles.grille} aria-label="Templates">
                {visibles.map((t) => (
                  <li key={t.dossier}>
                    <button
                      type="button"
                      className={`${styles.vignette} ${t.dossier === choisi ? styles.vignetteActive : ''}`}
                      aria-pressed={t.dossier === choisi}
                      aria-label={t.nom}
                      onClick={() => setChoisi(t.dossier)}
                    >
                      <ApercuTemplate dossier={t.dossier} aUnApercu={t.a_un_apercu} nom={t.nom} />
                      <span className={styles.vignetteNom}>{t.nom}</span>
                      {t.erreur ? (
                        <span className={styles.vignetteSous}>Fiche illisible : {t.erreur}</span>
                      ) : (
                        <>
                          {t.description && <span className={styles.vignetteSous}>{t.description}</span>}
                          {t.formats.length > 0 && <span className={styles.vignetteSous}>{t.formats.join(' · ')}</span>}
                        </>
                      )}
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </section>

        {courant && !courant.erreur && (
          <Detail
            key={courant.dossier}
            dossier={courant.dossier}
            dossierTravail={dossierTravail}
            onModifie={() => void lire()}
            onNouveauProjet={() => setNouveauProjet(true)}
            onSupprimer={() => setASupprimer(courant)}
          />
        )}
        {courant?.erreur && (
          <aside className={styles.detail} aria-label="Détail du template">
            <p role="alert" className={styles.erreur}>
              La fiche de « {courant.nom} » est illisible : {courant.erreur}
            </p>
            <div className={styles.boutons}>
              <Bouton variante="discret" onClick={() => setASupprimer(courant)}>
                Supprimer
              </Bouton>
            </div>
          </aside>
        )}
      </main>

      {nouveauProjet && courant && (
        <ProjetDepuisTemplate
          parent=""
          dossier={courant.dossier}
          onFermer={() => setNouveauProjet(false)}
          onCree={(chemin) => {
            setNouveauProjet(false)
            onOuvrirProjet?.(chemin, INVITE_TEMPLATE)
          }}
        />
      )}

      {aSupprimer && (
        <Modale titre={`Supprimer « ${aSupprimer.nom} » ?`} onFermer={() => setASupprimer(null)}>
          <p className={modale.texte}>
            Le template ira dans la corbeille de l’ordinateur. Les projets déjà créés avec lui ne changent pas.
          </p>
          <div className={modale.actions}>
            <Bouton variante="discret" data-autofocus onClick={() => setASupprimer(null)}>
              Annuler
            </Bouton>
            <Bouton variante="principal" onClick={() => void supprimer()}>
              Mettre à la corbeille
            </Bouton>
          </div>
        </Modale>
      )}
    </div>
  )
}
