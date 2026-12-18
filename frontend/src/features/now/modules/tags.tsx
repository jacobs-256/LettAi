import { t } from '@/i18n'
import type { NowModule } from './types'
import { TagWeekView } from './tags-view'

/** Tagged mail from the last seven local days, most first. Not a thing to act on, so it stays in the review zone. */
export const tagsModule: NowModule = {
  id: 'tags',
  zone: 'review',
  hideable: true,
  fromOverview: true,
  title: () => t('now:tagWeek'),
  score: () => 95,
  signature: ({ tagWeek }) => tagWeek.map((tag) => `${tag.id}:${tag.count}`).join('|'),
  hasContent: ({ tagWeek }) => tagWeek.length > 0,
  render: ({ data, actions }) => (
    <TagWeekView tags={data.tagWeek} onOpenTag={(tagId) => actions.onSelectMailbox({ kind: 'tag', tagId })} />
  ),
}
