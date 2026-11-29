import '@testing-library/jest-dom/vitest'
import { afterEach } from 'vitest'
import { cleanup, configure } from '@testing-library/react'

// `globals: false` : le nettoyage automatique de Testing Library n'est pas branché.
afterEach(cleanup)

// `waitFor` et `findBy…` attendent 1 s par défaut : trop court sur les runners macOS de la CI et sous la gate
// (4 cœurs). Un test juste attend toujours le même événement ; seul un test faux attend plus longtemps.
configure({ asyncUtilTimeout: 5000 })
