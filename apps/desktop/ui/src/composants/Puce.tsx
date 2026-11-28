import type { ButtonHTMLAttributes } from 'react'
import styles from './Puce.module.css'

type Props = ButtonHTMLAttributes<HTMLButtonElement> & {
  active?: boolean
}

export function Puce({ active = false, type = 'button', className, ...reste }: Props) {
  const classes = [styles.puce, active ? styles.active : '', className].filter(Boolean).join(' ')
  return <button type={type} aria-pressed={active} className={classes} {...reste} />
}
