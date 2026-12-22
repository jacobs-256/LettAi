import { convertFileSrc } from '@tauri-apps/api/core'
import { getActiveWebBodyOrigin } from '@/features/web-auth/auth-api'
import type { TranslationComparisonStyle } from '@/generated/accounts'
import { currentHost, currentTransport } from './env'

/**
 * The reading sandbox. Desktop frames run the body's own script for height
 * reporting and stay opaque; web frames are scriptless by server CSP. The
 * server's `sandbox allow-same-origin` and this attribute must agree.
 */
export function bodySandbox(): 'allow-scripts' | 'allow-same-origin' {
  return currentHost() === 'desktop' ? 'allow-scripts' : 'allow-same-origin'
}

export function bodyScriptsEnabled(): boolean {
  return currentHost() === 'desktop'
}

/** Desktop can fall back to fixed-height scrolling cards if a WebView layout issue surfaces. */
export function bodyAutoSizeEnabled(): boolean {
  if (currentTransport() === 'http') return false
  if (typeof import.meta !== 'undefined' && import.meta.env?.VITE_LETTAI_DISABLE_BODY_AUTOSIZE === '1') return false
  try {
    if (typeof window !== 'undefined' && window.localStorage?.getItem('lettai.disableBodyAutosize') === '1') return false
  } catch {
    // Ignore storage access errors in restricted environments.
  }
  return true
}

/** Where the isolated reading document is served from: custom protocol or the body listener. */
export function bodyDocumentUrl(
  emailId: string,
  documentToken: string,
  options: { dark: boolean; autoSize: boolean; bilingualStyle?: TranslationComparisonStyle },
): string {
  if (currentHost() === 'browser') {
    const base = getActiveWebBodyOrigin() ?? window.location.origin
    const url = new URL(`${base}/body/${encodeURIComponent(emailId)}/${encodeURIComponent(documentToken)}/document`)
    if (options.dark) url.searchParams.set('scheme', 'dark')
    if (options.autoSize) url.searchParams.set('autosize', '1')
    if (options.bilingualStyle) url.searchParams.set('bilingual', options.bilingualStyle)
    return url.href
  }
  const url = new URL(convertFileSrc('', 'lettai-body'))
  url.pathname = `/document/${encodeURIComponent(emailId)}`
  url.searchParams.set('token', documentToken)
  if (options.dark) url.searchParams.set('scheme', 'dark')
  if (options.autoSize) url.searchParams.set('autosize', '1')
  if (options.bilingualStyle) url.searchParams.set('bilingual', options.bilingualStyle)
  return url.href
}

/**
 * Isolated frame for one attachment. HTML and text are scriptless. PDF asks
 * the frame for `allow-scripts` only so the in-app viewer can draw pages. The
 * token is the first query on desktop, matching the body protocol parser.
 */
export function attachmentPreviewUrl(
  emailId: string,
  attachmentId: string,
  documentToken: string,
  options: { dark: boolean },
): string {
  if (currentHost() === 'browser') {
    const base = getActiveWebBodyOrigin() ?? window.location.origin
    const url = new URL(`${base}/body/${encodeURIComponent(emailId)}/${encodeURIComponent(documentToken)}/attachment/${encodeURIComponent(attachmentId)}`)
    if (options.dark) url.searchParams.set('scheme', 'dark')
    return url.href
  }
  const url = new URL(convertFileSrc('', 'lettai-body'))
  url.pathname = `/attachment/${encodeURIComponent(emailId)}/${encodeURIComponent(attachmentId)}`
  url.searchParams.set('token', documentToken)
  if (options.dark) url.searchParams.set('scheme', 'dark')
  return url.href
}
