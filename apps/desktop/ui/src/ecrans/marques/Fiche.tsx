import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { open } from '@tauri-apps/plugin-dialog'
import { Bouton } from '../../composants/Bouton'
import type { Couleur, FichierImporte, Marque, PayloadFin, Police, Regle, Resultat, RoleCouleur, UsagePolice } from '../../types'
import { arianeDossier } from '../Projets'
import { COULEURS_MAX, libelleOrigine, messageErreur, nettoyer, normaliserHex, nouvelleRegle } from './outils'
import { FILTRES_CHARTE } from './fichiers'
import styles from './Marques.module.css'

const ROLES: { valeur: RoleCouleur; libelle: string }[] = [
  { valeur: 'fond', libelle: 'fond' },
  { valeur: 'texte', libelle: 'texte' },
  { valeur: 'accent', libelle: 'accent' },
  { valeur: 'second', libelle: 'second' },
  { valeur: 'autre', libelle: 'autre' },
]
const USAGES: { valeur: UsagePolice; libelle: string }[] = [
  { valeur: 'titres', libelle: 'titres' },
  { valeur: 'texte', libelle: 'texte' },
  { valeur: 'autre', libelle: 'autre' },
]

type Props = {
  dossier: string
  dossierTravail: string | null
  /** Appelé quand la fiche a changé (nom, couleurs, règles) : la liste se relit. */
  onModifiee: () => void
  /** Relance l'agent d'import dans cette marque. */
  onLancerImport: () => void
  onOuvrirProjet?: (chemin: string) => void
}

