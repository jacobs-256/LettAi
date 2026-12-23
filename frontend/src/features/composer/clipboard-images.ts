import { invoke } from '@tauri-apps/api/core'
import { onDesktopShell } from '@/lib/host/env'

export type ClipboardLocalImage = { index: number, fileName: string, bytes: Uint8Array }

type ClipboardImagePayload = { index: number, fileName: string, bytesBase64: string }

/**
 * Pictures from the page the user just copied. The desktop host reads the
 * pasteboard; this page never sends a path. Other shells get nothing.
 */
export async function readClipboardLocalImages(): Promise<ClipboardLocalImage[]> {
  if (!onDesktopShell()) return []
  try {
    const result = await invoke<{ ok: true, data: ClipboardImagePayload[] } | { ok: false }>('clipboard_local_images')
    if (!result || result.ok !== true || !Array.isArray(result.data)) return []
    return result.data.flatMap((item) => {
      if (!item || typeof item.bytesBase64 !== 'string' || typeof item.fileName !== 'string' || !Number.isInteger(item.index)) return []
      const bytes = decodeBase64(item.bytesBase64)
      return bytes ? [{ index: item.index, fileName: item.fileName, bytes }] : []
    })
  } catch {
    return []
  }
}

function decodeBase64(value: string): Uint8Array | null {
  try {
    const binary = atob(value)
    const bytes = new Uint8Array(binary.length)
    for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i)
    return bytes
  } catch {
    return null
  }
}
