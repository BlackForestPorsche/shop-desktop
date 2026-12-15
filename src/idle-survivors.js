"use strict";

/**
 * Vampire Survivors–style rules for pirate combat (pure; no DOM).
 * Weapons auto-fire; player only sails; XP gems → paused draft-of-3.
 */

const WEAPON_SLOT_MAX = 6;
const PASSIVE_SLOT_MAX = 6;
const WEAPON_LEVEL_MAX = 8;
const XP_GEM_VALUE = 1;
const MAX_PROJECTILES = 80;
const MAX_XP_GEMS = 60;
const MAX_ALIVE_SURVIVORS = 40;

const WEAPONS = Object.freeze({
  cannon: Object.freeze({
    id: "cannon",
    title: "Deck cannon",
    blurb: "Auto-fires at the nearest sail",
    kind: "projectile",
    weight: 120,
    baseCd: 0.95,
    damage: 1,
    shots: 1,
    range: 520,
    speed: 520,
  }),
  cutlass: Object.freeze({
    id: "cutlass",
    title: "Spinning cutlass",
    blurb: "Orbiting blades around the hull",
    kind: "orbit",
    weight: 100,
    baseCd: 0.22,
    damage: 1,
    count: 2,
    radius: 58,
  }),
  powder: Object.freeze({
    id: "powder",
    title: "Powder keg",
    blurb: "Blast ring around your ship",
    kind: "aura",
    weight: 90,
    baseCd: 1.55,
    damage: 2,
    radius: 78,
  }),
  grape: Object.freeze({
    id: "grape",
    title: "Grapeshot",
    blurb: "Cone of shot ahead of the bow",
    kind: "cone",
    weight: 95,
    baseCd: 1.1,
    damage: 1,
    shots: 5,
    range: 210,
    spread: 0.55,
  }),
  chain: Object.freeze({
    id: "chain",
    title: "Chain shot",
    blurb: "Pierces through a line of hulls",
    kind: "pierce",
    weight: 85,
    baseCd: 1.35,
    damage: 1,
    range: 480,
    pierce: 3,
  }),
  mortar: Object.freeze({
    id: "mortar",
    title: "Deck mortar",
    blurb: "Lobs shells that burst in a splash",
    kind: "lob",
    weight: 88,
    baseCd: 1.55,
    damage: 2,
    shots: 1,
    range: 440,
    splash: 62,
    arcBoost: 2.1,
  }),
  harpoon: Object.freeze({
    id: "harpoon",
    title: "Harpoon gun",
    blurb: "Homing spear that tracks a mark",
    kind: "homing",
    weight: 80,
    baseCd: 1.45,
    damage: 2,
    range: 640,
    turn: 4.2,
    speed: 280,
  }),
  broadside: Object.freeze({
    id: "broadside",
    title: "Broadside",
    blurb: "Evolved multi-arc cannon storm",
    kind: "projectile",
    evolved: true,
    weight: 0,
    baseCd: 0.72,
    damage: 2,
    shots: 5,
    range: 560,
    speed: 560,
    arc: 0.7,
  }),
  ghostblade: Object.freeze({
    id: "ghostblade",
    title: "Ghost cutlass",
    blurb: "Phasing orbit blades",
    kind: "orbit",
    evolved: true,
    weight: 0,
    baseCd: 0.16,
    damage: 2,
    count: 4,
    radius: 78,
  }),
  magazine: Object.freeze({
    id: "magazine",
    title: "Magazine dump",
    blurb: "Huge powder ring",
    kind: "aura",
    evolved: true,
    weight: 0,
    baseCd: 1.15,
    damage: 3,
    radius: 118,
  }),
  crows: Object.freeze({
    id: "crows",
    title: "Murder of crows",
    blurb: "Wide grapeshot storm",
    kind: "cone",
    evolved: true,
    weight: 0,
    baseCd: 0.9,
    damage: 1,
    shots: 9,
    range: 250,
    spread: 0.95,
  }),
  anchor: Object.freeze({
    id: "anchor",
    title: "Anchor chain",
    blurb: "Long pierce that yanks foes",
    kind: "pierce",
    evolved: true,
    weight: 0,
    baseCd: 1.1,
    damage: 2,
    range: 620,
    pierce: 6,
    pull: 40,
  }),
  lance: Object.freeze({
    id: "lance",
    title: "Leviathan lance",
    blurb: "Fast homing splash spear",
    kind: "homing",
    evolved: true,
    weight: 0,
    baseCd: 1.05,
    damage: 3,
    range: 720,
    turn: 6.5,
    speed: 360,
    splash: 54,
  }),
  bombard: Object.freeze({
    id: "bombard",
    title: "Bombard battery",
    blurb: "Twin lobbed shells, huge splash",
    kind: "lob",
    evolved: true,
    weight: 0,
    baseCd: 1.2,
    damage: 3,
    shots: 2,
    range: 520,
    splash: 92,
    arcBoost: 2.4,
  }),
});

