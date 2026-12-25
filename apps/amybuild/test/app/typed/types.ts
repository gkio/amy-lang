// What of TypeScript is more than a type. `browser.mjs` knows what it has to log.
import { type Shape, Kind } from './shape'
import { Shape as Other } from './shape'
export type { Shape } from './shape'
export { Other }

export const log: unknown[] = []
const seen: string[] = []
const tag = (name: string) => (...args: any[]) => { seen.push(`${name} ${args.length} ${typeof args[2]}`) }
const swap = <T extends new (...args: any[]) => any>(made: T) => class extends made { swapped = true }

enum Size { Small, Large = 5, Huge, Name = 'name', Both = Large | 2 }
enum Size { More = 9 }
namespace Tools { export const one = 1; export function two() { return one + 1 } export type Three = 3 }

abstract class Base<T> {
  abstract size: number
  constructor(protected readonly name: T) {}
  hello(): T { return this.name }
}
@tag('class') @swap
class Square extends Base<string> implements Shape {
  size = 3
  empty?: number
  @tag('field') text: string = `${this.name} ${this.extra}`
  declare ghost: number
  #hidden = this.extra + 1
  constructor(name: string, private extra = 4, @tag('parameter') other?: Kind) { super(name) }
  @tag('method') area(): number { return this.size * this.#hidden }
  over(a: string): void
  over(a: any) { return a }
  static readonly ['made' + 1] = 2;
  private *each(): Generator<number> { yield this.size }
}
const square = new Square('square') as any
log.push(square.area(), square.text, square.swapped, square.hello(), Object.keys(square).sort(), seen)
log.push(Size, Size[6], Tools.two(), Object.keys(Tools), Kind.Round)

const long = async <T>(
  value: T,
): Promise<
  T
> => value
function self(this: { z: number }, more?: number) { return this.z + more! }
const cast = () => <any>{ a: 1 }
const last = self.call({ z: 1 }, 2) as number
;(log).push(last, cast(), typeof long, log satisfies unknown[] ? 1 : 0)
