import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import App from './App'
// Inter variable empaquetada en el bundle (sin CDN: la CSP sigue siendo 'self').
import '@fontsource-variable/inter'
import './styles.css'
// Tokens de Arc (@uiarc/*) mapeados a nuestro sistema de diseño.
import './components/arc/foundation.css'
import { registerSW } from 'virtual:pwa-register'

// Service worker: precachea solo la interfaz (ver vite.config.ts).
// registerType 'prompt': cuando haya versión nueva avisamos en la app
// (evento 'midrive-sw-update') y el usuario decide cuándo recargar.
const updateSW = registerSW({
  immediate: true,
  onNeedRefresh() {
    window.dispatchEvent(new CustomEvent('midrive-sw-update'))
  },
})
// Lo guarda App.tsx para poder aplicar la actualización desde el banner.
;(window as unknown as { __midriveUpdateSW?: (reload?: boolean) => Promise<void> }).__midriveUpdateSW =
  updateSW as (reload?: boolean) => Promise<void>

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
)
