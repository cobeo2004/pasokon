// The order computers are listed in: by name, and by id where two names match. Pure.

import type { Space } from '../../../protocol.ts'

type Named = Pick<Space, 'id' | 'name'>

export const byNameThenId = (a: Named, b: Named): number => a.name.localeCompare(b.name) || (a.id < b.id ? -1 : 1)
