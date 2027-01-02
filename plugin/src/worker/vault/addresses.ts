// Origins, hosts and header names into their one saved form.

export const hasControl = (text: string): boolean => /[\u0000-\u001F\u007F-\u009F]/.test(text)

const ORIGIN_FORBIDDEN = /[\s\u0000-\u001F\u007F-\u009F?#@\\*]/

/** One saved origin, or null when the text is not an allowed origin. */
export function normalizeOrigin(text: string): string | null {
  if (text.length === 0 || ORIGIN_FORBIDDEN.test(text)) return null
  let url: URL
  try {
    url = new URL(text)
  } catch {
    return null
  }
  if (url.username !== '' || url.password !== '') return null
  if (url.pathname !== '/' || url.search !== '' || url.hash !== '') return null
  // `%2A` and the wide star become one only here.
  if (url.hostname.length === 0 || url.hostname.endsWith('.') || url.hostname.includes('*')) return null
  if (url.protocol === 'https:') {
    // Any https host is allowed.
  } else if (url.protocol === 'http:') {
    if (url.hostname !== 'localhost' && url.hostname !== '127.0.0.1') return null
  } else {
    return null
  }
  return url.origin
}

const HOST_FORBIDDEN = /[\s\u0000-\u001F\u007F-\u009F/?#@\\*[\]]/

const isNumericAddress = (hostname: string): boolean =>
  hostname.startsWith('[') || hostname.includes(':') || /^[0-9.]+$/.test(hostname)

/** One saved host, or null when the text is not an allowed host. */
export function normalizeHost(text: string): string | null {
  if (text.length === 0 || HOST_FORBIDDEN.test(text)) return null
  let url: URL
  try {
    url = new URL('https://' + text)
  } catch {
    return null
  }
  if (url.username !== '' || url.password !== '') return null
  if (url.pathname !== '/' || url.search !== '' || url.hash !== '') return null
  const hostname = url.hostname
  if (hostname.length === 0 || hostname.endsWith('.') || hostname.includes('*')) return null
  if (hostname === 'localhost' || hostname.endsWith('.localhost')) return null
  if (isNumericAddress(hostname)) return null
  return url.host
}

const TOKEN = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/

const REFUSED_HEADERS: ReadonlySet<string> = new Set([
  'host',
  'content-length',
  'transfer-encoding',
  'connection',
  'cookie',
  'upgrade',
  'te',
  'trailer',
  'expect',
  'keep-alive'
])

/** A header name as the person wrote it, or null when it may not be sent. */
export function normalizeHeader(text: string): string | null {
  if (!TOKEN.test(text)) return null
  const lower = text.toLowerCase()
  if (REFUSED_HEADERS.has(lower) || lower.startsWith('proxy-')) return null
  return text
}

/** Visible ASCII without spaces, or empty. */
export const isVisibleAscii = (text: string): boolean => /^[\x21-\x7E]*$/.test(text)
