"use strict";

/** Canvas drawing for the pirate idle overlay (ships, flags, FX, water). */

const { BRAND_BLUE } = require("./idle-fleet");
const { FLAG_ICONS } = require("./idle-combat");

const SINK_SECONDS = 1.35;

function sailPalette(ship) {
  const kind = ship && ship.cosmetics && ship.cosmetics.sails;
  if (kind === "solid") return ["#f3ecdf", "#f3ecdf", "#e7dcc8"];
  if (kind === "check") return ["#f4efe4", "#1a140f", "#f4efe4"];
  if (kind === "blue") return ["#0582ff", "#d7e8ff", "#0460c4"];
  return null;
}

function hullTier(ship) {
  if (!ship) return "full";
  if (
    ship.boss ||
    ship.type === "galleon" ||
    ship.type === "manowar" ||
    ship.type === "blackgalleon" ||
    ship.type === "dreadnought" ||
    ship.type === "leviathan"
  ) {
    return "heavy";
  }
  if (
    ship.type === "sloop" ||
    ship.type === "raider" ||
    ship.type === "serpent" ||
    ship.type === "ray"
  ) {
    return "light";
  }
  return "full";
}

/** Sea-monster silhouettes (shared ambient + combat). Ships keep style lottery. */
function drawMonsterSprite(c, ship) {
  const kind = ship && ship.type;
  c.save();
  if (kind === "serpent") {
    c.strokeStyle = "#4ecf8a";
    c.fillStyle = "#163828";
    c.lineWidth = 7;
    c.lineCap = "round";
    c.beginPath();
    c.moveTo(-40, 6);
    c.quadraticCurveTo(-18, -18, 2, 2);
    c.quadraticCurveTo(18, 16, 38, -4);
    c.stroke();
    c.beginPath();
    c.ellipse(38, -6, 12, 8, -0.3, 0, Math.PI * 2);
    c.fill();
    c.fillStyle = "#9dffc8";
    c.beginPath();
    c.arc(42, -8, 2.2, 0, Math.PI * 2);
    c.fill();
    c.strokeStyle = "#7dffb2";
    c.lineWidth = 1.4;
    for (let i = 0; i < 4; i++) {
      const x = -28 + i * 14;
      c.beginPath();
      c.moveTo(x, 2 + (i % 2) * 4);
      c.lineTo(x + 4, -6 + (i % 2) * 4);
      c.stroke();
    }
  } else if (kind === "siren") {
    c.fillStyle = "#2a1a40";
    c.beginPath();
    c.moveTo(-8, 10);
    c.quadraticCurveTo(0, -28, 18, -6);
    c.quadraticCurveTo(28, 8, 8, 16);
    c.closePath();
    c.fill();
    c.fillStyle = "#c9a6ff";
    c.beginPath();
    c.arc(10, -10, 7, 0, Math.PI * 2);
    c.fill();
    c.strokeStyle = "rgba(201,166,255,0.85)";
    c.lineWidth = 2;
    c.beginPath();
    c.moveTo(-6, 4);
    c.quadraticCurveTo(-22, -8, -30, 12);
    c.moveTo(2, 8);
    c.quadraticCurveTo(-10, 18, -24, 22);
    c.stroke();
    c.fillStyle = "#f0e6ff";
    c.beginPath();
    c.arc(12, -11, 1.6, 0, Math.PI * 2);
    c.fill();
  } else if (kind === "tentacle") {
    c.strokeStyle = "#6e8f52";
    c.fillStyle = "#24361c";
    c.lineWidth = 10;
    c.lineCap = "round";
    c.beginPath();
    c.moveTo(-6, 28);
    c.quadraticCurveTo(-28, 4, -8, -18);
    c.quadraticCurveTo(10, -34, 22, -10);
    c.stroke();
    c.beginPath();
    c.arc(22, -10, 11, 0, Math.PI * 2);
    c.fill();
    c.fillStyle = "#9bb86e";
    for (let i = 0; i < 5; i++) {
      c.beginPath();
      c.arc(-4 + i * 5, 8 - i * 7, 2.2, 0, Math.PI * 2);
      c.fill();
    }
  } else if (kind === "ray") {
    // Manta ray — wide wing silhouette, easy to tell from ships.
    c.fillStyle = "#1a3048";
    c.beginPath();
    c.moveTo(-8, 4);
    c.quadraticCurveTo(-42, -6, -48, 10);
    c.quadraticCurveTo(-20, 18, 0, 12);
    c.quadraticCurveTo(20, 18, 48, 10);
    c.quadraticCurveTo(42, -6, 8, 4);
    c.quadraticCurveTo(18, -8, 0, -10);
    c.quadraticCurveTo(-18, -8, -8, 4);
    c.closePath();
    c.fill();
    c.fillStyle = "#2a4860";
    c.beginPath();
    c.ellipse(0, 2, 14, 6, 0, 0, Math.PI * 2);
    c.fill();
    c.strokeStyle = "#7eb6ff";
    c.lineWidth = 1.5;
    c.beginPath();
    c.moveTo(0, -8);
    c.quadraticCurveTo(6, 2, 0, 12);
    c.stroke();
    c.fillStyle = "#9fd0ff";
    c.beginPath();
    c.arc(-6, -2, 1.8, 0, Math.PI * 2);
    c.arc(6, -2, 1.8, 0, Math.PI * 2);
    c.fill();
    c.strokeStyle = "#4a6880";
    c.lineWidth = 2;
    c.beginPath();
    c.moveTo(0, 12);
    c.quadraticCurveTo(8, 22, 4, 30);
    c.stroke();
  } else {
    // Leviathan / default boss monster
    c.fillStyle = "#0c2430";
    c.beginPath();
    c.ellipse(-4, 4, 54, 20, 0, 0, Math.PI * 2);
    c.fill();
    c.fillStyle = "#163848";
    c.beginPath();
    c.moveTo(30, 0);
    c.lineTo(62, -8);
    c.lineTo(58, 10);
    c.closePath();
    c.fill();
    c.fillStyle = "#1a4058";
    c.beginPath();
    c.moveTo(-8, -14);
    c.lineTo(6, -42);
    c.lineTo(18, -12);
    c.closePath();
    c.fill();
    c.strokeStyle = "#7eb6ff";
    c.lineWidth = 2;
    c.beginPath();
    c.moveTo(-40, 8);
    c.quadraticCurveTo(-20, 22, 8, 14);
    c.stroke();
    c.fillStyle = "#9fd0ff";
    c.beginPath();
    c.arc(40, -2, 3, 0, Math.PI * 2);
    c.fill();
    if (ship && ship.boss) drawBossCrown(c);
  }
  c.restore();
}

function drawBossCrown(c) {
  c.save();
  c.translate(-36, -18);
  c.fillStyle = "#f5c542";
  c.fillRect(-8, 0, 16, 3);
  c.fillRect(-7, -6, 3, 6);
  c.fillRect(-1.5, -9, 3, 9);
  c.fillRect(4, -6, 3, 6);
  c.restore();
}

/** Chunky arcade galleon: readable gun deck, stern castle, striped sails. Nose to +x. */
function drawPixelShip(c, ship) {
  const tier = hullTier(ship);
  const light = tier === "light";
  const heavy = tier === "heavy";
  const hullW = light ? 70 : heavy ? 96 : 84;
  const hullX = light ? -32 : heavy ? -46 : -40;
  c.fillStyle = "#24160e";
  c.fillRect(hullX, 2, hullW, heavy ? 16 : 13);
  c.fillStyle = "#6b3e22";
  c.fillRect(hullX + 3, -8, hullW - 8, 12);
  c.fillStyle = "#8a5530";
  c.fillRect(hullX + 6, -10, hullW - 22, 5);
  c.fillStyle = "#140c08";
  const ports = light ? 3 : heavy ? 6 : 4;
  for (let i = 0; i < ports; i++) {
    const px = hullX + 12 + i * 11;
    c.fillRect(px, -3, 5, 4);
    if (heavy) c.fillRect(px, 3, 5, 3);
    c.fillStyle = "#e8a04a";
    c.fillRect(px + 1, -2, 2, 2);
    c.fillStyle = "#140c08";
  }
  c.fillStyle = "#3d2616";
  c.fillRect(hullX, -18, 16, 12);
  c.fillStyle = "#f5c542";
  c.fillRect(hullX + 3, -16, 4, 3);
  c.fillStyle = "#c9a36a";
  c.fillRect(hullX + hullW - 14, -8, 10, 6);
  c.strokeStyle = "#2a1a10";
  c.lineWidth = 2;
  c.beginPath();
  c.moveTo(hullX + hullW - 6, -6);
  c.lineTo(hullX + hullW + 12, -12);
  c.stroke();
  const masts = light
    ? [{ x: -2, h: 40, sw: 22 }]
    : heavy
      ? [{ x: -18, h: 44, sw: 20 }, { x: 0, h: 56, sw: 24 }, { x: 18, h: 38, sw: 16 }]
      : [{ x: -14, h: 42, sw: 20 }, { x: 2, h: 52, sw: 22 }, { x: 18, h: 34, sw: 14 }];
  for (const m of masts) {
    c.fillStyle = "#1a120c";
    c.fillRect(m.x, -8 - m.h, 3, m.h);
    const stripes = 4;
    const sw = m.sw / stripes;
    const sailTop = -6 - m.h;
    const sailH = Math.round(m.h * 0.62);
    const palette = sailPalette(ship);
    for (let i = 0; i < stripes; i++) {
      c.fillStyle = palette ? palette[i % palette.length] : i % 2 ? "#f3ecdf" : "#9d2c22";
      c.fillRect(m.x + 4 + i * sw, sailTop, sw + 0.4, sailH);
    }
    c.fillStyle = "#5c3b24";
    c.fillRect(m.x - 1, -8, 5, 3);
  }
  // Deck rail + cabin window — reads clearer at idle distances.
  c.fillStyle = "#d8c4a0";
  c.fillRect(hullX + 10, -9, hullW - 28, 1.5);
  c.fillStyle = "#7ec8ff";
  c.fillRect(hullX + 5, -15, 5, 3);
  if (ship && ship.boss) drawBossCrown(c);
}

