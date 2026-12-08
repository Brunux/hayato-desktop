import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const Logic = require("../data/web/freeway/logic.js");
const C = Logic.CONST;

test("10-lane geometry separates westbound, safe center median, and eastbound traffic", () => {
  assert.equal(Logic.LANE_SPECS.length, 10);
  const west = Logic.LANE_SPECS.filter((l) => l.dir === -1);
  const east = Logic.LANE_SPECS.filter((l) => l.dir === 1);
  assert.equal(west.length, 5);
  assert.equal(east.length, 5);

  // Standing in the center median clears both adjacent inner lanes with margin
  const pHalfH = C.PLAYER_HIT_H * 0.5;
  assert.ok(C.CENTER_Y - pHalfH > C.MEDIAN_TOP);
  assert.ok(C.CENTER_Y + pHalfH < C.MEDIAN_BOTTOM);
});

test("reaching north curb scores a crossing, increments streak, and resets to start curb", () => {
  const state = Logic.createInitialState({ duration: 90, traffic: "normal", seed: 101 });
  Logic.startRound(state);
  // Clear vehicles so path is unobstructed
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

  // Advance past goal freeze -> player resets cleanly to south start curb
  for (let i = 0; i < 20; i += 1) {
    Logic.step(state, {}, 1 / 60);
  }
  assert.equal(state.player.y, C.PLAYER_START_Y);
});

test("collision resets player to south curb, clears streak, and grants invulnerability grace", () => {
  const state = Logic.createInitialState({ duration: 90, traffic: "normal", seed: 202 });
  Logic.startRound(state);
  state.streak = 3;

  // Place player directly on lane 9 overlapping a vehicle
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

test("near-miss graze emits near_miss without triggering collision", () => {
  const state = Logic.createInitialState({ duration: 90, traffic: "normal", seed: 303 });
  Logic.startRound(state);
  for (const lane of state.lanes) lane.vehicles.length = 0;

  const lane = state.lanes[9];
  const spec = Logic.VEHICLE_SPECS.coupe;
  // Place coupe just outside collision hitbox but inside NEAR_MISS_MARGIN_X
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

  const evs = Logic.step(state, {}, 1 / 60);
  assert.ok(evs.some((e) => e.type === "near_miss"));
  assert.equal(state.nearMisses, 1);
  assert.equal(state.hits, 0);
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
        // Verify zero vehicle overlaps and minimum passable gap in every lane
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
