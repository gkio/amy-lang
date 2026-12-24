// Six clients read a counter and write it back in separate steps. It never gets larger than their number.
let counter = 0;
let step: number[] = [0, 0, 0, 0, 0, 0];
let seen: number[] = [0, 0, 0, 0, 0, 0];

export const read = (who: 0 | 1 | 2 | 3 | 4 | 5) => {
  if (step[who] !== 0) return;
  seen[who] = counter;
  step[who] = 1;
};

export const write = (who: 0 | 1 | 2 | 3 | 4 | 5) => {
  if (step[who] !== 1) return;
  counter = seen[who]! + 1;
  step[who] = 2;
};

export const inRange = () => counter >= 0 && counter <= 6;