/** Desk-black hull, brand-blue sails, gunports cut out of the sheer. Nose to +x. */
function drawSilhouetteShip(c, ship) {
  const tier = hullTier(ship);
  const light = tier === "light";
  const heavy = tier === "heavy";
  const bow = light ? 40 : heavy ? 50 : 46;
  c.fillStyle = "#07090d";
  c.beginPath();
  c.moveTo(-bow, 2);
  c.lineTo(-bow + 8, -12);
  c.lineTo(bow - 16, -8);
  c.lineTo(bow, -2);
  c.quadraticCurveTo(8, 16, -bow + 4, 8);
  c.closePath();
  c.fill();
  c.fillStyle = "#10141c";
  c.fillRect(-bow, -14, 18, 10);
  c.fillStyle = "#07090d";
  const ports = light ? 3 : heavy ? 6 : 4;
  for (let i = 0; i < ports; i++) {
    c.fillRect(-bow + 22 + i * 9, -2, 4, 3);
    if (heavy) c.fillRect(-bow + 22 + i * 9, 3, 4, 2);
  }
  c.strokeStyle = "#07090d";
  c.lineWidth = 2;
  c.beginPath();
  c.moveTo(bow - 4, -6);
  c.lineTo(bow + 14, -14);
  c.stroke();
  const masts = light
    ? [{ x: -2, top: -48, sail: 18 }]
    : heavy
      ? [{ x: -16, top: -50, sail: 16 }, { x: 0, top: -62, sail: 20 }, { x: 16, top: -44, sail: 14 }]
      : [{ x: -14, top: -48, sail: 16 }, { x: 2, top: -58, sail: 18 }, { x: 16, top: -40, sail: 12 }];
  c.fillStyle = "#07090d";
  for (const m of masts) c.fillRect(m.x, m.top, 2.4, -m.top - 6);
  const blues = sailPalette(ship) || [BRAND_BLUE, "#0460c4", "#7eb6ff"];
  masts.forEach((m, i) => {
    c.fillStyle = blues[i % blues.length];
    c.beginPath();
    c.moveTo(m.x + 2, m.top + 4);
    c.lineTo(m.x + 2 + m.sail, (m.top + -6) / 2);
    c.lineTo(m.x + 2, -8);
    c.closePath();
    c.fill();
  });
  // Brand accent rail so silhouette fleets don't melt into dark water.
  c.strokeStyle = BRAND_BLUE;
  c.globalAlpha = 0.85;
  c.lineWidth = 1.4;
  c.beginPath();
  c.moveTo(-bow + 10, -10);
  c.lineTo(bow - 18, -7);
  c.stroke();
  c.globalAlpha = 1;
  if (ship && ship.boss) drawBossCrown(c);
}

/** Pen-and-ink hull: planks, rigging, billowed sails. Nose to +x. */
function drawInkShip(c, ship) {
  const tier = hullTier(ship);
  const light = tier === "light";
  const heavy = tier === "heavy";
  const bow = light ? 38 : heavy ? 50 : 44;
  c.fillStyle = "#8d6240";
  c.strokeStyle = "#1a140f";
  c.lineWidth = 2;
  c.beginPath();
  c.moveTo(-bow + 6, -10);
  c.lineTo(bow - 10, -8);
  c.lineTo(bow, 0);
  c.quadraticCurveTo(4, 18, -bow, 4);
  c.lineTo(-bow + 4, -8);
  c.closePath();
  c.fill();
  c.stroke();
  c.strokeStyle = "rgba(26,20,15,0.35)";
  c.lineWidth = 1;
  for (let x = -bow + 14; x < bow - 16; x += 7) {
    c.beginPath();
    c.moveTo(x, -6);
    c.lineTo(x + 5, 8);
    c.stroke();
  }
  c.strokeStyle = "#1a140f";
  c.lineWidth = 1.4;
  c.beginPath();
  c.moveTo(-bow + 10, -2);
  c.lineTo(bow - 14, -2);
  c.stroke();
  const ports = light ? 2 : heavy ? 5 : 3;
  c.fillStyle = "#1a140f";
  for (let i = 0; i < ports; i++) {
    c.beginPath();
    c.arc(-bow + 20 + i * 10, 1, 2.1, 0, Math.PI * 2);
    c.fill();
  }
  c.strokeStyle = "#1a140f";
  c.lineWidth = 2;
  c.beginPath();
  c.moveTo(bow - 6, -6);
  c.lineTo(bow + 12, -13);
  c.stroke();
  const masts = light
    ? [{ x: -2, top: -50, sail: 20 }]
    : heavy
      ? [{ x: -16, top: -48, sail: 16 }, { x: 0, top: -60, sail: 22 }, { x: 18, top: -42, sail: 14 }]
      : [{ x: -14, top: -46, sail: 16 }, { x: 2, top: -56, sail: 20 }, { x: 16, top: -40, sail: 13 }];
  c.strokeStyle = "#1a140f";
  c.lineWidth = 1.6;
  for (const m of masts) {
    c.beginPath();
    c.moveTo(m.x, -8);
    c.lineTo(m.x, m.top);
    c.stroke();
  }
  const inkSails = sailPalette(ship);
  c.fillStyle = inkSails ? inkSails[0] : "#f4efe4";
  masts.forEach((m) => {
    c.beginPath();
    c.moveTo(m.x, m.top + 3);
    c.quadraticCurveTo(m.x + m.sail, m.top + 16, m.x + m.sail - 2, -12);
    c.lineTo(m.x, -10);
    c.closePath();
    c.fill();
    c.stroke();
  });
  c.strokeStyle = "rgba(26,20,15,0.45)";
  c.lineWidth = 0.8;
  if (masts.length > 1) {
    c.beginPath();
    c.moveTo(masts[0].x, masts[0].top + 2);
    c.lineTo(masts[masts.length - 1].x, masts[masts.length - 1].top + 6);
    c.stroke();
  }
  c.fillStyle = "#9d2c22";
  c.beginPath();
  c.arc(-bow + 16, -16, 3.2, 0, Math.PI * 2);
  c.fill();
  // Wash highlight along the sheer for ink readability.
  c.strokeStyle = "rgba(255, 244, 220, 0.35)";
  c.lineWidth = 1.1;
  c.beginPath();
  c.moveTo(-bow + 8, -8);
  c.quadraticCurveTo(0, -12, bow - 12, -6);
  c.stroke();
  if (ship && ship.boss) drawBossCrown(c);
}

