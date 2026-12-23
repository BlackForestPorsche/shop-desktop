"use strict";

// Runs the script of assets/widget.html against a small stand-in for the page.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const html = fs.readFileSync(path.join(__dirname, "..", "assets", "widget.html"), "utf8");
const script = /<script>([\s\S]*?)<\/script>/.exec(html)[1];

async function openPage() {
  const elements = new Map();
  const get = (id) => {
    if (!elements.has(id)) {
      elements.set(id, {
        value: "",
        dataset: {},
        classList: { add() {}, remove() {}, toggle() {} },
        addEventListener() {},
        focus() {},
      });
    }
    return elements.get(id);
  };
  let render = null;
  const window = {
    shopWidget: { onState: (fn) => (render = fn), getState: async () => state(null) },
  };
  vm.runInNewContext(script, { document: { getElementById: get }, window });
  await new Promise((resolve) => setImmediate(resolve));
  return { get, render };
}

function state(person) {
  return {
    session: person ? { person } : null,
    views: [],
    viewId: "notes",
    canCreateNotes: true,
    deskPeople: ["logan", "stephen"],
    viewPayload: null,
  };
}

test("an unsent note is kept for its writer and cleared for anybody else", async () => {
  const { get, render } = await openPage();
  render(state("logan"));
  get("note-text").value = "Private";
  get("recipient").selectedIndex = 1;
  render(state("logan"));
  render(state(null));
  render(state("logan"));
  assert.equal(get("note-text").value, "Private");
  assert.equal(get("recipient").selectedIndex, 1);

  render(state(null));
  render(state("stephen"));
  assert.equal(get("note-text").value, "");
  assert.equal(get("recipient").selectedIndex, 1, "the list starts at the new person");
  get("recipient").selectedIndex = 0;
  render(state("logan"));
  assert.equal(get("recipient").selectedIndex, 0);
});
