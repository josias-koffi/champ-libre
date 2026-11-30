import { useState } from 'react'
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

/** « MAGI-2 · 8 s · sans son » ou « Veo 3.1 · voix Ash ». */
function ligneModele(c: DonneesCout, son: boolean): string {
  const parties = [`${c.nom_fournisseur} · ${c.nom_modele}`]
  if (c.duree_s != null) parties.push(`${Math.round(c.duree_s)} s`)
  if (c.usage === 'video') parties.push(son ? 'avec son' : 'sans son')
  if (c.voix) parties.push(`voix ${c.voix}`)
  return parties.join(' · ')
}

/** Un écart de prix sans perdre de décimale : « 0,05 », « 0,056 » (deux décimales au moins). */
function dollarsTexte(micro: number): string {
  const [entier, decimales] = (Math.abs(micro) / 1_000_000).toFixed(6).split('.')
  return `${entier},${decimales.replace(/0+$/, '').padEnd(2, '0')}`
}

/** « +0,05 $/s » quand la durée est connue, sinon l'écart pour toute la vidéo. */
function ecartAffiche(ecartMicro: number, dureeS: number | null): string {
  return dureeS != null && dureeS > 0
    ? `+${dollarsTexte(ecartMicro / dureeS)} $/s`
    : `+${texteMontant(ecartMicro)}`
}

/** Ce que montre la carte pour un choix de son : le prix, son calcul, et la dépense qui en résulte. */
function choixAffiche(c: DonneesCout, son: boolean) {
  const bascule = son !== c.son && c.devis_autre != null
  const devis = bascule ? (c.devis_autre as number) : c.devis
  const ecart = devis - c.devis
  return {
    devis,
    detail: bascule ? (c.detail_autre ?? c.detail) : c.detail,
    moisApres: c.apres.mois_apres + ecart,
    projetApres: c.apres.projet_apres + ecart,
  }
}

export function prixAffiche(micro: number): string {
  return micro <= 0 ? 'Gratuit' : texteMontant(micro)
}

export function CarteCout({ carte, etat, reponse, onRepondre }: Props) {
  const [son, setSon] = useState(carte.son)
  const etiquette = `Coût : ${NOM_USAGE[carte.usage]} · ${carte.texte}`
  const enTete = `Agent · ${NOM_USAGE[carte.usage].toLowerCase()} à générer`

  if (etat === 'repondue') {
    const choisi = choixAffiche(carte, reponse?.son ?? carte.son)
    return (
      <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
        <p className={styles.note}>{carte.texte}</p>
        <p className={styles.resume}>
          {reponse?.generer ? (
            <>
              <strong>Génération lancée</strong> · {prixAffiche(choisi.devis)}
              {carte.usage === 'video' && ` · ${(reponse?.son ?? carte.son) ? 'avec son' : 'sans son'}`}
            </>
          ) : (
            <strong>Tu as préféré faire sans</strong>
          )}
        </p>
      </Carte>
    )
  }

  const choix = choixAffiche(carte, son)
  const ecartSon = carte.devis_autre != null ? Math.abs(carte.devis_autre - carte.devis) : 0
  return (
    <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
      <p className={styles.titre}>{carte.texte}</p>
      {carte.raison && <p className={styles.raison}>{carte.raison}</p>}
      <p className={styles.resume}>{ligneModele(carte, son)}</p>
      <div className={styles.prixBloc}>
        <p className={styles.prix} aria-label={`Prix : ${prixAffiche(choix.devis)}`}>
          {prixAffiche(choix.devis)}
        </p>
        <p className={styles.detail}>{choix.detail}</p>
      </div>
      {carte.devis_autre != null && (
        <label className={styles.etape}>
          <input
            type="checkbox"
            className={styles.case}
            checked={son}
            disabled={etat === 'expiree'}
            onChange={() => setSon(!son)}
          />
          <span className={styles.boite} aria-hidden="true">
            {son ? '✓' : ''}
          </span>
          <span className={styles.libelleEtape}>
            Avec le son du modèle ({ecartAffiche(ecartSon, carte.duree_s)})
          </span>
        </label>
      )}
      {carte.note && <p className={styles.noteApp}>{carte.note}</p>}
      <ul className={styles.apres} aria-label="Dépense après cette génération">
        <li>
          Après ça, ce mois-ci {texteMontant(choix.moisApres)}
          {carte.plafond_mensuel != null && ` / ${texteMontant(carte.plafond_mensuel)}`}
        </li>
        {carte.plafond_projet != null && (
          <li>
            Après ça, dans ce projet {texteMontant(choix.projetApres)} / {texteMontant(carte.plafond_projet)}
          </li>
        )}
      </ul>
      {etat === 'expiree' ? (
        <p className={styles.resume}>Sans réponse</p>
      ) : (
        <div className={styles.actions}>
          <Bouton variante="principal" taille="petite" onClick={() => onRepondre(son === carte.son ? { generer: true } : { generer: true, son })}>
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