/** Night-harbor wire hull. Glow only on the flagship and bosses — hordes stay cheap. */
function drawNeonShip(c, ship) {
  const id = ship && ship.id ? ship.id : 0;
  const glow = id % 2 === 0 ? "#2ef3ff" : "#ff3fd6";
  const tier = hullTier(ship);
  const light = tier === "light";
  const heavy = tier === "heavy";
  const hot = ship && (ship.boss || ship.role === "player" || ship.gilded);
  const bow = light ? 38 : heavy ? 50 : 44;
  if (hot) {
    c.shadowColor = glow;
    c.shadowBlur = 12;
  }
  c.strokeStyle = glow;
  c.lineWidth = heavy ? 2.4 : 1.8;
  c.beginPath();
  c.moveTo(-bow + 4, -10);
  c.lineTo(bow - 12, -8);
  c.lineTo(bow, -1);
  c.quadraticCurveTo(0, 16, -bow, 3);
  c.closePath();
  c.stroke();
  c.lineWidth = 1.2;
  const ports = light ? 2 : heavy ? 5 : 3;
  for (let i = 0; i < ports; i++) {
    c.beginPath();
    c.arc(-bow + 18 + i * 11, 0, 1.7, 0, Math.PI * 2);
    c.stroke();
  }
  c.beginPath();
  c.moveTo(bow - 8, -6);
  c.lineTo(bow + 12, -13);
  c.stroke();
  const masts = light
    ? [{ x: -2, top: -48, sail: 16 }]
    : heavy
      ? [{ x: -16, top: -50, sail: 14 }, { x: 0, top: -62, sail: 18 }, { x: 16, top: -42, sail: 12 }]
      : [{ x: -14, top: -46, sail: 14 }, { x: 2, top: -56, sail: 16 }, { x: 16, top: -38, sail: 12 }];
  c.beginPath();
  for (const m of masts) {
    c.moveTo(m.x, -8);
    c.lineTo(m.x, m.top);
  }
  c.stroke();
  const neonSails = sailPalette(ship);
  c.save();
  c.globalAlpha = hot ? 0.28 : 0.4;
  c.fillStyle = neonSails ? neonSails[0] : glow;
  masts.forEach((m) => {
    const mid = (m.top + -10) / 2;
    c.beginPath();
    c.moveTo(m.x, m.top + 8);
    c.lineTo(m.x + m.sail, mid);
    c.lineTo(m.x, -12);
    c.closePath();
    c.fill();
  });
  c.restore();
  c.strokeStyle = glow;
  c.lineWidth = 1.6;
  masts.forEach((m) => {
    const mid = (m.top + -10) / 2;
    c.beginPath();
    c.moveTo(m.x, m.top + 8);
    c.lineTo(m.x + m.sail, mid);
    c.lineTo(m.x, -12);
    c.closePath();
    c.stroke();
  });
  c.shadowBlur = 0;
  // Soft pulse on hot neon hulls so the lottery style stays distinct in fleets.
  if (hot) {
    const pulse = 0.35 + 0.35 * (0.5 + 0.5 * Math.sin((ship.bob || 0) * 3));
    c.globalAlpha = pulse;
    c.strokeStyle = glow;
    c.lineWidth = 3.2;
    c.beginPath();
    c.ellipse(0, 2, bow * 0.55, 10, 0, 0, Math.PI * 2);
    c.stroke();
    c.globalAlpha = 1;
  }
  if (ship && ship.boss) drawBossCrown(c);
}


function drawShipSprite(c, ship) {
  switch (ship.style) {
    case "pixel":
      drawPixelShip(c, ship);
      break;
    case "silhouette":
      drawSilhouetteShip(c, ship);
      break;
    case "ink":
      drawInkShip(c, ship);
      break;
    case "neon":
    default:
      drawNeonShip(c, ship);
      break;
  }
}

function flagTop(ship) {
  const tier = hullTier(ship);
  if (tier === "light") return -50;
  if (tier === "heavy") return -66;
  return -58;
}

function drawTrim(c, ship) {
  const trim = ship && ship.cosmetics && ship.cosmetics.trim;
  if (!trim || trim === "none") return;
  const color = trim === "gold" ? "#f5c542" : trim === "blood" ? "#9d2c22" : BRAND_BLUE;
  c.save();
  c.strokeStyle = color;
  c.globalAlpha = 0.95;
  c.lineWidth = 2.2;
  c.beginPath();
  c.moveTo(-34, 7);
  c.lineTo(30, 5);
  c.stroke();
  c.restore();
}

function drawFigurehead(c, ship) {
  const fig = ship && ship.cosmetics && ship.cosmetics.figure;
  if (!fig || fig === "none") return;
  c.save();
  c.translate(42, -4);
  if (fig === "bull") {
    c.fillStyle = "#1a140f";
    c.beginPath();
    c.moveTo(-2, 4);
    c.lineTo(16, -1);
    c.lineTo(6, 8);
    c.closePath();
    c.fill();
    c.fillRect(4, -10, 2, 7);
    c.fillRect(9, -10, 2, 7);
  } else {
    c.strokeStyle = "#7ea35a";
    c.lineWidth = 2;
    c.beginPath();
    c.arc(4, 2, 8, 0.4, Math.PI * 1.45);
    c.stroke();
    c.beginPath();
    c.arc(8, 0, 4, 0.2, Math.PI);
    c.stroke();
  }
  c.restore();
}

function drawFlag(c, ship, t) {
  const player = ship.role === "player";
  const wave = Math.sin(t * 0.006 + ship.id) * 1.6;
  const top = flagTop(ship);
  c.save();
  c.strokeStyle = "#16120e";
  c.lineWidth = 1.6;
  c.beginPath();
  c.moveTo(0, -6);
  c.lineTo(0, top);
  c.stroke();
  c.beginPath();
  c.moveTo(0, top);
  c.lineTo(-26, top + 3 + wave);
  c.lineTo(-26, top + 18 + wave);
  c.lineTo(0, top + 15);
  c.closePath();
  c.fillStyle = player ? BRAND_BLUE : "#0d1117";
  c.fill();
  c.strokeStyle = player ? "#ffffff" : "rgba(255,255,255,0.35)";
  c.lineWidth = 0.8;
  c.stroke();

  c.fillStyle = "#ffffff";
  const pennant = ship.cosmetics && ship.cosmetics.pennant;
  const kind = pennant && pennant !== "skull" ? pennant : player ? "coupe" : ship.flag || "skull";
  const icon = FLAG_ICONS[kind];
  if (icon) {
    const cell = 1.15;
    const x0 = -20;
    const y0 = top + 4 + wave * 0.35;
    for (let r = 0; r < icon.length; r++) {
      for (let q = 0; q < icon[r].length; q++) {
        if (icon[r][q] === "X") c.fillRect(x0 + q * cell, y0 + r * cell, cell + 0.12, cell + 0.12);
      }
    }
  } else {
    const cx = -13;
    const cy = top + 9 + wave * 0.35;
    c.beginPath();
    c.arc(cx, cy - 0.8, 3.4, 0, Math.PI * 2);
    c.fill();
    c.fillRect(cx - 1.4, cy + 1, 2.8, 1.6);
    c.fillStyle = "#0d1117";
    c.fillRect(cx - 1.6, cy - 1.3, 1.1, 1.1);
    c.fillRect(cx + 0.5, cy - 1.3, 1.1, 1.1);
  }
  c.restore();
}

function drawHpBar(c, x, y, w, hp, maxHp, color) {
  c.save();
  c.fillStyle = "rgba(4, 8, 14, 0.88)";
  c.strokeStyle = "rgba(255,255,255,0.35)";
  c.lineWidth = 1;
  c.fillRect(x - w / 2 - 2, y - 3, w + 4, 10);
  c.strokeRect(x - w / 2 - 2, y - 3, w + 4, 10);
  if (maxHp > 12) {
    const p = Math.max(0, Math.min(1, maxHp > 0 ? hp / maxHp : 0));
    c.fillStyle = color;
    c.fillRect(x - w / 2, y - 1, Math.max(0, w * p), 6);
    c.restore();
    return;
  }
  const pips = Math.max(1, maxHp | 0);
  const gap = 1.5;
  const pw = (w - gap * (pips - 1)) / pips;
  for (let i = 0; i < pips; i++) {
    c.fillStyle = i < hp ? color : "rgba(255,255,255,0.2)";
    c.fillRect(x - w / 2 + i * (pw + gap), y - 1, Math.max(1, pw), 6);
  }
  c.restore();
}

/**
 * @param {CanvasRenderingContext2D} c
 * @param {object} ship
 * @param {{ t: number, showHp: boolean }} opts
 */
