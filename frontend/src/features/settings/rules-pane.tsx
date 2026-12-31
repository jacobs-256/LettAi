import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { HugeiconsIcon } from '@hugeicons/react'
import { Add01Icon, ArrowDown01Icon, ArrowUp01Icon, Delete02Icon, Edit02Icon, PlayIcon } from '@hugeicons/core-free-icons'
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
import { IconButton } from '@/components/icon-button'
import { Delayed } from '@/components/ui/delayed'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import type { MailRule, SaveMailRuleRequest } from '@/generated/accounts'
import { loadMailTree } from '@/features/mail/mail-tree'
import { t } from '@/i18n'
import type { LettaiClient } from '@/lib/lettai-client'
import { mailKeys } from '@/lib/query-client'
import { SettingsGroup, SettingsLoadError, SettingsPage } from './settings-layout'
import { RuleDialog } from './rule-dialog'

const rulesKey = ['settings', 'mail-rules'] as const

const fieldLabels = {
  from: 'rulesFieldFrom',
  to: 'rulesFieldTo',
  cc: 'rulesFieldCc',
  toOrCc: 'rulesFieldToOrCc',
  subject: 'rulesFieldSubject',
} as const

const operatorLabels = {
  contains: 'rulesOpContains',
  notContains: 'rulesOpNotContains',
  is: 'rulesOpIs',
  isNot: 'rulesOpIsNot',
  beginsWith: 'rulesOpBeginsWith',
  endsWith: 'rulesOpEndsWith',
} as const

const actionLabels = {
  move: 'rulesActionMove',
  copy: 'rulesActionCopy',
  delete: 'rulesActionDelete',
  markRead: 'rulesActionMarkRead',
  markUnread: 'rulesActionMarkUnread',
  star: 'rulesActionStar',
  unstar: 'rulesActionUnstar',
} as const

/** Settings → Mail → Rules. Rules stay on this computer. */
export function RulesPane({ client }: { client: LettaiClient }) {
  useTranslation('settings')
  const queryClient = useQueryClient()
  const loaded = useQuery({ queryKey: rulesKey, queryFn: () => client.listMailRules() })
  // The same folder list as the sidebar. A private copy would stay frozen
  // (queries never expire on their own), so a folder created after this page
  // was opened would be missing from Move and Copy.
  const tree = useQuery({ queryKey: mailKeys.tree(), queryFn: () => loadMailTree(client) })
  const [editing, setEditing] = useState<MailRule | null | undefined>(undefined)
  const [removing, setRemoving] = useState<MailRule | null>(null)
  const [applying, setApplying] = useState<MailRule | null>(null)
  const [notice, setNotice] = useState<string | null>(null)

  const setRules = (next: MailRule[] | ((current: MailRule[]) => MailRule[])) => {
    queryClient.setQueryData<MailRule[]>(rulesKey, (current) => (
      current ? (typeof next === 'function' ? next(current) : next) : current
    ))
  }

  if (!loaded.data || !tree.data) {
    if (loaded.isError || tree.isError) {
      return (
        <SettingsLoadError
          message={t('settings:rulesReadFailed')}
          error={loaded.error ?? tree.error}
          onRetry={() => { void loaded.refetch(); void tree.refetch() }}
        />
      )
    }
    return (
      <Delayed>
        <div className="flex justify-center p-10"><Spinner className="size-5 text-muted-foreground" /></div>
      </Delayed>
    )
  }

  const rules = loaded.data
  const { accounts, folders } = tree.data
  const folderNames = new Map(folders.map((folder) => [folder.id, folder.name]))

  const conditionSummary = (rule: MailRule) => rule.conditions.map((condition) => (
    `${t(`settings:${fieldLabels[condition.field]}`)} ${t(`settings:${operatorLabels[condition.operator]}`)} “${condition.value}”`
  )).join(` ${rule.matchMode === 'any' ? t('settings:rulesMatchAnyShort') : t('settings:rulesMatchAllShort')} `)

  const actionSummary = (rule: MailRule) => rule.actions.map((action) => {
    const label = t(`settings:${actionLabels[action.kind]}`)
    if (action.kind === 'move' || action.kind === 'copy') {
      return `${label} ${t('settings:rulesToMailbox')} ${folderNames.get(action.folderId) ?? action.mailbox?.remoteName ?? action.folderId}`
    }
    return label
  }).join('、')

  const save = async (request: SaveMailRuleRequest, applyExisting: boolean) => {
    const saved = await client.saveMailRule(request)
    setRules((rows) => {
      const index = rows.findIndex((rule) => rule.id === saved.id)
      if (index < 0) return [...rows, saved]
      return rows.map((rule) => rule.id === saved.id ? saved : rule)
    })
    setEditing(undefined)
    if (applyExisting) {
      void client.applyMailRule(saved.id).then((result) => {
        setNotice(t('settings:rulesRan', { considered: result.considered, matched: result.matched }))
      }).catch(() => setNotice(t('settings:rulesApplyFailed')))
    }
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
    } catch {
      void loaded.refetch()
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
                  setRules((current) => current.map((item) => item.id === rule.id ? { ...item, enabled } : item))
                  void client.setMailRuleEnabled(rule.id, enabled).catch(() => void loaded.refetch())
                }}
              />
              <div className="min-w-0 flex-1">
                 <p className="truncate text-sm">{rule.name}</p>
                 <p className="truncate text-xs text-muted-foreground">
                   {rule.accountIds.length === 0 ? t('settings:rulesAllAccounts') : t('settings:rulesAccounts')}
                 </p>
                 <p className="line-clamp-2 text-xs text-muted-foreground" title={conditionSummary(rule)}>
                   {t('settings:rulesMatch')} {rule.matchMode === 'any' ? t('settings:rulesMatchAny') : t('settings:rulesMatchAll')}: {conditionSummary(rule)}
                 </p>
                 <p className="line-clamp-2 text-xs text-muted-foreground" title={actionSummary(rule)}>
                   {t('settings:rulesActions')}: {actionSummary(rule)}
                 </p>
               </div>
              <IconButton label={t('settings:rulesMoveUp')} disabled={index === 0} onClick={() => void move(index, -1)}>
                <HugeiconsIcon icon={ArrowUp01Icon} size={16} />
              </IconButton>
              <IconButton label={t('settings:rulesMoveDown')} disabled={index === rules.length - 1} onClick={() => void move(index, 1)}>
                <HugeiconsIcon icon={ArrowDown01Icon} size={16} />
              </IconButton>
              <IconButton label={t('settings:rulesApply')} onClick={() => setApplying(rule)}>
                <HugeiconsIcon icon={PlayIcon} size={16} />
              </IconButton>
              <IconButton label={t('settings:rulesEdit')} onClick={() => setEditing(rule)}>
                <HugeiconsIcon icon={Edit02Icon} size={16} />
              </IconButton>
              <IconButton label={t('settings:rulesDelete')} onClick={() => setRemoving(rule)}>
                <HugeiconsIcon icon={Delete02Icon} size={16} />
              </IconButton>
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
              void client.deleteMailRule(rule.id).then(() => setRules((current) => current.filter((item) => item.id !== rule.id))).catch(() => void loaded.refetch())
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
              }).catch(() => void loaded.refetch())
            }}>{t('settings:rulesApplyConfirm')}</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </SettingsPage>
  )
}
