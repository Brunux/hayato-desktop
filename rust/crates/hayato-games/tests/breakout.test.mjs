import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const Logic = require("../data/web/breakout/logic.js");
const C = Logic.CONST;

test("stages are strictly 12 columns wide with breakable bricks, Logic-Bombs, and Vaults", () => {
  assert.equal(Logic.STAGES.length, 5);
  for (let i = 0; i < Logic.STAGES.length; i += 1) {
    const stage = Logic.STAGES[i];
    for (const row of stage.rows) {
      assert.equal(row.length, C.COLS, `stage ${stage.code} row width mismatch`);
    }
    const state = Logic.createInitialState(0);
    Logic.startNewGame(state, i + 1);
    assert.ok(state.remaining > 20, `stage ${stage.code} should have breakable bricks`);
    assert.ok(state.bricks.some((b) => b.kind === "B"), `stage ${stage.code} should include Logic-Bomb nodes`);
    assert.ok(state.bricks.some((b) => b.kind === "V"), `stage ${stage.code} should include Encrypted Vaults`);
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
  for (const b of state.bricks) {
    if (b.id !== armor.id && b.id !== keeper.id && b.breakable) b.alive = false;
  }
  state.remaining = 2;

  state.ball.x = armor.x + armor.w * 0.5;
  state.ball.y = armor.y + armor.h + C.BALL_R + 4;
  state.ball.vx = 0;
  state.ball.vy = -340;
  const ev1 = Logic.step(state, {}, 0.03);
  assert.ok(ev1.some((e) => e.type === "brick_crack" && e.brickId === armor.id));
  assert.equal(armor.hp, 1);
  assert.equal(armor.alive, true);
  assert.equal(state.score, 25);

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

test("Encrypted Vault guarantees Exploit Capsule drop and Logic-Bomb chains 3x3 EMP blast", () => {
  const state = Logic.createInitialState(0, 1, 777);
  Logic.startNewGame(state, 1);
  Logic.launchBall(state, 0);

  // Breach a Vault (V) brick -> must drop a capsule immediately
  const vault = state.bricks.find((b) => b.kind === "V");
  assert.ok(vault);
  state.ball.x = vault.x + vault.w * 0.5;
  state.ball.y = vault.y + vault.h + C.BALL_R + 3;
  state.ball.vx = 0;
  state.ball.vy = -340;
  const evV = Logic.step(state, {}, 0.03);
  assert.ok(evV.some((e) => e.type === "capsule_spawn"), "Vault breach guarantees capsule drop");

  // Breach a Logic-Bomb (B) on Stage 1 (has adjacent B + surrounding bricks) -> chain EMP blast!
  const bomb = state.bricks.find((b) => b.kind === "B" && b.alive);
  assert.ok(bomb);
  const beforeRem = state.remaining;
  state.ball.x = bomb.x + bomb.w * 0.5;
  state.ball.y = bomb.y + bomb.h + C.BALL_R + 3;
  state.ball.vx = 0;
  state.ball.vy = -340;
  const evB = Logic.step(state, {}, 0.03);
  const explosions = evB.filter((e) => e.type === "bomb_explode");
  assert.equal(explosions.length, 2, "adjacent twin Logic-Bombs chain-detonate via BFS");
  assert.ok(beforeRem - state.remaining >= 8, "3x3 chain blast clears surrounding ICE bricks");
});

test("Exploit Capsules: Fork Bomb multi-ball drain safety, Expand, Lasers, Magnet Catch, Sudo Pierce, Slow", () => {
  const state = Logic.createInitialState(0, 1, 888);
  Logic.startNewGame(state, 1);
  Logic.launchBall(state, 0);

  // 1. Fork Bomb splits 1 ball -> 3 balls; draining 1 spare ball costs 0 lives
  const evs = [];
  Logic.applyExploit(state, "FRK", 480, 500, evs);
  assert.equal(state.balls.length, 3);
  state.balls[2].y = C.LOSS_Y + C.BALL_R + 4;
  state.balls[2].vy = 300;
  Logic.step(state, {}, 0.02);
  assert.equal(state.balls.length, 2);
  assert.equal(state.lives, C.START_LIVES, "losing a spare multi-ball never costs a life");

  // 2. Buffer Expand widens paddle to lg
  Logic.applyExploit(state, "EXP", 480, 500, evs);
  assert.equal(state.paddle.w, Logic.PADDLE_WIDTHS.lg);

  // 3. Port Scanner fires twin upward lasers
  Logic.applyExploit(state, "LSR", 480, 500, evs);
  assert.equal(Logic.fireLasers(state, evs), true);
  assert.equal(state.lasers.length, 2);

  // 4. Clock Throttle reduces effective ball speed without mutating nominal speed
  const nominal = state.balls[0].speed;
  Logic.applyExploit(state, "SLW", 480, 500, evs);
  assert.equal(Logic.effectiveBallSpeed(state, state.balls[0]), nominal * C.SLOW_FACTOR);

  // 5. Sudo Pierce plows straight through a 1-HP brick without flipping vy
  Logic.applyExploit(state, "SU", 480, 500, evs);
  state.balls = [state.balls[0]];
  const target = state.bricks.find((b) => b.alive && b.kind === "D");
  assert.ok(target);
  state.balls[0].x = target.x + target.w * 0.5;
  state.balls[0].y = target.y + target.h + C.BALL_R + 3;
  state.balls[0].vx = 0;
  state.balls[0].vy = -340;
  Logic.step(state, {}, 0.04);
  assert.equal(target.alive, false);
  assert.ok(state.balls[0].vy < 0, "Sudo Pierce ball keeps moving upward without bouncing off 1-HP brick");

  // 6. Packet Catch (PIN) catches descending ball and releases cleanly
  Logic.applyExploit(state, "PIN", 480, 500, evs);
  state.balls[0].x = state.paddle.x;
  state.balls[0].y = state.paddle.y - C.PADDLE_H * 0.5 - C.BALL_R - 2;
  state.balls[0].vx = 0;
  state.balls[0].vy = 340;
  const evCatch = Logic.step(state, {}, 0.02);
  assert.ok(evCatch.some((e) => e.type === "ball_caught"));
  assert.equal(state.balls[0].caught, true);
  const evRel = Logic.releaseCaughtBalls(state, 0.4);
  assert.ok(evRel.some((e) => e.type === "ball_released"));
  assert.equal(state.balls[0].caught, false);
});

test("losing on Stage 3 continues right on Stage 3 with checkpoint score rollback", () => {
  const state = Logic.createInitialState(0, 1, 909);
  Logic.startNewGame(state, 1);

  // Simulate advancing to Stage 3 with 2000 checkpoint pts
  state.score = 1000;
  state.phase = "stage_clear";
  Logic.advanceStage(state); // Stage 2
  state.score = 2000;
  state.phase = "stage_clear";
  Logic.advanceStage(state); // Stage 3 (stageStartScore = 2000)
  assert.equal(state.stageNumber, 3);
  assert.equal(state.stageStartScore, 2000);
  assert.equal(state.unlockedStage, 3);

  // Earn extra points on Stage 3, then lose all lives
  state.score = 2650;
  for (let life = 0; life < C.START_LIVES; life += 1) {
    Logic.launchBall(state, 0);
    state.ball.x = C.WALL_LEFT + 50;
    state.ball.y = C.LOSS_Y + C.BALL_R + 4;
    state.ball.vx = 0;
    state.ball.vy = 340;
    Logic.step(state, {}, 0.02);
  }
  assert.equal(state.phase, "game_over");
  assert.equal(state.lives, 0);

  // Continue -> stays on Stage 3 with fresh lives and checkpoint score (no farming exploit!)
  const evCont = Logic.continueStage(state);
  assert.ok(evCont.some((e) => e.type === "stage_continued" && e.stageNumber === 3));
  assert.equal(state.phase, "ready");
  assert.equal(state.stageNumber, 3);
  assert.equal(state.lives, C.START_LIVES);
  assert.equal(state.score, 2000, "continue rolls score back to stageStartScore");
  assert.equal(state.continuesUsed, 1);
});

test("clearing final brick triggers stage_clear, looping awards speed + extra life, and Phaser 3.90 spark guard holds", () => {
  const state = Logic.createInitialState(0);
  Logic.startNewGame(state);
  Logic.launchBall(state, 0);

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

  Logic.pauseGame(state);
  assert.equal(state.phase, "paused");
  Logic.resumeGame(state);
  assert.equal(state.phase, "stage_clear");

  const stage1Speed = state.baseSpeed;
  for (let s = 0; s < 5; s += 1) {
    state.phase = "stage_clear";
    Logic.advanceStage(state);
  }
  assert.equal(state.loop, 2);
  assert.equal(state.stageNumber, 6);
  assert.ok(state.baseSpeed > stage1Speed);
  assert.equal(state.lives, C.START_LIVES + 1);

  const gamePath = fileURLToPath(new URL("../data/web/breakout/game.js", import.meta.url));
  const src = readFileSync(gamePath, "utf8");
  assert.equal(/\.ops\.speed\b/.test(src), false, "must use Phaser 3.90-safe HA.ascii.emitSparks helper");
});
