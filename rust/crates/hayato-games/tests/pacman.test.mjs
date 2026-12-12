import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const Logic = require("../data/web/pacman/logic.js");
const C = Logic.CONST;

function finishReady(state) {
  for (let i = 0; i < 40; i += 1) {
    if (state.phase === "playing") break;
    Logic.step(state, {}, 0.05);
  }
  assert.equal(state.phase, "playing", "should transition from ready to playing");
}

test("all 4 handcrafted mazes are 23x17, horizontally symmetric, 100% BFS-reachable, and dead-end free", () => {
  assert.equal(Logic.MAZES.length, 4);

  for (const maze of Logic.MAZES) {
    assert.equal(maze.rows.length, C.ROWS, `${maze.name} must have ${C.ROWS} rows`);
    let pCount = 0;
    let bCount = 0;
    let gateCount = 0;
    let sudoCount = 0;

    for (let r = 0; r < C.ROWS; r += 1) {
      const row = maze.rows[r];
      assert.equal(row.length, C.COLS, `${maze.name} row ${r} must have ${C.COLS} cols`);
      for (let c = 0; c < C.COLS; c += 1) {
        const ch = row[c];
        const mirror = row[C.COLS - 1 - c];
        assert.equal(ch, mirror, `${maze.name} row ${r} col ${c} (${ch}) must mirror col ${C.COLS - 1 - c} (${mirror})`);
        if (ch === "P") pCount += 1;
        if (ch === "B") bCount += 1;
        if (ch === "=") gateCount += 1;
        if (ch === "O") sudoCount += 1;
      }
    }

    assert.equal(pCount, 1, `${maze.name} needs exactly 1 player spawn P`);
    assert.equal(bCount, 1, `${maze.name} needs exactly 1 bonus spawn B`);
    assert.equal(gateCount, 1, `${maze.name} needs exactly 1 pen gate =`);
    assert.equal(sudoCount, 4, `${maze.name} needs exactly 4 [SU] corner pellets`);

    const parsed = Logic.parseMaze(maze);
    assert.ok(parsed.warpRows.length >= 1, `${maze.name} needs at least one horizontal warp tunnel`);
    assert.equal(parsed.walls[C.PEN_GATE_ROW][C.PEN_GATE_COL], "=", `${maze.name} pen gate must sit at canonical (11,7)`);
    assert.equal(parsed.walls[C.PEN_GATE_ROW - 1][C.PEN_GATE_COL], " ", `${maze.name} tile above gate must be open`);
    assert.equal(parsed.walls[C.PEN_GATE_ROW + 1][C.PEN_GATE_COL], "-", `${maze.name} tile below gate must be pen interior`);

    // BFS from player spawn across player-walkable tiles (including warp wrap)
    const visited = new Set();
    const q = [[parsed.playerSpawn.col, parsed.playerSpawn.row]];
    visited.add(`${parsed.playerSpawn.col},${parsed.playerSpawn.row}`);
    while (q.length > 0) {
      const [col, row] = q.shift();
      let degree = 0;
      for (const dName of Logic.DIR_ORDER) {
        const d = Logic.DIRS[dName];
        const ncRaw = col + d.dx;
        const nr = row + d.dy;
        if (!Logic.isWalkableForPlayer(parsed, ncRaw, nr)) continue;
        degree += 1;
        const nc = ((ncRaw % C.COLS) + C.COLS) % C.COLS;
        const k = `${nc},${nr}`;
        if (!visited.has(k)) {
          visited.add(k);
          q.push([nc, nr]);
        }
      }
      assert.ok(degree >= 2, `${maze.name} tile (${col},${row}) is a dead end (degree ${degree})`);
    }

    // Verify every packet (dot + sudo) and bonus tile is reachable
    for (let r = 0; r < C.ROWS; r += 1) {
      for (let c = 0; c < C.COLS; c += 1) {
        if (parsed.items[r][c] !== 0 || parsed.walls[r][c] === "B") {
          assert.ok(visited.has(`${c},${r}`), `${maze.name} item/bonus at (${c},${r}) must be reachable from P`);
        }
      }
    }
  }
});