const PASSIVES = Object.freeze({
  powderfine: Object.freeze({
    id: "powderfine",
    title: "Fine powder",
    blurb: "Weapons cool down faster",
    weight: 100,
    max: 5,
  }),
  silk: Object.freeze({
    id: "silk",
    title: "Silk sails",
    blurb: "+12% sailing speed",
    weight: 95,
    max: 5,
  }),
  ribs: Object.freeze({
    id: "ribs",
    title: "Oak ribs",
    blurb: "+2 max hull, patch 1",
    weight: 100,
    max: 5,
  }),
  magnet: Object.freeze({
    id: "magnet",
    title: "Loot magnet",
    blurb: "XP gems pull farther",
    weight: 90,
    max: 5,
  }),
  luck: Object.freeze({
    id: "luck",
    title: "Lucky dice",
    blurb: "Richer draft odds",
    weight: 70,
    max: 5,
  }),
  area: Object.freeze({
    id: "area",
    title: "Powder spread",
    blurb: "Bigger weapon area",
    weight: 90,
    max: 5,
  }),
  might: Object.freeze({
    id: "might",
    title: "Heavy shot",
    blurb: "+1 weapon damage",
    weight: 85,
    max: 5,
  }),
  carpenter: Object.freeze({
    id: "carpenter",
    title: "Carpenter aboard",
    blurb: "Repair to full hull",
    weight: 55,
    max: 99,
    instant: true,
  }),
});

const EVOLUTIONS = Object.freeze([
  Object.freeze({ weapon: "cannon", passive: "powderfine", into: "broadside" }),
  Object.freeze({ weapon: "cutlass", passive: "ribs", into: "ghostblade" }),
  Object.freeze({ weapon: "powder", passive: "area", into: "magazine" }),
  Object.freeze({ weapon: "grape", passive: "luck", into: "crows" }),
  Object.freeze({ weapon: "chain", passive: "magnet", into: "anchor" }),
  Object.freeze({ weapon: "harpoon", passive: "silk", into: "lance" }),
  Object.freeze({ weapon: "mortar", passive: "might", into: "bombard" }),
]);

/** Sea-monster cards mixed into survivor waves (also registered in ENEMY_TYPES by combat). */
const SEA_MONSTERS = Object.freeze({
  serpent: Object.freeze({
    id: "serpent",
    label: "Sea serpent",
    hp: 3,
    speed: 118,
    reload: 9,
    damage: 1,
    scale: 1.05,
    score: 160,
    range: 90,
    cost: 2,
    behavior: "charge",
    monster: true,
    xp: 2,
  }),
  siren: Object.freeze({
    id: "siren",
    label: "Siren",
    hp: 4,
    speed: 70,
    reload: 8,
    damage: 1,
    scale: 1.1,
    score: 220,
    range: 140,
    cost: 3,
    behavior: "flank",
    monster: true,
    xp: 3,
  }),
  tentacle: Object.freeze({
    id: "tentacle",
    label: "Tentacle",
    hp: 5,
    speed: 54,
    reload: 10,
    damage: 2,
    scale: 1.25,
    score: 280,
    range: 70,
    cost: 3,
    behavior: "charge",
    monster: true,
    xp: 3,
  }),
  ray: Object.freeze({
    id: "ray",
    label: "Manta ray",
    hp: 4,
    speed: 108,
    reload: 9,
    damage: 1,
    scale: 1.15,
    score: 200,
    range: 100,
    cost: 2,
    behavior: "flank",
    monster: true,
    xp: 2,
  }),
  leviathan: Object.freeze({
    id: "leviathan",
    label: "Leviathan",
    hp: 52,
    speed: 42,
    reload: 2.2,
    damage: 2,
    scale: 2.5,
    score: 5000,
    range: 200,
    cost: 18,
    boss: true,
    monster: true,
    shots: 0,
    xp: 25,
  }),
});