function drawShipFull(c, ship, opts) {
  const sinking = ship.sinking > 0;
  const sinkDrop = sinking ? (SINK_SECONDS - ship.sinking) * 26 : 0;
  let fade = sinking ? Math.max(0.15, ship.sinking / SINK_SECONDS) : 1;
  if (ship.retire > 0) fade = Math.min(fade, ship.retire);
  const bobY = Math.sin(ship.bob) * 4;
  const y = ship.y + bobY + sinkDrop;
  const s = ship.scale;

  const headed = Number.isFinite(ship.heading);
  const hullRot = headed ? Math.atan2(-Math.cos(ship.heading), -Math.sin(ship.heading)) : 0;

  c.save();
  c.globalAlpha = fade * 0.4;
  c.fillStyle = "#01040a";
  c.translate(ship.x, ship.y + 16);
  if (headed) c.rotate(hullRot);
  c.beginPath();
  c.ellipse(0, 0, 50 * s, 8 * s, 0, 0, Math.PI * 2);
  c.fill();
  c.restore();

  if (ship.role === "player" && !sinking) {
    const fx = headed ? -Math.sin(ship.heading) : ship.facing || 1;
    const fy = headed ? -Math.cos(ship.heading) : 0;
    const pulse = 0.72 + 0.28 * (0.5 + 0.5 * Math.sin((opts.t || 0) * 0.004));
    c.save();
    c.globalAlpha = 0.35 * pulse;
    c.fillStyle = BRAND_BLUE;
    c.beginPath();
    c.ellipse(ship.x, ship.y + 14, 66 * s, 16 * s, 0, 0, Math.PI * 2);
    c.fill();
    c.restore();
    c.save();
    c.globalAlpha = 0.9 * pulse;
    c.strokeStyle = BRAND_BLUE;
    c.shadowColor = BRAND_BLUE;
    c.shadowBlur = 14;
    c.lineWidth = 2.6;
    c.translate(ship.x, ship.y + 14);
    if (headed) c.rotate(hullRot);
    c.beginPath();
    c.ellipse(0, 0, 60 * s, 13 * s, 0, 0, Math.PI * 2);
    c.stroke();
    c.restore();
    c.save();
    c.translate(ship.x + fx * 70 * s, y + fy * 70 * s);
    c.rotate(Math.atan2(fy, fx));
    c.strokeStyle = "#d7ecff";
    c.shadowColor = BRAND_BLUE;
    c.shadowBlur = 8;
    c.lineWidth = 2.6;
    c.beginPath();
    c.moveTo(12, 0);
    c.lineTo(-7, -8);
    c.moveTo(12, 0);
    c.lineTo(-7, 8);
    c.stroke();
    c.restore();
  }

  const speed = Math.hypot(ship.vx || 0, ship.vy || 0);
  if (!sinking && Number.isFinite(ship.heading) && speed > 24) {
    const fx = -Math.sin(ship.heading);
    const fy = -Math.cos(ship.heading);
    const wake = ship.cosmetics && ship.cosmetics.wake;
    c.save();
    c.translate(ship.x - fx * 34 * s, y - fy * 16 * s);
    c.rotate(Math.atan2(fy, fx));
    c.globalAlpha = 0.4;
    c.strokeStyle = wake === "gold" ? "#f5c542" : wake === "blue" ? BRAND_BLUE : "#e7f3ff";
    c.lineWidth = 1.4;
    c.beginPath();
    c.moveTo(0, 0);
    c.lineTo(-18, -8);
    c.moveTo(0, 0);
    c.lineTo(-18, 8);
    c.stroke();
    c.restore();
  }

  c.save();
  c.globalAlpha = fade;
  c.translate(ship.x, y);
  if (Number.isFinite(ship.heading)) {
    c.rotate(Math.atan2(-Math.cos(ship.heading), -Math.sin(ship.heading)));
    c.scale(s * (sinking ? 0.85 : 1), s * (sinking ? 0.85 : 1));
  } else {
    c.scale(ship.facing * s, s * (sinking ? 0.85 : 1));
  }
  c.rotate(ship.hpTilt);
  if (ship.gilded && !sinking) {
    c.shadowColor = "#f5c542";
    c.shadowBlur = 16;
  } else if (ship.style === "silhouette" && (ship.role === "player" || ship.boss)) {
    c.shadowColor = "rgba(90,170,255,0.9)";
    c.shadowBlur = 7;
  }
  if (ship.hit > 0) c.filter = "brightness(2.4) saturate(0.6)";
  if (ship.monster) {
    if (ship.boss) {
      c.shadowColor = "#7eb6ff";
      c.shadowBlur = 18;
    }
    drawMonsterSprite(c, ship);
  } else {
    drawShipSprite(c, ship);
    c.filter = "none";
    c.shadowBlur = 0;
    drawTrim(c, ship);
    drawFigurehead(c, ship);
    drawFlag(c, ship, opts.t);
  }
  c.filter = "none";
  c.shadowBlur = 0;
  c.restore();

  if (opts.showHp && !sinking && ship.maxHp > 0 && !ship.boss) {
    const w = Math.min(78, 14 + Math.min(ship.maxHp, 12) * 6) * Math.max(0.9, Math.min(s, 1.4));
    const barY = ship.y + bobY - 78 * Math.min(s, 1.35);
    drawHpBar(
      c,
      ship.x,
      barY,
      w,
      ship.hp,
      ship.maxHp,
      ship.role === "player" ? BRAND_BLUE : ship.gilded ? "#f5c542" : "#ff5a4a",
    );
  }
}

function ballColor(ball) {
  if (ball.weapon === "grape" || ball.weapon === "crows") return "#f0d7a0";
  if (ball.weapon === "chain" || ball.weapon === "anchor") return "#c9d4e0";
  if (ball.weapon === "broadside") return "#9fd0ff";
  if (ball.weapon === "mortar" || ball.weapon === "bombard") return "#ff9a4a";
  if (ball.side === "player") return "#ffffff";
  if (ball.side === "enemy") return "#ff8a3d";
  return (
    ball.style === "neon" ? (ball.from % 2 === 0 ? "#2ef3ff" : "#ff3fd6") :
    ball.style === "silhouette" ? BRAND_BLUE :
    ball.style === "pixel" ? "#f5a623" :
    "#1a140f"
  );
}

function drawBall(c, ball) {
  const glow = ballColor(ball);
  const chain = ball.pierce > 0 || ball.weapon === "chain" || ball.weapon === "anchor";
  const grape = ball.weapon === "grape" || ball.weapon === "crows";
  c.save();
  if (ball.side || ball.style === "neon" || ball.style === "silhouette") {
    c.shadowColor = ball.side === "player" ? (chain ? "#c9d4e0" : BRAND_BLUE) : glow;
    c.shadowBlur = grape ? 8 : 14;
  }
  if (ball.side) {
    const ox = ball.px ?? ball.x;
    const oy = ball.py ?? ball.y;
    c.globalAlpha = chain ? 0.72 : 0.55;
    c.strokeStyle = glow;
    c.lineWidth = ball.side === "enemy" ? 3.2 : chain ? 3.6 : grape ? 1.8 : 2.6;
    if (chain) c.setLineDash([5, 4]);
    c.beginPath();
    c.moveTo(ox, oy);
    c.lineTo(ball.x, ball.y);
    c.stroke();
    c.setLineDash([]);
    c.globalAlpha = 0.28;
    c.lineWidth = chain ? 7 : 6;
    c.beginPath();
    c.moveTo(ox, oy);
    c.lineTo(ball.x, ball.y);
    c.stroke();
    c.globalAlpha = 1;
  }
  const mortar = ball.weapon === "mortar" || ball.weapon === "bombard" || ball.splash > 0;
  const r = ball.side === "enemy"
    ? 5.4
    : grape
      ? 2.8
      : chain
        ? 3.6
        : mortar
          ? 5.2
          : ball.side
            ? 4.6
            : ball.style === "pixel"
              ? 3.5
              : 3;
  c.fillStyle = ball.style === "ink" && !ball.side ? "#111" : glow;
  c.beginPath();
  c.arc(ball.x, ball.y, r, 0, Math.PI * 2);
  c.fill();
  if (ball.side) {
    c.fillStyle = "rgba(255,255,255,0.8)";
    c.beginPath();
    c.arc(ball.x - 1.1, ball.y - 1.1, grape ? 0.9 : 1.3, 0, Math.PI * 2);
    c.fill();
  }
  if (ball.style === "ink" && !ball.side) {
    c.strokeStyle = "rgba(255,255,255,0.25)";
    c.setLineDash([2, 4]);
    c.beginPath();
    c.moveTo(ball.x0, ball.y0);
    const mx = (ball.x0 + ball.x1) / 2;
    const my = (ball.y0 + ball.y1) / 2 - 36;
    c.quadraticCurveTo(mx, my, ball.x, ball.y);
    c.stroke();
    c.setLineDash([]);
  }
  c.restore();
}

