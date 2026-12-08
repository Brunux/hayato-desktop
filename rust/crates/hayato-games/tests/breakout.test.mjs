import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const Logic = require("../data/web/breakout/logic.js");
const C = Logic.CONST;

test("stages are strictly 12 columns wide with breakable bricks", () => {
  assert.equal(Logic.STAGES.length, 5);
  for (let i = 0; i < Logic.STAGES.length; i += 1) {
    const stage = Logic.STAGES[i];
    for (const row of stage.rows) {
      assert.equal(row.length, C.COLS, `stage ${stage.code} row width mismatch`);
    }
    const state = Logic.createInitialState(0);
    Logic.startNewGame(state);
    // Walk through stages via advanceStage
    for (let s = 0; s < i; s += 1) {
      state.phase = "stage_clear";
      Logic.advanceStage(state);
    }
    assert.ok(state.remaining > 20, `stage ${stage.code} should have breakable bricks`);
  }
});

test("paddle clamps cleanly inside playfield walls", () => {
  const state = Logic.createInitialState(0);
  Logic.startNewGame(state);

  for (let i = 0; i < 60; i += 1) {
    Logic.step(state, { axisX: -1 }, 1 / 60);
  }
  assert.ok(state.paddle.x - state.paddle.w * 0.5 >= C.WALL_LEFT - 1e-6);

  for (let i = 0; i < 120; i += 1) {
    Logic.step(state, { axisX: 1 }, 1 / 60);
  }
  assert.ok(state.paddle.x + state.paddle.w * 0.5 <= C.WALL_RIGHT + 1e-6);
});

test("ball never tunnels through bricks even at max speed", () => {
  const state = Logic.createInitialState(0);
  Logic.startNewGame(state);
  Logic.launchBall(state, 0);

  // Target the first bottom-row alive brick directly from below at MAX_SPEED
  const target = state.bricks.find((b) => b.alive && b.row === 5 && b.col === 5);
  assert.ok(target);
  state.ball.speed = C.MAX_SPEED;
  state.ball.x = target.x + target.w * 0.5;
  state.ball.y = target.y + target.h + C.BALL_R + 12;
  state.ball.vx = 0;
  state.ball.vy = -C.MAX_SPEED;

  let hit = false;
  for (let i = 0; i < 10; i += 1) {
    const evs = Logic.step(state, {}, 0.02);
    if (evs.some((e) => e.type === "brick_break" && e.brickId === target.id)) {
      hit = true;
      break;
    }
  }
  assert.equal(hit, true, "ball tunneled past target brick at MAX_SPEED");
  assert.equal(target.alive, false);
  assert.ok(state.ball.vy > 0, "ball should reflect downward after bottom brick hit");
});

test("multi-HP armored bricks crack first, award crack points, then shatter", () => {
  const state = Logic.createInitialState(0);
  Logic.startNewGame(state);
  Logic.launchBall(state, 0);

  const armor = state.bricks.find((b) => b.kind === "A");
  const keeper = state.bricks.find((b) => b.kind === "D" && b.col === 10);
  assert.ok(armor && keeper);
  assert.equal(armor.hp, 2);
  // Isolate the armored brick (keep one distant brick alive so stage_clear bonus does not trigger).
  for (const b of state.bricks) {
    if (b.id !== armor.id && b.id !== keeper.id && b.breakable) b.alive = false;
  }
  state.remaining = 2;

  // Hit 1: crack
  state.ball.x = armor.x + armor.w * 0.5;
  state.ball.y = armor.y + armor.h + C.BALL_R + 4;
  state.ball.vx = 0;
  state.ball.vy = -340;
  const ev1 = Logic.step(state, {}, 0.03);
  assert.ok(ev1.some((e) => e.type === "brick_crack" && e.brickId === armor.id));
  assert.equal(armor.hp, 1);
  assert.equal(armor.alive, true);
  assert.equal(state.score, 25);

  // Hit 2: break
  state.ball.x = armor.x + armor.w * 0.5;
  state.ball.y = armor.y + armor.h + C.BALL_R + 4;
  state.ball.vx = 0;
  state.ball.vy = -340;
  const ev2 = Logic.step(state, {}, 0.03);
  assert.ok(ev2.some((e) => e.type === "brick_break" && e.brickId === armor.id));
  assert.equal(armor.alive, false);
  assert.equal(state.score, 25 + 250);
});

