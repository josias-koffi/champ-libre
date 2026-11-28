import styles from './Logo.module.css'

export function Logo() {
  return (
    <div className={styles.logo}>
      <svg width="28" height="28" viewBox="0 0 40 40" aria-hidden="true">
        <path
          d="M4 14V4h10M26 4h10v10M36 26v10H26M14 36H4V26"
          fill="none"
          stroke="var(--accent)"
          strokeWidth="3"
        />
        <circle cx="20" cy="20" r="4" fill="var(--texte)" />
      </svg>
      <span className={styles.mot}>Champ Libre</span>
    </div>
  )
}