function drawLandingMarker(c, ball, t) {
  const u = Math.min(1, ball.t / ball.dur);
  const mortar = ball.splash > 0 || ball.weapon === "mortar" || ball.weapon === "bombard";
  c.save();
  c.translate(ball.x1, ball.y1 + (mortar ? 8 : 14));
  c.globalAlpha = 0.45 + u * 0.5;
  c.strokeStyle = mortar ? "#ff9a4a" : "#ff6a3a";
  c.lineWidth = mortar ? 2 : 2.4;
  c.setLineDash([4, 3]);
  const rx = mortar ? Math.max(22, (ball.splash || 50) * 0.55) : 14 + (1 - u) * 26;
  const ry = mortar ? Math.max(10, (ball.splash || 50) * 0.22) : 6 + (1 - u) * 10;
  c.beginPath();
  c.ellipse(0, 0, rx, ry, 0, 0, Math.PI * 2);
  c.stroke();
  c.setLineDash([]);
  c.globalAlpha = 0.35 + 0.15 * Math.sin(t * 0.02);
  c.fillStyle = mortar ? "rgba(255,154,74,0.35)" : "#ff5a4a";
  c.beginPath();
  c.ellipse(0, 0, mortar ? rx * 0.55 : 14, mortar ? ry * 0.55 : 6, 0, 0, Math.PI * 2);
  c.fill();
  c.globalAlpha = 0.9;
  c.lineWidth = 2;
  c.beginPath();
  c.moveTo(-10, 0);
  c.lineTo(10, 0);
  c.moveTo(0, -6);
  c.lineTo(0, 6);
  c.stroke();
  c.restore();
}

function drawSplash(c, splash) {
  const u = splash.t / 0.7;
  c.save();
  c.translate(splash.x, splash.y);
  c.globalAlpha = 1 - u * 0.6;
  c.strokeStyle =
    splash.style === "neon" ? "rgba(46,243,255,0.7)" :
    splash.style === "silhouette" ? "rgba(5,130,255,0.55)" :
    "rgba(220,230,245,0.65)";
  c.lineWidth = splash.style === "ink" ? 1.5 : 1.2;
  c.beginPath();
  c.ellipse(0, 0, 6 + u * 22, 3 + u * 9, 0, 0, Math.PI * 2);
  c.stroke();
  if (splash.style === "ink" || splash.style === "pixel" || splash.big) {
    c.beginPath();
    c.ellipse(0, 0, 3 + u * 12, 1.5 + u * 5, 0, 0, Math.PI * 2);
    c.stroke();
  }
  c.restore();
}

function drawParticle(c, p) {
  const u = p.life / p.max;
  c.save();
  switch (p.kind) {
    case "splinter":
      c.globalAlpha = 1 - u * u;
      c.translate(p.x, p.y);
      c.rotate(p.rot);
      c.fillStyle = p.color;
      c.fillRect(-p.size, -1, p.size * 2, 2.4);
      break;
    case "smoke":
      c.globalAlpha = 0.5 * (1 - u);
      c.fillStyle = p.color;
      c.beginPath();
      c.arc(p.x, p.y, p.size * (0.7 + u * 1.4), 0, Math.PI * 2);
      c.fill();
      break;
    case "bubble":
      c.globalAlpha = 0.6 * (1 - u);
      c.strokeStyle = p.color;
      c.lineWidth = 1;
      c.beginPath();
      c.arc(p.x, p.y, p.size, 0, Math.PI * 2);
      c.stroke();
      break;
    case "wake":
      c.globalAlpha = 0.32 * (1 - u);
      c.strokeStyle = p.color;
      c.lineWidth = 1.2;
      c.beginPath();
      c.ellipse(p.x, p.y, p.size + u * 20, (p.size + u * 20) * 0.28, 0, 0, Math.PI * 2);
      c.stroke();
      break;
    case "coin":
      c.globalAlpha = 1 - u * u;
      c.fillStyle = p.color;
      c.beginPath();
      c.arc(p.x, p.y, p.size + 1.2, 0, Math.PI * 2);
      c.fill();
      c.fillStyle = "rgba(255,255,255,0.7)";
      c.fillRect(p.x - 0.6, p.y - 1.4, 1.2, 2.4);
      break;
    case "ring":
      c.globalAlpha = 1 - u;
      c.strokeStyle = p.color;
      c.lineWidth = 2;
      c.beginPath();
      c.arc(p.x, p.y, p.size + u * 36, 0, Math.PI * 2);
      c.stroke();
      break;
    case "streak":
      c.globalAlpha = 0.55 * (1 - u);
      c.strokeStyle = p.color;
      c.lineWidth = 1.4;
      c.beginPath();
      c.moveTo(p.x, p.y);
      c.lineTo(p.x - p.vx * 0.05, p.y - p.vy * 0.05);
      c.stroke();
      break;
    case "spark":
      c.globalAlpha = 1 - u;
      c.fillStyle = p.color;
      c.fillRect(p.x - p.size / 2, p.y - p.size / 2, p.size, p.size);
      break;
    case "spray":
    default:
      c.globalAlpha = 0.85 * (1 - u);
      c.fillStyle = p.color;
      c.beginPath();
      c.arc(p.x, p.y, p.size, 0, Math.PI * 2);
      c.fill();
      break;
  }
  c.restore();
}

function drawFloatText(c, tx) {
  const u = tx.life / tx.max;
  c.save();
  c.globalAlpha = u < 0.7 ? 1 : 1 - (u - 0.7) / 0.3;
  c.font = `700 ${tx.size}px "Barlow Condensed", "Oswald", "Arial Narrow", system-ui, sans-serif`;
  c.textAlign = "center";
  c.lineWidth = 3;
  c.strokeStyle = "rgba(4,8,14,0.85)";
  c.strokeText(tx.text, tx.x, tx.y);
  c.fillStyle = tx.color;
  c.fillText(tx.text, tx.x, tx.y);
  c.restore();
}

function drawPickup(c, pk, t) {
  const bob = Math.sin(t * 0.004 + pk.x) * 3;
  const fade = pk.life < 3 ? 0.4 + 0.6 * Math.abs(Math.sin(t * 0.012)) : 1;
  c.save();
  c.globalAlpha = fade;
  c.translate(pk.x, pk.y + bob);
  c.fillStyle = "rgba(2,6,12,0.3)";
  c.beginPath();
  c.ellipse(0, 12, 12, 4, 0, 0, Math.PI * 2);
  c.fill();
  if (pk.kind === "barrel") {
    c.fillStyle = "#6b3e22";
    c.fillRect(-9, -10, 18, 20);
    c.fillStyle = "#c9a36a";
    c.fillRect(-9, -5, 18, 2);
    c.fillRect(-9, 3, 18, 2);
    c.fillStyle = "#3ddc84";
    c.fillRect(-2, -8, 4, 12);
    c.fillRect(-6, -4, 12, 4);
  } else {
    c.shadowColor = "#f5c542";
    c.shadowBlur = 10;
    c.fillStyle = "#8a5a1e";
    c.fillRect(-11, -8, 22, 16);
    c.fillStyle = "#f5c542";
    c.fillRect(-11, -8, 22, 5);
    c.fillRect(-2, -4, 4, 6);
  }
  c.restore();
}

/** XP gem pickup for survivors combat. */
function drawXpGem(c, g, t) {
  const bob = Math.sin(t * 0.006 + g.x * 0.02) * 3;
  const fade = g.life < 3 ? 0.45 + 0.55 * Math.abs(Math.sin(t * 0.014)) : 1;
  const big = (g.value || 1) >= 4;
  const s = big ? 1.35 : (g.value || 1) >= 2 ? 1.12 : 1;
  c.save();
  c.globalAlpha = fade;
  c.translate(g.x, g.y + bob);
  c.scale(s, s);
  c.shadowColor = big ? "#f5c542" : "#7dffb2";
  c.shadowBlur = big ? 14 : 10;
  c.fillStyle = big ? "#2a6b3a" : "#1f8f5a";
  c.beginPath();
  c.moveTo(0, -10);
  c.lineTo(8, 0);
  c.lineTo(0, 10);
  c.lineTo(-8, 0);
  c.closePath();
  c.fill();
  c.fillStyle = big ? "#ffe08a" : "#9dffc8";
  c.beginPath();
  c.moveTo(0, -6);
  c.lineTo(3.5, 0);
  c.lineTo(0, 3);
  c.lineTo(-3.5, 0);
  c.closePath();
  c.fill();
  if ((t * 0.02 + g.x) % 1 > 0.72) {
    c.fillStyle = "rgba(255,255,255,0.85)";
    c.fillRect(2, -8, 2, 2);
  }
  c.restore();
}

