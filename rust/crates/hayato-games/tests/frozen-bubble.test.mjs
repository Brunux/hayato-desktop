import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const Logic = require("../data/web/frozen-bubble/logic.js");
const C = Logic.CONST;

function finishReady(state) {
  for (let i = 0; i < 30; i += 1) {
    if (state.phase === "aiming") break;
    Logic.step(state, {}, 0.05);
  }
  assert.equal(state.phase, "aiming", "should transition from ready to aiming");
}

function fireAndResolve(state, angleDeg = null) {
  if (angleDeg !== null) state.angleDeg = angleDeg;
  const allEvents = [];
  allEvents.push(...Logic.step(state, { fire: true }, 1 / 60));
  for (let i = 0; i < 240; i += 1) {
    if (state.phase === "aiming" || state.phase === "stage_clear" || state.phase === "game_over") break;
    allEvents.push(...Logic.step(state, {}, 1 / 60));
  }
  return allEvents;
}

test("hex adjacency is strictly symmetric for both parities and all 8 handcrafted nodes are valid & ceiling-anchored", () => {
  for (const parity of [0, 1]) {
    for (let r = 0; r < C.MAX_GRID_ROWS; r += 1) {
      const cols = Logic.rowCols(r, parity);
      assert.equal(cols, Logic.isRowOdd(r, parity) ? 7 : 8);
      for (let c = 0; c < cols; c += 1) {
        const nbs = Logic.getHexNeighbors(r, c, parity);
        for (const nb of nbs) {
          const back = Logic.getHexNeighbors(nb.r, nb.c, parity);
          assert.ok(
            back.some((x) => x.r === r && x.c === c),
            `parity ${parity}: (${nb.r},${nb.c}) must list (${r},${c}) as neighbor`
          );
        }
      }
    }
  }

  assert.equal(Logic.NODES.length, 8);
  for (let stage = 1; stage <= 8; stage += 1) {
    const s = Logic.createInitialState({ mode: "nodes", unlockedStage: 8, startStage: stage, seed: 100 + stage });
    assert.ok(s.totalBubbles > 0, `Node ${stage} (${s.nodeName}) must be non-empty`);
    // Verify every bubble in initial layout is reachable from row 0 (no floating starts) and above DANGER_ROW
    const visited = new Set();
    const q = [];
    for (let c = 0; c < Logic.rowCols(0, 0); c += 1) {
      if (s.grid[0][c]) {
        visited.add(`0,${c}`);
        q.push({ r: 0, c });
      }
    }
    while (q.length > 0) {
      const cur = q.shift();
      for (const nb of Logic.getHexNeighbors(cur.r, cur.c, 0)) {
        const k = `${nb.r},${nb.c}`;
        if (!visited.has(k) && s.grid[nb.r][nb.c]) {
          visited.add(k);
          q.push(nb);
        }
      }
    }
    assert.equal(visited.size, s.totalBubbles, `Node ${stage} (${s.nodeName}) must have zero detached starting bubbles`);
    for (let r = C.DANGER_ROW; r < C.MAX_GRID_ROWS; r += 1) {
      assert.equal(s.grid[r].some(Boolean), false, `Node ${stage} must start above danger line`);
    }
  }
});

test("deterministic seeded RNG produces bit-identical results across identical runs", () => {
  const runOnce = () => {
    const s = Logic.createInitialState({ mode: "nodes", mod: "hack", pressure: "classic", seed: 7777 });
    Logic.startRun(s);
    finishReady(s);
    const angles = [-32, 18, 54, -48, 0];
    for (const a of angles) {
      if (s.phase !== "aiming") break;
      fireAndResolve(s, a);
    }
    return {
      score: s.score,
      shots: s.shotsTakenTotal,
      cur: s.currentBubble,
      nxt: s.nextBubble,
      total: s.totalBubbles,
      grid: s.grid,
    };
  };
  assert.deepEqual(runOnce(), runOnce());
});

