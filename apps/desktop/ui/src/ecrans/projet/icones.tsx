const commun = {
  width: 16,
  height: 16,
  viewBox: '0 0 24 24',
  fill: 'none',
  stroke: 'currentColor',
  strokeWidth: 1.8,
  strokeLinecap: 'round' as const,
  strokeLinejoin: 'round' as const,
  'aria-hidden': true,
}

export function IconeRetour() {
  return (
    <svg {...commun}>
      <path d="M15 6l-6 6 6 6" />
    </svg>
  )
}

export function IconeOuvrir() {
  return (
    <svg {...commun}>
      <path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" />
    </svg>
  )
}

export function IconeImage() {
  return (
    <svg {...commun}>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <circle cx="9" cy="10" r="1.5" />
      <path d="M21 16l-5-5-8 9" />
    </svg>
  )
}

export function IconeSon() {
  return (
    <svg {...commun}>
      <path d="M9 18V6l10-2v12" />
      <circle cx="6" cy="18" r="3" />
      <circle cx="16" cy="16" r="3" />
    </svg>
  )
}

/** Plein fond : l'image occupe tout, les panneaux flottent par-dessus. */
export function IconePleinFond() {
  return (
    <svg {...commun}>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <rect x="5.5" y="6.5" width="5" height="11" rx="1" />
    </svg>
  )
}

/** Côte à côte : la discussion à gauche, l'image délimitée à droite. */
export function IconeCoteACote() {
  return (
    <svg {...commun}>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <path d="M10 4v16" />
    </svg>
  )
}