function drawOrbitBlades(c, o, t) {
  c.save();
  c.translate(o.x, o.y);
  const n = Math.max(1, o.count | 0);
  const ghost = o.weapon === "ghostblade" || o.ghost;
  for (let i = 0; i < n; i++) {
    const a = (o.phase || 0) * 6 + t * 0.012 + (i / n) * Math.PI * 2;
    const x = Math.cos(a) * o.r;
    const y = Math.sin(a) * o.r * 0.72;
    c.save();
    c.translate(x, y);
    c.rotate(a + Math.PI / 2);
    if (ghost) {
      c.globalAlpha = 0.55 + 0.35 * Math.abs(Math.sin(t * 0.01 + i));
      c.shadowColor = "#a8c8ff";
      c.shadowBlur = 12;
      c.fillStyle = "rgba(200, 220, 255, 0.85)";
      c.fillRect(-3, -14, 6, 28);
      c.fillStyle = "#dfeaff";
      c.fillRect(-1.5, -12, 3, 12);
    } else {
      c.fillStyle = "rgba(230, 236, 245, 0.92)";
      c.fillRect(-2, -10, 4, 20);
      c.fillStyle = "#8ab4ff";
      c.fillRect(-1, -8, 2, 8);
    }
    c.restore();
  }
  c.restore();
}

function drawAuraRing(c, aura, t) {
  if (!aura) return;
  const u = Math.max(0, Math.min(1, aura.life / (aura.max || 0.35)));
  const r = aura.r * (0.55 + 0.55 * (1 - u));
  c.save();
  c.translate(aura.x, aura.y);
  c.globalAlpha = 0.75 * u;
  c.strokeStyle = aura.color || "#ffb15a";
  c.lineWidth = 3.2;
  c.shadowColor = aura.color || "#ffb15a";
  c.shadowBlur = 10;
  c.beginPath();
  c.ellipse(0, 0, r, r * 0.62, 0, 0, Math.PI * 2);
  c.stroke();
  c.globalAlpha = 0.22 * u;
  c.fillStyle = aura.color || "#ffb15a";
  c.beginPath();
  c.ellipse(0, 0, r * 0.86, r * 0.52, 0, 0, Math.PI * 2);
  c.fill();
  void t;
  c.restore();
}

function drawHoming(c, h) {
  c.save();
  c.translate(h.x, h.y);
  const ang = Math.atan2(h.vy || 0, h.vx || 1);
  c.rotate(ang);
  const lance = h.weapon === "lance" || h.splash > 0;
  c.shadowColor = lance ? "#9fd0ff" : "#5a8fd4";
  c.shadowBlur = lance ? 12 : 6;
  c.fillStyle = lance ? "#e8f4ff" : "#c9e4ff";
  c.beginPath();
  c.moveTo(lance ? 16 : 12, 0);
  c.lineTo(-8, lance ? 5 : 4);
  c.lineTo(-5, 0);
  c.lineTo(-8, lance ? -5 : -4);
  c.closePath();
  c.fill();
  c.fillStyle = lance ? "#7eb6ff" : "#5a8fd4";
  c.fillRect(-10, -1.5, lance ? 10 : 8, 3);
  if (lance) {
    c.strokeStyle = "rgba(159,208,255,0.55)";
    c.lineWidth = 1.2;
    c.beginPath();
    c.arc(-2, 0, 10, 0, Math.PI * 2);
    c.stroke();
  }
  c.restore();
}

function drawReticle(c, x, y, reloadU) {
  c.save();
  c.translate(x, y);
  c.strokeStyle = "rgba(255,255,255,0.85)";
  c.lineWidth = 1.6;
  c.shadowColor = BRAND_BLUE;
  c.shadowBlur = 6;
  c.beginPath();
  c.arc(0, 0, 13, 0, Math.PI * 2);
  c.stroke();
  for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
    c.beginPath();
    c.moveTo(dx * 8, dy * 8);
    c.lineTo(dx * 19, dy * 19);
    c.stroke();
  }
  if (reloadU < 1) {
    c.strokeStyle = BRAND_BLUE;
    c.lineWidth = 3;
    c.beginPath();
    c.arc(0, 0, 17, -Math.PI / 2, -Math.PI / 2 + Math.PI * 2 * reloadU);
    c.stroke();
  }
  c.restore();
}

function roundRect(c, x, y, w, h, r) {
  c.beginPath();
  c.moveTo(x + r, y);
  c.arcTo(x + w, y, x + w, y + h, r);
  c.arcTo(x + w, y + h, x, y + h, r);
  c.arcTo(x, y + h, x, y, r);
  c.arcTo(x, y, x + w, y, r);
  c.closePath();
}

function drawHoverTag(c, ship, text) {
  c.save();
  c.font = '600 12px "IBM Plex Sans", "Segoe UI", system-ui, sans-serif';
  const w = c.measureText(text).width + 18;
  const x = Math.min(window.innerWidth - w / 2 - 8, Math.max(w / 2 + 8, ship.x));
  const y = ship.y - 96 * ship.scale;
  c.fillStyle = "rgba(8,12,20,0.78)";
  c.strokeStyle = BRAND_BLUE;
  c.lineWidth = 1;
  roundRect(c, x - w / 2, y - 14, w, 22, 11);
  c.fill();
  c.stroke();
  c.fillStyle = "#eef3fa";
  c.textAlign = "center";
  c.fillText(text, x, y + 1);
  c.restore();
}

/**
 * Cheap atmosphere behind the fleet: horizon islands, lighthouse blink,
 * distant sails, soft stars, and a couple of seabirds. Pure draw math —
 * no entities, no allocations beyond locals. Used by ambient and combat.
 */
function drawIdleScenery(c, w, h, t, opts = {}) {
  const dense = !!opts.dense;
  const scenery = opts.scenery !== false;
  if (!scenery || w < 80 || h < 80) return;
  c.save();

  // Soft night sky veil (ambient stays mostly transparent over the shop).
  if (!dense) {
    const sky = c.createLinearGradient(0, 0, 0, h * 0.42);
    sky.addColorStop(0, "rgba(4, 12, 28, 0.22)");
    sky.addColorStop(0.55, "rgba(6, 22, 40, 0.08)");
    sky.addColorStop(1, "rgba(6, 22, 40, 0)");
    c.fillStyle = sky;
    c.fillRect(0, 0, w, h * 0.42);
  }

  // Stars / harbor lights — few, deterministic from time.
  const starN = dense ? 18 : 10;
  c.fillStyle = dense ? "#e8f4ff" : "#cfe0ff";
  for (let i = 0; i < starN; i++) {
    const sx = ((i * 137.5 + Math.sin(t * 0.00015 + i) * 8) % w + w) % w;
    const sy = h * (0.04 + ((i * 0.07) % 0.28));
    const twinkle = 0.25 + 0.55 * (0.5 + 0.5 * Math.sin(t * 0.0022 + i * 1.7));
    c.globalAlpha = (dense ? 0.35 : 0.18) * twinkle;
    const sz = i % 5 === 0 ? 2.2 : 1.2;
    c.fillRect(sx, sy, sz, sz);
  }

  // Horizon mist band.
  const mistY = h * (dense ? 0.22 : 0.18);
  const mist = c.createLinearGradient(0, mistY - 18, 0, mistY + 40);
  mist.addColorStop(0, "rgba(160, 200, 220, 0)");
  mist.addColorStop(0.45, dense ? "rgba(180, 214, 230, 0.14)" : "rgba(180, 214, 230, 0.07)");
  mist.addColorStop(1, "rgba(160, 200, 220, 0)");
  c.globalAlpha = 1;
  c.fillStyle = mist;
  c.fillRect(0, mistY - 18, w, 58);

  // Distant island silhouettes (3 lumps, slow drift).
  c.fillStyle = dense ? "rgba(6, 18, 30, 0.72)" : "rgba(8, 16, 28, 0.38)";
  for (let i = 0; i < 3; i++) {
    const base = ((w * (0.12 + i * 0.32) + Math.sin(t * 0.00008 + i) * 18) % w + w) % w;
    const iy = mistY + 6 + (i % 2) * 4;
    c.beginPath();
    c.moveTo(base - 70, iy + 18);
    c.quadraticCurveTo(base - 40, iy - 10 - i * 4, base - 10, iy + 4);
    c.quadraticCurveTo(base + 20, iy - 22 - i * 3, base + 55, iy + 8);
    c.quadraticCurveTo(base + 80, iy + 16, base + 90, iy + 18);
    c.closePath();
    c.fill();
  }

  // Lighthouse on the leftish island — blink for life without sound.
  const lx = ((w * 0.22 + Math.sin(t * 0.00008) * 18) % w + w) % w;
  const ly = mistY - 8;
  c.fillStyle = dense ? "#1a2430" : "rgba(18, 26, 36, 0.7)";
  c.fillRect(lx - 3, ly - 22, 6, 28);
  c.fillRect(lx - 7, ly - 26, 14, 6);
  const blink = 0.35 + 0.65 * Math.max(0, Math.sin(t * 0.0035));
  c.globalAlpha = blink;
  c.fillStyle = "#f5e6a8";
  c.beginPath();
  c.arc(lx, ly - 28, 3.2, 0, Math.PI * 2);
  c.fill();
  c.globalAlpha = blink * 0.35;
  const beam = c.createRadialGradient(lx, ly - 28, 2, lx, ly - 28, 54);
  beam.addColorStop(0, "rgba(255, 230, 160, 0.55)");
  beam.addColorStop(1, "rgba(255, 230, 160, 0)");
  c.fillStyle = beam;
  c.beginPath();
  c.arc(lx, ly - 28, 54, 0, Math.PI * 2);
  c.fill();
  c.globalAlpha = 1;

  // Ghost sails on the horizon (not interactive — atmosphere only).
  c.strokeStyle = dense ? "rgba(200, 220, 235, 0.35)" : "rgba(180, 200, 220, 0.2)";
  c.fillStyle = dense ? "rgba(200, 220, 235, 0.18)" : "rgba(180, 200, 220, 0.1)";
  c.lineWidth = 1.2;
  for (let i = 0; i < 4; i++) {
    const gx = ((w * (0.18 + i * 0.2) + t * (0.008 + i * 0.002) * (i % 2 ? 1 : -1)) % w + w) % w;
    const gy = mistY + 10 + (i % 3) * 3;
    c.beginPath();
    c.moveTo(gx, gy + 8);
    c.lineTo(gx, gy - 16);
    c.stroke();
    c.beginPath();
    c.moveTo(gx, gy - 14);
    c.lineTo(gx + 10, gy - 6);
    c.lineTo(gx, gy + 2);
    c.closePath();
    c.fill();
  }

  // Seabirds — two arcs, cheap.
  c.strokeStyle = dense ? "rgba(230, 240, 250, 0.55)" : "rgba(210, 224, 240, 0.35)";
  c.lineWidth = 1.4;
  c.lineCap = "round";
  for (let i = 0; i < 3; i++) {
    const bx = ((w * (0.25 + i * 0.22) + t * 0.035 * (i % 2 ? -1 : 1)) % w + w) % w;
    const by = h * (0.1 + (i % 3) * 0.05) + Math.sin(t * 0.002 + i) * 6;
    c.beginPath();
    c.moveTo(bx - 5, by);
    c.quadraticCurveTo(bx - 1, by - 4, bx, by);
    c.quadraticCurveTo(bx + 1, by - 4, bx + 5, by);
    c.stroke();
  }

  c.restore();
}

