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

  const startX = state.player.x;
  const startY = state.player.y;
  Logic.step(state, { axisX: 1, axisY: 1 }, 0.05);
  const moved = Math.hypot(state.player.x - startX, state.player.y - startY);
  const expected = Logic.PACES.classic.playerSpeed * 0.05;
  assert.ok(Math.abs(moved - expected) < 0.75, `expected normalized diagonal dist ~${expected}, got ${moved}`);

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
      lastBlinkGrazeSeq: -1,
      ricochetFlash: 0,
    },
  ];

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

  state.collectibles.push({ id: 10, kind: "prism", x: state.player.x, y: state.player.y, r: 15, age: 0, maxLife: 9 });
  let evs = Logic.step(state, {}, C.FIXED_DT * 2);
  assert.equal(state.player.shield, true);
  assert.ok(evs.some((e) => e.type === "pickup" && e.shieldGranted));

  state.collectibles.push({ id: 11, kind: "prism", x: state.player.x, y: state.player.y, r: 15, age: 0, maxLife: 9 });
  evs = Logic.step(state, {}, C.FIXED_DT * 2);
  assert.ok(evs.some((e) => e.type === "pickup" && e.overcharge));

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
    lastBlinkGrazeSeq: -1,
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
      lastBlinkGrazeSeq: -1,
      ricochetFlash: 0,
    },
  ];

  let evs = Logic.step(state, {}, C.FIXED_DT * 2);
  assert.ok(evs.some((e) => e.type === "hit" && !e.fatal));
  assert.equal(state.lives, 2);
  assert.equal(state.phase, "respawn");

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
    lastBlinkGrazeSeq: -1,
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
    state.tier = 7;
    state.player.invulnTimer = 999;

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

test("Phase Blink grants invulnerability, triggers Phantom Graze, and refunds cooldown on pickup", () => {
  const state = Logic.createInitialState({ pace: "classic", startLives: 3, seed: 616 });
  Logic.startRun(state);
  state.player.invulnTimer = 0;
  state.collectibles = [];
  state.enemies = [
    {
      id: 700,
      kind: "bouncer",
      state: "active",
      telegraphTimer: 0,
      telegraphTotal: 0.75,
      x: state.player.x + 24,
      y: state.player.y,
      vx: 0,
      vy: 0,
      speed: 120,
      r: 9,
      age: 0,
      maxLife: 16,
      bounces: 0,
      grazeCd: 0,
      lastBlinkGrazeSeq: -1,
      ricochetFlash: 0,
    },
  ];

  // Blink straight through the active bouncer -> zero hit, phantom_graze +50 awarded
  const evs = Logic.step(state, { axisX: 1, axisY: 0, blink: true }, 0.05);
  assert.ok(evs.some((e) => e.type === "blink_start"));
  assert.ok(evs.some((e) => e.type === "phantom_graze" && e.points === C.PHANTOM_GRAZE_POINTS));
  assert.equal(state.lives, 3, "blinking through daemon must remain invulnerable");
  assert.equal(state.phantomGrazeCount, 1);

  // Collecting a relic refunds BLINK_REFUND_SEC off blinkCooldown
  const cdBefore = state.player.blinkCooldown;
  state.collectibles.push({ id: 701, kind: "relic", x: state.player.x, y: state.player.y, r: 12, age: 0, maxLife: 0 });
  Logic.step(state, {}, C.FIXED_DT * 2);
  assert.ok(state.player.blinkCooldown <= cdBefore - C.BLINK_REFUND_SEC + 0.05);
});

