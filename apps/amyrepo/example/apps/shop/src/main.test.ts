import { page } from './main'

if (!page().includes('/pay')) throw new Error('the page has no button')