export function Fiche({ dossier, dossierTravail, onModifiee, onLancerImport, onOuvrirProjet }: Props) {
  const [enregistree, setEnregistree] = useState<Marque | null>(null)
  const [brouillon, setBrouillon] = useState<Marque | null>(null)
  const [erreurLecture, setErreurLecture] = useState<string | null>(null)
  const [erreur, setErreur] = useState<string | null>(null)
  const [projets, setProjets] = useState<Resultat[]>([])
  const [ajoutes, setAjoutes] = useState<FichierImporte[] | null>(null)
  const [nouvelleTexte, setNouvelleTexte] = useState('')
  const modifie = useRef(false)

  const lire = useCallback(
    async (fusion: 'tout' | 'regles') => {
      try {
        const m = await invoke<Marque>('marque_lire', { dossier })
        setErreurLecture(null)
        setEnregistree(m)
        setBrouillon((b) => (fusion === 'regles' && b ? { ...b, regles: m.regles } : m))
        if (fusion === 'tout') modifie.current = false
      } catch (e) {
        setErreurLecture(messageErreur(e))
      }
    },
    [dossier],
  )

  const lireProjets = useCallback(() => {
    invoke<Resultat[]>('marque_projets', { dossier })
      .then(setProjets)
      .catch(() => setProjets([]))
  }, [dossier])

  useEffect(() => {
    void lire('tout')
    lireProjets()
  }, [lire, lireProjets])

  // Quand l'agent a fini son tour dans cette marque, la fiche a pu changer : on la relit (sans écraser une saisie en cours).
  useEffect(() => {
    let fini = false
    let off: (() => void) | undefined
    listen<PayloadFin>('agent:fin', (ev) => {
      if (ev.payload.projet !== `marques/${dossier}`) return
      void lire(modifie.current ? 'regles' : 'tout')
      onModifiee()
    })
      .then((un) => (fini ? un() : (off = un)))
      .catch(() => {})
    return () => {
      fini = true
      off?.()
    }
  }, [dossier, lire, onModifiee])

  if (erreurLecture) {
    return (
      <div className={styles.fiche}>
        <p role="alert" className={styles.erreur}>
          Cette fiche est illisible : {erreurLecture}
        </p>
        <div className={styles.boutons}>
          <Bouton onClick={() => void invoke('marque_ouvrir_dossier', { dossier })}>Ouvrir le dossier</Bouton>
          <Bouton onClick={onLancerImport}>Demander à l’agent de la refaire</Bouton>
        </div>
      </div>
    )
  }
  if (!brouillon || !enregistree) return <p role="status" className={styles.vide}>Lecture de la fiche…</p>

  const sale = JSON.stringify(nettoyer(brouillon)) !== JSON.stringify(nettoyer(enregistree))
  const hexInvalide = brouillon.couleurs.some((c) => normaliserHex(c.hex) === null)
  const nomVide = brouillon.nom.trim() === ''

  function changer(suite: Partial<Marque>) {
    modifie.current = true
    setBrouillon((b) => (b ? { ...b, ...suite } : b))
  }

  async function enregistrer(m: Marque = brouillon!) {
    setErreur(null)
    try {
      await invoke('marque_ecrire', { dossier, marque: nettoyer(m) })
      await lire('tout')
      onModifiee()
      return true
    } catch (e) {
      setErreur(messageErreur(e))
      return false
    }
  }

  async function executer(op: () => Promise<unknown>) {
    setErreur(null)
    try {
      await op()
      await lire('regles')
      onModifiee()
    } catch (e) {
      setErreur(messageErreur(e))
    }
  }

  async function ajouterFichiers() {
    setErreur(null)
    try {
      const choix = await open({ multiple: true, directory: false, filters: FILTRES_CHARTE })
      if (!choix) return
      const fichiers = Array.isArray(choix) ? choix : [choix]
      const importes = await invoke<FichierImporte[]>('marque_importer', { dossier, fichiers })
      setAjoutes(importes)
      await lire(modifie.current ? 'regles' : 'tout')
    } catch (e) {
      setErreur(messageErreur(e))
    }
  }

  const ariane = `${dossierTravail ? arianeDossier(dossierTravail) : 'Documents / Champ Libre'} / marques / ${dossier}`
  const actives = brouillon.regles.filter((r) => r.active).length

  return (
    <div className={styles.fiche}>
      <header className={styles.entete}>
        <div style={{ flex: '1 1 300px', minWidth: 0 }}>
          <p className={styles.chemin}>{ariane}</p>
          <input
            className={styles.titre}
            aria-label="Nom de la marque"
            value={brouillon.nom}
            onChange={(e) => changer({ nom: e.target.value })}
          />
        </div>
        <div className={styles.boutons}>
          <Bouton onClick={() => void ajouterFichiers()}>Ajouter des fichiers à la charte</Bouton>
          <Bouton onClick={() => void executer(() => invoke('marque_ouvrir_dossier', { dossier }))}>
            Ouvrir le dossier
          </Bouton>
        </div>
      </header>

      {sale && (
        <div className={styles.enregistrement} role="group" aria-label="Modifications">
          <span>Tu as modifié la fiche.</span>
          <Bouton
            variante="discret"
            onClick={() => {
              modifie.current = false
              setBrouillon(enregistree)
              setErreur(null)
            }}
          >
            Annuler
          </Bouton>
          <Bouton variante="principal" disabled={hexInvalide || nomVide} onClick={() => void enregistrer()}>
            Enregistrer
          </Bouton>
        </div>
      )}
      {erreur && (
        <p role="alert" className={styles.erreur}>
          {erreur}
        </p>
      )}
      {ajoutes && (
        <p role="status" className={styles.info}>
          <span>
            {ajoutes.length === 0
              ? 'Aucun fichier ajouté.'
              : `${ajoutes.length} fichier${ajoutes.length > 1 ? 's' : ''} ajouté${ajoutes.length > 1 ? 's' : ''} à la charte.`}
          </span>
          {ajoutes.length > 0 && (
            <Bouton
              taille="petite"
              onClick={() => {
                setAjoutes(null)
                onLancerImport()
              }}
            >
              Relancer l’agent pour qu’il les lise
            </Bouton>
          )}
          <Bouton taille="petite" variante="discret" onClick={() => setAjoutes(null)}>
            Plus tard
          </Bouton>
        </p>
      )}

      <div className={styles.grille}>
        <SectionCouleurs couleurs={brouillon.couleurs} onChange={(couleurs) => changer({ couleurs })} />
        <SectionPolices polices={brouillon.polices} onChange={(polices) => changer({ polices })} />
        <SectionLogo logo={brouillon.logo ?? ''} onChange={(logo) => changer({ logo })} />
        <SectionVoix marque={brouillon} onChange={changer} />
      </div>

      <section aria-labelledby="titre-regles" className={styles.section}>
        <div className={styles.sectionTete}>
          <h2 id="titre-regles" className={styles.sectionTitre}>Règles</h2>
          <span className={styles.note}>
            vérifiées avant chaque rendu · {actives} active{actives > 1 ? 's' : ''}
          </span>
        </div>
        {brouillon.regles.length === 0 && <p className={styles.vide}>Aucune règle pour l’instant.</p>}
        <ul className={styles.regles}>
          {brouillon.regles.map((r) => (
            <LigneRegle
              key={r.id}
              regle={r}
              onActiver={(active) => void executer(() => invoke('regle_activer', { dossier, id: r.id, active }))}
              onRetirer={() => void executer(() => invoke('regle_retirer', { dossier, id: r.id }))}
            />
          ))}
        </ul>
        <form
          className={styles.rangee}
          onSubmit={(e) => {
            e.preventDefault()
            if (nouvelleTexte.trim() === '') return
            const suite = { ...brouillon, regles: [...brouillon.regles, nouvelleRegle(brouillon.regles, nouvelleTexte)] }
            void enregistrer(suite).then((ok) => ok && setNouvelleTexte(''))
          }}
        >
          <input
            className={`${styles.champ} ${styles.champLarge}`}
            aria-label="Nouvelle règle"
            placeholder="Ex. Jamais de rouge"
            value={nouvelleTexte}
            onChange={(e) => setNouvelleTexte(e.target.value)}
          />
          <Bouton type="submit" taille="petite" disabled={nouvelleTexte.trim() === ''}>
            Ajouter la règle
          </Bouton>
        </form>
        <p className={styles.note}>
          Quand tu corriges une vidéo (« jamais de rouge »), l’agent te demande s’il doit retenir la règle pour toute la marque.
        </p>
      </section>

      <section aria-labelledby="titre-projets" className={styles.section}>
        <h2 id="titre-projets" className={styles.sectionTitre}>Projets rattachés</h2>
        {projets.length === 0 ? (
          <p className={styles.vide}>Aucun projet n’utilise cette marque.</p>
        ) : (
          <ul className={styles.projets}>
            {projets.map((p) => (
              <li key={p.chemin_relatif}>
                <Bouton taille="petite" onClick={() => onOuvrirProjet?.(p.chemin_relatif)}>
                  {p.nom}
                </Bouton>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  )
}

function SectionCouleurs({ couleurs, onChange }: { couleurs: Couleur[]; onChange: (c: Couleur[]) => void }) {
  const maj = (i: number, suite: Partial<Couleur>) => onChange(couleurs.map((c, j) => (j === i ? { ...c, ...suite } : c)))
  return (
    <section aria-labelledby="titre-couleurs" className={styles.section}>
      <div className={styles.sectionTete}>
        <h2 id="titre-couleurs" className={styles.sectionTitre}>Couleurs</h2>
        <span className={styles.note}>{couleurs.length} sur {COULEURS_MAX}</span>
      </div>
      {couleurs.length === 0 && <p className={styles.vide}>Aucune couleur.</p>}
      {couleurs.map((c, i) => {
        const valide = normaliserHex(c.hex) !== null
        return (
          <div key={i} className={styles.rangee} role="group" aria-label={`Couleur ${i + 1}`}>
            <span className={styles.pastille} style={{ background: valide ? normaliserHex(c.hex)! : 'transparent' }} aria-hidden="true" />
            <input
              className={`${styles.champ} ${styles.champNom}`}
              aria-label={`Nom de la couleur ${i + 1}`}
              value={c.nom}
              onChange={(e) => maj(i, { nom: e.target.value })}
            />
            <input
              className={`${styles.champ} ${styles.champHex} ${valide ? '' : styles.champInvalide}`}
              aria-label={`Valeur de la couleur ${i + 1}`}
              aria-invalid={!valide}
              value={c.hex}
              onChange={(e) => maj(i, { hex: e.target.value })}
            />
            <select
              className={styles.champ}
              aria-label={`Rôle de la couleur ${i + 1}`}
              value={c.role}
              onChange={(e) => maj(i, { role: e.target.value as RoleCouleur })}
            >
              {ROLES.map((r) => (
                <option key={r.valeur} value={r.valeur}>{r.libelle}</option>
              ))}
            </select>
            <Bouton taille="petite" variante="discret" aria-label={`Retirer la couleur ${c.nom || i + 1}`} onClick={() => onChange(couleurs.filter((_, j) => j !== i))}>
              Retirer
            </Bouton>
            {!valide && <p role="alert" className={styles.erreurChamp}>« {c.hex} » n’est pas une couleur : écris-la comme #1f3d36.</p>}
          </div>
        )
      })}
      <div>
        <Bouton
          taille="petite"
          disabled={couleurs.length >= COULEURS_MAX}
          onClick={() => onChange([...couleurs, { nom: 'Nouvelle couleur', hex: '#888888', role: 'autre' }])}
        >
          Ajouter une couleur
        </Bouton>
      </div>
    </section>
  )
}

function SectionPolices({ polices, onChange }: { polices: Police[]; onChange: (p: Police[]) => void }) {
  const maj = (i: number, suite: Partial<Police>) => onChange(polices.map((p, j) => (j === i ? { ...p, ...suite } : p)))
  return (
    <section aria-labelledby="titre-polices" className={styles.section}>
      <h2 id="titre-polices" className={styles.sectionTitre}>Typographie</h2>
      {polices.length === 0 && <p className={styles.vide}>Aucune police.</p>}
      {polices.map((p, i) => (
        <div key={i} className={styles.rangee} role="group" aria-label={`Police ${i + 1}`}>
          <input
            className={`${styles.champ} ${styles.champNom}`}
            aria-label={`Famille de la police ${i + 1}`}
            value={p.famille}
            onChange={(e) => maj(i, { famille: e.target.value })}
          />
          <select
            className={styles.champ}
            aria-label={`Usage de la police ${i + 1}`}
            value={p.usage}
            onChange={(e) => maj(i, { usage: e.target.value as UsagePolice })}
          >
            {USAGES.map((u) => (
              <option key={u.valeur} value={u.valeur}>{u.libelle}</option>
            ))}
          </select>
          <Bouton taille="petite" variante="discret" aria-label={`Retirer la police ${p.famille || i + 1}`} onClick={() => onChange(polices.filter((_, j) => j !== i))}>
            Retirer
          </Bouton>
          <p className={styles.apercuPolice} style={{ fontFamily: `"${p.famille}", var(--police-texte)`, flexBasis: '100%' }}>
            Les mots de ta marque
          </p>
          <p className={styles.fichiers}>{p.fichiers.length > 0 ? p.fichiers.join(' · ') : 'Pas de fichier : police du système'}</p>
        </div>
      ))}
      <div>
        <Bouton taille="petite" onClick={() => onChange([...polices, { famille: '', usage: 'texte', fichiers: [] }])}>
          Ajouter une police
        </Bouton>
      </div>
    </section>
  )
}

function SectionLogo({ logo, onChange }: { logo: string; onChange: (l: string) => void }) {
  const id = useId()
  return (
    <section aria-labelledby="titre-logo" className={styles.section}>
      <h2 id="titre-logo" className={styles.sectionTitre}>Logo</h2>
      <label htmlFor={id} className={styles.etiquetteChamp}>
        Fichier du logo, dans le dossier de la marque
        <input id={id} className={styles.champ} placeholder="logo.svg" value={logo} onChange={(e) => onChange(e.target.value)} />
      </label>
      <p className={styles.note}>{logo ? logo : 'Pas de logo choisi. Ajoute-le avec « Ajouter des fichiers à la charte ».'}</p>
    </section>
  )
}

function SectionVoix({ marque, onChange }: { marque: Marque; onChange: (suite: Partial<Marque>) => void }) {
  const voix = marque.voix ?? { fournisseur: '', nom: '' }
  return (
    <section aria-labelledby="titre-voix" className={styles.section}>
      <h2 id="titre-voix" className={styles.sectionTitre}>Voix et ton</h2>
      <label className={styles.etiquetteChamp}>
        Ton
        <textarea
          className={`${styles.champ} ${styles.zone}`}
          placeholder="Tutoiement, phrases courtes, jamais de jargon."
          value={marque.ton ?? ''}
          onChange={(e) => onChange({ ton: e.target.value })}
        />
      </label>
      <div className={styles.rangee}>
        <label className={`${styles.etiquetteChamp} ${styles.champLarge}`}>
          Fournisseur de la voix
          <input
            className={styles.champ}
            placeholder="Google Gemini TTS"
            value={voix.fournisseur}
            onChange={(e) => onChange({ voix: { ...voix, fournisseur: e.target.value } })}
          />
        </label>
        <label className={`${styles.etiquetteChamp} ${styles.champLarge}`}>
          Nom de la voix
          <input
            className={styles.champ}
            placeholder="Algieba"
            value={voix.nom}
            onChange={(e) => onChange({ voix: { ...voix, nom: e.target.value } })}
          />
        </label>
      </div>
      <p className={styles.note}>L’écoute de la voix viendra avec les fournisseurs.</p>
    </section>
  )
}

function LigneRegle({ regle, onActiver, onRetirer }: { regle: Regle; onActiver: (a: boolean) => void; onRetirer: () => void }) {
  return (
    <li className={`${styles.regle} ${regle.active ? '' : styles.regleInactive}`}>
      <span className={styles.regleTexte}>
        <span>{regle.texte}</span>
        <span className={styles.origine}>{libelleOrigine(regle.origine)}</span>
      </span>
      <button
        type="button"
        role="switch"
        aria-checked={regle.active}
        aria-label={`Activer la règle « ${regle.texte} »`}
        className={styles.interrupteur}
        onClick={() => onActiver(!regle.active)}
      />
      <Bouton taille="petite" variante="discret" aria-label={`Retirer la règle « ${regle.texte} »`} onClick={onRetirer}>
        Retirer
      </Bouton>
    </li>
  )
}
