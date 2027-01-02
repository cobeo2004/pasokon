// The requests for saved logins and keys. Nothing is behind them yet.

import { notYet } from './input.ts'

export function createVaultRequests() {
  return {
    list: async () => notYet(),
    save: async () => notYet(),
    delete: async () => notYet(),
    answer: async () => notYet(),
    revoke: async () => notYet(),
    leftOver: async () => notYet()
  }
}