function emptyBuild() {
  return {
    weapons: [{ id: "cannon", level: 1 }],
    passives: {},
    cds: { cannon: 0.35 },
  };
}

function weaponLevel(build, id) {
  const row = (build.weapons || []).find((w) => w.id === id);
  return row ? row.level | 0 : 0;
}

function passiveLevel(build, id) {
  return Math.max(0, (build.passives && build.passives[id]) | 0);
}

function cooldownMult(build) {
  return Math.pow(0.9, passiveLevel(build, "powderfine"));
}

function areaMult(build) {
  return 1 + passiveLevel(build, "area") * 0.12;
}

function damageBonus(build) {
  return passiveLevel(build, "might");
}

function magnetRadius(build) {
  return 56 + passiveLevel(build, "magnet") * 28;
}

function speedMult(build) {
  return 1 + passiveLevel(build, "silk") * 0.12;
}

function luckFactor(build) {
  return 1 + passiveLevel(build, "luck") * 0.18;
}

function xpToNextLevel(level) {
  const lv = Math.max(1, level | 0);
  // Early levels stay snappy; mid/late stretch so snowballs still face tension.
  if (lv <= 3) return 4 + lv * 2;
  if (lv <= 8) return Math.round(6 + lv * 2.6 + Math.pow(lv, 1.2));
  return Math.round(8 + lv * 2.8 + Math.pow(lv, 1.42));
}

function xpForEnemy(typeId, types) {
  const t = (types && types[typeId]) || SEA_MONSTERS[typeId];
  if (!t) return XP_GEM_VALUE;
  if (t.xp != null) return t.xp;
  if (t.boss) return 18;
  return Math.max(1, Math.round((t.cost || 1) * 1.2));
}

/**
 * @returns {{ kind: 'weapon'|'passive'|'evolve', id: string, title: string, blurb: string }[]}
 */
function rollLevelOffers(build, rng = Math.random, count = 3) {
  /** @type {Array<{ kind: string, id: string, title: string, blurb: string, weight: number }>} */
  const pool = [];
  const weapons = build.weapons || [];
  const ownedIds = new Set(weapons.map((w) => w.id));

  for (const evo of EVOLUTIONS) {
    if (ownedIds.has(evo.into)) continue;
    if (weaponLevel(build, evo.weapon) < 1) continue;
    if (passiveLevel(build, evo.passive) < 1) continue;
    if (ownedIds.has(evo.weapon) && weapons.length >= WEAPON_SLOT_MAX && !ownedIds.has(evo.into)) {
      // evolution replaces the base weapon slot
    }
    const into = WEAPONS[evo.into];
    if (!into) continue;
    pool.push({
      kind: "evolve",
      id: evo.into,
      from: evo.weapon,
      title: into.title,
      blurb: `Evolve ${WEAPONS[evo.weapon].title}`,
      weight: 55 * luckFactor(build),
    });
  }

  for (const w of weapons) {
    if (WEAPONS[w.id]?.evolved) continue;
    if ((w.level | 0) >= WEAPON_LEVEL_MAX) continue;
    const spec = WEAPONS[w.id];
    if (!spec) continue;
    pool.push({
      kind: "weapon",
      id: w.id,
      title: `${spec.title} Lv${(w.level | 0) + 1}`,
      blurb: spec.blurb,
      weight: spec.weight * 1.4,
    });
  }

  if (weapons.length < WEAPON_SLOT_MAX) {
    for (const spec of Object.values(WEAPONS)) {
      if (spec.evolved || ownedIds.has(spec.id) || !spec.weight) continue;
      pool.push({
        kind: "weapon",
        id: spec.id,
        title: spec.title,
        blurb: `New weapon · ${spec.blurb}`,
        weight: spec.weight,
      });
    }
  }

  const passiveCount = Object.keys(build.passives || {}).filter((k) => (build.passives[k] | 0) > 0).length;
  for (const spec of Object.values(PASSIVES)) {
    const lv = passiveLevel(build, spec.id);
    if (!spec.instant && lv >= (spec.max || 5)) continue;
    if (!spec.instant && lv === 0 && passiveCount >= PASSIVE_SLOT_MAX) continue;
    pool.push({
      kind: "passive",
      id: spec.id,
      title: spec.instant ? spec.title : lv ? `${spec.title} +${lv + 1}` : spec.title,
      blurb: spec.blurb,
      weight: spec.weight * (spec.instant ? 0.7 : 1),
    });
  }

  const luck = luckFactor(build);
  const picks = [];
  const used = new Set();
  const n = Math.min(count, pool.length);
  for (let i = 0; i < n; i++) {
    let total = 0;
    for (const row of pool) {
      if (used.has(`${row.kind}:${row.id}`)) continue;
      total += row.weight * luck;
    }
    if (total <= 0) break;
    let roll = rng() * total;
    let chosen = null;
    for (const row of pool) {
      const key = `${row.kind}:${row.id}`;
      if (used.has(key)) continue;
      roll -= row.weight * luck;
      if (roll < 0) {
        chosen = row;
        break;
      }
    }
    if (!chosen) break;
    used.add(`${chosen.kind}:${chosen.id}`);
    picks.push({
      kind: chosen.kind,
      id: chosen.id,
      from: chosen.from,
      title: chosen.title,
      blurb: chosen.blurb,
    });
  }
  return picks;
}

