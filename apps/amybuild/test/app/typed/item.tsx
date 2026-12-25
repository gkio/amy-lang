export type ItemProps = { label: string }
export const Item = ({ label }: ItemProps) => <i id={label}>{label}</i>
