/// <reference types="vitest/config" />
import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  test: {
    environment: 'jsdom',
    setupFiles: ['./src/test-setup.ts'],
    globals: false,
    // Les machines de CI (Windows surtout) sont lentes : 5 s par test ne suffit pas toujours pour
    // l'écran Projet, qui attend lui-même jusqu'à 5 s (`asyncUtilTimeout`).
    testTimeout: 15000,
  },
})
