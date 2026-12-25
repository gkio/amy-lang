import "./first.js"
import fallback, { a as renamed, list, count, up, "a name" as named } from "./names.js"
import * as names from "./names.js"
import Unnamed, { Named } from "./classes.js"
import arrow from "./arrow.js"
import value from "./value.js"
import { fromEven, table } from "./even.js"
import * as stars from "./stars.js"
import { ns, again, fallback as other } from "./stars.js"
import { ready } from "./waits.js"
import "./beside.js"
import data from "./data.json" with { type: "json" }

const note = (...all) => window.log.push(all.map(String).join(" "))
note("main", fallback, renamed, named, list.join("+"), data.n)
note("live", count, up(), count, names.count, { count }.count)
// The same name for something else.
const inner = (count) => { { let up = count; count = up + 1 } return count }
note("shadow", inner(40), [1, 2].map((up) => up * 2), (({ count: up }) => up)({ count: 7 }))
class Counter { count = 5; up() { return this.count + count } }
note("members", new Counter().up(), { count: 1, up: 2 }.up)
note("this", typeof this, list.self())
note("names", Unnamed.name, new Named().hello(), arrow.name, value)
note("cycle", fromEven, table.odd(7))
note("stars", Object.keys(stars).join(), stars.same === undefined, ns.a, again, other)
note("namespace", Object.prototype.toString.call(names), Object.keys(names).join(), "missing" in names)
try { names.a = 1 } catch (error) { note("fixed", error.name) }
const constant = 1
try { constant = 2 } catch (error) { note("constant", constant, error.name) }
note("waits", ready)
note("url", new URL(import.meta.url).pathname, new URL(import.meta.resolve("./x.js")).pathname)

const later = import("./later.js")
note("before later")
const { default: late, side } = await later
note("later", late, side, (await import("./later.js")).side === side)
const where = "./later.js"
note("computed", await import(where).then((all) => all.default, () => "nowhere"))
await import("./throws.js").catch((error) => note("throws", error.message))
await import("./throws.js").catch((error) => note("throws again", error.message))
window.finished = (window.finished ?? 0) + 1
