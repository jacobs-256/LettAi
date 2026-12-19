import { useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { HugeiconsIcon } from '@hugeicons/react'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/icon-button'
import { Checkbox } from '@/components/ui/checkbox'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectGroup, SelectItem, SelectLabel, SelectTrigger, SelectValue } from '@/components/ui/select'
import type { Account, Folder, MailRule, RuleAction, RuleField, RuleMatch, RuleOperator, SaveMailRuleRequest } from '@/generated/accounts'
import { buildFolderTree, type FolderNode } from '@/features/mail/folder-tree'
import { folderLabel } from '@/features/mail/mailbox'
import { ROLE_ICONS } from '@/features/mail/sidebar-shared'
import { t } from '@/i18n'
import { errorText } from '@/i18n/errors'

type DraftCondition = { field: RuleField; operator: RuleOperator; value: string }
type ActionKind = RuleAction['kind']
type DraftAction = { kind: ActionKind; folderId: string }

const FIELDS: RuleField[] = ['from', 'to', 'cc', 'toOrCc', 'subject']
const FIELD_LABEL = { from: 'rulesFieldFrom', to: 'rulesFieldTo', cc: 'rulesFieldCc', toOrCc: 'rulesFieldToOrCc', subject: 'rulesFieldSubject' } as const
const OPERATORS: RuleOperator[] = ['contains', 'notContains', 'is', 'isNot', 'beginsWith', 'endsWith']
const OPERATOR_LABEL = { contains: 'rulesOpContains', notContains: 'rulesOpNotContains', is: 'rulesOpIs', isNot: 'rulesOpIsNot', beginsWith: 'rulesOpBeginsWith', endsWith: 'rulesOpEndsWith' } as const
const ACTION_KINDS: ActionKind[] = ['move', 'copy', 'delete', 'markRead', 'markUnread', 'star', 'unstar']
const ACTION_LABEL = { move: 'rulesActionMove', copy: 'rulesActionCopy', delete: 'rulesActionDelete', markRead: 'rulesActionMarkRead', markUnread: 'rulesActionMarkUnread', star: 'rulesActionStar', unstar: 'rulesActionUnstar' } as const

function blankCondition(): DraftCondition {
  return { field: 'from', operator: 'contains', value: '' }
}

function blankAction(): DraftAction {
  return { kind: 'move', folderId: '' }
}

function fromRule(rule: MailRule | null): { name: string; enabled: boolean; allAccounts: boolean; accountIds: string[]; matchMode: RuleMatch; conditions: DraftCondition[]; actions: DraftAction[]; stopProcessing: boolean } {
  if (!rule) {
    return { name: '', enabled: true, allAccounts: true, accountIds: [], matchMode: 'any', conditions: [blankCondition()], actions: [blankAction()], stopProcessing: true }
  }
  return {
    name: rule.name,
    enabled: rule.enabled,
    allAccounts: rule.accountIds.length === 0,
    accountIds: [...rule.accountIds],
    matchMode: rule.matchMode,
    conditions: rule.conditions.map((condition) => ({ ...condition })),
    actions: rule.actions.map((action) => ({
      kind: action.kind,
      folderId: action.kind === 'move' || action.kind === 'copy' ? action.folderId : '',
    })),
    stopProcessing: rule.stopProcessing,
  }
}

function needsFolder(kind: ActionKind) {
  return kind === 'move' || kind === 'copy'
}

function flattenTree(nodes: FolderNode[], depth = 0): { folder: Folder; depth: number }[] {
  return nodes.flatMap((node) => [{ folder: node.folder, depth }, ...flattenTree(node.children, depth + 1)])
}

/** One account's folders in tree order. Parents stay visible even when mail cannot be filed there. */
function accountFolderTree(own: Folder[], enabled: (folder: Folder) => boolean) {
  const byId = new Map(own.map((folder) => [folder.id, folder]))
  const keep = new Set<string>()
  for (const folder of own) {
    if (!enabled(folder)) continue
    keep.add(folder.id)
    let parentId = folder.parentId
    while (parentId && byId.has(parentId) && !keep.has(parentId)) {
      keep.add(parentId)
      parentId = byId.get(parentId)?.parentId ?? null
    }
  }
  return flattenTree(buildFolderTree(own.filter((folder) => keep.has(folder.id))))
    .map(({ folder, depth }) => ({ folder, depth, enabled: enabled(folder) }))
}

