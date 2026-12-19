import test from "node:test";
import assert from "node:assert/strict";
import { APP_NAME } from "../dist/app.js";

test("app exports name", () => {
  assert.equal(APP_NAME, "anvil-ui");
});
