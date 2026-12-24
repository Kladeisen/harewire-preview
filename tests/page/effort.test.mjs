// What becomes of a level when another model takes over.
import assert from "node:assert/strict";
import { test } from "node:test";
import { take } from "./parts.mjs";

const { EFFORT } = take(["plain", "words", "effort"], ["EFFORT"]);
const { nearest, words } = EFFORT;

test("a level the model has stays", () => {
  assert.equal(nearest("high", ["low", "high", "max"]), "high");
  assert.equal(nearest("", ["low", "high"]), "");
});

test("a level it does not have becomes the next weaker one, never a stronger one if there is a weaker", () => {
  assert.equal(nearest("medium", ["low", "high", "max"]), "low");
  assert.equal(nearest("max", ["off", "low", "medium", "xhigh"]), "xhigh");
  assert.equal(nearest("high", ["off", "low", "medium", "xhigh"]), "medium");
  assert.equal(nearest("low", ["medium", "high"]), "medium");
  assert.equal(nearest("minimal", ["none", "low"]), "low");
});

test("models that only think or do not", () => {
  assert.equal(nearest("high", ["off", "on"]), "on");
  assert.equal(nearest("off", ["off", "on"]), "off");
  assert.equal(nearest("on", ["low", "high"]), "");
  assert.equal(nearest("off", ["low", "high"]), "");
  assert.equal(nearest("high", []), "");
});

test("a level nobody has heard of has a name all the same", () => {
  assert.equal(words("high"), "High effort");
  assert.equal(words("turbo"), "Turbo effort");
  assert.equal(nearest("turbo", ["low", "high"]), "");
  assert.equal(nearest("turbo", ["turbo"]), "turbo");
});
