import { page } from './main.ts'

if (!page().includes('/pay')) throw new Error('the page has no button')
