"use strict";
(() => {
  var __getOwnPropNames = Object.getOwnPropertyNames;
  var __commonJS = (cb, mod) => function __require() {
    return mod || (0, cb[__getOwnPropNames(cb)[0]])((mod = { exports: {} }).exports, mod), mod.exports;
  };

  // ../../src/idle-fleet.js
  var require_idle_fleet = __commonJS({
    "../../src/idle-fleet.js"(exports, module) {
      "use strict";
      var IDLE_INTERVAL_MS = 5 * 60 * 1e3;
      var MIN_IDLE_INTERVAL_MS = 1e3;
      var MAX_SHIPS = 7;
      var SHIP_HP = 3;
      var HIT_DAMAGE = 1;
      var SHIP_STYLES = Object.freeze([
        "pixel",
        "silhouette",
        "ink",
        "neon"
      ]);
      var BRAND_BLUE = "#0582ff";
      function resolveIdleIntervalMs(raw, fallback = IDLE_INTERVAL_MS) {
        if (raw == null || raw === "") return fallback;
        const n = typeof raw === "number" ? raw : Number(String(raw).trim());
        if (!Number.isFinite(n) || n < MIN_IDLE_INTERVAL_MS) return fallback;
        return Math.floor(n);
      }
      function pickShipStyle(rng = Math.random) {
        const index = Math.floor(rng() * SHIP_STYLES.length);
        return SHIP_STYLES[Math.min(SHIP_STYLES.length - 1, Math.max(0, index))];
      }
      function shipsForIdleMs(idleMs, opts = {}) {
        const intervalMs = opts.intervalMs ?? IDLE_INTERVAL_MS;
        const maxShips = opts.maxShips ?? MAX_SHIPS;
        if (!Number.isFinite(idleMs) || idleMs < intervalMs) return 0;
        return Math.min(maxShips, Math.floor(idleMs / intervalMs));
      }
      function growFleet(fleet, targetCount, rng = Math.random) {
        const next = fleet.slice();
        const cap = Math.min(MAX_SHIPS, Math.max(0, targetCount | 0));
        while (next.length < cap) {
          next.push({ style: pickShipStyle(rng) });
        }
        return next;
      }
      function pickSailMotion(rng = Math.random) {
        const facing = rng() < 0.5 ? -1 : 1;
        const speed = 22 + rng() * 38;
        return {
          facing,
          vx: facing * speed,
          vy: 0,
          aimVx: facing * speed,
          aimVy: 0,
          speed,
          turnTimer: 2.5 + rng() * 5
        };
      }
      var SAIL_DIRS = Object.freeze([
        { x: 1, y: 0 },
        { x: -1, y: 0 },
        { x: 0, y: -1 },
        { x: 0, y: 1 }
      ]);
      function headingForAim(ax, ay) {
        const sx = ax < 0 ? -1 : ax > 0 ? 1 : 0;
        const sy = ay < 0 ? -1 : ay > 0 ? 1 : 0;
        return Math.atan2(-sx, sy === 0 ? 0 : -sy);
      }
      function stepShipSail(ship, dt, bounds, rng = Math.random) {
        const step = Number.isFinite(dt) && dt > 0 ? dt : 0;
        if (ship.sinking > 0) {
          ship.y += 28 * step;
          ship.vx *= 0.92;
          ship.x += ship.vx * step;
          return ship;
        }
        const speed = Math.max(12, Math.abs(ship.speed) || 28);
        if (!Number.isFinite(ship.aimVx)) ship.aimVx = ship.facing * speed;
        if (!Number.isFinite(ship.aimVy)) ship.aimVy = 0;
        if (!Number.isFinite(ship.vy)) ship.vy = 0;
        if (!Number.isFinite(ship.vx)) ship.vx = ship.aimVx;
        ship.turnTimer -= step;
        if (ship.turnTimer <= 0) {
          ship.turnTimer = 2.8 + rng() * 6;
          const dir = SAIL_DIRS[Math.min(SAIL_DIRS.length - 1, Math.floor(rng() * SAIL_DIRS.length))];
          ship.aimVx = dir.x * speed;
          ship.aimVy = dir.y * speed;
          ship.vx = ship.aimVx;
          ship.vy = ship.aimVy;
          if (dir.x !== 0) ship.facing = dir.x;
        }
        const blend = 1 - Math.exp(-1.8 * step);
        ship.vx += (ship.aimVx - ship.vx) * blend;
        ship.vy += (ship.aimVy - ship.vy) * blend;
        ship.x += ship.vx * step;
        ship.y += ship.vy * step;
        if (ship.x < bounds.minX) {
          ship.x = bounds.minX;
          ship.facing = 1;
          ship.aimVx = speed;
          ship.aimVy = 0;
          if (ship.vx < 0) ship.vx = 0;
          ship.turnTimer = Math.max(ship.turnTimer, 1.6);
        } else if (ship.x > bounds.maxX) {
          ship.x = bounds.maxX;
          ship.facing = -1;
          ship.aimVx = -speed;
          ship.aimVy = 0;
          if (ship.vx > 0) ship.vx = 0;
          ship.turnTimer = Math.max(ship.turnTimer, 1.6);
        }
        if (ship.y < bounds.minY) {
          ship.y = bounds.minY;
          ship.aimVx = 0;
          ship.aimVy = speed;
          if (ship.vy < 0) ship.vy = 0;
        } else if (ship.y > bounds.maxY) {
          ship.y = bounds.maxY;
          ship.aimVx = 0;
          ship.aimVy = -speed;
          if (ship.vy > 0) ship.vy = 0;
        }
        ship.heading = headingForAim(ship.aimVx, ship.aimVy);
        if (ship.aimVx !== 0) ship.facing = ship.aimVx > 0 ? 1 : -1;
        return ship;
      }
      function applyCannonHit(ship, damage = HIT_DAMAGE) {
        if (ship.sinking > 0) return { sunk: false, hp: ship.hp };
        ship.hp = Math.max(0, (ship.hp ?? SHIP_HP) - damage);
        ship.list = 0.85;
        if (ship.hp <= 0) {
          ship.sinking = 1.35;
          return { sunk: true, hp: 0 };
        }
        return { sunk: false, hp: ship.hp };
      }
      function stepShipSink(ship, dt) {
        if (!(ship.sinking > 0)) return false;
        ship.sinking -= dt;
        return ship.sinking <= 0;
      }
      function shipsCollide(a, b, radius = 42) {
        if (a.sinking > 0 || b.sinking > 0) return false;
        const dx = a.x - b.x;
        const dy = a.y - b.y;
        const r = radius * ((a.scale || 1) + (b.scale || 1)) * 0.5;
        return dx * dx + dy * dy < r * r;
      }
      module.exports = {
        IDLE_INTERVAL_MS,
        MIN_IDLE_INTERVAL_MS,
        MAX_SHIPS,
        SHIP_HP,
        HIT_DAMAGE,
        SHIP_STYLES,
        BRAND_BLUE,
        resolveIdleIntervalMs,
        pickShipStyle,
        shipsForIdleMs,
        growFleet,
        pickSailMotion,
        stepShipSail,
        headingForAim,
        SAIL_DIRS,
        applyCannonHit,
        stepShipSink,
        shipsCollide
      };
    }
  });

  // ../../src/idle-combat.js
  var require_idle_combat = __commonJS({
    "../../src/idle-combat.js"(exports, module) {
      "use strict";
      var SAVE_KEY = "bf-tools-pirate-v1";
      var PLAYER_BASE = Object.freeze({
        maxHp: 10,
        speed: 176,
        reload: 0.92,
        damage: 1,
        shots: 1,
        range: 1100
      });
      var PLAYER_CAPS = Object.freeze({
        maxHp: 36,
        speed: 360,
        reload: 0.28,
        damage: 7,
        shots: 6
      });
      var ENEMY_TYPES = Object.freeze({
        sloop: Object.freeze({
          id: "sloop",
          label: "Sloop",
          hp: 2,
          speed: 96,
          reload: 2.9,
          damage: 1,
          scale: 0.95,
          score: 100,
          range: 300,
          cost: 1
        }),
        brig: Object.freeze({
          id: "brig",
          label: "Brig",
          hp: 3,
          speed: 72,
          reload: 2.4,
          damage: 1,
          scale: 1.15,
          score: 200,
          range: 340,
          cost: 2
        }),
        galleon: Object.freeze({
          id: "galleon",
          label: "Galleon",
          hp: 6,
          speed: 50,
          reload: 3.3,
          damage: 2,
          scale: 1.5,
          score: 450,
          range: 400,
          cost: 4
        }),
        raider: Object.freeze({
          id: "raider",
          label: "Raider",
          hp: 2,
          speed: 138,
          reload: 2.05,
          damage: 1,
          scale: 0.86,
          score: 140,
          range: 250,
          cost: 1
        }),
        frigate: Object.freeze({
          id: "frigate",
          label: "Frigate",
          hp: 5,
          speed: 68,
          reload: 2.15,
          damage: 1,
          scale: 1.28,
          score: 320,
          range: 370,
          cost: 3
        }),
        manowar: Object.freeze({
          id: "manowar",
          label: "Man-o'-war",
          hp: 30,
          speed: 46,
          reload: 1.45,
          damage: 2,
          scale: 2.2,
          score: 2200,
          range: 440,
          cost: 12,
          boss: true,
          shots: 3
        }),
        blackgalleon: Object.freeze({
          id: "blackgalleon",
          label: "Black Galleon",
          hp: 46,
          speed: 40,
          reload: 1.2,
          damage: 2,
          scale: 2.45,
          score: 4e3,
          range: 480,
          cost: 16,
          boss: true,
          shots: 4
        }),
        dreadnought: Object.freeze({
          id: "dreadnought",
          label: "Dreadnought",
          hp: 68,
          speed: 34,
          reload: 1.05,
          damage: 3,
          scale: 2.7,
          score: 6500,
          range: 520,
          cost: 20,
          boss: true,
          shots: 5
        }),
        fireship: Object.freeze({
          id: "fireship",
          label: "Fireship",
          hp: 2,
          speed: 154,
          reload: 4.4,
          damage: 1,
          scale: 0.9,
          score: 180,
          range: 70,
          cost: 2,
          behavior: "charge",
          blast: 88,
          blastDamage: 3
        }),
        privateer: Object.freeze({
          id: "privateer",
          label: "Privateer",
          hp: 4,
          speed: 90,
          reload: 1.85,
          damage: 1,
          scale: 1.06,
          score: 260,
          range: 300,
          cost: 3,
          behavior: "flank",
          shots: 2
        }),
        prize: Object.freeze({
          id: "prize",
          label: "Prize ship",
          hp: 3,
          speed: 128,
          reload: 2.7,
          damage: 1,
          scale: 1.08,
          score: 700,
          range: 540,
          cost: 3,
          behavior: "flee",
          prize: true
        }),
        wraith: Object.freeze({
          id: "wraith",
          label: "Wraith",
          hp: 4,
          speed: 78,
          reload: 2.15,
          damage: 1,
          scale: 1.02,
          score: 340,
          range: 280,
          cost: 3,
          behavior: "phase",
          phase: true
        })
      });
      var UPGRADES = Object.freeze([
        { id: "hull", title: "Tarred hull", blurb: "+2 max hull, patch 2" },
        { id: "reload", title: "Oiled carriages", blurb: "Reload 15% faster" },
        { id: "heavy", title: "Heavy shot", blurb: "+1 cannon damage" },
        { id: "sails", title: "Fair winds", blurb: "+14% sailing speed" },
        { id: "twin", title: "Twin guns", blurb: "One more ball per volley" },
        { id: "carpenter", title: "Carpenter aboard", blurb: "Repair to full" }
      ]);
      var SHIP_NAMES = Object.freeze([
        "Carrera's Revenge",
        "The Cayenne Corsair",
        "Macan Marauder",
        "Boxster Bounty",
        "Taycan Tide",
        "Panamera Pearl",
        "Stuttgart Kraken",
        "Zuffenhausen Queen",
        "Black Forest Fury",
        "Nurburg Raider",
        "Weissach Wraith",
        "Ingolstadt Privateer",
        "Munich Buccaneer",
        "Bavarian Bounty",
        "Gullwing Gale",
        "Sant'Agata Bull",
        "Maranello Rose",
        "Prancing Gull"
      ]);
      var FLAG_KINDS = Object.freeze(["skull", "coupe", "suv", "wedge", "sedan"]);
      var FLAG_ICONS = Object.freeze({
        coupe: ["...XXXXX...", "..XXXXXXXX.", "XXXXXXXXXXX", ".XX.....XX."],
        suv: ["..XXXXXXXX.", ".XXXXXXXXXX", "XXXXXXXXXXX", ".XX.....XX."],
        wedge: ["......XX...", "..XXXXXXXX.", "XXXXXXXXXXX", ".XX.....XX."],
        sedan: ["...XXXXX...", ".XXXXXXXXX.", "XXXXXXXXXXX", ".XX.....XX."],
        raven: ["..XXXXXXX..", ".XX.XXX.XX.", "XXXXX.XXXXX", ".XX.XXX.XX."],
        sun: ["....XXX....", "..XXXXXXX..", "XXXXXXXXXXX", "..XXXXXXX.."]
      });
      var HULLS = Object.freeze([
        Object.freeze({
          id: "sloop",
          title: "Sloop",
          maxHp: 10,
          speed: 176,
          reload: 0.92,
          damage: 1,
          shots: 1,
          range: 1100,
          scale: 1.36
        }),
        Object.freeze({
          id: "brig",
          title: "Brig",
          maxHp: 12,
          speed: 190,
          reload: 0.84,
          damage: 1,
          shots: 1,
          range: 1160,
          scale: 1.4
        }),
        Object.freeze({
          id: "frigate",
          title: "Frigate",
          maxHp: 14,
          speed: 198,
          reload: 0.78,
          damage: 2,
          shots: 1,
          range: 1200,
          scale: 1.52
        }),
        Object.freeze({
          id: "galleon",
          title: "Galleon",
          maxHp: 16,
          speed: 188,
          reload: 0.72,
          damage: 2,
          shots: 2,
          range: 1240,
          scale: 1.64
        }),
        Object.freeze({
          id: "line",
          title: "Ship of the line",
          maxHp: 18,
          speed: 180,
          reload: 0.66,
          damage: 2,
          shots: 2,
          range: 1300,
          scale: 1.76
        })
      ]);
      var PRESTIGE_COSTS = Object.freeze([800, 2e3, 4500, 8e3]);
      var PERM_UPGRADES = Object.freeze([
        Object.freeze({ id: "ribs", title: "Oak ribs", blurb: "+1 base hull", cost: 30, max: 8 }),
        Object.freeze({ id: "silk", title: "Silk sails", blurb: "+8 base speed", cost: 36, max: 6 }),
        Object.freeze({ id: "powder", title: "Fine powder", blurb: "Base reload a touch faster", cost: 40, max: 6 }),
        Object.freeze({ id: "shot", title: "Iron shot", blurb: "+1 base damage", cost: 70, max: 2 }),
        Object.freeze({ id: "nest", title: "Crow's nest", blurb: "+40 range", cost: 28, max: 5 })
      ]);
      var COSMETICS = Object.freeze([
        Object.freeze({ id: "trim-gold", slot: "trim", title: "Gold trim", cost: 24, value: "gold" }),
        Object.freeze({ id: "trim-blood", slot: "trim", title: "Blood trim", cost: 24, value: "blood" }),
        Object.freeze({ id: "trim-blue", slot: "trim", title: "Brand trim", cost: 20, value: "blue" }),
        Object.freeze({ id: "sail-solid", slot: "sails", title: "Plain sails", cost: 16, value: "solid" }),
        Object.freeze({ id: "sail-check", slot: "sails", title: "Checkered sails", cost: 22, value: "check" }),
        Object.freeze({ id: "sail-blue", slot: "sails", title: "Blue sails", cost: 22, value: "blue" }),
        Object.freeze({ id: "pen-raven", slot: "pennant", title: "Raven pennant", cost: 18, value: "raven" }),
        Object.freeze({ id: "pen-sun", slot: "pennant", title: "Sun pennant", cost: 18, value: "sun" }),
        Object.freeze({ id: "wake-gold", slot: "wake", title: "Gold wake", cost: 16, value: "gold" }),
        Object.freeze({ id: "wake-blue", slot: "wake", title: "Blue wake", cost: 16, value: "blue" }),
        Object.freeze({ id: "fig-bull", slot: "figure", title: "Bull figurehead", cost: 30, value: "bull" }),
        Object.freeze({ id: "fig-kraken", slot: "figure", title: "Kraken figurehead", cost: 34, value: "kraken" })
      ]);
      var DEFAULT_COSMETICS = Object.freeze({
        trim: "none",
        sails: "stripe",
        pennant: "skull",
        wake: "foam",
        figure: "none"
      });
      var EVENT_KINDS = Object.freeze(["fog", "squall", "barrage", "kraken", "supply", "boarding"]);
      var EVENT_LABELS = Object.freeze({
        fog: "Fog bank",
        squall: "Squall",
        barrage: "Broadside",
        kraken: "Kraken",
        supply: "Supply drift",
        boarding: "Boarding party"
      });
      var MAX_ALIVE_CAP = 28;
      var COMBO_WINDOW_S = 8;
      var GILDED_CHANCE = 0.06;
      var GILDED_SCORE_MULT = 3;
      function pickFrom(list, rng = Math.random) {
        const i = Math.floor(rng() * list.length);
        return list[Math.min(list.length - 1, Math.max(0, i))];
      }
      function pickShipName(rng = Math.random) {
        return pickFrom(SHIP_NAMES, rng);
      }
      function pickFlagKind(rng = Math.random) {
        const r = rng();
        if (r < 0.58) return "skull";
        return FLAG_KINDS[1 + Math.min(3, Math.floor((r - 0.58) / 0.42 * 4))];
      }
      function emptyPerms() {
        return { ribs: 0, silk: 0, powder: 0, shot: 0, nest: 0 };
      }
      function hullByTier(tier) {
        const i = Math.max(0, Math.min(HULLS.length - 1, tier | 0));
        return HULLS[i];
      }
      function createPlayerStats(save) {
        const hull = hullByTier(save && save.hull);
        const perms = save && save.perms || emptyPerms();
        const powder = Math.max(0, perms.powder | 0);
        return {
          maxHp: hull.maxHp + Math.max(0, perms.ribs | 0),
          speed: hull.speed + Math.max(0, perms.silk | 0) * 8,
          reload: Math.max(PLAYER_CAPS.reload, +(hull.reload * Math.pow(0.96, powder)).toFixed(3)),
          damage: hull.damage + Math.max(0, perms.shot | 0),
          shots: hull.shots,
          range: hull.range + Math.max(0, perms.nest | 0) * 40
        };
      }
      function headingForward(heading) {
        const h = Number(heading) || 0;
        return { x: -Math.sin(h), y: -Math.cos(h) };
      }
      function isUpgradeAvailable(stats, id) {
        switch (id) {
          case "hull":
            return stats.maxHp < PLAYER_CAPS.maxHp;
          case "reload":
            return stats.reload > PLAYER_CAPS.reload + 1e-6;
          case "heavy":
            return stats.damage < PLAYER_CAPS.damage;
          case "sails":
            return stats.speed < PLAYER_CAPS.speed;
          case "twin":
            return stats.shots < PLAYER_CAPS.shots;
          case "carpenter":
            return true;
          default:
            return false;
        }
      }
      function rollUpgrades(stats, rng = Math.random, count = 3) {
        const pool = UPGRADES.filter((u) => isUpgradeAvailable(stats, u.id));
        for (let i = pool.length - 1; i > 0; i--) {
          const j = Math.floor(rng() * (i + 1));
          [pool[i], pool[j]] = [pool[j], pool[i]];
        }
        return pool.slice(0, count);
      }
      function applyUpgrade(stats, id) {
        const next = { ...stats };
        let heal = 0;
        switch (id) {
          case "hull":
            next.maxHp = Math.min(PLAYER_CAPS.maxHp, next.maxHp + 2);
            heal = 2;
            break;
          case "reload":
            next.reload = Math.max(PLAYER_CAPS.reload, +(next.reload * 0.85).toFixed(3));
            break;
          case "heavy":
            next.damage = Math.min(PLAYER_CAPS.damage, next.damage + 1);
            break;
          case "sails":
            next.speed = Math.min(PLAYER_CAPS.speed, Math.round(next.speed * 1.14));
            break;
          case "twin":
            next.shots = Math.min(PLAYER_CAPS.shots, next.shots + 1);
            break;
          case "carpenter":
            heal = Infinity;
            break;
          default:
            break;
        }
        return { stats: next, heal };
      }
      function waveBudget(n) {
        const w = Math.max(1, n | 0);
        return Math.min(72, 5 + w * 3);
      }
      function maxAliveForWave(n) {
        const w = Math.max(1, n | 0);
        return Math.min(MAX_ALIVE_CAP, 6 + Math.floor(w * 1.6));
      }
      function spawnGap(n) {
        const w = Math.max(1, n | 0);
        return Math.max(0.34, 1.12 - w * 0.055);
      }
      function spawnBatch(n) {
        const w = Math.max(1, n | 0);
        return Math.min(4, 1 + Math.floor((w - 1) / 3));
      }
      function bossForWave(n) {
        const w = n | 0;
        if (w < 5 || w % 5 !== 0) return null;
        if (w >= 15) return "dreadnought";
        if (w >= 10) return "blackgalleon";
        return "manowar";
      }
      function scaleEnemy(typeId, wave) {
        const type = ENEMY_TYPES[typeId] || ENEMY_TYPES.sloop;
        const w = Math.max(1, wave | 0);
        const grow = type.boss ? 1 + (w - 1) * 0.1 : 1 + (w - 1) * 0.18;
        return {
          hp: Math.max(type.hp, Math.round(type.hp * grow)),
          damage: type.damage + (w >= 9 ? 1 : 0) + (w >= 15 ? 1 : 0),
          speed: Math.round(type.speed * (1 + Math.min(0.28, (w - 1) * 0.012)))
        };
      }
      function planWave(n, rng = Math.random) {
        let budget = waveBudget(n);
        const out = [];
        while (budget > 0 && out.length < 56) {
          const options = [{ id: "sloop", w: 6 }];
          if (n >= 2 && budget >= ENEMY_TYPES.brig.cost) options.push({ id: "brig", w: 4 });
          if (n >= 3 && budget >= ENEMY_TYPES.galleon.cost) {
            options.push({ id: "galleon", w: n >= 5 ? 3 : 1 });
          }
          if (n >= 3 && budget >= ENEMY_TYPES.fireship.cost) options.push({ id: "fireship", w: 2 });
          if (n >= 4 && budget >= ENEMY_TYPES.raider.cost) options.push({ id: "raider", w: 4 });
          if (n >= 5 && budget >= ENEMY_TYPES.privateer.cost) options.push({ id: "privateer", w: 2 });
          if (n >= 6 && budget >= ENEMY_TYPES.frigate.cost) options.push({ id: "frigate", w: 3 });
          if (n >= 6 && budget >= ENEMY_TYPES.prize.cost) options.push({ id: "prize", w: 1 });
          if (n >= 7 && budget >= ENEMY_TYPES.wraith.cost) options.push({ id: "wraith", w: 2 });
          const total = options.reduce((s, o) => s + o.w, 0);
          let roll = rng() * total;
          let pick = options[0];
          for (const o of options) {
            roll -= o.w;
            if (roll < 0) {
              pick = o;
              break;
            }
          }
          out.push(pick.id);
          budget -= ENEMY_TYPES[pick.id].cost;
        }
        return out;
      }
      function comboMultiplier(combo) {
        return Math.min(4, Math.max(1, combo | 0));
      }
      function scoreForSink(typeId, opts = {}) {
        const type = ENEMY_TYPES[typeId] || ENEMY_TYPES.sloop;
        const gilded = opts.gilded ? GILDED_SCORE_MULT : 1;
        return Math.round(type.score * gilded * comboMultiplier(opts.combo ?? 1));
      }
      function waveClearBonus(n) {
        return 100 * Math.max(1, n | 0);
      }
      function flightTime(dist) {
        return Math.min(1.25, Math.max(0.38, 0.32 + dist / 640));
      }
      function shipCenter(ship) {
        return { x: ship.x, y: ship.y - 16 };
      }
      function leadPoint(from, target) {
        const c = shipCenter(target);
        let t = flightTime(Math.hypot(c.x - from.x, c.y - from.y));
        let px = c.x;
        let py = c.y;
        for (let i = 0; i < 2; i++) {
          px = c.x + (target.vx || 0) * t;
          py = c.y + (target.vy || 0) * t;
          t = flightTime(Math.hypot(px - from.x, py - from.y));
        }
        return { x: px, y: py, dur: t };
      }
      function enemyAimError(n) {
        return Math.max(26, 96 - n * 6);
      }
      function enemyAim(from, player, wave, rng = Math.random) {
        const lead = leadPoint(from, player);
        const err = enemyAimError(wave);
        const a = rng() * Math.PI * 2;
        const r = Math.sqrt(rng()) * err;
        return { x: lead.x + Math.cos(a) * r, y: lead.y + Math.sin(a) * r * 0.6, dur: lead.dur };
      }
      function ballHitsShip(point, ship, pad = 0) {
        const c = shipCenter(ship);
        const s = ship.scale || 1;
        const a = 50 * s + pad;
        const b = 34 * s + pad;
        const dx = (point.x - c.x) / a;
        const dy = (point.y - c.y) / b;
        return dx * dx + dy * dy <= 1;
      }
      function resolvePlayerAim(from, click, enemies, snap = 76) {
        let best = null;
        let bestD = snap;
        for (const e of enemies) {
          if (e.sinking > 0 || e.retire > 0) continue;
          const c = shipCenter(e);
          const d = Math.hypot(c.x - click.x, c.y - click.y);
          if (d < bestD) {
            bestD = d;
            best = e;
          }
        }
        if (best) {
          const lead = leadPoint(from, best);
          return { x: lead.x, y: lead.y, dur: lead.dur, target: best };
        }
        const dist = Math.hypot(click.x - from.x, click.y - from.y);
        return { x: click.x, y: click.y, dur: flightTime(dist), target: null };
      }
      function nearestEnemy(from, enemies) {
        let best = null;
        let bestD = Infinity;
        for (const e of enemies) {
          if (e.sinking > 0 || e.retire > 0) continue;
          const d = Math.hypot(e.x - from.x, e.y - from.y);
          if (d < bestD) {
            bestD = d;
            best = e;
          }
        }
        return best;
      }
      function volleyOffsets(shots) {
        const n = Math.max(1, shots | 0);
        if (n === 1) return [{ dx: 0, dy: 0 }];
        if (n === 2) return [{ dx: -22, dy: -6 }, { dx: 22, dy: 6 }];
        if (n === 3) return [{ dx: -34, dy: -8 }, { dx: 0, dy: 0 }, { dx: 34, dy: 8 }];
        const span = 26 * (n - 1);
        const out = [];
        for (let i = 0; i < n; i++) {
          const u = i / (n - 1) - 0.5;
          out.push({ dx: u * span, dy: i % 2 ? 9 : -7 });
        }
        return out;
      }
      function seaBounds(width, height) {
        const w = Math.max(1, Number(width) || 1);
        const h = Math.max(1, Number(height) || 1);
        const pad = 18;
        return {
          minX: pad,
          maxX: Math.max(pad + 48, w - pad),
          minY: pad,
          maxY: Math.max(pad + 48, h - pad)
        };
      }
      function clampToBounds(ship, bounds) {
        let hit = false;
        if (ship.x < bounds.minX) {
          ship.x = bounds.minX;
          if (ship.vx < 0) ship.vx = 0;
          hit = true;
        } else if (ship.x > bounds.maxX) {
          ship.x = bounds.maxX;
          if (ship.vx > 0) ship.vx = 0;
          hit = true;
        }
        if (ship.y < bounds.minY) {
          ship.y = bounds.minY;
          if (ship.vy < 0) ship.vy = 0;
          hit = true;
        } else if (ship.y > bounds.maxY) {
          ship.y = bounds.maxY;
          if (ship.vy > 0) ship.vy = 0;
          hit = true;
        }
        return hit;
      }
      function steerPlayer(ship, input, dt, bounds, stats) {
        const ix = (input.right ? 1 : 0) - (input.left ? 1 : 0);
        const iy = (input.down ? 1 : 0) - (input.up ? 1 : 0);
        const len = Math.hypot(ix, iy);
        const speed = stats && stats.speed ? stats.speed : 0;
        const tx = len > 0 ? ix / len * speed : 0;
        const ty = len > 0 ? iy / len * speed : 0;
        const blend = Math.min(1, (len > 0 ? 14 : 8) * dt);
        ship.vx += (tx - ship.vx) * blend;
        ship.vy += (ty - ship.vy) * blend;
        ship.x += ship.vx * dt;
        ship.y += ship.vy * dt;
        clampToBounds(ship, bounds);
        if (len > 0) {
          ship.heading = Math.atan2(-ix, iy === 0 ? 0 : -iy);
          if (ix !== 0) ship.facing = ix > 0 ? 1 : -1;
        } else if (!Number.isFinite(ship.heading)) {
          ship.heading = 0;
        }
        return ship;
      }
      function stepEnemyAI(e, player, dt, bounds, rng = Math.random) {
        const type = ENEMY_TYPES[e.type] || ENEMY_TYPES.sloop;
        const speed = e.moveSpeed || type.speed;
        e.phase = (e.phase || 0) + dt * 0.9;
        if (e.entering) {
          e.vx = e.enterDir * speed;
          e.vy = 0;
          e.x += e.vx * dt;
          e.facing = e.enterDir;
          if (e.x >= bounds.minX && e.x <= bounds.maxX) e.entering = false;
          return e;
        }
        const dx = player.x - e.x;
        const dy = player.y - e.y;
        const dist = Math.max(1, Math.hypot(dx, dy));
        const behavior = e.behavior || type.behavior;
        let tx = 0;
        let ty = 0;
        let pace = speed;
        if (behavior === "charge") {
          tx = dx / dist;
          ty = dy / dist;
          pace = speed * 1.18;
        } else if (behavior === "flee") {
          if (dist < type.range) {
            tx = -dx / dist;
            ty = -dy / dist;
            pace = speed * 1.08;
          } else {
            tx = Math.cos(e.phase * 0.6);
            ty = Math.sin(e.phase) * 0.35;
          }
        } else if (behavior === "flank") {
          const side = Math.cos(e.phase) >= 0 ? 1 : -1;
          tx = -dy / dist * side * 0.85 + dx / dist * 0.25;
          ty = dx / dist * side * 0.85 + dy / dist * 0.25;
          const len = Math.hypot(tx, ty) || 1;
          tx /= len;
          ty /= len;
        } else if (dist > type.range * 1.12) {
          tx = dx / dist;
          ty = dy / dist;
        } else if (dist < type.range * 0.62) {
          tx = -dx / dist;
          ty = -dy / dist;
        } else {
          ty = Math.sin(e.phase) * 0.9;
          tx = Math.cos(e.phase * 0.7) * 0.25;
        }
        const blend = Math.min(1, 1.8 * dt);
        e.vx += (tx * pace - e.vx) * blend;
        e.vy += (ty * pace * 0.72 - e.vy) * blend;
        e.x += e.vx * dt;
        e.y += e.vy * dt;
        clampToBounds(e, bounds);
        if (Math.abs(e.vx) > 12) e.facing = e.vx > 0 ? 1 : -1;
        else e.facing = dx >= 0 ? 1 : -1;
        void rng;
        return e;
      }
      function giveBossRoom(ships, pad = 86) {
        const bosses = ships.filter((s) => s.boss && !(s.sinking > 0));
        if (!bosses.length) return;
        for (const b of bosses) {
          const need = pad * Math.max(1, (b.scale || 2) / 2);
          for (const e of ships) {
            if (e === b || e.sinking > 0) continue;
            const dx = e.x - b.x;
            const dy = e.y - b.y;
            const d = Math.hypot(dx, dy);
            if (!d || d >= need) continue;
            const k = (need - d) / need * 36;
            e.x += dx / d * k;
            e.y += dy / d * k;
          }
        }
      }
      function separate(ships, minDist = 70, push = 40, dt = 0.016) {
        for (let i = 0; i < ships.length; i++) {
          for (let j = i + 1; j < ships.length; j++) {
            const a = ships[i];
            const b = ships[j];
            if (a.entering || b.entering) continue;
            const dx = a.x - b.x;
            const dy = a.y - b.y;
            const d = Math.hypot(dx, dy);
            if (d >= minDist || d === 0) continue;
            const k = (minDist - d) / minDist * push * dt;
            const nx = dx / d;
            const ny = dy / d;
            a.x += nx * k;
            a.y += ny * k;
            b.x -= nx * k;
            b.y -= ny * k;
          }
        }
      }
      var HAZARD_KINDS = Object.freeze(["sinkhole", "megalodon", "reef", "mine"]);
      function hazardInterval(n) {
        const w = Math.max(1, n | 0);
        return Math.max(5.2, 17 - w * 0.62);
      }
      function pickHazardKind(wave, rng = Math.random) {
        const roll = rng();
        const bossWave = (wave | 0) >= 5 && (wave | 0) % 5 === 0;
        if (bossWave) {
          if (roll < 0.42) return "megalodon";
          if (roll < 0.78) return "sinkhole";
          return roll < 0.9 ? "reef" : "mine";
        }
        if (roll < 0.32) return "sinkhole";
        if (roll < 0.58) return "megalodon";
        if (roll < 0.8) return "reef";
        return "mine";
      }
      function createHazard(kind, bounds, rng = Math.random, wave = 1) {
        const spanX = Math.max(1, bounds.maxX - bounds.minX);
        const spanY = Math.max(1, bounds.maxY - bounds.minY);
        const x = bounds.minX + rng() * spanX;
        const y = bounds.minY + rng() * spanY;
        const w = Math.max(1, wave | 0);
        if (kind === "megalodon") {
          const fromLeft = rng() < 0.5;
          return {
            kind,
            x: fromLeft ? bounds.minX - 90 : bounds.maxX + 90,
            y: bounds.minY + rng() * spanY,
            vx: (fromLeft ? 1 : -1) * (210 + Math.min(90, w * 6)),
            vy: (rng() - 0.5) * 36,
            life: 0,
            max: 9,
            biteR: 52 + Math.min(18, w),
            damage: w >= 10 ? 3 : 2,
            phase: rng() * Math.PI * 2,
            bitten: {}
          };
        }
        if (kind === "sinkhole") {
          const maxR = 70 + Math.min(36, w * 2);
          return {
            kind,
            x,
            y,
            r: maxR * 0.35,
            maxR,
            life: 0,
            max: 8 + rng() * 4,
            pull: 120 + w * 4,
            dps: 1.35 + w * 0.06,
            phase: rng() * Math.PI * 2
          };
        }
        if (kind === "reef") {
          return {
            kind,
            x,
            y,
            r: 40 + rng() * 18,
            life: 0,
            max: 12 + rng() * 6,
            damage: 1,
            tick: {},
            phase: rng() * Math.PI * 2
          };
        }
        return {
          kind: "mine",
          x,
          y,
          r: 18,
          blast: 78,
          life: 0,
          max: 14 + rng() * 5,
          damage: 3,
          phase: rng() * Math.PI * 2,
          exploded: false
        };
      }
      function stepHazard(h, dt, bounds) {
        h.life += dt;
        h.phase = (h.phase || 0) + dt;
        if (h.kind === "sinkhole") {
          const u = Math.min(1, h.life / 1.6);
          h.r = h.maxR * (0.35 + 0.65 * u);
        } else if (h.kind === "megalodon") {
          h.x += h.vx * dt;
          h.y += Math.sin(h.phase * 1.7) * 28 * dt;
          if (bounds) {
            if (h.y < bounds.minY) h.y = bounds.minY;
            if (h.y > bounds.maxY) h.y = bounds.maxY;
          }
        }
        return h.life < h.max && !h.exploded;
      }
      function hazardInfluence(h, ship, dt) {
        const none = { dx: 0, dy: 0, damage: 0, explode: false };
        if (!h || !ship || ship.sinking > 0 || h.exploded) return none;
        const dx = h.x - ship.x;
        const dy = h.y - ship.y;
        const dist = Math.hypot(dx, dy) || 1e-4;
        if (h.kind === "sinkhole") {
          const reach = h.r * 2.7;
          if (dist > reach) return none;
          const resist = ship.boss ? 0.38 : 1;
          const pull = (1 - dist / reach) * h.pull * dt * resist;
          const damage = dist < h.r * 0.7 ? h.dps * dt * (ship.boss ? 0.55 : 1) : 0;
          return { dx: dx / dist * pull, dy: dy / dist * pull, damage, explode: false };
        }
        if (h.kind === "megalodon") {
          if (dist > h.biteR) return none;
          const id = ship.id;
          if (h.bitten[id] != null && h.life - h.bitten[id] <= 1.15) return none;
          h.bitten[id] = h.life;
          return { dx: 0, dy: 0, damage: h.damage, explode: false };
        }
        if (h.kind === "reef") {
          if (dist > h.r) return none;
          const id = ship.id;
          if (h.tick[id] != null && h.life - h.tick[id] < 0.85) return none;
          h.tick[id] = h.life;
          return { dx: 0, dy: 0, damage: h.damage, explode: false };
        }
        if (dist > h.r + 10) return none;
        h.exploded = true;
        return { dx: 0, dy: 0, damage: 0, explode: true };
      }
      function mineBlastHits(h, ship) {
        if (!h || !ship || ship.sinking > 0) return false;
        return Math.hypot(ship.x - h.x, ship.y - h.y) <= (h.blast || 78);
      }
      function emptySave() {
        return {
          best: 0,
          bestWave: 0,
          sunk: 0,
          runs: 0,
          doubloons: 0,
          hull: 0,
          perms: emptyPerms(),
          cosmetics: { ...DEFAULT_COSMETICS },
          owned: [],
          board: []
        };
      }
      function normalizePerms(raw) {
        const base = emptyPerms();
        if (!raw || typeof raw !== "object") return base;
        for (const key of Object.keys(base)) {
          base[key] = Math.max(0, Math.floor(Number(raw[key]) || 0));
        }
        return base;
      }
      function normalizeCosmetics(raw) {
        const next = { ...DEFAULT_COSMETICS };
        if (!raw || typeof raw !== "object") return next;
        for (const slot of Object.keys(DEFAULT_COSMETICS)) {
          if (typeof raw[slot] === "string" && raw[slot]) next[slot] = raw[slot];
        }
        return next;
      }
      function normalizeSave(raw) {
        const base = emptySave();
        if (!raw || typeof raw !== "object") return base;
        base.best = Math.max(0, Number(raw.best) || 0);
        base.bestWave = Math.max(0, Number(raw.bestWave) || 0);
        base.sunk = Math.max(0, Number(raw.sunk) || 0);
        base.runs = Math.max(0, Number(raw.runs) || 0);
        base.doubloons = Math.max(0, Math.floor(Number(raw.doubloons) || 0));
        base.hull = Math.max(0, Math.min(HULLS.length - 1, Math.floor(Number(raw.hull) || 0)));
        base.perms = normalizePerms(raw.perms);
        base.cosmetics = normalizeCosmetics(raw.cosmetics);
        base.owned = Array.isArray(raw.owned) ? raw.owned.filter((id) => typeof id === "string") : [];
        base.board = Array.isArray(raw.board) ? raw.board.filter((row) => row && typeof row === "object") : [];
        return base;
      }
      function readSave(storage) {
        try {
          const raw = storage && storage.getItem(SAVE_KEY);
          if (!raw) return emptySave();
          return normalizeSave(JSON.parse(raw));
        } catch {
          return emptySave();
        }
      }
      function writeSave(storage, save) {
        try {
          if (storage) storage.setItem(SAVE_KEY, JSON.stringify(save));
        } catch {
        }
      }
      function recordRun(save, run) {
        const base = normalizeSave(save);
        const spent = !!(run && run.spent);
        const score = Math.max(0, run && run.score | 0);
        const newBest = !spent && score > base.best;
        return {
          save: {
            ...base,
            best: spent ? base.best : Math.max(base.best, score),
            bestWave: spent ? base.bestWave : Math.max(base.bestWave, run.wave | 0),
            sunk: base.sunk + Math.max(0, run && run.sunk | 0),
            runs: base.runs + (score > 0 || run && run.sunk > 0 ? 1 : 0)
          },
          newBest: newBest && score > 0
        };
      }
      function bankDoubloons(save, amount) {
        const next = normalizeSave(save);
        next.doubloons = Math.max(0, next.doubloons + Math.floor(Number(amount) || 0));
        return next;
      }
      function doubloonsForSink(typeId, opts = {}) {
        const type = ENEMY_TYPES[typeId] || ENEMY_TYPES.sloop;
        let n = type.boss ? 14 : type.prize ? 18 : Math.max(1, Math.round(type.score / 120));
        if (opts.gilded) n *= 2;
        if ((opts.combo | 0) >= 3) n += 1;
        return n;
      }
      function chestDoubloons() {
        return 10;
      }
      function supplyDoubloons(wave) {
        return 6 + Math.min(10, Math.max(1, wave | 0));
      }
      function waveDoubloons(n) {
        return 2 + Math.max(1, n | 0);
      }
      function buyPerm(save, id) {
        const next = normalizeSave(save);
        const spec = PERM_UPGRADES.find((row) => row.id === id);
        if (!spec) return { save: next, ok: false, reason: "unknown" };
        if ((next.perms[id] || 0) >= spec.max) return { save: next, ok: false, reason: "max" };
        if (next.doubloons < spec.cost) return { save: next, ok: false, reason: "poor" };
        next.doubloons -= spec.cost;
        next.perms = { ...next.perms, [id]: (next.perms[id] || 0) + 1 };
        return { save: next, ok: true, rank: next.perms[id] };
      }
      function buyCosmetic(save, id) {
        const next = normalizeSave(save);
        const spec = COSMETICS.find((row) => row.id === id);
        if (!spec) return { save: next, ok: false, reason: "unknown" };
        if (!next.owned.includes(spec.id)) {
          if (next.doubloons < spec.cost) return { save: next, ok: false, reason: "poor" };
          next.doubloons -= spec.cost;
          next.owned = next.owned.concat(spec.id);
        }
        next.cosmetics = { ...next.cosmetics, [spec.slot]: spec.value };
        return { save: next, ok: true };
      }
      function prestigeCost(tier) {
        const i = tier | 0;
        if (i < 0 || i >= PRESTIGE_COSTS.length) return null;
        return PRESTIGE_COSTS[i];
      }
      function spendRunOnPrestige(save, run) {
        const next = normalizeSave(save);
        const cost = prestigeCost(next.hull);
        const score = Math.max(0, run && run.score | 0);
        if (cost == null) return { save: next, ok: false, reason: "max" };
        if (score < cost) return { save: next, ok: false, reason: "short", cost };
        next.hull += 1;
        return { save: next, ok: true, cost, hull: HULLS[next.hull] };
      }
      function mitigateDamage(ship, dmg) {
        const amount = Math.max(0, Math.floor(Number(dmg) || 0));
        if (!ship || !ship.phase || amount <= 0) return amount;
        ship.phaseTick = (ship.phaseTick || 0) + 1;
        return ship.phaseTick % 2 === 0 ? 0 : amount;
      }
      function bossOpening(typeId) {
        if (typeId === "manowar") return "barrage";
        if (typeId === "blackgalleon") return "fog";
        if (typeId === "dreadnought") return "squall";
        return null;
      }
      function eventInterval(n) {
        const w = Math.max(1, n | 0);
        return Math.max(6.4, 15.5 - w * 0.42);
      }
      function pickEventKind(wave, rng = Math.random) {
        const w = Math.max(1, wave | 0);
        const pool = ["fog", "supply"];
        if (w >= 2) pool.push("squall", "boarding");
        if (w >= 3) pool.push("barrage");
        if (w >= 4) pool.push("kraken");
        return pool[Math.floor(rng() * pool.length) % pool.length];
      }
      function createEvent(kind, bounds, rng = Math.random, wave = 1) {
        const spanX = Math.max(1, bounds.maxX - bounds.minX);
        const spanY = Math.max(1, bounds.maxY - bounds.minY);
        const x = bounds.minX + rng() * spanX;
        const y = bounds.minY + rng() * spanY;
        const w = Math.max(1, wave | 0);
        if (kind === "fog") {
          return { kind, x, y, r: 128 + Math.min(48, w * 4), life: 0, max: 8.5, phase: rng() * 6 };
        }
        if (kind === "squall") {
          const a = rng() * Math.PI * 2;
          return {
            kind,
            x,
            y,
            vx: Math.cos(a),
            vy: Math.sin(a) * 0.65,
            life: 0,
            max: 5.4,
            force: 96 + w * 5,
            phase: 0
          };
        }
        if (kind === "barrage") {
          const n = 4 + Math.min(3, Math.floor(w / 3));
          const shots = [];
          for (let i = 0; i < n; i++) {
            shots.push({
              x: bounds.minX + rng() * spanX,
              y: bounds.minY + rng() * spanY,
              arm: 0.65 + i * 0.26,
              boom: false,
              hit: {}
            });
          }
          return { kind, life: 0, max: 1.15 + n * 0.26, shots, damage: w >= 8 ? 3 : 2, r: 48, phase: 0 };
        }
        if (kind === "kraken") {
          return {
            kind,
            x,
            y,
            r: 40 + Math.min(16, w),
            life: 0,
            max: 4.4,
            slam: 1.15,
            slammed: false,
            damage: w >= 10 ? 4 : 3,
            hit: {},
            phase: rng() * 6
          };
        }
        if (kind === "supply") {
          return { kind, x, y, vx: (rng() - 0.5) * 28, vy: (rng() - 0.5) * 18, life: 0, max: 12, taken: false, phase: 0 };
        }
        return { kind: "boarding", life: 0, max: 6.2, slow: 0.42, dps: 0.55, range: 84, phase: 0 };
      }
      function stepEvent(ev, dt, bounds) {
        ev.life += dt;
        ev.phase = (ev.phase || 0) + dt;
        if (ev.kind === "barrage") {
          for (const shot of ev.shots) {
            if (ev.life >= shot.arm) shot.boom = true;
          }
        } else if (ev.kind === "kraken") {
          if (ev.life >= ev.slam) ev.slammed = true;
        } else if (ev.kind === "supply") {
          ev.x += (ev.vx || 0) * dt;
          ev.y += (ev.vy || 0) * dt;
          if (bounds) {
            if (ev.x < bounds.minX || ev.x > bounds.maxX) ev.vx = -(ev.vx || 0);
            if (ev.y < bounds.minY || ev.y > bounds.maxY) ev.vy = -(ev.vy || 0);
          }
        }
        if (ev.kind === "supply" && ev.taken) return false;
        return ev.life < ev.max;
      }
      function eventInfluence(ev, ship, dt) {
        const none = { dx: 0, dy: 0, damage: 0, pickup: false };
        if (!ev || !ship || ship.sinking > 0) return none;
        if (ev.kind === "squall") {
          const resist = ship.boss ? 0.5 : ship.role === "player" ? 0.82 : 1;
          return {
            dx: ev.vx * ev.force * dt * resist,
            dy: ev.vy * ev.force * dt * resist,
            damage: 0,
            pickup: false
          };
        }
        if (ev.kind === "barrage") {
          let damage = 0;
          for (const shot of ev.shots) {
            if (!shot.boom || shot.hit && shot.hit[ship.id]) continue;
            if (Math.hypot(ship.x - shot.x, ship.y - shot.y) > ev.r) continue;
            shot.hit[ship.id] = true;
            damage += ev.damage;
          }
          return { dx: 0, dy: 0, damage, pickup: false };
        }
        if (ev.kind === "kraken") {
          const dx = ev.x - ship.x;
          const dy = ev.y - ship.y;
          const dist = Math.hypot(dx, dy) || 1e-4;
          if (!ev.slammed && dist < 240) {
            const resist = ship.boss ? 0.4 : 1;
            const pull = (1 - dist / 240) * 86 * dt * resist;
            return { dx: dx / dist * pull, dy: dy / dist * pull, damage: 0, pickup: false };
          }
          if (ev.slammed && !(ev.hit && ev.hit[ship.id]) && dist < ev.r * 2.3) {
            ev.hit[ship.id] = true;
            return { dx: 0, dy: 0, damage: ship.boss ? ev.damage * 0.6 : ev.damage, pickup: false };
          }
          return none;
        }
        if (ev.kind === "supply") {
          if (ship.role !== "player" || ev.taken) return none;
          if (Math.hypot(ship.x - ev.x, ship.y - ev.y) > 42) return none;
          ev.taken = true;
          return { dx: 0, dy: 0, damage: 0, pickup: true };
        }
        return none;
      }
      function fogBlocksAim(events, from, target) {
        if (!events || !from || !target) return false;
        for (const ev of events) {
          if (!ev || ev.kind !== "fog") continue;
          const td = Math.hypot(target.x - ev.x, target.y - ev.y);
          if (td > ev.r) continue;
          const fd = Math.hypot(from.x - ev.x, from.y - ev.y);
          if (fd > ev.r * 0.85) return true;
        }
        return false;
      }
      function boardingPressure(ev, player, enemies, dt) {
        if (!ev || ev.kind !== "boarding" || !player) return null;
        let close = false;
        for (const enemy of enemies || []) {
          if (!enemy || enemy.sinking > 0 || enemy.entering) continue;
          if (Math.hypot(enemy.x - player.x, enemy.y - player.y) <= ev.range) {
            close = true;
            break;
          }
        }
        if (!close) return null;
        return { slow: ev.slow, damage: ev.dps * dt };
      }
      function localDayKey(date) {
        return `${date.getFullYear()}-${date.getMonth() + 1}-${date.getDate()}`;
      }
      function localMonthKey(date) {
        return `${date.getFullYear()}-${date.getMonth() + 1}`;
      }
      function localWeekKey(date) {
        const copy = new Date(date.getFullYear(), date.getMonth(), date.getDate());
        const weekday = (copy.getDay() + 6) % 7;
        copy.setDate(copy.getDate() - weekday);
        return localDayKey(copy);
      }
      function recordDeskScore(save, row, now = /* @__PURE__ */ new Date()) {
        const next = normalizeSave(save);
        const person = String(row && row.person || "").trim().toLowerCase();
        const score = Math.max(0, Math.floor(Number(row && row.score) || 0));
        if (!person || score <= 0) return next;
        const at = now instanceof Date ? now : new Date(now);
        next.board = next.board.concat({
          person,
          name: row && row.name || person,
          score,
          wave: Math.max(0, Math.floor(Number(row && row.wave) || 0)),
          sunk: Math.max(0, Math.floor(Number(row && row.sunk) || 0)),
          at: at.toISOString(),
          revision: String(row && row.revision || "")
        }).slice(-240);
        return next;
      }
      function bestRows(rows) {
        const map = /* @__PURE__ */ new Map();
        for (const row of rows) {
          const prev = map.get(row.person);
          if (!prev || row.score > prev.score) map.set(row.person, row);
        }
        return [...map.values()].sort((a, b) => b.score - a.score || String(a.name).localeCompare(String(b.name)));
      }
      function deskBoards(save, opts = {}) {
        const now = opts.now instanceof Date ? opts.now : /* @__PURE__ */ new Date();
        const revision = String(opts.revision || "");
        const rows = (normalizeSave(save).board || []).map((row) => {
          const at = new Date(row.at);
          if (Number.isNaN(at.getTime())) return null;
          return { ...row, atDate: at };
        }).filter(Boolean);
        const day = localDayKey(now);
        const week = localWeekKey(now);
        const month = localMonthKey(now);
        const shape = (id, label, list) => ({
          id,
          label,
          rows: bestRows(list).map((row) => ({
            person: row.person,
            name: row.name,
            score: row.score,
            wave: row.wave,
            sunk: row.sunk
          }))
        });
        return {
          day: shape("day", "Today", rows.filter((row) => localDayKey(row.atDate) === day)),
          week: shape("week", "This week", rows.filter((row) => localWeekKey(row.atDate) === week)),
          month: shape("month", "This month", rows.filter((row) => localMonthKey(row.atDate) === month)),
          revision: shape(
            "revision",
            revision ? `This revision (${revision})` : "This revision",
            rows.filter((row) => row.revision === revision)
          )
        };
      }
      module.exports = {
        SAVE_KEY,
        PLAYER_BASE,
        PLAYER_CAPS,
        ENEMY_TYPES,
        UPGRADES,
        SHIP_NAMES,
        FLAG_KINDS,
        FLAG_ICONS,
        HULLS,
        PRESTIGE_COSTS,
        PERM_UPGRADES,
        COSMETICS,
        DEFAULT_COSMETICS,
        EVENT_KINDS,
        EVENT_LABELS,
        COMBO_WINDOW_S,
        GILDED_CHANCE,
        pickShipName,
        pickFlagKind,
        createPlayerStats,
        headingForward,
        hullByTier,
        isUpgradeAvailable,
        rollUpgrades,
        applyUpgrade,
        waveBudget,
        maxAliveForWave,
        spawnGap,
        spawnBatch,
        bossForWave,
        bossOpening,
        scaleEnemy,
        planWave,
        comboMultiplier,
        scoreForSink,
        waveClearBonus,
        flightTime,
        shipCenter,
        leadPoint,
        enemyAimError,
        enemyAim,
        ballHitsShip,
        resolvePlayerAim,
        nearestEnemy,
        volleyOffsets,
        seaBounds,
        clampToBounds,
        steerPlayer,
        stepEnemyAI,
        giveBossRoom,
        separate,
        HAZARD_KINDS,
        hazardInterval,
        pickHazardKind,
        createHazard,
        stepHazard,
        hazardInfluence,
        mineBlastHits,
        mitigateDamage,
        eventInterval,
        pickEventKind,
        createEvent,
        stepEvent,
        eventInfluence,
        fogBlocksAim,
        boardingPressure,
        emptySave,
        normalizeSave,
        readSave,
        writeSave,
        recordRun,
        bankDoubloons,
        doubloonsForSink,
        chestDoubloons,
        supplyDoubloons,
        waveDoubloons,
        buyPerm,
        buyCosmetic,
        prestigeCost,
        spendRunOnPrestige,
        recordDeskScore,
        deskBoards
      };
    }
  });

  // ../../src/idle-fx.js
  var require_idle_fx = __commonJS({
    "../../src/idle-fx.js"(exports, module) {
      "use strict";
      var MAX_PARTS = 320;
      var MAX_TEXTS = 12;
      function createFx() {
        return { parts: [], texts: [], shake: 0 };
      }
      function push(fx, p) {
        if (fx.parts.length >= MAX_PARTS) fx.parts.shift();
        fx.parts.push(p);
      }
      function between(rng, a, b) {
        return a + (b - a) * rng();
      }
      function splinters(fx, x, y, n, rng = Math.random, power = 1) {
        for (let i = 0; i < n; i++) {
          const a = -Math.PI * rng();
          const sp = between(rng, 60, 190) * power;
          push(fx, {
            kind: "splinter",
            x,
            y,
            vx: Math.cos(a) * sp,
            vy: Math.sin(a) * sp - 40,
            g: 420,
            life: 0,
            max: between(rng, 0.7, 1.3),
            size: between(rng, 2, 5),
            rot: rng() * Math.PI,
            vr: (rng() - 0.5) * 12,
            color: rng() < 0.7 ? "#6b3e22" : "#c9a36a"
          });
        }
      }
      function spray(fx, x, y, n, rng = Math.random, power = 1) {
        for (let i = 0; i < n; i++) {
          const a = -Math.PI * (0.15 + 0.7 * rng());
          const sp = between(rng, 50, 150) * power;
          push(fx, {
            kind: "spray",
            x: x + (rng() - 0.5) * 18,
            y,
            vx: Math.cos(a) * sp * 0.6,
            vy: Math.sin(a) * sp,
            g: 360,
            life: 0,
            max: between(rng, 0.5, 0.95),
            size: between(rng, 1.5, 3.2),
            rot: 0,
            vr: 0,
            color: "#dff0ff"
          });
        }
      }
      function smoke(fx, x, y, n, rng = Math.random, tint = "#cfd6df") {
        for (let i = 0; i < n; i++) {
          push(fx, {
            kind: "smoke",
            x: x + (rng() - 0.5) * 8,
            y: y + (rng() - 0.5) * 6,
            vx: (rng() - 0.5) * 24,
            vy: -between(rng, 10, 34),
            g: 0,
            life: 0,
            max: between(rng, 0.7, 1.4),
            size: between(rng, 5, 10),
            rot: 0,
            vr: 0,
            color: tint
          });
        }
      }
      function sparks(fx, x, y, n, rng = Math.random, color = "#ffb43a") {
        for (let i = 0; i < n; i++) {
          const a = rng() * Math.PI * 2;
          const sp = between(rng, 80, 240);
          push(fx, {
            kind: "spark",
            x,
            y,
            vx: Math.cos(a) * sp,
            vy: Math.sin(a) * sp,
            g: 260,
            life: 0,
            max: between(rng, 0.18, 0.4),
            size: between(rng, 1.4, 2.6),
            rot: 0,
            vr: 0,
            color
          });
        }
      }
      function bubbles(fx, x, y, n, rng = Math.random) {
        for (let i = 0; i < n; i++) {
          push(fx, {
            kind: "bubble",
            x: x + (rng() - 0.5) * 50,
            y: y + (rng() - 0.5) * 10,
            vx: (rng() - 0.5) * 10,
            vy: -between(rng, 14, 46),
            g: 0,
            life: 0,
            max: between(rng, 0.7, 1.5),
            size: between(rng, 2, 4.5),
            rot: 0,
            vr: 0,
            color: "#cfe8ff"
          });
        }
      }
      function wake(fx, x, y, facing, color, heading) {
        let ox = -(facing || 1) * 30;
        let oy = 12;
        let vx = -(facing || 1) * 8;
        let vy = 0;
        if (Number.isFinite(heading)) {
          const fxw = -Math.sin(heading);
          const fyw = -Math.cos(heading);
          ox = -fxw * 30;
          oy = -fyw * 16;
          vx = -fxw * 8;
          vy = -fyw * 4;
        }
        const wakeColor = color === "gold" ? "#f5c542" : color === "blue" ? "#7eb6ff" : color || "#e6f2ff";
        push(fx, {
          kind: "wake",
          x: x + ox,
          y: y + oy,
          vx,
          vy,
          g: 0,
          life: 0,
          max: 1.1,
          size: 7,
          rot: 0,
          vr: 0,
          color: wakeColor
        });
      }
      function ring(fx, x, y, color = "#ffb15a") {
        push(fx, {
          kind: "ring",
          x,
          y,
          vx: 0,
          vy: 0,
          g: 0,
          life: 0,
          max: 0.48,
          size: 8,
          rot: 0,
          vr: 0,
          color
        });
      }
      function gust(fx, x, y, vx, vy) {
        push(fx, {
          kind: "streak",
          x,
          y,
          vx,
          vy,
          g: 0,
          life: 0,
          max: 0.4,
          size: 12,
          rot: 0,
          vr: 0,
          color: "rgba(190,220,255,0.85)"
        });
      }
      function coins(fx, x, y, n, rng = Math.random) {
        for (let i = 0; i < n; i++) {
          push(fx, {
            kind: "coin",
            x,
            y,
            vx: (rng() - 0.5) * 120,
            vy: -between(rng, 90, 200),
            g: 520,
            life: 0,
            max: between(rng, 0.7, 1.1),
            size: 3,
            rot: 0,
            vr: 0,
            color: "#f5c542"
          });
        }
      }
      function floatText(fx, x, y, text, color = "#ffffff", size = 15) {
        if (fx.texts.length >= MAX_TEXTS) fx.texts.shift();
        fx.texts.push({ x, y, text, color, size, life: 0, max: 1.15 });
      }
      function addShake(fx, amount) {
        fx.shake = Math.min(14, fx.shake + amount);
      }
      function stepFx(fx, dt) {
        const next = [];
        for (const p of fx.parts) {
          p.life += dt;
          if (p.life >= p.max) continue;
          p.vy += p.g * dt;
          p.x += p.vx * dt;
          p.y += p.vy * dt;
          p.rot += p.vr * dt;
          next.push(p);
        }
        fx.parts = next;
        const texts = [];
        for (const t of fx.texts) {
          t.life += dt;
          if (t.life >= t.max) continue;
          t.y -= 34 * dt;
          texts.push(t);
        }
        fx.texts = texts;
        fx.shake = Math.max(0, fx.shake - dt * 28);
        return fx;
      }
      function clearFx(fx) {
        fx.parts = [];
        fx.texts = [];
        fx.shake = 0;
      }
      module.exports = {
        MAX_PARTS,
        MAX_TEXTS,
        createFx,
        splinters,
        spray,
        smoke,
        sparks,
        bubbles,
        wake,
        ring,
        gust,
        coins,
        floatText,
        addShake,
        stepFx,
        clearFx
      };
    }
  });

  // ../../src/idle-art.js
  var require_idle_art = __commonJS({
    "../../src/idle-art.js"(exports, module) {
      "use strict";
      var { BRAND_BLUE } = require_idle_fleet();
      var { FLAG_ICONS } = require_idle_combat();
      var SINK_SECONDS = 1.35;
      function sailPalette(ship) {
        const kind = ship && ship.cosmetics && ship.cosmetics.sails;
        if (kind === "solid") return ["#f3ecdf", "#f3ecdf", "#e7dcc8"];
        if (kind === "check") return ["#f4efe4", "#1a140f", "#f4efe4"];
        if (kind === "blue") return ["#0582ff", "#d7e8ff", "#0460c4"];
        return null;
      }
      function hullTier(ship) {
        if (!ship) return "full";
        if (ship.boss || ship.type === "galleon" || ship.type === "manowar" || ship.type === "blackgalleon" || ship.type === "dreadnought") {
          return "heavy";
        }
        if (ship.type === "sloop" || ship.type === "raider") return "light";
        return "full";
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
        const masts = light ? [{ x: -2, h: 40, sw: 22 }] : heavy ? [{ x: -18, h: 44, sw: 20 }, { x: 0, h: 56, sw: 24 }, { x: 18, h: 38, sw: 16 }] : [{ x: -14, h: 42, sw: 20 }, { x: 2, h: 52, sw: 22 }, { x: 18, h: 34, sw: 14 }];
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
        if (ship && ship.boss) drawBossCrown(c);
      }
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
        const masts = light ? [{ x: -2, top: -48, sail: 18 }] : heavy ? [{ x: -16, top: -50, sail: 16 }, { x: 0, top: -62, sail: 20 }, { x: 16, top: -44, sail: 14 }] : [{ x: -14, top: -48, sail: 16 }, { x: 2, top: -58, sail: 18 }, { x: 16, top: -40, sail: 12 }];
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
        if (ship && ship.boss) drawBossCrown(c);
      }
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
        const masts = light ? [{ x: -2, top: -50, sail: 20 }] : heavy ? [{ x: -16, top: -48, sail: 16 }, { x: 0, top: -60, sail: 22 }, { x: 18, top: -42, sail: 14 }] : [{ x: -14, top: -46, sail: 16 }, { x: 2, top: -56, sail: 20 }, { x: 16, top: -40, sail: 13 }];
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
        if (ship && ship.boss) drawBossCrown(c);
      }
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
        const masts = light ? [{ x: -2, top: -48, sail: 16 }] : heavy ? [{ x: -16, top: -50, sail: 14 }, { x: 0, top: -62, sail: 18 }, { x: 16, top: -42, sail: 12 }] : [{ x: -14, top: -46, sail: 14 }, { x: 2, top: -56, sail: 16 }, { x: 16, top: -38, sail: 12 }];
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
        const wave = Math.sin(t * 6e-3 + ship.id) * 1.6;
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
          c.save();
          c.globalAlpha = 0.85;
          c.strokeStyle = BRAND_BLUE;
          c.shadowColor = BRAND_BLUE;
          c.shadowBlur = 12;
          c.lineWidth = 2.4;
          c.translate(ship.x, ship.y + 14);
          if (headed) c.rotate(hullRot);
          c.beginPath();
          c.ellipse(0, 0, 58 * s, 12 * s, 0, 0, Math.PI * 2);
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
        drawShipSprite(c, ship);
        c.filter = "none";
        c.shadowBlur = 0;
        drawTrim(c, ship);
        drawFigurehead(c, ship);
        drawFlag(c, ship, opts.t);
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
            ship.role === "player" ? BRAND_BLUE : ship.gilded ? "#f5c542" : "#ff5a4a"
          );
        }
      }
      function ballColor(ball) {
        if (ball.side === "player") return "#ffffff";
        if (ball.side === "enemy") return "#ff8a3d";
        return ball.style === "neon" ? ball.from % 2 === 0 ? "#2ef3ff" : "#ff3fd6" : ball.style === "silhouette" ? BRAND_BLUE : ball.style === "pixel" ? "#f5a623" : "#1a140f";
      }
      function drawBall(c, ball) {
        const glow = ballColor(ball);
        c.save();
        if (ball.side || ball.style === "neon" || ball.style === "silhouette") {
          c.shadowColor = ball.side === "player" ? BRAND_BLUE : glow;
          c.shadowBlur = 14;
        }
        if (ball.side) {
          const ox = ball.px ?? ball.x;
          const oy = ball.py ?? ball.y;
          c.globalAlpha = 0.55;
          c.strokeStyle = glow;
          c.lineWidth = ball.side === "enemy" ? 3.2 : 2.6;
          c.beginPath();
          c.moveTo(ox, oy);
          c.lineTo(ball.x, ball.y);
          c.stroke();
          c.globalAlpha = 0.28;
          c.lineWidth = 6;
          c.beginPath();
          c.moveTo(ox, oy);
          c.lineTo(ball.x, ball.y);
          c.stroke();
          c.globalAlpha = 1;
        }
        c.fillStyle = ball.style === "ink" && !ball.side ? "#111" : glow;
        c.beginPath();
        c.arc(ball.x, ball.y, ball.side === "enemy" ? 5.4 : ball.side ? 4.6 : ball.style === "pixel" ? 3.5 : 3, 0, Math.PI * 2);
        c.fill();
        if (ball.side) {
          c.fillStyle = "rgba(255,255,255,0.8)";
          c.beginPath();
          c.arc(ball.x - 1.1, ball.y - 1.1, 1.3, 0, Math.PI * 2);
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
        c.save();
        c.translate(ball.x1, ball.y1 + 14);
        c.globalAlpha = 0.45 + u * 0.5;
        c.strokeStyle = "#ff6a3a";
        c.lineWidth = 2.4;
        c.setLineDash([4, 3]);
        c.beginPath();
        c.ellipse(0, 0, 14 + (1 - u) * 26, 6 + (1 - u) * 10, 0, 0, Math.PI * 2);
        c.stroke();
        c.setLineDash([]);
        c.globalAlpha = 0.35 + 0.15 * Math.sin(t * 0.02);
        c.fillStyle = "#ff5a4a";
        c.beginPath();
        c.ellipse(0, 0, 14, 6, 0, 0, Math.PI * 2);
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
        c.strokeStyle = splash.style === "neon" ? "rgba(46,243,255,0.7)" : splash.style === "silhouette" ? "rgba(5,130,255,0.55)" : "rgba(220,230,245,0.65)";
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
        const bob = Math.sin(t * 4e-3 + pk.x) * 3;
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
        c.fillStyle = dense ? "#d5f4ff" : "#b7d7ff";
        const blobs = dense ? 7 : 3;
        for (let i = 0; i < blobs; i++) {
          const drift = t * (dense ? 0.012 : 35e-5);
          const cx = ((w * (0.08 + i * 0.14) + Math.sin(drift + i) * (dense ? 70 : 40)) % w + w) % w;
          const cy = h * (0.16 + i % 4 * 0.18) + Math.cos(drift * 0.8 + i) * (dense ? 18 : 14);
          c.globalAlpha = dense ? 0.05 + i % 3 * 0.02 : 0.035;
          c.beginPath();
          c.ellipse(cx, cy, dense ? 110 : 78, dense ? 16 : 14, 0.12 + i * 0.04, 0, Math.PI * 2);
          c.fill();
        }
        const rows = dense ? 16 : 8;
        c.strokeStyle = dense ? "#c5ecff" : "#9ec9ff";
        c.lineWidth = dense ? 1.35 : 1;
        for (let i = 0; i < rows; i++) {
          const y = h / (rows + 1) * (i + 1);
          const crest = dense && i % 3 === 0;
          c.globalAlpha = dense ? (crest ? 0.28 : 0.12) + i / rows * 0.08 : 0.05 + i / rows * 0.07;
          c.lineWidth = crest ? 1.8 : dense ? 1.15 : 1;
          c.beginPath();
          const step = dense ? 22 : 28;
          for (let x = 0; x <= w; x += step) {
            const swell = Math.sin(x * 0.012 + t * 11e-4 + i * 0.65) * (dense ? 5.5 : 2.2);
            const chop = Math.sin(x * 0.041 - t * 18e-4 + i) * (dense ? 1.6 : 0);
            const yy = y + swell + chop + i % 3;
            if (x === 0) c.moveTo(x, yy);
            else c.lineTo(x, yy);
          }
          c.stroke();
        }
        if (dense) {
          c.fillStyle = "#f4fbff";
          for (let i = 0; i < 28; i++) {
            const fx = ((i * 97 + t * 0.02) % w + w) % w;
            const fy = ((i * 53 + Math.sin(t * 1e-3 + i) * 24) % h + h) % h;
            c.globalAlpha = 0.12 + i % 5 * 0.03;
            c.fillRect(fx, fy, i % 4 === 0 ? 7 : 3, 1.4);
          }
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
          const a = i / 6 * Math.PI * 2;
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
            const px = (ev.x || 0) + Math.cos(ang + 1.2) * (i * 28) + Math.sin(t * 4e-3 + i) * 10;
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
          const bob = Math.sin((t || 0) * 4e-3 + (ev.x || 0)) * 3;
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
        drawBall,
        drawLandingMarker,
        drawSplash,
        drawParticle,
        drawFloatText,
        drawPickup,
        drawReticle,
        drawHoverTag,
        drawWater,
        drawHazard,
        drawEvent,
        drawBossPlate
      };
    }
  });

  // ../../src/pirate-board.js
  var require_pirate_board = __commonJS({
    "../../src/pirate-board.js"(exports, module) {
      "use strict";
      var BOARD_IDS = Object.freeze(["day", "week", "month", "revision"]);
      var DEFAULT_LABELS = Object.freeze({
        day: "Today",
        week: "This week",
        month: "This month",
        revision: "This revision"
      });
      var MAX_SCORE = 2e6;
      function whole(value, max) {
        const n = Math.floor(Number(value));
        if (!Number.isFinite(n) || n <= 0) return 0;
        return Math.min(max, n);
      }
      function submitBody(run) {
        return {
          score: whole(run && run.score, MAX_SCORE),
          wave: whole(run && run.wave, 5e3),
          sunk: whole(run && run.sunk, 1e5)
        };
      }
      function normalizeRow(row) {
        if (!row || typeof row !== "object") return null;
        const person = typeof row.person === "string" ? row.person : "";
        const name = typeof row.name === "string" && row.name ? row.name : person;
        const score = Math.max(0, Math.floor(Number(row.score) || 0));
        if (!person && !name) return null;
        return {
          person,
          name,
          score,
          wave: Math.max(0, Math.floor(Number(row.wave) || 0)),
          sunk: Math.max(0, Math.floor(Number(row.sunk) || 0))
        };
      }
      function emptyBoards(revision) {
        const boards = {};
        for (const id of BOARD_IDS) {
          const label = id === "revision" && revision ? `This revision (${revision})` : DEFAULT_LABELS[id];
          boards[id] = { id, label, rows: [] };
        }
        return boards;
      }
      function normalizeBoard(body, fallbackRevision) {
        const source = body && body.boards && typeof body.boards === "object" ? body.boards : {};
        const revision = body && typeof body.revision === "string" && body.revision ? body.revision : fallbackRevision || "";
        const boards = emptyBoards(revision);
        for (const id of BOARD_IDS) {
          const column = source[id] && typeof source[id] === "object" ? source[id] : null;
          if (!column) continue;
          const rows = Array.isArray(column.rows) ? column.rows.map(normalizeRow).filter(Boolean) : [];
          rows.sort((a, b) => b.score - a.score || String(a.name).localeCompare(String(b.name)));
          boards[id] = {
            id,
            label: typeof column.label === "string" && column.label ? column.label : boards[id].label,
            rows
          };
        }
        return {
          ok: true,
          you: body && typeof body.you === "string" ? body.you : "",
          name: body && typeof body.name === "string" ? body.name : "",
          revision,
          posted: Boolean(body && body.posted),
          stale: Boolean(body && body.stale),
          message: body && typeof body.message === "string" ? body.message : "",
          boards
        };
      }
      function boardFailure(error, message) {
        return {
          ok: false,
          error,
          you: "",
          name: "",
          revision: "",
          posted: false,
          stale: false,
          message,
          boards: emptyBoards("")
        };
      }
      function lockedBoard(message) {
        return boardFailure(
          "locked",
          message || "Sign in on this desk. A score posts only while that person is signed in."
        );
      }
      function unavailableBoard(message) {
        return boardFailure("unavailable", message || "Could not reach the shop board.");
      }
      function formatScore(score) {
        const n = Math.max(0, Math.floor(Number(score) || 0));
        return n.toLocaleString("en-US");
      }
      function formatLeaderboardDetail(board) {
        if (!board || !board.ok) {
          return board && board.message || "Could not reach the shop board.";
        }
        const lines = [];
        if (board.message) lines.push(board.message);
        if (board.name) lines.push(`Signed in as ${board.name}.`);
        else if (board.you) lines.push(`Signed in as ${board.you}.`);
        if (lines.length) lines.push("");
        for (const id of BOARD_IDS) {
          const column = board.boards[id];
          lines.push(column.label);
          const rows = column.rows.slice(0, 8);
          if (!rows.length) {
            lines.push("  No scores yet.");
          } else {
            rows.forEach((row, index) => {
              const you = row.person && row.person === board.you ? " (you)" : "";
              lines.push(`  ${index + 1}. ${row.name}${you} \u2014 ${formatScore(row.score)}`);
            });
          }
          lines.push("");
        }
        return lines.join("\n").trim();
      }
      function formatDeskBoardDetail(board, deskColumns) {
        const boards = {};
        let any = false;
        for (const id of BOARD_IDS) {
          const column = deskColumns && deskColumns[id] || { label: DEFAULT_LABELS[id] || id, rows: [] };
          boards[id] = { label: column.label, rows: Array.isArray(column.rows) ? column.rows : [] };
          if (boards[id].rows.length) any = true;
        }
        const intro = "The shop site does not have a shared pirate board yet. These are the scores on this computer.";
        if (!any) {
          return [intro, "", "No scores yet. Settings \u2192 Launch pirate game starts one."].join("\n");
        }
        return formatLeaderboardDetail({
          ok: true,
          you: board && board.you || "",
          name: board && board.name || "",
          message: intro,
          boards
        });
      }
      function boardNotPublished(board) {
        return Boolean(board && !board.ok && /not published/i.test(board.message || ""));
      }
      module.exports = {
        formatDeskBoardDetail,
        boardNotPublished,
        BOARD_IDS,
        DEFAULT_LABELS,
        MAX_SCORE,
        submitBody,
        normalizeBoard,
        emptyBoards,
        lockedBoard,
        unavailableBoard,
        formatScore,
        formatLeaderboardDetail
      };
    }
  });

  // ../../src/pirate-audio.js
  var require_pirate_audio = __commonJS({
    "../../src/pirate-audio.js"(exports, module) {
      "use strict";
      var BED = Object.freeze([
        [146.83, 0.36],
        [174.61, 0.2],
        [196, 0.2],
        [220, 0.36],
        [174.61, 0.2],
        [146.83, 0.36],
        [130.81, 0.2],
        [164.81, 0.36]
      ]);
      function createPirateAudio(options = {}) {
        const factory = options && typeof options.factory === "function" ? options.factory : null;
        let ctx = null;
        let master = null;
        let musicGain = null;
        let sfxGain = null;
        let bedOn = false;
        let muted = false;
        let timer = null;
        let nextNote = 0;
        let stepIndex = 0;
        const lastCue = /* @__PURE__ */ Object.create(null);
        function wire(c) {
          master = c.createGain();
          master.gain.value = muted ? 1e-4 : 0.18;
          master.connect(c.destination);
          const filter = c.createBiquadFilter();
          filter.type = "lowpass";
          filter.frequency.value = 880;
          musicGain = c.createGain();
          musicGain.gain.value = 0.4;
          musicGain.connect(filter);
          filter.connect(master);
          sfxGain = c.createGain();
          sfxGain.gain.value = 0.85;
          sfxGain.connect(master);
        }
        function context() {
          if (ctx) return ctx;
          if (factory) {
            ctx = factory();
            if (ctx) wire(ctx);
            return ctx;
          }
          const root = typeof window !== "undefined" ? window : null;
          const AC = root && (root.AudioContext || root.webkitAudioContext);
          if (!AC) return null;
          try {
            ctx = new AC();
            wire(ctx);
          } catch {
            ctx = null;
          }
          return ctx;
        }
        function resume() {
          const c = context();
          if (c && c.state === "suspended" && typeof c.resume === "function") {
            c.resume().catch(() => {
            });
          }
          return c;
        }
        function glide(param, value, t) {
          if (!param) return;
          const now = typeof param.value === "number" ? param.value : value;
          param.cancelScheduledValues(t);
          param.setValueAtTime(Math.max(1e-4, now), t);
          param.setTargetAtTime(Math.max(1e-4, value), t, 0.04);
        }
        function tone(freq, t, dur, type, gain, dest) {
          const osc = ctx.createOscillator();
          const g = ctx.createGain();
          osc.type = type;
          osc.frequency.setValueAtTime(freq, t);
          g.gain.setValueAtTime(1e-4, t);
          g.gain.exponentialRampToValueAtTime(Math.max(1e-4, gain), t + 0.02);
          g.gain.exponentialRampToValueAtTime(1e-4, t + Math.max(0.05, dur));
          osc.connect(g);
          g.connect(dest);
          osc.start(t);
          osc.stop(t + dur + 0.03);
        }
        function slide(from, to, t, dur, type, gain, dest) {
          const osc = ctx.createOscillator();
          const g = ctx.createGain();
          osc.type = type;
          osc.frequency.setValueAtTime(from, t);
          osc.frequency.exponentialRampToValueAtTime(Math.max(1, to), t + dur);
          g.gain.setValueAtTime(1e-4, t);
          g.gain.exponentialRampToValueAtTime(Math.max(1e-4, gain), t + 0.02);
          g.gain.exponentialRampToValueAtTime(1e-4, t + dur);
          osc.connect(g);
          g.connect(dest);
          osc.start(t);
          osc.stop(t + dur + 0.03);
        }
        function noise(t, dur, gain, dest, band) {
          const n = Math.max(1, Math.ceil(ctx.sampleRate * dur));
          const buf = ctx.createBuffer(1, n, ctx.sampleRate);
          const data = buf.getChannelData(0);
          for (let i = 0; i < n; i++) data[i] = Math.random() * 2 - 1;
          const src = ctx.createBufferSource();
          src.buffer = buf;
          const filter = ctx.createBiquadFilter();
          filter.type = "bandpass";
          filter.frequency.value = band;
          filter.Q.value = 0.65;
          const g = ctx.createGain();
          g.gain.setValueAtTime(Math.max(1e-4, gain), t);
          g.gain.exponentialRampToValueAtTime(1e-4, t + dur);
          src.connect(filter);
          filter.connect(g);
          g.connect(dest);
          src.start(t);
          src.stop(t + dur + 0.02);
        }
        function allow(name, gap) {
          const t = ctx.currentTime;
          const prev = lastCue[name] || 0;
          if (t - prev < gap) return false;
          lastCue[name] = t;
          return true;
        }
        function pumpBed() {
          if (!bedOn || muted) return;
          const c = resume();
          if (!c || !musicGain) return;
          if (nextNote < c.currentTime) nextNote = c.currentTime + 0.04;
          const horizon = c.currentTime + 0.7;
          while (nextNote < horizon) {
            const note = BED[stepIndex % BED.length];
            tone(note[0], nextNote, note[1] * 0.92, "triangle", 0.07, musicGain);
            if (stepIndex % 8 === 0) tone(73.42, nextNote, 1.15, "sine", 0.045, musicGain);
            nextNote += note[1];
            stepIndex += 1;
          }
        }
        function startBed() {
          const c = resume();
          if (!c) return;
          bedOn = true;
          if (musicGain) glide(musicGain.gain, 0.4, c.currentTime);
          if (nextNote < c.currentTime) nextNote = c.currentTime + 0.05;
          pumpBed();
          if (timer) clearInterval(timer);
          timer = setInterval(pumpBed, 250);
        }
        function stopBed() {
          bedOn = false;
          if (timer) {
            clearInterval(timer);
            timer = null;
          }
          if (ctx && musicGain) glide(musicGain.gain, 1e-4, ctx.currentTime);
        }
        function cue(name) {
          if (muted) return;
          const c = resume();
          if (!c || !sfxGain) return;
          const t = c.currentTime;
          if (name === "shot") {
            if (!allow("shot", 0.045)) return;
            noise(t, 0.11, 0.32, sfxGain, 170);
            tone(98, t, 0.09, "sine", 0.08, sfxGain);
          } else if (name === "enemy-shot") {
            if (!allow("enemy-shot", 0.08)) return;
            noise(t, 0.08, 0.14, sfxGain, 240);
          } else if (name === "hit") {
            if (!allow("hit", 0.04)) return;
            noise(t, 0.07, 0.22, sfxGain, 740);
            tone(320, t, 0.06, "square", 0.04, sfxGain);
          } else if (name === "player-hit") {
            if (!allow("player-hit", 0.07)) return;
            noise(t, 0.12, 0.28, sfxGain, 220);
            slide(180, 70, t, 0.16, "sine", 0.1, sfxGain);
          } else if (name === "sink") {
            if (!allow("sink", 0.08)) return;
            noise(t, 0.32, 0.3, sfxGain, 140);
            slide(220, 55, t, 0.34, "triangle", 0.1, sfxGain);
          } else if (name === "wreck") {
            if (!allow("wreck", 0.2)) return;
            noise(t, 0.55, 0.4, sfxGain, 90);
            slide(130, 40, t, 0.6, "sine", 0.16, sfxGain);
          } else if (name === "blast") {
            if (!allow("blast", 0.12)) return;
            noise(t, 0.28, 0.34, sfxGain, 110);
            tone(62, t, 0.22, "sine", 0.1, sfxGain);
          } else if (name === "upgrade") {
            tone(659.25, t, 0.12, "triangle", 0.08, sfxGain);
            tone(880, t + 0.09, 0.16, "triangle", 0.07, sfxGain);
          } else if (name === "prestige") {
            tone(293.66, t, 0.16, "triangle", 0.09, sfxGain);
            tone(369.99, t + 0.14, 0.16, "triangle", 0.08, sfxGain);
            tone(440, t + 0.28, 0.18, "triangle", 0.08, sfxGain);
            tone(587.33, t + 0.44, 0.32, "triangle", 0.09, sfxGain);
          } else if (name === "horn") {
            if (!allow("horn", 0.4)) return;
            slide(110, 164.81, t, 0.45, "sawtooth", 0.05, sfxGain);
            tone(82.41, t, 0.5, "sine", 0.06, sfxGain);
          }
        }
        function setMuted(value) {
          muted = !!value;
          const c = ctx;
          if (c && master) glide(master.gain, muted ? 1e-4 : 0.18, c.currentTime);
        }
        function dispose() {
          stopBed();
          const c = ctx;
          ctx = null;
          master = null;
          musicGain = null;
          sfxGain = null;
          if (c && typeof c.close === "function") c.close().catch(() => {
          });
        }
        return {
          startBed,
          stopBed,
          cue,
          setMuted,
          dispose,
          get muted() {
            return muted;
          }
        };
      }
      module.exports = { createPirateAudio };
    }
  });

  // ../../src/shell-chrome.js
  var require_shell_chrome = __commonJS({
    "../../src/shell-chrome.js"(exports, module) {
      "use strict";
      var {
        IDLE_INTERVAL_MS,
        MAX_SHIPS,
        SHIP_HP,
        BRAND_BLUE,
        pickShipStyle,
        shipsForIdleMs,
        growFleet,
        pickSailMotion,
        stepShipSail,
        applyCannonHit,
        stepShipSink,
        shipsCollide
      } = require_idle_fleet();
      var combat = require_idle_combat();
      var fxlib = require_idle_fx();
      var art = require_idle_art();
      var pirateBoard = require_pirate_board();
      var pirateAudio = require_pirate_audio();
      var ROOT_ID = "bf-tools-shell-root";
      var LAUNCH_FLEET = 3;
      var HUD_CLEAR_Y = 150;
      var OPENING_GRACE_S = 2.5;
      var MAX_CANVAS_PIXELS = 85e5;
      var HINT_AMBIENT = "Click to return to the shop";
      var HINT_PLAY = "W sails up \xB7 S down \xB7 A sails left \xB7 D right \xB7 Click to fire \xB7 Space nearest \xB7 Esc stands down";
      var KEY_MAP = Object.freeze({
        KeyA: "left",
        ArrowLeft: "left",
        KeyD: "right",
        ArrowRight: "right",
        KeyW: "up",
        ArrowUp: "up",
        KeyS: "down",
        ArrowDown: "down"
      });
      function mountShellChrome(options = {}) {
        const onError = typeof options.onError === "function" ? options.onError : null;
        const onStatus = typeof options.onStatus === "function" ? options.onStatus : null;
        const launchOnly = !!options.launchOnly;
        let idleEnabled = options.idleEnabled !== false;
        function reportIdleError(error) {
          try {
            if (onError) onError(error);
          } catch {
          }
        }
        function reportStatus(event, reason) {
          try {
            if (onStatus) onStatus({ event, reason: reason || "" });
          } catch {
          }
        }
        const revision = String(options.revision || "");
        const idleIntervalMs = options.idleIntervalMs ?? IDLE_INTERVAL_MS;
        const maxShips = options.maxShips ?? MAX_SHIPS;
        const now = options.now ?? Date.now;
        if (typeof document === "undefined") {
          return {
            launchGame() {
              return { ok: false, reason: "no-document" };
            },
            dispose() {
            },
            disabled: true,
            _test: {}
          };
        }
        let storage = options.storage;
        if (storage === void 0) {
          try {
            storage = window.localStorage;
          } catch {
            storage = null;
          }
        }
        const audio = pirateAudio.createPirateAudio();
        try {
          if (storage && storage.getItem("bf-tools-pirate-sound") === "off") audio.setMuted(true);
        } catch {
        }
        const existing = document.getElementById(ROOT_ID);
        if (existing) existing.remove();
        const host = document.createElement("div");
        host.id = ROOT_ID;
        host.setAttribute("data-bf-tools-shell", "1");
        Object.assign(host.style, {
          all: "initial",
          display: "block",
          position: "fixed",
          left: "0px",
          top: "0px",
          right: "auto",
          bottom: "auto",
          width: "100vw",
          height: "100vh",
          margin: "0",
          padding: "0",
          border: "0",
          overflow: "visible",
          zIndex: "2147483646",
          pointerEvents: "none",
          isolation: "isolate",
          contain: "layout style"
        });
        function ensureHostAttached() {
          const root = document.documentElement;
          if (!root) return false;
          if (host.parentNode !== root) root.appendChild(host);
          else if (root.lastElementChild !== host) root.appendChild(host);
          return true;
        }
        function pinHostToViewport() {
          const w = Math.max(1, window.innerWidth || document.documentElement.clientWidth || 1);
          const h = Math.max(1, window.innerHeight || document.documentElement.clientHeight || 1);
          host.style.left = "0px";
          host.style.top = "0px";
          host.style.width = `${w}px`;
          host.style.height = `${h}px`;
          return { w, h };
        }
        const shadow = host.attachShadow({ mode: "closed" });
        shadow.innerHTML = `
    <style>
      :host { all: initial; }
      * { box-sizing: border-box; }
      [hidden] { display: none !important; }
      .overlay {
        --ink: #0b0f14;
        --blue: ${BRAND_BLUE};
        --line: rgba(255, 255, 255, 0.14);
        position: fixed;
        inset: 0;
        z-index: 2147483645;
        pointer-events: auto;
        display: none;
        background:
          radial-gradient(ellipse 120% 60% at 50% 100%, rgba(8, 18, 36, 0.55), transparent 70%),
          linear-gradient(180deg, rgba(4, 8, 16, 0.15), rgba(4, 8, 16, 0.45));
        cursor: default;
        font-family: "IBM Plex Sans", "Segoe UI", system-ui, sans-serif;
        color: #eef3fa;
        user-select: none;
        -webkit-user-select: none;
      }
      .overlay.on {
        display: block;
        /* Own compositor layer: avoids Windows DWM tearing when the shop page
           underneath repaints through a translucent fullscreen overlay. */
        transform: translateZ(0);
        backface-visibility: hidden;
      }
      .overlay.play {
        background: #061018;
      }
      .overlay.play canvas.live { cursor: none; }
      canvas { width: 100%; height: 100%; display: block; }
      .hint {
        position: absolute;
        left: 50%;
        bottom: 14px;
        transform: translateX(-50%);
        margin: 0;
        max-width: min(720px, calc(100vw - 24px));
        padding: 8px 14px;
        border-radius: 999px;
        background: rgba(4, 10, 18, 0.88);
        border: 1px solid rgba(214, 236, 255, 0.28);
        color: #f4f8fc;
        font: 600 13px/1.35 "IBM Plex Sans", "Segoe UI", system-ui, sans-serif;
        letter-spacing: 0.01em;
        pointer-events: none;
        text-align: center;
      }
      .hud { position: absolute; inset: 0; pointer-events: none; }
      .panel {
        position: absolute;
        top: 14px;
        padding: 12px 14px 11px;
        background: rgba(5, 10, 16, 0.9);
        border: 1px solid rgba(214, 236, 255, 0.22);
        border-top: 3px solid var(--blue);
        border-radius: 4px;
        box-shadow: 0 8px 22px rgba(0, 0, 0, 0.28);
      }
      .panel.left { left: 14px; width: 240px; }
      .panel.mid { left: 50%; transform: translateX(-50%); text-align: center; min-width: 210px; }
      .cond {
        font-family: "Barlow Condensed", "Oswald", "Arial Narrow", system-ui, sans-serif;
        text-transform: uppercase;
        letter-spacing: 0.06em;
      }
      .ship-name { font-size: 18px; font-weight: 700; margin-bottom: 8px; color: #f7fbff; }
      .bar {
        position: relative;
        height: 14px;
        background: rgba(255, 255, 255, 0.14);
        border: 1px solid rgba(255, 255, 255, 0.2);
        border-radius: 2px;
        overflow: hidden;
      }
      .bar + .bar { margin-top: 6px; height: 7px; }
      .bar i { display: block; height: 100%; background: var(--blue); width: 0; transition: width 0.12s linear; }
      .bar.low i { background: #ff5a4a; }
      .bar.reload i { background: #e7f3ff; transition: none; }
      .bar-label { margin-top: 6px; font-size: 13px; font-weight: 700; color: #f4f8fc; letter-spacing: 0.04em; }
      .wave { font-size: 16px; letter-spacing: 0.12em; color: #d5e8ff; }
      .score { font-size: 36px; font-weight: 700; line-height: 1.02; color: #ffffff; }
      .combo { font-size: 15px; min-height: 18px; color: #f5c542; font-weight: 700; }
      .best { font-size: 11px; letter-spacing: 0.12em; color: rgba(235, 240, 248, 0.55); }
      .purse { font-size: 13px; color: #f5c542; font-weight: 700; letter-spacing: 0.08em; min-height: 16px; }
      .stand.yard-open { top: 58px; }
      .stand.mute { top: 102px; }
      .stand.mute.off { color: rgba(235, 240, 248, 0.45); }
      .yard {
        position: absolute;
        left: 16px;
        bottom: 56px;
        width: min(440px, calc(100vw - 32px));
        max-height: min(48vh, 380px);
        overflow: auto;
        padding: 12px 12px 14px;
        background: rgba(11, 15, 20, 0.92);
        border: 1px solid var(--line);
        border-top: 2px solid #f5c542;
        border-radius: 4px;
        pointer-events: auto;
        text-align: left;
      }
      .yard h3 {
        margin: 12px 0 6px;
        font-size: 12px;
        letter-spacing: 0.14em;
        color: rgba(235, 240, 248, 0.65);
      }
      .yard-head { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; }
      .yard-head b { font-size: 18px; }
      .yard-row { display: flex; flex-wrap: wrap; gap: 6px; }
      .chip {
        pointer-events: auto;
        padding: 8px 10px;
        min-height: 36px;
        border-radius: 4px;
        border: 1px solid var(--line);
        background: rgba(255, 255, 255, 0.05);
        font-size: 12px;
        font-weight: 700;
        letter-spacing: 0.03em;
        text-align: left;
      }
      .chip b { display: block; font-size: 13px; }
      .chip span {
        display: block;
        margin-top: 2px;
        font-size: 11px;
        font-weight: 500;
        letter-spacing: 0.02em;
        color: rgba(235, 240, 248, 0.72);
      }
      .chip:hover:not(:disabled), .chip:focus-visible { border-color: var(--blue); outline: none; }
      .chip.on { border-color: #f5c542; }
      .chip.on b { color: #f5c542; }
      .chip:disabled { opacity: 0.5; cursor: default; }
      .yard, .wreck {
        scrollbar-width: thin;
        scrollbar-color: rgba(235, 240, 248, 0.32) transparent;
      }
      .yard::-webkit-scrollbar, .wreck::-webkit-scrollbar { width: 8px; height: 8px; }
      .yard::-webkit-scrollbar-track, .wreck::-webkit-scrollbar-track { background: transparent; }
      .yard::-webkit-scrollbar-thumb, .wreck::-webkit-scrollbar-thumb {
        background: rgba(235, 240, 248, 0.32);
        border-radius: 4px;
      }
      /* The wreck screen owns the window: the helm readout would only peek out behind it. */
      .hud:has(.wreck:not([hidden])) .panel,
      .hud:has(.wreck:not([hidden])) .stand.yard-open { visibility: hidden; }
      .yard-note {
        margin: 10px 0 0;
        font-size: 12px;
        font-weight: 500;
        letter-spacing: 0;
        text-transform: none;
        color: rgba(235, 240, 248, 0.72);
      }
      .yard.in-wreck {
        position: static;
        left: auto;
        bottom: auto;
        width: auto;
        max-height: none;
        overflow: visible;
        margin-top: 18px;
        background: transparent;
        border: 0;
        border-top: 1px solid var(--line);
        border-radius: 0;
        padding: 14px 0 0;
      }
      .chip { flex: 1 1 148px; }
      button {
        pointer-events: auto;
        font: inherit;
        color: inherit;
        cursor: pointer;
      }
      .stand {
        position: absolute;
        top: 14px;
        right: 14px;
        padding: 10px 14px;
        background: rgba(5, 10, 16, 0.9);
        border: 1px solid rgba(214, 236, 255, 0.22);
        border-radius: 4px;
        font-size: 13px;
        font-weight: 700;
        letter-spacing: 0.08em;
        text-transform: uppercase;
        color: #f4f8fc;
      }
      .stand:hover, .stand:focus-visible { border-color: var(--blue); outline: none; }
      kbd {
        font: 600 11px/1 "IBM Plex Sans", system-ui, sans-serif;
        padding: 2px 5px;
        margin-left: 6px;
        border: 1px solid var(--line);
        border-radius: 3px;
        color: rgba(235, 240, 248, 0.7);
      }
      .banner {
        position: absolute;
        top: 24%;
        left: 0;
        right: 0;
        text-align: center;
        pointer-events: none;
        opacity: 0;
      }
      .banner b { display: block; font-size: 64px; line-height: 1; text-shadow: 0 2px 18px rgba(0,0,0,0.6); }
      .banner.boss b { color: #ffb15a; }
      .banner span { display: block; margin-top: 6px; font-size: 18px; color: rgba(235,240,248,0.8); letter-spacing: 0.14em; }
      .banner.show { animation: bannerIn 2.2s ease-out forwards; }
      @keyframes bannerIn {
        0% { opacity: 0; transform: translateY(10px) scale(0.96); }
        12% { opacity: 1; transform: none; }
        72% { opacity: 1; }
        100% { opacity: 0; transform: translateY(-6px); }
      }
      .cards {
        position: absolute;
        left: 50%;
        bottom: 64px;
        transform: translateX(-50%);
        display: flex;
        gap: 12px;
        pointer-events: none;
      }
      .card {
        pointer-events: auto;
        width: 190px;
        padding: 14px 14px 16px;
        text-align: left;
        background: rgba(11, 15, 20, 0.88);
        border: 1px solid var(--line);
        border-top: 2px solid var(--blue);
        border-radius: 4px;
        transition: transform 0.12s ease, border-color 0.12s ease;
      }
      .card:hover, .card:focus-visible { transform: translateY(-3px); border-color: var(--blue); outline: none; }
      .card b { display: block; font-size: 20px; margin-bottom: 4px; }
      .card span { font-size: 13px; color: rgba(235, 240, 248, 0.75); }
      .cards-title {
        position: absolute;
        left: 0; right: 0;
        bottom: 200px;
        text-align: center;
        font-size: 15px;
        letter-spacing: 0.18em;
        color: rgba(235,240,248,0.8);
        pointer-events: none;
      }
      .wreck {
        position: absolute;
        left: 50%;
        top: 18px;
        transform: translateX(-50%);
        min-width: min(860px, calc(100vw - 36px));
        max-width: calc(100vw - 36px);
        max-height: calc(100vh - 36px);
        overflow: auto;
        padding: 26px 30px 24px;
        text-align: center;
        background: #0b0f14;
        border: 1px solid var(--line);
        border-top: 3px solid var(--blue);
        border-radius: 4px;
        pointer-events: auto;
      }
      .wreck h2 { margin: 0 0 4px; font-size: 44px; line-height: 1; }
      .wreck .big { font-size: 38px; font-weight: 700; margin: 10px 0 2px; }
      .wreck .meta { font-size: 14px; color: rgba(235,240,248,0.7); margin-bottom: 4px; }
      .wreck .new { color: #f5c542; font-weight: 700; min-height: 20px; }
      .wreck .row { display: flex; gap: 10px; justify-content: center; margin-top: 18px; }
      .wreck-boards { margin-top: 12px; }
      .board-note {
        margin: 0 0 8px;
        font-size: 13px;
        color: rgba(235,240,248,0.8);
      }
      .board-grid {
        display: grid;
        grid-template-columns: repeat(4, minmax(0, 1fr));
        gap: 8px;
        text-align: left;
      }
      .board {
        padding: 8px 8px 10px;
        background: rgba(255,255,255,0.04);
        border: 1px solid var(--line);
        border-radius: 4px;
        min-height: 92px;
      }
      .board h3 {
        margin: 0 0 6px;
        font-size: 11px;
        letter-spacing: 0.12em;
        text-transform: uppercase;
        color: rgba(235,240,248,0.65);
      }
      .board ol { margin: 0; padding: 0; list-style: none; }
      .board li {
        font-size: 12px;
        line-height: 1.35;
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
      }
      .board li.you { color: #f5c542; font-weight: 700; }
      .board p { margin: 0; font-size: 12px; color: rgba(235,240,248,0.55); }
      .btn {
        padding: 10px 18px;
        border-radius: 4px;
        border: 1px solid var(--line);
        background: rgba(255,255,255,0.06);
        font-size: 14px;
        font-weight: 700;
        letter-spacing: 0.08em;
        text-transform: uppercase;
      }
      .btn.primary { background: var(--blue); border-color: var(--blue); }
      .btn:hover, .btn:focus-visible { filter: brightness(1.15); outline: none; }
      @media (max-width: 760px) {
        .panel.left { width: 170px; }
        .board-grid { grid-template-columns: 1fr 1fr; }
        .cards { flex-direction: column; bottom: 56px; }
        .card { width: 240px; }
        .cards-title { display: none; }
      }
      @media (prefers-reduced-motion: reduce) {
        .banner.show { animation-duration: 0.01s; }
      }
    </style>
    <div class="overlay" aria-hidden="true">
      <canvas></canvas>
      <div class="hud" hidden>
        <div class="panel left">
          <div class="ship-name cond"></div>
          <div class="bar hull"><i></i></div>
          <div class="bar reload"><i></i></div>
          <div class="bar-label hull-txt"></div>
        </div>
        <div class="panel mid cond">
          <div class="wave"></div>
          <div class="score"></div>
          <div class="combo"></div>
          <div class="best"></div>
          <div class="purse"></div>
        </div>
        <button class="stand cond" type="button">Stand down <kbd>Esc</kbd></button>
        <button class="stand yard-open cond" type="button">Yard</button>
        <button class="stand mute cond" type="button" aria-pressed="true">Sound on</button>
        <div class="banner cond"><b></b><span></span></div>
        <div class="cards-title cond" hidden>Pick a refit</div>
        <div class="cards cond" hidden></div>
        <div class="yard cond" hidden>
          <div class="yard-head"><b>Yard</b><span class="yard-purse"></span></div>
          <h3>REFITS THAT STAY</h3>
          <div class="yard-row yard-perms"></div>
          <h3>LOOKS</h3>
          <div class="yard-row yard-cos"></div>
          <p class="yard-note"></p>
        </div>
        <div class="wreck" hidden>
          <h2 class="cond">Sunk</h2>
          <div class="meta wreck-ship"></div>
          <div class="big cond wreck-score"></div>
          <div class="meta wreck-meta"></div>
          <div class="new cond wreck-new"></div>
          <div class="wreck-boards"></div>
          <div class="row">
            <button class="btn cond prestige" type="button" hidden>Commission a bigger ship</button>
            <button class="btn primary cond again" type="button">Sail again</button>
            <button class="btn cond sea" type="button">Back to the sea</button>
          </div>
        </div>
      </div>
      <p class="hint">${HINT_AMBIENT}</p>
    </div>
  `;
        const overlay = shadow.querySelector(".overlay");
        const canvas = shadow.querySelector("canvas");
        let ctx = null;
        function ensureCtx() {
          if (ctx) return true;
          try {
            ctx = canvas.getContext("2d", { alpha: true });
          } catch (error) {
            reportIdleError(error);
            ctx = null;
          }
          return !!ctx;
        }
        if (!ensureCtx()) {
          reportStatus("overlay-deferred", "canvas-2d-unavailable");
          reportIdleError(new Error("canvas-2d-unavailable at mount"));
        }
        const hint = shadow.querySelector(".hint");
        const hud = shadow.querySelector(".hud");
        const el = {
          name: shadow.querySelector(".ship-name"),
          hullBar: shadow.querySelector(".bar.hull"),
          hullFill: shadow.querySelector(".bar.hull i"),
          reloadFill: shadow.querySelector(".bar.reload i"),
          hullTxt: shadow.querySelector(".hull-txt"),
          wave: shadow.querySelector(".wave"),
          score: shadow.querySelector(".score"),
          combo: shadow.querySelector(".combo"),
          best: shadow.querySelector(".best"),
          purse: shadow.querySelector(".purse"),
          stand: shadow.querySelector(".stand"),
          yardOpen: shadow.querySelector(".yard-open"),
          mute: shadow.querySelector(".mute"),
          yard: shadow.querySelector(".yard"),
          yardPurse: shadow.querySelector(".yard-purse"),
          yardPerms: shadow.querySelector(".yard-perms"),
          yardCos: shadow.querySelector(".yard-cos"),
          yardNote: shadow.querySelector(".yard-note"),
          prestige: shadow.querySelector(".prestige"),
          banner: shadow.querySelector(".banner"),
          bannerTitle: shadow.querySelector(".banner b"),
          bannerSub: shadow.querySelector(".banner span"),
          cards: shadow.querySelector(".cards"),
          cardsTitle: shadow.querySelector(".cards-title"),
          wreck: shadow.querySelector(".wreck"),
          wreckShip: shadow.querySelector(".wreck-ship"),
          wreckScore: shadow.querySelector(".wreck-score"),
          wreckMeta: shadow.querySelector(".wreck-meta"),
          wreckNew: shadow.querySelector(".wreck-new"),
          wreckBoards: shadow.querySelector(".wreck-boards"),
          again: shadow.querySelector(".again"),
          sea: shadow.querySelector(".sea")
        };
        canvas.classList.add("live");
        let fleet = [];
        let balls = [];
        let splashes = [];
        let pickups = [];
        let hazards = [];
        let seaEvents = [];
        const fx = fxlib.createFx();
        let lastActivity = now();
        let appActive = !document.hidden;
        let raf = 0;
        let tickTimer = 0;
        let lastFrame = 0;
        let fireCooldown = 0;
        let disposed = false;
        let failed = false;
        let nextShipId = 1;
        let mode = "ambient";
        let run = null;
        let save = combat.readSave(storage);
        let lastPlayerStyle = null;
        let lastPlayerName = null;
        let hudKey = "";
        const keys = { left: false, right: false, up: false, down: false };
        const pointer = { x: 0, y: 0, inside: false, down: false };
        let hoverId = 0;
        function resize() {
          ensureHostAttached();
          const pinned = pinHostToViewport();
          if (!ensureCtx()) return;
          const w = pinned.w;
          const h = pinned.h;
          let dpr = Math.min(window.devicePixelRatio || 1, 2);
          const area = w * h;
          if (area * dpr * dpr > MAX_CANVAS_PIXELS) dpr = Math.max(1, Math.sqrt(MAX_CANVAS_PIXELS / area));
          canvas.width = Math.max(1, Math.floor(w * dpr));
          canvas.height = Math.max(1, Math.floor(h * dpr));
          canvas.style.width = `${w}px`;
          canvas.style.height = `${h}px`;
          ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        }
        function refreshLayout() {
          ensureHostAttached();
          pinHostToViewport();
          resize();
          try {
            void host.offsetWidth;
            void canvas.offsetWidth;
          } catch {
          }
        }
        function idleRunning() {
          if (failed) return false;
          if (overlay.classList.contains("on")) return true;
          return appActive;
        }
        function failIdle(error) {
          if (failed) return;
          failed = true;
          const message = error && error.message ? error.message : String(error || "unknown");
          reportStatus("overlay-aborted", `draw-failed:${message}`.slice(0, 200));
          reportIdleError(error);
          try {
            stopLoop();
            fleet = [];
            balls = [];
            splashes = [];
            pickups = [];
            mode = "ambient";
            run = null;
            overlay.classList.remove("on", "play");
            overlay.setAttribute("aria-hidden", "true");
            hud.hidden = true;
            ctx = null;
          } catch {
          }
        }
        function resetIdle(dismiss) {
          lastActivity = now();
          if (dismiss && (fleet.length || overlay.classList.contains("on"))) {
            hoverId = 0;
            leavePlayState();
            fleet = [];
            balls = [];
            splashes = [];
            pickups = [];
            hazards = [];
            seaEvents = [];
            fxlib.clearFx(fx);
            overlay.classList.remove("on");
            overlay.setAttribute("aria-hidden", "true");
            stopLoop();
            reportStatus("overlay-dismissed", launchOnly ? "launch-only" : "idle");
          }
        }
        function waterBounds() {
          return combat.seaBounds(window.innerWidth, window.innerHeight);
        }
        function baseShip(style) {
          const motion = pickSailMotion();
          return {
            id: nextShipId++,
            style,
            role: "ambient",
            type: null,
            name: combat.pickShipName(),
            flag: combat.pickFlagKind(),
            gilded: false,
            x: 0,
            y: 0,
            facing: motion.facing,
            vx: motion.vx,
            vy: motion.vy || 0,
            aimVx: motion.aimVx,
            aimVy: motion.aimVy || 0,
            speed: motion.speed,
            turnTimer: motion.turnTimer,
            bob: Math.random() * Math.PI * 2,
            bobSpeed: 1.1 + Math.random() * 0.8,
            list: 0,
            hpTilt: 0,
            hp: SHIP_HP,
            maxHp: 0,
            sinking: 0,
            scale: 0.85 + Math.random() * 0.25,
            ramCool: 0,
            hit: 0,
            retire: 0,
            wakeT: 0,
            reloadT: 0,
            phase: Math.random() * 6,
            entering: false,
            enterDir: 1
          };
        }
        function placeShip(style, index) {
          const bounds = waterBounds();
          const col = index % 4;
          const row = Math.floor(index / 4);
          const x = bounds.minX + (bounds.maxX - bounds.minX) * (0.12 + col * 0.22);
          const ySpan = Math.max(1, bounds.maxY - bounds.minY);
          const y = bounds.minY + ySpan * (0.16 + row * 0.2) + index * 17 % 36;
          const ship = baseShip(style);
          ship.x = Math.min(bounds.maxX, Math.max(bounds.minX, x + (index % 2 ? 18 : -12)));
          ship.y = Math.min(bounds.maxY, Math.max(bounds.minY, y));
          return ship;
        }
        function showOverlay() {
          if (!fleet.length) return false;
          if (!ensureCtx()) {
            reportStatus("overlay-aborted", "canvas-2d-unavailable");
            return false;
          }
          ensureHostAttached();
          pinHostToViewport();
          if (!overlay.classList.contains("on")) {
            overlay.classList.add("on");
            overlay.setAttribute("aria-hidden", "false");
            appActive = true;
            resize();
            startLoop();
            reportStatus("overlay-shown", mode);
          } else if (!raf) {
            startLoop();
          }
          return overlay.classList.contains("on");
        }
        function syncFleet() {
          if (!idleEnabled) return;
          if (!appActive && !overlay.classList.contains("on")) return;
          if (mode !== "ambient") return;
          const idleMs = now() - lastActivity;
          const target = shipsForIdleMs(idleMs, {
            intervalMs: idleIntervalMs,
            maxShips: effectiveMaxShips()
          });
          if (target <= fleet.length) return;
          if (failed) {
            ctx = null;
            if (!ensureCtx()) {
              reportStatus("idle-spawn-aborted", "canvas-2d-unavailable");
              return;
            }
            failed = false;
            reportStatus("idle-recovered", "cleared-failed-latch");
          } else if (!ensureCtx()) {
            reportStatus("idle-spawn-aborted", "canvas-2d-unavailable");
            return;
          }
          const before = fleet.length;
          const grown = growFleet(
            fleet.map((s) => ({ style: s.style })),
            target
          );
          for (let i = before; i < grown.length; i++) {
            fleet.push(placeShip(grown[i].style, i));
          }
          if (!showOverlay()) {
            fleet = fleet.slice(0, before);
            reportStatus("idle-spawn-aborted", "overlay-not-shown");
          } else if (before === 0) {
            reportStatus("idle-spawn", `ships=${fleet.length}`);
          }
        }
        function stopLoop() {
          if (raf) {
            cancelAnimationFrame(raf);
            raf = 0;
          }
          lastFrame = 0;
        }
        let memPressure = "ok";
        function ambientFrameMs() {
          if (memPressure === "hard") return 1e3 / 8;
          if (memPressure === "soft") return 1e3 / 15;
          return 1e3 / 30;
        }
        function playFrameMs() {
          if (memPressure === "hard") return 1e3 / 24;
          if (memPressure === "soft") return 1e3 / 30;
          return 0;
        }
        function effectiveMaxShips() {
          if (memPressure === "hard") return Math.min(maxShips, 2);
          if (memPressure === "soft") return Math.min(maxShips, 4);
          return maxShips;
        }
        function setMemPressure(level) {
          const raw = String(level || "ok").toLowerCase();
          const next = raw === "hard" ? "hard" : raw === "soft" || raw === "warn" ? "soft" : "ok";
          if (next === memPressure) return memPressure;
          memPressure = next;
          reportStatus("mem-pressure", memPressure);
          if (mode === "ambient" && fleet.length > effectiveMaxShips()) {
            fleet = fleet.slice(0, effectiveMaxShips());
          }
          return memPressure;
        }
        function startLoop() {
          if (raf || disposed || !fleet.length || failed) return;
          if (!ensureCtx()) return;
          if (!idleRunning()) return;
          lastFrame = 0;
          const frame = (ts) => {
            raf = 0;
            if (disposed || !fleet.length || failed) return;
            if (!idleRunning()) return;
            if (!ensureCtx()) {
              failIdle(new Error("canvas-2d-lost"));
              return;
            }
            const t = typeof ts === "number" ? ts : now();
            const budget = mode === "ambient" ? ambientFrameMs() : playFrameMs();
            if (budget && lastFrame && t - lastFrame < budget) {
              raf = requestAnimationFrame(frame);
              return;
            }
            const dt = Math.min(0.05, lastFrame ? (t - lastFrame) / 1e3 : 0.016);
            lastFrame = t;
            try {
              step(dt);
              draw();
            } catch (error) {
              failIdle(error);
              return;
            }
            raf = requestAnimationFrame(frame);
          };
          raf = requestAnimationFrame(frame);
        }
        function player() {
          return fleet.find((s) => s.role === "player") || null;
        }
        function liveEnemies() {
          return fleet.filter((s) => s.role === "enemy" && !(s.sinking > 0));
        }
        function inPlay() {
          return mode === "play" && run;
        }
        function sinkBurst(ship) {
          const cx = ship.x;
          const cy = ship.y - 8;
          const heavy = ship.boss ? 1.7 : 1;
          fxlib.splinters(fx, cx, cy, ship.boss ? 36 : 22, Math.random, 1.1 * heavy);
          fxlib.spray(fx, cx, ship.y + 12, ship.boss ? 22 : 14, Math.random, 1.2);
          fxlib.smoke(fx, cx, cy - 10, ship.boss ? 12 : 6, Math.random, "#8b95a3");
          fxlib.bubbles(fx, cx, ship.y + 14, ship.boss ? 16 : 10);
          if (ship.boss) fxlib.sparks(fx, cx, cy, 18, Math.random, "#f5c542");
          splashes.push({ x: cx, y: ship.y + 14, t: 0, style: ship.style, big: true });
        }
        function damageShip(ship, dmg, by) {
          if (ship.sinking > 0) return false;
          if (ship.exploded && by !== "blast") return false;
          const dealt = combat.mitigateDamage(ship, dmg);
          if (dealt <= 0) {
            if (inPlay()) fxlib.floatText(fx, ship.x, ship.y - 60, "Phased", "#c9d4e4", 14);
            return false;
          }
          const result = applyCannonHit(ship, dealt);
          ship.hit = 0.14;
          fxlib.splinters(fx, ship.x, ship.y - 14, result.sunk ? 8 : 5, Math.random, 0.8);
          fxlib.sparks(fx, ship.x, ship.y - 14, 5);
          if (inPlay()) {
            fxlib.addShake(fx, ship.role === "player" ? 5 : 1.6);
            if (ship.role === "player") run.flash = 0.35;
            if (result.sunk) audio.cue(ship.role === "player" ? "wreck" : "sink");
            else audio.cue(ship.role === "player" ? "player-hit" : "hit");
          }
          if (result.sunk) {
            sinkBurst(ship);
            onSunk(ship, by);
          }
          return result.sunk;
        }
        function onSunk(ship, by) {
          if (!inPlay()) return;
          if (ship.role === "player") {
            audio.stopBed();
            run.phase = "wrecked";
            run.wreckT = 1.5;
            balls = balls.filter((b) => b.side !== "enemy");
            fxlib.addShake(fx, 9);
            for (const s of fleet) if (s.role === "enemy") toAmbient(s);
            return;
          }
          if (ship.role !== "enemy") return;
          run.combo = run.comboT > 0 ? run.combo + 1 : 1;
          run.comboT = combat.COMBO_WINDOW_S;
          const pts = combat.scoreForSink(ship.type, { gilded: ship.gilded, combo: run.combo });
          run.score += pts;
          run.sunk += 1;
          grantDoubloons(combat.doubloonsForSink(ship.type, { gilded: ship.gilded, combo: run.combo }), ship.x, ship.y - 96);
          fxlib.floatText(fx, ship.x, ship.y - 70, `+${pts}`, ship.gilded ? "#f5c542" : "#ffffff", 20);
          if (run.combo > 1) {
            fxlib.floatText(fx, ship.x, ship.y - 48, `x${combat.comboMultiplier(run.combo)} combo`, "#f5c542", 14);
          }
          fxlib.addShake(fx, ship.boss ? 10 : 4);
          if (ship.boss) showBanner("Boss sunk", combat.ENEMY_TYPES[ship.type]?.label || "The flagship goes down", true);
          if (ship.boss || ship.gilded || ship.prize || ship.type === "galleon") {
            pickups.push({ x: ship.x, y: ship.y, kind: "chest", life: 14 });
            fxlib.coins(fx, ship.x, ship.y - 20, ship.boss ? 18 : 10);
          } else if (Math.random() < 0.32) {
            pickups.push({ x: ship.x, y: ship.y, kind: "barrel", life: 14 });
          }
          void by;
        }
        function toAmbient(ship) {
          ship.role = "ambient";
          ship.type = null;
          ship.boss = false;
          ship.enraged = false;
          ship.moveSpeed = 0;
          ship.fireDamage = 0;
          ship.maxHp = 0;
          ship.hp = SHIP_HP;
          ship.gilded = false;
          ship.phase = false;
          ship.blast = 0;
          ship.prize = false;
          ship.cosmetics = null;
          ship.heading = void 0;
          ship.entering = false;
          ship.retire = 0;
          const motion = pickSailMotion();
          ship.speed = motion.speed;
          ship.facing = ship.facing || motion.facing;
          ship.vx = ship.facing * ship.speed;
          ship.vy = 0;
          ship.aimVx = ship.vx;
          ship.aimVy = 0;
          ship.turnTimer = motion.turnTimer;
          ship.scale = 0.85 + Math.random() * 0.25;
        }
        function makeEnemy(ship, typeId) {
          const type = combat.ENEMY_TYPES[typeId] || combat.ENEMY_TYPES.sloop;
          const scaled = combat.scaleEnemy(typeId, run ? run.wave : 1);
          ship.role = "enemy";
          ship.type = typeId;
          ship.boss = !!type.boss;
          ship.enraged = false;
          ship.gilded = !ship.boss && !type.prize && Math.random() < combat.GILDED_CHANCE;
          ship.phase = !!type.phase;
          ship.blast = type.blast || 0;
          ship.prize = !!type.prize;
          ship.behavior = type.behavior || "";
          ship.heading = ship.facing < 0 ? Math.PI / 2 : -Math.PI / 2;
          ship.maxHp = scaled.hp + (ship.gilded ? 2 : 0);
          ship.hp = ship.maxHp;
          ship.scale = type.scale * (ship.boss ? 1 : 0.94 + Math.random() * 0.12);
          ship.moveSpeed = scaled.speed;
          ship.fireDamage = scaled.damage;
          ship.reloadT = 0.7 + Math.random() * type.reload;
          ship.vx = 0;
          ship.vy = 0;
          ship.sinking = 0;
          ship.list = 0;
          ship.retire = 0;
          return ship;
        }
        function spawnEnemy(typeId) {
          const bounds = waterBounds();
          const ship = baseShip(pickShipStyle());
          const type = combat.ENEMY_TYPES[typeId];
          const side = Math.random() < 0.5 ? -1 : 1;
          const p = player();
          ship.x = side < 0 ? bounds.minX - 120 : bounds.maxX + 120;
          if (type && type.boss && p) {
            ship.y = Math.min(bounds.maxY, Math.max(bounds.minY, p.y + (Math.random() - 0.5) * 140));
          } else {
            ship.y = bounds.minY + Math.random() * Math.max(1, bounds.maxY - bounds.minY);
          }
          makeEnemy(ship, typeId);
          ship.entering = true;
          ship.enterDir = -side;
          ship.facing = -side;
          fleet.push(ship);
          return ship;
        }
        function beginWave() {
          run.queue = combat.planWave(run.wave);
          run.bossKind = combat.bossForWave(run.wave);
          run.bossSpawned = !run.bossKind;
          run.bossArm = 0;
          run.spawnT = 0.4;
          run.hazardT = combat.hazardInterval(run.wave) * 0.4;
          run.eventT = combat.eventInterval(run.wave) * 0.45;
          run.opening = combat.bossOpening(run.bossKind);
          run.phase = "fight";
          if (run.bossKind) {
            audio.cue("horn");
            const label = combat.ENEMY_TYPES[run.bossKind].label;
            showBanner(label, `Boss wave ${run.wave}`, true);
          } else {
            showBanner(`Wave ${run.wave}`, run.wave === 1 ? "The sea fills with sails" : "More hulls on the horizon");
          }
        }
        function startRun(flagship) {
          mode = "play";
          balls = [];
          pickups = [];
          lastPlayerStyle = flagship.style;
          lastPlayerName = flagship.name;
          const stats = combat.createPlayerStats(save);
          const hull = combat.hullByTier(save.hull);
          run = {
            wave: 1,
            score: 0,
            sunk: 0,
            combo: 0,
            comboT: 0,
            stats,
            reload: 0,
            phase: "fight",
            queue: [],
            spawnT: 0.6,
            upgrades: [],
            wreckT: 0,
            flash: 0,
            recorded: false,
            newBest: false,
            shipName: flagship.name,
            bossKind: null,
            bossSpawned: true,
            bossArm: 0,
            hazardT: 7.5,
            eventT: 6.5,
            opening: null,
            slow: 1,
            grappled: false,
            spent: false,
            loot: 0
          };
          flagship.role = "player";
          flagship.type = "flagship";
          flagship.boss = false;
          flagship.maxHp = stats.maxHp;
          flagship.hp = stats.maxHp;
          flagship.scale = hull.scale;
          flagship.heading = 0;
          flagship.cosmetics = { ...save.cosmetics };
          flagship.phase = false;
          flagship.vx = 0;
          flagship.vy = 0;
          flagship.sinking = 0;
          flagship.list = 0;
          const others = fleet.filter((s) => s !== flagship && !(s.sinking > 0)).sort((a, b) => Math.hypot(a.x - flagship.x, a.y - flagship.y) - Math.hypot(b.x - flagship.x, b.y - flagship.y));
          const plan = combat.planWave(1);
          const room = Math.max(0, combat.maxAliveForWave(1) - 1);
          const keep = others.slice(0, Math.min(plan.length, room));
          keep.forEach((s, i) => {
            makeEnemy(s, plan[i]);
            s.reloadT += OPENING_GRACE_S;
          });
          for (const s of others.slice(keep.length)) s.retire = 1;
          run.queue = plan.slice(keep.length);
          hazards = [];
          seaEvents = [];
          overlay.classList.add("play");
          hud.hidden = false;
          hint.textContent = HINT_PLAY;
          el.cards.hidden = true;
          el.cardsTitle.hidden = true;
          el.wreck.hidden = true;
          parkYard();
          hudKey = "";
          showBanner("Wave 1", "The sea fills with sails");
          updateHud(true);
          audio.startBed();
          paintSound();
        }
        function launchGame() {
          reportStatus("launch-requested", mode);
          if (disposed) {
            reportStatus("launch-aborted", "disposed");
            return { ok: false, reason: "disposed" };
          }
          if (failed) {
            ctx = null;
            if (!ensureCtx()) {
              reportStatus("launch-aborted", "canvas-2d-unavailable");
              return { ok: false, reason: "canvas-2d-unavailable" };
            }
            failed = false;
            reportStatus("launch-recovered", "cleared-failed-latch");
          }
          if (!ensureCtx()) {
            reportStatus("launch-aborted", "canvas-2d-unavailable");
            return { ok: false, reason: "canvas-2d-unavailable" };
          }
          appActive = true;
          if (mode === "play") {
            if (!overlay.classList.contains("on")) showOverlay();
            else if (!raf) startLoop();
            refreshLayout();
            return { ok: true, reason: "already-playing" };
          }
          const live = () => fleet.filter((s) => !(s.sinking > 0) && !(s.retire > 0));
          const freshFleet = live().length === 0;
          const wanted = Math.min(maxShips, LAUNCH_FLEET);
          if (live().length < wanted) {
            const grown = growFleet(
              fleet.map((s) => ({ style: s.style })),
              fleet.length + (wanted - live().length)
            );
            for (let i = fleet.length; i < grown.length; i++) {
              fleet.push(placeShip(grown[i].style, i));
            }
          }
          if (!live().length) fleet.push(placeShip(pickShipStyle(), fleet.length));
          lastActivity = now();
          if (!showOverlay()) {
            reportStatus("launch-aborted", "overlay-not-shown");
            return { ok: false, reason: "overlay-not-shown" };
          }
          const flagship = launchFlagship(live(), freshFleet);
          if (!flagship) {
            reportStatus("launch-aborted", "no-flagship");
            return { ok: false, reason: "no-flagship" };
          }
          takeCommand(flagship);
          if (mode !== "play") {
            reportStatus("launch-aborted", "take-command-failed");
            return { ok: false, reason: "take-command-failed" };
          }
          if (!raf) startLoop();
          refreshLayout();
          return { ok: true, reason: "started" };
        }
        function launchFlagship(candidates, freshFleet) {
          const bounds = waterBounds();
          const cx = (bounds.minX + bounds.maxX) / 2;
          const cy = (bounds.minY + bounds.maxY) / 2;
          let best = null;
          let bestDist = Infinity;
          for (const ship of candidates) {
            const dist = Math.hypot(ship.x - cx, ship.y - cy);
            if (dist < bestDist) {
              best = ship;
              bestDist = dist;
            }
          }
          if (!best) return null;
          if (freshFleet) {
            best.x = cx;
            best.y = cy;
          } else {
            best.y = Math.min(bounds.maxY, Math.max(best.y, bounds.minY + HUD_CLEAR_Y));
          }
          return best;
        }
        function isOverlayVisible() {
          try {
            if (!overlay.classList.contains("on")) return false;
            if (!ctx) return false;
            if (!document.documentElement || !document.documentElement.contains(host)) return false;
            void host.offsetWidth;
            void canvas.offsetWidth;
            const hostRect = host.getBoundingClientRect();
            if (hostRect.width < 32 || hostRect.height < 32) return false;
            const canvasRect = canvas.getBoundingClientRect();
            if (canvasRect.width < 32 || canvasRect.height < 32) return false;
            const styleW = parseFloat(canvas.style.width) || 0;
            const styleH = parseFloat(canvas.style.height) || 0;
            if (styleW >= 64 && canvasRect.width < styleW * 0.25) return false;
            if (styleH >= 64 && canvasRect.height < styleH * 0.25) return false;
            return true;
          } catch {
            return false;
          }
        }
        function takeCommand(ship) {
          if (!ship || ship.sinking > 0 || mode !== "ambient") return;
          hoverId = 0;
          startRun(ship);
        }
        function sailAgain() {
          if (mode !== "play" || !run || run.phase !== "wrecked") return;
          finishRun();
          const bounds = waterBounds();
          const ship = baseShip(lastPlayerStyle || pickShipStyle());
          if (lastPlayerName) ship.name = lastPlayerName;
          ship.x = (bounds.minX + bounds.maxX) / 2;
          ship.y = (bounds.minY + bounds.maxY) / 2;
          fleet.push(ship);
          startRun(ship);
        }
        function finishRun() {
          if (!run || run.recorded) return;
          run.recorded = true;
          if (run.spent) return;
          const snapshot = { score: run.score | 0, wave: run.wave | 0, sunk: run.sunk | 0 };
          if (snapshot.score > 0 || snapshot.sunk > 0) {
            const res = combat.recordRun(save, snapshot);
            save = res.save;
            run.newBest = res.newBest;
            combat.writeSave(storage, save);
          }
          if (snapshot.score <= 0) return;
          const posting = requestShopBoard(snapshot);
          run.boardPromise = posting;
          posting.then((board) => {
            if (!board || !board.you || snapshot.score <= 0) return;
            save = combat.recordDeskScore(
              save,
              {
                person: board.you,
                name: board.name || board.you,
                score: snapshot.score,
                wave: snapshot.wave,
                sunk: snapshot.sunk,
                revision
              },
              new Date(now())
            );
            combat.writeSave(storage, save);
          });
        }
        function grantDoubloons(amount, x, y) {
          const n = Math.max(0, amount | 0);
          if (!n || !inPlay()) return;
          save = combat.bankDoubloons(save, n);
          run.loot = (run.loot || 0) + n;
          combat.writeSave(storage, save);
          if (x != null) {
            fxlib.coins(fx, x, (y || 0) + 16, Math.min(12, 4 + Math.ceil(n / 3)));
            fxlib.floatText(fx, x, y, `+${n} doubloons`, "#f5c542", 15);
          }
          paintPurse();
        }
        function pushEvent(kind) {
          if (!kind || !run) return;
          const bounds = waterBounds();
          const ev = combat.createEvent(kind, bounds, Math.random, run.wave);
          const p = player();
          if (p && kind !== "squall" && kind !== "boarding" && kind !== "barrage") {
            if (Math.hypot((ev.x || 0) - p.x, (ev.y || 0) - p.y) < 150) {
              ev.x = Math.min(bounds.maxX, Math.max(bounds.minX, p.x + (p.x < (bounds.minX + bounds.maxX) / 2 ? -180 : 180)));
            }
          }
          seaEvents.push(ev);
          const label = combat.EVENT_LABELS[kind] || kind;
          fxlib.floatText(fx, ev.x || (p ? p.x : bounds.minX + 40), (ev.y || (p ? p.y : bounds.minY + 40)) - 30, label, "#9fd0ff", 16);
          if (kind === "squall") fxlib.gust(fx, ev.x || 0, ev.y || 0, (ev.vx || 1) * 80, (ev.vy || 0) * 40);
        }
        function wakeTint(ship) {
          const wake = ship && ship.cosmetics && ship.cosmetics.wake;
          if (wake === "gold" || wake === "blue") return wake;
          return "";
        }
        function requestShopBoard(snapshot) {
          if (typeof options.submitPirateScore !== "function") {
            return Promise.resolve(
              pirateBoard.lockedBoard(
                "Sign in on this desk. A score posts only while that person is signed in."
              )
            );
          }
          return Promise.resolve().then(() => options.submitPirateScore(snapshot)).then((result) => result || pirateBoard.unavailableBoard("Could not reach the shop board.")).catch(() => pirateBoard.unavailableBoard("Could not reach the shop board. This run was not posted."));
        }
        function appendBoardGrid(host2, columns, you) {
          const grid = document.createElement("div");
          grid.className = "board-grid";
          for (const id of pirateBoard.BOARD_IDS) {
            const column = columns[id];
            const card = document.createElement("section");
            card.className = "board";
            const title = document.createElement("h3");
            title.textContent = column.label;
            card.appendChild(title);
            const rows = column.rows.slice(0, 5);
            if (!rows.length) {
              const empty = document.createElement("p");
              empty.textContent = "No scores yet";
              card.appendChild(empty);
            } else {
              const list = document.createElement("ol");
              for (const row of rows) {
                const li = document.createElement("li");
                if (row.person && row.person === you) li.className = "you";
                li.textContent = `${row.name}  ${pirateBoard.formatScore(row.score)}`;
                list.appendChild(li);
              }
              card.appendChild(list);
            }
            grid.appendChild(card);
          }
          host2.appendChild(grid);
        }
        function deskPreviewSave(you, name) {
          if (!you || !run || run.spent || !(run.score > 0)) return save;
          return combat.recordDeskScore(
            save,
            {
              person: you,
              name: name || you,
              score: run.score,
              wave: run.wave,
              sunk: run.sunk,
              revision
            },
            new Date(now())
          );
        }
        function paintShopBoards(board) {
          const host2 = el.wreckBoards;
          host2.replaceChildren();
          if (board && board.message) {
            const note = document.createElement("p");
            note.className = "board-note";
            note.textContent = board.message;
            host2.appendChild(note);
          }
          const unpublished = !!(board && !board.ok && /not published/i.test(board.message || ""));
          if (unpublished) {
            const columns = combat.deskBoards(deskPreviewSave(board.you, board.name), {
              now: new Date(now()),
              revision
            });
            appendBoardGrid(host2, columns, board.you || "");
            return;
          }
          if (!board || !board.ok) return;
          appendBoardGrid(host2, board.boards, board.you);
        }
        function leavePlayState() {
          audio.stopBed();
          if (mode === "play") finishRun();
          mode = "ambient";
          run = null;
          hazards = [];
          seaEvents = [];
          pointer.down = false;
          keys.left = keys.right = keys.up = keys.down = false;
          overlay.classList.remove("play");
          hud.hidden = true;
          el.cards.hidden = true;
          el.cardsTitle.hidden = true;
          el.wreck.hidden = true;
          parkYard();
          hint.textContent = HINT_AMBIENT;
        }
        function standDown() {
          if (mode !== "play") return;
          if (launchOnly || !idleEnabled) {
            resetIdle(true);
            return;
          }
          leavePlayState();
          balls = [];
          pickups = [];
          for (const s of fleet) {
            if (s.role !== "ambient") toAmbient(s);
            s.retire = 0;
          }
          const minShips = Math.min(maxShips, 2);
          while (fleet.filter((s) => !(s.sinking > 0)).length < minShips) {
            fleet.push(placeShip(pickShipStyle(), fleet.length));
          }
          lastActivity = now() - idleIntervalMs * Math.min(maxShips, Math.max(1, fleet.length));
        }
        function setIdleEnabled(next) {
          const enabled = !!next;
          if (idleEnabled === enabled) return idleEnabled;
          idleEnabled = enabled;
          reportStatus("idle-pref", enabled ? "on" : "off");
          if (!enabled) {
            if (mode === "ambient" && (fleet.length || overlay.classList.contains("on"))) {
              resetIdle(true);
            }
          } else {
            lastActivity = now();
          }
          return idleEnabled;
        }
        function showBanner(title, sub, boss) {
          el.bannerTitle.textContent = title;
          el.bannerSub.textContent = sub || "";
          el.banner.classList.toggle("boss", !!boss);
          el.banner.classList.remove("show");
          void el.banner.offsetWidth;
          el.banner.classList.add("show");
        }
        function waveCleared() {
          run.phase = "intermission";
          hazards = [];
          seaEvents = [];
          const bonus = combat.waveClearBonus(run.wave);
          run.score += bonus;
          const p = player();
          if (p) grantDoubloons(combat.waveDoubloons(run.wave), p.x, p.y - 100);
          if (p) {
            p.hp = Math.min(p.maxHp, p.hp + 1);
            fxlib.floatText(fx, p.x, p.y - 80, `Wave clear +${bonus}`, "#ffffff", 20);
          }
          run.upgrades = combat.rollUpgrades(run.stats);
          showBanner(`Wave ${run.wave} cleared`, "Pick a refit");
          el.cards.textContent = "";
          run.upgrades.forEach((u, i) => {
            const b = document.createElement("button");
            b.type = "button";
            b.className = "card";
            b.dataset.id = u.id;
            const kbd = document.createElement("kbd");
            kbd.textContent = String(i + 1);
            const title = document.createElement("b");
            title.textContent = u.title;
            title.appendChild(kbd);
            const blurb = document.createElement("span");
            blurb.textContent = u.blurb;
            b.append(title, blurb);
            b.addEventListener("click", (e) => {
              e.stopPropagation();
              pickUpgrade(u.id);
            });
            el.cards.appendChild(b);
          });
          el.cards.hidden = false;
          el.cardsTitle.hidden = false;
        }
        function pickUpgrade(id) {
          if (!inPlay() || run.phase !== "intermission") return;
          const res = combat.applyUpgrade(run.stats, id);
          run.stats = res.stats;
          const p = player();
          if (p) {
            p.maxHp = run.stats.maxHp;
            p.hp = Math.min(p.maxHp, p.hp + res.heal);
            fxlib.floatText(fx, p.x, p.y - 80, combat.UPGRADES.find((u) => u.id === id).title, BRAND_BLUE, 16);
          }
          el.cards.hidden = true;
          el.cardsTitle.hidden = true;
          audio.cue("upgrade");
          run.wave += 1;
          beginWave();
        }
        function launch(from, x1, y1, dur, side, damage, extra = {}) {
          const x0 = from.x + (extra.muzzleSide ?? from.facing) * 34 * from.scale;
          const y0 = from.y - 12;
          balls.push({
            x: x0,
            y: y0,
            px: x0,
            py: y0,
            x0,
            y0,
            x1,
            y1,
            t: 0,
            dur,
            from: from.id,
            to: 0,
            hit: false,
            style: from.style,
            side,
            damage
          });
          fxlib.smoke(fx, x0, y0, 3, Math.random, "#dfe5ee");
          fxlib.sparks(fx, x0, y0, 4, Math.random, "#ffd27a");
        }
        function playerFire(px, py) {
          const p = player();
          if (!p || !inPlay() || run.reload > 0 || p.sinking > 0) return;
          if (run.phase !== "fight" && run.phase !== "intermission") return;
          const from = { x: p.x, y: p.y - 16 };
          let aim = combat.resolvePlayerAim(from, { x: px, y: py }, liveEnemies());
          if (aim.target && combat.fogBlocksAim(seaEvents, from, combat.shipCenter(aim.target))) {
            const raw = Math.hypot(px - from.x, py - from.y);
            aim = { x: px, y: py, dur: combat.flightTime(raw), target: null };
          }
          let ax = aim.x;
          let ay = aim.y;
          const dist = Math.hypot(ax - from.x, ay - from.y);
          if (dist > run.stats.range) {
            ax = from.x + (ax - from.x) / dist * run.stats.range;
            ay = from.y + (ay - from.y) / dist * run.stats.range;
          }
          const side = ax >= p.x ? 1 : -1;
          const offsets = combat.volleyOffsets(run.stats.shots);
          offsets.forEach((off, i) => {
            launch(p, ax + off.dx, ay + off.dy, aim.dur + i * 0.04, "player", run.stats.damage, { muzzleSide: side });
          });
          run.reload = run.stats.reload;
          p.vx -= side * 26;
          fxlib.addShake(fx, 1.2);
          audio.cue("shot");
        }
        function enemyFire(e, p) {
          const type = combat.ENEMY_TYPES[e.type] || combat.ENEMY_TYPES.sloop;
          const shots = type.shots || (type.boss ? 3 : 1);
          const aim = combat.enemyAim({ x: e.x, y: e.y - 16 }, p, run.wave);
          const side = aim.x >= e.x ? 1 : -1;
          const offsets = combat.volleyOffsets(shots);
          offsets.forEach((off, i) => {
            launch(
              e,
              aim.x + off.dx,
              aim.y + off.dy,
              Math.max(0.85, aim.dur * 1.15) + i * 0.03,
              "enemy",
              e.fireDamage || type.damage,
              { muzzleSide: side }
            );
          });
          audio.cue("enemy-shot");
        }
        function maybeFire(liveFleet) {
          const pool = liveFleet || fleet.filter((s) => !(s.sinking > 0));
          if (pool.length < 2) return;
          let a = Math.random() * pool.length | 0;
          let b = Math.random() * pool.length | 0;
          if (a === b) b = (b + 1) % pool.length;
          const from = pool[a];
          const to = pool[b];
          const hit = Math.random() < 0.42;
          const x0 = from.x + from.facing * 36;
          const y0 = from.y - 8;
          const x1 = hit ? to.x - to.facing * 10 : to.x + (Math.random() - 0.5) * 90;
          const y1 = hit ? to.y : to.y + 28 + Math.random() * 24;
          balls.push({
            x: x0,
            y: y0,
            px: x0,
            py: y0,
            x0,
            y0,
            x1,
            y1,
            t: 0,
            dur: 0.75 + Math.random() * 0.35,
            from: from.id,
            to: to.id,
            hit,
            style: from.style,
            side: null,
            damage: 1
          });
          fxlib.smoke(fx, x0, y0, 2, Math.random, "#dfe5ee");
        }
        function stepShips(dt, bounds) {
          const survivors = [];
          const p = player();
          const live = [];
          for (const ship of fleet) {
            ship.bob += ship.bobSpeed * dt;
            ship.ramCool = Math.max(0, ship.ramCool - dt);
            ship.hit = Math.max(0, ship.hit - dt);
            if (ship.retire > 0) {
              ship.retire -= dt;
              if (ship.retire <= 0) continue;
            }
            const px = ship.x;
            const py = ship.y;
            if (ship.sinking > 0 || ship.role === "ambient") {
              stepShipSail(ship, dt, bounds);
            } else if (ship.role === "player") {
              const slowed = { ...run.stats, speed: Math.round(run.stats.speed * (run.slow || 1)) };
              combat.steerPlayer(ship, keys, dt, bounds, slowed);
            } else if (ship.role === "enemy" && p && p.sinking <= 0) {
              combat.stepEnemyAI(ship, p, dt, bounds);
              const travel = Math.hypot(ship.vx, ship.vy);
              if (travel > 10) ship.heading = Math.atan2(-ship.vx, -ship.vy);
              ship.reloadT -= dt;
              if (!ship.entering && ship.reloadT <= 0 && run.phase === "fight") {
                const type = combat.ENEMY_TYPES[ship.type];
                const dist = Math.hypot(p.x - ship.x, p.y - ship.y);
                if (dist < type.range * 1.45) {
                  enemyFire(ship, p);
                  ship.reloadT = type.reload * (0.85 + Math.random() * 0.3);
                } else {
                  ship.reloadT = 0.3;
                }
              }
            }
            if (ship.list > 0) {
              ship.list = Math.max(0, ship.list - dt);
              ship.hpTilt = Math.sin(ship.list * 14) * 0.22 * (ship.list > 0.15 ? 1 : ship.list / 0.15);
            } else if (ship.sinking > 0) {
              ship.hpTilt = Math.min(1.1, ship.hpTilt + dt * 0.9);
            } else if (ship.role === "player" || ship.role === "enemy") {
              const lean = Math.max(-1, Math.min(1, ship.vx / 140)) * 0.07;
              ship.hpTilt = ship.hpTilt * 0.88 + lean * 0.12;
            } else {
              ship.hpTilt *= 0.9;
            }
            ship.wakeT -= dt;
            const moved = Math.hypot(ship.x - px, ship.y - py) / Math.max(dt, 1e-3);
            if (ship.wakeT <= 0 && moved > 18 && !(ship.sinking > 0)) {
              fxlib.wake(fx, ship.x, ship.y, ship.facing, wakeTint(ship), ship.heading);
              ship.wakeT = moved > 80 ? 0.1 : 0.17;
            }
            if (stepShipSink(ship, dt)) {
              splashes.push({ x: ship.x, y: ship.y + 12, t: 0, style: ship.style });
              continue;
            }
            survivors.push(ship);
            if (!(ship.sinking > 0)) live.push(ship);
          }
          fleet = survivors;
          return live;
        }
        function stepBalls(dt) {
          const next = [];
          for (const ball of balls) {
            ball.px = ball.x;
            ball.py = ball.y;
            ball.t += dt;
            const u = Math.min(1, ball.t / ball.dur);
            const arc = Math.sin(u * Math.PI) * (40 + Math.abs(ball.x1 - ball.x0) * 0.12);
            ball.x = ball.x0 + (ball.x1 - ball.x0) * u;
            ball.y = ball.y0 + (ball.y1 - ball.y0) * u - arc;
            if (u < 1) {
              next.push(ball);
              continue;
            }
            landBall(ball);
          }
          balls = next;
        }
        function landBall(ball) {
          const point = { x: ball.x1, y: ball.y1 };
          if (ball.side === "player") {
            const target = liveEnemies().find((e) => combat.ballHitsShip(point, e, 8));
            if (target) {
              damageShip(target, ball.damage, "player");
              return;
            }
            missSplash(ball);
            return;
          }
          if (ball.side === "enemy") {
            const p = player();
            if (p && p.sinking <= 0 && combat.ballHitsShip(point, p, 4)) {
              damageShip(p, ball.damage, "enemy");
              return;
            }
            missSplash(ball);
            return;
          }
          if (ball.hit) {
            const target = fleet.find((s) => s.id === ball.to);
            if (target) damageShip(target, 1, "ball");
            return;
          }
          missSplash(ball);
        }
        function missSplash(ball) {
          splashes.push({ x: ball.x1, y: ball.y1 + (ball.side ? 16 : 10), t: 0, style: ball.style });
          fxlib.spray(fx, ball.x1, ball.y1 + 14, 7);
        }
        function stepRun(dt, bounds, live) {
          run.reload = Math.max(0, run.reload - dt);
          run.flash = Math.max(0, run.flash - dt);
          if (run.comboT > 0) {
            run.comboT -= dt;
            if (run.comboT <= 0) run.combo = 0;
          }
          const p = player();
          if (run.phase === "wrecked") {
            run.wreckT -= dt;
            if (run.wreckT <= 0 && el.wreck.hidden) showWreck();
            return;
          }
          if (p && p.sinking <= 0) {
            if (pointer.down && run.reload <= 0) playerFire(pointer.x, pointer.y);
            for (let i = pickups.length - 1; i >= 0; i--) {
              const pk = pickups[i];
              pk.life -= dt;
              if (pk.life <= 0) {
                pickups.splice(i, 1);
                continue;
              }
              if (Math.hypot(pk.x - p.x, pk.y - (p.y - 8)) < 52) {
                pickups.splice(i, 1);
                if (pk.kind === "barrel") {
                  const gain = Math.min(2, p.maxHp - p.hp);
                  p.hp += gain;
                  fxlib.floatText(fx, p.x, p.y - 82, gain > 0 ? `+${gain} hull` : "Hull full", "#3ddc84", 16);
                } else {
                  run.score += 100;
                  grantDoubloons(combat.chestDoubloons(), p.x, p.y - 82);
                }
              }
            }
            for (const e of live) {
              if (e.role !== "enemy" || e.entering || p.ramCool > 0 || e.ramCool > 0) continue;
              if (!shipsCollide(p, e, 40)) continue;
              p.ramCool = 1.6;
              e.ramCool = 1.6;
              const type = combat.ENEMY_TYPES[e.type];
              if (type && type.blast) {
                detonateFireship(e);
                continue;
              }
              damageShip(e, 1, "ram");
              damageShip(p, 1, "ram");
              const dir = p.x <= e.x ? -1 : 1;
              p.vx = dir * 120;
              e.vx = -dir * 90;
            }
          }
          if (run.phase === "fight") {
            stepHazards(dt, bounds);
            if (run.phase !== "fight") return;
            const enemies = liveEnemies();
            combat.separate(enemies.filter((e) => !e.boss), 72, 48, dt);
            combat.giveBossRoom(enemies);
            for (const e of enemies) combat.clampToBounds(e, bounds);
            if (p) combat.clampToBounds(p, bounds);
            for (const e of enemies) {
              if (!e.boss || e.enraged || e.entering) continue;
              if (e.hp > e.maxHp * 0.5) continue;
              e.enraged = true;
              const escorts = e.type === "dreadnought" ? 4 : 3;
              for (let i = 0; i < escorts; i++) run.queue.push("raider");
              fxlib.floatText(fx, e.x, e.y - 90, "Escorts", "#ffb15a", 18);
            }
            if (!run.bossSpawned && run.bossKind) {
              run.bossArm = (run.bossArm || 0) + dt;
              if (run.bossArm > 1.15) {
                spawnEnemy(run.bossKind);
                run.bossSpawned = true;
              }
            }
            run.spawnT -= dt;
            const cap = combat.maxAliveForWave(run.wave);
            if (run.queue.length && run.spawnT <= 0 && liveEnemies().length < cap) {
              const batch = combat.spawnBatch(run.wave);
              let spawned = 0;
              while (run.queue.length && liveEnemies().length < cap && spawned < batch) {
                spawnEnemy(run.queue.shift());
                spawned += 1;
              }
              const thin = liveEnemies().length < Math.min(cap, 3 + Math.floor(run.wave / 2));
              run.spawnT = combat.spawnGap(run.wave) * (thin ? 0.55 : 1);
            }
            if (run.opening && run.bossSpawned) {
              pushEvent(run.opening);
              run.opening = null;
            }
            run.eventT -= dt;
            if (run.eventT <= 0 && seaEvents.length < 2) {
              pushEvent(combat.pickEventKind(run.wave));
              run.eventT = combat.eventInterval(run.wave);
            }
            stepSeaEvents(dt, bounds);
            run.hazardT -= dt;
            if (run.hazardT <= 0 && hazards.length < 4) {
              const kind = combat.pickHazardKind(run.wave);
              const h = combat.createHazard(kind, bounds, Math.random, run.wave);
              if (p && kind !== "megalodon" && Math.hypot(h.x - p.x, h.y - p.y) < 170) {
                const push = h.x < p.x ? -1 : 1;
                h.x = Math.min(bounds.maxX, Math.max(bounds.minX, h.x + push * 200));
              }
              hazards.push(h);
              const label = kind === "megalodon" ? "Megalodon" : kind === "sinkhole" ? "Sinkhole" : kind === "reef" ? "Reef" : "Drift mine";
              const tx = kind === "megalodon" ? h.vx > 0 ? bounds.minX + 90 : bounds.maxX - 90 : h.x;
              const ty = kind === "megalodon" ? h.y : h.y - 24;
              fxlib.floatText(fx, tx, ty, label, "#9fd0ff", 16);
              run.hazardT = combat.hazardInterval(run.wave);
            }
            const still = liveEnemies();
            if (!run.queue.length && still.length === 0 && run.bossSpawned && p && p.sinking <= 0) waveCleared();
          }
        }
        function absorbHazardDamage(ship, amount, kind) {
          ship.hazardAcc = (ship.hazardAcc || 0) + amount;
          if (ship.hazardAcc < 1) return;
          const dmg = Math.floor(ship.hazardAcc);
          ship.hazardAcc -= dmg;
          damageShip(ship, dmg, kind);
        }
        function detonateMine(h) {
          if (inPlay()) audio.cue("blast");
          fxlib.addShake(fx, 6);
          fxlib.sparks(fx, h.x, h.y, 16, Math.random, "#ffb15a");
          fxlib.spray(fx, h.x, h.y, 12, Math.random, 1.3);
          splashes.push({ x: h.x, y: h.y, t: 0, style: "pixel", big: true });
          for (const ship of fleet) {
            if (ship.sinking > 0 || ship.retire > 0) continue;
            if (!combat.mineBlastHits(h, ship)) continue;
            damageShip(ship, h.damage || 3, "mine");
          }
        }
        function stepHazards(dt, bounds) {
          const ships = fleet.filter((s) => !(s.sinking > 0) && !(s.retire > 0));
          const next = [];
          for (const h of hazards) {
            const alive = combat.stepHazard(h, dt, bounds);
            let boom = false;
            for (const ship of ships) {
              const inf = combat.hazardInfluence(h, ship, dt);
              if (inf.dx || inf.dy) {
                ship.x += inf.dx;
                ship.y += inf.dy;
              }
              if (inf.damage > 0) absorbHazardDamage(ship, inf.damage, h.kind);
              if (inf.explode) boom = true;
            }
            if (boom) detonateMine(h);
            if (h.kind === "megalodon" && alive && Math.random() < dt * 6) {
              fxlib.spray(fx, h.x - Math.sign(h.vx || 1) * 20, h.y + 6, 2, Math.random, 0.45);
            }
            if (alive && !h.exploded) next.push(h);
          }
          hazards = next;
        }
        function detonateFireship(e) {
          if (!e || e.exploded) return;
          e.exploded = true;
          if (inPlay()) audio.cue("blast");
          const type = combat.ENEMY_TYPES[e.type] || {};
          const blast = type.blast || 88;
          const dmg = type.blastDamage || 3;
          fxlib.addShake(fx, 7);
          fxlib.sparks(fx, e.x, e.y - 8, 22, Math.random, "#ff6a2a");
          fxlib.ring(fx, e.x, e.y, "#ff8a3d");
          splashes.push({ x: e.x, y: e.y, t: 0, style: e.style, big: true });
          for (const ship of fleet) {
            if (ship === e || ship.sinking > 0 || ship.retire > 0) continue;
            if (Math.hypot(ship.x - e.x, ship.y - e.y) <= blast) damageShip(ship, dmg, "blast");
          }
          if (!(e.sinking > 0)) damageShip(e, e.hp || 99, "blast");
        }
        function stepSeaEvents(dt, bounds) {
          const ships = fleet.filter((s) => !(s.sinking > 0) && !(s.retire > 0));
          const next = [];
          for (const ev of seaEvents) {
            const alive = combat.stepEvent(ev, dt, bounds);
            if (ev.kind === "barrage") {
              for (const shot of ev.shots || []) {
                if (shot.boom && !shot.rang) {
                  shot.rang = true;
                  if (inPlay()) audio.cue("blast");
                  fxlib.ring(fx, shot.x, shot.y, "#ffb15a");
                  fxlib.spray(fx, shot.x, shot.y, 6);
                }
              }
            }
            for (const ship of ships) {
              const inf = combat.eventInfluence(ev, ship, dt);
              if (inf.dx || inf.dy) {
                ship.x += inf.dx;
                ship.y += inf.dy;
              }
              if (inf.damage > 0) absorbHazardDamage(ship, inf.damage, ev.kind);
              if (inf.pickup && ship.role === "player") {
                grantDoubloons(combat.supplyDoubloons(run.wave), ev.x, ev.y - 24);
                ship.hp = Math.min(ship.maxHp, ship.hp + 1);
              }
            }
            if (ev.kind === "boarding") {
              const who = player();
              const pressure = who && combat.boardingPressure(ev, who, liveEnemies(), dt);
              if (pressure) {
                run.grappled = true;
                run.slow = pressure.slow;
                absorbHazardDamage(who, pressure.damage, "boarding");
              }
            }
            if (alive && !ev.taken) next.push(ev);
          }
          seaEvents = next;
        }
        function parkYard() {
          if (el.yard.parentElement !== hud) hud.appendChild(el.yard);
          el.yard.classList.remove("in-wreck");
          el.yard.hidden = true;
        }
        function paintSound() {
          if (!el.mute) return;
          const on = !audio.muted;
          el.mute.textContent = on ? "Sound on" : "Sound off";
          el.mute.setAttribute("aria-pressed", on ? "true" : "false");
          el.mute.classList.toggle("off", !on);
        }
        function paintPurse() {
          const hull = combat.hullByTier(save.hull);
          const text = `${hull.title} \xB7 ${save.doubloons.toLocaleString()} doubloons`;
          if (el.purse) el.purse.textContent = text;
          if (el.yardPurse) el.yardPurse.textContent = text;
        }
        function refreshPrestige() {
          const next = save.hull + 1 < combat.HULLS.length ? combat.HULLS[save.hull + 1] : null;
          const cost = combat.prestigeCost(save.hull);
          if (!el.prestige) return;
          if (!next || !run || run.phase !== "wrecked" || run.spent) {
            el.prestige.hidden = true;
            return;
          }
          el.prestige.hidden = false;
          el.prestige.disabled = !(cost != null && run.score >= cost);
          el.prestige.textContent = cost != null && run.score >= cost ? `Commission the ${next.title}` : `${next.title}: score ${(cost || 0).toLocaleString()} in one run`;
        }
        function setChip(button, title, detail) {
          const name = document.createElement("b");
          name.textContent = title;
          const note = document.createElement("span");
          note.textContent = detail;
          button.replaceChildren(name, note);
        }
        function paintYard() {
          paintPurse();
          const hull = combat.hullByTier(save.hull);
          el.yardNote.textContent = `You sail a ${hull.title.toLowerCase()}. Refits and looks are paid in doubloons and stay on this computer.`;
          el.yardPerms.replaceChildren();
          for (const spec of combat.PERM_UPGRADES) {
            const rank = save.perms && save.perms[spec.id] || 0;
            const b = document.createElement("button");
            b.type = "button";
            b.className = "chip";
            const maxed = rank >= spec.max;
            b.disabled = maxed || save.doubloons < spec.cost;
            setChip(
              b,
              spec.title,
              maxed ? `${spec.blurb} \xB7 fully fitted` : `${spec.blurb} \xB7 ${spec.cost} doubloons \xB7 ${rank} of ${spec.max}`
            );
            b.addEventListener("click", (event) => {
              event.stopPropagation();
              const before = combat.createPlayerStats(save);
              const res = combat.buyPerm(save, spec.id);
              if (!res.ok) return;
              save = res.save;
              combat.writeSave(storage, save);
              audio.cue("upgrade");
              if (inPlay() && run) {
                const after = combat.createPlayerStats(save);
                run.stats = {
                  ...run.stats,
                  maxHp: run.stats.maxHp + (after.maxHp - before.maxHp),
                  speed: run.stats.speed + (after.speed - before.speed),
                  reload: Math.max(
                    combat.PLAYER_CAPS.reload,
                    +(run.stats.reload + (after.reload - before.reload)).toFixed(3)
                  ),
                  damage: run.stats.damage + (after.damage - before.damage),
                  range: (run.stats.range || before.range) + (after.range - before.range)
                };
                const who = player();
                if (who) {
                  const gain = Math.max(0, run.stats.maxHp - who.maxHp);
                  who.maxHp = run.stats.maxHp;
                  who.hp = Math.min(who.maxHp, who.hp + gain);
                  who.cosmetics = { ...save.cosmetics };
                }
              }
              paintYard();
            });
            el.yardPerms.appendChild(b);
          }
          el.yardCos.replaceChildren();
          for (const spec of combat.COSMETICS) {
            const owned = save.owned.includes(spec.id);
            const worn = save.cosmetics[spec.slot] === spec.value;
            const b = document.createElement("button");
            b.type = "button";
            b.className = worn ? "chip on" : "chip";
            b.disabled = !owned && save.doubloons < spec.cost;
            setChip(b, spec.title, worn ? "Wearing" : owned ? "Owned \xB7 click to wear" : `${spec.cost} doubloons`);
            b.addEventListener("click", (event) => {
              event.stopPropagation();
              const res = combat.buyCosmetic(save, spec.id);
              if (!res.ok) return;
              save = res.save;
              combat.writeSave(storage, save);
              audio.cue("upgrade");
              const who = player();
              if (who) who.cosmetics = { ...save.cosmetics };
              paintYard();
            });
            el.yardCos.appendChild(b);
          }
          refreshPrestige();
        }
        function commissionShip() {
          if (!run || run.phase !== "wrecked" || run.spent || run.recorded) return;
          const res = combat.spendRunOnPrestige(save, run);
          if (!res.ok) return;
          save = res.save;
          const tracked = combat.recordRun(save, {
            score: run.score,
            wave: run.wave,
            sunk: run.sunk,
            spent: true
          });
          save = tracked.save;
          audio.cue("prestige");
          run.spent = true;
          run.recorded = true;
          run.newBest = false;
          combat.writeSave(storage, save);
          el.wreckNew.textContent = `Commissioned the ${res.hull.title}. This run's score was the price.`;
          paintYard();
          const shown = run.boardPromise;
          if (shown && typeof shown.then === "function") {
            shown.then((board) => {
              if (run && run.phase === "wrecked") paintShopBoards(board);
            });
          }
        }
        function showWreck() {
          el.wreckShip.textContent = run.shipName || "";
          el.wreckScore.textContent = run.score.toLocaleString();
          el.wreckMeta.textContent = `Wave ${run.wave} \xB7 ${run.sunk} ship${run.sunk === 1 ? "" : "s"} sunk \xB7 Best ${save.best.toLocaleString()}`;
          el.wreckNew.textContent = run.newBest ? "New best" : "";
          el.wreckBoards.replaceChildren();
          const pending = document.createElement("p");
          pending.className = "board-note";
          pending.textContent = "Loading the shop board\u2026";
          el.wreckBoards.appendChild(pending);
          el.wreck.hidden = false;
          el.wreckNew.textContent = !run.spent && run.score > save.best && run.score > 0 ? "New best if you keep this run" : "";
          const row = el.wreck.querySelector(".row");
          if (row) row.after(el.yard);
          el.yard.classList.add("in-wreck");
          el.yard.hidden = false;
          paintYard();
          const token = showWreck.token = (showWreck.token || 0) + 1;
          const promise = requestShopBoard({ score: 0, wave: run.wave | 0, sunk: run.sunk | 0 });
          run.boardPromise = promise;
          promise.then((board) => {
            if (token !== showWreck.token || !run || run.phase !== "wrecked") return;
            paintShopBoards(board);
          });
          el.again.focus({ preventScroll: true });
        }
        function step(dt) {
          fireCooldown -= dt;
          if (mode === "play" && run && run.phase === "fight") {
            run.slow = 1;
            run.grappled = false;
            const who = player();
            if (who) {
              for (const ev of seaEvents) {
                const pressure = combat.boardingPressure(ev, who, liveEnemies(), 0);
                if (!pressure) continue;
                run.grappled = true;
                run.slow = pressure.slow;
              }
            }
          }
          const bounds = waterBounds();
          const live = stepShips(dt, bounds);
          if (mode === "play" && run) {
            if (!run.shipName) {
              const p = player();
              if (p) run.shipName = p.name;
            }
            stepRun(dt, bounds, live);
          } else {
            for (let i = 0; i < live.length; i++) {
              for (let j = i + 1; j < live.length; j++) {
                const a = live[i];
                const b = live[j];
                if (a.sinking > 0 || b.sinking > 0) continue;
                if (a.ramCool > 0 || b.ramCool > 0) continue;
                if (!shipsCollide(a, b)) continue;
                a.ramCool = 1.8;
                b.ramCool = 1.8;
                damageShip(a, 1, "ram");
                damageShip(b, 1, "ram");
                if (a.x <= b.x) {
                  a.facing = -1;
                  a.vx = -a.speed;
                  b.facing = 1;
                  b.vx = b.speed;
                } else {
                  a.facing = 1;
                  a.vx = a.speed;
                  b.facing = -1;
                  b.vx = -b.speed;
                }
                a.aimVx = a.vx;
                b.aimVx = b.vx;
              }
            }
            const ready = fleet.filter((s) => !(s.sinking > 0));
            if (ready.length >= 2 && fireCooldown <= 0) {
              fireCooldown = 1.1 + Math.random() * 1.4;
              maybeFire(ready);
            }
          }
          stepBalls(dt);
          const nextSplash = [];
          for (const splash of splashes) {
            splash.t += dt;
            if (splash.t < 0.7) nextSplash.push(splash);
          }
          splashes = nextSplash;
          fxlib.stepFx(fx, dt);
          if (!fleet.length && mode === "ambient") {
            stopLoop();
            syncFleet();
          }
        }
        function updateHud(force) {
          if (!inPlay()) return;
          const p = player();
          const sails = liveEnemies().length;
          const bossUp = fleet.some((s) => s.boss && !(s.sinking > 0));
          const key = [
            run.phase,
            run.wave,
            run.score,
            run.combo > 0 && run.comboT > 0 ? combat.comboMultiplier(run.combo) : 0,
            p ? p.hp : 0,
            p ? p.maxHp : 0,
            save.best,
            save.doubloons,
            save.hull,
            sails,
            bossUp ? 1 : 0
          ].join("|");
          if (force || key !== hudKey) {
            hudKey = key;
            el.name.textContent = p ? p.name : run.shipName || "";
            const hp = p ? p.hp : 0;
            const max = Math.max(1, p ? p.maxHp : run.stats.maxHp || 1);
            el.hullFill.style.width = `${Math.max(0, hp / max * 100)}%`;
            el.hullBar.classList.toggle("low", hp / max <= 0.25);
            el.hullTxt.textContent = `Hull ${hp}/${max}`;
            el.wave.textContent = bossUp ? `Boss \xB7 Wave ${run.wave} \xB7 ${sails}` : `Wave ${run.wave} \xB7 ${sails} sails`;
            el.score.textContent = run.score.toLocaleString();
            const mult = run.combo > 0 && run.comboT > 0 ? combat.comboMultiplier(run.combo) : 0;
            el.combo.textContent = mult > 1 ? `Combo x${mult}` : "";
            el.best.textContent = save.best ? `Best ${save.best.toLocaleString()}` : "";
            paintPurse();
          }
          const u = run.stats.reload > 0 ? 1 - Math.min(1, run.reload / run.stats.reload) : 1;
          el.reloadFill.style.width = `${u * 100}%`;
        }
        function draw() {
          const w = window.innerWidth;
          const h = window.innerHeight;
          const t = now();
          const softFx = memPressure === "soft" || memPressure === "hard";
          ctx.clearRect(0, 0, w, h);
          ctx.save();
          if (!softFx && fx.shake > 0.2) {
            ctx.translate((Math.random() - 0.5) * fx.shake, (Math.random() - 0.5) * fx.shake);
          }
          art.drawWater(ctx, w, h, t, { dense: mode === "play" && !softFx });
          for (const hz of hazards) {
            if (hz.kind !== "megalodon") art.drawHazard(ctx, hz, t);
          }
          for (const ev of seaEvents) {
            if (ev.kind !== "fog") art.drawEvent(ctx, ev, t);
          }
          for (const p of fx.parts) {
            if (p.kind === "wake" || p.kind === "bubble") art.drawParticle(ctx, p);
          }
          for (const pk of pickups) art.drawPickup(ctx, pk, t);
          for (const hz of hazards) {
            if (hz.kind === "megalodon") art.drawHazard(ctx, hz, t);
          }
          const showHp = mode === "play";
          const sorted = fleet.slice().sort((a, b) => a.y - b.y);
          for (const ship of sorted) art.drawShipFull(ctx, ship, { t, showHp: showHp && ship.role !== "ambient" });
          for (const ev of seaEvents) {
            if (ev.kind === "fog") art.drawEvent(ctx, ev, t);
          }
          for (const ball of balls) {
            if (!softFx && ball.side === "enemy") art.drawLandingMarker(ctx, ball, t);
          }
          for (const ball of balls) art.drawBall(ctx, ball);
          if (!softFx) {
            for (const splash of splashes) art.drawSplash(ctx, splash);
            for (const p of fx.parts) {
              if (p.kind !== "wake" && p.kind !== "bubble") art.drawParticle(ctx, p);
            }
          }
          for (const tx of fx.texts) art.drawFloatText(ctx, tx);
          if (mode === "ambient" && hoverId) {
            const ship = fleet.find((s) => s.id === hoverId);
            if (ship && !(ship.sinking > 0)) art.drawHoverTag(ctx, ship, `Take the helm \xB7 ${ship.name}`);
          }
          if (inPlay()) {
            const boss = fleet.find((s) => s.boss && !(s.sinking > 0) && s.maxHp > 0);
            if (boss) {
              const label = combat.ENEMY_TYPES[boss.type] && combat.ENEMY_TYPES[boss.type].label || "Boss";
              art.drawBossPlate(ctx, w, h, label, boss.hp, boss.maxHp);
            }
          }
          ctx.restore();
          if (inPlay()) {
            if (run.grappled) {
              ctx.fillStyle = "rgba(160, 36, 28, 0.16)";
              ctx.fillRect(0, 0, w, h);
            }
            if (run.flash > 0) {
              const g = ctx.createRadialGradient(w / 2, h / 2, Math.min(w, h) * 0.35, w / 2, h / 2, Math.max(w, h) * 0.75);
              g.addColorStop(0, "rgba(255,60,40,0)");
              g.addColorStop(1, `rgba(255,60,40,${Math.min(0.5, run.flash * 1.4)})`);
              ctx.fillStyle = g;
              ctx.fillRect(0, 0, w, h);
            }
            if (pointer.inside && (run.phase === "fight" || run.phase === "intermission")) {
              const u = run.stats.reload > 0 ? 1 - Math.min(1, run.reload / run.stats.reload) : 1;
              art.drawReticle(ctx, pointer.x, pointer.y, u);
            }
            updateHud(false);
          }
        }
        function onSoftActivity() {
          if (fleet.length) return;
          resetIdle(false);
        }
        function onDismissClick() {
          resetIdle(true);
        }
        function isUiTarget(e) {
          const t = e.target;
          return !!(t && typeof t.closest === "function" && t.closest("button"));
        }
        function shipAt(x, y) {
          const ordered = fleet.slice().sort((a, b) => b.y - a.y);
          for (const s of ordered) {
            if (s.sinking > 0 || s.retire > 0) continue;
            const dx = (x - s.x) / (62 * s.scale);
            const dy = (y - (s.y - 22)) / (46 * s.scale);
            if (dx * dx + dy * dy <= 1) return s;
          }
          return null;
        }
        function onOverlayClick(e) {
          if (isUiTarget(e)) return;
          if (mode === "play") return;
          const ship = e.type === "click" && e.button === 0 ? shipAt(e.clientX, e.clientY) : null;
          if (ship) {
            takeCommand(ship);
            return;
          }
          onDismissClick();
        }
        function onOverlayPointerMove(e) {
          pointer.x = e.clientX;
          pointer.y = e.clientY;
          pointer.inside = true;
          if (mode === "ambient") {
            const ship = shipAt(e.clientX, e.clientY);
            hoverId = ship ? ship.id : 0;
            overlay.style.cursor = ship ? "pointer" : "default";
          }
        }
        function onOverlayPointerLeave() {
          pointer.inside = false;
          hoverId = 0;
        }
        function onOverlayPointerDown(e) {
          if (!inPlay() || e.button !== 0 || isUiTarget(e)) return;
          pointer.x = e.clientX;
          pointer.y = e.clientY;
          pointer.inside = true;
          pointer.down = true;
          playerFire(pointer.x, pointer.y);
        }
        function onPointerUp() {
          pointer.down = false;
        }
        function onGameKey(e) {
          if (!inPlay()) return;
          const down = e.type === "keydown";
          const dir = KEY_MAP[e.code];
          if (dir) {
            keys[dir] = down;
            e.preventDefault();
            e.stopPropagation();
            return;
          }
          if (!down) return;
          if (e.code === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            standDown();
            return;
          }
          if (run.phase === "wrecked" && (e.code === "Enter" || e.code === "Space")) {
            e.preventDefault();
            e.stopPropagation();
            sailAgain();
            return;
          }
          if (e.code === "Space") {
            e.preventDefault();
            e.stopPropagation();
            const p = player();
            const target = p && combat.nearestEnemy(p, liveEnemies());
            if (target) playerFire(target.x, target.y - 16);
            return;
          }
          const m = /^(?:Digit|Numpad)([1-3])$/.exec(e.code);
          if (m && run.phase === "intermission") {
            const pick = run.upgrades[Number(m[1]) - 1];
            if (pick) {
              e.preventDefault();
              e.stopPropagation();
              pickUpgrade(pick.id);
            }
          }
        }
        function clearHeldInput() {
          keys.left = keys.right = keys.up = keys.down = false;
          pointer.down = false;
        }
        function onVisibility() {
          if (overlay.classList.contains("on")) {
            appActive = true;
            if (fleet.length && !raf && !failed && !disposed) startLoop();
            return;
          }
          appActive = !document.hidden;
          if (!appActive) {
            clearHeldInput();
            stopLoop();
            return;
          }
          if (fleet.length) startLoop();
        }
        const softActivityEvents = [
          "mousemove",
          "mousedown",
          "mouseup",
          "wheel",
          "keydown",
          "keyup",
          "pointerdown",
          "pointermove",
          "pointerup",
          "touchstart",
          "touchmove",
          "touchend",
          "scroll"
        ];
        const dismissEvents = ["click", "auxclick"];
        for (const name of softActivityEvents) {
          window.addEventListener(name, onSoftActivity, { passive: true, capture: true });
        }
        for (const name of dismissEvents) {
          overlay.addEventListener(name, onOverlayClick);
        }
        overlay.addEventListener("pointermove", onOverlayPointerMove);
        overlay.addEventListener("pointerleave", onOverlayPointerLeave);
        overlay.addEventListener("pointerdown", onOverlayPointerDown);
        window.addEventListener("pointerup", onPointerUp, true);
        window.addEventListener("pointercancel", onPointerUp, true);
        window.addEventListener("keydown", onGameKey, true);
        window.addEventListener("keyup", onGameKey, true);
        window.addEventListener("blur", clearHeldInput);
        document.addEventListener("visibilitychange", onVisibility);
        window.addEventListener("resize", resize);
        el.stand.addEventListener("click", standDown);
        el.mute.addEventListener("click", (event) => {
          event.stopPropagation();
          audio.setMuted(!audio.muted);
          try {
            if (storage) storage.setItem("bf-tools-pirate-sound", audio.muted ? "off" : "on");
          } catch {
          }
          paintSound();
        });
        el.sea.addEventListener("click", standDown);
        el.again.addEventListener("click", sailAgain);
        el.yardOpen.addEventListener("click", (event) => {
          event.stopPropagation();
          if (!inPlay()) return;
          el.yard.hidden = !el.yard.hidden;
          if (!el.yard.hidden) paintYard();
        });
        el.prestige.addEventListener("click", (event) => {
          event.stopPropagation();
          commissionShip();
        });
        ensureHostAttached();
        pinHostToViewport();
        let pauseStarted = 0;
        tickTimer = window.setInterval(() => {
          if (disposed) return;
          if (!idleRunning()) {
            if (!pauseStarted) pauseStarted = now();
            return;
          }
          if (pauseStarted) {
            lastActivity += now() - pauseStarted;
            pauseStarted = 0;
          }
          try {
            syncFleet();
          } catch (error) {
            failIdle(error);
          }
        }, 1e3);
        resize();
        if (options.qa && typeof window !== "undefined") {
          window.__controlsTest = {
            getYaw() {
              const who = player();
              return who && Number.isFinite(who.heading) ? who.heading : 0;
            },
            getSpeed() {
              const who = player();
              return who ? Math.hypot(who.vx, who.vy) : 0;
            },
            setKeys(codes) {
              const list = Array.isArray(codes) ? codes : [];
              keys.left = list.includes("KeyA") || list.includes("ArrowLeft");
              keys.right = list.includes("KeyD") || list.includes("ArrowRight");
              keys.up = list.includes("KeyW") || list.includes("ArrowUp");
              keys.down = list.includes("KeyS") || list.includes("ArrowDown");
            }
          };
        }
        return {
          launchGame,
          setIdleEnabled,
          setMemPressure,
          isOverlayVisible,
          refreshLayout,
          /** Clear a clipped/invisible overlay so a shell-level fallback can take over. */
          dismissOverlay() {
            resetIdle(true);
          },
          get disabled() {
            return failed || !ctx;
          },
          get idleEnabled() {
            return idleEnabled;
          },
          dispose() {
            disposed = true;
            audio.dispose();
            window.clearInterval(tickTimer);
            stopLoop();
            for (const name of softActivityEvents) {
              window.removeEventListener(name, onSoftActivity, { capture: true });
            }
            for (const name of dismissEvents) {
              overlay.removeEventListener(name, onOverlayClick);
            }
            window.removeEventListener("pointerup", onPointerUp, true);
            window.removeEventListener("pointercancel", onPointerUp, true);
            window.removeEventListener("keydown", onGameKey, true);
            window.removeEventListener("keyup", onGameKey, true);
            window.removeEventListener("blur", clearHeldInput);
            document.removeEventListener("visibilitychange", onVisibility);
            window.removeEventListener("resize", resize);
            host.remove();
          },
          /** @internal test helpers */
          _test: {
            syncFleet,
            step,
            get fleet() {
              return fleet;
            },
            get mode() {
              return mode;
            },
            get run() {
              return run;
            },
            setLastActivity(ts) {
              lastActivity = ts;
            },
            get overlayOn() {
              return overlay.classList.contains("on");
            },
            get failed() {
              return failed;
            },
            failIdle,
            ensureCtx,
            setAppActive(value) {
              appActive = !!value;
            },
            dismissWithClick: onDismissClick,
            softActivity: onSoftActivity,
            takeCommand,
            launchGame,
            setIdleEnabled,
            setMemPressure,
            get memPressure() {
              return memPressure;
            },
            get idleEnabled() {
              return idleEnabled;
            },
            standDown,
            playerFire,
            shipAt,
            readout() {
              return {
                phase: run && run.phase,
                score: run && run.score,
                sunk: run && run.sunk,
                wave: run && run.wave,
                doubloons: save.doubloons,
                hull: save.hull,
                yardOpen: !!(el.yard && !el.yard.hidden),
                wreckOpen: !!(el.wreck && !el.wreck.hidden),
                boards: el.wreckBoards ? el.wreckBoards.textContent : "",
                heading: player() && player().heading,
                speed: player() ? Math.hypot(player().vx, player().vy) : 0
              };
            }
          }
        };
      }
      module.exports = {
        mountShellChrome,
        ROOT_ID
      };
    }
  });

  // scripts/pirate-entry.cjs
  var require_pirate_entry = __commonJS({
    "scripts/pirate-entry.cjs"() {
      var { mountShellChrome } = require_shell_chrome();
      var { resolveIdleIntervalMs } = require_idle_fleet();
      function emit(cmd, payload) {
        try {
          if (window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke) {
            return window.__TAURI__.core.invoke(cmd, payload || {});
          }
        } catch (_) {
        }
        return Promise.resolve(null);
      }
      function listen(event, handler) {
        try {
          if (window.__TAURI__ && window.__TAURI__.event && window.__TAURI__.event.listen) {
            window.__TAURI__.event.listen(event, (e) => handler(e && e.payload));
          }
        } catch (_) {
        }
      }
      async function applyPirateImport() {
        try {
          const imp = await emit("pirate_save_import_get");
          if (!imp || !imp.ok) return;
          const storage = window.localStorage;
          if (!storage) return;
          if (imp.save && !storage.getItem("bf-tools-pirate-v1")) {
            storage.setItem("bf-tools-pirate-v1", JSON.stringify(imp.save));
            emit("shell_pirate_status", {
              event: "save-imported",
              reason: String(imp.source || "electron-localstorage").slice(0, 200)
            });
          }
          if (imp.sound && !storage.getItem("bf-tools-pirate-sound")) {
            storage.setItem("bf-tools-pirate-sound", String(imp.sound));
          }
        } catch (_) {
        }
      }
      async function bootPirate() {
        if (window.__bfPirateChrome) return;
        await applyPirateImport();
        let idleEnabled = true;
        try {
          const pref = await emit("pirate_idle_pref_get");
          if (pref && pref.enabled === false) idleEnabled = false;
        } catch (_) {
        }
        let revision = "0.1.0";
        try {
          const info = await emit("tools_revision");
          if (info && info.version) revision = String(info.version);
        } catch (_) {
        }
        const idleMs = typeof window.BF_IDLE_MS === "number" ? window.BF_IDLE_MS : resolveIdleIntervalMs(
          typeof window.BF_IDLE_MS === "string" ? window.BF_IDLE_MS : void 0
        );
        const chrome = mountShellChrome({
          idleIntervalMs: idleMs,
          revision,
          idleEnabled,
          onError: (error) => {
            emit("shell_renderer_error", {
              where: "idle-overlay",
              text: String(error && error.stack ? error.stack : error).slice(0, 4e3)
            });
          },
          onStatus: (info) => {
            emit("shell_pirate_status", {
              event: String(info && info.event || "").slice(0, 80),
              reason: String(info && info.reason || "").slice(0, 200)
            });
          },
          submitPirateScore: (run) => emit("pirate_board_submit", { run: run || {} })
        });
        window.__bfPirateChrome = chrome;
        listen("shell://launch-pirate", () => {
          try {
            if (chrome && typeof chrome.launchGame === "function") chrome.launchGame();
          } catch (error) {
            emit("shell_renderer_error", {
              where: "launch-pirate",
              text: String(error && error.message ? error.message : error).slice(0, 4e3)
            });
          }
        });
        listen("shell://pirate-idle-pref", (payload) => {
          try {
            if (chrome && typeof chrome.setIdleEnabled === "function") {
              chrome.setIdleEnabled(!(payload && payload.enabled === false));
            }
          } catch (_) {
          }
        });
        listen("shell://mem-pressure", (payload) => {
          try {
            if (chrome && typeof chrome.setMemPressure === "function") {
              chrome.setMemPressure(payload && payload.level);
            }
          } catch (_) {
          }
        });
        try {
          emit("mem_pressure_get").then((snap) => {
            if (chrome && typeof chrome.setMemPressure === "function" && snap && snap.level) {
              chrome.setMemPressure(snap.level);
            }
          });
        } catch (_) {
        }
      }
      if (document.readyState === "loading") {
        document.addEventListener("DOMContentLoaded", () => {
          bootPirate().catch(() => {
          });
        });
      } else {
        bootPirate().catch(() => {
        });
      }
    }
  });
  require_pirate_entry();
})();
