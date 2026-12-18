import { t } from '@/i18n'
import type { OverviewTagCount } from '@/generated/accounts'
import type { NowModule } from './types'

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

const FALLBACK = '#94a3b8'

function tagColor(color: string): string {
  return /^#[0-9a-f]{6}$/.test(color) ? color : FALLBACK
}

/** A wedge from `start` to `end` (radians, 0 at 3 o'clock, clockwise). A full turn is a circle. */
function wedge(start: number, end: number): string {
  const sweep = end - start
  if (sweep >= Math.PI * 2 - 0.0001) return ''
  const r = 46
  const c = 50
  const x1 = c + r * Math.cos(start)
  const y1 = c + r * Math.sin(start)
  const x2 = c + r * Math.cos(end)
  const y2 = c + r * Math.sin(end)
  const large = sweep > Math.PI ? 1 : 0
  return `M ${c} ${c} L ${x1} ${y1} A ${r} ${r} 0 ${large} 1 ${x2} ${y2} Z`
}

/** A pie of the week's tagged mail, largest first from the top. The name is untrusted text. */
export function TagWeekView({ tags, onOpenTag }: {
  tags: OverviewTagCount[]
  onOpenTag: (tagId: string) => void
}) {
  const total = tags.reduce((sum, tag) => sum + tag.count, 0) || 1
  let angle = -Math.PI / 2
  const slices = tags.map((tag) => {
    const start = angle
    const end = angle + (tag.count / total) * Math.PI * 2
    angle = end
    return { tag, start, end, color: tagColor(tag.color) }
  })
  return (
    <div className="flex items-start gap-4 px-3">
      <svg viewBox="0 0 100 100" className="size-28 shrink-0" aria-hidden>
        {slices.map(({ tag, start, end, color }) => {
          const path = wedge(start, end)
          return path
            ? (
              <path
                key={tag.id}
                d={path}
                fill={color}
                className="cursor-pointer stroke-background outline-none"
                strokeWidth="1.25"
                onClick={() => onOpenTag(tag.id)}
              />
            )
            : (
              <circle
                key={tag.id}
                cx="50"
                cy="50"
                r="46"
                fill={color}
                className="cursor-pointer"
                onClick={() => onOpenTag(tag.id)}
              />
            )
        })}
      </svg>
      <ul className="flex min-w-0 flex-1 flex-col">
        {slices.map(({ tag, color }) => (
          <li key={tag.id}>
            <button
              type="button"
              onClick={() => onOpenTag(tag.id)}
              className="flex w-full items-center gap-2 rounded-lg px-1.5 py-1 text-left text-sm outline-none hover:bg-foreground/5 focus-visible:ring-2 focus-visible:ring-ring"
            >
              <span aria-hidden className="size-2 shrink-0 rounded-full" style={{ backgroundColor: color }} />
              <span className="min-w-0 flex-1 truncate font-medium">{tag.name}</span>
              <span className="shrink-0 tabular-nums text-muted-foreground">{t('now:tagWeekCount', { count: tag.count })}</span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  )
}
