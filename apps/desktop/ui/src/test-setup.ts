import '@testing-library/jest-dom/vitest'
import { afterEach } from 'vitest'
import { cleanup } from '@testing-library/react'

// `globals: false` : le nettoyage automatique de Testing Library n'est pas branché.
afterEach(cleanup)
