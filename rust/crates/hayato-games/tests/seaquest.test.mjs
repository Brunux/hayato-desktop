import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const Logic = require("../data/web/seaquest/logic.js");
const C = Logic.CONST;

test("submarine 4-way movement flips facing only on horizontal input and clamps ocean bounds", () => {
  const state = Logic.createInitialState({ mode: "standard", startLives: 3, seed: 101 });
  Logic.startRun(state);
  state.enemies = [];
  state.divers = [];
  assert.equal(state.player.facing, 1);

  Logic.step(state, { axisX: -1, axisY: 0 }, 0.05);
  assert.equal(state.player.facing, -1);

  Logic.step(state, { axisX: 0, axisY: 1 }, 0.05);
  assert.equal(state.player.facing, -1);

  for (let i = 0; i < 120; i += 1) {
    Logic.step(state, { axisX: -1, axisY: 1 }, 0.05);
  }
  assert.equal(state.player.x, C.SUB_MIN_X);
  assert.equal(state.player.y, C.SUB_MAX_Y);
});

test("player torpedo obeys cap/cooldown, destroys hostiles, intercepts enemy torpedoes, and never harms divers", () => {
  const state = Logic.createInitialState({ mode: "standard", startLives: 3, seed: 202 });
  Logic.startRun(state);
  state.enemies = [];
  state.divers = [];

  state.divers.push({
    id: 50,
    x: state.player.x + 55,
    y: state.player.y,
    baseY: state.player.y,
    vx: 0,
    dir: -1,
    hw: 12,
    hh: 8,
    age: 0,
    phase: 0,
  });
  state.enemies.push({
    id: 51,
    kind: "shark",
    x: state.player.x + 120,
    y: state.player.y,
    baseY: state.player.y,
    vx: 0,
    dir: -1,
    hw: 15,
    hh: 7,
    age: 0,
    phase: 0,
    weaveAmp: 0,
    fireCd: 0,
    muzzleFlash: 0,
    telegraph: 0,
  });

  assert.equal(Logic.firePlayerTorpedo(state, []), true);
  assert.equal(Logic.firePlayerTorpedo(state, []), false);

  let killed = false;
  for (let i = 0; i < 20; i += 1) {
    const evs = Logic.step(state, {}, 0.02);
    if (evs.some((e) => e.type === "enemy_killed" && e.kind === "shark")) killed = true;
  }
  assert.equal(killed, true, "torpedo destroys shark");
  assert.equal(state.divers.length, 1, "torpedo passes harmlessly through diver");
  assert.equal(state.hostilesSunk, 1);

  state.player.fireCd = 0;
  state.enemyTorpedoes.push({
    id: 52,
    x: state.player.x + 50,
    y: state.player.y + 1,
    vx: -200,
    dir: -1,
    hw: 8,
    hh: 4,
  });
  Logic.firePlayerTorpedo(state, []);
  let intercepted = false;
  for (let i = 0; i < 10; i += 1) {
    const evs = Logic.step(state, {}, 0.02);
    if (evs.some((e) => e.type === "torpedo_intercept")) intercepted = true;
  }
  assert.equal(intercepted, true, "player torpedo intercepts enemy torpedo");
});

test("oxygen depletion triggers clear life_lost(oxygen) and drops at most 1 carried diver", () => {
  const state = Logic.createInitialState({ mode: "standard", startLives: 3, seed: 303 });
  Logic.startRun(state);
  state.enemies = [];
  state.divers = [];
  state.carriedDivers = 3;
  state.oxygen = 0.5;
  state.player.shield = true; // Shield must NEVER block oxygen depletion!

  let lostEv = null;
  for (let i = 0; i < 15; i += 1) {
    const evs = Logic.step(state, {}, 0.05);
    const ev = evs.find((e) => e.type === "life_lost");
    if (ev) {
      lostEv = ev;
      break;
    }
  }

  assert.ok(lostEv, "running out of O2 triggers life_lost");
  assert.equal(lostEv.reason, "oxygen");
  assert.equal(state.lives, 2);
  assert.equal(state.carriedDivers, 2, "oxygen depletion drops 1 carried diver");
  assert.equal(state.phase, "respawn");
});

