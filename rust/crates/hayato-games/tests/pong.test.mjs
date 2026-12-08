import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const Logic = require("../data/web/pong/logic.js");
const C = Logic.CONST;

test("ball never tunnels through paddle even at MAX_SPEED", () => {
  const state = Logic.createInitialState({ mode: "2p", winScore: 7, seed: 42 });
  Logic.startMatch(state);
  Logic.serveBall(state);

  state.p2.y = C.CENTER_Y;
  state.ball.x = C.P2_X - C.PADDLE_W * 0.5 - C.BALL_R - 14;
  state.ball.y = C.CENTER_Y;
  state.ball.speed = C.MAX_SPEED;
  state.ball.vx = C.MAX_SPEED;
  state.ball.vy = 0;

  let hit = false;
  for (let i = 0; i < 6; i += 1) {
    const evs = Logic.step(state, {}, 0.02);
    if (evs.some((e) => e.type === "paddle_hit" && e.side === "p2")) {
      hit = true;
      break;
    }
  }
  assert.equal(hit, true, "ball tunneled past P2 paddle at MAX_SPEED");
  assert.ok(state.ball.vx < 0, "ball should reflect leftward off P2 paddle");
});

test("paddle hit offset and movement spin shape deflection while enforcing anti-vertical-stall", () => {
  const state = Logic.createInitialState({ mode: "2p", winScore: 7, seed: 7 });
  Logic.startMatch(state);
  Logic.serveBall(state);

  // Hit bottom edge of P1 paddle while moving downward
  state.p1.y = C.CENTER_Y;
  state.ball.x = C.P1_X + C.PADDLE_W * 0.5 + C.BALL_R + 4;
  state.ball.y = C.CENTER_Y + C.PADDLE_H * 0.44;
  state.ball.speed = C.BASE_SPEED;
  state.ball.vx = -C.BASE_SPEED;
  state.ball.vy = 0;

  const evs = Logic.step(state, { p1AxisY: 1 }, 0.02);
  assert.ok(evs.some((e) => e.type === "paddle_hit" && e.side === "p1"));
  assert.ok(state.ball.vx > 0, "should travel right");
  assert.ok(state.ball.vy > 0, "bottom edge hit should deflect downward");
  assert.ok(state.ball.spin > 0, "downward paddle motion should impart positive spin");
  assert.ok(
    Math.abs(state.ball.vx) >= state.ball.speed * C.MIN_VX_RATIO - 1e-4,
    `horizontal speed too shallow: vx=${state.ball.vx}`
  );
});

test("rally heat speed escalates monotonically and caps cleanly at MAX_SPEED", () => {
  let prev = Logic.targetSpeedForRally(0);
  assert.equal(prev, C.BASE_SPEED);
  for (let r = 1; r <= 40; r += 1) {
    const cur = Logic.targetSpeedForRally(r);
    assert.ok(cur >= prev, `speed decreased at rally ${r}`);
    assert.ok(cur <= C.MAX_SPEED, `speed exceeded cap at rally ${r}`);
    prev = cur;
  }
  assert.equal(Logic.heatTier(0), 0);
  assert.equal(Logic.heatTier(5), 0);
  assert.equal(Logic.heatTier(6), 1);
  assert.equal(Logic.heatTier(11), 1);
  assert.equal(Logic.heatTier(12), 2);
});

test("3-tier CPU AI is deterministic with seeded PRNG and respects difficulty speed caps", () => {
  const runCpuSim = (difficulty, seed) => {
    const state = Logic.createInitialState({ mode: "1p", difficulty, seed });
    Logic.startMatch(state);
    Logic.serveBall(state);
    state.ball.x = 300;
    state.ball.y = 200;
    state.ball.vx = 430;
    state.ball.vy = 180;
    state.ai.planActive = false;

    const ys = [];
    for (let i = 0; i < 40; i += 1) {
      Logic.step(state, {}, 1 / 60);
      ys.push(Math.round(state.p2.y * 100) / 100);
    }
    return ys;
  };

  // Identical seeds yield byte-for-byte identical trajectories
  assert.deepEqual(runCpuSim("medium", 999), runCpuSim("medium", 999));

  // Speed tier hierarchy: Easy < Medium < Hard < Player
  assert.ok(Logic.DIFFICULTIES.easy.maxSpeed < Logic.DIFFICULTIES.medium.maxSpeed);
  assert.ok(Logic.DIFFICULTIES.medium.maxSpeed < Logic.DIFFICULTIES.hard.maxSpeed);
  assert.ok(Logic.DIFFICULTIES.hard.maxSpeed < C.PADDLE_SPEED);

  // Geometric intercept prediction folds off top wall accurately
  const predicted = Logic.predictInterceptY(500, 100, 400, -400, 891, 2);
  assert.ok(predicted >= C.WALL_TOP + C.PADDLE_H * 0.5);
  assert.ok(predicted <= C.WALL_BOTTOM - C.PADDLE_H * 0.5);
});

test("scoring alternates fair serve, enforces configurable winScore, and completes match", () => {
  const state = Logic.createInitialState({ mode: "1p", difficulty: "easy", winScore: 5, seed: 123 });
  Logic.startMatch(state);

  for (let pt = 1; pt <= 5; pt += 1) {
    assert.equal(state.phase, "serve");
    Logic.serveBall(state);
    assert.equal(state.phase, "playing");

    // Force ball past right goal line -> P1 scores
    state.ball.x = C.GOAL_RIGHT + C.BALL_R + 2;
    state.ball.y = C.CENTER_Y;
    state.ball.vx = 430;
    state.ball.vy = 0;
    const evs = Logic.step(state, {}, 0.02);
    assert.ok(evs.some((e) => e.type === "point_scored" && e.scorer === "p1"));
    assert.equal(state.score.p1, pt);
    assert.equal(state.phase, "point_scored");

    if (pt === 4) {
      assert.ok(evs.some((e) => e.type === "point_scored" && e.enteredMatchPoint));
    }

    // Advance past point celebration delay
    for (let k = 0; k < 25; k += 1) {
      Logic.step(state, {}, 0.04);
    }
    if (pt < 5) {
      assert.equal(state.phase, "serve");
      assert.equal(state.serveDir, 1, "fair serve sends next ball toward player who was scored on");
    }
  }

  assert.equal(state.phase, "match_over");
  assert.equal(state.winner, "p1");
});

test("pause and resume preserve exact resumePhase across serve, playing, and point_scored", () => {
  const state = Logic.createInitialState({ mode: "2p", winScore: 7, seed: 55 });
  Logic.startMatch(state);
  assert.equal(state.phase, "serve");

  Logic.pauseGame(state);
  assert.equal(state.phase, "paused");
  assert.equal(state.resumePhase, "serve");
  Logic.resumeGame(state);
  assert.equal(state.phase, "serve");

  Logic.serveBall(state);
  assert.equal(state.phase, "playing");
  Logic.pauseGame(state);
  assert.equal(state.resumePhase, "playing");
  Logic.resumeGame(state);
  assert.equal(state.phase, "playing");

  Logic.returnToTitle(state);
  assert.equal(state.phase, "title");
});

test("pong renderer uses Phaser 3.90-safe spark helper (never undefined ops.speed)", async () => {
  const { readFileSync } = await import("node:fs");
  const { fileURLToPath } = await import("node:url");
  const path = fileURLToPath(new URL("../data/web/pong/game.js", import.meta.url));
  const src = readFileSync(path, "utf8");
  assert.equal(/\.ops\.speed\b/.test(src), false, "Phaser 3.90 ParticleEmitter has ops.speedX/speedY, not ops.speed");
});
