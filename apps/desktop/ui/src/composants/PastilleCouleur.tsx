import styles from './PastilleCouleur.module.css'

const HEX = /^#[0-9a-f]{6}$/i

/** Un hex `#rrggbb` valide (la saisie d'une couleur doit passer ce test avant d'être gardée). */
export function hexValide(hex: string): boolean {
  return HEX.test(hex.trim())
}

/** Pastille ronde de la couleur ; vide (fond neutre) si le hex n'est pas valide. Décorative : le hex s'écrit à côté. */
export function PastilleCouleur({ hex, taille = 16 }: { hex: string; taille?: number }) {
  return (
    <span
      className={styles.pastille}
      aria-hidden="true"
      data-testid="pastille-couleur"
      style={{ width: taille, height: taille, background: hexValide(hex) ? hex.trim() : 'transparent' }}
    />
  )
}
