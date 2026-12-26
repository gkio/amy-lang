import { page } from './main.ts'

if (!page().includes('Save')) throw new Error('the page has no button')
