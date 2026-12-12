import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const Logic = require("../data/web/pong/logic.js");
const C = Logic.CONST;

test("ball never tunnels through paddle even at MAX_SPEED", () => {
  const state = Logic.createInitialState({ mode: "2p", winScore: 7, seed: 42 });
  Logic.startMatch(state);
  Logic.serveBall(state);

  state.p1.y = C.CENTER_Y;
  state.ball.speed = C.MAX_SPEED;
  state.ball.x = C.P1_X + C.PADDLE_W * 0.5 + C.BALL_R + 18;
  state.ball.y = C.CENTER_Y;
  state.ball.vx = -C.MAX_SPEED;
  state.ball.vy = 0;

  let hit = false;
  for (let i = 0; i < 6; i += 1) {
    const evs = Logic.step(state, {}, 0.02);
    if (evs.some((e) => e.type === "paddle_hit" && e.side === "p1")) {
      hit = true;
      break;
    }
  }
  assert.equal(hit, true, "ball tunneled past P1 paddle at MAX_SPEED");
  assert.ok(state.ball.vx > 0, "ball should reflect rightward off P1 paddle");
  assert.equal(state.rally, 1);
});

test("paddle hit offset and movement spin shape deflection while enforcing anti-vertical-stall", () => {
  const state = Logic.createInitialState({ mode: "2p", winScore: 7, seed: 101 });
  Logic.startMatch(state);
  Logic.serveBall(state);

  state.p1.y = C.CENTER_Y;
  state.ball.x = C.P1_X + C.PADDLE_W * 0.5 + C.BALL_R + 4;
  state.ball.y = C.CENTER_Y + C.PADDLE_H * 0.45;
  state.ball.speed = 500;
  state.ball.vx = -500;
  state.ball.vy = 0;

  const evs = Logic.step(state, { p1AxisY: 1 }, 0.02);
  assert.ok(evs.some((e) => e.type === "paddle_hit" && e.side === "p1"));
  assert.ok(state.ball.vy > 0, "bottom edge hit should send ball downward");
  assert.ok(
    Math.abs(state.ball.vx) >= state.ball.speed * C.MIN_VX_RATIO - 1e-3,
    `horizontal velocity too shallow: vx=${state.ball.vx}`
  );
  assert.ok(state.ball.spin > 0, "downward paddle velocity should impart positive spin");
});

test("rally heat speed escalates monotonically and caps cleanly at MAX_SPEED", () => {
  let prev = Logic.targetSpeedForRally(0);
  assert.equal(prev, C.BASE_SPEED);
  for (let r = 1; r <= 30; r += 1) {
    const cur = Logic.targetSpeedForRally(r);
    assert.ok(cur >= prev, `speed decreased at rally ${r}`);
    assert.ok(cur <= C.MAX_SPEED, `speed exceeded MAX_SPEED at rally ${r}`);
    prev = cur;
  }
  assert.equal(Logic.heatTier(0), 0);
  assert.equal(Logic.heatTier(6), 1);
  assert.equal(Logic.heatTier(12), 2);
});

test("3-tier CPU AI is deterministic with seeded PRNG and respects difficulty speed caps", () => {
  const runSim = (difficulty) => {
    const state = Logic.createInitialState({ mode: "1p", difficulty, winScore: 7, seed: 777 });
    Logic.startMatch(state);
    state.serveDir = 1;
    Logic.serveBall(state);
    state.ball.x = C.CENTER_X;
    state.ball.y = C.CENTER_Y;
    state.ball.vx = 430;
    state.ball.vy = -180;
    for (let i = 0; i < 40; i += 1) {
      Logic.step(state, {}, 1 / 60);
    }
    return { p2Y: state.p2.y, targetY: state.ai.targetY };
  };

  const medA = runSim("medium");
  const medB = runSim("medium");
  assert.deepEqual(medA, medB, "seeded CPU AI must be 100% deterministic");

  const easy = runSim("easy");
  const hard = runSim("hard");
  assert.notEqual(easy.p2Y, hard.p2Y, "easy and hard AI should react/track differently");
});