function ChoiceSelect({
  value,
  ariaLabel,
  options,
  onChange,
  className,
}: {
  value: string
  ariaLabel: string
  options: { value: string; label: string }[]
  onChange: (value: string) => void
  className?: string
}) {
  const items = Object.fromEntries(options.map((option) => [option.value, option.label]))
  return (
    <Select value={value} items={items} onValueChange={(next) => { if (next) onChange(next) }}>
      <SelectTrigger aria-label={ariaLabel} className={className}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {options.map((option) => <SelectItem key={option.value} value={option.value}>{option.label}</SelectItem>)}
      </SelectContent>
    </Select>
  )
}

function RowStepper({
  onRemove,
  onAdd,
  removeLabel,
  addLabel,
  canRemove,
  canAdd,
}: {
  onRemove: () => void
  onAdd: () => void
  removeLabel: string
  addLabel: string
  canRemove: boolean
  canAdd: boolean
}) {
  return (
    <div className="ml-auto flex shrink-0 items-center">
      <IconButton label={removeLabel} disabled={!canRemove} onClick={onRemove}>−</IconButton>
      <IconButton label={addLabel} disabled={!canAdd} onClick={onAdd}>+</IconButton>
    </div>
  )
}

/** The rule editor. One condition or action per row, using the same fields as other dialogs. */
export function RuleDialog({
  open,
  rule,
  accounts,
  folders,
  onClose,
  onSubmit,
}: {
  open: boolean
  rule: MailRule | null
  accounts: Account[]
  folders: Folder[]
  onClose: () => void
  onSubmit: (request: SaveMailRuleRequest, applyExisting: boolean) => Promise<void>
}) {
  useTranslation('settings')
  const initial = fromRule(rule)
  const [name, setName] = useState(initial.name)
  const [allAccounts, setAllAccounts] = useState(initial.allAccounts)
  const [accountIds, setAccountIds] = useState(initial.accountIds)
  const [matchMode, setMatchMode] = useState<RuleMatch>(initial.matchMode)
  const [conditions, setConditions] = useState(initial.conditions)
  const [actions, setActions] = useState(initial.actions)
  const [stopProcessing, setStopProcessing] = useState(initial.stopProcessing)
  const [error, setError] = useState<string | null>(null)
  const [saving, setSaving] = useState(false)
  const [applyExisting, setApplyExisting] = useState(false)

  const fieldOptions = FIELDS.map((field) => ({ value: field, label: t(`settings:${FIELD_LABEL[field]}`) }))
  const operatorOptions = OPERATORS.map((operator) => ({ value: operator, label: t(`settings:${OPERATOR_LABEL[operator]}`) }))
  const actionOptions = ACTION_KINDS.map((kind) => ({ value: kind, label: t(`settings:${ACTION_LABEL[kind]}`) }))

  const folderGroups = (kind: ActionKind) => {
    const scoped = new Set(allAccounts ? accounts.map((account) => account.id) : accountIds)
    const enabled = (folder: Folder) => folder.selectable && folder.role !== 'drafts' && (kind !== 'copy' || folder.origin === 'remote')
    return accounts.flatMap((account) => {
      if (!scoped.has(account.id)) return []
      const rows = accountFolderTree(folders.filter((folder) => folder.accountId === account.id), enabled)
      return rows.length > 0 ? [{ account, rows }] : []
    })
  }

  const submit = async (event: FormEvent) => {
    event.preventDefault()
    const trimmed = name.trim()
    if (!trimmed) {
      setError(t('settings:rulesName'))
      return
    }
    if (!allAccounts && accountIds.length === 0) {
      setError(t('settings:rulesAccounts'))
      return
    }
    if (conditions.some((condition) => condition.value.trim() === '')) {
      setError(t('settings:rulesConditions'))
      return
    }
    if (actions.some((action) => needsFolder(action.kind) && action.folderId === '')) {
      setError(t('settings:rulesChooseFolder'))
      return
    }
    const request: SaveMailRuleRequest = {
      id: rule?.id ?? null,
      name: trimmed,
      enabled: rule?.enabled ?? true,
      matchMode,
      accountIds: allAccounts ? [] : accountIds,
      conditions: conditions.map((condition) => ({ ...condition, value: condition.value.trim() })),
      actions: actions.map((action) => (
        needsFolder(action.kind)
          ? { kind: action.kind, folderId: action.folderId }
          : { kind: action.kind }
      )) as RuleAction[],
      stopProcessing,
    }
    setSaving(true)
    setError(null)
    try {
      await onSubmit(request, applyExisting && !rule)
    } catch (caught) {
      setError(errorText(caught))
      setSaving(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => { if (!next && !saving) onClose() }}>
      <DialogContent className="sm:max-w-[560px]">
        <form onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
          <DialogHeader>
            <DialogTitle>{rule ? t('settings:rulesEdit') : t('settings:rulesNew')}</DialogTitle>
          </DialogHeader>
          <Field>
            <FieldLabel htmlFor="rule.name">{t('settings:rulesDescriptionLabel')}</FieldLabel>
            <Input id="rule.name" value={name} onChange={(event) => setName(event.target.value)} placeholder={t('settings:rulesNamePlaceholder')} autoFocus />
          </Field>
          <div className="flex flex-col gap-2">
            <p className="text-xs/relaxed font-medium">{t('settings:rulesAccounts')}</p>
            <label className="flex w-fit items-center gap-2 text-xs/relaxed">
              <Checkbox checked={allAccounts} onCheckedChange={(checked) => setAllAccounts(checked === true)} />
              {t('settings:rulesAllAccounts')}
            </label>
            {!allAccounts && (
              <div className="flex flex-wrap gap-x-3 gap-y-2">
                {accounts.map((account) => (
                  <label key={account.id} className="flex items-center gap-2 text-xs/relaxed">
                    <Checkbox
                      checked={accountIds.includes(account.id)}
                      onCheckedChange={(checked) => setAccountIds((current) => (
                        checked === true ? [...current, account.id] : current.filter((id) => id !== account.id)
                      ))}
                    />
                    {account.displayName}
                  </label>
                ))}
              </div>
            )}
          </div>
          <div className="flex flex-col gap-2">
            <div className="flex items-center gap-2">
              <p className="text-xs/relaxed font-medium">{t('settings:rulesIfFollowing')}</p>
              <ChoiceSelect
                value={matchMode}
                ariaLabel={t('settings:rulesMatch')}
                className="w-20"
                options={[
                  { value: 'any', label: t('settings:rulesMatchAnyShort') },
                  { value: 'all', label: t('settings:rulesMatchAllShort') },
                ]}
                onChange={(value) => setMatchMode(value as RuleMatch)}
              />
              <span className="text-xs/relaxed text-muted-foreground">{t('settings:rulesConditions')}</span>
            </div>
            {conditions.map((condition, index) => (
              <div key={index} className="flex items-center gap-1.5">
                <ChoiceSelect
                  value={condition.field}
                  ariaLabel={t('settings:rulesConditions')}
                  className="w-32"
                  options={fieldOptions}
                  onChange={(value) => setConditions((rows) => rows.map((row, rowIndex) => rowIndex === index ? { ...row, field: value as RuleField } : row))}
                />
                <ChoiceSelect
                  value={condition.operator}
                  ariaLabel={t('settings:rulesMatch')}
                  className="w-24"
                  options={operatorOptions}
                  onChange={(value) => setConditions((rows) => rows.map((row, rowIndex) => rowIndex === index ? { ...row, operator: value as RuleOperator } : row))}
                />
                <Input className="min-w-0 flex-1" value={condition.value} onChange={(event) => setConditions((rows) => rows.map((row, rowIndex) => rowIndex === index ? { ...row, value: event.target.value } : row))} />
                <RowStepper
                  removeLabel={t('settings:rulesRemoveCondition')}
                  addLabel={t('settings:rulesAddCondition')}
                  canRemove={conditions.length > 1}
                  canAdd={conditions.length < 20}
                  onRemove={() => setConditions((rows) => rows.filter((_, rowIndex) => rowIndex !== index))}
                  onAdd={() => setConditions((rows) => [...rows.slice(0, index + 1), blankCondition(), ...rows.slice(index + 1)])}
                />
              </div>
            ))}
          </div>
          <div className="flex flex-col gap-2">
            <p className="text-xs/relaxed font-medium">{t('settings:rulesThen')}</p>
            {actions.map((action, index) => {
              const groups = needsFolder(action.kind) ? folderGroups(action.kind) : []
              const folderItems = Object.fromEntries(groups.flatMap((group) => group.rows.filter((row) => row.enabled).map((row) => [row.folder.id, folderLabel(row.folder)])))
              const folderRow = (row: { folder: Folder; depth: number; enabled: boolean }) => (
                <SelectItem key={row.folder.id} value={row.folder.id} disabled={!row.enabled}>
                  <span style={{ width: row.depth * 12 }} className="shrink-0" aria-hidden />
                  <HugeiconsIcon icon={ROLE_ICONS[row.folder.role]} strokeWidth={2} className="size-3.5 text-muted-foreground" />
                  <span className="truncate">{folderLabel(row.folder)}</span>
                </SelectItem>
              )
              return (
                <div key={index} className="flex items-center gap-1.5">
                  <ChoiceSelect
                    value={action.kind}
                    ariaLabel={t('settings:rulesActions')}
                    className="w-32"
                    options={actionOptions}
                    onChange={(value) => setActions((rows) => rows.map((row, rowIndex) => rowIndex === index ? { kind: value as ActionKind, folderId: '' } : row))}
                  />
                  {needsFolder(action.kind) && (
                    <>
                      <span className="shrink-0 text-xs/relaxed text-muted-foreground">{t('settings:rulesToMailbox')}</span>
                      <Select
                        value={action.folderId || null}
                        items={folderItems}
                        onValueChange={(folderId) => {
                          if (!folderId) return
                          setActions((rows) => rows.map((row, rowIndex) => rowIndex === index ? { ...row, folderId } : row))
                        }}
                      >
                        <SelectTrigger aria-label={t('settings:rulesChooseFolder')} className="min-w-0 flex-1">
                          <SelectValue placeholder={t('settings:rulesChooseFolder')} />
                        </SelectTrigger>
                        <SelectContent>
                          {groups.length === 1
                            ? groups[0]?.rows.map(folderRow)
                            : groups.map((group) => (
                              <SelectGroup key={group.account.id}>
                                <SelectLabel>{group.account.displayName}</SelectLabel>
                                {group.rows.map(folderRow)}
                              </SelectGroup>
                            ))}
                        </SelectContent>
                      </Select>
                    </>
                  )}
                  <RowStepper
                    removeLabel={t('settings:rulesRemoveAction')}
                    addLabel={t('settings:rulesAddAction')}
                    canRemove={actions.length > 1}
                    canAdd={actions.length < 10}
                    onRemove={() => setActions((rows) => rows.filter((_, rowIndex) => rowIndex !== index))}
                    onAdd={() => setActions((rows) => [...rows.slice(0, index + 1), blankAction(), ...rows.slice(index + 1)])}
                  />
                </div>
              )
            })}
          </div>
          <label className="flex items-center gap-2 text-xs/relaxed">
            <Checkbox checked={stopProcessing} onCheckedChange={(checked) => setStopProcessing(checked === true)} />
            {t('settings:rulesStopProcessing')}
          </label>
          {!rule && (
            <label className="flex items-center gap-2 text-xs/relaxed">
              <Checkbox checked={applyExisting} onCheckedChange={(checked) => setApplyExisting(checked === true)} />
              {t('settings:rulesApplyExisting')}
            </label>
          )}
          {error && <p role="alert" className="text-xs text-destructive">{error}</p>}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose} disabled={saving}>{t('settings:rulesCancel')}</Button>
            <Button type="submit" disabled={saving}>{t('settings:rulesSave')}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
