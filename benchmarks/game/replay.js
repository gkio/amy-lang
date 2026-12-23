// The replay of examples/dungeon.amy, function by function. It has to print the same.
const STAB = 0, SHOT = 1, BLAST = 2, HURT = 3, DEATH = 4;
const weapon = (w) => ({ cooldown: 12, spread: 0.12, range: 20, effect: SHOT, ...w });
const weapons = [
  weapon({ name: "knife", damage: 9, cooldown: 7, spread: 0.5, range: 1.4, effect: STAB }),
  weapon({ name: "pistol", damage: 8 }),
  weapon({ name: "shotgun", damage: 24, cooldown: 27, spread: 0.3, effect: BLAST }),
];
const kind = (k) => ({ health: 20, speed: 0.045, damage: 4, pause: 24, color: 160, ...k });
const kinds = [
  kind({ sign: "b", health: 8, speed: 0.09, damage: 2, pause: 15, color: 141, art: ["#      #", "##    ##", "### ####", "########", " ##oo## ", "  ####  ", "   ##   ", "        "] }),
  kind({ sign: "i", art: [" #    # ", " ###### ", " #o##o# ", " ###### ", "# #### #", "########", "  ####  ", " ##  ## "] }),
  kind({ sign: "o", health: 60, speed: 0.03, damage: 11, pause: 36, color: 71, art: ["  ####  ", " #o##o# ", " ###### ", "##=##=##", "########", "########", " ###### ", " ##  ## "] }),
];
const level = [
  "########################",
  "#@....i#.......#...i...#",
  "#......#..b....#.......#",
  "#...%..#.......%.......#",
  "#...%......%...........#",
  "#...%.b#...%...%..o....#",
  "#......#.......#.......#",
  "####.###..i....####.####",
  "#..............b.......#",
  "#..b...%%%%............#",
  "#......%..%.....%%.....#",
  "#......%.......%%....i.#",
  "#..i...%..%........b...#",
  "#......%%%%...o........#",
  "#......................#",
  "########################",
];
const TURNS = 512, GRID = 65536;

/** Away from 0 in the middle, unlike `Math.round`. */
const round = (x) => (x < 0 ? -Math.floor(-x + 0.5) : Math.floor(x + 0.5));
const onGrid = (x) => round(x * GRID) / GRID;
function scramble(x) {
  const a = x ^ (x << 13);
  const b = a ^ (a >>> 17);
  return (b ^ (b << 5)) >>> 0;
}
function tile(column, row) {
  if (row < 0 || row >= level.length || column < 0 || column >= level[0].length) return "#";
  return level[row][column];
}
function isWall(x, y) {
  const sign = tile(Math.floor(x), Math.floor(y));
  return sign === "#" || sign === "%";
}

class World {
  x = 0; y = 0; facing = 0;
  health = 100; score = 0; weapon = 1; cooldown = 0;
  fired = 99; struck = 99;
  monsters = [];
  effects = [];
  sines = new Float64Array(TURNS);

  constructor(seed) {
    this.random = seed * 2 + 1;
    for (let i = 0; i < TURNS; i++) this.sines[i] = round(Math.sin((i / TURNS) * 2 * Math.PI) * 1e9) / 1e9;
    for (let row = 0; row < level.length; row++) {
      for (let column = 0; column < level[row].length; column++) {
        const x = column + 0.5, y = row + 0.5, sign = level[row][column];
        if (sign === "@") { this.x = x; this.y = y; }
        const kind = kinds.findIndex((k) => k.sign === sign);
        if (kind >= 0) this.monsters.push({ kind, x, y, health: kinds[kind].health, wait: 0, hurt: 0 });
      }
    }
  }

  ahead() { return this.sines[(this.facing + TURNS / 4) % TURNS]; }
  aside() { return this.sines[this.facing]; }
  over() { return this.health <= 0 || this.monsters.length === 0; }

