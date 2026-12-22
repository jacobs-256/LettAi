import { describe, expect, it } from 'vitest'
import { magnifyFactor, wheelShouldZoom, wheelZoomFactor } from './preview-frame'

describe('preview zoom gestures', () => {
  it('zooms for a mouse wheel, a held modifier, and a pinch, but not a trackpad pan', () => {
    expect(wheelShouldZoom({ ctrlKey: false, metaKey: false, deltaX: 0, deltaY: -120, deltaMode: 0 })).toBe(true)
    expect(wheelShouldZoom({ ctrlKey: true, metaKey: false, deltaX: 0, deltaY: -4, deltaMode: 0 })).toBe(true)
    expect(wheelShouldZoom({ ctrlKey: false, metaKey: true, deltaX: 0, deltaY: 4, deltaMode: 0 })).toBe(true)
    expect(wheelShouldZoom({ ctrlKey: false, metaKey: false, deltaX: 0, deltaY: -3, deltaMode: 1 })).toBe(true)
    expect(wheelShouldZoom({ ctrlKey: false, metaKey: false, deltaX: -6, deltaY: -10, deltaMode: 0 })).toBe(false)
    expect(wheelShouldZoom({ ctrlKey: true, metaKey: false, deltaX: 0, deltaY: 0, deltaMode: 0 })).toBe(false)
  })

  it('grows when the wheel scrolls up and shrinks when it scrolls down', () => {
    expect(wheelZoomFactor({ deltaY: -120, deltaMode: 0 })).toBeGreaterThan(1)
    expect(wheelZoomFactor({ deltaY: 120, deltaMode: 0 })).toBeLessThan(1)
  })

  it('turns a trackpad pinch into a scale factor', () => {
    expect(magnifyFactor(0.2)).toBeCloseTo(1.2)
    expect(magnifyFactor(-0.2)).toBeCloseTo(0.8)
    expect(magnifyFactor(4)).toBeCloseTo(1.75)
    expect(magnifyFactor(Number.NaN)).toBe(1)
  })
})
