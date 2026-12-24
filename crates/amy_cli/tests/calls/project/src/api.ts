import { Store, geometry, math as numbers, max } from "@test/lib"
import * as shapes from "@test/lib"

const store = Store.create<{ id: number }>()

export const api = {
  load(id: number) { return store.add({ id }) },
  save: async (id: number) => { await api.load(id); return shapes.math.cube(id) },
  nested: { deep: () => numbers.square(max) },
}

export function area(side: number): number { return shapes.geometry.area(side) + geometry.area(shapes.Shape.Square) }
