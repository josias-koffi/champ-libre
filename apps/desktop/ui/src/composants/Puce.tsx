import type { ButtonHTMLAttributes } from 'react'
import styles from './Puce.module.css'

type Props = ButtonHTMLAttributes<HTMLButtonElement> & {
  active?: boolean
  /** Puce discrète (contour pointillé) : une chose trouvée, pas encore adoptée. */
  detectee?: boolean
}

export function Puce({ active = false, detectee = false, type = 'button', className, ...reste }: Props) {
  const classes = [styles.puce, active ? styles.active : '', detectee ? styles.detectee : '', className].filter(Boolean).join(' ')
  return <button type={type} aria-pressed={active} className={classes} {...reste} />
}
