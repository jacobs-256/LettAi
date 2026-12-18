import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Capability, HostOs, TransportKind } from './index'

type Shell = 'desktop' | 'browser'

// The host modules read the shell and `import.meta.env` once at import time, so
// every case stubs the shell, then loads a fresh copy of the module.
function stubShell(shell: Shell) {
  vi.doMock('@tauri-apps/api/core', () => ({
    isTauri: () => shell === 'desktop',
    convertFileSrc: (path: string) => `lettai-body://localhost/${path}`,
  }))
}

async function loadEnv(shell: Shell, env: Record<string, string> = {}) {
  vi.resetModules()
  stubShell(shell)
  for (const [name, value] of Object.entries(env)) vi.stubEnv(name, value)
  return import('./env')
}

async function loadCapabilities(shell: Shell, env: Record<string, string> = {}) {
  vi.resetModules()
  stubShell(shell)
  for (const [name, value] of Object.entries(env)) vi.stubEnv(name, value)
  return import('./capabilities')
}

afterEach(() => {
  vi.doUnmock('@tauri-apps/api/core')
  vi.unstubAllEnvs()
  vi.unstubAllGlobals()
  vi.resetModules()
})

describe('host transport derivation', () => {
  it('talks IPC in a desktop build', async () => {
    const env = await loadEnv('desktop', { VITE_LETTAI_SEED: '', VITE_LETTAI_BACKEND: '' })
    const transport: TransportKind = env.transport
    expect(env.host).toBe('desktop')
    expect(env.webTransport).toBe(false)
    expect(env.mockTransport).toBe(false)
    expect(transport).toBe('ipc')
  })

  it('falls back to synthetic data in a seeded desktop dev app', async () => {
    const env = await loadEnv('desktop', { VITE_LETTAI_SEED: 'showcase', VITE_LETTAI_BACKEND: '' })
    const transport: TransportKind = env.transport
    expect(env.mockTransport).toBe(true)
    expect(transport).toBe('mock')
  })

  it('serves synthetic data to a plain dev browser', async () => {
    const env = await loadEnv('browser', { VITE_LETTAI_BACKEND: '', VITE_LETTAI_SEED: '' })
    const transport: TransportKind = env.transport
    expect(env.host).toBe('browser')
    expect(env.webTransport).toBe(false)
    expect(transport).toBe('mock')
  })

  it('reaches the server when the dev browser asks for the http backend', async () => {
    const env = await loadEnv('browser', { VITE_LETTAI_BACKEND: 'http' })
    const transport: TransportKind = env.transport
    expect(env.host).toBe('browser')
    expect(env.webTransport).toBe(true)
    expect(env.mockTransport).toBe(false)
    expect(transport).toBe('http')
  })
})

describe('host os detection', () => {
  const cases: Array<[string, { platform?: string; userAgent?: string }, HostOs]> = [
    ['a macOS desktop', { platform: 'MacIntel', userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)' }, 'macos'],
    ['a Windows desktop', { platform: 'Win32', userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)' }, 'windows'],
    ['a Linux desktop', { platform: 'Linux x86_64', userAgent: 'Mozilla/5.0 (X11; Linux x86_64)' }, 'linux'],
    ['an iPad', { userAgent: 'Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15' }, 'macos'],
  ]

  it.each(cases)('maps %s', async (_label, navigatorLike, expected) => {
    vi.stubGlobal('navigator', navigatorLike)
    const env = await loadEnv('browser', { VITE_LETTAI_BACKEND: '' })
    const os: HostOs = env.os
    expect(os).toBe(expected)
  })
})

describe('host capabilities', () => {
  it('leaves a browser talking to lettai-server with only what a page can do itself', async () => {
    const { capabilities, supports } = await loadCapabilities('browser', { VITE_LETTAI_BACKEND: 'http' })
    expect(supports('nativeMenu')).toBe(false)
    expect(supports('downloadDirectory')).toBe(false)
    expect(supports('appLifecycle')).toBe(false)
    expect(supports('localFolders')).toBe(true)
    expect(supports('dispatchCopyVerificationCode')).toBe(true)
    expect(capabilities.dispatchCopyVerificationCode).toBe('partial')
  })

  it('gives a development browser on synthetic data the desktop surface, so it can be previewed', async () => {
    // `bun run dev` in a plain browser: the mock stands in for the desktop core.
    const { supports } = await loadCapabilities('browser', { VITE_LETTAI_BACKEND: '' })
    expect(supports('downloadDirectory')).toBe(true)
    expect(supports('autostart')).toBe(true)
    expect(supports('nativeMcpAgentSetup')).toBe(true)
  })

  it('gives the desktop shell every capability', async () => {
    const { capabilities, supports } = await loadCapabilities('desktop', { VITE_LETTAI_SEED: '', VITE_LETTAI_BACKEND: '' })
    const { os } = await import('./env')
    for (const name of Object.keys(capabilities) as Capability[]) {
      if (name === 'localCalendar') {
        expect(supports(name), name).toBe(os === 'macos')
        continue
      }
      expect(supports(name), name).toBe(true)
    }
    expect(capabilities.nativeMenu).toBe('full')
    expect(capabilities.downloadDirectory).toBe('full')
    expect(capabilities.appLifecycle).toBe('full')
  })

  it('keeps the Mac calendar off a browser, even when the page is previewing the desktop', async () => {
    const { supports } = await loadCapabilities('browser', { VITE_LETTAI_BACKEND: '' })
    expect(supports('localCalendar')).toBe(false)
  })
})
