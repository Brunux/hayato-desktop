import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const __dirname = path.dirname(fileURLToPath(import.meta.url));
const Logic = require("../data/web/freeway/logic.js");
const C = Logic.CONST;

test("10-lane geometry separates westbound, safe center median, and eastbound traffic", () => {
  assert.equal(Logic.LANE_SPECS.length, 10);
  const west = Logic.LANE_SPECS.filter((l) => l.dir === -1);
  const east = Logic.LANE_SPECS.filter((l) => l.dir === 1);
  assert.equal(west.length, 5);
  assert.equal(east.length, 5);

  const pHalfH = C.PLAYER_HIT_H * 0.5;
  assert.ok(C.CENTER_Y - pHalfH > C.MEDIAN_TOP);
  assert.ok(C.CENTER_Y + pHalfH < C.MEDIAN_BOTTOM);
});

test("reaching north curb scores a crossing, increments streak, and resets to start curb", () => {
  const state = Logic.createInitialState({ duration: 90, traffic: "normal", seed: 101 });
  Logic.startRound(state);
  for (const lane of state.lanes) lane.vehicles.length = 0;

  let crossed = false;
  for (let i = 0; i < 300; i += 1) {
    const evs = Logic.step(state, { axisY: -1 }, 1 / 60);
    if (evs.some((e) => e.type === "crossing")) {
      crossed = true;
      break;
    }
  }
  assert.equal(crossed, true, "holding Up should reach North Finish Curb");
  assert.equal(state.crossings, 1);
  assert.equal(state.streak, 1);
  assert.equal(state.best, 1);

  for (let i = 0; i < 20; i += 1) {
    Logic.step(state, {}, 1 / 60);
  }
  assert.equal(state.player.y, C.PLAYER_START_Y);
});

test("collision resets player to south curb, clears streak, and grants invulnerability grace", () => {
  const state = Logic.createInitialState({ duration: 90, traffic: "normal", seed: 202 });
  Logic.startRound(state);
  state.streak = 3;

  const lane = state.lanes[9];
  const car = lane.vehicles[0];
  car.x = C.CENTER_X;
  state.player.y = lane.spec.centerY;

  const evs = Logic.step(state, {}, 1 / 60);
  assert.ok(evs.some((e) => e.type === "collision"));
  assert.equal(state.hits, 1);
  assert.equal(state.streak, 0);
  assert.equal(state.player.y, C.PLAYER_START_Y);
  assert.ok(state.player.invulnTimer > 0.25);
  assert.ok(state.player.stunTimer > 0.05);
});

test("near-miss graze emits near_miss without triggering collision and refunds dash cooldown", () => {
  const state = Logic.createInitialState({ duration: 90, traffic: "normal", seed: 303 });
  Logic.startRound(state);
  for (const lane of state.lanes) lane.vehicles.length = 0;

  const lane = state.lanes[9];
  const spec = Logic.VEHICLE_SPECS.coupe;
  const halfSum = C.PLAYER_HIT_W * 0.5 + spec.hitW * 0.5;
  lane.vehicles.push({
    id: 999,
    laneIndex: 9,
    kind: "coupe",
    dir: 1,
    x: C.CENTER_X + halfSum + 6,
    y: lane.spec.centerY,
    w: spec.w,
    h: spec.h,
    hitW: spec.hitW,
    hitH: spec.hitH,
    role: spec.role,
    nearMissed: false,
  });
  state.player.y = lane.spec.centerY;
  state.player.dashCooldown = 1.5;

  const evs = Logic.step(state, {}, 1 / 60);
  assert.ok(evs.some((e) => e.type === "near_miss"));
  assert.equal(state.nearMisses, 1);
  assert.equal(state.hits, 0);
  assert.ok(state.player.dashCooldown < 1.0, "near miss should refund 0.6s of dash cooldown");
});