  step(wish) {
    this.effects.length = 0;
    if (this.cooldown > 0) this.cooldown--;
    this.fired++;
    this.struck++;
    this.facing = (this.facing + wish.turn * 5 + TURNS) % TURNS;
    const pace = wish.ahead * 0.11;
    this.walk(pace * this.ahead(), pace * this.aside());
    if (wish.weapon >= 0 && wish.weapon < weapons.length) this.weapon = wish.weapon;
    if (wish.fire && this.cooldown === 0) this.fire();
    for (let i = 0; i < this.monsters.length; i++) this.move(this.monsters[i]);
  }

  walk(dx, dy) {
    if (!isWall(this.x + dx * 2.5, this.y)) this.x = onGrid(this.x + dx);
    if (!isWall(this.x, this.y + dy * 2.5)) this.y = onGrid(this.y + dy);
  }

  fire() {
    const weapon = weapons[this.weapon];
    this.cooldown = weapon.cooldown;
    this.fired = 0;
    this.effects.push(weapon.effect);
    let nearest = weapon.range, target = -1;
    for (let i = 0; i < this.monsters.length; i++) {
      const dx = this.monsters[i].x - this.x, dy = this.monsters[i].y - this.y;
      const depth = dx * this.ahead() + dy * this.aside();
      const side = Math.abs(dy * this.ahead() - dx * this.aside());
      if (depth > 0 && depth < nearest && side < 0.3 + depth * weapon.spread * 0.5 && this.sees(dx, dy)) {
        nearest = depth;
        target = i;
      }
    }
    if (target < 0) return;
    const monster = this.monsters[target];
    monster.hurt = 4;
    monster.health -= weapon.damage + this.chance(5);
    if (monster.health > 0) return;
    this.effects.push(DEATH);
    this.score += kinds[monster.kind].health;
    const last = this.monsters.pop();
    if (last !== monster) this.monsters[target] = last;
  }

  move(monster) {
    const kind = kinds[monster.kind];
    if (monster.wait > 0) monster.wait--;
    if (monster.hurt > 0) monster.hurt--;
    const dx = this.x - monster.x, dy = this.y - monster.y;
    const distance = Math.hypot(dx, dy);
    if (distance > 9 || !this.sees(-dx, -dy)) return;
    if (distance > 0.9) {
      const x = onGrid(monster.x + (dx / distance) * kind.speed);
      const y = onGrid(monster.y + (dy / distance) * kind.speed);
      if (!isWall(x, monster.y)) monster.x = x;
      if (!isWall(monster.x, y)) monster.y = y;
    } else if (monster.wait === 0) {
      monster.wait = kind.pause;
      this.health -= kind.damage + this.chance(3);
      this.struck = 0;
      this.effects.push(HURT);
    }
  }

  sees(dx, dy) {
    const steps = Math.floor(Math.hypot(dx, dy) * 4);
    for (let i = 1; i < steps; i++) if (isWall(this.x + (dx * i) / steps, this.y + (dy * i) / steps)) return false;
    return true;
  }

  chance(limit) {
    this.random = scramble(this.random);
    return (this.random >>> 1) % limit;
  }
}

const WIDE = 0.66, HIGH = 0.38;
const gun = ["  __  ", " |  | ", " |  | ", "/|  |\\"];
const browns = [137, 131, 95, 94, 58, 52];
const signs = Array.from({ length: 128 }, (_, i) => String.fromCharCode(i));

class Screen {
  constructor(columns, rows) {
    this.columns = columns;
    this.rows = rows;
    this.signs = new Uint8Array(columns * rows);
    this.inks = new Uint8Array(columns * rows);
    this.papers = new Uint8Array(columns * rows);
    this.depth = new Float64Array(columns);
  }

  draw(world) {
    this.signs.fill(32);
    this.inks.fill(15);
    this.papers.fill(235);
    this.papers.fill(17, 0, this.columns * Math.floor(this.rows / 2));
    this.depth.fill(1000);
    for (let column = 0; column < this.columns; column++) this.wall(world, column);
    this.monsters(world);
    this.status(world);
  }

