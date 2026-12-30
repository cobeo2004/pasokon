import { selectSpace } from '../src/ui/core/store.ts'
import { startPage } from './page.ts'

startPage('panel', selectSpace, () => 'No computer to show.')
