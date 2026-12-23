import { t } from '@/i18n'
import { generateHTML, mergeAttributes, Node, type EditorOptions } from '@tiptap/core'
import HardBreak from '@tiptap/extension-hard-break'
import Link from '@tiptap/extension-link'
import { Markdown } from '@tiptap/markdown'
import { DOMParser, Fragment, Slice } from '@tiptap/pm/model'
import { Plugin } from '@tiptap/pm/state'
import StarterKit from '@tiptap/starter-kit'
import { InlineImageNode, type InlineImageController } from './inline-image'
import { isMailColor, isMailFirstIndent, isMailFont, isMailFontSize, isMailHighlight, isMailTextAlign, MAIL_FIRST_INDENT, parseMailIndent } from './mail-body-format'
import { MailBlockIndent, MailCodeBlock, MailListIndent, MailTextAlignment, MailTextColor, MailTextFont, MailTextHighlight, MailTextSize } from './mail-body-format-extensions'
import { FilledVariableMark, LinkedVariableMark, TemplateVariableNode, type VariableHost } from './template-variable-node'
import { cleanFallback, isTemplateVariable } from './template-variables'

/** Keep the editing schema in step with the core's outgoing HTML whitelist. */
export function allowedMailLink(value: string): boolean {
  if (!/^(https?:\/\/|mailto:)/i.test(value) || Array.from(value).some((character) => character.charCodeAt(0) <= 32 || character.charCodeAt(0) === 127)) return false
  try {
    const url = new URL(value)
    return url.protocol === 'mailto:' ? url.pathname.length > 0 : url.hostname.length > 0
  } catch {
    return false
  }
}

// HardBreak's default Mod-Enter would consume the composer's send shortcut.
const MailHardBreak = HardBreak.extend({
  addKeyboardShortcuts() {
    return { 'Shift-Enter': () => this.editor.commands.setHardBreak() }
  },
})

/** Controlled editable container for an email signature block (`<div data-lettai-signature="...">`). */
export const SignatureBlock = Node.create({
  name: 'signatureBlock',
  group: 'block',
  content: 'block+',
  defining: true,
  isolating: false,
  addAttributes() {
    return {
      signatureId: {
        default: '',
        parseHTML: (element) => element.getAttribute('data-lettai-signature') ?? '',
        renderHTML: (attributes) => ({ 'data-lettai-signature': String(attributes.signatureId ?? '') }),
      },
      // The backend writes how the signature is authored. Keep it across a parse/render round trip so
      // saving a draft from the rich editor does not downgrade a source signature; absent means visual.
      signatureMode: {
        default: 'visual',
        parseHTML: (element) => (element.getAttribute('data-lettai-signature-mode') === 'source' ? 'source' : 'visual'),
        renderHTML: (attributes) => (attributes.signatureMode === 'source' ? { 'data-lettai-signature-mode': 'source' } : {}),
      },
    }
  },
  parseHTML() {
    return [{
      tag: 'div[data-lettai-signature]',
      // A source signature is the read-only atom below. It never enters the editable schema, where
      // Tiptap would rewrite its tables and inline styles into ordinary paragraphs and marks.
      getAttrs: (element) => (element.getAttribute('data-lettai-signature-mode') === 'source' ? false : null),
    }]
  },
  renderHTML({ HTMLAttributes }) {
    return ['div', mergeAttributes(HTMLAttributes), 0]
  },
})

export type SourceSignatureOptions = { controller: InlineImageController | null }

/**
 * Re-apply every inline style through the CSSOM. The packaged app's CSP allows only `style-src
 * 'self'` (desktop/tauri.conf.json), which blocks a `style` attribute parsed from markup but not
 * properties assigned through `element.style` — React's `style` prop depends on the same rule.
 * Without this pass a source signature would lose its colors and spacing in the app while the
 * sent copy kept them.
 */
function reapplyInlineStyles(root: HTMLElement) {
  for (const element of Array.from(root.querySelectorAll<HTMLElement>('[style]'))) {
    const cssText = element.getAttribute('style') ?? ''
    element.removeAttribute('style')
    element.style.cssText = cssText
  }
}

