// An authenticator secret: base32, spaces allowed. The spaces are taken out before it is checked and
// before it is saved, so that the worker counts the same characters. The `=` at its end is padding,
// which the worker does not store.

import { VAULT_LIMITS } from '../../../protocol.ts'

export type TotpForm = 'right' | 'otpauth' | 'wrong'

export const withoutSpaces = (text: string): string => text.replace(/\s+/g, '')

export function totpForm(text: string): TotpForm {
  const secret = withoutSpaces(text)
  if (/^otpauth/i.test(secret)) return 'otpauth'
  const key = secret.replace(/=+$/, '')
  const fits = key.length >= VAULT_LIMITS.totpSecretMinChars && key.length <= VAULT_LIMITS.totpSecretMaxChars
  return fits && /^[A-Z2-7]+$/i.test(key) ? 'right' : 'wrong'
}
