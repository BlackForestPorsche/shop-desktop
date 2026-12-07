"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { pathToFileURL } = require("node:url");

async function loadWinprint() {
  const file = path.join(__dirname, "..", "labels", "shared", "winprint.mjs");
  return import(pathToFileURL(file).href);
}

async function loadPrint() {
  const file = path.join(__dirname, "..", "labels", "shared", "print.mjs");
  return import(pathToFileURL(file).href);
}

test("pickWindowsPrinter never chooses HP9130e when a LabelWriter queue exists", async () => {
  const { pickWindowsPrinter } = await loadWinprint();
  const pick = pickWindowsPrinter(["HP9130e", "DYMO LabelWriter 550"], {});
  assert.equal(pick.name, "DYMO LabelWriter 550");
  assert.equal(pick.reason, "pattern");
  assert.notEqual(pick.name, "HP9130e");
});

test("pickWindowsPrinter matches hyphenated and bare LabelWriter names", async () => {
  const { pickWindowsPrinter } = await loadWinprint();
  assert.equal(pickWindowsPrinter(["HP9130e", "LabelWriter-550"], {}).name, "LabelWriter-550");
  assert.equal(pickWindowsPrinter(["LabelWriter550", "HP9130e"], {}).name, "LabelWriter550");
  assert.equal(pickWindowsPrinter(["HP9130e"], {}).name, "");
});

test("LABELS_PRINTER override never falls back to the OS default HP", async () => {
  const { pickWindowsPrinter, noWindowsPrinterMessage } = await loadWinprint();
  const missing = pickWindowsPrinter(["HP9130e", "DYMO LabelWriter 550"], { LABELS_PRINTER: "FrontDesk" });
  assert.equal(missing.name, "");
  assert.equal(missing.reason, "override-missing");
  assert.match(noWindowsPrinterMessage(missing), /LABELS_PRINTER/);
});

test("parseWindowsPrinterList keeps Default=false so HP can stay OS default", async () => {
  const { parseWindowsPrinterList, windowsQueueStatus, pickWindowsPrinter } = await loadWinprint();
  const rows = parseWindowsPrinterList(
    JSON.stringify([
      {
        Name: "HP9130e",
        PortName: "USB001",
        DriverName: "HP OfficeJet Pro 9130e",
        PrinterStatus: 3,
        WorkOffline: false,
        Default: true,
      },
      {
        Name: "DYMO LabelWriter 550",
        PortName: "USB002",
        DriverName: "DYMO LabelWriter 550",
        PrinterStatus: 3,
        WorkOffline: false,
        Default: false,
      },
    ]),
  );
  assert.equal(rows[0].isDefault, true);
  assert.equal(rows[1].isDefault, false);
  const pick = pickWindowsPrinter(
    rows.map((row) => row.name),
    {},
  );
  assert.equal(pick.name, "DYMO LabelWriter 550");
  const status = windowsQueueStatus(
    rows.find((row) => row.name === pick.name),
    pick.name,
  );
  assert.equal(status.present, true);
  assert.equal(status.state, "idle");
  assert.match(status.message, /DYMO LabelWriter 550/);
});

test("sendPdfWindows prints to the DYMO queue and never targets HP9130e", async () => {
  const { sendPdfWindows } = await loadPrint();
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "bft-winprint-"));
  const pdfPath = path.join(dir, "label.pdf");
  fs.writeFileSync(pdfPath, "%PDF-1.4");
  const printEnvs = [];
  const result = await sendPdfWindows(pdfPath, {
    pageKey: "w79h252",
    deps: {
      env: {},
      exists: () => false,
      run: async (cmd, args, _timeout, opts = {}) => {
        if (String(args || []).includes("-Command")) {
          return {
            code: 0,
            stdout: JSON.stringify([
              { Name: "HP9130e", PortName: "USB001", DriverName: "HP", PrinterStatus: 3, WorkOffline: false, Default: true },
              {
                Name: "DYMO LabelWriter 550",
                PortName: "USB002",
                DriverName: "DYMO",
                PrinterStatus: 3,
                WorkOffline: false,
                Default: false,
              },
            ]),
            stderr: "",
          };
        }
        printEnvs.push(opts.env || {});
        return { code: 0, stdout: "DYMO LabelWriter 550\n", stderr: "" };
      },
    },
  });
  assert.equal(result.job, "DYMO LabelWriter 550");
  assert.equal(printEnvs.length, 1);
  assert.equal(printEnvs[0].LABELS_PS_PRINTER, "DYMO LabelWriter 550");
  assert.notEqual(printEnvs[0].LABELS_PS_PRINTER, "HP9130e");
});