test("player buffered turn, cornering forgiveness, wall clamping, and warp-tunnel wrap work cleanly", () => {
  const state = Logic.createInitialState({ mod: "hack", speed: "classic", seed: 101 });
  Logic.startRun(state);
  finishReady(state);

  // Move daemons out of the way
  for (const d of state.daemons) {
    d.state = "in_pen";
    d.releaseDots = 999;
    d.releaseSec = 999;
  }

  // Place player on DMZ RING warp row 8 heading left toward col 0
  state.player.x = 1.4;
  state.player.y = 8.5;
  state.player.dir = "left";

  let wrapped = false;
  for (let i = 0; i < 15; i += 1) {
    const evs = Logic.step(state, { dir: "left" }, 0.04);
    if (evs.some((e) => e.type === "warp_wrap" && e.from === "left" && e.to === "right")) {
      wrapped = true;
      break;
    }
  }
  assert.equal(wrapped, true, "walking through left warp tunnel wraps to right edge");
  assert.ok(state.player.x > C.COLS - 3, `player should emerge near right edge (got x=${state.player.x})`);

  // Test buffered corner turn at (5.5, 4.5) heading left -> queue "down" slightly before center
  state.player.x = 5.75;
  state.player.y = 4.5;
  state.player.dir = "left";
  Logic.step(state, { dir: "down" }, 0.04);
  assert.equal(state.player.dir, "down", "queued turn within CORNER_WINDOW snaps smoothly around corner");

  // Wall clamping: push up against top wall at (1.5, 1.5)
  state.player.x = 1.5;
  state.player.y = 1.5;
  state.player.dir = "up";
  for (let i = 0; i < 10; i += 1) {
    Logic.step(state, { dir: "up" }, 0.04);
  }
  assert.equal(state.player.y, 1.5, "player clamps cleanly at wall tile center");
});

test("deterministic 4-daemon targeting (ROOT/FORK/PIPE/CRON), Scatter/Chase wave switching, and Cruise Elroy", () => {
  const state = Logic.createInitialState({ mod: "hack", speed: "classic", seed: 202 });
  Logic.startRun(state);
  finishReady(state);

  state.player.x = 10.5;
  state.player.y = 12.5;
  state.player.dir = "right";

  const [rootD, forkD, pipeD, cronD] = state.daemons;
  rootD.state = "chase";
  rootD.x = 8.5;
  rootD.y = 12.5;
  forkD.state = "chase";
  pipeD.state = "chase";
  cronD.state = "chase";

  // ROOT targets exact player tile
  assert.deepEqual(Logic.computeDaemonTarget(state, rootD), { col: 10, row: 12 });
  // FORK targets 4 tiles ahead of player
  assert.deepEqual(Logic.computeDaemonTarget(state, forkD), { col: 14, row: 12 });
  // PIPE doubles vector from ROOT(8,12) through pivot(12,12) -> (16,12)
  assert.deepEqual(Logic.computeDaemonTarget(state, pipeD), { col: 16, row: 12 });
  // CRON chases when > 8 tiles away, retreats to scatter corner when <= 8 tiles away
  cronD.x = 1.5;
  cronD.y = 1.5;
  assert.deepEqual(Logic.computeDaemonTarget(state, cronD), { col: 10, row: 12 });
  cronD.x = 9.5;
  cronD.y = 12.5;
  assert.deepEqual(Logic.computeDaemonTarget(state, cronD), cronD.scatterTarget);

  // Scatter -> Chase wave switch
  state.waveMode = "scatter";
  state.waveIndex = 0;
  state.waveTimer = 0.04;
  rootD.state = "scatter";
  const evs = Logic.step(state, {}, 0.05);
  assert.ok(evs.some((e) => e.type === "wave_switch" && e.mode === "chase"));
  assert.equal(state.waveMode, "chase");
  assert.equal(rootD.state, "chase");

  // Cruise Elroy activates when remainingPackets drops below threshold
  for (let r = 0; r < C.ROWS; r += 1) {
    for (let c = 0; c < C.COLS; c += 1) {
      if (state.grid.items[r][c] !== 0) state.grid.items[r][c] = 0;
    }
  }
  state.grid.items[12][9] = 1;
  state.grid.items[12][8] = 1;
  state.remainingPackets = 2;
  state.player.x = 9.5;
  state.player.y = 12.5;
  state.player.dir = "left";
  const elroyEvs = Logic.step(state, {}, 0.02);
  assert.ok(elroyEvs.some((e) => e.type === "elroy_engaged"), "Cruise Elroy engages when packets run low");
  assert.ok(rootD.elroyTier >= 1);
  // Even during scatter wave, Elroy ROOT keeps chasing player!
  rootD.state = "scatter";
  assert.deepEqual(Logic.computeDaemonTarget(state, rootD), { col: Math.floor(state.player.x), row: Math.floor(state.player.y) });
});

