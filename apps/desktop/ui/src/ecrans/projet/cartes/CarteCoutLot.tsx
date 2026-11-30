import { useState } from 'react'
import type { CarteCoutLot as DonneesLot, ReponseCoutLot } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { texteMontant } from '../../../composants/montant'
import { Carte, type EtatCarte } from './Carte'
import { prixAffiche } from './CarteCout'
import styles from './Carte.module.css'

type Props = {
  carte: DonneesLot
  etat: EtatCarte
  reponse?: ReponseCoutLot
  onRepondre: (reponse: ReponseCoutLot) => void
}

const ENTETE = 'Agent · images à générer'

export function motImages(n: number): string {
  return n > 1 ? `${n} images` : `${n} image`
}

/** Le prix avant le clic pour un storyboard : chaque image avec son prix, qu'on décoche, et le total qui suit. */
export function CarteCoutLot({ carte, etat, reponse, onRepondre }: Props) {
  const [cochees, setCochees] = useState<boolean[]>(() => carte.images.map(() => true))
  const etiquette = `Coût : ${motImages(carte.images.length)} · ${carte.nom_modele}`

  if (etat === 'repondue') {
    const gardees = reponse?.gardees ?? []
    const total = gardees.reduce((s, i) => s + (carte.images[i]?.devis ?? 0), 0)
    return (
      <Carte enTete={ENTETE} etat={etat} etiquette={etiquette}>
        <p className={styles.resume}>
          {reponse?.generer ? (
            <>
              <strong>{motImages(gardees.length)} {gardees.length > 1 ? 'générées' : 'générée'}</strong> · {prixAffiche(total)}
            </>
          ) : (
            <strong>Tu as préféré faire sans</strong>
          )}
        </p>
      </Carte>
    )
  }

  const expiree = etat === 'expiree'
  const gardees = cochees.flatMap((c, i) => (c ? [i] : []))
  const total = gardees.reduce((s, i) => s + carte.images[i].devis, 0)
  const prixTotal = carte.total <= 0 ? 'Gratuit' : texteMontant(total)
  const moisApres = carte.depense_mois + total
  const projetApres = carte.depense_projet + total
  const depasse =
    (carte.plafond_mensuel != null && moisApres > carte.plafond_mensuel) ||
    (carte.plafond_projet != null && projetApres > carte.plafond_projet)

  function basculer(i: number) {
    setCochees((prec) => prec.map((c, j) => (j === i ? !c : c)))
  }

  return (
    <Carte enTete={ENTETE} etat={etat} etiquette={etiquette}>
      <p className={styles.titre}>Storyboard : {motImages(carte.images.length)}</p>
      {carte.raison && <p className={styles.raison}>{carte.raison}</p>}
      <p className={styles.resume}>
        {carte.nom_fournisseur} · {carte.nom_modele}
      </p>
      <ul className={styles.liste} aria-label="Images du storyboard">
        {carte.images.map((image, i) => (
          <li key={i}>
            <label className={styles.etape}>
              <input
                type="checkbox"
                className={styles.case}
                checked={cochees[i]}
                disabled={expiree}
                onChange={() => basculer(i)}
              />
              <span className={styles.boite} aria-hidden="true">
                {cochees[i] ? '✓' : ''}
              </span>
              <span className={styles.numeroScene}>Image {i + 1}</span>
              <span className={styles.libelleEtape}>
                {image.texte}
                {image.references > 0 && (
                  <span className={styles.detail}>
                    {' '}
                    · {image.references} {image.references > 1 ? 'références' : 'référence'}
                  </span>
                )}
              </span>
              <span className={styles.duree}>{prixAffiche(image.devis)}</span>
            </label>
          </li>
        ))}
        <li className={`${styles.total} ${depasse ? styles.totalDepasse : ''}`}>
          <span>Total · {motImages(gardees.length)}</span>
          <span aria-label={`Total : ${prixTotal}`}>{prixTotal}</span>
        </li>
      </ul>
      <p className={styles.detail}>Rangées dans {carte.dossier}/</p>
      {depasse && (
        <p className={styles.noteApp}>Ça dépasserait un plafond : tu pourras le relever à l’étape suivante.</p>
      )}
      <ul className={styles.apres} aria-label="Dépense après ces images">
        <li>
          Après ça, ce mois-ci {texteMontant(moisApres)}
          {carte.plafond_mensuel != null && ` / ${texteMontant(carte.plafond_mensuel)}`}
        </li>
        {carte.plafond_projet != null && (
          <li>
            Après ça, dans ce projet {texteMontant(projetApres)} / {texteMontant(carte.plafond_projet)}
          </li>
        )}
      </ul>
      {expiree ? (
        <p className={styles.resume}>Sans réponse</p>
      ) : (
        <div className={styles.actions}>
          <Bouton
            variante="principal"
            taille="petite"
            disabled={gardees.length === 0}
            onClick={() => onRepondre({ generer: true, gardees })}
          >
            {gardees.length > 1 ? `Générer les ${gardees.length} images` : 'Générer l’image'}
          </Bouton>
          <Bouton variante="discret" taille="petite" onClick={() => onRepondre({ generer: false, gardees: [] })}>
            Faire sans
          </Bouton>
        </div>
      )}
    </Carte>
  )
}