/**
 * The `<div data-lettai-signature-mode="source">` element for a node, contents included.
 * This element is what `getHTML()` and clipboard copy serialize, so its markup stays verbatim.
 * The node view below paints the copy that is actually displayed and applies the CSP-proof
 * styles there (see `reapplyInlineStyles`).
 */
function sourceSignatureElement(signatureId: unknown, html: unknown): HTMLElement {
  const dom = document.createElement('div')
  dom.setAttribute('data-lettai-signature', String(signatureId ?? ''))
  dom.setAttribute('data-lettai-signature-mode', 'source')
  // The core already cleaned this fragment with the signature profile. Assigning it through
  // innerHTML does not execute script elements, and the atom is never editable. (Inline event
  // handler attributes could still fire, which is what filterClipboardHtml strips for pasted copy.)
  dom.innerHTML = String(html ?? '')
  return dom
}

/**
 * A signature written as HTML source, shown as one read-only atom. Its markup is kept verbatim:
 * tables, `font`/`center` and controlled inline styles never pass through the rich-text schema.
 * The block can be selected, deleted or replaced as a whole, not edited inside.
 */
export const SourceSignatureBlock = Node.create<SourceSignatureOptions>({
  name: 'sourceSignatureBlock',
  group: 'block',
  atom: true,
  selectable: true,
  draggable: false,
  addOptions() {
    return { controller: null }
  },
  addAttributes() {
    return {
      signatureId: {
        default: '',
        parseHTML: (element) => element.getAttribute('data-lettai-signature') ?? '',
        renderHTML: () => ({}),
      },
      mode: {
        default: 'source',
        parseHTML: () => 'source',
        renderHTML: () => ({}),
      },
      html: {
        default: '',
        parseHTML: (element) => element.innerHTML,
        renderHTML: () => ({}),
      },
    }
  },
  parseHTML() {
    // Higher priority than SignatureBlock, and only the exact source spelling.
    return [{ tag: 'div[data-lettai-signature][data-lettai-signature-mode="source"]', priority: 60 }]
  },
  renderHTML({ node }) {
    return sourceSignatureElement(node.attrs.signatureId, node.attrs.html)
  },
  addNodeView() {
    const controller = this.options.controller
    return ({ node }) => {
      let current = node
      // Bumped on every repaint so a slow preview never lands in a newer block.
      let token = 0
      const dom = document.createElement('div')
      dom.className = 'mail-source-signature'

      // `cid:` references resolve to the draft's inline attachments, exactly like the body's own images.
      const hydrateImages = () => {
        const mine = ++token
        if (!controller) return
        for (const image of Array.from(dom.querySelectorAll<HTMLImageElement>('img[src^="cid:"]'))) {
          const cid = (image.getAttribute('src') ?? '').slice('cid:'.length)
          if (!controller.has(cid)) continue
          void controller.load(cid).then((url) => {
            if (mine !== token || !url) return
            image.setAttribute('src', url)
          })
        }
      }
      const paint = () => {
        dom.setAttribute('data-lettai-signature', String(current.attrs.signatureId ?? ''))
        dom.setAttribute('data-lettai-signature-mode', 'source')
        dom.innerHTML = String(current.attrs.html ?? '')
        // Repaint rebuilds the markup, so the CSP-proof styles have to be re-applied too.
        reapplyInlineStyles(dom)
        hydrateImages()
      }
      paint()
      const unsubscribe = controller?.subscribe(paint)

      return {
        dom,
        update(next) {
          if (next.type !== current.type) return false
          const changed = next.attrs.signatureId !== current.attrs.signatureId || next.attrs.html !== current.attrs.html
          current = next
          if (changed) paint()
          return true
        },
        selectNode() { dom.classList.add('ProseMirror-selectednode') },
        deselectNode() { dom.classList.remove('ProseMirror-selectednode') },
        ignoreMutation: () => true,
        destroy() {
          token += 1
          unsubscribe?.()
        },
      }
    }
  },
})