test("[SU] Sudo Overclock awards 200->400->800->1600 eat chain and returning eyes reach /var/run pen and regen across all 4 mazes", () => {
  const state = Logic.createInitialState({ mod: "hack", speed: "classic", seed: 303 });
  Logic.startRun(state);
  finishReady(state);

  // Put all 4 daemons active outside pen (away from player first)
  state.daemons.forEach((d, idx) => {
    d.state = "chase";
    d.x = 1.5 + idx * 4;
    d.y = 1.5;
    d.dir = "right";
  });

  // Eat [SU] pellet at (1, 3) on DMZ RING
  state.player.x = 1.5;
  state.player.y = 3.5;
  state.player.dir = "down";
  const sudoEvs = Logic.step(state, {}, 0.02);
  assert.ok(sudoEvs.some((e) => e.type === "sudo_eaten"));
  assert.ok(state.frightTimer > 6.0);
  for (const d of state.daemons) {
    assert.equal(d.state, "frightened", `${d.name} should switch to frightened on [SU]`);
  }

  // Eat all 4 frightened daemons sequentially and verify 200 -> 400 -> 800 -> 1600 chain
  const expected = [200, 400, 800, 1600];
  for (let i = 0; i < 4; i += 1) {
    state.eatFreezeTimer = 0;
    state.daemons[i].x = state.player.x;
    state.daemons[i].y = state.player.y;
    const evs = Logic.step(state, {}, 0.02);
    const eaten = evs.find((e) => e.type === "daemon_eaten");
    assert.ok(eaten, `daemon #${i + 1} should be eaten`);
    assert.equal(eaten.points, expected[i]);
    assert.equal(eaten.chain, i + 1);
    assert.equal(state.daemons[i].state, "returning");
  }
  assert.equal(state.daemonsEatenTotal, 4);

  // Verify returning eyes from all 4 corners reach /var/run pen and regenerate in all 4 mazes!
  for (let stage = 1; stage <= 4; stage += 1) {
    const s = Logic.createInitialState({ mod: "hack", speed: "classic", unlockedStage: 4, startStage: stage, seed: 300 + stage });
    Logic.startRun(s, stage);
    finishReady(s);
    // Park player safely away
    s.player.x = 11.5;
    s.player.y = 12.5;
    const corners = [
      [1.5, 1.5],
      [21.5, 1.5],
      [1.5, 15.5],
      [21.5, 15.5],
    ];
    const regenned = new Set();
    s.daemons.forEach((d, idx) => {
      d.state = "returning";
      d.x = corners[idx][0];
      d.y = corners[idx][1];
      d.dir = "right";
      d.lastDecisionKey = "";
    });
    for (let tick = 0; tick < 360; tick += 1) {
      const evs = Logic.step(s, {}, 0.05);
      for (const e of evs) {
        if (e.type === "daemon_regen") regenned.add(e.id);
      }
      if (regenned.size === 4) break;
    }
    assert.equal(
      regenned.size,
      4,
      `${s.mazeName}: all 4 returning daemons from corners must reach /var/run pen and regen (got ${[...regenned].join(",")})`
    );
  }
});

test("[EMP] SIGTERM Pulse works in HACK mode, disabled in PURE mode, and Bonus Exploit restores +1 EMP charge", () => {
  // HACK mode
  const hack = Logic.createInitialState({ mod: "hack", speed: "classic", seed: 404 });
  Logic.startRun(hack);
  finishReady(hack);
  assert.equal(hack.empCharges, 1);

  // Put ROOT nearby (within 6 tiles) and CRON far away (> 6 tiles)
  hack.player.x = 11.5;
  hack.player.y = 12.5;
  hack.daemons[0].state = "chase";
  hack.daemons[0].x = 11.5;
  hack.daemons[0].y = 10.5;
  hack.daemons[3].state = "chase";
  hack.daemons[3].x = 1.5;
  hack.daemons[3].y = 1.5;

  const scoreBefore = hack.score;
  const empEvs = Logic.step(hack, { emp: true }, 0.02);
  const pulse = empEvs.find((e) => e.type === "emp_pulse");
  assert.ok(pulse, "EMP pulse fires in HACK mode");
  assert.equal(pulse.count, 1, "only daemons within 6.0 tiles are rebooted");
  assert.equal(hack.daemons[0].state, "returning", "nearby daemon reboots to returning");
  assert.equal(hack.daemons[3].state, "chase", "far daemon unaffected by EMP");
  assert.equal(hack.score, scoreBefore, "EMP awards 0 points (pure tactical escape)");
  assert.equal(hack.empCharges, 0);

  // Bonus Exploit collection restores +1 EMP charge (capped at 2)
  hack.bonus = { kind: "ssh", label: "[SSH]", points: 300, x: hack.player.x, y: hack.player.y, ttl: 5.0 };
  const bEvs = Logic.step(hack, {}, 0.02);
  assert.ok(bEvs.some((e) => e.type === "bonus_eaten" && e.empGained === true && e.points === 300));
  assert.equal(hack.empCharges, 1);

  // PURE mode has 0 EMP charges and blocks triggerEmp
  const pure = Logic.createInitialState({ mod: "pure", speed: "classic", seed: 405 });
  Logic.startRun(pure);
  finishReady(pure);
  assert.equal(pure.empCharges, 0);
  assert.equal(Logic.triggerEmp(pure, []), false);
});

