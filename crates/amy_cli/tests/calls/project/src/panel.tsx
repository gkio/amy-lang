import { observer } from "~/observer"

function Panel(props: any) { return <section onClick={props.onClick}><Panel.Title text={props.title} />{props.children}</section> }
Panel.Title = function Title({ text }: { text: string }) { return <h1>{text}</h1> }
export default Panel

export const Footer = observer(function Inner<T>({ note }: { note: T }) { return <footer>{String(note)}</footer> })
