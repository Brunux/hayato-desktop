/* Frozen Bubble // Packet Purge — Pure Deterministic Staggered-Hex Bubble Simulation
 *
 * Zero DOM or Phaser dependencies so 8/7 parity-safe hex adjacency, swept sub-step
 * collision & wall reflection, deterministic hex snapping, match-3 BFS, ceiling-BFS
 * avalanche drops, live color pruning, hydraulic compressor / Endless top-row
 * injection, [SWAP]/[SU]/[EMP]/[FRZ] Cyberdeck mods, and fair Stage Checkpoint
 * Continuation (`continueStage`) are verified headlessly under `node --test`.
 */
((root, factory) => {
  const api = factory();
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else {
    root.FrozenBubbleLogic = api;
  }
})(typeof globalThis !== "undefined" ? globalThis : window, () => {
  "use strict";

  const CONST = Object.freeze({
    WIDTH: 960,
    HEIGHT: 580,
    CENTER_X: 480,
    CENTER_Y: 290,

    // Central 8/7 staggered hex chamber
    WALL_LEFT: 336,
    WALL_RIGHT: 624,
    PLAY_W: 288, // 8 * 36 exact
    CHAMBER_TOP: 42,
    CHAMBER_BOTTOM: 540,

    BUBBLE_D: 36,
    BUBBLE_R: 18,
    ROW_H: 31, // Math.round(18 * Math.sqrt(3))
    COLS_EVEN: 8,
    COLS_ODD: 7,
    MAX_LEGAL_ROW: 11,
    DANGER_ROW: 12,
    MAX_GRID_ROWS: 14,

    COMP_H: 28,
    CEIL_BASE_Y: 70, // CHAMBER_TOP + COMP_H
    DANGER_Y: 446,

    TURRET_X: 480,
    TURRET_Y: 498,
    MIN_ANGLE_DEG: -76,
    MAX_ANGLE_DEG: 76,
    AIM_SLOW_DPS: 36,
    AIM_FAST_DPS: 82,
    AIM_RAMP_SEC: 0.14,

    SHOT_SPEED: 740,
    MAX_STEP_PX: 3.5,
    COLLISION_DIST: 36 * 0.84, // 30.24 px for clean gap-threading

    READY_SEC: 0.9,
    READY_EARLY_LOCK_SEC: 0.22,
    RESOLVE_NORMAL_SEC: 0.2,
    RESOLVE_AVALANCHE_SEC: 0.4,
    RESOLVE_CLEAR_SEC: 0.52,
    RESOLVE_BREACH_SEC: 0.42,

    NUM_COLORS: 6,
    MAX_START_STAGE: 8,
    FREEZE_ADD_SHOTS: 3,
    FREEZE_MAX_SHOTS: 6,
    EXPLOIT_POP_CHARGE: 6,
    EXPLOIT_DROP_CHARGE: 10,
    EXPLOIT_STREAK_CHARGE: 8,

    MAX_FRAME_DT: 0.05,
  });

  const MODES = Object.freeze({
    nodes: { id: "nodes", label: "NODES" },
    endless: { id: "endless", label: "ENDLESS" },
  });

  const MODS = Object.freeze({
    hack: { id: "hack", label: "HACK" },
    pure: { id: "pure", label: "PURE" },
  });

  const PRESSURES = Object.freeze({
    classic: { id: "classic", label: "CLASSIC" },
    hard: { id: "hard", label: "HARD" },
  });

  const AIM_MODES = Object.freeze({
    bank: { id: "bank", label: "BANK" },
    short: { id: "short", label: "SHORT" },
  });

  const BUBBLE_META = Object.freeze([
    { id: 0, code: "SIG", name: "DIAMOND", glyph: "◆" },
    { id: 1, code: "SYN", name: "TRIANGLE", glyph: "▲" },
    { id: 2, code: "BLK", name: "SQUARE", glyph: "■" },
    { id: 3, code: "NOD", name: "CIRCLE", glyph: "◉" },
    { id: 4, code: "XOR", name: "OCTAGON", glyph: "×" },
    { id: 5, code: "HEX", name: "HEXAGON", glyph: "◇" },
  ]);

  // 8 handcrafted Cyberdeck puzzle nodes (even rows 8 chars, odd rows 7 chars).
  // Every occupied cell is anchored directly or indirectly to row 0.
  const NODES = Object.freeze([
    {
      id: 0,
      name: "INIT HANDSHAKE",
      colors: 4,
      dropClassic: 9,
      dropHard: 7,
      parShots: 16,
      rows: [
        "00112233",
        "0011223",
        "11223300",
        ".122330",
      ],
    },
    {
      id: 1,
      name: "PORT TUNNEL",
      colors: 4,
      dropClassic: 9,
      dropHard: 7,
      parShots: 20,
      rows: [
        "001..100",
        "011..10",
        "220..022",
        "230..32",
        "33....33",
      ],
    },
    {
      id: 2,
      name: "BRIDGE ARCH",
      colors: 5,
      dropClassic: 8,
      dropHard: 6,
      parShots: 22,
      rows: [
        "00....00",
        "011..10",
        "11222211",
        ".233332",
        "..3443..",
      ],
    },
    {
      id: 3,
      name: "HEX MATRIX",
      colors: 5,
      dropClassic: 8,
      dropHard: 6,
      parShots: 24,
      rows: [
        "01234012",
        "1234012",
        "23401234",
        "3401234",
        ".40123.",
      ],
    },
    {
      id: 4,
      name: "FIREWALL GATE",
      colors: 5,
      dropClassic: 7,
      dropHard: 5,
      parShots: 26,
      rows: [
        "00222200",
        "0122210",
        "11333311",
        "1433341",
        ".444444.",
        "..4..4.",
      ],
    },
    {
      id: 5,
      name: "DAEMON SPINE",
      colors: 6,
      dropClassic: 7,
      dropHard: 5,
      parShots: 28,
      rows: [
        "00122100",
        "0132310",
        ".13431..",
        "..444..",
        "..5455..",
        "...55..",
      ],
    },
    {
      id: 6,
      name: "CRYPTO LATTICE",
      colors: 6,
      dropClassic: 6,
      dropHard: 5,
      parShots: 30,
      rows: [
        "01023454",
        "1023454",
        "22345432",
        ".34543.",
        ".450054.",
        "..5005.",
        "...11...",
      ],
    },
    {
      id: 7,
      name: "ROOT KERNEL",
      colors: 6,
      dropClassic: 6,
      dropHard: 4,
      parShots: 34,
      rows: [
        "00122100",
        "0132310",
        "11344311",
        "2345432",
        "22555522",
        ".350053",
        "..0110..",
      ],
    },
  ]);

  function clamp(v, lo, hi) {
    return Math.max(lo, Math.min(hi, v));
  }

  function clampInt(v, lo, hi) {
    return Math.max(lo, Math.min(hi, Math.floor(Number(v) || lo)));
  }

  function nextRand(state) {
    state.rngState = (state.rngState + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state.rngState ^ (state.rngState >>> 15), 1 | state.rngState);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  }

  function isRowOdd(row, parityOffset = 0) {
    return ((row + parityOffset) & 1) === 1;
  }

  function rowCols(row, parityOffset = 0) {
    return isRowOdd(row, parityOffset) ? CONST.COLS_ODD : CONST.COLS_EVEN;
  }

  function cellCenterX(row, col, parityOffset = 0) {
    const startX = isRowOdd(row, parityOffset) ? CONST.BUBBLE_D : CONST.BUBBLE_R;
    return CONST.WALL_LEFT + startX + col * CONST.BUBBLE_D;
  }

  function cellCenterY(row, compressorSteps = 0) {
    return CONST.CEIL_BASE_Y + compressorSteps * CONST.ROW_H + CONST.BUBBLE_R + row * CONST.ROW_H;
  }

  function ceilingY(compressorSteps = 0) {
    return CONST.CEIL_BASE_Y + compressorSteps * CONST.ROW_H;
  }

  function getHexNeighbors(row, col, parityOffset = 0) {
    const odd = isRowOdd(row, parityOffset);
    const deltas = odd
      ? [
          [0, -1],
          [0, 1],
          [-1, 0],
          [-1, 1],
          [1, 0],
          [1, 1],
        ]
      : [
          [0, -1],
          [0, 1],
          [-1, -1],
          [-1, 0],
          [1, -1],
          [1, 0],
        ];
    const out = [];
    for (const [dr, dc] of deltas) {
      const nr = row + dr;
      const nc = col + dc;
      if (nr < 0 || nr >= CONST.MAX_GRID_ROWS) continue;
      if (nc < 0 || nc >= rowCols(nr, parityOffset)) continue;
      out.push({ r: nr, c: nc });
    }
    return out;
  }

  function createEmptyGrid(parityOffset = 0) {
    const grid = [];
    for (let r = 0; r < CONST.MAX_GRID_ROWS; r += 1) {
      grid.push(Array(rowCols(r, parityOffset)).fill(null));
    }
    return grid;
  }

  function getNodeDef(stageNum) {
    const idx = (Math.max(1, Math.floor(stageNum || 1)) - 1) % NODES.length;
    return NODES[idx];
  }

  function dropIntervalFor(config, stageNum, endlessWave = 0) {
    const isHard = config.pressure === "hard";
    if (config.mode === "endless") {
      const base = isHard ? 5 : 7;
      return Math.max(4, base - Math.floor(endlessWave / 6));
    }
    const def = getNodeDef(stageNum);
    const loop = Math.floor((Math.max(1, stageNum) - 1) / NODES.length);
    const base = isHard ? def.dropHard : def.dropClassic;
    return Math.max(4, base - loop);
  }

  function bestKey(config) {
    return `frozen-bubble.${config.mode}.${config.mod}.${config.pressure}`;
  }

  function modeBadge(config, stage = 1) {
    const m = config.mode === "nodes" ? `N${String(stage).padStart(2, "0")}` : "ENDLESS";
    const mod = (MODS[config.mod] || MODS.hack).label;
    const aim = (AIM_MODES[config.aim] || AIM_MODES.bank).label;
    return `${m} · ${mod} · ${aim}`;
  }

  function countAliveColors(grid, parityOffset = 0) {
    const counts = Array(CONST.NUM_COLORS).fill(0);
    let total = 0;
    for (let r = 0; r < CONST.MAX_GRID_ROWS; r += 1) {
      const cols = rowCols(r, parityOffset);
      for (let c = 0; c < cols; c += 1) {
        const cell = grid[r][c];
        if (!cell) continue;
        total += 1;
        if (cell.kind === "std" && cell.color >= 0 && cell.color < CONST.NUM_COLORS) {
          counts[cell.color] += 1;
        }
      }
    }
    const alive = [];
    for (let k = 0; k < CONST.NUM_COLORS; k += 1) {
      if (counts[k] > 0) alive.push(k);
    }
    return { counts, alive, total };
  }

  function pickRandomColor(state, aliveColors) {
    const pool = aliveColors && aliveColors.length > 0 ? aliveColors : [0, 1, 2, 3];
    return pool[Math.floor(nextRand(state) * pool.length)];
  }

  function makeBubble(kind, color = -1) {
    return { kind, color };
  }

  function pickExploitKind(state) {
    // Context-aware weighted selection: favor [FRZ] when compressor is low, [EMP] when crowded, [SU] otherwise
    const lowShots = state.shotsUntilDrop <= 2 && state.freezeShots === 0;
    const wSu = 2.2;
    const wEmp = state.totalBubbles >= 18 ? 2.4 : 1.4;
    const wFrz = lowShots ? 2.6 : 1.1;
    const roll = nextRand(state) * (wSu + wEmp + wFrz);
    if (roll < wSu) return "su";
    if (roll < wSu + wEmp) return "emp";
    return "frz";
  }

  function hasExploitInLauncher(state) {
    return (
      (state.currentBubble && state.currentBubble.kind !== "std") ||
      (state.nextBubble && state.nextBubble.kind !== "std")
    );
  }

  function dealNextBubble(state, aliveColors) {
    if (
      state.config.mod === "hack" &&
      state.exploitCharge >= 100 &&
      !hasExploitInLauncher(state)
    ) {
      state.exploitCharge = 0;
      return makeBubble(pickExploitKind(state), -1);
    }
    return makeBubble("std", pickRandomColor(state, aliveColors));
  }

  function pruneLauncherColors(state) {
    const info = countAliveColors(state.grid, state.rowParityOffset);
    state.colorCounts = info.counts;
    state.aliveColors = info.alive;
    state.totalBubbles = info.total;
    if (info.alive.length === 0) return;

    if (
      state.currentBubble &&
      state.currentBubble.kind === "std" &&
      !info.alive.includes(state.currentBubble.color)
    ) {
      state.currentBubble = makeBubble("std", pickRandomColor(state, info.alive));
    }
    if (
      state.nextBubble &&
      state.nextBubble.kind === "std" &&
      !info.alive.includes(state.nextBubble.color)
    ) {
      state.nextBubble = makeBubble("std", pickRandomColor(state, info.alive));
    }
  }

  function generateSeededRow(state, cols, numColors) {
    const row = Array(cols).fill(null);
    let prevColor = -1;
    for (let c = 0; c < cols; c += 1) {
      // Slight 38% pairing affinity for satisfying combos while remaining deterministic
      let colId;
      if (prevColor >= 0 && nextRand(state) < 0.38) {
        colId = prevColor;
      } else {
        colId = Math.floor(nextRand(state) * numColors);
      }
      row[c] = makeBubble("std", colId);
      prevColor = colId;
    }
    return row;
  }

  function loadStage(state, stageNum) {
    const isNodes = state.config.mode === "nodes";
    const s = isNodes ? clampInt(stageNum, 1, 99) : 1;
    state.stage = s;
    state.rowParityOffset = 0;
    state.compressorSteps = 0;
    state.endlessWaves = 0;
    state.freezeShots = 0;
    state.stageShots = 0;
    state.streak = 0;
    state.exploitCharge = 0;
    state.angleDeg = 0;
    state.aimHoldSec = 0;
    state.shot = null;
    state.pendingOutcome = null;
    state.resolveTimer = 0;
    state.stageClearBonus = 0;
    state.lastDropCount = 0;

    state.grid = createEmptyGrid(0);

    if (isNodes) {
      const def = getNodeDef(s);
      state.nodeId = def.id;
      state.nodeName = def.name;
      state.parShots = def.parShots;
      for (let r = 0; r < def.rows.length; r += 1) {
        const str = def.rows[r];
        const maxC = rowCols(r, 0);
        for (let c = 0; c < Math.min(str.length, maxC); c += 1) {
          const ch = str[c];
          if (ch >= "0" && ch <= "5") {
            state.grid[r][c] = makeBubble("std", Number(ch));
          }
        }
      }
    } else {
      state.nodeId = 0;
      state.nodeName = "ENDLESS SURVIVAL";
      state.parShots = 0;
      for (let r = 0; r < 5; r += 1) {
        state.grid[r] = generateSeededRow(state, rowCols(r, 0), 4);
      }
    }

    state.dropInterval = dropIntervalFor(state.config, s, 0);
    state.shotsUntilDrop = state.dropInterval;

    const info = countAliveColors(state.grid, state.rowParityOffset);
    state.colorCounts = info.counts;
    state.aliveColors = info.alive;
    state.totalBubbles = info.total;
    state.initialBubbles = info.total;

    state.currentBubble = makeBubble("std", pickRandomColor(state, info.alive));
    state.nextBubble = makeBubble("std", pickRandomColor(state, info.alive));
  }

  function createInitialState(opts = {}) {
    const mode = MODES[opts.mode] ? opts.mode : "nodes";
    const mod = MODS[opts.mod] ? opts.mod : "hack";
    const pressure = PRESSURES[opts.pressure] ? opts.pressure : "classic";
    const aim = AIM_MODES[opts.aim] ? opts.aim : "bank";
    const unlockedStage = clampInt(opts.unlockedStage || 1, 1, CONST.MAX_START_STAGE);
    const startStage = clampInt(opts.startStage || 1, 1, unlockedStage);
    const seed = (opts.seed >>> 0) || 0x46525a42;

    const state = {
      phase: "title", // title | ready | aiming | firing | resolving | stage_clear | paused | game_over
      pausedFrom: null,
      rngState: seed,
      config: { mode, mod, pressure, aim, startStage },

      score: 0,
      stageStartScore: 0,
      bestScore: Math.max(0, Math.floor(opts.bestScore || 0)),
      isNewBest: false,
      shotsTakenTotal: 0,
      poppedTotal: 0,
      droppedTotal: 0,
      maxAvalanche: 0,
      maxStreak: 0,

      stage: startStage,
      unlockedStage,
      nodeId: 0,
      nodeName: NODES[0].name,
      parShots: NODES[0].parShots,
      stageShots: 0,
      stageClearBonus: 0,

      grid: [],
      rowParityOffset: 0,
      compressorSteps: 0,
      endlessWaves: 0,
      dropInterval: 9,
      shotsUntilDrop: 9,
      freezeShots: 0,
      colorCounts: Array(CONST.NUM_COLORS).fill(0),
      aliveColors: [],
      totalBubbles: 0,
      initialBubbles: 0,

      angleDeg: 0,
      aimHoldSec: 0,
      currentBubble: null,
      nextBubble: null,
      shot: null, // { x, y, vx, vy, bubble, bounces }
      streak: 0,
      exploitCharge: 0,
      lastDropCount: 0,

      readyTimer: 0,
      readyElapsed: 0,
      resolveTimer: 0,
      pendingOutcome: null, // "aiming" | "stage_clear" | "game_over"
    };

    loadStage(state, startStage);
    return state;
  }

  function setConfig(state, partial = {}) {
    if (partial.mode && MODES[partial.mode]) state.config.mode = partial.mode;
    if (partial.mod && MODS[partial.mod]) state.config.mod = partial.mod;
    if (partial.pressure && PRESSURES[partial.pressure]) state.config.pressure = partial.pressure;
    if (partial.aim && AIM_MODES[partial.aim]) state.config.aim = partial.aim;
    if (typeof partial.unlockedStage === "number" && Number.isFinite(partial.unlockedStage)) {
      state.unlockedStage = clampInt(partial.unlockedStage, 1, CONST.MAX_START_STAGE);
      state.config.startStage = clampInt(state.config.startStage, 1, state.unlockedStage);
    }
    if (typeof partial.startStage === "number" && Number.isFinite(partial.startStage)) {
      state.config.startStage = clampInt(partial.startStage, 1, state.unlockedStage);
    }
    if (typeof partial.bestScore === "number" && Number.isFinite(partial.bestScore)) {
      state.bestScore = Math.max(0, Math.floor(partial.bestScore));
    }
    if (state.phase === "title") {
      loadStage(state, state.config.startStage);
    }
    return state.config;
  }

  function addScore(state, pts) {
    const clean = Math.max(0, Math.round(pts));
    state.score += clean;
    if (state.score > state.bestScore) {
      state.bestScore = state.score;
      state.isNewBest = true;
    }
    return clean;
  }

  function startRun(state, overrideStage = null) {
    const targetStage =
      state.config.mode === "nodes"
        ? overrideStage !== null && overrideStage !== undefined
          ? clampInt(overrideStage, 1, state.unlockedStage)
          : clampInt(state.config.startStage || 1, 1, state.unlockedStage)
        : 1;

    state.score = 0;
    state.stageStartScore = 0;
    state.isNewBest = false;
    state.shotsTakenTotal = 0;
    state.poppedTotal = 0;
    state.droppedTotal = 0;
    state.maxAvalanche = 0;
    state.maxStreak = 0;
    state.pausedFrom = null;

    loadStage(state, targetStage);
    state.phase = "ready";
    state.readyTimer = CONST.READY_SEC;
    state.readyElapsed = 0;
    return [{ type: "run_start", mode: state.config.mode, stage: state.stage, nodeName: state.nodeName }];
  }

  function advanceStage(state) {
    const nextStage = state.stage + 1;
    state.stageStartScore = state.score;
    state.pausedFrom = null;
    loadStage(state, nextStage);
    state.phase = "ready";
    state.readyTimer = CONST.READY_SEC;
    state.readyElapsed = 0;
    return [{ type: "stage_start", stage: state.stage, nodeName: state.nodeName }];
  }

  function continueStage(state) {
    if (state.config.mode !== "nodes") {
      return startRun(state);
    }
    state.score = state.stageStartScore;
    state.pausedFrom = null;
    loadStage(state, state.stage);
    state.phase = "ready";
    state.readyTimer = CONST.READY_SEC;
    state.readyElapsed = 0;
    return [{ type: "stage_continue", stage: state.stage, score: state.score, nodeName: state.nodeName }];
  }

  function pauseGame(state) {
    if (
      state.phase === "ready" ||
      state.phase === "aiming" ||
      state.phase === "firing" ||
      state.phase === "resolving"
    ) {
      state.pausedFrom = state.phase;
      state.phase = "paused";
      return [{ type: "paused" }];
    }
    return [];
  }

  function resumeGame(state) {
    if (state.phase === "paused") {
      state.phase = state.pausedFrom || "aiming";
      state.pausedFrom = null;
      return [{ type: "resumed" }];
    }
    return [];
  }

  function returnToTitle(state) {
    state.phase = "title";
    state.pausedFrom = null;
    loadStage(state, state.config.startStage);
    return [{ type: "returned_to_title" }];
  }

  function swapBubbles(state, events) {
    if (state.phase !== "aiming" && state.phase !== "ready") return false;
    if (state.config.mod !== "hack") return false;
    if (!state.currentBubble || !state.nextBubble) return false;
    const tmp = state.currentBubble;
    state.currentBubble = state.nextBubble;
    state.nextBubble = tmp;
    if (events) events.push({ type: "swap", current: state.currentBubble, next: state.nextBubble });
    return true;
  }

  function centerAim(state) {
    state.angleDeg = 0;
    state.aimHoldSec = 0;
  }

  function fireShot(state, events) {
    if (state.phase !== "aiming") return false;
    if (!state.currentBubble) return false;

    const rad = (state.angleDeg * Math.PI) / 180;
    const vx = Math.sin(rad) * CONST.SHOT_SPEED;
    const vy = -Math.cos(rad) * CONST.SHOT_SPEED;
    const launched = state.currentBubble;

    state.shot = {
      x: CONST.TURRET_X,
      y: CONST.TURRET_Y,
      vx,
      vy,
      bubble: launched,
      bounces: 0,
    };

    state.currentBubble = state.nextBubble;
    state.nextBubble = dealNextBubble(state, state.aliveColors);
    state.shotsTakenTotal += 1;
    state.stageShots += 1;
    state.phase = "firing";

    if (events) {
      events.push({
        type: "launch",
        angleDeg: state.angleDeg,
        bubble: launched,
        isExploit: launched.kind !== "std",
      });
    }
    return true;
  }

  function findHitBubble(grid, parityOffset, compressorSteps, x, y) {
    const distSqMax = CONST.COLLISION_DIST * CONST.COLLISION_DIST;
    let best = null;
    let bestD2 = Infinity;
    for (let r = 0; r < CONST.MAX_GRID_ROWS; r += 1) {
      const cy = cellCenterY(r, compressorSteps);
      const dy = y - cy;
      if (dy * dy > distSqMax) continue;
      const cols = rowCols(r, parityOffset);
      for (let c = 0; c < cols; c += 1) {
        if (!grid[r][c]) continue;
        const cx = cellCenterX(r, c, parityOffset);
        const dx = x - cx;
        const d2 = dx * dx + dy * dy;
        if (d2 <= distSqMax && d2 < bestD2) {
          bestD2 = d2;
          best = { r, c, cell: grid[r][c] };
        }
      }
    }
    return best;
  }

  function chooseSnapCell(grid, parityOffset, compressorSteps, x, y, hitCell) {
    let candidates = [];
    if (!hitCell) {
      const cols0 = rowCols(0, parityOffset);
      for (let c = 0; c < cols0; c += 1) {
        if (!grid[0][c]) candidates.push({ r: 0, c });
      }
    } else {
      for (const nb of getHexNeighbors(hitCell.r, hitCell.c, parityOffset)) {
        if (!grid[nb.r][nb.c]) candidates.push(nb);
      }
    }

    // Fallback if all direct neighbors occupied: nearest anchored open cell within +/-2 rows
    if (candidates.length === 0) {
      const estRow = clampInt(
        Math.round((y - ceilingY(compressorSteps) - CONST.BUBBLE_R) / CONST.ROW_H),
        0,
        CONST.MAX_GRID_ROWS - 1
      );
      const rLo = Math.max(0, estRow - 2);
      const rHi = Math.min(CONST.MAX_GRID_ROWS - 1, estRow + 2);
      for (let r = rLo; r <= rHi; r += 1) {
        const cols = rowCols(r, parityOffset);
        for (let c = 0; c < cols; c += 1) {
          if (grid[r][c]) continue;
          const anchored =
            r === 0 || getHexNeighbors(r, c, parityOffset).some((nb) => Boolean(grid[nb.r][nb.c]));
          if (anchored) candidates.push({ r, c });
        }
      }
    }

    if (candidates.length === 0) return null;

    let best = candidates[0];
    let bestD2 = Infinity;
    for (const cand of candidates) {
      const cx = cellCenterX(cand.r, cand.c, parityOffset);
      const cy = cellCenterY(cand.r, compressorSteps);
      const d2 = (cx - x) * (cx - x) + (cy - y) * (cy - y);
      if (
        d2 < bestD2 - 1e-6 ||
        (Math.abs(d2 - bestD2) <= 1e-6 && (cand.r < best.r || (cand.r === best.r && cand.c < best.c)))
      ) {
        bestD2 = d2;
        best = cand;
      }
    }
    return best;
  }

  function computeAimPreview(state) {
    const rad = (state.angleDeg * Math.PI) / 180;
    let vx = Math.sin(rad);
    let vy = -Math.cos(rad);
    let x = CONST.TURRET_X;
    let y = CONST.TURRET_Y;
    const minX = CONST.WALL_LEFT + CONST.BUBBLE_R;
    const maxX = CONST.WALL_RIGHT - CONST.BUBBLE_R;
    const ceilContactY = ceilingY(state.compressorSteps) + CONST.BUBBLE_R;

    const maxBounces = state.config.aim === "bank" ? 2 : 0;
    const maxDist = state.config.aim === "bank" ? 960 : 170;

    const points = [{ x, y, bounce: false }];
    let bounces = 0;
    let traveled = 0;
    let hitCell = null;
    let snapped = false;

    while (traveled < maxDist) {
      const step = Math.min(CONST.MAX_STEP_PX, maxDist - traveled);
      x += vx * step;
      y += vy * step;
      traveled += step;

      if (x <= minX) {
        if (bounces >= maxBounces) {
          points.push({ x: minX, y, bounce: false });
          break;
        }
        x = minX + (minX - x);
        vx = -vx;
        bounces += 1;
        points.push({ x: minX, y, bounce: true, side: "left" });
      } else if (x >= maxX) {
        if (bounces >= maxBounces) {
          points.push({ x: maxX, y, bounce: false });
          break;
        }
        x = maxX - (x - maxX);
        vx = -vx;
        bounces += 1;
        points.push({ x: maxX, y, bounce: true, side: "right" });
      }

      if (y <= ceilContactY) {
        y = ceilContactY;
        points.push({ x, y, bounce: false });
        snapped = true;
        break;
      }

      const hit = findHitBubble(state.grid, state.rowParityOffset, state.compressorSteps, x, y);
      if (hit) {
        hitCell = hit;
        points.push({ x, y, bounce: false });
        snapped = true;
        break;
      }
    }

    if (!snapped) {
      points.push({ x, y, bounce: false });
    }

    const snapCell = snapped
      ? chooseSnapCell(state.grid, state.rowParityOffset, state.compressorSteps, x, y, hitCell)
      : null;

    return { points, bounces, hitCell, snapCell };
  }

  function findColorCluster(grid, parityOffset, startR, startC, targetColor) {
    const visited = new Set();
    const q = [{ r: startR, c: startC, dist: 0 }];
    visited.add(`${startR},${startC}`);
    const out = [];
    while (q.length > 0) {
      const cur = q.shift();
      out.push(cur);
      for (const nb of getHexNeighbors(cur.r, cur.c, parityOffset)) {
        const k = `${nb.r},${nb.c}`;
        if (visited.has(k)) continue;
        const cell = grid[nb.r][nb.c];
        if (!cell) continue;
        if (cell.kind === "su" || (cell.kind === "std" && cell.color === targetColor)) {
          visited.add(k);
          q.push({ r: nb.r, c: nb.c, dist: cur.dist + 1 });
        }
      }
    }
    return out;
  }

  function findUnsupportedCells(grid, parityOffset) {
    const supported = new Set();
    const q = [];
    const cols0 = rowCols(0, parityOffset);
    for (let c = 0; c < cols0; c += 1) {
      if (grid[0][c]) {
        supported.add(`0,${c}`);
        q.push({ r: 0, c });
      }
    }
    while (q.length > 0) {
      const cur = q.shift();
      for (const nb of getHexNeighbors(cur.r, cur.c, parityOffset)) {
        const k = `${nb.r},${nb.c}`;
        if (supported.has(k) || !grid[nb.r][nb.c]) continue;
        supported.add(k);
        q.push(nb);
      }
    }

    const detached = [];
    for (let r = 0; r < CONST.MAX_GRID_ROWS; r += 1) {
      const cols = rowCols(r, parityOffset);
      for (let c = 0; c < cols; c += 1) {
        if (grid[r][c] && !supported.has(`${r},${c}`)) {
          detached.push({ r, c, cell: grid[r][c] });
        }
      }
    }
    return detached;
  }

  function hasDangerBreach(state) {
    for (let r = 0; r < CONST.MAX_GRID_ROWS; r += 1) {
      const cols = rowCols(r, state.rowParityOffset);
      for (let c = 0; c < cols; c += 1) {
        if (state.grid[r][c] && r + state.compressorSteps >= CONST.DANGER_ROW) {
          return true;
        }
      }
    }
    return false;
  }

  function applyEndlessInjection(state, events) {
    const newParity = state.rowParityOffset ^ 1;
    const nextGrid = createEmptyGrid(newParity);
    // Shift every existing row down by 1 -> preserves exact X positions because (r+1 + newParity) % 2 === (r + oldParity) % 2!
    for (let r = CONST.MAX_GRID_ROWS - 2; r >= 0; r -= 1) {
      const srcCols = rowCols(r, state.rowParityOffset);
      for (let c = 0; c < srcCols; c += 1) {
        nextGrid[r + 1][c] = state.grid[r][c];
      }
    }
    state.endlessWaves += 1;
    const numColors = state.endlessWaves >= 9 ? 6 : state.endlessWaves >= 4 ? 5 : 4;
    nextGrid[0] = generateSeededRow(state, rowCols(0, newParity), numColors);
    state.rowParityOffset = newParity;
    state.grid = nextGrid;
    state.dropInterval = dropIntervalFor(state.config, state.stage, state.endlessWaves);
    state.shotsUntilDrop = state.dropInterval;
    if (events) events.push({ type: "row_injected", wave: state.endlessWaves });
  }

  function resolveSnap(state, hitCell, events) {
    const shot = state.shot;
    const snap = chooseSnapCell(
      state.grid,
      state.rowParityOffset,
      state.compressorSteps,
      shot.x,
      shot.y,
      hitCell
    );
    state.shot = null;

    if (!snap) {
      state.pendingOutcome = "game_over";
      state.phase = "resolving";
      state.resolveTimer = CONST.RESOLVE_BREACH_SEC;
      events.push({ type: "danger_breach" });
      return;
    }

    const b = shot.bubble;
    const snapX = cellCenterX(snap.r, snap.c, state.rowParityOffset);
    const snapY = cellCenterY(snap.r, state.compressorSteps);
    state.grid[snap.r][snap.c] = b;

    events.push({
      type: "snap",
      r: snap.r,
      c: snap.c,
      x: snapX,
      y: snapY,
      bubble: b,
      bounces: shot.bounces,
    });

    const poppedMap = new Map();
    const addPop = (r, c, dist) => {
      const k = `${r},${c}`;
      if (!poppedMap.has(k) && state.grid[r][c]) {
        poppedMap.set(k, {
          r,
          c,
          dist,
          x: cellCenterX(r, c, state.rowParityOffset),
          y: cellCenterY(r, state.compressorSteps),
          bubble: state.grid[r][c],
        });
      }
    };

    if (b.kind === "emp") {
      addPop(snap.r, snap.c, 0);
      for (const nb of getHexNeighbors(snap.r, snap.c, state.rowParityOffset)) {
        if (state.grid[nb.r][nb.c]) addPop(nb.r, nb.c, 1);
      }
      events.push({ type: "emp_blast", x: snapX, y: snapY, count: poppedMap.size });
    } else if (b.kind === "su") {
      // Wildcard Root: clear EVERY adjacent standard color cluster of size >= 3 (including itself)
      const adjColors = new Set();
      for (const nb of getHexNeighbors(snap.r, snap.c, state.rowParityOffset)) {
        const cell = state.grid[nb.r][nb.c];
        if (cell && cell.kind === "std") adjColors.add(cell.color);
      }
      for (const colId of adjColors) {
        const cluster = findColorCluster(state.grid, state.rowParityOffset, snap.r, snap.c, colId);
        if (cluster.length >= 3) {
          for (const item of cluster) addPop(item.r, item.c, item.dist);
        }
      }
    } else if (b.kind === "frz") {
      state.freezeShots = Math.min(CONST.FREEZE_MAX_SHOTS, state.freezeShots + CONST.FREEZE_ADD_SHOTS);
      events.push({ type: "cryo_lock", x: snapX, y: snapY, freezeShots: state.freezeShots });
      // Also mimic hitCell color if it forms a >= 3 cluster; otherwise dissolve harmlessly
      const mimicColor = hitCell && hitCell.cell && hitCell.cell.kind === "std" ? hitCell.cell.color : -1;
      if (mimicColor >= 0) {
        state.grid[snap.r][snap.c] = makeBubble("std", mimicColor);
        const cluster = findColorCluster(state.grid, state.rowParityOffset, snap.r, snap.c, mimicColor);
        if (cluster.length >= 3) {
          for (const item of cluster) addPop(item.r, item.c, item.dist);
        } else {
          // Dissolve harmlessly so [FRZ] never clogs the board
          state.grid[snap.r][snap.c] = null;
        }
      } else {
        state.grid[snap.r][snap.c] = null;
      }
    } else {
      // Standard color bubble
      const cluster = findColorCluster(state.grid, state.rowParityOffset, snap.r, snap.c, b.color);
      if (cluster.length >= 3) {
        for (const item of cluster) addPop(item.r, item.c, item.dist);
      }
    }

    const popped = Array.from(poppedMap.values());
    for (const p of popped) {
      state.grid[p.r][p.c] = null;
    }

    // Ceiling-BFS Avalanche drops
    const detachedRaw = popped.length > 0 ? findUnsupportedCells(state.grid, state.rowParityOffset) : [];
    const dropped = [];
    for (const d of detachedRaw) {
      dropped.push({
        r: d.r,
        c: d.c,
        x: cellCenterX(d.r, d.c, state.rowParityOffset),
        y: cellCenterY(d.r, state.compressorSteps),
        bubble: d.cell,
      });
      state.grid[d.r][d.c] = null;
    }

    // Scoring, streak & exploit meter
    let popPts = 0;
    let dropPts = 0;
    let bankPts = 0;

    if (popped.length > 0) {
      state.poppedTotal += popped.length;
      state.droppedTotal += dropped.length;
      state.lastDropCount = dropped.length;
      if (dropped.length > state.maxAvalanche) state.maxAvalanche = dropped.length;

      if (state.config.mod === "hack") {
        state.streak += 1;
        if (state.streak > state.maxStreak) state.maxStreak = state.streak;
        const mult = Math.min(5, Math.max(1, state.streak));
        popPts = addScore(state, popped.length * 50 * mult);
        if (dropped.length > 0) {
          dropPts = addScore(
            state,
            Math.min(25000, Math.round(100 * dropped.length * dropped.length * (1 + (mult - 1) * 0.25)))
          );
        }
        if (shot.bounces >= 1) {
          bankPts = addScore(state, 150 * shot.bounces);
        }
        // Only charge exploit meter on standard/non-exploit pops (keeps exploits bounded & earned)
        if (b.kind === "std") {
          state.exploitCharge = Math.min(
            100,
            state.exploitCharge +
              popped.length * CONST.EXPLOIT_POP_CHARGE +
              dropped.length * CONST.EXPLOIT_DROP_CHARGE +
              (mult > 1 ? CONST.EXPLOIT_STREAK_CHARGE : 0)
          );
        }
      } else {
        state.streak = 0;
        popPts = addScore(state, popped.length * 50);
        if (dropped.length > 0) {
          dropPts = addScore(state, Math.min(20000, 100 * dropped.length * dropped.length));
        }
      }

      events.push({
        type: "pop",
        impactX: snapX,
        impactY: snapY,
        popped,
        dropped,
        popPts,
        dropPts,
        bankPts,
        bounces: shot.bounces,
        streak: state.streak,
        isEmp: b.kind === "emp",
      });
    } else {
      state.streak = 0;
      state.lastDropCount = 0;
    }

    // Live color pruning & clear check
    pruneLauncherColors(state);

    if (state.totalBubbles === 0) {
      if (state.config.mode === "nodes") {
        const parBonus = Math.max(0, state.parShots - state.stageShots) * 50;
        const clearBonus = 1000 * state.stage + parBonus;
        state.stageClearBonus = clearBonus;
        addScore(state, clearBonus);
        state.unlockedStage = clampInt(Math.max(state.unlockedStage, state.stage + 1), 1, CONST.MAX_START_STAGE);
        state.stageStartScore = state.score;
        state.pendingOutcome = "stage_clear";
        state.phase = "resolving";
        state.resolveTimer = CONST.RESOLVE_CLEAR_SEC;
        events.push({
          type: "stage_clear",
          stage: state.stage,
          nodeName: state.nodeName,
          bonus: clearBonus,
          score: state.score,
          unlockedStage: state.unlockedStage,
        });
        return;
      }
      // Endless cleared board! Award bonus and inject a fresh top row immediately!
      addScore(state, 1500);
      applyEndlessInjection(state, events);
      pruneLauncherColors(state);
    }

    // Ceiling / Injector pressure countdown
    if (b.kind !== "frz") {
      if (state.freezeShots > 0) {
        state.freezeShots -= 1;
      } else {
        state.shotsUntilDrop -= 1;
        if (state.shotsUntilDrop <= 0) {
          if (state.config.mode === "nodes") {
            state.compressorSteps += 1;
            state.shotsUntilDrop = state.dropInterval;
            events.push({ type: "compressor_drop", steps: state.compressorSteps });
          } else {
            applyEndlessInjection(state, events);
            pruneLauncherColors(state);
          }
        } else if (state.shotsUntilDrop === 1) {
          events.push({ type: "compressor_warn", shotsLeft: 1 });
        }
      }
    }

    // Check danger-line overflow breach
    if (hasDangerBreach(state)) {
      state.pendingOutcome = "game_over";
      state.phase = "resolving";
      state.resolveTimer = CONST.RESOLVE_BREACH_SEC;
      events.push({ type: "danger_breach" });
      return;
    }

    // Upgrade nextBubble into earned exploit if charge reached 100%
    if (
      state.config.mod === "hack" &&
      state.exploitCharge >= 100 &&
      !hasExploitInLauncher(state)
    ) {
      state.exploitCharge = 0;
      state.nextBubble = makeBubble(pickExploitKind(state), -1);
      events.push({ type: "exploit_ready", bubble: state.nextBubble });
    }

    state.pendingOutcome = "aiming";
    state.phase = "resolving";
    state.resolveTimer = dropped.length > 0 ? CONST.RESOLVE_AVALANCHE_SEC : CONST.RESOLVE_NORMAL_SEC;
  }

  function stepShot(state, dt, events) {
    const shot = state.shot;
    if (!shot) return;

    const minX = CONST.WALL_LEFT + CONST.BUBBLE_R;
    const maxX = CONST.WALL_RIGHT - CONST.BUBBLE_R;
    const ceilContactY = ceilingY(state.compressorSteps) + CONST.BUBBLE_R;

    const totalDist = Math.hypot(shot.vx, shot.vy) * dt;
    const steps = Math.max(1, Math.ceil(totalDist / CONST.MAX_STEP_PX));
    const subDt = dt / steps;

    for (let i = 0; i < steps; i += 1) {
      shot.x += shot.vx * subDt;
      shot.y += shot.vy * subDt;

      if (shot.x <= minX) {
        shot.x = minX + (minX - shot.x);
        shot.vx = -shot.vx;
        shot.bounces += 1;
        events.push({ type: "wall_bounce", side: "left", x: CONST.WALL_LEFT, y: shot.y, bounces: shot.bounces });
      } else if (shot.x >= maxX) {
        shot.x = maxX - (shot.x - maxX);
        shot.vx = -shot.vx;
        shot.bounces += 1;
        events.push({ type: "wall_bounce", side: "right", x: CONST.WALL_RIGHT, y: shot.y, bounces: shot.bounces });
      }

      if (shot.y <= ceilContactY) {
        shot.y = ceilContactY;
        resolveSnap(state, null, events);
        return;
      }

      const hit = findHitBubble(state.grid, state.rowParityOffset, state.compressorSteps, shot.x, shot.y);
      if (hit) {
        resolveSnap(state, hit, events);
        return;
      }
    }
  }

  function step(state, input = {}, rawDt = 1 / 60) {
    const dt = clamp(Number(rawDt) || 0, 0, CONST.MAX_FRAME_DT);
    const events = [];

    if (
      state.phase === "title" ||
      state.phase === "paused" ||
      state.phase === "stage_clear" ||
      state.phase === "game_over"
    ) {
      return events;
    }

    // Precision aiming (works in ready, aiming, and pre-aiming during firing/resolving)
    if (input.centerAim) {
      centerAim(state);
    } else {
      const ax = clamp(Number(input.aimAxis || 0), -1, 1);
      if (Math.abs(ax) > 0.05) {
        state.aimHoldSec += dt;
        const ramp = clamp(state.aimHoldSec / CONST.AIM_RAMP_SEC, 0, 1);
        const dps = CONST.AIM_SLOW_DPS + (CONST.AIM_FAST_DPS - CONST.AIM_SLOW_DPS) * ramp;
        state.angleDeg = clamp(state.angleDeg + ax * dps * dt, CONST.MIN_ANGLE_DEG, CONST.MAX_ANGLE_DEG);
      } else {
        state.aimHoldSec = 0;
      }
    }

    if (input.swap) {
      swapBubbles(state, events);
    }

    if (state.phase === "ready") {
      state.readyElapsed += dt;
      state.readyTimer -= dt;
      if (state.readyTimer <= 0 || (state.readyElapsed >= CONST.READY_EARLY_LOCK_SEC && input.fire)) {
        state.readyTimer = 0;
        state.phase = "aiming";
        events.push({ type: "ready_go", stage: state.stage });
        if (input.fire) {
          fireShot(state, events);
        }
      }
      return events;
    }

    if (state.phase === "aiming") {
      if (input.fire) {
        fireShot(state, events);
      }
      return events;
    }

    if (state.phase === "firing") {
      stepShot(state, dt, events);
      return events;
    }

    if (state.phase === "resolving") {
      state.resolveTimer -= dt;
      if (state.resolveTimer <= 0) {
        state.resolveTimer = 0;
        const next = state.pendingOutcome || "aiming";
        state.pendingOutcome = null;
        state.phase = next;
        if (next === "game_over") {
          events.push({
            type: "game_over",
            score: state.score,
            bestScore: state.bestScore,
            stage: state.stage,
            stageStartScore: state.stageStartScore,
            maxAvalanche: state.maxAvalanche,
            isNewBest: state.isNewBest,
          });
        }
      }
      return events;
    }

    return events;
  }

  return Object.freeze({
    CONST,
    MODES,
    MODS,
    PRESSURES,
    AIM_MODES,
    BUBBLE_META,
    NODES,
    isRowOdd,
    rowCols,
    cellCenterX,
    cellCenterY,
    ceilingY,
    getHexNeighbors,
    getNodeDef,
    dropIntervalFor,
    bestKey,
    modeBadge,
    countAliveColors,
    computeAimPreview,
    createInitialState,
    setConfig,
    startRun,
    advanceStage,
    continueStage,
    pauseGame,
    resumeGame,
    returnToTitle,
    swapBubbles,
    centerAim,
    fireShot,
    step,
  });
});