const MailLink = Link.extend({
  addAttributes() {
    return { href: { default: null } }
  },
  parseMarkdown(token, helpers) {
    const content = helpers.parseInline(token.tokens || [])
    return allowedMailLink(token.href ?? '') ? helpers.applyMark('link', content, { href: token.href }) : content
  },
}).configure({
  openOnClick: false,
  autolink: true,
  linkOnPaste: true,
  markdownLinks: true,
  defaultProtocol: 'https',
  HTMLAttributes: { target: null, rel: null, class: null },
  isAllowedUri: allowedMailLink,
  shouldAutoLink: allowedMailLink,
})

/**
 * Clipboard HTML is never mounted. Remove active content and incidental
 * attributes before ProseMirror parses it into the small editing schema.
 * Common webpage formatting is translated into the existing marks (palette
 * color, highlight, font, size, bold, italic, underline, strike, alignment);
 * the raw `style` attribute is never kept. The core sanitizes every save.
 */
export function filterClipboardHtml(html: string): string {
  // A template's inert document never loads image/iframe resources while we
  // inspect them; DOMParser.parseFromString can fetch those before filtering.
  const template = document.createElement('template')
  template.innerHTML = html
  template.content.querySelectorAll('script,style,iframe,object,embed,svg,math,template,noscript,video,audio,source,link,meta').forEach((element) => element.remove())
  // Images are not mounted. A cid image stays; anything else becomes a marker the
  // host can replace with a stored inline image. Remote pictures are never fetched.
  let pasteImage = 0
  const gaps = new Map<Element, { top: number, bottom: number }>()
  for (const image of template.content.querySelectorAll('img')) {
    const src = image.getAttribute('src')?.trim() ?? ''
    if (/^cid:\S+$/i.test(src)) continue
    pasteImage += 1
    const alt = cleanPastedText(image.getAttribute('alt') ?? '').slice(0, 200)
    const marker = image.ownerDocument.createElement('img')
    // Not a real Content-ID. The host replaces it after storing the bytes; the core drops it if that never happens.
    marker.setAttribute('src', pasteImageCid(pasteImage))
    if (alt) marker.setAttribute('alt', alt)
    image.replaceWith(marker)
  }
  // Children first, so a leaf div becomes a paragraph before its parent is judged.
  // Elements inside a template's document fragment are not connected, so this
  // must not skip them. The list is static; renamed nodes are simply not visited again.
  for (const original of Array.from(template.content.querySelectorAll('*')).reverse()) {
    const element = normalizePastedElement(original)
    const style = readStyle(element.getAttribute('style'))
    const href = element.tagName === 'A' ? element.getAttribute('href') : null
    const image = element.tagName === 'IMG' ? cidImageAttributes(element) : null
    const start = element.tagName === 'OL' ? element.getAttribute('start') : null
    if (/^(P|H[1-3])$/.test(element.tagName)) gaps.set(element, marginEdges(style))
    const alignment = pastedAlignment(element, style)
    const indent = /^(P|H[1-3])$/.test(element.tagName) && !element.closest('li') ? parseMailIndent(element.getAttribute('data-indent')) : null
    const firstIndent = element.tagName === 'P' && !element.closest('li') ? element.getAttribute('data-first-indent') : null
    // A copied variable chip stays a chip (only the fixed keys); anything else in a span is just text. A filled
    // value stays tied to its variable only while the text is still the recorded one.
    const variable = element.tagName === 'SPAN' ? element.getAttribute('data-lettai-var') : null
    const recorded = variable ? element.getAttribute('data-lettai-value') : null
    const value = recorded !== null && recorded === (element.textContent ?? '') ? recorded : null
    const fallback = variable ? element.getAttribute('data-fallback') : null
    const color = pastedColor(element, style)
    const highlight = pastedHighlight(element, style)
    const font = pastedFont(element, style)
    const size = pastedSize(element, style)
    const bold = isBold(style.get('font-weight')) && !/^(B|STRONG|H[1-6])$/.test(element.tagName)
    const italic = isItalic(style.get('font-style')) && element.tagName !== 'I' && element.tagName !== 'EM'
    const underline = hasDecoration(style, 'underline') && element.tagName !== 'U'
    const strike = hasDecoration(style, 'line-through') && !/^(S|DEL|STRIKE)$/.test(element.tagName)
    for (const attribute of Array.from(element.attributes)) element.removeAttribute(attribute.name)
    if (href && allowedMailLink(href.trim())) element.setAttribute('href', href.trim())
    if (image) {
      element.setAttribute('src', image.src)
      if (image.alt) element.setAttribute('alt', image.alt)
      if (image.width) element.setAttribute('width', image.width)
      if (image.height) element.setAttribute('height', image.height)
    }
    if (start && /^-?\d+$/.test(start) && Number.isSafeInteger(Number(start))) element.setAttribute('start', String(Number(start)))
    if (alignment) element.setAttribute('data-align', alignment)
    if (indent !== null) element.setAttribute('data-indent', String(indent))
    if (isMailFirstIndent(firstIndent)) element.setAttribute('data-first-indent', MAIL_FIRST_INDENT)
    if (isTemplateVariable(variable)) {
      element.setAttribute('data-lettai-var', variable)
      if (value !== null) element.setAttribute('data-lettai-value', value)
      const cleaned = cleanFallback(fallback ?? '')
      if (cleaned) element.setAttribute('data-fallback', cleaned)
    }
    const inline: Record<string, string> = {}
    if (color) inline['data-color'] = color
    if (font) inline['data-font'] = font
    if (size) inline['data-size'] = size
    if (element.tagName === 'SPAN') {
      for (const [name, attr] of Object.entries(inline)) element.setAttribute(name, attr)
      for (const name of Object.keys(inline)) delete inline[name]
    }
    if (element.tagName === 'MARK' && highlight) element.setAttribute('data-highlight', highlight)
    // Wrapping a container would put a span around real paragraphs and drop them.
    const wrapsBlock = [...element.children].some((child) => PASTE_BLOCKS.has(child.tagName))
    const wraps: { tag: string; attrs?: Record<string, string> }[] = []
    if (!wrapsBlock) {
      if (Object.keys(inline).length > 0) wraps.push({ tag: 'span', attrs: inline })
      if (highlight && element.tagName !== 'MARK') wraps.push({ tag: 'mark', attrs: { 'data-highlight': highlight } })
      if (strike) wraps.push({ tag: 's' })
      if (underline) wraps.push({ tag: 'u' })
      if (italic) wraps.push({ tag: 'em' })
      if (bold) wraps.push({ tag: 'strong' })
    }
    for (const wrap of wraps.reverse()) wrapChildren(element, wrap.tag, wrap.attrs)
  }
  insertPasteGaps(template.content, gaps)
  return template.innerHTML
}