test("rescuing 6 divers and surfacing awards 2x full haul + O2 bonus, refills O2, and advances wave", () => {
  const state = Logic.createInitialState({ mode: "standard", startLives: 3, seed: 404 });
  Logic.startRun(state);
  state.enemies = [];
  state.divers = [];
  state.player.canSurface = true;

  for (let i = 0; i < 6; i += 1) {
    state.divers.push({
      id: 200 + i,
      x: state.player.x,
      y: state.player.y,
      baseY: state.player.y,
      vx: 0,
      dir: 1,
      hw: 12,
      hh: 8,
      age: 0,
      phase: 0,
    });
    Logic.step(state, {}, C.FIXED_DT * 2);
  }
  assert.equal(state.carriedDivers, 6);

  state.oxygen = 60;
  let sawSurfaceStart = false;
  let waveUpEv = null;
  for (let i = 0; i < 90; i += 1) {
    const evs = Logic.step(state, { axisY: state.phase === "playing" ? -1 : 0 }, 0.04);
    if (evs.some((e) => e.type === "surface_start" && e.fullHaul)) sawSurfaceStart = true;
    const wu = evs.find((e) => e.type === "wave_up");
    if (wu) {
      waveUpEv = wu;
      break;
    }
  }

  assert.equal(sawSurfaceStart, true);
  assert.ok(waveUpEv, "full 6/6 rescue triggers wave_up");
  assert.equal(state.wave, 2);
  assert.equal(state.unlockedWave, 2);
  assert.equal(state.carriedDivers, 0);
  assert.equal(state.rescuedTotal, 6);
  assert.ok(state.oxygen >= 99.0, `oxygen refilled to ~100% (got ${state.oxygen})`);
  assert.ok(state.score >= 600 + waveUpEv.o2Bonus, "full haul + O2 bonus awarded");
  assert.equal(state.player.canSurface, false, "must dive below re-arm depth before surfacing again");
});

test("partial haul (2 divers) banks safely, refills O2, and keeps current wave", () => {
  const state = Logic.createInitialState({ mode: "standard", startLives: 3, seed: 505 });
  Logic.startRun(state);
  state.enemies = [];
  state.divers = [];
  state.player.canSurface = true;
  state.carriedDivers = 2;
  state.oxygen = 40;

  let doneEv = null;
  for (let i = 0; i < 70; i += 1) {
    const evs = Logic.step(state, { axisY: state.phase === "playing" ? -1 : 0 }, 0.04);
    const ev = evs.find((e) => e.type === "surface_done");
    if (ev) {
      doneEv = ev;
      break;
    }
  }

  assert.ok(doneEv);
  assert.equal(doneEv.diversBanked, 2);
  assert.equal(state.wave, 1, "partial haul does not advance wave");
  assert.equal(state.carriedDivers, 0);
  assert.equal(state.rescuedTotal, 2);
  assert.equal(state.oxygen, C.O2_MAX);
  assert.equal(state.score, 100, "2 divers * 50 * wave 1 = 100");
});

test("Active Sonar slows enemy torpedoes by 50% and tags divers for +50 rescue bonus", () => {
  const state = Logic.createInitialState({ mode: "standard", startLives: 3, seed: 606 });
  Logic.startRun(state);
  state.enemies = [];
  state.divers = [
    {
      id: 300,
      x: state.player.x + 80,
      y: state.player.y,
      baseY: state.player.y,
      vx: 0,
      dir: 1,
      hw: 12,
      hh: 8,
      age: 0,
      phase: 0,
      pingedTimer: 0,
    },
  ];
  const torp = {
    id: 301,
    x: 800,
    y: 342,
    vx: -200,
    dir: -1,
    hw: 8,
    hh: 4,
  };
  state.enemyTorpedoes = [torp];

  const evs = Logic.step(state, { sonar: true }, 0.05);
  assert.ok(evs.some((e) => e.type === "sonar_pulse" && e.diversPinged === 1 && e.torpsSlowed === 1));
  assert.ok(state.sonarCd > 4.0);
  assert.ok(state.sonarSlowTimer > 2.0);
  // 200 px/s * 0.5 slow * 0.05s = 5px moved west
  assert.ok(Math.abs(torp.x - 795) < 0.6, `sonar should halve enemy torpedo speed (got ${torp.x})`);

  // Rescuing pinged diver awards +50 SONAR_DIVER_BONUS
  state.divers[0].x = state.player.x;
  const rEvs = Logic.step(state, {}, C.FIXED_DT * 2);
  assert.ok(rEvs.some((e) => e.type === "diver_rescued" && e.pingBonus === C.SONAR_DIVER_BONUS));
  assert.equal(state.score, C.SONAR_DIVER_BONUS);
});