test("swept bank-shot reflects cleanly off walls, never overlaps, and matches computeAimPreview()", () => {
  const s = Logic.createInitialState({ mode: "nodes", mod: "pure", aim: "bank", seed: 202 });
  Logic.startRun(s);
  finishReady(s);

  // Clear lower rows so a +56 deg bank shot bounces cleanly off right wall before hitting top cluster
  for (let r = 1; r < C.MAX_GRID_ROWS; r += 1) {
    s.grid[r].fill(null);
  }
  s.angleDeg = 56;
  const preview = Logic.computeAimPreview(s);
  assert.ok(preview.bounces >= 1, "56 deg bank shot should bounce off right wall");
  assert.ok(preview.snapCell, "preview should predict a valid landing snap cell");
  assert.equal(s.grid[preview.snapCell.r][preview.snapCell.c], null, "predicted snap cell must be empty");

  // Ensure current bubble won't pop the cluster so we can verify exact resting cell
  s.currentBubble = { kind: "std", color: 5 };
  const evs = fireAndResolve(s, 56);
  const bounceEv = evs.find((e) => e.type === "wall_bounce");
  const snapEv = evs.find((e) => e.type === "snap");
  assert.ok(bounceEv && bounceEv.side === "right", "shot must emit right wall_bounce");
  assert.ok(snapEv, "shot must snap cleanly");
  assert.equal(snapEv.r, preview.snapCell.r, "actual snap row must match computeAimPreview()");
  assert.equal(snapEv.c, preview.snapCell.c, "actual snap col must match computeAimPreview()");
  assert.deepEqual(s.grid[snapEv.r][snapEv.c], { kind: "std", color: 5 });
});

test("match-3 clears connected component, drops unsupported cluster with avalanche bonus, and prunes extinct colors", () => {
  const s = Logic.createInitialState({ mode: "nodes", mod: "pure", pressure: "classic", seed: 303 });
  Logic.startRun(s);
  finishReady(s);

  // Build deterministic bridge:
  // Row 0: two RED (0) bubbles at (0,3) & (0,4), plus one BLUE (2) anchor at (0,0) so board doesn't clear
  // Row 1: hanging GREEN (1) bubble at (1,3) supported ONLY by (0,3)/(0,4)
  // Row 2: hanging AMBER (3) bubble at (2,3) supported ONLY by (1,3)
  for (let r = 0; r < C.MAX_GRID_ROWS; r += 1) s.grid[r].fill(null);
  s.grid[0][0] = { kind: "std", color: 2 };
  s.grid[0][3] = { kind: "std", color: 0 };
  s.grid[0][4] = { kind: "std", color: 0 };
  s.grid[1][3] = { kind: "std", color: 1 };
  s.grid[2][3] = { kind: "std", color: 3 };

  // Also test that firing a mismatched color (group of 1 or 2) does NOT clear
  s.currentBubble = { kind: "std", color: 0 };
  s.nextBubble = { kind: "std", color: 0 };
  // Shoot straight up at (0,3)/(0,4) -> hits (2,3) first? Let's place (1,3) & (2,3) off to the side at (1,4) and (2,5) so straight up hits (0,3)/(0,4)!
  s.grid[1][3] = null;
  s.grid[2][3] = null;
  s.grid[1][4] = { kind: "std", color: 1 }; // neighbors above: (0,4) and (0,5)=null
  s.grid[2][5] = { kind: "std", color: 3 }; // neighbors above: (1,4) and (1,5)=null

  // Aim slightly left of center toward (0,3) so we snap at (1,3), connecting (0,3)+(0,4)+(1,3) = 3 RED!
  const evs = fireAndResolve(s, -2);
  const popEv = evs.find((e) => e.type === "pop");
  assert.ok(popEv, "connecting 3 RED bubbles must pop");
  assert.equal(popEv.popped.length, 3, "exact 3 RED bubbles popped");
  assert.equal(popEv.dropped.length, 2, "both unsupported hanging bubbles (1,4) and (2,5) must avalanche drop");
  assert.equal(popEv.popPts, 3 * 50);
  assert.equal(popEv.dropPts, 100 * 2 * 2, "PURE avalanche bonus = 100 * d^2");

  // Only BLUE (2) remains alive on the board -> live color pruning must re-roll both launcher bubbles to color 2!
  assert.deepEqual(s.aliveColors, [2]);
  assert.equal(s.currentBubble.color, 2, "extinct colors pruned from currentBubble");
  assert.equal(s.nextBubble.color, 2, "extinct colors pruned from nextBubble");
});

