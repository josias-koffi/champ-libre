import type { CarteCout as DonneesCout, ReponseCout, UsageGeneration } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { texteMontant } from '../../../composants/montant'
import { Carte, type EtatCarte } from './Carte'
import styles from './Carte.module.css'

type Props = {
  carte: DonneesCout
  etat: EtatCarte
  reponse?: ReponseCout
  onRepondre: (reponse: ReponseCout) => void
}

export const NOM_USAGE: Record<UsageGeneration, string> = {
  video: 'Vidéo',
  image: 'Image',
  voix: 'Voix',
}

/** « MAGI-2 · 8 s » ou « Veo 3.1 · voix Ash ». */
function ligneModele(c: DonneesCout): string {
  const parties = [`${c.nom_fournisseur} · ${c.nom_modele}`]
  if (c.duree_s != null) parties.push(`${Math.round(c.duree_s)} s`)
  if (c.voix) parties.push(`voix ${c.voix}`)
  return parties.join(' · ')
}

export function prixAffiche(micro: number): string {
  return micro <= 0 ? 'Gratuit' : texteMontant(micro)
}

export function CarteCout({ carte, etat, reponse, onRepondre }: Props) {
  const etiquette = `Coût : ${NOM_USAGE[carte.usage]} · ${carte.texte}`
  const enTete = `Agent · ${NOM_USAGE[carte.usage].toLowerCase()} à générer`

  if (etat === 'repondue') {
    return (
      <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
        <p className={styles.note}>{carte.texte}</p>
        <p className={styles.resume}>
          {reponse?.generer ? (
            <>
              <strong>Génération lancée</strong> · {prixAffiche(carte.devis)}
            </>
          ) : (
            <strong>Tu as préféré faire sans</strong>
          )}
        </p>
      </Carte>
    )
  }

  return (
    <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
      <p className={styles.titre}>{carte.texte}</p>
      {carte.raison && <p className={styles.raison}>{carte.raison}</p>}
      <p className={styles.resume}>{ligneModele(carte)}</p>
      <div className={styles.prixBloc}>
        <p className={styles.prix} aria-label={`Prix : ${prixAffiche(carte.devis)}`}>
          {prixAffiche(carte.devis)}
        </p>
        <p className={styles.detail}>{carte.detail}</p>
      </div>
      {carte.note && <p className={styles.noteApp}>{carte.note}</p>}
      <ul className={styles.apres} aria-label="Dépense après cette génération">
        <li>
          Après ça, ce mois-ci {texteMontant(carte.apres.mois_apres)}
          {carte.plafond_mensuel != null && ` / ${texteMontant(carte.plafond_mensuel)}`}
        </li>
        {carte.plafond_projet != null && (
          <li>
            Après ça, dans ce projet {texteMontant(carte.apres.projet_apres)} / {texteMontant(carte.plafond_projet)}
          </li>
        )}
      </ul>
      {etat === 'expiree' ? (
        <p className={styles.resume}>Sans réponse</p>
      ) : (
        <div className={styles.actions}>
          <Bouton variante="principal" taille="petite" onClick={() => onRepondre({ generer: true })}>
            Générer
          </Bouton>
          <Bouton variante="discret" taille="petite" onClick={() => onRepondre({ generer: false })}>
            Faire sans finalement
          </Bouton>
        </div>
      )}
    </Carte>
  )
}
