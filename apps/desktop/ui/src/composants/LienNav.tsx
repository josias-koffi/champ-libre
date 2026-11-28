import type { AnchorHTMLAttributes } from 'react'
import { Icone, type NomIcone } from './Icone'
import styles from './LienNav.module.css'

type Props = Omit<AnchorHTMLAttributes<HTMLAnchorElement>, 'children'> & {
  icone: NomIcone
  libelle: string
  actif?: boolean
}

export function LienNav({ icone, libelle, actif = false, className, ...reste }: Props) {
  const classes = [styles.lien, actif ? styles.actif : '', className].filter(Boolean).join(' ')
  return (
    <a className={classes} aria-current={actif ? 'page' : undefined} {...reste}>
      <Icone nom={icone} />
      {libelle}
    </a>
  )
}
