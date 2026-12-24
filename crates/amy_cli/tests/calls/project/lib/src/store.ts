export const limit = 10

export default class Store<T extends object = {}> {
  static create<U extends object>() { return new Store<U>() }
  static reset() { return this.create() }
  static empty() { return this.reset() }
  items: T[] = []
  readonly [key: string]: unknown

  constructor(private readonly size: number = limit) { this.reset() }

  add(item: T): this
  add(items: T[]): this
  add(item: T | T[]): this {
    this.items.push(...(Array.isArray(item) ? item : [item]))
    return this.trim()
  }

  private trim() { while (this.items.length > this.size) this.items.shift(); return this }
  reset = () => { this.items = [] }
  get first(): T | undefined { return this.items[0] }
}

export const replace = () => Store.reset()