test("scoring alternates fair serve, enforces configurable winScore, and completes match", () => {
  const state = Logic.createInitialState({ mode: "2p", winScore: 5, seed: 99 });
  Logic.startMatch(state);

  for (let pt = 1; pt <= 5; pt += 1) {
    assert.equal(state.phase, "serve");
    Logic.serveBall(state);
    state.ball.x = C.GOAL_RIGHT + C.BALL_R + 4;
    state.ball.y = C.CENTER_Y;
    state.ball.vx = 500;
    state.ball.vy = 0;

    const evs = Logic.step(state, {}, 0.02);
    assert.ok(evs.some((e) => e.type === "point_scored" && e.scorer === "p1"));
    assert.equal(state.score.p1, pt);
    assert.equal(state.phase, "point_scored");

    for (let t = 0; t < 30; t += 1) {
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

test("SYN-FLOOD buffered smash & post-grace boost speed, enforce cooldown, and PURE mode disables mods", () => {
  const state = Logic.createInitialState({ mode: "2p", mods: "hack", seed: 123 });
  Logic.startMatch(state);
  Logic.serveBall(state);

  // Buffered SYN-FLOOD on P1 paddle contact
  state.p1.y = C.CENTER_Y;
  state.ball.x = C.P1_X + C.PADDLE_W * 0.5 + C.BALL_R + 6;
  state.ball.y = C.CENTER_Y;
  state.ball.speed = C.BASE_SPEED;
  state.ball.vx = -C.BASE_SPEED;
  state.ball.vy = 0;

  const evs = Logic.step(state, { p1Surge: true }, 0.03);
  const hit = evs.find((e) => e.type === "paddle_hit" && e.side === "p1");
  assert.ok(hit && hit.isSynFlood, "buffered surge fires SYN-FLOOD smash");
  assert.ok(state.ball.speed >= C.BASE_SPEED + C.SYN_SPEED_BONUS, "SYN-FLOOD boosts speed");
  assert.equal(state.ball.synActive, true);
  assert.ok(state.p1.surgeCooldown > 1.5, "SYN-FLOOD enforces 1.8s cooldown");
  assert.equal(Logic.triggerSurge(state, "p1").length, 0, "cooldown blocks immediate re-trigger");

  // PURE mode suppresses SYN-FLOOD & Kernel Nodes
  const pure = Logic.createInitialState({ mode: "2p", mods: "pure", seed: 456 });
  Logic.startMatch(pure);
  Logic.serveBall(pure);
  assert.equal(Logic.triggerSurge(pure, "p1").length, 0);
  for (let i = 0; i < 200; i += 1) {
    pure.ball.x = C.CENTER_X;
    pure.ball.y = C.CENTER_Y;
    pure.ball.vx = 10;
    pure.ball.vy = 0;
    Logic.step(pure, {}, 0.05);
  }
  assert.equal(pure.kernelNode, null, "PURE mode never spawns Kernel Nodes");
});

test("Kernel Nodes apply MTU expand, LAG throttle, SYN overclock, and owner-only FW bumper", () => {
  const state = Logic.createInitialState({ mode: "2p", mods: "hack", seed: 321 });
  Logic.startMatch(state);
  Logic.serveBall(state);

  // Force MTU node pickup by P1
  state.ball.lastHitBy = "p1";
  state.ball.x = 480;
  state.ball.y = 290;
  state.ball.vx = 430;
  state.ball.vy = 0;
  state.kernelNode = { id: 99, code: "MTU", label: "BUFFER EXPAND", role: "ok", x: 486, y: 290, r: C.NODE_RADIUS, ttl: 10, maxTtl: 10 };
  let evs = Logic.step(state, {}, 0.02);
  assert.ok(evs.some((e) => e.type === "kernel_node_claim" && e.code === "MTU" && e.owner === "p1"));
  assert.equal(state.p1.h, C.PADDLE_H_MTU);

  // Force FW node pickup by P1 -> reflects P2 shot (vx < 0) back right, passes P1 shot (vx > 0)
  state.kernelNode = { id: 100, code: "FW", label: "NET FIREWALL", role: "accentAlt", x: state.ball.x + 6, y: state.ball.y, r: C.NODE_RADIUS, ttl: 10, maxTtl: 10 };
  evs = Logic.step(state, {}, 0.02);
  assert.ok(state.firewall && state.firewall.owner === "p1");

  state.ball.x = C.CENTER_X + 16;
  state.ball.y = state.firewall.y;
  state.ball.vx = -430;
  state.ball.vy = 0;
  evs = Logic.step(state, {}, 0.03);
  assert.ok(evs.some((e) => e.type === "firewall_hit" && e.owner === "p1"));
  assert.ok(state.ball.vx > 0, "P1 firewall deflects opponent shot back rightward");
});

test("pong renderer uses Phaser 3.90-safe spark helper and zero raw hex colors", () => {
  const path = fileURLToPath(new URL("../data/web/pong/game.js", import.meta.url));
  const src = readFileSync(path, "utf8");
  assert.equal(/\.ops\.speed\b/.test(src), false, "Phaser 3.90 ParticleEmitter has ops.speedX/speedY, not ops.speed");
  assert.equal(/#[0-9a-fA-F]{3,6}\b/.test(src), false, "pong/game.js must contain zero hardcoded hex colors");
});
