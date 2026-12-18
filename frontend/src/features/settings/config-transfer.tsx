import { useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'
import { ErrorNotice } from '@/components/error-notice'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import type { E2eeMergePreview, E2eeMergeStrategy, E2eePickedBackup } from '@/generated/accounts'
import { errorText } from '@/i18n/errors'
import { supports } from '@/lib/host/capabilities'
import type { LettaiClient } from '@/lib/lettai-client'
import { e2eeSyncKeys, invalidateSyncedCaches } from '@/lib/query-client'
import { SettingsGroup, SettingsRow, SettingsSegmentedControl } from './settings-layout'

function formatSyncTime(iso: string | null): string | null {
  if (!iso) return null
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return iso
  return date.toLocaleString()
}

export function formatEpochMs(ms: number | null | undefined): string | null {
  if (ms == null || !Number.isFinite(ms) || ms <= 0) return null
  return formatSyncTime(new Date(ms).toISOString())
}

function formatByteSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`
}

export function MergePreviewDetails({ preview }: { preview: E2eeMergePreview }) {
  const { t } = useTranslation('settings')
  const updatedTime = formatEpochMs(preview.updatedAtMs)
  const sourceLabel =
    preview.sourceKind === 'manualBackup'
      ? t('syncBackup.sourceManualBackup')
      : preview.sourceKind === 'safetySnapshot'
        ? t('syncBackup.sourceSafetySnapshot')
        : preview.sourceKind === 'cloudSync'
          ? t('syncBackup.sourceCloudSync')
          : null

  return (
    <div className="flex flex-col gap-2.5">
      <div
        data-testid="e2ee-preview-meta"
        className="flex flex-col gap-1 rounded-lg bg-muted/40 px-3 py-2 text-xs text-muted-foreground"
      >
        <div className="flex flex-wrap items-center gap-1.5">
          {sourceLabel && (
            <span className="inline-flex items-center rounded-md bg-background px-1.5 py-0.5 text-[11px] font-medium text-foreground ring-1 ring-border/60">
              {sourceLabel}
            </span>
          )}
          <span>
            {preview.appVersion
              ? t('syncBackup.previewSourceAppVersion', {
                  appVersion: preview.appVersion,
                  formatVersion: preview.formatVersion,
                })
              : t('syncBackup.previewSourceFormatOnly', {
                  formatVersion: preview.formatVersion,
                })}
          </span>
        </div>
        <div className="flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[11px]">
          {updatedTime && <span>{t('syncBackup.previewUpdatedAt', { time: updatedTime })}</span>}
          {preview.updatedByDevice && (
            <span>{t('syncBackup.previewUpdatedByDevice', { device: preview.updatedByDevice })}</span>
          )}
        </div>
      </div>

      <ul className="space-y-1 rounded-lg bg-muted/50 px-3 py-2.5 text-xs">
        <li>{t('syncBackup.previewAccounts', { count: preview.remoteAccountCount })}</li>
        <li>{t('syncBackup.previewSignatures', { count: preview.remoteSignatureCount })}</li>
        <li>{t('syncBackup.previewTemplates', { count: preview.remoteTemplateCount })}</li>
        <li>{t('syncBackup.previewTags', { count: preview.remoteTagCount })}</li>
        <li>{t('syncBackup.previewRules', { count: preview.remoteRuleCount })}</li>
        <li>{t('syncBackup.previewMailRules', { count: preview.remoteMailRuleCount })}</li>
        {preview.hasRemoteSecrets && (
          <li className="text-amber-700 dark:text-amber-300">{t('syncBackup.previewHasSecrets')}</li>
        )}
      </ul>

      {preview.passthroughRecordCount > 0 && (
        <p className="rounded-lg bg-muted/60 px-3 py-2 text-xs text-muted-foreground">
          {t('syncBackup.previewPassthroughHint', { count: preview.passthroughRecordCount })}
        </p>
      )}
    </div>
  )
}

/** Export or import this computer's configuration, including mailbox accounts, as an encrypted file. */
export function ConfigTransferSection({ client }: { client: LettaiClient }) {
  const { t } = useTranslation('settings')
  const queryClient = useQueryClient()
  const [notice, setNotice] = useState<string | null>(null)
  const [exportDialogOpen, setExportDialogOpen] = useState(false)
  const [exportPass, setExportPass] = useState('')
  const [exportPassConfirm, setExportPassConfirm] = useState('')
  const [exportIncludeSecrets, setExportIncludeSecrets] = useState(false)
  const [exportError, setExportError] = useState<unknown>(null)
  const [pickedBackup, setPickedBackup] = useState<E2eePickedBackup | null>(null)
  const [importUnlockMode, setImportUnlockMode] = useState<'passphrase' | 'recoveryKey'>('passphrase')
  const [importPass, setImportPass] = useState('')
  const [importRecoveryKey, setImportRecoveryKey] = useState('')
  const [importPreview, setImportPreview] = useState<E2eeMergePreview | null>(null)
  const [importStrategy, setImportStrategy] = useState<E2eeMergeStrategy>('merge')
  const [importError, setImportError] = useState<unknown>(null)

  const exportBackupMutation = useMutation({
    mutationFn: () =>
      client.e2eeBackupExport({
        passphrase: exportPass,
        includeSecrets: exportIncludeSecrets,
      }),
    onSuccess: (outcome) => {
      setExportError(null)
      if (outcome === 'saved') {
        setExportDialogOpen(false)
        setExportPass('')
        setExportPassConfirm('')
        setExportIncludeSecrets(false)
        setNotice(t('syncBackup.backupExportedNotice'))
      }
    },
    onError: (err) => setExportError(err),
  })

  const pickBackupMutation = useMutation({
    mutationFn: () => client.e2eeBackupPick(),
    onSuccess: (picked) => {
      if (picked) {
        setPickedBackup(picked)
        setImportUnlockMode('passphrase')
        setImportPass('')
        setImportRecoveryKey('')
        setImportPreview(null)
        setImportError(null)
      }
    },
    onError: (err) => setImportError(err),
  })

  const importUnlock =
    importUnlockMode === 'recoveryKey'
      ? { recoveryKey: importRecoveryKey }
      : { passphrase: importPass }

  const previewBackupMutation = useMutation({
    mutationFn: () => {
      if (!pickedBackup) throw new Error('no backup selected')
      return client.e2eeBackupPreview({
        backupToken: pickedBackup.backupToken,
        ...importUnlock,
      })
    },
    onSuccess: (preview) => {
      setImportError(null)
      setImportPreview(preview)
    },
    onError: (err) => setImportError(err),
  })

  const importBackupMutation = useMutation({
    mutationFn: () => {
      if (!pickedBackup) throw new Error('no backup selected')
      return client.e2eeBackupImport({
        backupToken: pickedBackup.backupToken,
        ...importUnlock,
        strategy: importStrategy,
      })
    },
    onSuccess: (outcome) => {
      setImportError(null)
      setPickedBackup(null)
      setImportPreview(null)
      setImportUnlockMode('passphrase')
      setImportPass('')
      setImportRecoveryKey('')
      setNotice(t('syncBackup.backupImportedNotice', { count: outcome.appliedRecords }))
      invalidateSyncedCaches(queryClient)
      void queryClient.invalidateQueries({ queryKey: e2eeSyncKeys.status() })
    },
    onError: (err) => setImportError(err),
  })

  if (!supports('nativeSaveDialog')) return null

  const closeImport = () => {
    setPickedBackup(null)
    setImportUnlockMode('passphrase')
    setImportPass('')
    setImportRecoveryKey('')
    setImportPreview(null)
    setImportError(null)
  }

  return (
    <SettingsGroup title={t('syncBackup.backupFileSection')}>
      {notice && (
        <p role="status" className="text-xs text-muted-foreground">{notice}</p>
      )}
      {importError != null && pickedBackup === null && <ErrorNotice message={errorText(importError)} />}
      <SettingsRow label={t('syncBackup.backupAllLabel')} description={t('syncBackup.backupAllDesc')}>
        <div className="flex items-center gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={exportBackupMutation.isPending}
            onClick={() => {
              setExportError(null)
              setExportDialogOpen(true)
            }}
          >
            {t('syncBackup.exportShortButton')}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={pickBackupMutation.isPending}
            onClick={() => pickBackupMutation.mutate()}
          >
            {t('syncBackup.restoreShortButton')}
          </Button>
        </div>
      </SettingsRow>

      <Dialog
        open={exportDialogOpen}
        onOpenChange={(open) => {
          if (!open && !exportBackupMutation.isPending) {
            setExportDialogOpen(false)
            setExportPass('')
            setExportPassConfirm('')
            setExportIncludeSecrets(false)
            setExportError(null)
          }
        }}
      >
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{t('syncBackup.exportBackupLabel')}</DialogTitle>
            <DialogDescription>{t('syncBackup.exportDialogDesc')}</DialogDescription>
          </DialogHeader>
          <div className="flex flex-col gap-3">
            {exportError != null && <ErrorNotice message={errorText(exportError)} />}
            <Input
              type="password"
              value={exportPass}
              placeholder={t('syncBackup.backupPassphrasePlaceholder')}
              autoComplete="off"
              onChange={(e) => setExportPass(e.target.value)}
            />
            <Input
              type="password"
              value={exportPassConfirm}
              placeholder={t('syncBackup.confirmPassphrasePlaceholder')}
              autoComplete="off"
              onChange={(e) => setExportPassConfirm(e.target.value)}
            />
            <label className="flex items-start gap-2 text-xs">
              <Checkbox
                checked={exportIncludeSecrets}
                onCheckedChange={(checked) => setExportIncludeSecrets(checked === true)}
              />
              <span className="leading-relaxed text-muted-foreground">
                {t('syncBackup.exportIncludeSecrets')}
              </span>
            </label>
          </div>
          <DialogFooter>
            <Button
              type="button"
              variant="ghost"
              disabled={exportBackupMutation.isPending}
              onClick={() => {
                setExportDialogOpen(false)
                setExportPass('')
                setExportPassConfirm('')
                setExportIncludeSecrets(false)
                setExportError(null)
              }}
            >
              {t('syncBackup.cancel')}
            </Button>
            <Button
              type="button"
              disabled={exportBackupMutation.isPending || exportPass.length === 0 || exportPass !== exportPassConfirm}
              onClick={() => exportBackupMutation.mutate()}
            >
              {t('syncBackup.exportBackupButton')}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog
        open={pickedBackup !== null}
        onOpenChange={(open) => {
          if (!open && !previewBackupMutation.isPending && !importBackupMutation.isPending) closeImport()
        }}
      >
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{t('syncBackup.importBackupLabel')}</DialogTitle>
            <DialogDescription>
              {pickedBackup
                ? t('syncBackup.importFileMeta', {
                    name: pickedBackup.fileName,
                    size: formatByteSize(pickedBackup.sizeBytes),
                  })
                : ''}
            </DialogDescription>
          </DialogHeader>
          {importError != null && <ErrorNotice message={errorText(importError)} />}
          {!importPreview ? (
            <div className="flex flex-col gap-3">
              <SettingsSegmentedControl
                ariaLabel={t('syncBackup.unlockModeLabel')}
                value={importUnlockMode}
                options={[
                  { value: 'passphrase', label: t('syncBackup.passphraseLabel') },
                  { value: 'recoveryKey', label: t('syncBackup.recoveryKey') },
                ]}
                onChange={(mode) => {
                  setImportUnlockMode(mode)
                  setImportError(null)
                }}
              />
              {importUnlockMode === 'passphrase' ? (
                <Input
                  type="password"
                  value={importPass}
                  placeholder={t('syncBackup.backupPassphrasePlaceholder')}
                  autoComplete="off"
                  onChange={(e) => setImportPass(e.target.value)}
                />
              ) : (
                <textarea
                  aria-label={t('syncBackup.recoveryKey')}
                  value={importRecoveryKey}
                  placeholder={t('syncBackup.recoveryKeyPlaceholder')}
                  autoComplete="off"
                  spellCheck={false}
                  rows={3}
                  className="w-full resize-none rounded-lg border border-input bg-transparent px-3 py-2 font-mono text-[13px] leading-relaxed outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50"
                  onChange={(e) => setImportRecoveryKey(e.target.value)}
                />
              )}
            </div>
          ) : (
            <div className="flex flex-col gap-3 text-sm">
              <MergePreviewDetails preview={importPreview} />
              <SettingsSegmentedControl
                ariaLabel={t('syncBackup.mergeStrategyLabel')}
                value={importStrategy}
                options={[
                  { value: 'merge', label: t('syncBackup.strategyMerge') },
                  { value: 'preferRemote', label: t('syncBackup.strategyPreferRemote') },
                  { value: 'preferLocal', label: t('syncBackup.strategyPreferLocal') },
                ]}
                onChange={setImportStrategy}
              />
            </div>
          )}
          <DialogFooter>
            <Button
              type="button"
              variant="ghost"
              disabled={previewBackupMutation.isPending || importBackupMutation.isPending}
              onClick={closeImport}
            >
              {t('syncBackup.cancel')}
            </Button>
            {!importPreview ? (
              <Button
                type="button"
                disabled={
                  previewBackupMutation.isPending ||
                  (importUnlockMode === 'recoveryKey'
                    ? importRecoveryKey.trim().length === 0
                    : importPass.length === 0)
                }
                onClick={() => previewBackupMutation.mutate()}
              >
                {t('syncBackup.decryptPreviewButton')}
              </Button>
            ) : (
              <Button
                type="button"
                disabled={importBackupMutation.isPending}
                onClick={() => importBackupMutation.mutate()}
              >
                {t('syncBackup.confirmImportButton')}
              </Button>
            )}
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </SettingsGroup>
  )
}
