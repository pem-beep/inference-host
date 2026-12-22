import assert from "node:assert/strict";
import { test } from "node:test";
import { startGpuPolling } from "../src/gpuPolling.ts";

class Visibility extends EventTarget {
  hidden = false;
  setHidden(value) {
    this.hidden = value;
    this.dispatchEvent(new Event("visibilitychange"));
  }
}
const flush = async () => { await Promise.resolve(); await Promise.resolve(); };

test("polls only while visible and stops permanently on unmount", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const visibility = new Visibility();
  let calls = 0;
  const values = [];
  const stop = startGpuPolling(async () => ++calls, (v) => values.push(v), visibility);
  await flush();
  assert.deepEqual(values, [1]);
  t.mock.timers.tick(2000);
  await flush();
  assert.equal(calls, 2);
  visibility.setHidden(true);
  t.mock.timers.tick(60000);
  await flush();
  assert.equal(calls, 2);
  visibility.setHidden(false);
  await flush();
  assert.equal(calls, 3);
  stop();
  visibility.setHidden(true);
  visibility.setHidden(false);
  t.mock.timers.tick(60000);
  await flush();
  assert.equal(calls, 3);
});

test("does not overlap slow queries or publish a result after unmount", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const visibility = new Visibility();
  let calls = 0;
  let resolve;
  const values = [];
  const stop = startGpuPolling(() => {
    calls++;
    return new Promise((done) => { resolve = done; });
  }, (v) => values.push(v), visibility);
  t.mock.timers.tick(60000);
  visibility.setHidden(true);
  visibility.setHidden(false);
  assert.equal(calls, 1);
  stop();
  resolve(42);
  await flush();
  t.mock.timers.tick(60000);
  assert.deepEqual(values, []);
  assert.equal(calls, 1);
});

test("initially hidden screens make no query; failures recover on the next sample", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const visibility = new Visibility();
  visibility.hidden = true;
  let calls = 0;
  const values = [];
  const stop = startGpuPolling(async () => {
    if (++calls === 1) throw new Error("GPU unavailable");
    return 42;
  }, (v) => values.push(v), visibility);
  t.mock.timers.tick(60000);
  assert.equal(calls, 0);
  visibility.setHidden(false);
  await flush();
  assert.deepEqual(values, [null]);
  t.mock.timers.tick(2000);
  await flush();
  assert.deepEqual(values, [null, 42]);
  stop();
});
