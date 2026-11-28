import { useEffect, useRef, type KeyboardEvent } from 'react'
import { ChampNom } from '../composants/ChampNom'
import { Icone } from '../composants/Icone'
import type { useGlisser } from './ProjetsGlisser'
import type { Fiche } from './ProjetsUtils'
import styles from './Projets.module.css'

export type LigneArbre = { type: 'noeud'; fiche: Fiche } | { type: 'nouveau'; niveau: number }

type Props = {
  lignes: LigneArbre[]
  ouverts: Record<string, boolean>
  selection: string
  focus: string
  /** Chemin en cours de renommage, s'il y en a un. */
  renommage: string | null
  glisser: ReturnType<typeof useGlisser>
  onSelectionner: (chemin: string) => void
  onBasculer: (chemin: string, ouvert: boolean) => void
  onFocus: (chemin: string) => void
  onOuvrirProjet: (chemin: string) => void
  onRenommer: (chemin: string) => void
  onSupprimer: (chemin: string) => void
  onValiderNom: (nom: string) => void
  onAnnulerEdition: () => void
}

export function ProjetsArbre(p: Props) {
  const elements = useRef(new Map<string, HTMLElement>())
  const dedans = useRef(false)

  const noeuds = p.lignes.flatMap((l) => (l.type === 'noeud' ? [l.fiche] : []))
  const tabulable = noeuds.some((f) => f.noeud.chemin_relatif === p.focus) ? p.focus : noeuds[0]?.noeud.chemin_relatif

  // Quand le clavier déplace le focus, le vrai focus DOM suit.
  useEffect(() => {
    if (dedans.current) elements.current.get(p.focus)?.focus()
  }, [p.focus])

  function surTouche(e: KeyboardEvent) {
    if ((e.target as HTMLElement).tagName === 'INPUT') return
    const i = noeuds.findIndex((f) => f.noeud.chemin_relatif === p.focus)
    const courant = noeuds[i]
    const aller = (f: Fiche | undefined) => {
      if (f) p.onFocus(f.noeud.chemin_relatif)
    }
    switch (e.key) {
      case 'ArrowDown':
        aller(noeuds[Math.min(i + 1, noeuds.length - 1)])
        break
      case 'ArrowUp':
        aller(noeuds[Math.max(i - 1, 0)])
        break
      case 'Home':
        aller(noeuds[0])
        break
      case 'End':
        aller(noeuds[noeuds.length - 1])
        break
      case 'ArrowRight':
        if (courant?.noeud.genre !== 'dossier') return
        if (!p.ouverts[p.focus]) p.onBasculer(p.focus, true)
        else if (courant.noeud.enfants.length > 0) aller(noeuds[i + 1])
        break
      case 'ArrowLeft':
        if (courant?.noeud.genre === 'dossier' && p.ouverts[p.focus]) p.onBasculer(p.focus, false)
        else if (courant?.parent) aller(noeuds.find((f) => f.noeud.chemin_relatif === courant.parent))
        break
      case 'Enter':
      case ' ':
        if (!courant) return
        if (courant.noeud.genre === 'projet') {
          if (e.key === 'Enter') p.onOuvrirProjet(p.focus)
        } else {
          p.onSelectionner(p.focus)
        }
        break
      default:
        return
    }
    e.preventDefault()
  }

  return (
    <div
      role="tree"
      aria-label="Dossiers et projets"
      className={styles.liste}
      onKeyDown={surTouche}
      onFocus={() => (dedans.current = true)}
      onBlur={() => (dedans.current = false)}
    >
      {p.lignes.map((l) => {
        const marge = { paddingLeft: 8 + (l.type === 'nouveau' ? l.niveau : l.fiche.niveau) * 18 }
        if (l.type === 'nouveau') {
          return (
            <div key="nouveau" role="none" className={styles.ligne} style={marge}>
              <span className={styles.chevron} />
              <span className={styles.iconeDossier}>
                <Icone nom="dossier" taille={16} />
              </span>
              <ChampNom
                valeurInitiale="Nouveau dossier"
                libelle="Nom du nouveau dossier"
                onValider={p.onValiderNom}
                onAnnuler={p.onAnnulerEdition}
              />
            </div>
          )
        }
        const { noeud } = l.fiche
        const chemin = noeud.chemin_relatif
        const dossier = noeud.genre === 'dossier'
        const ouvert = !!p.ouverts[chemin]
        const depot = dossier ? p.glisser.etat(chemin) : null
        const classes = [
          styles.ligne,
          dossier && chemin === p.selection ? styles.ligneActive : '',
          depot === 'ok' ? styles.depotOk : '',
          depot === 'refus' ? styles.depotRefus : '',
          p.glisser.enCours === chemin ? styles.enGlissement : '',
        ]
          .filter(Boolean)
          .join(' ')
        return (
          <div
            key={chemin}
            ref={(el) => {
              if (el) elements.current.set(chemin, el)
              else elements.current.delete(chemin)
            }}
            role="treeitem"
            aria-level={l.fiche.niveau + 1}
            aria-expanded={dossier ? ouvert : undefined}
            aria-selected={dossier && chemin === p.selection}
            tabIndex={chemin === tabulable ? 0 : -1}
            className={classes}
            style={{ paddingLeft: 8 + l.fiche.niveau * 18 }}
            onFocus={(e) => {
              if (e.target === e.currentTarget && chemin !== p.focus) p.onFocus(chemin)
            }}
            onClick={() => (dossier ? p.onSelectionner(chemin) : p.onFocus(chemin))}
            onDoubleClick={() => (dossier ? p.onRenommer(chemin) : p.onOuvrirProjet(chemin))}
            {...p.glisser.propsSource(chemin)}
            {...(dossier ? p.glisser.propsCible(chemin) : {})}
          >
            <span
              className={`${styles.chevron} ${ouvert ? styles.chevronOuvert : ''}`}
              onClick={
                dossier
                  ? (e) => {
                      e.stopPropagation()
                      p.onBasculer(chemin, !ouvert)
                    }
                  : undefined
              }
            >
              {dossier && <Icone nom="chevron" taille={12} epaisseur={2.2} />}
            </span>
            <span className={dossier ? styles.iconeDossier : styles.iconeProjet}>
              <Icone nom={dossier ? 'dossier' : 'projet'} taille={16} />
            </span>
            {p.renommage === chemin ? (
              <ChampNom
                valeurInitiale={noeud.nom}
                libelle={`Nouveau nom de « ${noeud.nom} »`}
                onValider={p.onValiderNom}
                onAnnuler={p.onAnnulerEdition}
              />
            ) : (
              <span className={styles.nomLigne}>{noeud.nom}</span>
            )}
          </div>
        )
      })}
    </div>
  )
}