/**
 * @returns {{ build: object, heal: number, maxHpBonus: number, evolved?: string }}
 */
function applyLevelPick(build, pick) {
  const next = {
    weapons: (build.weapons || []).map((w) => ({ ...w })),
    passives: { ...(build.passives || {}) },
    cds: { ...(build.cds || {}) },
  };
  let heal = 0;
  let maxHpBonus = 0;
  let evolved;

  if (pick.kind === "evolve") {
    const from = pick.from || EVOLUTIONS.find((e) => e.into === pick.id)?.weapon;
    const idx = next.weapons.findIndex((w) => w.id === from);
    if (idx >= 0) next.weapons.splice(idx, 1);
    if (!next.weapons.some((w) => w.id === pick.id)) {
      next.weapons.push({ id: pick.id, level: 1 });
      next.cds[pick.id] = 0.2;
    }
    evolved = pick.id;
  } else if (pick.kind === "weapon") {
    const row = next.weapons.find((w) => w.id === pick.id);
    if (row) row.level = Math.min(WEAPON_LEVEL_MAX, (row.level | 0) + 1);
    else if (next.weapons.length < WEAPON_SLOT_MAX) {
      next.weapons.push({ id: pick.id, level: 1 });
      next.cds[pick.id] = 0.4;
    }
  } else if (pick.kind === "passive") {
    if (pick.id === "carpenter") {
      heal = Infinity;
    } else {
      next.passives[pick.id] = Math.min(
        (PASSIVES[pick.id] && PASSIVES[pick.id].max) || 5,
        passiveLevel(next, pick.id) + 1,
      );
      if (pick.id === "ribs") {
        maxHpBonus = 2;
        heal = 1;
      }
    }
  }

  return { build: next, heal, maxHpBonus, evolved };
}

function scaledWeapon(spec, level, build) {
  const lv = Math.max(1, level | 0);
  const area = areaMult(build);
  const dmg = (spec.damage || 1) + Math.floor((lv - 1) * 0.55) + damageBonus(build);
  const cd = (spec.baseCd || 1) * cooldownMult(build) * Math.pow(0.94, lv - 1);
  return {
    ...spec,
    level: lv,
    damage: dmg,
    cd: Math.max(0.12, cd),
    shots: (spec.shots || 1) + (lv >= 4 ? 1 : 0) + (lv >= 7 ? 1 : 0),
    count: (spec.count || 1) + Math.floor((lv - 1) / 2),
    radius: (spec.radius || 60) * area * (1 + (lv - 1) * 0.06),
    range: (spec.range || 400) * (1 + (lv - 1) * 0.04),
    pierce: (spec.pierce || 1) + (lv >= 5 ? 1 : 0),
    spread: (spec.spread || 0.4) * (1 + (lv - 1) * 0.04),
  };
}

