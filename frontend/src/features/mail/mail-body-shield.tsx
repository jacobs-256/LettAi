import { useSyncExternalStore } from 'react'

/**
 * Sandboxed mail frames never deliver a click to the parent document, so an
 * open popup's outside-press handler never runs. While a popup is open, cover
 * those frames; the click lands in the parent and the popup dismisses.
 * The layer is absent unless a popup is actually open, so a missed update
 * cannot leave the message unclickable.
 */
const OPEN_POPUP = [
  '[data-slot="popover-content"][data-open]',
  '[data-slot="dropdown-menu-content"][data-open]',
  '[data-slot="context-menu-content"][data-open]',
  '[data-slot="select-content"][data-open]',
  '[role="dialog"][data-open]',
  '[role="alertdialog"][data-open]',
].join(',')

let popupOpen = false
const listeners = new Set<() => void>()
let observer: MutationObserver | null = null

function detectPopupOpen(): boolean {
  try {
    return document.querySelector(OPEN_POPUP) !== null
  } catch {
    return false
  }
}

function publish() {
  const next = detectPopupOpen()
  if (next === popupOpen) return
  popupOpen = next
  for (const listener of listeners) listener()
}

function subscribe(listener: () => void) {
  listeners.add(listener)
  if (listeners.size === 1 && typeof document !== 'undefined' && typeof MutationObserver !== 'undefined') {
    popupOpen = detectPopupOpen()
    observer = new MutationObserver(() => publish())
    try {
      observer.observe(document.body, {
        subtree: true,
        childList: true,
        attributes: true,
        attributeFilter: ['data-open'],
      })
    } catch {
      observer.disconnect()
      observer = null
      popupOpen = false
    }
  }
  return () => {
    listeners.delete(listener)
    if (listeners.size === 0) {
      observer?.disconnect()
      observer = null
      popupOpen = false
    }
  }
}

function snapshot() {
  return popupOpen
}

export function MailBodyShield() {
  const active = useSyncExternalStore(subscribe, snapshot, () => false)
  if (!active) return null
  // Re-check on press so a shield left behind by a missed mutation gets out of
  // the way. A real popup is still open here, so the layer stays for the click.
  return <div data-mail-body-shield="" className="absolute inset-0 z-20" onPointerDown={() => publish()} />
}