test("passable-gap invariant holds across full 120s RUSH runs on multiple seeds", () => {
  for (const seed of [11, 77, 4242]) {
    const state = Logic.createInitialState({ duration: 120, traffic: "rush", seed });
    Logic.startRound(state);

    let sawEscalation = false;
    let sawCountdown = false;

    for (let tick = 0; tick < 120 * 30 + 60; tick += 1) {
      const evs = Logic.step(state, {}, 1 / 30);
      if (evs.some((e) => e.type === "countdown_tick")) sawCountdown = true;
      if (state.escalation > 0.5) sawEscalation = true;

      if (tick % 30 === 0 && state.phase === "playing") {
        for (const lane of state.lanes) {
          const spd = Logic.laneSpeed(lane.spec, state.config.traffic, state.escalation);
          const minGap = Logic.minGapForSpeed(spd);
          for (let i = 0; i < lane.vehicles.length; i += 1) {
            for (let j = i + 1; j < lane.vehicles.length; j += 1) {
              const a = lane.vehicles[i];
              const b = lane.vehicles[j];
              const gap = Logic.circularBumperGap(a.x, a.w, b.x, b.w);
              assert.ok(
                gap >= minGap - 1,
                `seed=${seed} lane=${lane.spec.index} gap=${gap.toFixed(1)} < minGap=${minGap}`
              );
            }
          }
        }
      }

      if (state.phase === "round_over") break;
    }

    assert.equal(state.phase, "round_over");
    assert.equal(sawEscalation, true);
    assert.equal(sawCountdown, true);
  }
});

test("pause, resume, and returnToTitle follow single Phase state machine cleanly", () => {
  const state = Logic.createInitialState({ duration: 60, traffic: "normal", seed: 5 });
  assert.equal(state.phase, "title");
  Logic.startRound(state);
  assert.equal(state.phase, "playing");

  const tBefore = state.timeRemaining;
  Logic.pauseGame(state);
  assert.equal(state.phase, "paused");
  assert.equal(state.resumePhase, "playing");
  Logic.step(state, { axisY: -1 }, 0.05);
  assert.equal(state.timeRemaining, tBefore, "clock must stay frozen while paused");

  Logic.resumeGame(state);
  assert.equal(state.phase, "playing");
  Logic.returnToTitle(state);
  assert.equal(state.phase, "title");
});

test("lateral sidestep weave clamps cleanly to road bounds and nice -20 phase dash grants vehicle invulnerability", () => {
  const state = Logic.createInitialState({ duration: 90, traffic: "normal", seed: 515 });
  Logic.startRound(state);
  for (const lane of state.lanes) lane.vehicles.length = 0;

  // Move left and right smoothly
  const startX = state.player.x;
  for (let i = 0; i < 30; i += 1) {
    Logic.step(state, { axisX: -1 }, 1 / 60);
  }
  assert.ok(state.player.x < startX - 50, "lateral left weave should move runner left");

  for (let i = 0; i < 240; i += 1) {
    Logic.step(state, { axisX: 1 }, 1 / 60);
  }
  assert.equal(state.player.x, C.PLAYER_MAX_X, "lateral weave must clamp at PLAYER_MAX_X");

  // Place a bus directly on runner and trigger `nice -20` phase dash -> zero collision, phase near_miss awarded
  const lane = state.lanes[9];
  const spec = Logic.VEHICLE_SPECS.sedan;
  state.player.x = C.CENTER_X;
  state.player.y = lane.spec.centerY;
  lane.vehicles.push({
    id: 777,
    laneIndex: 9,
    kind: "sedan",
    dir: 1,
    x: C.CENTER_X,
    y: lane.spec.centerY,
    w: spec.w,
    h: spec.h,
    hitW: spec.hitW,
    hitH: spec.hitH,
    role: spec.role,
    nearMissed: false,
  });

  const evs = Logic.step(state, { axisY: -1, dash: true }, 1 / 60);
  assert.ok(evs.some((e) => e.type === "phase_dash"), "Space should trigger phase_dash");
  assert.equal(state.hits, 0, "phasing through a bus must not collide");
  assert.ok(evs.some((e) => e.type === "near_miss" && e.phased), "phasing through a bus awards phased near_miss");
  assert.ok(state.player.dashCooldown > 1.0, "dash cooldown must engage");
});

