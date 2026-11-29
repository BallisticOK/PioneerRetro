import { test } from 'node:test';
import assert from 'node:assert/strict';
import { ShuffleOrder } from '../js/shuffle.js';

test('shuffle visits each track, follows history and respects repeat', () => {
  const queue = ['a', 'b', 'c', 'd', 'e'];
  const order = new ShuffleOrder();
  let current = 2;
  const visited = [current];
  for (let i = 1; i < queue.length; i++) {
    current = order.next(queue, current, 1, true, 0);
    assert.ok(!visited.includes(current));
    visited.push(current);
  }
  assert.equal(order.next(queue, current, 1, true, 0), null);
  assert.equal(order.next(queue, current, -1, false, 0), visited[3]);
  assert.equal(order.next(queue, current, 1, true, 1), 2);
  assert.equal(order.next(queue, 2, -1, false, 0), null);
  assert.deepEqual(queue, ['a', 'b', 'c', 'd', 'e']);
  assert.equal(order.next(['single'], -1, 1, false, 0), 0);
  assert.equal(order.next(['single'], 0, 1, true, 0), null);
  assert.equal(order.next(['single'], 0, 1, true, 1), 0);
  assert.equal(order.next([], 0, 1, true, 1), null);
});