/** Placeholder Content-ID for one picture in a paste. It is not a stored attachment. */
export function pasteImageCid(index: number): string {
  return `cid:lettai-paste-${index}@paste.local`
}

export function pasteImageIndex(cid: string): number | null {
  const match = /^lettai-paste-(\d+)@paste\.local$/.exec(cid)
  if (!match) return null
  const index = Number(match[1])
  return Number.isSafeInteger(index) && index > 0 ? index : null
}

const PASTE_BLOCK_GAP = 8

function cleanPastedText(value: string): string {
  let out = ''
  for (const char of value) if (char.charCodeAt(0) >= 32) out += char
  return out
}

function cidImageAttributes(element: Element): { src: string, alt: string, width: string | null, height: string | null } | null {
  const src = element.getAttribute('src')?.trim() ?? ''
  if (!/^cid:\S+$/i.test(src)) return null
  const alt = cleanPastedText(element.getAttribute('alt') ?? '').slice(0, 200)
  const edge = (name: string) => {
    const value = element.getAttribute(name)?.trim() ?? ''
    return /^\d{1,5}$/.test(value) && Number(value) > 0 ? value : null
  }
  return { src, alt, width: edge('width'), height: edge('height') }
}

function insertPasteGaps(root: ParentNode, gaps: Map<Element, { top: number, bottom: number }>) {
  let previousBottom = 0
  for (const block of root.querySelectorAll('p, h1, h2, h3')) {
    if (block.closest('li')) { previousBottom = 0; continue }
    const gap = gaps.get(block)
    if (!gap) { previousBottom = 0; continue }
    const space = Math.max(gap.top, previousBottom)
    if (space >= PASTE_BLOCK_GAP && !isBlankParagraph(block.previousElementSibling)) block.before(block.ownerDocument.createElement('p'))
    previousBottom = gap.bottom
  }
}