/**
 * Produce fire intents for one frame. Shell turns intents into balls / aura hits.
 * @returns {Array<object>}
 */
function tickWeapons(build, player, enemies, dt, rng = Math.random) {
  if (!player || !build) return [];
  const live = (enemies || []).filter((e) => !(e.sinking > 0) && !(e.retire > 0) && !e.entering);
  const intents = [];
  const cds = build.cds || (build.cds = {});

  for (const row of build.weapons || []) {
    const spec = WEAPONS[row.id];
    if (!spec) continue;
    const w = scaledWeapon(spec, row.level, build);
    cds[row.id] = Math.max(0, (cds[row.id] || 0) - dt);
    if (cds[row.id] > 0) continue;

    const from = { x: player.x, y: player.y - 16 };
    const heading = Number(player.heading) || 0;
    const fwd = { x: -Math.sin(heading), y: -Math.cos(heading) };

    if (w.kind === "aura") {
      intents.push({
        type: "aura",
        weapon: w.id,
        x: from.x,
        y: from.y,
        r: w.radius,
        damage: w.damage,
      });
      cds[row.id] = w.cd;
      continue;
    }

    if (w.kind === "orbit") {
      intents.push({
        type: "orbit",
        weapon: w.id,
        x: from.x,
        y: from.y,
        r: w.radius,
        count: w.count,
        damage: w.damage,
        phase: (player.bob || 0) + rng(),
      });
      cds[row.id] = w.cd;
      continue;
    }

    if (!live.length) {
      cds[row.id] = Math.min(w.cd, 0.25);
      continue;
    }

    let target = null;
    let best = Infinity;
    for (const e of live) {
      const d = Math.hypot(e.x - from.x, e.y - from.y);
      if (d < best && d <= w.range * 1.15) {
        best = d;
        target = e;
      }
    }
    if (!target && w.kind !== "cone") {
      cds[row.id] = 0.15;
      continue;
    }

    if (w.kind === "cone") {
      const n = w.shots;
      for (let i = 0; i < n; i++) {
        const u = n === 1 ? 0 : i / (n - 1) - 0.5;
        const ang = Math.atan2(fwd.y, fwd.x) + u * w.spread;
        intents.push({
          type: "ball",
          weapon: w.id,
          x0: from.x,
          y0: from.y,
          x1: from.x + Math.cos(ang) * w.range,
          y1: from.y + Math.sin(ang) * w.range,
          dur: 0.28 + rng() * 0.08,
          damage: w.damage,
          style: "grape",
        });
      }
      cds[row.id] = w.cd;
      continue;
    }

    if (w.kind === "pierce") {
      const dx = target.x - from.x;
      const dy = target.y - 16 - from.y;
      const len = Math.hypot(dx, dy) || 1;
      const ux = dx / len;
      const uy = dy / len;
      intents.push({
        type: "pierce",
        weapon: w.id,
        x0: from.x,
        y0: from.y,
        x1: from.x + ux * w.range,
        y1: from.y + uy * w.range,
        dur: Math.min(0.85, 0.25 + w.range / 700),
        damage: w.damage,
        pierce: w.pierce,
        pull: w.pull || 0,
        style: "chain",
      });
      cds[row.id] = w.cd;
      continue;
    }

    if (w.kind === "homing") {
      intents.push({
        type: "homing",
        weapon: w.id,
        x: from.x,
        y: from.y,
        vx: fwd.x * w.speed,
        vy: fwd.y * w.speed,
        speed: w.speed,
        turn: w.turn,
        damage: w.damage,
        life: 2.4,
        targetId: target.id,
        splash: w.splash || 0,
        style: "harpoon",
      });
      cds[row.id] = w.cd;
      continue;
    }

    if (w.kind === "lob") {
      const n = w.shots;
      const splash = (w.splash || 60) * areaMult(build);
      for (let i = 0; i < n; i++) {
        const lead = live[(Math.floor(rng() * live.length) + i) % live.length] || target;
        const jitter = (rng() - 0.5) * 36;
        const dist = Math.min(w.range, Math.hypot(lead.x - from.x, lead.y - from.y) + 20);
        const ang = Math.atan2(lead.y - 16 - from.y, lead.x - from.x) + (n > 1 ? (i / (n - 1) - 0.5) * 0.35 : 0);
        intents.push({
          type: "ball",
          weapon: w.id,
          x0: from.x + Math.cos(ang) * 14,
          y0: from.y + Math.sin(ang) * 8,
          x1: from.x + Math.cos(ang) * dist + jitter,
          y1: from.y + Math.sin(ang) * dist + jitter * 0.4,
          dur: Math.min(1.35, 0.55 + dist / 520),
          damage: w.damage,
          splash,
          arcBoost: w.arcBoost || 2,
          style: w.evolved ? "bombard" : "mortar",
        });
      }
      cds[row.id] = w.cd;
      continue;
    }

    // projectile / broadside
    const n = w.shots;
    const tx = target.x;
    const ty = target.y - 16;
    const baseAng = Math.atan2(ty - from.y, tx - from.x);
    const arc = w.arc || (n > 1 ? 0.28 : 0);
    for (let i = 0; i < n; i++) {
      const u = n === 1 ? 0 : i / (n - 1) - 0.5;
      const ang = baseAng + u * arc;
      const dist = Math.min(w.range, Math.hypot(tx - from.x, ty - from.y));
      intents.push({
        type: "ball",
        weapon: w.id,
        x0: from.x + Math.cos(ang) * 20,
        y0: from.y + Math.sin(ang) * 12,
        x1: from.x + Math.cos(ang) * dist,
        y1: from.y + Math.sin(ang) * dist,
        dur: Math.min(1.1, 0.3 + dist / 640),
        damage: w.damage,
        style: w.evolved ? "broadside" : "cannon",
      });
    }
    cds[row.id] = w.cd;
  }

  return intents;
}

