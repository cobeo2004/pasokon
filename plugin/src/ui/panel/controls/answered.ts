// A request that answers a failure instead of throwing, so each part has one way to hear of one.

import type { Result } from '../../../protocol.ts'
import { errorText, fail } from '../../core/result.ts'

export const answered = <T>(answer: Promise<Result<T>>): Promise<Result<T>> =>
  answer.catch(() => fail<T>('backend_failed', errorText('backend_failed')))
