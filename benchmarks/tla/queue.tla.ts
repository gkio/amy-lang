// A bounded queue: three different items go in, and come out in order. Nobody takes more than five.
let queue: number[] = [];
let received: number[] = [];

export const produce = (item: 1 | 2 | 3) => {
  if (queue.length >= 4) return;
  queue = [...queue, item];
};

export const consume = () => {
  if (queue.length === 0 || received.length === 5) return;
  received = [...received, queue[0]!];
  queue = queue.slice(1);
};

export const bounded = () => queue.length <= 4 && received.length <= 5;
