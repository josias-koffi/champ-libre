import { Bouton } from '../composants/Bouton'
import { Icone } from '../composants/Icone'
import type { Entree, Format, Noeud } from '../types'
import type { useGlisser } from './ProjetsGlisser'
import { dateRelative, pluriel, teinte } from './ProjetsUtils'
import styles from './Projets.module.css'

type Props = {
  titre: string
  /** « Projets / Atelier Lumen » */
  chemin: string
  enfants: Noeud[]
  entrees: Map<string, Entree>
  formats: Record<string, Format[]>
  /** Élément visé par la barre d'actions. */
  cible: { chemin: string; nom: string }
  glisser: ReturnType<typeof useGlisser>
  onSelectionner: (chemin: string) => void
  onFocus: (chemin: string) => void
  onOuvrirProjet: (chemin: string) => void
  onRenommer: () => void
  onSupprimer: () => void
  onOuvrirGestionnaire: () => void
}

export function ProjetsContenu(p: Props) {
  const nbProjets = p.enfants.filter((n) => n.genre === 'projet').length
  const nbDossiers = p.enfants.length - nbProjets
  const racine = p.cible.chemin === ''

  return (
    <section aria-label="Contenu du dossier" className={styles.contenu}>
      <div className={styles.titreBloc}>
        <div>
          <p className={styles.chemin}>{p.chemin}</p>
          <h1 className={styles.titre}>{p.titre}</h1>
        </div>
        <span className={styles.note}>
          {pluriel(nbProjets, 'projet', 'projets')} · {pluriel(nbDossiers, 'dossier', 'dossiers')}
        </span>
      </div>

      <div role="toolbar" aria-label={`Actions sur « ${p.cible.nom} »`} className={styles.outils}>
        <Bouton variante="discret" taille="petite" disabled={racine} onClick={p.onRenommer}>
          Renommer
        </Bouton>
        <Bouton variante="discret" taille="petite" disabled={racine} onClick={p.onSupprimer}>
          Supprimer
        </Bouton>
        <Bouton variante="discret" taille="petite" onClick={p.onOuvrirGestionnaire}>
          Ouvrir dans le gestionnaire de fichiers
        </Bouton>
      </div>

      <div className={styles.grille}>
        {p.enfants.map((n) => {
          const c = n.chemin_relatif
          const glisse = p.glisser.enCours === c ? styles.enGlissement : ''
          if (n.genre === 'dossier') {
            const depot = p.glisser.etat(c)
            return (
              <button
                key={c}
                type="button"
                className={`${styles.carteDossier} ${glisse} ${depot === 'ok' ? styles.depotOk : ''} ${depot === 'refus' ? styles.depotRefus : ''}`}
                onClick={() => p.onSelectionner(c)}
                {...p.glisser.propsSource(c)}
                {...p.glisser.propsCible(c)}
              >
                <span className={styles.iconeDossier}>
                  <Icone nom="dossier" taille={32} epaisseur={1.5} />
                </span>
                <span className={styles.carteTexte}>
                  <span className={styles.carteNom}>{n.nom}</span>
                  <span className={styles.carteMeta}>{pluriel(n.enfants.length, 'élément', 'éléments')}</span>
                </span>
              </button>
            )
          }
          const date = p.entrees.get(c)?.modifie_ms
          const meta = [p.formats[c]?.join(' '), date != null ? dateRelative(date) : null]
            .filter(Boolean)
            .join(' · ')
          return (
            <button
              key={c}
              type="button"
              className={`${styles.carteProjet} ${glisse}`}
              onClick={() => p.onFocus(c)}
              onDoubleClick={() => p.onOuvrirProjet(c)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault()
                  p.onOuvrirProjet(c)
                }
              }}
              {...p.glisser.propsSource(c)}
            >
              <span className={`${styles.vignette} ${styles[`vignette-${teinte(n.nom)}`]}`}>
                <span className={`${styles.coin} ${styles.coinHG}`} />
                <span className={`${styles.coin} ${styles.coinBD}`} />
              </span>
              <span className={styles.carteTexte2}>
                <span className={styles.carteNom}>{n.nom}</span>
                {meta && <span className={styles.carteMeta}>{meta}</span>}
              </span>
            </button>
          )
        })}
        <div className={styles.depot}>
          <span className={styles.iconeDossier}>
            <Icone nom="deposer" taille={26} />
          </span>
          <span className={styles.depotTitre}>Dépose un fichier ici</span>
          <span className={styles.depotSous}>
            Une vidéo, un texte, un PDF : un projet est créé dans ce dossier.
          </span>
        </div>
      </div>
      {p.enfants.length === 0 && (
        <p className={styles.vide}>Ce dossier est vide. Dépose un fichier ou crée un projet pour commencer.</p>
      )}
    </section>
  )
}
