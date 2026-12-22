import { useEffect, useRef, useState, type Dispatch, type RefObject, type SetStateAction } from 'react'
import { isMac } from '@/lib/host/env'

export const MIN_ZOOM = 0.5
export const MAX_ZOOM = 3
export const ZOOM_STEP = 0.25

export function clampZoom(value: number) {
  return Math.round(Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, value)) * 100) / 100
}

/** The preview fills the screen, or the app window when the browser cannot. */
export function usePreviewFullscreen(active: boolean) {
  const ref = useRef<HTMLDivElement>(null)
  const [native, setNative] = useState(false)
  const [fallback, setFallback] = useState(false)
  const expanded = native || fallback

  useEffect(() => {
    const sync = () => setNative(document.fullscreenElement === ref.current)
    document.addEventListener('fullscreenchange', sync)
    return () => document.removeEventListener('fullscreenchange', sync)
  }, [])

  if (!active && fallback) setFallback(false)

  useEffect(() => {
    if (active || !document.fullscreenElement) return
    void document.exitFullscreen?.()
  }, [active])

  useEffect(() => {
    if (!active) return
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || (document.fullscreenElement !== ref.current && !fallback)) return
      event.preventDefault()
      event.stopPropagation()
      if (document.fullscreenElement === ref.current) void document.exitFullscreen?.()
      setFallback(false)
    }
    window.addEventListener('keydown', onKeyDown, true)
    return () => window.removeEventListener('keydown', onKeyDown, true)
  }, [active, fallback])

  const toggle = async () => {
    const node = ref.current
    if (document.fullscreenElement === node || fallback) {
      if (document.fullscreenElement === node) await document.exitFullscreen?.()
      setFallback(false)
      return
    }
    if (node && typeof node.requestFullscreen === 'function') {
      try {
        await node.requestFullscreen()
        return
      } catch {
        // The webview refused. Fill the app window instead.
      }
    }
    setFallback(true)
  }

  return { ref, expanded, toggle }
}

const LINE_HEIGHT = 16

/** A mouse notch, a held Ctrl/⌘ plus the wheel, or a trackpad pinch. A two-finger pan is left to scroll. */
export function wheelShouldZoom(event: { ctrlKey: boolean; metaKey: boolean; deltaX: number; deltaY: number; deltaMode: number }) {
  if (event.deltaY === 0) return false
  if (event.ctrlKey || event.metaKey) return true
  if (event.deltaMode !== 0) return true
  return Math.abs(event.deltaY) >= 50 && Math.abs(event.deltaX) < 1
}

/** Multiplies the current zoom. Scrolling up or pinching apart grows it. */
export function wheelZoomFactor(event: { deltaY: number; deltaMode: number }) {
  const pixels = event.deltaMode === 1 ? event.deltaY * LINE_HEIGHT : event.deltaMode === 2 ? event.deltaY * 800 : event.deltaY
  return Math.exp(-pixels * 0.0025)
}

type PinchEvent = Event & { scale?: number }

/** AppKit reports a pinch as a fractional change. Fold one event into the running scale. */
export function magnifyFactor(magnification: number) {
  if (!Number.isFinite(magnification)) return 1
  return 1 + Math.min(0.75, Math.max(-0.75, magnification))
}

/**
 * Zooms from the mouse wheel and a trackpad pinch while `active`.
 * Ctrl/⌘ covers the preview so the wheel still reaches us over a frame.
 * On macOS the pinch itself is a native magnify event; the webview does not
 * deliver it as a DOM gesture, especially while the file is in a frame.
 */
export function usePreviewPointerZoom(
  active: boolean,
  area: RefObject<HTMLElement | null>,
  zoom: number,
  setZoom: Dispatch<SetStateAction<number>>,
) {
  const zoomRef = useRef(zoom)
  const [cover, setCover] = useState(false)
  if (!active && cover) setCover(false)

  useEffect(() => {
    zoomRef.current = zoom
  }, [zoom])

  useEffect(() => {
    if (!active) return
    const inside = (event: Event) => {
      const node = area.current
      return node !== null && event.target instanceof Node && node.contains(event.target)
    }
    let pinchOrigin = zoomRef.current
    let pinchScale = 0
    let modifierHeld = false
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Control' && event.key !== 'Meta') return
      modifierHeld = true
      setCover(true)
    }
    const onKeyUp = (event: KeyboardEvent) => {
      if (event.key !== 'Control' && event.key !== 'Meta') return
      modifierHeld = false
      setCover(false)
    }
    const onBlur = () => {
      modifierHeld = false
      setCover(false)
    }
    const onWheel = (event: WheelEvent) => {
      if (!inside(event) || !wheelShouldZoom(event)) return
      event.preventDefault()
      setZoom((current) => clampZoom(current * wheelZoomFactor(event)))
    }
    const onPinchStart = (event: Event) => {
      if (!inside(event)) return
      event.preventDefault()
      pinchOrigin = zoomRef.current
      setCover(true)
    }
    const onPinch = (event: Event) => {
      if (!inside(event)) return
      event.preventDefault()
      const scale = (event as PinchEvent).scale ?? 1
      setZoom(clampZoom(pinchOrigin * scale))
    }
    const onPinchEnd = () => {
      if (!modifierHeld) setCover(false)
    }
    const onNativePinch = (event: Event) => {
      const detail = (event as CustomEvent<{ phase?: string; magnification?: number }>).detail
      if (!detail) return
      if (detail.phase === 'begin' || pinchScale === 0) {
        pinchOrigin = zoomRef.current
        pinchScale = 1
      }
      if (detail.phase === 'cancel') {
        pinchScale = 0
        setZoom(pinchOrigin)
        return
      }
      if (detail.phase === 'end') {
        pinchScale = 0
        return
      }
      if (detail.phase !== 'change') return
      pinchScale *= magnifyFactor(detail.magnification ?? 0)
      setZoom(clampZoom(pinchOrigin * pinchScale))
    }
    window.addEventListener('keydown', onKey)
    window.addEventListener('keyup', onKeyUp)
    window.addEventListener('blur', onBlur)
    window.addEventListener('wheel', onWheel, { capture: true, passive: false })
    window.addEventListener('lettai:preview-magnify', onNativePinch)
    if (!isMac) {
      window.addEventListener('gesturestart', onPinchStart, { capture: true, passive: false })
      window.addEventListener('gesturechange', onPinch, { capture: true, passive: false })
      window.addEventListener('gestureend', onPinchEnd, { capture: true })
    }
    return () => {
      window.removeEventListener('keydown', onKey)
      window.removeEventListener('keyup', onKeyUp)
      window.removeEventListener('blur', onBlur)
      window.removeEventListener('wheel', onWheel, { capture: true })
      window.removeEventListener('lettai:preview-magnify', onNativePinch)
      window.removeEventListener('gesturestart', onPinchStart, { capture: true })
      window.removeEventListener('gesturechange', onPinch, { capture: true })
      window.removeEventListener('gestureend', onPinchEnd, { capture: true })
    }
  }, [active, area, setZoom])

  return cover
}

/** Lays the frame out at its normal size, then scales it so the parent can scroll. */
export function previewZoomStyle(zoom: number): { width: string; height: string; transform: string; transformOrigin: 'top left' } {
  return {
    width: `${100 / zoom}%`,
    height: `${100 / zoom}%`,
    transform: `scale(${zoom})`,
    transformOrigin: 'top left',
  }
}