  wall(world, column) {
    const across = ((2 * column) / this.columns - 1) * WIDE;
    const dx = world.ahead() - world.aside() * across;
    const dy = world.aside() + world.ahead() * across;
    const stepX = dx === 0 ? 1e30 : Math.abs(1 / dx);
    const stepY = dy === 0 ? 1e30 : Math.abs(1 / dy);
    let x = Math.floor(world.x), y = Math.floor(world.y);
    let nextX = (dx < 0 ? world.x - x : x + 1 - world.x) * stepX;
    let nextY = (dy < 0 ? world.y - y : y + 1 - world.y) * stepY;
    let distance = 0, side = 0, sign = tile(x, y);
    while (sign !== "#" && sign !== "%") {
      if (nextX < nextY) { distance = nextX; nextX += stepX; x += dx < 0 ? -1 : 1; side = 0; }
      else { distance = nextY; nextY += stepY; y += dy < 0 ? -1 : 1; side = 2; }
      sign = tile(x, y);
    }
    distance = Math.max(distance, 0.05);
    this.depth[column] = distance;
    const half = Math.min((this.columns * HIGH) / distance, this.rows) / 2;
    const middle = this.rows / 2;
    const top = Math.max(Math.floor(middle - half), 0);
    const bottom = Math.min(Math.floor(middle + half), this.rows);
    const paper = sign === "#" ? 252 - (Math.trunc(Math.min(distance * 1.6, 14)) + side) : browns[Math.trunc(Math.min(distance / 2.5, 4)) + side / 2];
    for (let row = top; row < bottom; row++) this.papers[row * this.columns + column] = paper;
  }

  monsters(world) {
    const order = [];
    for (let i = 0; i < world.monsters.length; i++) {
      const dx = world.monsters[i].x - world.x, dy = world.monsters[i].y - world.y;
      const depth = dx * world.ahead() + dy * world.aside();
      if (depth > 0.3) order.push({ monster: world.monsters[i], depth, side: (dy * world.ahead() - dx * world.aside()) / depth });
    }
    order.sort((a, b) => b.depth - a.depth);
    for (const { monster, depth, side } of order) {
      const kind = kinds[monster.kind];
      const high = ((this.columns * HIGH) / depth) * 0.8;
      const wide = high * 2;
      const left = ((side / WIDE + 1) * this.columns) / 2 - wide / 2;
      const top = this.rows / 2 + (this.columns * HIGH) / depth / 2 - high;
      for (let column = Math.max(Math.floor(left), 0); column < this.columns && column < left + wide; column++) {
        if (this.depth[column] <= depth || column < left) continue;
        const at = Math.trunc(((column - left) / wide) * 8);
        for (let row = Math.max(Math.floor(top), 0); row < this.rows && row < top + high; row++) {
          if (row < top) continue;
          const sign = kind.art[Math.trunc(((row - top) / high) * 8)][at];
          if (sign === " ") continue;
          this.papers[row * this.columns + column] = monster.hurt > 0 ? 231 : sign === "#" ? kind.color : 226;
        }
      }
    }
  }

  status(world) {
    const middle = this.columns / 2;
    const kick = world.fired < 3 ? 1 : 0;
    for (let i = 0; i < gun.length; i++) this.text(middle - 3, this.rows - 1 - gun.length + i + kick, gun[i], 250);
    if (world.fired < 2 && world.weapon > 0) this.text(middle - 2, this.rows - 2 - gun.length, "\\**/", 226);
    this.text(middle, this.rows / 2, "+", 15);
    const last = (this.rows - 1) * this.columns;
    this.signs.fill(32, last);
    this.papers.fill(world.struck < 4 ? 124 : 236, last);
    this.text(1, this.rows - 1, `health ${Math.max(world.health, 0)}   ${weapons[world.weapon].name}   score ${world.score}   ${world.monsters.length} left`, 15);
  }

