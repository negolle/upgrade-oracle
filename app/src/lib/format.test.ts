// Run with: npm test (Node 22.6+ strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { fmtNum } from "./format.ts";

test("whole numbers keep their zeros", () => {
  assert.equal(fmtNum(100, 0), "100");
  assert.equal(fmtNum(250), "250");
  assert.equal(fmtNum(10), "10");
  assert.equal(fmtNum(20, 0), "20");
});

test("decimals lose only their trailing zeros", () => {
  assert.equal(fmtNum(1.5), "1,5");
  assert.equal(fmtNum(1.25), "1,25");
  assert.equal(fmtNum(2), "2");
  assert.equal(fmtNum(12.34), "12,3");
  assert.equal(fmtNum(0.05), "0,05");
});
