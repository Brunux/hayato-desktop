import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const Logic = require("../data/web/snake/logic.js");
const C = Logic.CONST;

function finishReady(state) {
  for (let i = 0; i < 40; i += 1) {
    if (state.phase === "playing") break;
    Logic.step(state, {}, 0.05);
  }
  assert.equal(state.phase, "playing", "should transition from ready to playing");
}

function stepOneTick(state, input = {}) {
  const interval = 1 / Logic.computeEffectiveTps(state);
  const events = [];
  let rem = interval + 0.002;
  while (rem > 0) {
    const dt = Math.min(C.MAX_FRAME_DT, rem);
    events.push(...Logic.step(state, input, dt));
    rem -= dt;
    if (state.phase !== "playing") break;
  }
  return events;
}

test("all 5 handcrafted sectors are 27x19, 4-way symmetric, wrap-safe perimeter, single BFS component, and dead-end free", () => {
  assert.equal(Logic.SECTORS.length, 5);

  for (const sector of Logic.SECTORS) {
    assert.equal(sector.rows.length, C.ROWS, `${sector.name} must have ${C.ROWS} rows`);
    for (let r = 0; r < C.ROWS; r += 1) {
      assert.equal(sector.rows[r].length, C.COLS, `${sector.name} row ${r} must have ${C.COLS} cols`);
      for (let c = 0; c < C.COLS; c += 1) {
        const ch = sector.rows[r][c];
        assert.equal(ch, sector.rows[r][C.COLS - 1 - c], `${sector.name} horizontal symmetry at (${c},${r})`);
        assert.equal(ch, sector.rows[C.ROWS - 1 - r][c], `${sector.name} vertical symmetry at (${c},${r})`);
        if (r === 0 || r === C.ROWS - 1 || c === 0 || c === C.COLS - 1) {
          assert.equal(ch, ".", `${sector.name} perimeter cell (${c},${r}) must be open for WRAP mode`);
        }
      }
    }

    // Clear spawn runway: row 9, cols 3..15
    for (let c = 3; c <= 15; c += 1) {
      assert.equal(sector.rows[C.SPAWN_ROW][c], ".", `${sector.name} spawn runway (${c},9) must be clear`);
    }

    const board = Logic.parseBoard(sector);
    const visited = new Set();
    const q = [[C.SPAWN_HEAD_COL, C.SPAWN_ROW]];
    visited.add(`${C.SPAWN_HEAD_COL},${C.SPAWN_ROW}`);
    while (q.length > 0) {
      const [c, r] = q.shift();
      let deg = 0;
      for (const dirName of Logic.DIR_ORDER) {
        const d = Logic.DIRS[dirName];
        const nc = c + d.dx;
        const nr = r + d.dy;
        if (nc < 0 || nc >= C.COLS || nr < 0 || nr >= C.ROWS) continue;
        if (board.walls[nr][nc]) continue;
        deg += 1;
        const k = `${nc},${nr}`;
        if (!visited.has(k)) {
          visited.add(k);
          q.push([nc, nr]);
        }
      }
      assert.ok(deg >= 2, `${sector.name} tile (${c},${r}) is a dead end (degree ${deg})`);
    }
    assert.equal(visited.size, board.walkableCount, `${sector.name} all walkable cells must form 1 connected component`);
  }
});

test("2-deep turn queue blocks instant 180-degree reversal and executes rapid 2-key U-turns cleanly", () => {
  const state = Logic.createInitialState({ mode: "endless", walls: "solid", mod: "pure", cap: "normal", seed: 101 });
  Logic.startRun(state);
  finishReady(state);

  assert.equal(state.snake.dir, "right");
  // Instant 180-degree reversal is blocked
  assert.equal(Logic.enqueueTurn(state, "left"), false);
  assert.deepEqual(state.snake.turnQueue, []);

  // Rapid 2-key U-turn (Right -> Down -> Left) queued before a single tick fires
  assert.equal(Logic.enqueueTurn(state, "down"), true);
  assert.equal(Logic.enqueueTurn(state, "down"), false, "duplicate queued direction ignored");
  assert.equal(Logic.enqueueTurn(state, "left"), true);
  assert.deepEqual(state.snake.turnQueue, ["down", "left"]);

  stepOneTick(state);
  assert.equal(state.phase, "playing");
  assert.equal(state.snake.dir, "down");
  assert.deepEqual(state.snake.segments[0], { c: 7, r: 10 });

  stepOneTick(state);
  assert.equal(state.phase, "playing");
  assert.equal(state.snake.dir, "left");
  assert.deepEqual(state.snake.segments[0], { c: 6, r: 10 });
});