test("tactical exploit chips [TWIN], [O2+], and [SHD] work cleanly and shield absorbs hits with radial shockwave", () => {
  const state = Logic.createInitialState({ mode: "standard", startLives: 3, seed: 707 });
  Logic.startRun(state);
  state.enemies = [];
  state.divers = [];
  state.player.invulnTimer = 0;

  // [TWIN] fires 2 staggered bolts
  Logic.spawnDrop(state, state.player.x, state.player.y, "twin");
  let evs = Logic.step(state, {}, C.FIXED_DT * 2);
  assert.ok(evs.some((e) => e.type === "drop_collect" && e.kind === "twin"));
  assert.ok(state.twinTimer > 9.5);
  assert.equal(Logic.firePlayerTorpedo(state, []), true);
  assert.equal(state.playerTorpedoes.length, 2, "TWIN should fire 2 stacked bolts");

  // [O2+] refills +30% oxygen
  state.oxygen = 50;
  Logic.spawnDrop(state, state.player.x, state.player.y, "o2");
  evs = Logic.step(state, {}, C.FIXED_DT * 2);
  assert.ok(evs.some((e) => e.type === "drop_collect" && e.kind === "o2"));
  assert.ok(state.oxygen >= 79.0 && state.oxygen <= 80.5);

  // [SHD] arms hull shield and absorbs torpedo hit + clears nearby enemy torpedoes without losing a life
  state.playerTorpedoes = [];
  Logic.spawnDrop(state, state.player.x, state.player.y, "shd");
  evs = Logic.step(state, {}, C.FIXED_DT * 2);
  assert.equal(state.player.shield, true);

  state.enemyTorpedoes = [
    { id: 400, x: state.player.x, y: state.player.y, vx: -100, dir: -1, hw: 8, hh: 4 },
    { id: 401, x: state.player.x + 60, y: state.player.y, vx: -100, dir: -1, hw: 8, hh: 4 },
  ];
  evs = Logic.step(state, {}, C.FIXED_DT * 2);
  assert.ok(evs.some((e) => e.type === "shield_break" && e.clearedTorps >= 1));
  assert.equal(state.player.shield, false);
  assert.equal(state.lives, 3, "shield must prevent life loss");
  assert.equal(state.enemyTorpedoes.length, 0, "shockwave clears nearby enemy torpedoes");
});

test("Wave Checkpoint Continuation snapshots waveStartScore on wave_up and restores cleanly on continueWave", () => {
  const state = Logic.createInitialState({ mode: "standard", startLives: 1, seed: 808 });
  Logic.startRun(state);
  state.enemies = [];
  state.divers = [];
  state.player.canSurface = true;
  state.carriedDivers = 6;
  state.oxygen = 60;

  for (let i = 0; i < 90; i += 1) {
    Logic.step(state, { axisY: state.phase === "playing" ? -1 : 0 }, 0.04);
    if (state.wave === 2) break;
  }
  assert.equal(state.wave, 2);
  const chkpt = state.waveStartScore;
  assert.ok(chkpt > 0);

  // Earn extra score in Wave 2 then die
  state.score += 500;
  state.player.invulnTimer = 0;
  state.enemies = [
    {
      id: 500,
      kind: "shark",
      x: state.player.x,
      y: state.player.y,
      baseY: state.player.y,
      vx: 0,
      dir: -1,
      hw: 15,
      hh: 7,
      age: 0,
      phase: 0,
      weaveAmp: 0,
      fireCd: 0,
      muzzleFlash: 0,
      telegraph: 0,
      taggedTimer: 0,
    },
  ];
  Logic.step(state, {}, C.FIXED_DT * 2);
  assert.equal(state.phase, "game_over");

  const evs = Logic.continueWave(state);
  assert.ok(evs.some((e) => e.type === "wave_continued" && e.wave === 2));
  assert.equal(state.phase, "playing");
  assert.equal(state.wave, 2);
  assert.equal(state.score, chkpt);
  assert.equal(state.lives, 1);
  assert.equal(state.oxygen, C.O2_MAX);
  assert.ok(state.player.invulnTimer >= 1.9);
});

test("entity caps stay strictly bounded across 120s high-wave Deep Sea runs, zero raw hex, and Phaser 3.90 spark guard holds", () => {
  for (const seed of [19, 88, 777]) {
    const state = Logic.createInitialState({ mode: "deep_sea", startLives: 3, seed });
    Logic.startRun(state);
    state.wave = 5;
    state.player.invulnTimer = 999;

    for (let stepIdx = 0; stepIdx < 2400; stepIdx += 1) {
      state.oxygen = 80;
      const fire = stepIdx % 5 === 0;
      const sonar = stepIdx % 100 === 0;
      Logic.step(state, { axisX: Math.sin(stepIdx * 0.07), axisY: Math.cos(stepIdx * 0.05), fire, sonar }, 0.05);
      assert.ok(state.enemies.length <= C.MAX_ENEMIES);
      assert.ok(state.divers.length <= C.MAX_DIVERS);
      assert.ok(state.drops.length <= C.MAX_DROPS);
      assert.ok(state.playerTorpedoes.length <= C.MAX_PLAYER_TORPEDOES);
      assert.ok(state.enemyTorpedoes.length <= C.MAX_ENEMY_TORPEDOES);
    }
  }

  const gamePath = fileURLToPath(new URL("../data/web/seaquest/game.js", import.meta.url));
  const src = readFileSync(gamePath, "utf8");
  assert.equal(/\.ops\.speed\b/.test(src), false, "must use Phaser 3.90-safe HA.ascii.emitSparks helper");
  assert.equal(/#[0-9a-fA-F]{3,6}\b/.test(src), false, "seaquest/game.js must derive all colors from theme tokens");
});
