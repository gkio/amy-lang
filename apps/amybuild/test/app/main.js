import { greet } from "./greet.js"
import { both } from "./a.js"
import "./self.js"

const show = (text) => { document.querySelector("#out").textContent = text }
show(greet())
document.querySelector("#cycle").textContent = both()

if (import.meta.hot) import.meta.hot.accept("./greet.js", (module) => show(module.greet()))