test("growth, food placement, and tail-chase fairness (legal when not growing, lethal when growing)", () => {
  const state = Logic.createInitialState({ mode: "endless", walls: "solid", mod: "pure", cap: "normal", seed: 202 });
  Logic.startRun(state);
  finishReady(state);

  // Place food directly ahead of head
  const head = state.snake.segments[0];
  state.food = { c: head.c + 1, r: head.r };
  const evs = stepOneTick(state);
  assert.ok(evs.some((e) => e.type === "pkt_eaten"));
  assert.equal(state.snake.pendingGrowth, 1);
  assert.ok(state.food, "new food spawned");
  assert.equal(Logic.isWallAt(state.board, state.food.c, state.food.r), false);
  for (const seg of state.snake.segments) {
    assert.ok(!(seg.c === state.food.c && seg.r === state.food.r), "food never spawns on snake body");
  }

  // Next tick consumes pendingGrowth and increments length from 4 -> 5
  stepOneTick(state);
  assert.equal(state.snake.segments.length, 5);

  // Tail-chase in a tight 2x2 loop: legal when pendingGrowth === 0
  state.snake.segments = [
    { c: 10, r: 10 },
    { c: 11, r: 10 },
    { c: 11, r: 11 },
    { c: 10, r: 11 },
  ];
  state.snake.dir = "down";
  state.snake.turnQueue = [];
  state.snake.pendingGrowth = 0;
  state.food = { c: 1, r: 1 };
  stepOneTick(state);
  assert.equal(state.phase, "playing", "stepping into vacating tail cell is legal when not growing");
  assert.deepEqual(state.snake.segments[0], { c: 10, r: 11 });

  // Stepping into tail cell when pendingGrowth > 0 IS lethal
  state.snake.pendingGrowth = 1;
  state.snake.dir = "right";
  const crashEvs = stepOneTick(state);
  assert.ok(crashEvs.some((e) => e.type === "crash" && e.reason === "self"));
  assert.equal(state.phase, "dying");
});

test("wall rules: SOLID crashes on border, WRAP wraps cleanly across all 4 edges with warp_wrap event", () => {
  // SOLID border crash
  const solid = Logic.createInitialState({ mode: "endless", walls: "solid", mod: "pure", cap: "fast", seed: 303 });
  Logic.startRun(solid);
  finishReady(solid);
  solid.snake.segments = [
    { c: C.COLS - 1, r: 9 },
    { c: C.COLS - 2, r: 9 },
    { c: C.COLS - 3, r: 9 },
    { c: C.COLS - 4, r: 9 },
  ];
  solid.snake.dir = "right";
  const sEvs = stepOneTick(solid);
  assert.ok(sEvs.some((e) => e.type === "crash" && e.reason === "wall"));
  assert.equal(solid.phase, "dying");

  // WRAP border teleport
  const wrap = Logic.createInitialState({ mode: "endless", walls: "wrap", mod: "pure", cap: "fast", seed: 304 });
  Logic.startRun(wrap);
  finishReady(wrap);
  wrap.snake.segments = [
    { c: C.COLS - 1, r: 9 },
    { c: C.COLS - 2, r: 9 },
    { c: C.COLS - 3, r: 9 },
    { c: C.COLS - 4, r: 9 },
  ];
  wrap.snake.dir = "right";
  wrap.food = { c: 15, r: 15 };
  const wEvs = stepOneTick(wrap);
  assert.equal(wrap.phase, "playing");
  assert.equal(wrap.snake.headWrapped, true);
  assert.deepEqual(wrap.snake.segments[0], { c: 0, r: 9 });
  assert.ok(wEvs.some((e) => e.type === "warp_wrap"));
});

test("monotonic speed ramp respects all 3 configurable CAP presets and PURE mode disables HACK features", () => {
  for (const capId of ["normal", "fast", "turbo"]) {
    const capCfg = Logic.CAPS[capId];
    const s = Logic.createInitialState({ mode: "endless", walls: "solid", mod: "pure", cap: capId, seed: 404 });
    Logic.startRun(s);
    finishReady(s);

    let prev = Logic.computeBaseTps(s);
    assert.equal(prev, capCfg.baseTps);
    for (const sc of [200, 1000, 5000, 1_000_000]) {
      s.score = sc;
      const cur = Logic.computeBaseTps(s);
      assert.ok(cur >= prev, `speed must be non-decreasing for ${capId}`);
      assert.ok(cur <= capCfg.capTps, `speed ${cur} must never exceed cap ${capCfg.capTps}`);
      prev = cur;
    }
    assert.equal(prev, capCfg.capTps);

    // PURE mode ignores overclock hold
    Logic.step(s, { overclock: true }, 0.05);
    assert.equal(s.overclockActive, false);
    assert.equal(Logic.computeEffectiveTps(s), capCfg.capTps);
  }
});

