"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

// Other accounts on the desk can read the command line of a running program.
test("the Firefox script keeps the shop session off the curl command line", () => {
  const text = fs.readFileSync(path.join(__dirname, "..", "scripts", "open-firefox-signed-in.sh"), "utf8");
  assert.match(text, /printf 'Authorization: Bearer %s\\n' "\$token" \| curl /);
  assert.doesNotMatch(text, /-H "Authorization/);
});

test("the Firefox script keeps the one-time link off the browser command line", () => {
  const text = fs.readFileSync(path.join(__dirname, "..", "scripts", "open-firefox-signed-in.sh"), "utf8");
  assert.doesNotMatch(text, /(?:firefox|xdg-open) "\$url"/);
  assert.match(text, /exec firefox "\$page"/);
});

test("the Plasma widget never puts the session or a PIN into a command", () => {
  const ui = path.join(__dirname, "..", "plasma", "plasmoids", "com.blackforestautomotive.shop", "contents", "ui");
  const text = fs.readFileSync(path.join(ui, "main.qml"), "utf8");
  const commands = [...text.matchAll(/(?:runHelper|executable\.exec)\(([^\n]*)/g)].map((m) => m[1]);
  assert.ok(commands.length >= 4);
  for (const command of commands) {
    assert.doesNotMatch(command, /token|pin|payload|JSON/i, command);
  }
});

test("every label in the Plasma widget shows plain text", () => {
  const ui = path.join(__dirname, "..", "plasma", "plasmoids", "com.blackforestautomotive.shop", "contents", "ui");
  const text = fs.readFileSync(path.join(ui, "main.qml"), "utf8");
  const labels = text.match(/(?:\.Label|\.Heading) \{/g).length;
  assert.equal(text.match(/(?:\.Label|\.Heading) \{\r?\n\s+textFormat: Text\.PlainText/g).length, labels);
});