  text(column, row, text, ink) {
    if (row < 0 || row >= this.rows) return;
    for (let i = 0; i < text.length; i++) {
      const at = column + i, sign = text.charCodeAt(i);
      if (at < 0 || at >= this.columns || sign === 32) continue;
      this.signs[row * this.columns + at] = sign;
      this.inks[row * this.columns + at] = ink;
    }
  }

  show() {
    let out = "", ink = 256, paper = 256;
    for (let row = 0; row < this.rows; row++) {
      out += `\x1b[${row + 1};1H`;
      for (let i = row * this.columns; i < (row + 1) * this.columns; i++) {
        if (this.papers[i] !== paper) { paper = this.papers[i]; out += `\x1b[48;5;${paper}m`; }
        if (this.signs[i] !== 32 && this.inks[i] !== ink) { ink = this.inks[i]; out += `\x1b[38;5;${ink}m`; }
        out += signs[this.signs[i]];
      }
    }
    return out;
  }

  checksum(sum) {
    for (let i = 0; i < this.signs.length; i++) sum = Math.imul(sum ^ this.signs[i], 16777619);
    for (let i = 0; i < this.inks.length; i++) sum = Math.imul(sum ^ this.inks[i], 16777619);
    for (let i = 0; i < this.papers.length; i++) sum = Math.imul(sum ^ this.papers[i], 16777619);
    return sum;
  }
}

const RATE = 48000;
const recipes = [
  { seconds: 0.09, from: 900, to: 300, noise: 0.6, volume: 0.25 },
  { seconds: 0.22, from: 420, to: 60, noise: 0.7, volume: 0.5 },
  { seconds: 0.5, from: 180, to: 30, noise: 0.85, volume: 0.8 },
  { seconds: 0.25, from: 200, to: 90, noise: 0.15, volume: 0.5 },
  { seconds: 0.6, from: 500, to: 40, noise: 0.3, volume: 0.6 },
];
const notes = [55, 55, 65.406, 55, 73.416, 65.406, 49, 51.913];

function make(recipe) {
  const samples = new Float32Array(Math.trunc(recipe.seconds * RATE));
  let turn = 0, random = 2463534242;
  for (let i = 0; i < samples.length; i++) {
    const at = i / samples.length;
    turn += (recipe.from + (recipe.to - recipe.from) * at) / RATE;
    random = scramble(random);
    const hiss = (random >>> 8) / 8388608 - 1;
    const tone = Math.sin(turn * 2 * Math.PI);
    samples[i] = (tone * (1 - recipe.noise) + hiss * recipe.noise) * Math.exp(at * -5) * recipe.volume;
  }
  return samples;
}

function music() {
  const length = RATE / 3;
  const samples = new Float32Array(length * notes.length);
  notes.forEach((note, n) => {
    for (let i = 0; i < length; i++) {
      const time = i / RATE;
      const wave = Math.sin(time * note * 2 * Math.PI) + 0.4 * Math.sin(time * note * 4 * Math.PI);
      samples[n * length + i] = wave * Math.exp(time * -6) * 0.5;
    }
  });
  return samples;
}

class Audio {
  voices = Array.from({ length: 32 }, () => ({ number: 0, samples: null, position: 0, left: 0, right: 0, again: false }));
  played = 0;
  mixed = 0;

  play(samples, volume, pan, again) {
    this.played++;
    let best = null;
    for (const voice of this.voices) {
      if (voice.number === 0) { best = voice; break; }
      if (!voice.again && (best === null || voice.number < best.number)) best = voice;
    }
    if (best === null) return;
    best.number = this.played;
    best.samples = samples;
    best.position = 0;
    best.left = Math.fround(volume * (pan <= 0 ? 1 : 1 - pan));
    best.right = Math.fround(volume * (pan >= 0 ? 1 : 1 + pan));
    best.again = again;
  }