test("HACK mode: Overclock boost (1.45x speed, 2x score), Flow chain, [0DAY], and [TRIM]/[SLW]/[GHOST] chips", () => {
  const s = Logic.createInitialState({ mode: "endless", walls: "solid", mod: "hack", cap: "fast", seed: 505 });
  Logic.startRun(s);
  finishReady(s);

  // Overclock engages on hold, speeds up 1.45x, doubles packet points, and drains capacitor
  const head = s.snake.segments[0];
  s.food = { c: head.c + 1, r: head.r };
  const evs = stepOneTick(s, { overclock: true });
  assert.equal(s.overclockActive, true);
  assert.ok(Math.abs(Logic.computeEffectiveTps(s) - Logic.computeBaseTps(s) * C.OC_SPEED_MULT) < 0.01);
  const eatEv = evs.find((e) => e.type === "pkt_eaten");
  assert.ok(eatEv && eatEv.overclock === true && eatEv.points === C.PKT_POINTS * 2);

  // Consecutive packet within FLOW_WINDOW climbs flowMult 1 -> 2
  const h2 = s.snake.segments[0];
  s.food = { c: h2.c + 1, r: h2.r };
  const evs2 = stepOneTick(s, { overclock: false });
  assert.equal(s.flowMult, 2);
  assert.ok(evs2.some((e) => e.type === "pkt_eaten" && e.flowMult === 2 && e.points === 200));

  // [0DAY] awards 300 * flowMult and recharges capacitor
  s.overclockCharge = 30;
  const h3 = s.snake.segments[0];
  s.zeroDay = { c: h3.c + 1, r: h3.r, ttl: 5.0, maxTtl: C.ZERODAY_TTL_SEC };
  const zdEvs = stepOneTick(s);
  assert.ok(zdEvs.some((e) => e.type === "zeroday_eaten" && e.points === 300 * 3));
  assert.ok(s.overclockCharge >= 79, "eating [0DAY] recharges +50% capacitor");

  // [TRIM] sheds 35% of tail (floor 4)
  s.snake.segments = Array.from({ length: 12 }, (_, i) => ({ c: 15 - i, r: 9 }));
  s.snake.dir = "right";
  s.snake.pendingGrowth = 0;
  s.chip = { kind: "trim", label: "[TRIM]", c: 16, r: 9, ttl: 5.0, maxTtl: 9.0 };
  const trimEvs = stepOneTick(s);
  assert.ok(trimEvs.some((e) => e.type === "chip_eaten" && e.kind === "trim" && e.trimmedCount === 4));
  assert.equal(s.snake.segments.length, 8);

  // [SLW] scales speed by 0.62x
  s.chip = { kind: "slw", label: "[SLW]", c: 17, r: 9, ttl: 5.0, maxTtl: 9.0 };
  stepOneTick(s);
  assert.ok(s.slwTimer > 5.0);
  assert.ok(Logic.computeEffectiveTps(s) < Logic.computeBaseTps(s));

  // [GHOST] allows crossing own body without crashing while interior walls remain lethal
  s.slwTimer = 0;
  s.chip = { kind: "ghost", label: "[GHOST]", c: 18, r: 9, ttl: 5.0, maxTtl: 9.0 };
  stepOneTick(s);
  assert.ok(s.ghostTimer > 4.0);
  s.snake.segments = [
    { c: 10, r: 10 },
    { c: 11, r: 10 },
    { c: 11, r: 11 },
    { c: 10, r: 11 },
    { c: 9, r: 11 },
  ];
  s.snake.dir = "down";
  s.snake.pendingGrowth = 1;
  stepOneTick(s);
  assert.equal(s.phase, "playing", "[GHOST] allows passing through own body safely");
});

