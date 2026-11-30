import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { Bouton } from '../composants/Bouton'
import { Icone } from '../composants/Icone'
import { LienNav } from '../composants/LienNav'
import { Logo } from '../composants/Logo'
import { Modale } from '../composants/Modale'
import modale from '../composants/Modale.module.css'
import type { Arbre, Depart, Entree, EtatAgent, Evenement, Format, GenreAgent, Projet } from '../types'
import { INVITE_TEMPLATE, POINTS_DE_DEPART } from './departs'
import { ProjetDepuisTemplate } from './templates/ProjetDepuisTemplate'
import { ProjetsArbre, type LigneArbre } from './ProjetsArbre'
import { ProjetsContenu } from './ProjetsContenu'
import { useGlisser } from './ProjetsGlisser'
import { ProjetsNouveau } from './ProjetsNouveau'
import { ProjetsRecherche } from './ProjetsRecherche'
import { indexer, lignesVisibles, parentDe, suivre, suivreCles, type Fiche } from './ProjetsUtils'
import styles from './Projets.module.css'

/** « Documents / Champ Libre » : le nom du dossier de travail et celui de son parent. */
export function arianeDossier(chemin: string): string {
  const morceaux = chemin.split(/[\\/]+/).filter(Boolean)
  return morceaux.slice(-2).join(' / ')
}

/** Ce que l'écran retient quand on le quitte : dossier affiché et dossiers dépliés. */
export type MemoireProjets = { selection: string; ouverts: Record<string, boolean> }

type PropsProjets = {
  version?: string | null
  erreurVersion?: string | null
  /** Dossier de travail retenu ; sans lui, le fil d'Ariane garde sa valeur par défaut. */
  dossierTravail?: string | null
  memoire?: MemoireProjets
  onMemoire?: (m: MemoireProjets) => void
  /** Ouvre un projet ; `invite` est l'invite de la discussion à l'ouverture (projet qu'on vient de créer). */
  onOuvrirProjet?: (chemin: string, invite?: string) => void
  /** Ouvre l'écran Marques. */
  onOuvrirMarques?: () => void
  /** Ouvre l'écran Templates. */
  onOuvrirTemplates?: () => void
  onOuvrirReglages?: () => void
}

type Edition = { genre: 'renommer'; chemin: string } | { genre: 'nouveau'; parent: string }

/** Le plus proche dossier encore présent, en remontant. */
function ancetreExistant(index: Map<string, Fiche>, chemin: string): string {
  let c = chemin
  while (c !== '' && index.get(c)?.noeud.genre !== 'dossier') c = parentDe(c)
  return c
}

