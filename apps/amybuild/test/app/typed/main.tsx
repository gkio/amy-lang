import { render } from 'react'
import { App, type AppProps } from '@/app'
import { log } from './types.js'
import old, { code, said } from 'old'
import * as all from 'old'
import { both } from 'both'
import { inner } from 'both/lib/inner'
import data, { name } from './data.json'
import './main.scss'
import styles, { box } from './box.module.css'
import raw from './data.json?raw'
import address from './shape.ts?url'
import { full } from './shelf.js'

if (!full) throw new Error('what is it?')
const props: AppProps = { title: `${name} ${data.name}` }
window.log = [...log, old(), said, code, Object.keys(all).sort(), both, inner, import.meta.env.MODE, import.meta.env.VITE_OPEN, import.meta.env.HIDDEN ?? 'hidden',
  raw, address]
window.styles = { ...styles, box }
const pages = import.meta.glob<{ page: string }>(['./pages/**/*.{ts,js}', '!**/not.ts'])
const texts = import.meta.glob<string>('./pages/*.txt', { query: '?raw', import: 'default', eager: true })
window.pages = async () => [texts, ...await Promise.all(Object.entries(pages).map(async ([name, load]) => [name, (await load()).page]))]
declare global { interface Window { log: unknown[]; styles: Record<string, string>; pages: () => Promise<unknown[]>; marker?: number } }
render(document.querySelector('#root')!, <App {...props} />)