test("tactical drops [EMP], [MAG], and [FRZ] execute bounded arena exploits cleanly", () => {
  const state = Logic.createInitialState({ pace: "classic", startLives: 3, seed: 717 });
  Logic.startRun(state);
  state.collectibles = [];
  state.enemies = [
    {
      id: 800,
      kind: "sweeper",
      state: "active",
      telegraphTimer: 0,
      telegraphTotal: 0.75,
      x: state.player.x + 80,
      y: state.player.y,
      vx: 150,
      vy: 0,
      speed: 150,
      dir: 1,
      hw: 11,
      hh: 7,
      r: 11,
      age: 0,
      maxLife: 12,
      bounces: 0,
      grazeCd: 0,
      lastBlinkGrazeSeq: -1,
      ricochetFlash: 0,
    },
    {
      id: 801,
      kind: "bouncer",
      state: "active",
      telegraphTimer: 0,
      telegraphTotal: 0.75,
      x: state.player.x - 100,
      y: state.player.y,
      vx: 0,
      vy: 0,
      speed: 120,
      r: 9,
      age: 0,
      maxLife: 16,
      bounces: 0,
      grazeCd: 0,
      lastBlinkGrazeSeq: -1,
      ricochetFlash: 0,
    },
  ];

  // [EMP] purges both active daemons within r=260 and awards chained shards (75 + 150 = 225)
  state.collectibles.push({ id: 810, kind: "emp", x: state.player.x, y: state.player.y, r: 15, age: 0, maxLife: 10 });
  let evs = Logic.step(state, {}, C.FIXED_DT * 2);
  const empEv = evs.find((e) => e.type === "emp_blast");
  assert.ok(empEv);
  assert.equal(empEv.count, 2);
  assert.equal(empEv.totalPoints, 225);
  assert.equal(state.enemies.length, 0);

  // [MAG] enables 8.0s wide magnetism
  state.collectibles.push({ id: 811, kind: "mag", x: state.player.x, y: state.player.y, r: 15, age: 0, maxLife: 10 });
  evs = Logic.step(state, {}, C.FIXED_DT * 2);
  assert.ok(evs.some((e) => e.type === "mag_start"));
  assert.ok(state.magTimer > 7.5);

  // [FRZ] slows active daemons by 50%
  state.collectibles.push({ id: 812, kind: "frz", x: state.player.x, y: state.player.y, r: 15, age: 0, maxLife: 10 });
  evs = Logic.step(state, {}, C.FIXED_DT * 2);
  assert.ok(evs.some((e) => e.type === "frz_start"));
  assert.ok(state.frzTimer > 5.5);

  const testSw = {
    id: 820,
    kind: "sweeper",
    state: "active",
    telegraphTimer: 0,
    telegraphTotal: 0.75,
    x: 200,
    y: 90,
    vx: 200,
    vy: 0,
    speed: 200,
    dir: 1,
    hw: 11,
    hh: 7,
    r: 11,
    age: 0,
    maxLife: 12,
    bounces: 0,
    grazeCd: 0,
    lastBlinkGrazeSeq: -1,
    ricochetFlash: 0,
  };
  state.enemies = [testSw];
  Logic.step(state, {}, 0.05);
  // 200 px/s * 0.5 FRZ * 0.05s = 5 px
  assert.ok(Math.abs(testSw.x - 205) < 0.6, `FRZ should halve sweeper movement (got ${testSw.x})`);
});

test("Tier Checkpoint Continuation snapshots tierStartScore on tier_up and restores cleanly on continueTier", () => {
  const state = Logic.createInitialState({ pace: "classic", startLives: 1, seed: 818 });
  Logic.startRun(state);
  state.enemies = [];
  state.collectibles = [];

  for (let i = 0; i < 6; i += 1) {
    state.collectibles.push({ id: 900 + i, kind: "relic", x: state.player.x, y: state.player.y, r: 12, age: 0, maxLife: 0 });
    Logic.step(state, {}, C.FIXED_DT * 2);
  }
  assert.equal(state.tier, 2);
  assert.equal(state.unlockedTier, 2);
  const chkpt = state.tierStartScore;
  assert.ok(chkpt > 0);

  // Earn extra points in Tier 2 then die
  state.score += 700;
  state.player.invulnTimer = 0;
  state.enemies = [
    {
      id: 950,
      kind: "bouncer",
      state: "active",
      telegraphTimer: 0,
      telegraphTotal: 0.75,
      x: state.player.x,
      y: state.player.y,
      vx: 0,
      vy: 0,
      speed: 120,
      r: 9,
      age: 0,
      maxLife: 16,
      bounces: 0,
      grazeCd: 0,
      lastBlinkGrazeSeq: -1,
      ricochetFlash: 0,
    },
  ];
  Logic.step(state, {}, C.FIXED_DT * 2);
  assert.equal(state.phase, "game_over");

  // Continue restores Tier 2 with score rolled back to checkpoint
  const evs = Logic.continueTier(state);
  assert.ok(evs.some((e) => e.type === "tier_continue" && e.tier === 2));
  assert.equal(state.phase, "playing");
  assert.equal(state.tier, 2);
  assert.equal(state.score, chkpt);
  assert.equal(state.lives, 1);
  assert.ok(state.player.invulnTimer >= 1.9);
});

test("pause, resume, and returnToTitle follow single Phase state machine, zero raw hex, and Phaser 3.90 spark guard", () => {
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
  assert.equal(/#[0-9a-fA-F]{3,6}\b/.test(src), false, "asterix/game.js must derive all colors from theme tokens");
});
