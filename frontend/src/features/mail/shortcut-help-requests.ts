import { useEffect } from 'react'

const HELP_EVENT = 'lettai:open-shortcut-help'

/** Asks the main window to open the shortcut list. The Help menu uses this. */
export function requestShortcutHelp() {
  window.dispatchEvent(new CustomEvent(HELP_EVENT))
}

export function useShortcutHelpRequests(onRequest: () => void) {
  useEffect(() => {
    const listener = () => onRequest()
    window.addEventListener(HELP_EVENT, listener)
    return () => window.removeEventListener(HELP_EVENT, listener)
  }, [onRequest])
}
