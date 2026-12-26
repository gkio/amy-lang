import { limit } from "../lib/src/store"
import { square } from "../lib/src/math"

const pattern = /[/"'`]\/(limit)/g, half = limit / 2 / square(2)
const choose = (flag: boolean) => flag ? (limit) : (x: number): number => square(x)
const less = limit < half, more = half > (limit)
const later = async (x: number) => await (x < limit && x > square(1))
const asked = half as unknown as { limit: number }

function hoisted() {
  if (before) { var before = square(3) }
  { const limit = 3; let square = limit; square += limit }
  return after(before)
  function after(limit: number) { return limit }
}

function shadow(limit: number, { square: renamed = square(4), ...rest }: Record<string, any>) {
  for (const square of [limit]) for (let i = 0, n = square; i < n; i++) if (i in rest) continue; else break
  try { renamed(limit) } catch (limit) { throw limit } finally { do hoisted(); while (limit--) }
  label: switch (limit) { case square(5): { break label } default: return { limit, square, [square(6)]: rest, get size() { return square(7) } } }
}

function over(a: string): void
function over(a: number): void
function over(a: any) { return a?.limit?.(over)![0]!.square(limit) }

@logged(limit)
abstract class Base {
  declare kind: string
  static #count = square(8)
  static { Base.#count += limit }
  protected abstract run(): void
  @logged(square) async *walk(@logged(9) x: number) { yield* [x, Base.#count]; yield; await this.run() }
}

function logged(_: unknown): any { return () => {} }

declare module "elsewhere" { export function outside(limit: number): void }
declare function outside(x: typeof limit): asserts x is 10

export type { limit as Limit }
export { choose, less, more, later, asked, pattern, shadow, over, Base as Root, outside }

// Also the parameters of an arrow function start like this, so trying that first took twice as long for each level.
function deep(a: any) { return (a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=(a=limit)))))))))))))))))))))))))))))))))))))))) }
// The parameter does not use the function.
const same = (over, deep = 1) => { function over() {} }
