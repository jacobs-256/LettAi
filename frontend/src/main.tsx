import { StrictMode } from 'react'
import { CSPProvider } from '@base-ui/react/csp-provider'
import { createRoot } from 'react-dom/client'
import './index.css'
import App from './App.tsx'
import { host, isMac, os } from './lib/host'
import { applyAppearance, cachedAppearance } from './lib/appearance'
import { installBrowserDefaultGuards } from './lib/browser-defaults'
import { initializeLanguage } from './i18n/locale'

// Apply the last known appearance before the first paint to avoid a flash;
// the core's settings replace it once IPC answers.
applyAppearance(cachedAppearance())
// macOS puts a window material behind the webview before JS runs; pre-enabling
// translucency avoids an opaque first frame before `window_get_chrome` replies.
if (host === 'desktop' && isMac) {
  document.documentElement.setAttribute('data-translucent', '')
}
// The desktop shell's platform, for rendering rules verified inside its webview
// (index.css restores text weight on 1x macOS screens). Set before the first text
// paint: a late switch would change glyph weight visibly.
if (host === 'desktop') document.documentElement.setAttribute('data-os', os)
initializeLanguage()

// The webview's own menu (Reload, Inspect Element) is not an app command.
// Development builds still keep the keyboard shortcuts for reload and the inspector.
if (host === 'desktop') installBrowserDefaultGuards(window, { shortcuts: import.meta.env.PROD })

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    {/* The desktop CSP (style-src 'self') blocks the <style> tags Base UI would
        inject to hide native scrollbars; index.css carries those rules instead. */}
    <CSPProvider disableStyleElements>
      <App />
    </CSPProvider>
  </StrictMode>,
)
