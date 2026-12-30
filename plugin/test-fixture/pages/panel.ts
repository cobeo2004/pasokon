import { selectSpace } from '../../src/ui/core/state/store.ts'
import { startPage } from './page.ts'

startPage('panel', selectSpace, () => 'No computer to show.')
