import { useState, type ReactNode } from 'react'
import { Item, type ItemProps } from './item'

export interface AppProps { title?: string; children?: ReactNode }

export function App({ title = 'none' }: AppProps) {
  const [items] = useState<ItemProps[]>([{ label: 'a' }, { label: 'b' }])
  return (
    <main>
      <h1 id="title">{title as string}</h1>
      {items.map((item) => <Item key={item.label} {...item} />)}
      {/* nothing */}
      <p id="text">
        two   words &amp; &quot;more&quot;
        in lines
      </p>
      <>{items.length > 1 && <b>many</b>}</>
    </main>
  )
}