function drawWater(c, w, h, t, opts = {}) {
  const dense = !!opts.dense;
  c.save();
  const g = c.createLinearGradient(0, 0, 0, h);
  if (dense) {
    g.addColorStop(0, "#12304a");
    g.addColorStop(0.42, "#0c3d52");
    g.addColorStop(1, "#062033");
  } else {
    g.addColorStop(0, "rgba(8, 18, 36, 0.05)");
    g.addColorStop(0.4, "rgba(6, 20, 40, 0.1)");
    g.addColorStop(1, "rgba(3, 12, 28, 0.32)");
  }
  c.fillStyle = g;
  c.fillRect(0, 0, w, h);
  if (dense) {
    const sheen = c.createLinearGradient(0, h * 0.15, 0, h * 0.72);
    sheen.addColorStop(0, "rgba(120, 196, 214, 0)");
    sheen.addColorStop(0.5, "rgba(150, 214, 220, 0.08)");
    sheen.addColorStop(1, "rgba(120, 196, 214, 0)");
    c.fillStyle = sheen;
    c.fillRect(0, 0, w, h);
  }
  // Horizon / lighthouse / birds sit under the swell so ships sail in front.
  drawIdleScenery(c, w, h, t, opts);
  c.fillStyle = dense ? "#d5f4ff" : "#b7d7ff";
  const blobs = dense ? 7 : 5;
  for (let i = 0; i < blobs; i++) {
    const drift = t * (dense ? 0.012 : 0.00035);
    const cx = ((w * (0.08 + i * 0.14) + Math.sin(drift + i) * (dense ? 70 : 40)) % w + w) % w;
    const cy = h * (0.16 + (i % 4) * 0.18) + Math.cos(drift * 0.8 + i) * (dense ? 18 : 14);
    c.globalAlpha = dense ? 0.05 + (i % 3) * 0.02 : 0.04;
    c.beginPath();
    c.ellipse(cx, cy, dense ? 110 : 78, dense ? 16 : 14, 0.12 + i * 0.04, 0, Math.PI * 2);
    c.fill();
  }
  const rows = dense ? 16 : 10;
  c.strokeStyle = dense ? "#c5ecff" : "#9ec9ff";
  c.lineWidth = dense ? 1.35 : 1;
  for (let i = 0; i < rows; i++) {
    const y = (h / (rows + 1)) * (i + 1);
    const crest = dense && i % 3 === 0;
    c.globalAlpha = dense ? (crest ? 0.28 : 0.12) + (i / rows) * 0.08 : 0.06 + (i / rows) * 0.07;
    c.lineWidth = crest ? 1.8 : dense ? 1.15 : 1;
    c.beginPath();
    const step = dense ? 22 : 28;
    for (let x = 0; x <= w; x += step) {
      const swell = Math.sin(x * 0.012 + t * 0.0011 + i * 0.65) * (dense ? 5.5 : 2.8);
      const chop = Math.sin(x * 0.041 - t * 0.0018 + i) * (dense ? 1.6 : 0.4);
      const yy = y + swell + chop + (i % 3);
      if (x === 0) c.moveTo(x, yy);
      else c.lineTo(x, yy);
    }
    c.stroke();
  }
  // Soft sparkle foam — ambient and combat share the same water path.
  c.fillStyle = dense ? "#f4fbff" : "#d5e8ff";
  const foam = dense ? 28 : 14;
  for (let i = 0; i < foam; i++) {
    const fx = ((i * 97 + t * 0.02) % w + w) % w;
    const fy = ((i * 53 + Math.sin(t * 0.001 + i) * 24) % h + h) % h;
    c.globalAlpha = dense ? 0.12 + (i % 5) * 0.03 : 0.055 + (i % 4) * 0.015;
    c.fillRect(fx, fy, i % 4 === 0 ? 7 : 3, 1.4);
  }
  c.restore();
}

function fadeAlpha(h) {
  const u = h.max > 0 ? h.life / h.max : 1;
  if (u < 0.12) return u / 0.12;
  if (u > 0.82) return Math.max(0, (1 - u) / 0.18);
  return 1;
}

function drawSinkhole(c, h, t) {
  c.save();
  c.translate(h.x, h.y);
  c.rotate((h.phase || 0) * 0.6);
  c.globalAlpha = 0.95 * fadeAlpha(h);
  const rx = h.r * 1.05;
  const ry = h.r * 0.46;
  c.fillStyle = "rgba(3, 8, 16, 0.78)";
  c.beginPath();
  c.ellipse(0, 0, rx, ry, 0, 0, Math.PI * 2);
  c.fill();
  c.strokeStyle = "rgba(170, 214, 235, 0.82)";
  c.lineWidth = 1.6;
  for (let i = 1; i <= 3; i++) {
    c.beginPath();
    c.ellipse(0, 0, rx * (0.28 + i * 0.22), ry * (0.28 + i * 0.22), 0, 0, Math.PI * 2);
    c.stroke();
  }
  c.strokeStyle = "rgba(230, 244, 255, 0.7)";
  c.lineWidth = 1.3;
  c.beginPath();
  c.ellipse(0, 0, rx * 0.62, ry * 0.62, 0.4, 0.15, Math.PI * 1.05);
  c.stroke();
  c.fillStyle = "rgba(1, 4, 10, 0.95)";
  c.beginPath();
  c.ellipse(0, 0, rx * 0.16, ry * 0.16, 0, 0, Math.PI * 2);
  c.fill();
  void t;
  c.restore();
}