  mix(block) {
    block.fill(0);
    const frames = block.length / 2;
    for (const voice of this.voices) {
      if (voice.number === 0) continue;
      const { samples, left, right } = voice;
      let position = voice.position;
      for (let i = 0; i < frames; i++) {
        const x = samples[position];
        block[i * 2] += Math.fround(x * left);
        block[i * 2 + 1] += Math.fround(x * right);
        if (++position === samples.length) {
          if (!voice.again) { voice.number = 0; break; }
          position = 0;
        }
      }
      voice.position = position;
    }
    for (let i = 0; i < block.length; i++) if (block[i] > 1) block[i] = 1; else if (block[i] < -1) block[i] = -1;
    this.mixed += frames;
  }
}

const move = (m) => ({ ahead: 0, turn: 0, fire: false, weapon: -1, ...m });
const script = [
  { from: 0, weapon: 2 }, { from: 1, fire: true }, { from: 75, ahead: 1 },
  { from: 133, turn: 1, fire: true }, { from: 148, ahead: 1 }, { from: 186, ahead: 1, fire: true },
  { from: 243, ahead: -1, fire: true, weapon: 0 }, { from: 285, fire: true }, { from: 322, fire: true, weapon: 1 },
  { from: 370, fire: true }, { from: 419, ahead: 1, turn: 1, fire: true }, { from: 439, ahead: 1, fire: true },
  { from: 464, ahead: -1, turn: -1, fire: true }, { from: 470, turn: 1 }, { from: 483, ahead: -1, fire: true },
  { from: 491, ahead: 1, turn: -1 }, { from: 501, ahead: 1, turn: 1 }, { from: 513, ahead: 1, turn: -1, fire: true, weapon: 2 },
  { from: 531, ahead: -1, fire: true }, { from: 554, fire: true },
].map(move);
const LOOP = 600;

const steps = Number(process.argv[2]);
const audio = new Audio();
const theme = music();
const sounds = recipes.map(make);
audio.play(theme, 0.35, 0, true);
let world = new World(1);
const screen = new Screen(80, 24);
const block = new Float32Array((RATE / 30) * 2);
// The other languages make bytes, which the system wants in the end.
const encoder = new TextEncoder();
const frame = new Uint8Array(1 << 18);
let seen = 2166136261 | 0, heard = seen, bytes = 0, games = 1, score = 0, at = 0;
const times = new Float64Array(steps);
for (let step = 0; step < steps; step++) {
  const start = Bun.nanoseconds();
  if (step % LOOP === 0) at = 0;
  if (world.over() || (step > 0 && step % LOOP === 0)) {
    games++;
    score += world.score;
    world = new World(games);
  }
  if (at + 1 < script.length && script[at + 1].from <= step % LOOP) at++;
  world.step(script[at]);
  for (const effect of world.effects) audio.play(sounds[effect], 0.7, effect === HURT ? -0.4 : 0, false);
  audio.mix(block);
  screen.draw(world);
  bytes += encoder.encodeInto(screen.show(), frame).written;
  seen = screen.checksum(seen);
  for (let i = 0; i < block.length; i++) heard = Math.imul(heard ^ Math.trunc(Math.fround(block[i] * 32767)), 16777619);
  times[step] = Bun.nanoseconds() - start;
}
score += world.score;
console.log(`${steps} steps, ${games} games, ${audio.mixed} frames of sound, ${bytes} bytes drawn`);
console.log(`score ${score}, health ${world.health}, ${world.monsters.length} monsters left`);
console.log(`seen ${seen >>> 0}, heard ${heard >>> 0}`);
times.sort();
console.error(`half of the steps took under ${Math.trunc(times[Math.trunc(steps / 2)] / 1000)} µs, 99% under ${Math.trunc(times[Math.trunc((steps * 99) / 100)] / 1000)} µs, all under ${Math.trunc(times[steps - 1] / 1000) + 1} µs`);