test("sector clear unlocks next sector, continueSector restores checkpoint, and perfect Endless clear resolves cleanly", () => {
  const s = Logic.createInitialState({ mode: "sectors", walls: "solid", mod: "hack", cap: "fast", seed: 606 });
  Logic.startRun(s);
  finishReady(s);

  // Reach Sector 01 quota
  s.sectorPktsEaten = s.sectorQuota - 1;
  const h = s.snake.segments[0];
  s.food = { c: h.c + 1, r: h.r };
  const clearEvs = stepOneTick(s);
  assert.ok(clearEvs.some((e) => e.type === "sector_clear" && e.sector === 1 && e.bonus === 500));
  assert.equal(s.phase, "sector_clear");
  assert.equal(s.unlockedSector, 2);

  // Advance to Sector 02 and snapshot checkpoint score
  Logic.advanceSector(s);
  assert.equal(s.sector, 2);
  assert.equal(s.sectorName, "GATEWAY PILLARS");
  const checkpointScore = s.sectorStartScore;
  assert.equal(checkpointScore, s.score);
  finishReady(s);

  // Earn extra points on Sector 02, then crash into top wall
  s.score += 400;
  s.snake.segments = [
    { c: 1, r: 0 },
    { c: 1, r: 1 },
    { c: 1, r: 2 },
    { c: 1, r: 3 },
  ];
  s.snake.dir = "up";
  stepOneTick(s);
  assert.equal(s.phase, "dying");
  for (let i = 0; i < 30; i += 1) {
    if (s.phase === "game_over") break;
    Logic.step(s, {}, 0.05);
  }
  assert.equal(s.phase, "game_over");

  // continueSector resumes Sector 02 at checkpointScore with fresh length 4 and quota 0
  const contEvs = Logic.continueSector(s);
  assert.ok(contEvs.some((e) => e.type === "sector_continue" && e.sector === 2));
  assert.equal(s.sector, 2);
  assert.equal(s.score, checkpointScore);
  assert.equal(s.snake.segments.length, C.START_LEN);
  assert.equal(s.sectorPktsEaten, 0);
  assert.equal(s.phase, "ready");

  // Perfect Board Clear in ENDLESS (zero free cells remaining after eating final food)
  const end = Logic.createInitialState({ mode: "endless", walls: "solid", mod: "pure", cap: "normal", seed: 707 });
  Logic.startRun(end);
  finishReady(end);
  const full = [];
  for (let r = 0; r < C.ROWS; r += 1) {
    for (let c = 0; c < C.COLS; c += 1) {
      if (!(c === 0 && r === 0)) full.push({ c, r });
    }
  }
  // Put head at (1,0) moving left into the only empty cell (0,0) holding food
  const idxHead = full.findIndex((p) => p.c === 1 && p.r === 0);
  const [headPos] = full.splice(idxHead, 1);
  full.unshift(headPos);
  end.snake.segments = full;
  end.snake.dir = "left";
  end.snake.pendingGrowth = 1;
  end.food = { c: 0, r: 0 };
  const perfEvs = stepOneTick(end);
  assert.ok(perfEvs.some((e) => e.type === "perfect_clear"));
  assert.equal(end.phase, "game_over");
  assert.equal(end.perfectClear, true);
});

test("single Phase lifecycle, seeded determinism, zero raw hex in game.js, and Phaser 3.90 spark guard", () => {
  const s = Logic.createInitialState({ mode: "sectors", walls: "wrap", mod: "hack", cap: "turbo", seed: 808 });
  assert.equal(s.phase, "title");
  Logic.startRun(s);
  assert.equal(s.phase, "ready");
  Logic.pauseGame(s);
  assert.equal(s.phase, "paused");
  Logic.resumeGame(s);
  assert.equal(s.phase, "ready");
  Logic.returnToTitle(s);
  assert.equal(s.phase, "title");

  // Seeded determinism check
  const runScript = () => {
    const st = Logic.createInitialState({ mode: "sectors", walls: "wrap", mod: "hack", cap: "fast", seed: 9999 });
    Logic.startRun(st);
    finishReady(st);
    const dirs = ["up", "right", "down", "left", "up", "right"];
    for (let i = 0; i < 18; i += 1) {
      if (i % 3 === 0) Logic.enqueueTurn(st, dirs[(i / 3) % dirs.length]);
      stepOneTick(st, { overclock: i % 2 === 0 });
    }
    return { score: st.score, head: st.snake.segments[0], food: st.food, len: st.snake.segments.length };
  };
  assert.deepEqual(runScript(), runScript(), "identical seed + inputs must produce identical simulation state");

  const gameJsPath = fileURLToPath(new URL("../data/web/snake/game.js", import.meta.url));
  const gameJs = readFileSync(gameJsPath, "utf8");
  assert.equal(/#[0-9a-fA-F]{3,6}\b/.test(gameJs), false, "snake/game.js must contain zero hardcoded hex colors");
  assert.equal(/\.ops\.speed\b/.test(gameJs), false, "snake/game.js must not access undefined Phaser 3.90 .ops.speed");
  assert.equal(/\bshell\.(setKpi|setPhase|setFooterKeys|syncSoundButton)\b/.test(gameJs), false, "snake/game.js must use valid HayatoArcade shell API");
  assert.equal(/\bshell\.setHud\b/.test(gameJs), true, "snake/game.js must update HUD via shell.setHud");
});
