import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import App from './App.jsx'
import ErrorBoundary from './components/ErrorBoundary.jsx'
import { applyThemeToDocument, loadThemePreference, resolveTheme, systemPrefersDark } from './lib/theme.js'
import './styles.css'

// Apply the saved theme before the first render so the window does not flash.
applyThemeToDocument(resolveTheme(loadThemePreference(), systemPrefersDark()))

async function bootstrap() {
  // Dev-only: `npm run dev` then open http://localhost:5173/?mock to preview the UI in a
  // normal browser with a simulated backend. Stripped from production builds.
  if (import.meta.env.DEV && new URLSearchParams(window.location.search).has('mock')) {
    const { installTauriMock } = await import('./dev/tauriMock.js')
    installTauriMock()
  }

  createRoot(document.getElementById('root')).render(
    <StrictMode>
      <ErrorBoundary>
        <App />
      </ErrorBoundary>
    </StrictMode>,
  )
}

void bootstrap()
