import test from 'node:test';
import assert from 'node:assert/strict';
import { ShuffleQueue } from '../harmony/entry/src/main/ets/pages/ShuffleQueue.ts';

const unexpected = () => assert.fail('Unexpected refill');

test('back and forward preserve the remainder of the round', () => {
  const q = new ShuffleQueue();
  assert.equal(q.next(() => [3, 0, 2, 1]), 3);
  assert.equal(q.previous(), -1);
  assert.equal(q.next(unexpected), 0);
  assert.equal(q.next(unexpected), 2);
  assert.equal(q.previous(), 0);
  assert.equal(q.previous(), 3);
  assert.equal(q.canGoBack(), false);
  assert.deepEqual([q.next(unexpected), q.next(unexpected), q.next(unexpected)], [0, 2, 1]);
});

test('manual selection removes the chosen track from the pending round', () => {
  const q = new ShuffleQueue();
  q.reset(2);
  q.next(() => [1, 0, 3]);
  q.select(3);
  assert.equal(q.previous(), 1);
  assert.equal(q.next(unexpected), 3);
  assert.equal(q.next(unexpected), 0);
  assert.equal(q.next(current => { assert.equal(current, 0); return [2, 1, 3]; }), 2);
  assert.equal(q.previous(), 0);
});

test('mode reset discards history and pending tracks', () => {
  const q = new ShuffleQueue();
  q.next(() => [0, 2, 1]);
  q.next(unexpected);
  q.reset(2);
  assert.equal(q.previous(), -1);
  assert.equal(q.next(() => [1, 0]), 1);
  assert.equal(q.previous(), 2);
});

test('empty result and single-track repeats do not add history', () => {
  const q = new ShuffleQueue();
  assert.equal(q.next(() => []), -1);
  q.next(() => [0]);
  q.next(() => [0]);
  assert.equal(q.canGoBack(), false);
});