export default function Projets({
  version,
  erreurVersion,
  dossierTravail,
  memoire,
  onMemoire,
  onOuvrirProjet,
  onOuvrirMarques,
  onOuvrirTemplates,
  onOuvrirReglages,
}: PropsProjets) {
  const [arbre, setArbre] = useState<Arbre | null>(null)
  const [erreurArbre, setErreurArbre] = useState<string | null>(null)
  const [selection, setSelection] = useState(memoire?.selection ?? '')
  const [focus, setFocus] = useState(memoire?.selection ?? '')
  const [ouverts, setOuverts] = useState<Record<string, boolean>>(memoire?.ouverts ?? {})
  const [entrees, setEntrees] = useState<Entree[]>([])
  const [formats, setFormats] = useState<Record<string, Format[]>>({})
  const [edition, setEdition] = useState<Edition | null>(null)
  const [aSupprimer, setASupprimer] = useState<string | null>(null)
  // « Nouveau projet » (vide ou parti d'un point de départ) ; « Partir d'un template » passe par le choix du template.
  const [nouveauProjet, setNouveauProjet] = useState<{ depart?: Depart; nom?: string; invite?: string } | null>(null)
  const [departTemplate, setDepartTemplate] = useState(false)
  const [erreur, setErreur] = useState<string | null>(null)
  const [erreurIndex, setErreurIndex] = useState<string | null>(null)

  const ouvrirProjet = useCallback(
    (chemin: string, invite?: string) => (invite === undefined ? onOuvrirProjet?.(chemin) : onOuvrirProjet?.(chemin, invite)),
    [onOuvrirProjet],
  )

  // Mémoire pour le retour depuis l'écran Projet.
  const memoriser = useRef(onMemoire)
  memoriser.current = onMemoire
  useEffect(() => {
    memoriser.current?.({ selection, ouverts })
  }, [selection, ouverts])

  /** Relit l'arbre ; la sélection et le focus reculent au plus proche dossier si leur chemin a disparu. */
  const lireArbre = useCallback(async () => {
    try {
      const a = await invoke<Arbre>('arbre_lire')
      const index = indexer(a.racine)
      setArbre(a)
      setErreurArbre(null)
      setSelection((s) => ancetreExistant(index, s))
      setFocus((f) => (index.has(f) ? f : ancetreExistant(index, f)))
    } catch (e) {
      setErreurArbre(String(e))
    }
  }, [])

  useEffect(() => {
    let actif = true
    let minuteur: ReturnType<typeof setTimeout> | undefined
    const desabonner: (() => void)[] = []
    const ecouter = <T,>(nom: string, rappel: (charge: T) => void) => {
      listen<T>(nom, (ev) => rappel(ev.payload))
        .then((un) => (actif ? desabonner.push(un) : un()))
        .catch(() => {})
    }

    void lireArbre()
    ecouter<Evenement>('arbre:change', (ev) => {
      if (ev.type === 'renomme') {
        const { de, vers } = ev
        setSelection((s) => suivre(s, de, vers))
        setFocus((f) => suivre(f, de, vers))
        setOuverts((o) => suivreCles(o, de, vers))
      }
      clearTimeout(minuteur)
      minuteur = setTimeout(() => void lireArbre(), 150)
    })
    ecouter<string>('index:erreur', setErreurIndex)
    return () => {
      actif = false
      clearTimeout(minuteur)
      desabonner.forEach((un) => un())
    }
  }, [lireArbre])

  // Contenu du dossier affiché : dates de modification, puis formats des projets visibles.
  useEffect(() => {
    if (!arbre) return
    let actif = true
    invoke<Entree[]>('dossier_lister', { chemin: selection })
      .then((liste) => {
        if (!actif) return
        setEntrees(liste)
        const projets = liste.filter((e) => e.genre === 'projet')
        return Promise.all(
          projets.map((e) =>
            invoke<Projet>('projet_lire', { chemin: e.chemin_relatif })
              .then((pr) => [e.chemin_relatif, pr.formats] as const)
              .catch(() => null),
          ),
        ).then((paires) => {
          if (!actif) return
          setFormats(Object.fromEntries(paires.filter((x) => x !== null)))
        })
      })
      .catch((e: unknown) => {
        if (actif) setErreur(String(e))
      })
    return () => {
      actif = false
    }
  }, [arbre, selection])

  const index = useMemo(() => (arbre ? indexer(arbre.racine) : new Map<string, Fiche>()), [arbre])
  const entreesParChemin = useMemo(() => new Map(entrees.map((e) => [e.chemin_relatif, e])), [entrees])

  const fiche = index.get(selection)
  const dossierAffiche = fiche?.noeud ?? arbre?.racine
  const enfants = dossierAffiche?.enfants ?? []
  const titre = selection === '' ? 'Projets' : (dossierAffiche?.nom ?? '')
  const chemin = ['Projets', ...(selection === '' ? [] : selection.split('/'))].join(' / ')

  // Élément visé par les actions : celui qui a le focus dans l'arbre, sinon le dossier affiché.
  const cheminCible = index.has(focus) ? focus : selection
  const cible = { chemin: cheminCible, nom: cheminCible === '' ? 'Projets' : (index.get(cheminCible)?.noeud.nom ?? '') }

  const lignes = useMemo<LigneArbre[]>(() => {
    if (!arbre) return []
    const visibles = lignesVisibles(arbre.racine, ouverts).map((f): LigneArbre => ({ type: 'noeud', fiche: f }))
    if (edition?.genre !== 'nouveau') return visibles
    const parent = edition.parent
    const i = visibles.findIndex((l) => l.type === 'noeud' && l.fiche.noeud.chemin_relatif === parent)
    const niveau = parent === '' ? 0 : (index.get(parent)?.niveau ?? 0) + 1
    visibles.splice(i + 1, 0, { type: 'nouveau', niveau })
    return visibles
  }, [arbre, ouverts, edition, index])

  async function executer(op: () => Promise<unknown>): Promise<boolean> {
    setErreur(null)
    try {
      await op()
      return true
    } catch (e) {
      setErreur(String(e))
      return false
    }
  }

  function ouvrirAncetres(chemin: string) {
    setOuverts((o) => {
      const suite = { ...o }
      for (let c = parentDe(chemin); c !== ''; c = parentDe(c)) suite[c] = true
      return suite
    })
  }

  function selectionner(c: string) {
    setSelection(c)
    setFocus(c)
    if (c !== '') setOuverts((o) => (o[c] ? o : { ...o, [c]: true }))
  }

  function basculer(c: string, ouvert: boolean) {
    setOuverts((o) => ({ ...o, [c]: ouvert }))
  }

  function nouveauDossier() {
    setErreur(null)
    if (selection !== '') setOuverts((o) => ({ ...o, [selection]: true }))
    ouvrirAncetres(selection)
    setEdition({ genre: 'nouveau', parent: selection })
  }

  function renommer(c: string) {
    if (c === '' || !index.has(c)) return
    setErreur(null)
    ouvrirAncetres(c)
    setEdition({ genre: 'renommer', chemin: c })
  }

  async function validerNom(nom: string) {
    if (!edition) return
    if (edition.genre === 'nouveau') {
      if (nom === '') return setEdition(null)
      const ok = await executer(() => invoke('dossier_creer', { parent: edition.parent, nom }))
      if (ok) setEdition(null)
    } else {
      if (nom === '' || nom === index.get(edition.chemin)?.noeud.nom) return setEdition(null)
      const ok = await executer(() => invoke('element_renommer', { chemin: edition.chemin, nouveauNom: nom }))
      if (ok) setEdition(null)
    }
  }

  async function supprimer() {
    const c = aSupprimer
    setASupprimer(null)
    if (c === null) return
    await executer(() => invoke('element_supprimer', { chemin: c }))
  }

  async function deplacer(source: string, nouveauParent: string) {
    const ok = await executer(() => invoke('element_deplacer', { chemin: source, nouveauParent }))
    if (ok && nouveauParent !== '') setOuverts((o) => ({ ...o, [nouveauParent]: true }))
  }
  const glisser = useGlisser((s, c) => void deplacer(s, c))

  // Ctrl/⌘ N : nouveau projet.
  useEffect(() => {
    function surTouche(e: KeyboardEvent) {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'n') {
        e.preventDefault()
        setNouveauProjet({})
      }
    }
    window.addEventListener('keydown', surTouche)
    return () => window.removeEventListener('keydown', surTouche)
  }, [])

  const nomASupprimer = aSupprimer === null ? '' : (index.get(aSupprimer)?.noeud.nom ?? aSupprimer)
  const depotRacine = glisser.etat('')

  return (
    <div className={styles.page}>
      <nav className={styles.barre} aria-label="Navigation principale">
        <Logo />
        <div className={styles.liens}>
          <LienNav href="#projets" icone="dossier" libelle="Projets" actif />
          <LienNav
            href="#marques"
            icone="marques"
            libelle="Marques"
            onClick={(e) => {
              e.preventDefault()
              onOuvrirMarques?.()
            }}
          />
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
        <div className={styles.etat}>
          <EtatDeLAgent />
          <p className={styles.version}>
            {erreurVersion ? 'version inconnue' : version ? `v${version}` : '…'}
          </p>
        </div>
      </nav>

      <main className={styles.principal}>
        <header className={styles.entete}>
          <p className={styles.ariane}>
            {(dossierTravail && arianeDossier(dossierTravail)) || 'Documents / Champ Libre'}
          </p>
          <div className={styles.actions}>
            <ProjetsRecherche onOuvrirProjet={ouvrirProjet} />
            <Bouton variante="fantome" onClick={nouveauDossier}>
              Nouveau dossier
            </Bouton>
            <Bouton variante="principal" onClick={() => setNouveauProjet({})}>
              Nouveau projet
            </Bouton>
          </div>
        </header>

        {erreur && (
          <p role="alert" className={styles.erreur}>
            <span>{erreur}</span>
            <button type="button" className={styles.fermer} onClick={() => setErreur(null)}>
              Fermer
            </button>
          </p>
        )}
        {erreurArbre && (
          <p role="alert" className={styles.erreur}>
            {erreurArbre}
          </p>
        )}

        <section aria-label="Commencer" className={styles.departs}>
          {POINTS_DE_DEPART.map((p) => (
            <button
              key={p.titre}
              type="button"
              className={styles.depart}
              onClick={() =>
                p.depart === 'template'
                  ? setDepartTemplate(true)
                  : setNouveauProjet({ depart: p.depart, nom: p.nom, invite: p.invite })
              }
            >
              <span className={styles.departIcone}>
                <Icone nom={p.icone} taille={22} />
              </span>
              <span className={styles.departTitre}>{p.titre}</span>
              <span className={styles.departSous}>{p.sousTitre}</span>
            </button>
          ))}
        </section>

        <div
          className={styles.corps}
          onKeyDown={(e) => {
            if ((e.target as HTMLElement).tagName === 'INPUT') return
            if (e.key === 'F2') {
              e.preventDefault()
              renommer(cheminCible)
            } else if (e.key === 'Delete' && cheminCible !== '') {
              e.preventDefault()
              setASupprimer(cheminCible)
            }
          }}
        >
          <section aria-label="Arborescence" className={styles.arbre}>
            <div className={styles.arbreEntete}>
              <button
                type="button"
                className={`${styles.etiquetteBouton} ${selection === '' ? styles.etiquetteActive : ''} ${depotRacine === 'ok' ? styles.depotOk : ''}`}
                aria-current={selection === '' ? 'true' : undefined}
                onClick={() => selectionner('')}
                {...glisser.propsCible('')}
              >
                Projets
              </button>
              <span className={styles.note}>synchro avec le disque</span>
            </div>
            {erreurIndex && (
              <p role="status" className={styles.noteIndex}>
                Recherche indisponible : {erreurIndex}
              </p>
            )}
            <ProjetsArbre
              lignes={lignes}
              ouverts={ouverts}
              selection={selection}
              focus={focus}
              renommage={edition?.genre === 'renommer' ? edition.chemin : null}
              glisser={glisser}
              onSelectionner={selectionner}
              onBasculer={basculer}
              onFocus={setFocus}
              onOuvrirProjet={ouvrirProjet}
              onRenommer={renommer}
              onSupprimer={setASupprimer}
              onValiderNom={(n) => void validerNom(n)}
              onAnnulerEdition={() => setEdition(null)}
            />
            <p className={styles.aide}>
              Glisse un dossier ici ou range-le dans le Finder ou l’Explorateur : il apparaît des deux côtés.
            </p>
          </section>

          {arbre ? (
            <ProjetsContenu
              titre={titre}
              chemin={chemin}
              enfants={enfants}
              entrees={entreesParChemin}
              formats={formats}
              cible={cible}
              glisser={glisser}
              onSelectionner={selectionner}
              onFocus={setFocus}
              onOuvrirProjet={ouvrirProjet}
              onRenommer={() => renommer(cheminCible)}
              onSupprimer={() => setASupprimer(cheminCible)}
              onOuvrirGestionnaire={() =>
                void executer(() => invoke('ouvrir_dans_gestionnaire', { chemin: cheminCible }))
              }
            />
          ) : (
            <section aria-label="Contenu du dossier" className={styles.contenu}>
              {!erreurArbre && <p role="status" className={styles.vide}>Lecture du dossier de travail…</p>}
            </section>
          )}
        </div>
      </main>

      {aSupprimer !== null && (
        <Modale titre={`Supprimer « ${nomASupprimer} » ?`} onFermer={() => setASupprimer(null)}>
          <p className={modale.texte}>
            « {nomASupprimer} » ira dans la corbeille de l’ordinateur. Tu pourras l’y retrouver.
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

      {nouveauProjet && (
        <ProjetsNouveau
          parent={selection}
          depart={nouveauProjet.depart}
          nomInitial={nouveauProjet.nom}
          onFermer={() => setNouveauProjet(null)}
          onCree={(c) => {
            const invite = nouveauProjet.invite
            setNouveauProjet(null)
            ouvrirProjet(c, invite)
          }}
        />
      )}

      {departTemplate && (
        <ProjetDepuisTemplate
          parent={selection}
          onFermer={() => setDepartTemplate(false)}
          onCree={(c) => {
            setDepartTemplate(false)
            ouvrirProjet(c, INVITE_TEMPLATE)
          }}
        />
      )}
    </div>
  )
}


const NOMS_AGENTS: Record<GenreAgent, string> = { claude_code: 'Claude Code', codex: 'Codex', gemini: 'Gemini CLI' }

/** L'agent qui sera lancé, en une ligne : son nom, ou « aucun » s'il manque quelque chose. */
function EtatDeLAgent() {
  const [texte, setTexte] = useState('Agent : …')
  useEffect(() => {
    let actif = true
    invoke<EtatAgent>('agent_etat')
      .then((etat) => {
        if (!actif) return
        const choisi = etat.trouves.find((a) => a.genre === etat.choisi)
        if (etat.probleme || !choisi) return setTexte('Agent : aucun')
        // En développement, le faux agent se signale par sa version.
        const nom = choisi.version?.startsWith('Faux agent') ? choisi.version : NOMS_AGENTS[choisi.genre]
        setTexte(`Agent : ${nom}`)
      })
      .catch(() => actif && setTexte('Agent : inconnu'))
    return () => {
      actif = false
    }
  }, [])
  return <p className={styles.agent}>{texte}</p>
}