test("compressor drop advances ceiling and danger-line breach triggers game_over cleanly", () => {
  const s = Logic.createInitialState({ mode: "nodes", mod: "pure", pressure: "hard", seed: 404 });
  Logic.startRun(s);
  finishReady(s);

  // Place a bubble on row 10 (safe at compressorSteps=0 -> effRow=10)
  for (let r = 0; r < C.MAX_GRID_ROWS; r += 1) s.grid[r].fill(null);
  for (let r = 0; r <= 10; r += 1) s.grid[r][0] = { kind: "std", color: 2 };
  s.shotsUntilDrop = 1;
  s.currentBubble = { kind: "std", color: 3 };
  s.nextBubble = { kind: "std", color: 3 };

  // Shot 1 drops compressorSteps 0 -> 1 (effRow becomes 11 = MAX_LEGAL_ROW -> still safe!)
  const ev1 = fireAndResolve(s, 30);
  assert.ok(ev1.some((e) => e.type === "compressor_drop" && e.steps === 1));
  assert.equal(s.phase, "aiming", "effRow 11 is still legal");

  // Shot 2 drops compressorSteps 1 -> 2 (effRow becomes 12 = DANGER_ROW -> breach -> game_over!)
  s.shotsUntilDrop = 1;
  const ev2 = fireAndResolve(s, 30);
  assert.ok(ev2.some((e) => e.type === "danger_breach"));
  assert.equal(s.phase, "game_over");
});

test("ENDLESS top-row injection flips parity, shifts rows preserving exact X coords, and populates row 0", () => {
  const s = Logic.createInitialState({ mode: "endless", mod: "pure", pressure: "classic", seed: 505 });
  Logic.startRun(s);
  finishReady(s);

  const markerBefore = s.grid[2][3];
  const xBefore = Logic.cellCenterX(2, 3, s.rowParityOffset);
  const parityBefore = s.rowParityOffset;
  s.shotsUntilDrop = 1;

  // Fire straight up at edge where it won't pop (2,3)
  s.currentBubble = { kind: "std", color: 5 };
  const evs = fireAndResolve(s, 45);
  assert.ok(evs.some((e) => e.type === "row_injected" && e.wave === 1));
  assert.equal(s.rowParityOffset, parityBefore ^ 1, "parity must flip on top-row injection");
  assert.deepEqual(s.grid[3][3], markerBefore, "existing bubble shifts cleanly from row 2 -> row 3");
  assert.equal(Logic.cellCenterX(3, 3, s.rowParityOffset), xBefore, "shifted bubble keeps exact X coordinate");
  assert.ok(s.grid[0].every(Boolean), "new anchored row 0 populated");
});

test("HACK vs PURE: [SWAP], [SU] multi-pair clear, [EMP] 1-ring purge, and [FRZ] cryo-lock behave deterministically", () => {
  // PURE blocks swap
  const pure = Logic.createInitialState({ mode: "nodes", mod: "pure", seed: 606 });
  Logic.startRun(pure);
  finishReady(pure);
  pure.currentBubble = { kind: "std", color: 0 };
  pure.nextBubble = { kind: "std", color: 1 };
  assert.equal(Logic.swapBubbles(pure, []), false);
  assert.equal(pure.currentBubble.color, 0);

  // HACK allows swap
  const hack = Logic.createInitialState({ mode: "nodes", mod: "hack", seed: 607 });
  Logic.startRun(hack);
  finishReady(hack);
  hack.currentBubble = { kind: "std", color: 0 };
  hack.nextBubble = { kind: "std", color: 1 };
  assert.equal(Logic.swapBubbles(hack, []), true);
  assert.equal(hack.currentBubble.color, 1);
  assert.equal(hack.nextBubble.color, 0);

  // [SU] Wildcard bridges TWO separate color pairs simultaneously!
  for (let r = 0; r < C.MAX_GRID_ROWS; r += 1) hack.grid[r].fill(null);
  hack.grid[0][0] = { kind: "std", color: 4 }; // anchor so board doesn't clear
  hack.grid[0][2] = { kind: "std", color: 0 };
  hack.grid[0][3] = { kind: "std", color: 0 };
  hack.grid[0][4] = { kind: "std", color: 1 };
  hack.grid[0][5] = { kind: "std", color: 1 };
  hack.currentBubble = { kind: "su", color: -1 };
  // Shoot straight up -> snaps at (1,3), which touches (0,3) RED and (0,4) GREEN!
  const suEvs = fireAndResolve(hack, 0);
  const suPop = suEvs.find((e) => e.type === "pop");
  assert.ok(suPop, "[SU] bridging two pairs must clear both clusters");
  assert.equal(suPop.popped.length, 5, "clears 2 RED + 2 GREEN + 1 [SU] = 5 bubbles");

  // [EMP] 1-ring radial purge detonates immediate neighbors + drops detached bubbles
  for (let r = 0; r < C.MAX_GRID_ROWS; r += 1) hack.grid[r].fill(null);
  hack.grid[0][0] = { kind: "std", color: 4 };
  hack.grid[0][3] = { kind: "std", color: 0 };
  hack.grid[0][4] = { kind: "std", color: 1 };
  hack.grid[1][4] = { kind: "std", color: 2 };
  hack.grid[2][5] = { kind: "std", color: 3 }; // supported only by (1,4)
  hack.currentBubble = { kind: "emp", color: -1 };
  const empEvs = fireAndResolve(hack, 0);
  assert.ok(empEvs.some((e) => e.type === "emp_blast"));
  const empPop = empEvs.find((e) => e.type === "pop");
  assert.ok(empPop && empPop.popped.length >= 3);
  assert.equal(hack.grid[2][5], null, "detached bubble beneath EMP blast must avalanche");

  // [FRZ] adds +3 freezeShots, pauses compressor, and dissolves without clogging if no match
  for (let r = 0; r < C.MAX_GRID_ROWS; r += 1) hack.grid[r].fill(null);
  hack.grid[0][3] = { kind: "std", color: 0 };
  hack.grid[0][4] = { kind: "std", color: 1 };
  hack.shotsUntilDrop = 2;
  hack.freezeShots = 0;
  hack.currentBubble = { kind: "frz", color: -1 };
  const frzEvs = fireAndResolve(hack, 0);
  assert.ok(frzEvs.some((e) => e.type === "cryo_lock" && e.freezeShots === 3));
  assert.equal(hack.freezeShots, 3);
  assert.equal(hack.shotsUntilDrop, 2, "[FRZ] shot itself does not decrement compressor countdown");
  assert.equal(hack.totalBubbles, 2, "[FRZ] dissolves cleanly without clogging the board");
});

