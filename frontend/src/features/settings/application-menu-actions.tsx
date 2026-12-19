import { useAppMenuCommands } from '@/features/app-menu/commands'
import { useLifecycle } from '@/features/lifecycle/lifecycle-context'
import { requestShortcutHelp } from '@/features/mail/shortcut-help-requests'
import { useUpdater } from '@/features/updater/updater-context'
import type { ThemeMode } from '@/generated/accounts'
import { i18n } from '@/i18n'
import type { LettaiClient } from '@/lib/lettai-client'
import { requestSettings } from './settings-requests'
import { useSettings, useUpdateAppearance } from './settings-queries'

export function ApplicationMenuActions({ client }: { client: LettaiClient }) {
  const lifecycle = useLifecycle()
  const settings = useSettings(client)
  const appearance = useUpdateAppearance(client)
  const theme = settings.data?.settings.appearance.theme
  const themeItem = (mode: ThemeMode) => ({
    enabled: theme !== undefined,
    checked: theme === mode,
    run: () => appearance.mutateAsync({ theme: mode }),
  })

  useAppMenuCommands({
    themeSystem: themeItem('system'),
    themeLight: themeItem('light'),
    themeDark: themeItem('dark'),
    quit: {
      enabled: Boolean(lifecycle) && !lifecycle?.snapshot?.quitting,
      run: () => lifecycle?.client.quit(),
    },
    guide: {
      run: () => {
        const path = i18n.language === 'zh-CN' ? 'zh-CN/README.md' : 'README.md'
        return client.openExternalLink(`https://github.com/jacobs-256/LettAi/blob/main/docs/guides/${path}`)
      },
    },
  })
  return null
}

/** These commands target the settings dialog owned by the ready workbench. */
export function PreferencesMenuActions() {
  const { snapshot, check, openDialog } = useUpdater()
  useAppMenuCommands({
    settings: { run: () => requestSettings({ section: 'general' }) },
    signatures: { run: () => requestSettings({ section: 'compose' }) },
    about: { run: () => requestSettings({ section: 'about' }) },
    shortcuts: { run: () => requestShortcutHelp() },
    update: {
      enabled: snapshot.phase !== 'checking',
      run: () => {
        if (snapshot.phase === 'downloading' || snapshot.phase === 'ready') {
          openDialog()
          return
        }
        requestSettings({ section: 'about' })
        return check()
      },
    },
  })
  return null
}