/** Superlinear alive cap for survivors density. */
function maxAliveSurvivors(wave) {
  const w = Math.max(1, wave | 0);
  return Math.min(MAX_ALIVE_SURVIVORS, 8 + Math.floor(w * 2.2 + w * w * 0.08));
}

function survivorsWaveBudget(wave) {
  const w = Math.max(1, wave | 0);
  return Math.min(96, Math.round(8 + w * 4.2 + w * w * 0.35));
}

function survivorsSpawnGap(wave) {
  const w = Math.max(1, wave | 0);
  return Math.max(0.22, 0.95 - w * 0.05);
}

function survivorsSpawnBatch(wave) {
  const w = Math.max(1, wave | 0);
  return Math.min(6, 1 + Math.floor(w / 2));
}

/**
 * Horde plan with sea monsters mixed in after early waves.
 * @param {object} enemyTypes — combat ENEMY_TYPES (ships + monsters)
 */
function planSurvivorsWave(n, enemyTypes, rng = Math.random) {
  let budget = survivorsWaveBudget(n);
  const out = [];
  const types = enemyTypes || {};
  while (budget > 0 && out.length < 72) {
    const options = [{ id: "sloop", w: 7 }];
    if (n >= 2 && budget >= (types.brig?.cost || 2)) options.push({ id: "brig", w: 4 });
    if (n >= 2 && budget >= (SEA_MONSTERS.serpent.cost)) options.push({ id: "serpent", w: 3 });
    if (n >= 3 && budget >= (types.raider?.cost || 1)) options.push({ id: "raider", w: 5 });
    if (n >= 3 && budget >= (types.fireship?.cost || 2)) options.push({ id: "fireship", w: 2 });
    if (n >= 3 && budget >= SEA_MONSTERS.ray.cost) options.push({ id: "ray", w: 3 });
    if (n >= 4 && budget >= SEA_MONSTERS.siren.cost) options.push({ id: "siren", w: 2 });
    if (n >= 4 && budget >= (types.galleon?.cost || 4)) options.push({ id: "galleon", w: n >= 6 ? 3 : 1 });
    if (n >= 5 && budget >= (types.privateer?.cost || 3)) options.push({ id: "privateer", w: 2 });
    if (n >= 5 && budget >= SEA_MONSTERS.tentacle.cost) options.push({ id: "tentacle", w: 2 });
    if (n >= 6 && budget >= (types.frigate?.cost || 3)) options.push({ id: "frigate", w: 3 });
    if (n >= 6 && budget >= (types.prize?.cost || 3)) options.push({ id: "prize", w: 1 });
    if (n >= 7 && budget >= (types.wraith?.cost || 3)) options.push({ id: "wraith", w: 2 });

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
    const cost = types[pick.id]?.cost || SEA_MONSTERS[pick.id]?.cost || 1;
    out.push(pick.id);
    budget -= cost;
  }
  return out;
}

