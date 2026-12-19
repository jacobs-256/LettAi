import { useTranslation } from 'react-i18next'
import { HugeiconsIcon } from '@hugeicons/react'
import { AlertCircleIcon } from '@hugeicons/core-free-icons'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { t } from '@/i18n'

const TOPICS = ['search', 'organize', 'write', 'attachments', 'trash'] as const

/** Same help mark as custom instructions. It explains use, not how to connect. */
export function McpUsageHelp() {
  useTranslation('settings')
  return (
    <Popover>
      <PopoverTrigger
        render={
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            className="text-muted-foreground"
            aria-label={t('settings:mcpUsageHelpLabel')}
          />
        }
      >
        <HugeiconsIcon icon={AlertCircleIcon} strokeWidth={2} className="size-3.5" aria-hidden />
      </PopoverTrigger>
      <PopoverContent align="start" className="w-80 gap-3" aria-label={t('settings:mcpUsageHelpLabel')}>
        <section className="flex flex-col gap-1">
          <h3 className="font-medium text-foreground">{t('settings:mcpUsageHelpTitle')}</h3>
          <p className="text-muted-foreground">{t('settings:mcpUsageHelpIntro')}</p>
        </section>
        {TOPICS.map((topic) => (
          <section key={topic} className="flex flex-col gap-1">
            <h3 className="font-medium text-foreground">{t(`settings:mcpUsageHelp.${topic}.title`)}</h3>
            <p className="text-muted-foreground">{t(`settings:mcpUsageHelp.${topic}.body`)}</p>
          </section>
        ))}
      </PopoverContent>
    </Popover>
  )
}