test("[KEY] and [SLP] pickups stay bounded, boost score multiplier, and slow bus safely", () => {
  const state = Logic.createInitialState({ duration: 90, traffic: "normal", seed: 808 });
  Logic.startRound(state);
  for (const lane of state.lanes) lane.vehicles.length = 0;

  // Inject [KEY] and [SLP] directly at runner position to verify collection & effects
  state.pickups = [
    { id: 1, kind: "key", laneIndex: 9, x: state.player.x, y: state.player.y, ttl: 10, maxTtl: 10 },
  ];
  let evs = Logic.step(state, {}, 1 / 60);
  assert.ok(evs.some((e) => e.type === "pickup_collect" && e.kind === "key"));
  assert.equal(state.keyMult, 2);
  assert.ok(state.score >= C.KEY_POINTS * 2);

  state.pickups = [
    { id: 2, kind: "slp", laneIndex: 9, x: state.player.x, y: state.player.y, ttl: 10, maxTtl: 10 },
  ];
  evs = Logic.step(state, {}, 1 / 60);
  assert.ok(evs.some((e) => e.type === "pickup_collect" && e.kind === "slp"));
  assert.ok(state.slpTimer > 5.5);

  const normalSpd = Logic.laneSpeed(Logic.LANE_SPECS[4], "normal", 0.5, false);
  const slpSpd = Logic.laneSpeed(Logic.LANE_SPECS[4], "normal", 0.5, true);
  assert.ok(Math.abs(slpSpd - normalSpd * C.SLP_SPEED_MULT) < 0.01, "SLP must throttle traffic by 32%");

  // Run 30s and confirm pickups never exceed MAX_PICKUPS
  for (let i = 0; i < 30 * 30; i += 1) {
    Logic.step(state, {}, 1 / 30);
    assert.ok(state.pickups.length <= C.MAX_PICKUPS);
  }
});

test("SECTORS mode clears after 3 crossings, unlocks next sector, and continueSector rolls back cleanly", () => {
  const state = Logic.createInitialState({ mode: "sectors", traffic: "normal", seed: 909 });
  Logic.startRound(state);
  assert.equal(state.sector, 1);
  assert.equal(state.lives, C.SECTOR_LIVES);

  for (const lane of state.lanes) lane.vehicles.length = 0;

  // Cross 3 times to clear Sector 1
  for (let c = 0; c < C.SECTOR_CROSSINGS; c += 1) {
    state.player.y = C.FINISH_Y + 2;
    Logic.step(state, { axisY: -1 }, 1 / 60);
    if (state.phase === "playing") {
      for (let w = 0; w < 20; w += 1) Logic.step(state, {}, 1 / 60);
    }
  }
  assert.equal(state.phase, "sector_clear");
  assert.equal(state.unlockedSector, 2);
  const sector1ClearScore = state.score;
  assert.ok(sector1ClearScore > 0);

  // Advance to Sector 2 -> checkpoint snapshots score
  Logic.advanceSector(state);
  assert.equal(state.phase, "playing");
  assert.equal(state.sector, 2);
  assert.equal(state.sectorStartScore, sector1ClearScore);

  // Earn extra points in Sector 2 then lose all 3 lives -> round_over
  state.score += 450;
  for (let hit = 0; hit < C.SECTOR_LIVES; hit += 1) {
    state.player.invulnTimer = 0;
    state.player.stunTimer = 0;
    state.player.y = state.lanes[9].spec.centerY;
    state.lanes[9].vehicles[0].x = state.player.x;
    Logic.step(state, {}, 1 / 60);
  }
  assert.equal(state.phase, "round_over");
  assert.equal(state.roundOverReason, "out_of_lives");

  // Continue Sector 2 -> resumes on Sector 2 with score rolled back to sectorStartScore
  Logic.continueSector(state);
  assert.equal(state.phase, "playing");
  assert.equal(state.sector, 2);
  assert.equal(state.lives, C.SECTOR_LIVES);
  assert.equal(state.score, sector1ClearScore);
});

test("freeway/game.js uses zero hardcoded hex colors and stays safe with Phaser 3.90 ParticleEmitter", () => {
  const src = fs.readFileSync(path.join(__dirname, "../data/web/freeway/game.js"), "utf8");
  assert.equal(
    /#[0-9a-fA-F]{3,6}\b/.test(src),
    false,
    "freeway/game.js must derive all colors from theme tokens (zero raw hex colors)"
  );
  assert.equal(
    /\.ops\.speed\b/.test(src),
    false,
    "freeway/game.js must use HA.ascii.emitSparks instead of Phaser 3.90-unsafe ops.speed"
  );
});
