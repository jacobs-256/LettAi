import { useCallback, useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { HugeiconsIcon } from '@hugeicons/react'
import { Add01Icon, ArrowDown01Icon, ArrowUp01Icon, Delete02Icon, Edit02Icon } from '@hugeicons/core-free-icons'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { Delayed } from '@/components/ui/delayed'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import type { Account, Folder, MailRule, SaveMailRuleRequest } from '@/generated/accounts'
import { t } from '@/i18n'
import type { LettaiClient } from '@/lib/lettai-client'
import { SettingsGroup, SettingsLoadError, SettingsPage } from './settings-layout'
import { RuleDialog } from './rule-dialog'

/** Settings → Mail → Rules. Rules stay on this computer. */
export function RulesPane({ client }: { client: LettaiClient }) {
  useTranslation('settings')
  const [rules, setRules] = useState<MailRule[] | null>(null)
  const [accounts, setAccounts] = useState<Account[]>([])
  const [folders, setFolders] = useState<Folder[]>([])
  const [error, setError] = useState<unknown>(null)
  const [editing, setEditing] = useState<MailRule | null | undefined>(undefined)
  const [removing, setRemoving] = useState<MailRule | null>(null)
  const [applying, setApplying] = useState<MailRule | null>(null)
  const [notice, setNotice] = useState<string | null>(null)

  const load = useCallback(async () => {
    setError(null)
    try {
      const [nextRules, nextAccounts] = await Promise.all([client.listMailRules(), client.listAccounts()])
      const nextFolders = (await Promise.all(nextAccounts.map((account) => client.listFolders(account.id)))).flat()
      setRules(nextRules)
      setAccounts(nextAccounts)
      setFolders(nextFolders)
    } catch (caught) {
      setError(caught)
    }
  }, [client])

  useEffect(() => { void load() }, [load])

  if (error && !rules) {
    return <SettingsLoadError message={t('settings:rulesReadFailed')} error={error} onRetry={() => void load()} />
  }
  if (!rules) {
    return (
      <Delayed>
        <div className="flex justify-center p-10"><Spinner className="size-5 text-muted-foreground" /></div>
      </Delayed>
    )
  }

  const save = async (request: SaveMailRuleRequest) => {
    const saved = await client.saveMailRule(request)
    setRules((current) => {
      const rows = current ?? []
      const index = rows.findIndex((rule) => rule.id === saved.id)
      if (index < 0) return [...rows, saved]
      return rows.map((rule) => rule.id === saved.id ? saved : rule)
    })
    setEditing(undefined)
  }

  const move = async (index: number, direction: -1 | 1) => {
    const next = rules.slice()
    const target = index + direction
    if (target < 0 || target >= next.length) return
    const [row] = next.splice(index, 1)
    next.splice(target, 0, row)
    setRules(next)
    try {
      setRules(await client.reorderMailRules(next.map((rule) => rule.id)))
    } catch (caught) {
      setError(caught)
      void load()
    }
  }

  return (
    <SettingsPage>
      <SettingsGroup title={t('settings:rulesGroupTitle')} description={t('settings:rulesDescription')}>
        {rules.length === 0 && <p className="py-3 text-sm text-muted-foreground">{t('settings:rulesEmpty')}</p>}
        <ul className="flex flex-col">
          {rules.map((rule, index) => (
            <li key={rule.id} className="flex items-center gap-3 border-b border-(--settings-divider) py-3 last:border-b-0">
              <Switch
                checked={rule.enabled}
                aria-label={t('settings:rulesEnabled', { name: rule.name })}
                onCheckedChange={(enabled) => {
                  setRules((current) => current?.map((item) => item.id === rule.id ? { ...item, enabled } : item) ?? null)
                  void client.setMailRuleEnabled(rule.id, enabled).catch(() => void load())
                }}
              />
              <div className="min-w-0 flex-1">
                <p className="truncate text-sm">{rule.name}</p>
                <p className="truncate text-xs text-muted-foreground">
                  {rule.accountIds.length === 0 ? t('settings:rulesAllAccounts') : t('settings:rulesAccounts')}
                </p>
              </div>
              <Button type="button" variant="ghost" size="icon" aria-label={t('settings:rulesMoveUp')} disabled={index === 0} onClick={() => void move(index, -1)}>
                <HugeiconsIcon icon={ArrowUp01Icon} size={16} />
              </Button>
              <Button type="button" variant="ghost" size="icon" aria-label={t('settings:rulesMoveDown')} disabled={index === rules.length - 1} onClick={() => void move(index, 1)}>
                <HugeiconsIcon icon={ArrowDown01Icon} size={16} />
              </Button>
              <Button type="button" variant="ghost" size="sm" onClick={() => setApplying(rule)}>{t('settings:rulesApply')}</Button>
              <Button type="button" variant="ghost" size="icon" aria-label={t('settings:rulesEdit')} onClick={() => setEditing(rule)}>
                <HugeiconsIcon icon={Edit02Icon} size={16} />
              </Button>
              <Button type="button" variant="ghost" size="icon" aria-label={t('settings:rulesDelete')} onClick={() => setRemoving(rule)}>
                <HugeiconsIcon icon={Delete02Icon} size={16} />
              </Button>
            </li>
          ))}
        </ul>
        <div className="py-3">
          <Button type="button" variant="ghost" onClick={() => setEditing(null)}>
            <HugeiconsIcon icon={Add01Icon} size={16} />
            {t('settings:rulesNew')}
          </Button>
        </div>
        {notice && <p className="pb-3 text-sm text-muted-foreground">{notice}</p>}
      </SettingsGroup>
      {editing !== undefined && (
        <RuleDialog
          key={editing?.id ?? 'new'}
          open
          rule={editing}
          accounts={accounts}
          folders={folders}
          onClose={() => setEditing(undefined)}
          onSubmit={save}
        />
      )}
      <AlertDialog open={removing !== null} onOpenChange={(open) => { if (!open) setRemoving(null) }}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t('settings:rulesDeleteTitle')}</AlertDialogTitle>
            <AlertDialogDescription>{t('settings:rulesDeleteBody')}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t('settings:rulesCancel')}</AlertDialogCancel>
            <AlertDialogAction onClick={() => {
              const rule = removing
              setRemoving(null)
              if (!rule) return
              void client.deleteMailRule(rule.id).then(() => setRules((current) => current?.filter((item) => item.id !== rule.id) ?? [])).catch(() => void load())
            }}>{t('settings:rulesDelete')}</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
      <AlertDialog open={applying !== null} onOpenChange={(open) => { if (!open) setApplying(null) }}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t('settings:rulesApplyTitle')}</AlertDialogTitle>
            <AlertDialogDescription>{t('settings:rulesApplyBody')}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t('settings:rulesCancel')}</AlertDialogCancel>
            <AlertDialogAction onClick={() => {
              const rule = applying
              setApplying(null)
              if (!rule) return
              void client.applyMailRule(rule.id).then((result) => {
                setNotice(t('settings:rulesRan', { considered: result.considered, matched: result.matched }))
              }).catch(() => void load())
            }}>{t('settings:rulesApplyConfirm')}</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </SettingsPage>
  )
}
