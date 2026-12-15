"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const s = require("../src/idle-survivors");
const c = require("../src/idle-combat");

test("starter build has a deck cannon and levels need rising XP", () => {
  const build = s.emptyBuild();
  assert.equal(build.weapons[0].id, "cannon");
  assert.ok(s.xpToNextLevel(5) > s.xpToNextLevel(1));
});

test("level offers are unique draft-of-3 and apply weapon / passive / evolve", () => {
  let build = s.emptyBuild();
  const offers = s.rollLevelOffers(build, () => 0.1, 3);
  assert.ok(offers.length >= 1 && offers.length <= 3);
  const ids = new Set(offers.map((o) => `${o.kind}:${o.id}`));
  assert.equal(ids.size, offers.length);

  const cutlass = { kind: "weapon", id: "cutlass", title: "Cutlass", blurb: "x" };
  build = s.applyLevelPick(build, cutlass).build;
  assert.ok(build.weapons.some((w) => w.id === "cutlass"));

  const ribs = { kind: "passive", id: "ribs", title: "Ribs", blurb: "x" };
  const stacked = s.applyLevelPick(build, ribs);
  assert.equal(stacked.build.passives.ribs, 1);
  assert.equal(stacked.maxHpBonus, 2);

  // Evolve cutlass + ribs → ghostblade
  const evo = s.applyLevelPick(stacked.build, {
    kind: "evolve",
    id: "ghostblade",
    from: "cutlass",
    title: "Ghost",
    blurb: "x",
  });
  assert.ok(evo.build.weapons.some((w) => w.id === "ghostblade"));
  assert.ok(!evo.build.weapons.some((w) => w.id === "cutlass"));
});

test("tickWeapons auto-fires cannon projectiles toward a nearby foe", () => {
  const build = s.emptyBuild();
  build.cds.cannon = 0;
  const player = { x: 100, y: 100, heading: 0, bob: 0 };
  const enemies = [{ id: 1, x: 220, y: 100, sinking: 0 }];
  const intents = s.tickWeapons(build, player, enemies, 0.05, () => 0);
  assert.ok(intents.some((i) => i.type === "ball" || i.type === "pierce" || i.type === "homing"));
  assert.ok(build.cds.cannon > 0);
});

test("survivors waves mix sea monsters and combat registers them", () => {
  assert.ok(c.ENEMY_TYPES.serpent.monster);
  assert.ok(c.ENEMY_TYPES.leviathan.boss);
  const seen = new Set();
  for (let i = 0; i < 60; i++) {
    for (const id of c.planWave(6)) seen.add(id);
  }
  assert.ok(seen.has("serpent") || seen.has("siren") || seen.has("tentacle"));
  assert.ok(c.xpForEnemy("serpent", c.ENEMY_TYPES) >= 2);
});

test("gem magnet pulls and overflow merges under the gem cap", () => {
  const gems = [];
  for (let i = 0; i < s.MAX_XP_GEMS + 10; i++) gems.push({ x: i, y: 0, value: 1, life: 10, kind: "xp" });
  const merged = s.mergeOverflowGems(gems, s.MAX_XP_GEMS);
  assert.ok(merged.length <= s.MAX_XP_GEMS);
  const player = { x: 50, y: 0 };
  const near = [{ x: 70, y: 0, value: 1, life: 10, kind: "xp" }];
  s.attractGems(near, player, 80, 0.5);
  assert.ok(near[0].x < 70);
});

test("vacuum snaps gems to the flagship and perf budget tightens under pressure", () => {
  const player = { x: 100, y: 200 };
  const gems = [
    { x: 10, y: 10, value: 1, life: 10, kind: "xp" },
    { x: 400, y: 400, value: 2, life: 10, kind: "xp" },
  ];
  s.vacuumGems(gems, player);
  assert.ok(Math.abs(gems[0].x - 100) < 6);
  assert.ok(Math.abs(gems[1].y - 192) < 10);

  const soft = s.survivorsPerfBudget(0.6);
  const full = s.survivorsPerfBudget(0);
  assert.ok(soft.maxAlive < full.maxAlive);
  assert.ok(soft.maxProjectiles < full.maxProjectiles);
  assert.equal(soft.combatFps, 30);
  assert.equal(full.combatFps, 60);
  assert.equal(soft.skipTrails, true);
});

test("early XP levels stay snappy and combat still exports polish helpers", () => {
  assert.ok(s.xpToNextLevel(2) <= 10);
  assert.ok(s.xpToNextLevel(12) > s.xpToNextLevel(5));
  assert.equal(typeof c.vacuumGems, "function");
  assert.equal(typeof c.survivorsPerfBudget, "function");
});

test("deck mortar lobs splash shells and evolves into bombard with might", () => {
  assert.equal(s.WEAPONS.mortar.kind, "lob");
  assert.ok(s.WEAPONS.mortar.splash > 40);
  assert.equal(s.WEAPONS.bombard.kind, "lob");
  assert.ok(s.EVOLUTIONS.some((e) => e.weapon === "mortar" && e.into === "bombard"));

  let build = s.emptyBuild();
  build = s.applyLevelPick(build, { kind: "weapon", id: "mortar", title: "Mortar", blurb: "x" }).build;
  build = s.applyLevelPick(build, { kind: "passive", id: "might", title: "Might", blurb: "x" }).build;
  const evo = s.applyLevelPick(build, {
    kind: "evolve",
    id: "bombard",
    from: "mortar",
    title: "Bombard",
    blurb: "x",
  });
  assert.ok(evo.build.weapons.some((w) => w.id === "bombard"));
  assert.ok(!evo.build.weapons.some((w) => w.id === "mortar"));

  const withMortar = s.emptyBuild();
  withMortar.weapons = [{ id: "mortar", level: 1 }];
  withMortar.cds = { mortar: 0 };
  const player = { x: 100, y: 100, heading: 0, bob: 0 };
  const enemies = [{ id: 1, x: 260, y: 120, sinking: 0 }];
  const intents = s.tickWeapons(withMortar, player, enemies, 0.05, () => 0.2);
  const lob = intents.find((i) => i.weapon === "mortar");
  assert.ok(lob);
  assert.equal(lob.type, "ball");
  assert.ok(lob.splash > 40);
  assert.ok(lob.arcBoost >= 2);
});

test("manta rays mix into mid waves and combat registers the type", () => {
  assert.ok(c.ENEMY_TYPES.ray.monster);
  assert.equal(c.ENEMY_TYPES.ray.id, "ray");
  const seen = new Set();
  for (let i = 0; i < 80; i++) {
    for (const id of c.planWave(4)) seen.add(id);
  }
  assert.ok(seen.has("ray"));
});
