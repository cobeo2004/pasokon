// The stand-in's requests for saved logins and keys: as pasokon's worker, nothing is here yet. A
// working stand-in comes with the pages.

import { fail } from '../../src/ui/core/result.ts'
import type { Answer } from './requests.ts'

export function registerVault(answer: Answer): void {
  const notYet = () => fail<never>('not_supported', "This isn't here yet.")
  answer('credential.list', notYet)
  answer('credential.save', notYet)
  answer('credential.delete', notYet)
  answer('credential.answer', notYet)
  answer('credential.revoke', notYet)
  answer('credential.leftOver', notYet)
}