function drawMegalodon(c, h) {
  const dir = h.vx >= 0 ? 1 : -1;
  c.save();
  c.translate(h.x, h.y);
  c.globalAlpha = 0.92 * fadeAlpha(h);
  c.scale(dir, 1);
  c.fillStyle = "rgba(8, 24, 40, 0.45)";
  c.beginPath();
  c.ellipse(0, 8, 54, 16, 0, 0, Math.PI * 2);
  c.fill();
  c.fillStyle = "#16324a";
  c.beginPath();
  c.ellipse(-4, 4, 46, 14, 0, 0, Math.PI * 2);
  c.fill();
  c.fillStyle = "#0e2436";
  c.beginPath();
  c.moveTo(-36, 4);
  c.lineTo(-62, -6);
  c.lineTo(-62, 14);
  c.closePath();
  c.fill();
  c.fillStyle = "#d7e6f2";
  c.beginPath();
  c.moveTo(8, -8);
  c.lineTo(18, -34);
  c.lineTo(24, -6);
  c.closePath();
  c.fill();
  c.fillStyle = "#e8eef4";
  c.beginPath();
  c.moveTo(20, 6);
  c.lineTo(46, 2);
  c.lineTo(20, 12);
  c.closePath();
  c.fill();
  c.fillStyle = "#9fd0ff";
  c.beginPath();
  c.arc(24, 2, 2.2, 0, Math.PI * 2);
  c.fill();
  c.restore();
}

function drawReef(c, h) {
  c.save();
  c.translate(h.x, h.y);
  c.globalAlpha = 0.9 * fadeAlpha(h);
  c.fillStyle = "#3e4650";
  c.strokeStyle = "rgba(220, 230, 240, 0.45)";
  c.lineWidth = 1.2;
  const r = h.r;
  c.beginPath();
  c.moveTo(-r * 0.8, 6);
  c.lineTo(-r * 0.4, -r * 0.45);
  c.lineTo(-r * 0.05, 4);
  c.lineTo(r * 0.25, -r * 0.7);
  c.lineTo(r * 0.55, 2);
  c.lineTo(r * 0.85, -r * 0.25);
  c.lineTo(r * 0.7, 10);
  c.closePath();
  c.fill();
  c.stroke();
  c.restore();
}

function drawMine(c, h, t) {
  const blink = h.max - h.life < 4 ? 0.45 + 0.55 * Math.abs(Math.sin(t * 0.01)) : 1;
  c.save();
  c.translate(h.x, h.y + Math.sin((h.phase || 0) * 2) * 2);
  c.globalAlpha = blink * fadeAlpha(h);
  c.strokeStyle = "#8d97a3";
  c.lineWidth = 1.4;
  c.beginPath();
  c.moveTo(0, -16);
  c.lineTo(0, -8);
  c.stroke();
  c.fillStyle = "#2a313a";
  c.beginPath();
  c.arc(0, 0, 9, 0, Math.PI * 2);
  c.fill();
  c.strokeStyle = "#d0d6de";
  for (let i = 0; i < 6; i++) {
    const a = (i / 6) * Math.PI * 2;
    c.beginPath();
    c.moveTo(Math.cos(a) * 8, Math.sin(a) * 8);
    c.lineTo(Math.cos(a) * 14, Math.sin(a) * 14);
    c.stroke();
  }
  c.fillStyle = "#ff5a4a";
  c.beginPath();
  c.arc(0, 0, 2.4, 0, Math.PI * 2);
  c.fill();
  c.restore();
}

function drawEvent(c, ev, t) {
  if (!ev) return;
  if (ev.kind === "fog") {
    c.save();
    c.translate(ev.x, ev.y);
    const a = 0.22 * (ev.max ? Math.min(1, ev.life / 0.4) : 1);
    const g = c.createRadialGradient(0, 0, ev.r * 0.2, 0, 0, ev.r);
    g.addColorStop(0, `rgba(214, 224, 232, ${a + 0.12})`);
    g.addColorStop(1, "rgba(214, 224, 232, 0)");
    c.fillStyle = g;
    c.beginPath();
    c.arc(0, 0, ev.r, 0, Math.PI * 2);
    c.fill();
    c.restore();
    return;
  }
  if (ev.kind === "squall") {
    c.save();
    c.strokeStyle = "rgba(190, 220, 255, 0.45)";
    c.lineWidth = 1.2;
    const ang = Math.atan2(ev.vy || 0, ev.vx || 1);
    for (let i = 0; i < 14; i++) {
      const px = (ev.x || 0) + Math.cos(ang + 1.2) * (i * 28) + Math.sin(t * 0.004 + i) * 10;
      const py = (ev.y || 0) + Math.sin(ang + 1.2) * (i * 18);
      c.beginPath();
      c.moveTo(px, py);
      c.lineTo(px + Math.cos(ang) * 22, py + Math.sin(ang) * 10);
      c.stroke();
    }
    c.restore();
    return;
  }
  if (ev.kind === "barrage") {
    for (const shot of ev.shots || []) {
      const u = shot.boom ? 1 : Math.max(0, Math.min(1, ev.life / shot.arm));
      c.save();
      c.translate(shot.x, shot.y);
      c.globalAlpha = shot.boom ? 0.35 : 0.3 + u * 0.5;
      c.strokeStyle = shot.boom ? "#ffb15a" : "#ff5a4a";
      c.lineWidth = shot.boom ? 3 : 1.5;
      c.beginPath();
      c.arc(0, 0, shot.boom ? 18 : 10 + (1 - u) * 16, 0, Math.PI * 2);
      c.stroke();
      if (!shot.boom) {
        c.beginPath();
        c.moveTo(-6, 0);
        c.lineTo(6, 0);
        c.moveTo(0, -6);
        c.lineTo(0, 6);
        c.stroke();
      }
      c.restore();
    }
    return;
  }
  if (ev.kind === "kraken") {
    c.save();
    c.translate(ev.x, ev.y);
    c.strokeStyle = "#6e8f52";
    c.lineWidth = 5;
    c.lineCap = "round";
    c.globalAlpha = ev.slammed ? 0.45 : 0.9;
    c.beginPath();
    c.moveTo(-50, 30);
    c.quadraticCurveTo(-10, ev.slammed ? 8 : -28, 18, ev.slammed ? 6 : -6);
    c.stroke();
    c.fillStyle = "#24361c";
    c.beginPath();
    c.arc(18, ev.slammed ? 6 : -6, ev.slammed ? 16 : 8, 0, Math.PI * 2);
    c.fill();
    c.restore();
    return;
  }
  if (ev.kind === "supply") {
    const bob = Math.sin((t || 0) * 0.004 + (ev.x || 0)) * 3;
    c.save();
    c.translate(ev.x, ev.y + bob);
    c.fillStyle = "#6b3e22";
    c.fillRect(-12, -10, 24, 18);
    c.fillStyle = "#c9a36a";
    c.fillRect(-12, -10, 24, 4);
    c.strokeStyle = "#1a140f";
    c.strokeRect(-12, -10, 24, 18);
    c.fillStyle = "#f5c542";
    c.fillRect(-3, -6, 6, 8);
    c.restore();
  }
  void t;
}

function drawHazard(c, h, t) {
  switch (h.kind) {
    case "sinkhole":
      drawSinkhole(c, h, t);
      break;
    case "megalodon":
      drawMegalodon(c, h);
      break;
    case "reef":
      drawReef(c, h);
      break;
    default:
      drawMine(c, h, t);
      break;
  }
}

function drawBossPlate(c, width, height, label, hp, maxHp) {
  const bw = Math.min(460, Math.max(220, width * 0.42));
  const x = (width - bw) / 2;
  const y = Math.max(108, (height || 0) - 108);
  const p = Math.max(0, Math.min(1, maxHp > 0 ? hp / maxHp : 0));
  c.save();
  c.fillStyle = "rgba(8, 12, 18, 0.82)";
  c.fillRect(x, y, bw, 28);
  c.fillStyle = "#f5c542";
  c.fillRect(x, y, bw, 2);
  c.font = '700 13px "Barlow Condensed", "Oswald", "Arial Narrow", system-ui, sans-serif';
  c.fillStyle = "#f5c542";
  c.textAlign = "left";
  c.fillText(label || "Boss", x + 10, y + 18);
  c.fillStyle = "rgba(255,255,255,0.12)";
  c.fillRect(x + 10, y + 22, bw - 20, 4);
  c.fillStyle = p < 0.28 ? "#ff5a4a" : "#f5c542";
  c.fillRect(x + 10, y + 22, (bw - 20) * p, 4);
  c.restore();
}

module.exports = {
  SINK_SECONDS,
  drawShipFull,
  drawMonsterSprite,
  drawBall,
  drawLandingMarker,
  drawSplash,
  drawParticle,
  drawFloatText,
  drawPickup,
  drawXpGem,
  drawOrbitBlades,
  drawAuraRing,
  drawHoming,
  drawReticle,
  drawHoverTag,
  drawWater,
  drawIdleScenery,
  drawHazard,
  drawEvent,
  drawBossPlate,
};