test("lifecycle, angle clamping/centering, stage clear & continueStage checkpoint, and renderer safety guards", () => {
  const s = Logic.createInitialState({ mode: "nodes", mod: "hack", seed: 808 });
  assert.equal(s.phase, "title");
  Logic.startRun(s);
  finishReady(s);

  // Angle clamping [-76, +76] and Down resets to 0
  for (let i = 0; i < 60; i += 1) Logic.step(s, { aimAxis: 1 }, 0.05);
  assert.equal(s.angleDeg, C.MAX_ANGLE_DEG);
  Logic.step(s, { centerAim: true }, 0.05);
  assert.equal(s.angleDeg, 0);

  // Pause mid-flight preserves exact firing phase
  Logic.step(s, { fire: true }, 1 / 60);
  assert.equal(s.phase, "firing");
  Logic.pauseGame(s);
  assert.equal(s.phase, "paused");
  Logic.resumeGame(s);
  assert.equal(s.phase, "firing");

  // Clear Node 01 -> unlock Node 02 -> fail Node 02 -> continueStage restores checkpoint
  Logic.startRun(s);
  finishReady(s);
  for (let r = 0; r < C.MAX_GRID_ROWS; r += 1) s.grid[r].fill(null);
  s.grid[0][3] = { kind: "std", color: 0 };
  s.grid[0][4] = { kind: "std", color: 0 };
  s.currentBubble = { kind: "std", color: 0 };
  const clrEvs = fireAndResolve(s, 0);
  assert.ok(clrEvs.some((e) => e.type === "stage_clear" && e.stage === 1));
  assert.equal(s.phase, "stage_clear");
  assert.equal(s.unlockedStage, 2);

  Logic.advanceStage(s);
  assert.equal(s.stage, 2);
  const checkpointScore = s.stageStartScore;
  finishReady(s);
  s.score += 500;
  s.phase = "game_over";
  Logic.continueStage(s);
  assert.equal(s.stage, 2);
  assert.equal(s.score, checkpointScore);
  assert.equal(s.phase, "ready");

  const gameJsPath = fileURLToPath(new URL("../data/web/frozen-bubble/game.js", import.meta.url));
  const gameJs = readFileSync(gameJsPath, "utf8");
  assert.equal(/#[0-9a-fA-F]{3,6}\b/.test(gameJs), false, "frozen-bubble/game.js must contain zero hardcoded hex colors");
  assert.equal(/\.ops\.speed\b/.test(gameJs), false, "frozen-bubble/game.js must not access undefined Phaser 3.90 .ops.speed");
  assert.equal(/\benablePointer(X|Y)\b|pointermove/.test(gameJs), false, "frozen-bubble/game.js must strictly prohibit mouse aiming");
  assert.equal(/\bshell\.setHud\b/.test(gameJs), true, "frozen-bubble/game.js must use valid HayatoArcade shell.setHud API");
});
