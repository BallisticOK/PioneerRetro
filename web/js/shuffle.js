// Keep the original track list intact and traverse a shuffled set of indices.
export class ShuffleOrder {
  constructor() {
    this.reset();
  }
  reset() {
    this.queue = [];
    this.order = [];
  }
  next(queue, current, step, ended, repeat) {
    if (!queue.length) return null;
    if (queue.length !== this.queue.length || queue.some((id, i) => id !== this.queue[i])) {
      this.queue = [...queue];
      this.order = queue.map((_, i) => i);
      for (let i = this.order.length - 1; i > 0; i--) {
        const j = Math.floor(Math.random() * (i + 1));
        [this.order[i], this.order[j]] = [this.order[j], this.order[i]];
      }
      const position = this.order.indexOf(current);
      if (position >= 0) {
        [this.order[0], this.order[position]] = [this.order[position], this.order[0]];
      }
    }
    const position = this.order.indexOf(current);
    if (position < 0) return this.order[0];
    if (step < 0 && position === 0) return null;
    const next = position + step;
    if (next >= this.order.length && ended && !repeat) return null;
    return this.order[(next + this.order.length) % this.order.length];
  }
}
