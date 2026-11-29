import type { ReactNode } from 'react'

export type NomIcone =
  | 'dossier'
  | 'projet'
  | 'marques'
  | 'templates'
  | 'reglages'
  | 'chercher'
  | 'plus'
  | 'chevron'
  | 'plein-champ'
  | 'video'
  | 'texte'
  | 'campagne'
  | 'deposer'
  | 'fleche'
  | 'lecture'
  | 'pause'

const trace: Record<NomIcone, ReactNode> = {
  lecture: <path d="M8 5v14l11-7z" fill="currentColor" />,
  pause: <path d="M8 5v14M16 5v14" />,
  dossier: <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />,
  projet: <path d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5" />,
  marques: (
    <>
      <circle cx="12" cy="12" r="8" />
      <circle cx="12" cy="12" r="3" />
    </>
  ),
  templates: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <path d="M3 10h18M9 10v10" />
    </>
  ),
  reglages: (
    <>
      <path d="M4 7h10M18 7h2M4 17h4M12 17h8" />
      <circle cx="16" cy="7" r="2" />
      <circle cx="10" cy="17" r="2" />
    </>
  ),
  chercher: (
    <>
      <circle cx="11" cy="11" r="6" />
      <path d="M20 20l-4.5-4.5" />
    </>
  ),
  plus: <path d="M12 5v14M5 12h14" />,
  chevron: <path d="M9 6l6 6-6 6" />,
  'plein-champ': <path d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5" />,
  video: (
    <>
      <rect x="3" y="5" width="14" height="14" rx="2" />
      <path d="M17 10l4-3v10l-4-3" />
    </>
  ),
  texte: (
    <>
      <path d="M5 4h10l4 4v12H5z" />
      <path d="M9 12h6M9 16h4" />
    </>
  ),
  campagne: (
    <>
      <rect x="3" y="3" width="8" height="12" rx="1.5" />
      <rect x="13" y="3" width="8" height="8" rx="1.5" />
      <rect x="13" y="13" width="8" height="8" rx="1.5" />
      <path d="M3 19h8" />
    </>
  ),
  deposer: <path d="M12 16V4M7 9l5-5 5 5M4 20h16" />,
  fleche: <path d="M5 12h14M13 6l6 6-6 6" />,
}

type Props = {
  nom: NomIcone
  taille?: number
  epaisseur?: number
  /** Texte lu par les lecteurs d'écran. Sans lui, l'icône est décorative. */
  titre?: string
}

export function Icone({ nom, taille = 18, epaisseur = 1.8, titre }: Props) {
  return (
    <svg
      width={taille}
      height={taille}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={epaisseur}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden={titre ? undefined : true}
      role={titre ? 'img' : undefined}
      aria-label={titre}
    >
      {trace[nom]}
    </svg>
  )
}
