import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const Logic = require("../data/web/asterix/logic.js");
const C = Logic.CONST;

test("4-way movement normalizes diagonals and clamps cleanly inside arena walls", () => {
  const state = Logic.createInitialState({ pace: "classic", startLives: 3, seed: 101 });
  Logic.startRun(state);
  state.enemies = [];
  state.collectibles = [];

  // Diagonal input (1, 1) must travel at playerSpeed, not sqrt(2) * playerSpeed
  const startX = state.player.x;
  const startY = state.player.y;
  Logic.step(state, { axisX: 1, axisY: 1 }, 0.05);
  const moved = Math.hypot(state.player.x - startX, state.player.y - startY);
  const expected = Logic.PACES.classic.playerSpeed * 0.05;
  assert.ok(Math.abs(moved - expected) < 0.75, `expected normalized diagonal dist ~${expected}, got ${moved}`);

  // Drive hard into top-left corner and verify strict arena bounds
  for (let i = 0; i < 120; i += 1) {
    Logic.step(state, { axisX: -1, axisY: -1 }, 0.05);
  }
  assert.equal(state.player.x, C.ARENA_LEFT + C.PLAYER_MARGIN);
  assert.equal(state.player.y, C.ARENA_TOP + C.PLAYER_MARGIN);
});

test("collectible pickup scores with combo multiplier, advances Tier, and spawns bonus artifact", () => {
  const state = Logic.createInitialState({ pace: "classic", startLives: 3, seed: 202 });
  Logic.startRun(state);
  state.enemies = [];
  state.collectibles = [];

  // Place 6 relics right on the player sequentially to fill Tier 1 quota (6)
  let tierUpEvent = null;
  for (let i = 0; i < 6; i += 1) {
    state.collectibles.push({ id: 500 + i, kind: "relic", x: state.player.x, y: state.player.y, r: 12, age: 0, maxLife: 0 });
    const evs = Logic.step(state, {}, C.FIXED_DT * 2);
    const tu = evs.find((e) => e.type === "tier_up");
    if (tu) tierUpEvent = tu;
  }

  assert.ok(tierUpEvent, "collecting 6 Tier-1 relics triggers tier_up");
  assert.equal(state.tier, 2);
  assert.equal(state.combo, C.MAX_COMBO, "consecutive pickups escalate combo up to cap");
  assert.ok(state.score > 1000, "combo + tier bonus must increase score substantially");
  assert.ok(
    state.collectibles.some((c) => c.kind === "artifact"),
    "tier up immediately spawns a bonus artifact"
  );
});

test("telegraphing enemies are strictly non-lethal until telegraph timer expires", () => {
  const state = Logic.createInitialState({ pace: "classic", startLives: 3, seed: 303 });
  Logic.startRun(state);
  state.player.invulnTimer = 0;
  state.enemies = [
    {
      id: 900,
      kind: "bouncer",
      state: "telegraph",
      telegraphTimer: 0.5,
      telegraphTotal: 0.75,
      x: state.player.x,
      y: state.player.y,
      vx: 100,
      vy: 100,
      speed: 141,
      r: 9,
      age: 0,
      maxLife: 16,
      bounces: 0,
      grazeCd: 0,
      ricochetFlash: 0,
    },
  ];

  // Step 0.3s while still telegraphing on exact player position -> zero hits
  for (let i = 0; i < 10; i += 1) {
    const evs = Logic.step(state, {}, 0.03);
    assert.equal(evs.some((e) => e.type === "hit"), false);
  }
  assert.equal(state.lives, 3);
  assert.equal(state.phase, "playing");
});

test("prism grants Aegis Shield, second prism triggers Overcharge, and shield absorbs hit", () => {
  const state = Logic.createInitialState({ pace: "classic", startLives: 3, seed: 404 });
  Logic.startRun(state);
  state.enemies = [];
  state.collectibles = [];
  state.player.invulnTimer = 0;

  // First prism grants shield
  state.collectibles.push({ id: 10, kind: "prism", x: state.player.x, y: state.player.y, r: 15, age: 0, maxLife: 9 });
  let evs = Logic.step(state, {}, C.FIXED_DT * 2);
  assert.equal(state.player.shield, true);
  assert.ok(evs.some((e) => e.type === "pickup" && e.shieldGranted));

  // Second prism while shielded awards Overcharge bonus
  state.collectibles.push({ id: 11, kind: "prism", x: state.player.x, y: state.player.y, r: 15, age: 0, maxLife: 9 });
  evs = Logic.step(state, {}, C.FIXED_DT * 2);
  assert.ok(evs.some((e) => e.type === "pickup" && e.overcharge));

  // Active enemy collision consumes shield without losing a life
  state.enemies.push({
    id: 12,
    kind: "seeker",
    state: "active",
    telegraphTimer: 0,
    telegraphTotal: 0.75,
    x: state.player.x,
    y: state.player.y,
    vx: 0,
    vy: 0,
    speed: 120,
    angle: 0,
    r: 9,
    age: 0,
    maxLife: 13,
    bounces: 0,
    grazeCd: 0,
    ricochetFlash: 0,
  });
  evs = Logic.step(state, {}, C.FIXED_DT * 2);
  assert.ok(evs.some((e) => e.type === "shield_break"));
  assert.equal(state.player.shield, false);
  assert.equal(state.lives, 3);
  assert.ok(state.player.invulnTimer > 0.5, "shield break grants temporary invulnerability");
});

