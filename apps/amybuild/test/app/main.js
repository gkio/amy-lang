import { greet } from "./greet.js"
import { both } from "./a.js"
import "./self.js"
import { read } from "./state.js"
import { once } from "./plain.js"

const show = (text) => { document.querySelector("#out").textContent = text }
show(greet())
document.querySelector("#cycle").textContent = both()
once(read())

if (import.meta.hot) import.meta.hot.accept("./greet.js", (module) => show(module.greet()))
