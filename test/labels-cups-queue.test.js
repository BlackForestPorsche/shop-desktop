"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { pathToFileURL } = require("node:url");
const path = require("node:path");

async function loadDetect() {
  const file = path.join(__dirname, "..", "labels", "shared", "detect.mjs");
  return import(pathToFileURL(file).href);
}

async function loadPrint() {
  const file = path.join(__dirname, "..", "labels", "shared", "print.mjs");
  return import(pathToFileURL(file).href);
}

test("lpstat -a names include hyphenated LabelWriter queues", async () => {
  const { parseCupsQueueNames } = await loadDetect();
  const names = parseCupsQueueNames(
    ["HP9130e accepting requests since Mon 23 Nov 2026 10:00:00 AM PST", "LabelWriter-550 accepting requests since Fri 20 Nov 2026 05:32:47 PM PST", ""].join(
      "\n",
    ),
  );
  assert.deepEqual(names, ["HP9130e", "LabelWriter-550"]);
});

test("cupsQueue adopts LabelWriter-550 when LabelWriter550 is gone", async () => {
  const { cupsQueue } = await loadDetect();
  const calls = [];
  const runFn = async (cmd, args) => {
    calls.push([cmd, ...args]);
    if (cmd === "lpstat" && args[0] === "-a") {
      return {
        code: 0,
        stdout: "HP9130e accepting requests since …\nLabelWriter-550 accepting requests since …\n",
        stderr: "",
      };
    }
    if (cmd === "lpstat" && args[0] === "-p" && args[1] === "LabelWriter-550") {
      return { code: 0, stdout: "printer LabelWriter-550 is idle.  enabled since …\n", stderr: "" };
    }
    if (cmd === "lpstat" && args[0] === "-v" && args[1] === "LabelWriter-550") {
      return {
        code: 0,
        stdout: "device for LabelWriter-550: usb://DYMO/LabelWriter%20550?serial=04445046063903\n",
        stderr: "",
      };
    }
    return { code: 1, stdout: "", stderr: "unexpected" };
  };
  const queue = await cupsQueue(runFn, {});
  assert.equal(queue.present, true);
  assert.equal(queue.state, "idle");
  assert.equal(queue.name, "LabelWriter-550");
  assert.match(queue.message, /LabelWriter-550/);
  assert.equal(calls[0][0], "lpstat");
});

test("cupsQueue honors LABELS_PRINTER override", async () => {
  const { cupsQueue } = await loadDetect();
  const runFn = async (cmd, args) => {
    if (cmd === "lpstat" && args[0] === "-a") {
      return { code: 0, stdout: "LabelWriter-550 accepting requests since …\n", stderr: "" };
    }
    return { code: 1, stdout: "", stderr: "nope" };
  };
  const missing = await cupsQueue(runFn, { LABELS_PRINTER: "FrontDesk" });
  assert.equal(missing.present, false);
  assert.match(missing.message, /LABELS_PRINTER/);
});

test("printArgs can target the hyphenated CUPS queue", async () => {
  const { printArgs } = await loadPrint();
  const args = printArgs("w79h252", "/tmp/label.pdf", "LabelWriter-550");
  assert.deepEqual(args.slice(0, 4), ["-d", "LabelWriter-550", "-o", "PageSize=w79h252"]);
  assert.equal(args.at(-1), "/tmp/label.pdf");
  // Always pass -d so the shop HP system default is never used for labels.
  assert.equal(args[0], "-d");
  assert.ok(!args.includes("-d") || args[1] !== "HP9130e");
});

test("cupsQueue picks LabelWriter even when HP is the CUPS default name listed first", async () => {
  const { cupsQueue } = await loadDetect();
  const runFn = async (cmd, args) => {
    if (cmd === "lpstat" && args[0] === "-a") {
      return {
        code: 0,
        stdout: "HP9130e accepting requests since …\nLabelWriter-550 accepting requests since …\n",
        stderr: "",
      };
    }
    if (cmd === "lpstat" && args[1] === "LabelWriter-550") {
      if (args[0] === "-p") return { code: 0, stdout: "printer LabelWriter-550 is idle.\n", stderr: "" };
      if (args[0] === "-v") return { code: 0, stdout: "device for LabelWriter-550: usb://DYMO/LabelWriter%20550\n", stderr: "" };
    }
    return { code: 1, stdout: "", stderr: "unexpected" };
  };
  const queue = await cupsQueue(runFn, {});
  assert.equal(queue.name, "LabelWriter-550");
  assert.notEqual(queue.name, "HP9130e");
});

/** Queues as { name: device address }. */
function cups(queues, printed = []) {
  return async (cmd, args) => {
    if (cmd === "lp") {
      printed.push(args[1]);
      return { code: 0, stdout: "request id is 1", stderr: "" };
    }
    if (args[0] === "-a") {
      return { code: 0, stdout: Object.keys(queues).map((name) => `${name} accepting requests\n`).join(""), stderr: "" };
    }
    const device = queues[args[1]];
    if (!device) return { code: 1, stdout: "", stderr: "unknown" };
    if (args[0] === "-v") return { code: 0, stdout: `device for ${args[1]}: ${device}\n`, stderr: "" };
    return { code: 0, stdout: `printer ${args[1]} is idle.\n`, stderr: "" };
  };
}

test("a DYMO-like name on the network never gets a label by itself", async () => {
  const { cupsQueue } = await loadDetect();
  const { sendPdfLinux } = await loadPrint();
  const network = { "DYMO-Front": "ipp://10.0.0.9/printers/DYMO", HP: "usb://HP/1" };
  const printed = [];
  const status = await cupsQueue(cups(network), {});
  assert.equal(status.present, false);
  assert.match(status.message, /DYMO-Front.*LABELS_PRINTER/);
  await assert.rejects(sendPdfLinux("/x.pdf", "w79h252", { run: cups(network, printed), env: {} }), /LABELS_PRINTER/);
  assert.deepEqual(printed, []);

  const env = { LABELS_PRINTER: "DYMO-Front" };
  await sendPdfLinux("/x.pdf", "w79h252", { run: cups(network, printed), env });
  const both = { ...network, "LabelWriter-550": "usb://DYMO/LabelWriter%20550?serial=1" };
  await sendPdfLinux("/x.pdf", "w79h252", { run: cups(both, printed), env: {} });
  assert.deepEqual(printed, ["DYMO-Front", "LabelWriter-550"]);
  assert.equal((await cupsQueue(cups(both), {})).name, "LabelWriter-550");
});