test("unshielded hit enters safe respawn with sanctuary clear and game_over at 0 lives", () => {
  const state = Logic.createInitialState({ pace: "classic", startLives: 3, seed: 505 });
  Logic.startRun(state);
  state.player.invulnTimer = 0;
  state.enemies = [
    {
      id: 20,
      kind: "bouncer",
      state: "active",
      telegraphTimer: 0,
      telegraphTotal: 0.75,
      x: C.CENTER_X,
      y: C.CENTER_Y,
      vx: 80,
      vy: 80,
      speed: 113,
      r: 9,
      age: 0,
      maxLife: 16,
      bounces: 0,
      grazeCd: 0,
      ricochetFlash: 0,
    },
  ];

  // First hit with 3 lives -> respawn phase with enemies pushed out of center sanctuary
  let evs = Logic.step(state, {}, C.FIXED_DT * 2);
  assert.ok(evs.some((e) => e.type === "hit" && !e.fatal));
  assert.equal(state.lives, 2);
  assert.equal(state.phase, "respawn");

  // Advance through respawn window -> returns to playing with invulnTimer
  for (let i = 0; i < 30; i += 1) {
    Logic.step(state, {}, 0.04);
  }
  assert.equal(state.phase, "playing");
  assert.ok(state.player.invulnTimer > 1.0);
  for (const e of state.enemies) {
    if (e.state === "active") {
      const d = Math.hypot(e.x - C.CENTER_X, e.y - C.CENTER_Y);
      assert.ok(d >= 120, `sanctuary clear keeps enemies away from center spawn (got ${d.toFixed(1)})`);
    }
  }

  // Hit on last life (1 LIFE mode) -> immediate game_over
  const sd = Logic.createInitialState({ pace: "classic", startLives: 1, seed: 506 });
  Logic.startRun(sd);
  sd.player.invulnTimer = 0;
  sd.enemies.push({
    id: 21,
    kind: "sweeper",
    state: "active",
    telegraphTimer: 0,
    telegraphTotal: 0.75,
    x: sd.player.x,
    y: sd.player.y,
    vx: 160,
    vy: 0,
    speed: 160,
    dir: 1,
    hw: 11,
    hh: 7,
    r: 11,
    age: 0,
    maxLife: 12,
    bounces: 0,
    grazeCd: 0,
    ricochetFlash: 0,
  });
  evs = Logic.step(sd, {}, C.FIXED_DT * 2);
  assert.ok(evs.some((e) => e.type === "game_over"));
  assert.equal(sd.lives, 0);
  assert.equal(sd.phase, "game_over");
});

test("entity counts stay strictly bounded across 120s high-tier Blitz runs on multiple seeds", () => {
  for (const seed of [17, 42, 999]) {
    const state = Logic.createInitialState({ pace: "blitz", startLives: 3, seed });
    Logic.startRun(state);
    state.tier = 7; // Max cap tier
    state.player.invulnTimer = 999; // Keep run alive for full 120s stress test

    for (let stepIdx = 0; stepIdx < 2400; stepIdx += 1) {
      const ang = stepIdx * 0.08;
      Logic.step(state, { axisX: Math.cos(ang), axisY: Math.sin(ang) }, 0.05);
      assert.ok(
        state.enemies.length <= C.MAX_ENEMIES_HARD,
        `seed ${seed}: enemies ${state.enemies.length} exceeded hard cap ${C.MAX_ENEMIES_HARD}`
      );
      assert.ok(
        state.collectibles.length <= C.MAX_COLLECTIBLES_HARD,
        `seed ${seed}: collectibles ${state.collectibles.length} exceeded hard cap ${C.MAX_COLLECTIBLES_HARD}`
      );
    }
    assert.ok(state.enemies.length >= 1, "active arena maintains enemy presence");
    assert.ok(state.collectibles.length >= 1, "active arena maintains collectibles");
  }
});

test("pause, resume, and returnToTitle follow single Phase state machine and Phaser 3.90 spark guard", () => {
  const state = Logic.createInitialState({ pace: "classic", startLives: 3, seed: 77 });
  assert.equal(state.phase, "title");
  Logic.startRun(state);
  assert.equal(state.phase, "playing");

  Logic.pauseGame(state);
  assert.equal(state.phase, "paused");
  Logic.resumeGame(state);
  assert.equal(state.phase, "playing");

  Logic.returnToTitle(state);
  assert.equal(state.phase, "title");

  const gamePath = fileURLToPath(new URL("../data/web/asterix/game.js", import.meta.url));
  const src = readFileSync(gamePath, "utf8");
  assert.equal(/\.ops\.speed\b/.test(src), false, "must use Phaser 3.90-safe HA.ascii.emitSparks helper");
});
