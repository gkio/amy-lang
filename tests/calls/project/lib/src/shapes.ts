// These two pass on each other's names.
export * from "./index"
export enum Shape { Round, Square }
export namespace geometry {
  export function area(side: number) { return side * side }
}
