import { page } from './main'

if (!page().includes('Save')) throw new Error('the page has no button')