function isBlankParagraph(element: Element | null): boolean {
  return element?.tagName === 'P' && element.children.length === 0 && (element.textContent ?? '') === ''
}

function marginEdges(style: Map<string, string>): { top: number, bottom: number } {
  const parts = (style.get('margin') ?? '').split(/\s+/).filter(Boolean).map((part) => cssLength(part))
  let top = 0
  let bottom = 0
  if (parts.length >= 1 && parts[0] != null) top = bottom = parts[0]
  if (parts.length >= 3 && parts[2] != null) bottom = parts[2]
  if (parts.length === 4 && parts[0] != null) top = parts[0]
  const explicitTop = cssLength(style.get('margin-top'))
  const explicitBottom = cssLength(style.get('margin-bottom'))
  if (explicitTop != null) top = explicitTop
  if (explicitBottom != null) bottom = explicitBottom
  return { top, bottom }
}

function cssLength(value: string | undefined): number | null {
  if (!value) return null
  const match = /^([\d.]+)(px|em|rem)?$/.exec(value.trim())
  if (!match) return null
  const amount = Number(match[1])
  if (!Number.isFinite(amount)) return null
  const unit = match[2] ?? 'px'
  return unit === 'em' || unit === 'rem' ? amount * 16 : amount
}

const PASTE_LEAF_BLOCKS = new Set(['DIV', 'SECTION', 'ARTICLE', 'HEADER', 'FOOTER', 'ASIDE', 'NAV', 'TD', 'TH', 'FIGCAPTION', 'CENTER'])
const PASTE_BLOCKS = new Set([...PASTE_LEAF_BLOCKS, 'ADDRESS', 'BLOCKQUOTE', 'DL', 'FIELDSET', 'FIGURE', 'FORM', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'HR', 'LI', 'MAIN', 'OL', 'P', 'PRE', 'TABLE', 'UL', 'TR'])

/** Turn webpage blocks the schema does not know into paragraphs and headings it does. */
function normalizePastedElement(element: Element): Element {
  const tag = element.tagName
  if (tag === 'H4' || tag === 'H5' || tag === 'H6') return renameElement(element, 'h3')
  if (tag === 'FONT') return renameElement(element, 'span')
  if (element.hasAttribute('data-lettai-signature') || !PASTE_LEAF_BLOCKS.has(tag)) return element
  if ([...element.children].some((child) => PASTE_BLOCKS.has(child.tagName))) return element
  const hasContent = [...element.childNodes].some((node) => node.nodeType === globalThis.Node.ELEMENT_NODE || (node.textContent ?? '').trim().length > 0)
  if (!hasContent) return element
  const next = renameElement(element, 'p')
  if (tag === 'CENTER' && !next.getAttribute('align') && !/text-align\s*:/i.test(next.getAttribute('style') ?? '')) next.setAttribute('align', 'center')
  return next
}

function renameElement(element: Element, tag: string): Element {
  if (element.tagName === tag.toUpperCase()) return element
  const next = element.ownerDocument.createElement(tag)
  for (const attribute of Array.from(element.attributes)) next.setAttribute(attribute.name, attribute.value)
  while (element.firstChild) next.appendChild(element.firstChild)
  element.replaceWith(next)
  return next
}

function wrapChildren(element: Element, tag: string, attrs?: Record<string, string>) {
  if (!element.firstChild) return
  const wrapper = element.ownerDocument.createElement(tag)
  if (attrs) for (const [name, value] of Object.entries(attrs)) wrapper.setAttribute(name, value)
  while (element.firstChild) wrapper.appendChild(element.firstChild)
  element.appendChild(wrapper)
}