test("anti-horizontal-trap enforces minimum vertical velocity after wall bounce", () => {
  const state = Logic.createInitialState(0);
  Logic.startNewGame(state);
  Logic.launchBall(state, 0);

  // Force nearly horizontal velocity directly into right wall
  state.ball.x = C.WALL_RIGHT - C.BALL_R - 2;
  state.ball.y = 400;
  state.ball.speed = 400;
  state.ball.vx = 399.9;
  state.ball.vy = 1.0;

  const evs = Logic.step(state, {}, 0.02);
  assert.ok(evs.some((e) => e.type === "wall_hit"));
  assert.ok(
    Math.abs(state.ball.vy) >= state.ball.speed * C.MIN_VY_RATIO - 1e-4,
    `vertical component too shallow: vy=${state.ball.vy}`
  );
});

test("paddle deflection resets combo and directs ball by impact offset", () => {
  const state = Logic.createInitialState(0);
  Logic.startNewGame(state);
  Logic.launchBall(state, 0);
  state.combo = 5;

  // Hit right edge of paddle
  state.ball.x = state.paddle.x + state.paddle.w * 0.4;
  state.ball.y = state.paddle.y - C.PADDLE_H * 0.5 - C.BALL_R - 2;
  state.ball.vx = 0;
  state.ball.vy = 340;

  const evs = Logic.step(state, {}, 0.02);
  assert.ok(evs.some((e) => e.type === "paddle_hit"));
  assert.equal(state.combo, 0);
  assert.ok(state.ball.vx > 0, "right-side paddle hit should deflect right");
  assert.ok(state.ball.vy < 0, "paddle hit should send ball upward");
});

test("losing all lives ends in game_over and preserves high score", () => {
  const state = Logic.createInitialState(100);
  Logic.startNewGame(state);
  state.score = 500;
  state.best = 500;

  for (let life = 0; life < C.START_LIVES; life += 1) {
    Logic.launchBall(state, 0);
    state.ball.x = C.WALL_LEFT + 50;
    state.ball.y = C.LOSS_Y + C.BALL_R + 2;
    state.ball.vx = 0;
    state.ball.vy = 340;
    Logic.step(state, {}, 0.02);
  }
  assert.equal(state.phase, "game_over");
  assert.equal(state.lives, 0);
  assert.equal(state.best, 500);
});

test("clearing final brick triggers stage_clear and looping awards speed + extra life", () => {
  const state = Logic.createInitialState(0);
  Logic.startNewGame(state);
  Logic.launchBall(state, 0);

  // Leave only one Data brick alive
  const last = state.bricks.find((b) => b.kind === "D");
  for (const b of state.bricks) {
    if (b.id !== last.id && b.breakable) b.alive = false;
  }
  state.remaining = 1;

  state.ball.x = last.x + last.w * 0.5;
  state.ball.y = last.y + last.h + C.BALL_R + 3;
  state.ball.vx = 0;
  state.ball.vy = -340;

  const evs = Logic.step(state, {}, 0.03);
  assert.ok(evs.some((e) => e.type === "stage_clear"));
  assert.equal(state.phase, "stage_clear");

  // Pause and resume during stage_clear preserves resumePhase
  Logic.pauseGame(state);
  assert.equal(state.phase, "paused");
  Logic.resumeGame(state);
  assert.equal(state.phase, "stage_clear");

  // Advance across all 5 stages into Loop 2
  const stage1Speed = state.baseSpeed;
  for (let s = 0; s < 5; s += 1) {
    state.phase = "stage_clear";
    Logic.advanceStage(state);
  }
  assert.equal(state.loop, 2);
  assert.equal(state.stageNumber, 6);
  assert.ok(state.baseSpeed > stage1Speed);
  assert.equal(state.lives, C.START_LIVES + 1);
});
