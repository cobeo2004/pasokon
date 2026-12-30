// What is wrong with the New computer form (plan section 8). Pure. It is told only whether there is a
// token, never the token.

export type Where = 'docker' | 'remote'
export type FieldName = 'name' | 'address' | 'token'
export type FormValues = { name: string; where: Where; address: string; hasToken: boolean }
export type FormErrors = Partial<Record<FieldName, string>>

export const NAME_LIMIT = 60
const FIELDS: readonly FieldName[] = ['name', 'address', 'token']
/** The only hosts plain http may go to: this Mac. */
const THIS_MAC = new Set(['localhost', '127.0.0.1', '[::1]'])

const BAD_ADDRESS = 'Enter an address that starts with https://. http:// works only for this Mac.'
const EXTRA_PARTS = 'Remove everything but the address, such as names, passwords or anything after ? or #.'

function addressError(text: string): string | null {
  let url: URL
  try {
    url = new URL(text.trim())
  } catch {
    return BAD_ADDRESS
  }
  const secure = url.protocol === 'https:' || (url.protocol === 'http:' && THIS_MAC.has(url.hostname))
  if (!secure) return BAD_ADDRESS
  // `href` keeps a lone ? or #, which `search` and `hash` leave out.
  return url.username || url.password || /[?#]/.test(url.href) ? EXTRA_PARTS : null
}

export function formErrors({ name, where, address, hasToken }: FormValues): FormErrors {
  const errors: FormErrors = {}
  const length = name.trim().length
  if (length === 0) errors.name = 'Give it a name.'
  else if (length > NAME_LIMIT) errors.name = `Use at most ${NAME_LIMIT} characters.`
  if (where === 'docker') return errors
  const bad = addressError(address)
  if (bad) errors.address = bad
  if (!hasToken) errors.token = 'Enter the token.'
  return errors
}

export const firstBad = (errors: FormErrors): FieldName | null => FIELDS.find((field) => errors[field]) ?? null
