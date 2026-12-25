import { render } from 'react'
import { App, type AppProps } from '@/app'
import { log } from './types.js'
import old, { code, said } from 'old'
import * as all from 'old'
import { both } from 'both'
import { inner } from 'both/lib/inner'
import data, { name } from './data.json'
import './main.css'

const props: AppProps = { title: `${name} ${data.name}` }
window.log = [...log, old(), said, code, Object.keys(all), both, inner, import.meta.env.MODE, import.meta.env.VITE_OPEN, import.meta.env.HIDDEN ?? 'hidden']
declare global { interface Window { log: unknown[]; marker?: number } }
render(document.querySelector('#root')!, <App {...props} />)
