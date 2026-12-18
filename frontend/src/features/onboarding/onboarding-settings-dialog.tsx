import { useTranslation } from 'react-i18next'
import { Delayed } from '@/components/ui/delayed'
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Spinner } from '@/components/ui/spinner'
import type { LanguagePreference } from '@/generated/accounts'
import { supports } from '@/lib/host'
import type { LettaiClient } from '@/lib/lettai-client'
import { AppearanceColorSettings } from '@/features/settings/appearance-pane'
import { WindowBehaviorSettings } from '@/features/settings/general-pane'
import { ConfigTransferSection } from '@/features/settings/config-transfer'
import { DefaultMailSettings } from '@/features/settings/default-mail-settings'
import { DefaultRouteGroup } from '@/features/settings/network-pane'
import { SettingsGroup, SettingsLoadError, SettingsPage, SettingsRow, SettingsSaveError } from '@/features/settings/settings-layout'
import { useSettings, useUpdateGeneral, useUpdateNetwork } from '@/features/settings/settings-queries'

/** Settings the welcome guide can change without opening the full settings page. */
export function OnboardingSettingsDialog({
  client,
  open,
  onOpenChange,
}: {
  client: LettaiClient
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  const { t } = useTranslation('settings')
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="flex max-h-[min(720px,calc(100dvh-4rem))] w-full flex-col gap-0 overflow-hidden rounded-2xl bg-(--settings-canvas) p-0 sm:max-w-xl">
        <DialogHeader className="px-6 pt-5 pr-12 pb-2">
          <DialogTitle>{t('title')}</DialogTitle>
        </DialogHeader>
        <div className="min-h-0 flex-1 overflow-y-auto">
          {open && <OnboardingSettingsBody client={client} />}
        </div>
      </DialogContent>
    </Dialog>
  )
}

function OnboardingSettingsBody({ client }: { client: LettaiClient }) {
  const { t } = useTranslation('settings')
  const settings = useSettings(client)
  const updateGeneral = useUpdateGeneral(client)
  const updateNetwork = useUpdateNetwork(client)
  const languages = { system: t('system'), 'zh-CN': '简体中文', en: 'English' }

  if (settings.isPending) {
    return (
      <Delayed>
        <div className="flex justify-center p-10"><Spinner className="size-5 text-muted-foreground" /></div>
      </Delayed>
    )
  }
  if (settings.isError) {
    return <SettingsLoadError error={settings.error} onRetry={() => void settings.refetch()} disabled={settings.isFetching} />
  }

  return (
    <SettingsPage>
      <WindowBehaviorSettings client={client} />
      <SettingsGroup title={t('general')}>
        <SettingsRow label={t('language')} description={t('languageHint')} htmlFor="onboarding.language">
          <Select
            value={settings.data.settings.general.language}
            items={languages}
            onValueChange={(language: LanguagePreference | null) => { if (language) updateGeneral.mutate({ language }) }}
          >
            <SelectTrigger id="onboarding.language" className="w-40"><SelectValue /></SelectTrigger>
            <SelectContent>
              {Object.entries(languages).map(([value, label]) => <SelectItem key={value} value={value}>{label}</SelectItem>)}
            </SelectContent>
          </Select>
        </SettingsRow>
        <SettingsSaveError update={updateGeneral} fields={['language']} />
      </SettingsGroup>
      {supports('defaultMailClient') && <DefaultMailSettings client={client} />}
      <DefaultRouteGroup client={client} route={settings.data.settings.network.route} update={updateNetwork} />
      <AppearanceColorSettings client={client} />
      <ConfigTransferSection client={client} />
    </SettingsPage>
  )
}
