import type { ButtonHTMLAttributes } from 'react'
import styles from './Bouton.module.css'

type Props = ButtonHTMLAttributes<HTMLButtonElement> & {
  variante?: 'principal' | 'fantome' | 'discret'
  taille?: 'normale' | 'petite'
}

export function Bouton({
  variante = 'fantome',
  taille = 'normale',
  type = 'button',
  className,
  ...reste
}: Props) {
  const classes = [styles.bouton, styles[variante], styles[taille], className]
    .filter(Boolean)
    .join(' ')
  return <button type={type} className={classes} {...reste} />
}
