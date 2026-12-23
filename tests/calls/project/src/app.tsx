import type { ReactNode } from "react"
import { useState } from "react"
import { label } from "@test/lib/parts/label"
import { api, area as size } from "~/api"
import { observer } from "./observer"
import Panel, * as panels from "./panel"

type Props<T> = { value: T; format?: (value: T, ...rest: unknown[]) => string }

const Row = observer(({ value, format = String }: Props<number>) => <li data-size={size(value)}>{format(value)}</li>)

export default function App({ rows }: { rows: number[] }) {
  const [open, setOpen] = useState(false)
  const toggle = () => { setOpen(!open); api.save(rows.length) }
  const text = open ? (label("open")) : label(() => "closed")
  return (
    <Panel title={text()} onClick={toggle}>
      {/* Not code: size(1) */}
      it's {rows.map((value) => <Row key={value} value={value} />)}
      <panels.Footer<string> note="a > b" />
      <>{rows.length > 0 && <b>{`${size(rows[0]) > 1 ? `more ${label("x")()}` : ""}`}</b>}</>
    </Panel>
  )
}

export const cell = (children: ReactNode) => children
