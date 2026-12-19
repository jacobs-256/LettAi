import { act, render } from '@/test/render'
import { describe, expect, it, vi } from 'vitest'
import { invokeAppMenuCommand } from '@/features/app-menu/commands'
import { useShortcutHelpRequests } from '@/features/mail/shortcut-help-requests'
import { UpdaterContext, type UpdaterContextValue } from '@/features/updater/updater-context'
import { IDLE_UPDATE } from '@/features/updater/types'
import { PreferencesMenuActions } from './application-menu-actions'
import { useSettingsRequests } from './settings-requests'

const updater: UpdaterContextValue = {
  snapshot: IDLE_UPDATE,
  installedUpdate: null,
  checked: false,
  check: async () => undefined,
  openDialog: () => undefined,
  openInstalledNotes: () => undefined,
}

function Listeners({ onSettings, onHelp }: { onSettings: () => void; onHelp: () => void }) {
  useSettingsRequests(onSettings)
  useShortcutHelpRequests(onHelp)
  return null
}

describe('preferences menu actions', () => {
  it('opens the shortcut list from Help instead of a settings page', () => {
    const onSettings = vi.fn()
    const onHelp = vi.fn()
    render(
      <UpdaterContext.Provider value={updater}>
        <PreferencesMenuActions />
        <Listeners onSettings={onSettings} onHelp={onHelp} />
      </UpdaterContext.Provider>,
    )
    act(() => { expect(invokeAppMenuCommand('shortcuts')).toBe(true) })
    expect(onHelp).toHaveBeenCalledOnce()
    expect(onSettings).not.toHaveBeenCalled()
  })
})
