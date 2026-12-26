H='import { args } from "process"\nconst n = parseInt(args()[0]) ?? 1000\n'
P={}
def p(name,least,body,head=H): P[name]=(least,(head+body).strip()+'\n')
# --- texts
p('01 build a text with +=','1 block that doubles; bytes copied ~2x of the result','''let out = ""
for (let i = 0; i < n; i++) out += `${i},` //!
print(out.length)''')
p('02 build a text with a template that starts with itself','as 01','''let out = ""
for (let i = 0; i < n; i++) out = `${out}${i},` //!
print(out.length)''')
p('03 text = part + text (prepend)','n appends and one reversal','''let out = ""
for (let i = 0; i < n; i++) out = `${i},` + out //!
print(out.length)''')
p('04 separator with a condition: out = out + (cond ? "," : "") + x','as 01','''let out = ""
for (let i = 0; i < n; i++) out = out + (i > 0 ? "," : "") + i.toString() //!
print(out.length)''')
p('05 out = f(out, x): a function that takes a text and returns it longer','as 01','''function add(text: string, x: i64): string { return text + `${x},` } //!
let out = ""
for (let i = 0; i < n; i++) out = add(out, i) //!
print(out.length)''')
p('06 this.out = this.out + x in a method','as 01','''struct Page { out: string
  add(x: string) { this.out = this.out + x } } //!
const page: Page = { out: "" }
for (let i = 0; i < n; i++) page.add("some words, ")
print(page.out.length)''')
p('07 lines.push(...) then join','n small blocks if longer than 23 bytes, 1 result','''const lines: string[] = [] //!
for (let i = 0; i < n; i++) lines.push(`line number ${i} of the whole page`) //!
print(lines.join("\\n").length) //!''')
p('08 reduce to a text','as 01','''const words: string[] = []
for (let i = 0; i < n; i++) words.push("word")
const all = words.reduce((out, w) => out + w + " ", "") //!
print(all.length)''')
# --- returning fields
p('10 a method that returns a text field','0: the caller only reads','''struct User { name: string
  getName(): string { return this.name } } //!
const user: User = { name: "a name of more than 23 bytes" }
let total = 0
for (let i = 0; i < n; i++) total += user.getName().length //!
print(total)''')
p('11 a function that returns p.name','0','''struct Person { name: string }
function nameOf(p: Person): string { return p.name } //!
const user: Person = { name: "a name of more than 23 bytes" }
let total = 0
for (let i = 0; i < n; i++) total += nameOf(user).length //!
print(total)''')
p('12 a function that returns one of its texts, or a default','0','''function orDefault(a: string, b: string): string { return a.length > 0 ? a : b } //!
const name = "a name of more than 23 bytes" + n.toString()
let total = 0
for (let i = 0; i < n; i++) total += orDefault(name, "nobody").length //!
print(total)''')
p('13 a function that returns text.trim()','0','''function clean(text: string): string { return text.trim() } //!
const name = "  a name of more than 23 bytes  " + n.toString()
let total = 0
for (let i = 0; i < n; i++) total += clean(name).length //!
print(total)''')
0 and p('14 x','refused or a borrow','''struct Team { members: i64[]
  all(): i64[] { return this.members } } //!
const team: Team = { members: [1, 2, 3] }
let total = 0
for (let i = 0; i < n; i++) total += team.all().length //!
print(total)''')
p('15 the same with ref','0','''struct Team { members: i64[]
  all(): ref i64[] { return this.members } } //!
const team: Team = { members: [1, 2, 3] }
let total = 0
for (let i = 0; i < n; i++) total += team.all().length //!
print(total)''')
# --- maps
p('20 count words: counts.set(w, (counts.get(w) ?? 0) + 1)','one entry for each different word; 2 lookups instead of 1','''const words: string[] = []
for (let i = 0; i < n; i++) words.push(`word ${i % 100}`)
const counts = new Map<string, i64>() //!
for (const w of words) counts.set(w, (counts.get(w) ?? 0) + 1) //!
print(counts.size)''')
p('21 count long words of a split text','one entry for each different word','''let text = ""
for (let i = 0; i < n; i++) text += `a rather long word no ${i % 100} `
const counts = new Map<string, i64>() //!
for (const w of text.split("a rather")) counts.set(w, (counts.get(w) ?? 0) + 1) //!
print(counts.size)''')
p('22 map of lists: get, push, set','amortised growth of the lists','''const groups = new Map<i64, i64[]>()
for (let i = 0; i < n; i++) {
  if (!groups.has(i % 10)) groups.set(i % 10, []) //!
  const list = groups.get(i % 10) //!
  if (list != null) list.push(i) //!
}
print(groups.size)''')
p('23 map of lists: getOrInsert(k, []).push','as 22','''const groups = new Map<i64, i64[]>()
for (let i = 0; i < n; i++) groups.getOrInsert(i % 10, []).push(i) //!
print(groups.size)''')
p('24 map of texts: m.set(k, (m.get(k) ?? "") + x)','amortised growth','''const texts = new Map<i64, string>()
for (let i = 0; i < n; i++) texts.set(i % 2, (texts.get(i % 2) ?? "") + `${i},`) //!
print(texts.size)''')
p('25 key made of two values as a template: `${a}:${b}`','0 for a lookup (hash the parts)','''const m = new Map<string, i64>()
for (let i = 0; i < 100; i++) m.set(`customer ${i}: a long product name`, i)
let total = 0
for (let i = 0; i < n; i++) total += m.get(`customer ${i % 100}: a long product name`) ?? 0 //!
print(total)''')
p('26 key made of two values as a tuple','0 for a lookup','''const m = new Map<[i64, i64], i64>()
for (let i = 0; i < 100; i++) m.set([i, i + 1], i)
let total = 0
for (let i = 0; i < n; i++) total += m.get([i % 100, i % 100 + 1]) ?? 0 //!
print(total)''')
p('27 collect the keys of a map and sort them','1 array; texts could be borrowed','''const m = new Map<string, i64>()
for (let i = 0; i < n; i++) m.set(`key with a long name ${n - i}`, i)
const keys: string[] = [] //!
for (const [k, _] of m) keys.push(k) //!
keys.sort() //!
print(keys.length)''')
# --- arrays of records
p('30 filter records with texts (filter is refused, so by hand)','n/2 borrows or indexes; Amy: is it refused?','''struct Person { name: string, age: i64 }
const people: Person[] = []
for (let i = 0; i < n; i++) people.push({ name: `a person with a long name ${i}`, age: i })
const old: Person[] = [] //!
for (const p of people) if (p.age % 2 == 0) old.push({ name: p.name, age: p.age }) //!
print(old.length)''')
p('31 filter texts','borrows would be enough: 1 array','''const names: string[] = []
for (let i = 0; i < n; i++) names.push(`a person with a long name ${i}`)
const some = names.filter(name => name.length % 2 == 0) //!
print(some.length)''')
p('32 people.map(p => p.name)','1 array of borrows','''struct Person { name: string, age: i64 }
const people: Person[] = []
for (let i = 0; i < n; i++) people.push({ name: `a person with a long name ${i}`, age: i })
const names = people.map(p => p.name) //!
print(names.length)''')
p('33 people.map(p => p.name).join(", ")','1 result','''struct Person { name: string, age: i64 }
const people: Person[] = []
for (let i = 0; i < n; i++) people.push({ name: `a person with a long name ${i}`, age: i })
print(people.map(p => p.name).join(", ").length) //!''')
p('34 filter, map, sort, join of numbers','1 array and 1 text','''const xs: i64[] = []
for (let i = 0; i < n; i++) xs.push((i * 7919) % n)
const ys = xs.filter(x => x % 2 == 0).map(x => x * 3) //!
ys.sort((a, b) => a - b) //!
print(ys.join(",").length) //!''')
p('35 sort records by a text field','a buffer of n/2 items or none','''struct Person { name: string, age: i64 }
const people: Person[] = []
for (let i = 0; i < n; i++) people.push({ name: `a person with a long name ${(i * 7919) % n}`, age: i })
people.sort((a, b) => a.name < b.name ? -1 : a.name > b.name ? 1 : 0) //!
print(people[0].age)''')
0 and p('36 x: people.find(p => p.id == id)','n lookups in a map','''struct Person { id: i64, name: string }
const people: Person[] = []
for (let i = 0; i < n; i++) people.push({ id: i, name: `person ${i}` })
let total = 0
for (let i = 0; i < n; i++) total += people.find(p => p.id == i)?.name.length ?? 0 //!
print(total)''')
p('36b find in a loop, without ?.','n lookups in a map','''struct Person { id: i64, name: string }
const people: Person[] = []
for (let i = 0; i < n; i++) people.push({ id: i, name: `person ${i}` })
let total = 0
for (let i = 0; i < n; i++) { const p = people.find(p => p.id == i); if (p != null) total += p.name.length } //!
print(total)''')
p('37 for (const p of people): p.age += 1 and reading p.name','0','''struct Person { name: string, age: i64 }
const people: Person[] = []
for (let i = 0; i < n; i++) people.push({ name: `a person with a long name ${i}`, age: i })
let total = 0
for (const p of people) { p.age += 1; const name = p.name; total += name.length } //!
print(total)''')
p('38 let best = people[0]: keep the best record','refused; an index','''struct Person { name: string, age: i64 }
const people: Person[] = []
for (let i = 0; i < n; i++) people.push({ name: `a person with a long name ${i}`, age: i })
let best = people[0].name //!
for (const p of people) if (p.name > best) best = p.name //!
print(best.length)''')
p('39 longest text so far: longest = word','0: an index','''const words: string[] = []
for (let i = 0; i < n; i++) words.push("a text that gets longer " + ".".repeat(i % 50))
let longest = ""
for (const w of words) if (w.length >= longest.length) longest = w //!
print(longest.length)''')
# --- null, unions, closures
p('40 T | null result of a function: string | null','0: a part of the argument','''function domain(mail: string): string | null { //!
  const at = mail.indexOf("@") //!
  if (at == null) return null //!
  return mail.slice(at + 1, mail.length) //!
} //!
let total = 0
for (let i = 0; i < n; i++) { const d = domain("someone@a-long-domain-name.example.org"); if (d != null) total += d.length } //!
print(total)''')
p('41 union of structs in an array','n items of the largest size','''struct Ping { id: i64 }
struct Text { from: string, to: string, body: string }
type Message = Ping | Text
const all: Message[] = []
for (let i = 0; i < n; i++) all.push({ id: i } as Ping) //!
let total = 0
for (const m of all) { switch (m) { case Ping: total += m.id; break; case Text: total += m.body.length } }
print(total)''')
p('42 closure that captures a text and is kept','1 block for each','''struct Button { label: string, run: () => i64 }
const buttons: Button[] = []
for (let i = 0; i < n; i++) { const label = `a button with a long name ${i}`; buttons.push({ label, run: () => label.length }) } //!
let total = 0
for (const b of buttons) total += b.run()
print(total)''')
p('43 closure passed as an argument that captures','0','''function each(n: i64, f: (i: i64) => void) { for (let i = 0; i < n; i++) f(i) }
const name = "a name of more than 23 bytes"
let total = 0
each(n, i => { total += name.length + i }) //!
print(total)''')
# --- files, split, JSON
p('50 read a file, split it into lines, sum them','1 block for the file','''import { readFile, writeFile } from "fs"
let text = ""
for (let i = 0; i < n; i++) text += `line number ${i} of a file with lines\\n`
try writeFile("tmp-lines.txt", text)
let total = 0
const content = try readFile("tmp-lines.txt") //!
for (const line of content.split("\\n")) total += line.length //!
print(total)''')
p('51 line.split(",") for each line, one field used','0','''let total = 0
for (let i = 0; i < n; i++) { const parts = "12,a name of more than 23 bytes,3.5".split(","); total += parseInt(parts[0]) ?? 0 } //!
print(total)''')
p('52 for (const part of text.split(" "))','0','''let text = ""
for (let i = 0; i < n; i++) text += "word "
let total = 0
for (const word of text.split(" ")) total += word.length //!
print(total)''')
p('53 JSON.parse of a list of records','1 array and 1 block for each long text','''struct User { name: string, age: i64 | null, tags: string[] }
let json = "["
for (let i = 0; i < n; i++) json += (i > 0 ? "," : "") + `{"name":"a user with a long name ${i}","age":${i},"tags":["a","b"]}`
json += "]"
const users: User[] = try JSON.parse(json) //!
print(users.length)''')
p('54 JSON.stringify of a list of records','1 block that doubles','''struct User { name: string, age: i64 | null, tags: string[] }
const users: User[] = []
for (let i = 0; i < n; i++) users.push({ name: `a user with a long name ${i}`, age: i, tags: ["a", "b"] })
print(JSON.stringify(users).length) //!''')
p('55 text of many replaceAll','1 block for each step','''let text = ""
for (let i = 0; i < n; i++) text += "a < b & c "
const safe = text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;") //!
print(safe.length)''')
# --- functions, defaults, structs
p('60 pass an array to a function that reads','0','''function sum(xs: i64[]): i64 { let s = 0; for (const x of xs) s += x; return s }
const xs = [1, 2, 3, 4, 5, 6, 7, 8]
let total = 0
for (let i = 0; i < n; i++) total += sum(xs) //!
print(total)''')
p('61 options struct with defaults','0','''struct Options { title: string = "a title of more than 23 bytes", width: i64 = 80, tags: string[] = [] }
function show(text: string, options: Options = {}): i64 { return text.length + options.title.length + options.width } //!
let total = 0
for (let i = 0; i < n; i++) total += show("x") //!
print(total)''')
p('62 array literal argument','0: stays on the stack','''function sum(xs: i64[]): i64 { let s = 0; for (const x of xs) s += x; return s }
let total = 0
for (let i = 0; i < n; i++) total += sum([i, 2, 3]) //!
print(total)''')
p('63 list of constant texts in a function','0: data in the program','''function isKeyword(word: string): bool { const all = ["if", "else", "while", "for", "return", "break", "continue", "function", "struct", "const", "let", "import"]; return all.includes(word) } //!
let total = 0
for (let i = 0; i < n; i++) if (isKeyword("return")) total++ //!
print(total)''')
p('63b list of 200 constant numbers in a function','0','function pick(i: i64): i64 { const all = ['+', '.join(str(k*7%251) for k in range(200))+''']; return all[i % 200] } //!
let total = 0
for (let i = 0; i < n; i++) total += pick(i) //!
print(total)''')
p('64 update a record in an array: users[i] = { name: users[i].name, age: users[i].age + 1 }','0','''struct User { name: string, age: i64 }
const users: User[] = []
for (let i = 0; i < n; i++) users.push({ name: `a user with a long name ${i}`, age: i })
for (let i = 0; i < n; i++) users[i] = { name: users[i].name, age: users[i].age + 1 } //!
print(users.length)''')
p('65 copy a struct: { name: u.name, age: u.age }','1 for each text','''struct User { name: string, age: i64 }
const users: User[] = []
for (let i = 0; i < n; i++) users.push({ name: `a user with a long name ${i}`, age: i })
const copy: User[] = []
for (const u of users) copy.push({ name: u.name, age: u.age }) //!
print(copy.length)''')
p('66 nested struct: user.address.city in a loop','0','''struct Address { city: string, zip: string }
struct User { name: string, address: Address }
const user: User = { name: "Ann", address: { city: "a city with a very long name", zip: "12345" } }
let total = 0
for (let i = 0; i < n; i++) { const city = user.address.city; total += city.length } //!
print(total)''')
p('67 a method that reads a name, then changes the struct','0','''struct Lexer { text: string, at: i64
  skip() { this.at += 1 }
  step(): i64 { const text = this.text; this.skip(); return text.length } } //!
const lexer: Lexer = { text: "a text of more than 23 bytes".repeat(n), at: 0 }
let total = 0
for (let i = 0; i < n; i++) total += lexer.step() //!
print(total)''')
p('68 this.rest = this.rest.slice(...) in a method','0','''struct Reader { rest: string
  next(): u8 { const c = this.rest[0]; this.rest = this.rest.slice(1, this.rest.length); return c } } //!
const reader: Reader = { rest: "x".repeat(n) }
let total = 0
for (let i = 0; i < n; i++) total += reader.next() as i64 //!
print(total)''')
p('69 early returns with a text built before','0 for the way that does not need it','''function check(x: i64): string { const message = `value ${x} is too large for this place`; if (x >= 0) return ""; return message } //!
let total = 0
for (let i = 0; i < n; i++) total += check(i).length //!
print(total)''')
p('70 queue: take from the front with slice/shift by hand','amortised 0','''let queue: i64[] = []
for (let i = 0; i < n; i++) queue.push(i)
let total = 0
while (queue.length > 0) { //!
  total += queue[0] //!
  const rest: i64[] = [] //!
  for (let i = 1; i < queue.length; i++) rest.push(queue[i]) //!
  queue = rest //!
} //!
print(total)''')
p('71 matrix of rows: new row in each round','1 block for each row, or 1 in all','''const rows: f64[][] = []
for (let i = 0; i < n; i++) { const row: f64[] = []; for (let j = 0; j < 16; j++) row.push(0.0); rows.push(row) } //!
print(rows.length)''')
p('72 try/catch around a call that fails','1 error','''function risky(i: i64): i64 throws { if (i % 2 == 0) throw new Error(`the number ${i} is even, which is bad`); return i } //!
let total = 0
for (let i = 0; i < n; i++) total += try risky(i) catch 0 //!
print(total)''')
p('73 print a template for each line','0: written straight into the output','''for (let i = 0; i < n; i++) print(`item ${i} has the value ${i * 2} and more`) //!''')
p('74 text comparison after making it small: word == other.trim()','0','''const word = "a word with more than 23 bytes"
let total = 0
for (let i = 0; i < n; i++) if ("  a word with more than 23 bytes ".trim() == word) total++ //!
print(total)''')
p('75 tree of nodes: insert by value','1 box for each node','''struct Tree { left: Tree | null, value: i64, right: Tree | null }
function insert(mut tree: Tree | null, value: i64) {
  if (tree == null) tree = { left: null, value, right: null } //!
  else if (value < tree.value) insert(mut tree.left, value)
  else insert(mut tree.right, value)
}
let tree: Tree | null = null
for (let i = 0; i < n; i++) insert(mut tree, (i * 7919) % n)
print(tree == null)''')
p('76 state update: const next = [...old, x] by a loop / concat','amortised 0','''let state: i64[] = []
for (let i = 0; i < n; i++) { const next = state.map(x => x); next.push(i); state = next } //!
print(state.length)''')
p('77 text of a struct with format/toString in a template','1 result','''struct Point { x: i64, y: i64 }
const p: Point = { x: 1, y: 2 }
let total = 0
for (let i = 0; i < n; i++) total += `the point (${p.x}, ${p.y}) is number ${i}`.length //!
print(total)''')
p('78 a text argument stored in a struct by a function that returns it','1 for each','''struct User { name: string }
function make(name: string): User { return { name } } //!
let total = 0
for (let i = 0; i < n; i++) { const name = `a user with a long name ${i}`; const u = make(name); total += u.name.length } //!
print(total)''')
p('79 the same with own','the text itself only','''struct User { name: string }
function make(own name: string): User { return { name } } //!
let total = 0
for (let i = 0; i < n; i++) { const name = `a user with a long name ${i}`; const u = make(name); total += u.name.length } //!
print(total)''')