function bossForSurvivorsWave(n) {
  const w = n | 0;
  if (w < 5 || w % 5 !== 0) return null;
  if (w % 10 === 0) return "leviathan";
  if (w >= 15) return "dreadnought";
  if (w >= 10) return "blackgalleon";
  return "manowar";
}

function attractGems(gems, player, radius, dt) {
  if (!player || !gems) return;
  const r = radius || 56;
  for (const g of gems) {
    const dx = player.x - g.x;
    const dy = player.y - 8 - g.y;
    const d = Math.hypot(dx, dy);
    if (d < r && d > 1) {
      const pull = Math.min(520, 160 + (r - d) * 5) * dt;
      g.x += (dx / d) * pull;
      g.y += (dy / d) * pull;
    } else if (d <= 22) {
      // Snap into the hull once close — feels like a real survivors magnet.
      g.x = player.x;
      g.y = player.y - 8;
    }
  }
}

/** Vacuum every gem to the player (level-up / magnet overload juice). */
function vacuumGems(gems, player) {
  if (!player || !gems) return;
  for (const g of gems) {
    g.x = player.x + (Math.random() - 0.5) * 8;
    g.y = player.y - 8 + (Math.random() - 0.5) * 6;
  }
}

function mergeOverflowGems(gems, cap = MAX_XP_GEMS) {
  if (!gems || gems.length <= cap) return gems || [];
  const keep = gems.slice(0, cap - 1);
  let value = 0;
  for (let i = cap - 1; i < gems.length; i++) value += gems[i].value || 1;
  const last = gems[cap - 1] || gems[0];
  keep.push({ x: last.x, y: last.y, value: value + (last.value || 1), life: 20, kind: "xp" });
  return keep;
}

/**
 * Soft mem pressure budget for A8 / Soft. Shell can pass pressure 0–1.
 * Cuts alive / projectile / gem / FX caps before dropping input.
 */
function survivorsPerfBudget(pressure = 0) {
  const p = Math.max(0, Math.min(1, Number(pressure) || 0));
  return {
    maxAlive: Math.max(18, Math.round(MAX_ALIVE_SURVIVORS * (1 - p * 0.45))),
    maxProjectiles: Math.max(36, Math.round(MAX_PROJECTILES * (1 - p * 0.5))),
    maxGems: Math.max(28, Math.round(MAX_XP_GEMS * (1 - p * 0.4))),
    maxOrbit: Math.max(2, Math.round(6 * (1 - p * 0.6))),
    skipTrails: p >= 0.55,
    combatFps: p >= 0.35 ? 30 : 60,
  };
}

module.exports = {
  WEAPON_SLOT_MAX,
  PASSIVE_SLOT_MAX,
  WEAPON_LEVEL_MAX,
  XP_GEM_VALUE,
  MAX_PROJECTILES,
  MAX_XP_GEMS,
  MAX_ALIVE_SURVIVORS,
  WEAPONS,
  PASSIVES,
  EVOLUTIONS,
  SEA_MONSTERS,
  emptyBuild,
  weaponLevel,
  passiveLevel,
  cooldownMult,
  areaMult,
  damageBonus,
  magnetRadius,
  speedMult,
  luckFactor,
  xpToNextLevel,
  xpForEnemy,
  rollLevelOffers,
  applyLevelPick,
  scaledWeapon,
  tickWeapons,
  maxAliveSurvivors,
  survivorsWaveBudget,
  survivorsSpawnGap,
  survivorsSpawnBatch,
  planSurvivorsWave,
  bossForSurvivorsWave,
  attractGems,
  vacuumGems,
  mergeOverflowGems,
  survivorsPerfBudget,
};
