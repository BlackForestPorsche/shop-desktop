"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const { deflateSync } = require("node:zlib");

const shared = (name) => import(pathToFileURL(path.join(__dirname, "..", "labels", "shared", name)).href);

/** A real 1-bit PNG of the given size. pdf-lib does not check the chunk CRCs. */
function blankPng(width, height) {
  const chunk = (type, data) => {
    const length = Buffer.alloc(4);
    length.writeUInt32BE(data.length);
    return Buffer.concat([length, Buffer.from(type, "latin1"), data, Buffer.alloc(4)]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 1;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(Buffer.alloc((Math.ceil(width / 8) + 1) * height))),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

test("the largest label at 300 dpi still becomes a PDF", async () => {
  const { pngToPdf } = await shared("print.mjs");
  const { FALLBACK_MEDIA } = await shared("media.mjs");
  const largest = FALLBACK_MEDIA.reduce((a, b) => (a.widthPt * a.heightPt > b.widthPt * b.heightPt ? a : b));
  const px = (pt) => Math.ceil((pt * 300) / 72);
  const pdf = await pngToPdf(
    blankPng(px(largest.widthPt), px(largest.heightPt)),
    largest.widthPt,
    largest.heightPt,
    1,
  );
  assert.equal(Buffer.from(pdf).toString("latin1", 0, 4), "%PDF");
});

test("a small file that claims a huge, empty or non-PNG image is refused before decoding", async () => {
  const { pngToPdf } = await shared("print.mjs");
  const claim = (width, height) => {
    const png = blankPng(8, 8);
    png.writeUInt32BE(width, 16);
    png.writeUInt32BE(height, 20);
    return png;
  };
  await assert.rejects(pngToPdf(claim(60_000, 60_000), 79, 252, 1), /too large/);
  await assert.rejects(pngToPdf(claim(5_000, 4_001), 79, 252, 1), /too large/);
  await assert.rejects(pngToPdf(claim(0, 100), 79, 252, 1), /too large/);
  await assert.rejects(pngToPdf(Buffer.from("not a png, but long enough to print"), 79, 252, 1), /not a PNG/);
});
