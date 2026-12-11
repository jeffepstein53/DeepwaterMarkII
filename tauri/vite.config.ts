import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'

// Port 1420 for Tauri (tauri.conf.json devUrl); DW_UI_PORT moves it (several worktrees at once).
const port = Number(process.env.DW_UI_PORT || 1420)

export default defineConfig({
  plugins: [react()],
  root: '.',
  clearScreen: false,
  server: { port, strictPort: true, host: '127.0.0.1', watch: { ignored: ['**/src-tauri/**'] } },
  envPrefix: ['VITE_', 'TAURI_ENV_*'],
  // safari16: the WebKit of macOS 13 (tauri.macos.conf.json minimumSystemVersion) and of iOS 16 and later
  build: { target: 'safari16', outDir: 'dist', sourcemap: false, chunkSizeWarningLimit: 4000 },
})