function readStyle(value: string | null): Map<string, string> {
  const style = new Map<string, string>()
  if (!value) return style
  for (const declaration of value.split(';')) {
    const split = declaration.indexOf(':')
    if (split <= 0) continue
    const property = declaration.slice(0, split).trim().toLowerCase()
    const raw = declaration.slice(split + 1).replace(/!important/gi, '').trim().toLowerCase()
    if (!property || !raw || /url\s*\(|expression\s*\(|var\s*\(|-moz-binding/i.test(raw)) continue
    style.set(property, raw)
  }
  return style
}

function pastedAlignment(element: Element, style: Map<string, string>): 'center' | 'right' | null {
  if (!/^(P|H[1-3])$/.test(element.tagName)) return null
  const fromStyle = style.get('text-align')
  if (fromStyle) return fromStyle === 'center' || fromStyle === 'right' ? fromStyle : null
  const data = element.getAttribute('data-align')
  if (isMailTextAlign(data)) return data
  const align = element.getAttribute('align')?.trim().toLowerCase()
  return align === 'center' || align === 'right' ? align : null
}

function styleOrData(style: Map<string, string>, property: string, data: string | null, accept: (value: string) => boolean): string | null {
  if (style.has(property)) return null
  const name = data?.trim().toLowerCase() ?? ''
  return accept(name) ? name : null
}

function pastedColor(element: Element, style: Map<string, string>): string | null {
  const fromStyle = nearestColor(style.get('color'), TEXT_COLOR_SAMPLES, NAMED_TEXT_COLORS, 80, false)
  if (style.has('color')) return fromStyle
  const fromAttr = nearestColor(element.getAttribute('color')?.trim().toLowerCase(), TEXT_COLOR_SAMPLES, NAMED_TEXT_COLORS, 80, false)
  if (fromAttr) return fromAttr
  return styleOrData(style, 'color', element.getAttribute('data-color'), isMailColor)
}

function pastedHighlight(element: Element, style: Map<string, string>): string | null {
  const property = style.has('background-color') ? 'background-color' : 'background'
  const fromStyle = nearestColor(style.get(property), HIGHLIGHT_SAMPLES, NAMED_HIGHLIGHTS, 120, true)
  if (style.has(property)) return fromStyle
  return styleOrData(style, property, element.getAttribute('data-highlight'), isMailHighlight)
}

function pastedFont(element: Element, style: Map<string, string>): string | null {
  const fromStyle = nearestFont(style.get('font-family'))
  if (style.has('font-family')) return fromStyle
  const fromFace = nearestFont(element.getAttribute('face') ?? undefined)
  if (fromFace) return fromFace
  return styleOrData(style, 'font-family', element.getAttribute('data-font'), isMailFont)
}

function pastedSize(element: Element, style: Map<string, string>): string | null {
  const fromStyle = nearestSize(style.get('font-size'))
  if (style.has('font-size')) return fromStyle
  return styleOrData(style, 'font-size', element.getAttribute('data-size'), isMailFontSize)
}

function isBold(value: string | undefined): boolean {
  if (!value) return false
  if (value === 'bold' || value === 'bolder') return true
  const weight = Number(value)
  return Number.isFinite(weight) && weight >= 600
}

function isItalic(value: string | undefined): boolean {
  return value === 'italic' || value === 'oblique'
}

function hasDecoration(style: Map<string, string>, name: string): boolean {
  return `${style.get('text-decoration') ?? ''} ${style.get('text-decoration-line') ?? ''}`.split(/\s+/).includes(name)
}

type Rgb = { r: number; g: number; b: number; a: number }

const NAMED_COLORS: Record<string, string> = {
  black: '#000000', white: '#ffffff', red: '#ff0000', green: '#008000', blue: '#0000ff',
  gray: '#808080', grey: '#808080', orange: '#ffa500', yellow: '#ffff00', purple: '#800080',
  pink: '#ffc0cb', teal: '#008080', navy: '#000080', maroon: '#800000', olive: '#808000',
  lime: '#00ff00', aqua: '#00ffff', fuchsia: '#ff00ff', silver: '#c0c0c0',
}

// Light-theme samples, including both the editor swatch and the color written into sent mail.
const TEXT_COLOR_SAMPLES: [string, string][] = [
  ['gray', '#6b7280'], ['gray', '#808080'], ['red', '#dc2626'], ['red', '#ff0000'],
  ['orange', '#ea580c'], ['orange', '#c2410c'], ['orange', '#ffa500'],
  ['yellow', '#ca8a04'], ['yellow', '#a16207'], ['yellow', '#ffff00'],
  ['green', '#16a34a'], ['green', '#15803d'], ['green', '#008000'],
  ['blue', '#2563eb'], ['blue', '#0000ff'], ['purple', '#9333ea'], ['purple', '#800080'],
  ['pink', '#db2777'], ['pink', '#ffc0cb'],
]
const HIGHLIGHT_SAMPLES: [string, string][] = [
  ['gray', '#e5e7eb'], ['red', '#fecaca'], ['yellow', '#fef08a'], ['green', '#bbf7d0'], ['blue', '#bfdbfe'],
]

function parseColor(value: string | undefined): Rgb | null {
  if (!value) return null
  const raw = value.trim().toLowerCase()
  if (!raw || raw === 'transparent' || raw === 'inherit' || raw === 'currentcolor') return null
  const hex = raw.startsWith('#') ? raw : NAMED_COLORS[raw]
  if (hex?.startsWith('#')) {
    let digits = hex.slice(1)
    if (digits.length === 3 || digits.length === 4) digits = [...digits].map((character) => character + character).join('')
    if (digits.length !== 6 && digits.length !== 8) return null
    const rgb = Number.parseInt(digits.slice(0, 6), 16)
    const alpha = digits.length === 8 ? Number.parseInt(digits.slice(6, 8), 16) / 255 : 1
    return { r: (rgb >> 16) & 255, g: (rgb >> 8) & 255, b: rgb & 255, a: alpha }
  }
  const match = /^rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)\s*(?:,\s*([\d.]+)\s*)?\)$/.exec(raw)
  if (!match) return null
  const channels = [match[1], match[2], match[3]].map(Number)
  if (channels.some((channel) => !Number.isFinite(channel) || channel < 0 || channel > 255)) return null
  const alpha = match[4] === undefined ? 1 : Number(match[4])
  if (!Number.isFinite(alpha)) return null
  return { r: channels[0], g: channels[1], b: channels[2], a: alpha }
}

const NAMED_TEXT_COLORS: Record<string, string> = {
  red: 'red', blue: 'blue', green: 'green', gray: 'gray', grey: 'gray',
  orange: 'orange', yellow: 'yellow', purple: 'purple', pink: 'pink',
}
const NAMED_HIGHLIGHTS: Record<string, string> = {
  red: 'red', yellow: 'yellow', green: 'green', blue: 'blue', gray: 'gray', grey: 'gray',
}

function nearestColor(value: string | undefined, samples: [string, string][], names: Record<string, string>, limit: number, rejectNearWhite: boolean): string | null {
  const named = value ? names[value.trim().toLowerCase()] : undefined
  if (named) return named
  const color = parseColor(value)
  if (!color || color.a < 0.5) return null
  if (rejectNearWhite && color.r >= 248 && color.g >= 248 && color.b >= 248) return null
  let best: string | null = null
  let bestDistance = Infinity
  for (const [name, hex] of samples) {
    const sample = parseColor(hex)
    if (!sample) continue
    const distance = Math.hypot(color.r - sample.r, color.g - sample.g, color.b - sample.b)
    if (distance < bestDistance) {
      bestDistance = distance
      best = name
    }
  }
  return bestDistance <= limit ? best : null
}

const FONT_KEYS: Record<string, string> = {
  mono: 'mono', monospace: 'mono', menlo: 'mono', consolas: 'mono', courier: 'mono', 'courier new': 'mono', 'sf mono': 'mono', sfmono: 'mono',
  kai: 'kai', kaiti: 'kai', stkaiti: 'kai', 'kaiti sc': 'kai', '楷体': 'kai',
  georgia: 'georgia',
  times: 'times', 'times new roman': 'times',
  verdana: 'verdana', geneva: 'verdana',
  arial: 'arial', helvetica: 'arial', 'helvetica neue': 'arial',
  serif: 'serif', songti: 'serif', simsun: 'serif', 'songti sc': 'serif', 'noto serif cjk sc': 'serif', '宋体': 'serif',
  sans: 'sans', 'sans-serif': 'sans', 'pingfang sc': 'sans', 'microsoft yahei': 'sans', 'segoe ui': 'sans', '-apple-system': 'sans', blinkmacsystemfont: 'sans', 'system-ui': 'sans',
}

function nearestFont(value: string | undefined): string | null {
  if (!value) return null
  for (const part of value.split(',')) {
    const family = part.trim().replace(/^['"]|['"]$/g, '').toLowerCase()
    const key = FONT_KEYS[family]
    if (!key) continue
    if (key === 'sans') return null
    return isMailFont(key) ? key : null
  }
  return null
}

function nearestSize(value: string | undefined): string | null {
  if (!value) return null
  const match = /^([\d.]+)\s*(px|pt|em|rem)?$/.exec(value.trim())
  if (!match) return null
  let px = Number(match[1])
  if (!Number.isFinite(px) || px <= 0) return null
  const unit = match[2] ?? 'px'
  if (unit === 'pt') px = px * 96 / 72
  if (unit === 'em' || unit === 'rem') px *= 16
  const sizes = [12, 14, 16, 18, 20, 24, 28]
  let best = sizes[0]
  let bestDistance = Infinity
  for (const size of sizes) {
    const distance = Math.abs(size - px)
    if (distance < bestDistance) {
      best = size
      bestDistance = distance
    }
  }
  if (bestDistance > 2 || best === 14) return null
  const name = String(best)
  return isMailFontSize(name) ? name : null
}

// The official extension supplies parsing/serialization, but no clipboard
// plugin. This bridge uses its parser and the same mail paste boundary as HTML.
const MailMarkdown = Markdown.extend({
  addProseMirrorPlugins() {
    const editor = this.editor
    return [new Plugin({
      props: {
        clipboardTextParser(text, _context, plain, view) {
          if (!plain) {
            const content = editor.markdown!.parse(text)
            if (content.content?.length) {
              const template = document.createElement('template')
              template.innerHTML = filterClipboardHtml(generateHTML(content, editor.extensionManager.baseExtensions))
              const slice = DOMParser.fromSchema(view.state.schema).parseSlice(template.content, { preserveWhitespace: 'full' })
              if (slice.size > 0) return slice
            }
          }
          // Keep the original plain-paste behavior and don't replace a selection
          // with nothing when Markdown only contains unsupported nodes.
          const paragraphs = text.split(/\r\n?|\n/).map((line) => view.state.schema.nodes.paragraph.create(null, line ? view.state.schema.text(line) : null))
          return Slice.maxOpen(Fragment.fromArray(paragraphs))
        },
      },
    })]
  },
})

/** `variables` sets how template variable chips behave here; without it they show but do nothing. */
export function mailEditorOptions(images: InlineImageController | null = null, variables: VariableHost | null = null): Partial<EditorOptions> {
  return {
    injectCSS: false,
    // Saved mail uses pre-wrap, so indentation, repeated spaces and tabs are
    // meaningful text. Do not collapse them when reopening a core-owned draft.
    parseOptions: { preserveWhitespace: 'full' },
    extensions: [
      StarterKit.configure({
        heading: { levels: [1, 2, 3] },
        code: {},
        codeBlock: false,
        horizontalRule: {},
        hardBreak: false,
        link: false,
        // These add no useful behavior to our text-only schema and the drop
        // cursor would draw an element with inline styles under the strict CSP.
        dropcursor: false,
        gapcursor: false,
        trailingNode: false,
      }),
      MailHardBreak,
      MailCodeBlock,
      MailListIndent,
      MailLink,
      // Before SignatureBlock: the source rule must win for its own blocks.
      SourceSignatureBlock.configure({ controller: images }),
      SignatureBlock,
      InlineImageNode.configure({ controller: images }),
      // Non-consuming span marks precede variable nodes/marks so a single span
      // carrying both formatting and variable attributes keeps every mark.
      MailTextAlignment,
      MailBlockIndent,
      MailTextColor,
      MailTextHighlight,
      MailTextFont,
      MailTextSize,
      TemplateVariableNode.configure({ host: variables }),
      FilledVariableMark,
      LinkedVariableMark,
      MailMarkdown,
    ],
    // Markdown has already been parsed. Don't reapply mark paste rules to its
    // output (for example, interpreting escaped emphasis a second time).
    enablePasteRules: false,
    editorProps: {
      attributes: { role: 'textbox', 'aria-label': t('composer:field.body'), 'aria-multiline': 'true', class: 'mail-body-content' },
      transformPastedHTML: filterClipboardHtml,
    },
  }
}