test("stage clear awards Clean Route Bonus, unlocks next stage, and continueStage restores checkpoint fairly", () => {
  const state = Logic.createInitialState({ mod: "hack", speed: "classic", seed: 505 });
  Logic.startRun(state);
  finishReady(state);

  // Leave exactly 1 packet at player's tile
  for (let r = 0; r < C.ROWS; r += 1) {
    for (let c = 0; c < C.COLS; c += 1) {
      state.grid.items[r][c] = 0;
    }
  }
  const pCol = Math.floor(state.player.x);
  const pRow = Math.floor(state.player.y);
  state.grid.items[pRow][pCol] = 1;
  state.remainingPackets = 1;
  state.empCharges = 2;

  const clearEvs = Logic.step(state, {}, 0.02);
  const clearEv = clearEvs.find((e) => e.type === "stage_clear");
  assert.ok(clearEv, "eating final packet triggers stage_clear");
  assert.equal(clearEv.cleanRouteBonus, 2 * C.EMP_CLEAN_BONUS);
  assert.equal(state.phase, "stage_clear");
  assert.equal(state.unlockedStage, 2);

  // Advance to Node 02 and snapshot stageStartScore
  Logic.advanceStage(state);
  assert.equal(state.stage, 2);
  assert.equal(state.mazeName, "KERNEL LATTICE");
  const checkpointScore = state.stageStartScore;
  assert.equal(checkpointScore, state.score);
  finishReady(state);

  // Earn extra points on Node 02, then lose all 3 lives
  state.score += 750;
  for (let lose = 0; lose < 3; lose += 1) {
    state.daemons[0].state = "chase";
    state.daemons[0].x = state.player.x;
    state.daemons[0].y = state.player.y;
    Logic.step(state, {}, 0.02);
    assert.equal(state.phase, "respawn");
    for (let t = 0; t < 40; t += 1) {
      if (state.phase !== "respawn") break;
      Logic.step(state, {}, 0.05);
    }
    if (lose < 2) finishReady(state);
  }
  assert.equal(state.phase, "game_over");

  // Continue Stage must resume Node 02 at stageStartScore with 3 fresh lives
  const contEvs = Logic.continueStage(state);
  assert.ok(contEvs.some((e) => e.type === "stage_continue" && e.stage === 2));
  assert.equal(state.stage, 2);
  assert.equal(state.score, checkpointScore);
  assert.equal(state.lives, C.START_LIVES);
  assert.equal(state.phase, "ready");
});

test("single Phase state machine handles pause/resume/title and renderer enforces zero raw hex + Phaser 3.90 safety", () => {
  const state = Logic.createInitialState({ mod: "hack", speed: "turbo", seed: 606 });
  assert.equal(state.phase, "title");
  Logic.startRun(state);
  assert.equal(state.phase, "ready");
  Logic.pauseGame(state);
  assert.equal(state.phase, "paused");
  Logic.resumeGame(state);
  assert.equal(state.phase, "ready");
  Logic.returnToTitle(state);
  assert.equal(state.phase, "title");

  const gameJsPath = fileURLToPath(new URL("../data/web/pacman/game.js", import.meta.url));
  const gameJs = readFileSync(gameJsPath, "utf8");
  assert.equal(/#[0-9a-fA-F]{3,6}\b/.test(gameJs), false, "pacman/game.js must contain zero hardcoded hex colors");
  assert.equal(/\.ops\.speed\b/.test(gameJs), false, "pacman/game.js must not access undefined Phaser 3.90 .ops.speed");
});