PEOPLE="""struct Person { name: string, age: i64 }
const people: Person[] = []
for (let i = 0; i < n; i++) people.push({ name: `a person with a long name ${i}`, age: i })
"""
NAMES="""const names: string[] = []
for (let i = 0; i < n; i++) names.push(`  a person with a long name ${i} `)
"""
p('80 let name = p.name, only read','0',PEOPLE+"""let total = 0
for (const p of people) { let name = p.name; total += name.length } //!
print(total)""")
p('81 let word = words[i]; if (...) word = "other"','0: a borrow or a constant',NAMES+"""let total = 0
for (let i = 0; i < n; i++) { let word = names[i]; if (i % 2 == 0) word = "other"; total += word.length } //!
print(total)""")
p('82 names[i] = names[i].trim()','0: shorten in place',NAMES+"""for (let i = 0; i < n; i++) names[i] = names[i].trim() //!
print(names[0].length)""")
p('83 names[i] = names[i] + "x"','0 to 1: append in place',NAMES+"""for (let i = 0; i < n; i++) names[i] = names[i] + "x" //!
print(names[0].length)""")
p('84 seen set with a text key of two numbers: seen.has(key), seen.set(key, true)','1 key for each new place','const seen = new Map<string, bool>()\nfor (let i = 0; i < n; i++) { const key = `${i % 50},${i % 40}`; if (!seen.has(key)) seen.set(key, true) } //!\nprint(seen.size)')
p('85 text letter by letter: out += text.slice(i, i + 1)','1 block that doubles','const text = "abcdefghij".repeat(n / 10)\nlet out = ""\nfor (let i = text.length - 1; i >= 0; i--) out += text.slice(i, i + 1) //!\nprint(out.length)')
p('86 counts.getOrInsert(word, 0) += 1 with long words','1 for each different word',NAMES+"""const counts = new Map<string, i64>()
for (const word of names) counts.getOrInsert(word, 0) += 1 //!
print(counts.size)""")
p('87 parse a line into a struct: const parts = line.split(","); return { name: parts[0], age: ... }','1 for the name','struct Person { name: string, age: i64 }\nfunction parse(line: string): Person { const parts = line.split(","); return { name: parts[0], age: parseInt(parts[1]) ?? 0 } } //!\nlet total = 0\nfor (let i = 0; i < n; i++) total += parse("a person with a long name,42,another long field of the line").age //!\nprint(total)')
p('88 const [a, b] = or const { name, age } = p',"0",PEOPLE+"""let total = 0
for (const p of people) { const { name, age } = p; total += name.length + age } //!
print(total)""")
p('89 text.split(NL).map(trim).filter(not empty)','borrows: 1 array','let text = ""\nfor (let i = 0; i < n; i++) text += `  line number ${i} with many words\\n`\nconst lines = text.split("\\n").map(l => l.trim()).filter(l => l.length > 0) //!\nprint(lines.length)')
p('90 text.split(NL).map(parseInt).reduce(sum)','0','let text = ""\nfor (let i = 0; i < n; i++) text += `${i}\\n`\nconst sum = text.split("\\n").map(l => parseInt(l) ?? 0).reduce((a, b) => a + b, 0) //!\nprint(sum)')
p('91 state = state.filter(x => x != i) in a loop','0: filter in place','let state: i64[] = []\nfor (let i = 0; i < 100; i++) state.push(i)\nfor (let i = 0; i < n; i++) { state = state.filter(x => x != i % 200); state.push(i % 200) } //!\nprint(state.length)')
p('92 return a new array from a function','1 for each','function twice(xs: i64[]): i64[] { return xs.map(x => x * 2) } //!\nconst xs = [1, 2, 3, 4]\nlet total = 0\nfor (let i = 0; i < n; i++) total += twice(xs)[0] //!\nprint(total)')
p('93 names.map(x => x + "!") on a kept array','1 for each',NAMES+"""const loud = names.map(x => x + "!") //!
print(loud.length)""")
p('94 a text default for a parameter, passed on','0','function line(text: string, prefix: string = "a prefix of more than 23 bytes: "): i64 { return prefix.length + text.length }\nlet total = 0\nfor (let i = 0; i < n; i++) total += line("x") //!\nprint(total)')
p('95 m.get(k) ?? "default", read only','0','const m = new Map<i64, string>()\nm.set(1, "a value of more than 23 bytes")\nlet total = 0\nfor (let i = 0; i < n; i++) { const v = m.get(i % 2) ?? "a default of more than 23 bytes"; total += v.length } //!\nprint(total)')
p('96 method that builds and returns a text of the fields','1 for each: the result','struct P { name: string, age: i64\n  label(): string { return `${this.name} is ${this.age} years old` } } //!\nconst p: P = { name: "a rather long name", age: 3 }\nlet total = 0\nfor (let i = 0; i < n; i++) total += p.label().length //!\nprint(total)')
p('97 pass a text to a method that stores it: list.add(name)','1 for each, or 0 if moved','struct List { items: string[]\n  add(name: string) { this.items.push(name) } } //!\nconst list: List = { items: [] }\nfor (let i = 0; i < n; i++) list.add(`a person with a long name ${i}`) //!\nprint(list.items.length)')
p('98 struct with a union field, copied by a switch','0','struct Num { value: i64 }\nstruct Add { left: Node[], right: Node[] }\ntype Node = Num | Add\nfunction evaluate(node: Node): i64 { switch (node) { case Num: return node.value; case Add: return evaluate(node.left[0]) + evaluate(node.right[0]) } } //!\nconst tree: Node = { left: [{ value: 1 }], right: [{ value: 2 }] }\nlet total = 0\nfor (let i = 0; i < n; i++) total += evaluate(tree) //!\nprint(total)')
p('99 a helper that builds a text letter by letter','1 for each','function upper(text: string): string { let out = ""; for (let i = 0; i < text.length; i++) out += text.slice(i, i + 1); return out } //!\nlet total = 0\nfor (let i = 0; i < n; i++) total += upper("a text of more than 23 bytes, and more").length //!\nprint(total)')
if __name__=='__main__':
    import os
    d='/private/tmp/claude-501/s/301537859722/scratchpad/audit/p/'
    for k,(l,b) in P.items(): open(d+k.split()[0]+'.amy','w').write(b)
    print(len(P))
