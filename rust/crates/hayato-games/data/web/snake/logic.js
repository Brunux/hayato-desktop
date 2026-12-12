/* Snake // Root Worm — Pure Deterministic 27x19 Grid, Sector & Cyberdeck Mod Simulation
 *
 * Zero DOM or Phaser dependencies so sector symmetry/BFS connectivity, 2-deep
 * anti-180 turn queue, tail-chase fairness, SOLID/WRAP borders, monotonic speed
 * scaling with configurable CAP (NORMAL/FAST/TURBO), Overclock Boost, Flow
 * combo chains, [0DAY] bonus packets, [TRIM]/[SLW]/[GHOST] exploit chips, and
 * fair Sector Checkpoint Continuation (`continueSector`) are verified headlessly
 * under `node --test`.
 */
((root, factory) => {
  const api = factory();
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else {
    root.SnakeLogic = api;
  }
})(typeof globalThis !== "undefined" ? globalThis : window, () => {
  "use strict";

  const CONST = Object.freeze({
    WIDTH: 960,
    HEIGHT: 580,
    CENTER_X: 480,
    CENTER_Y: 290,

    COLS: 27,
    ROWS: 19,
    TILE: 26,
    PLAY_LEFT: 129,
    PLAY_TOP: 43,
    PLAY_W: 702,
    PLAY_H: 494,

    // Canonical spawn (center row 9, facing right with 19 clear cells ahead)
    SPAWN_HEAD_COL: 7,
    SPAWN_ROW: 9,
    START_LEN: 4,
    MIN_TRIM_LEN: 4,
    MAX_START_SECTOR: 5,

    // Timers & Scoring
    READY_SEC: 1.15,
    READY_EARLY_LOCK_SEC: 0.2,
    DYING_SEC: 0.75,
    PKT_POINTS: 100,
    ZERODAY_POINTS: 300,
    TRIM_POINTS: 150,
    SECTOR_CLEAR_BONUS: 500,

    // HACK Mode: Flow, Overclock, [0DAY], Exploit Chips
    FLOW_WINDOW_SEC: 5.0,
    FLOW_MAX_MULT: 5,
    OC_SPEED_MULT: 1.45,
    OC_DRAIN_PER_SEC: 45,
    OC_REGEN_PER_SEC: 18,
    OC_PKT_RECHARGE: 25,
    OC_ZERODAY_RECHARGE: 50,
    OC_MIN_ENGAGE: 10,

    ZERODAY_EVERY_PKTS: 4,
    ZERODAY_TTL_SEC: 7.5,
    CHIP_EVERY_PKTS: 5,
    CHIP_TTL_SEC: 9.0,
    SLW_DURATION_SEC: 6.0,
    SLW_SPEED_MULT: 0.62,
    SLW_MIN_TPS: 4.5,
    GHOST_DURATION_SEC: 5.0,
    GHOST_WARN_SEC: 1.5,
    TRIM_FRACTION: 0.35,

    MAX_FRAME_DT: 0.05,
  });

  const MODES = Object.freeze({
    sectors: { id: "sectors", label: "SECTORS" },
    endless: { id: "endless", label: "ENDLESS" },
  });

  const WALL_MODES = Object.freeze({
    solid: { id: "solid", label: "SOLID" },
    wrap: { id: "wrap", label: "WRAP" },
  });

  const MODS = Object.freeze({
    hack: { id: "hack", label: "HACK" },
    pure: { id: "pure", label: "PURE" },
  });

  const CAPS = Object.freeze({
    normal: { id: "normal", label: "NORMAL", baseTps: 6.5, capTps: 10.5, stepPer100: 0.16 },
    fast: { id: "fast", label: "FAST", baseTps: 7.5, capTps: 13.5, stepPer100: 0.20 },
    turbo: { id: "turbo", label: "TURBO", baseTps: 8.8, capTps: 16.5, stepPer100: 0.24 },
  });

  const DIRS = Object.freeze({
    up: { name: "up", dx: 0, dy: -1, opposite: "down" },
    left: { name: "left", dx: -1, dy: 0, opposite: "right" },
    down: { name: "down", dx: 0, dy: 1, opposite: "up" },
    right: { name: "right", dx: 1, dy: 0, opposite: "left" },
  });

  const DIR_ORDER = Object.freeze(["up", "left", "down", "right"]);

  const CHIP_DEFS = Object.freeze({
    trim: { kind: "trim", label: "[TRIM]", points: CONST.TRIM_POINTS },
    slw: { kind: "slw", label: "[SLW]", points: 100 },
    ghost: { kind: "ghost", label: "[GHOST]", points: 100 },
  });

  function makeSectorRows(wallPred) {
    const rows = [];
    for (let r = 0; r < CONST.ROWS; r += 1) {
      let s = "";
      for (let c = 0; c < CONST.COLS; c += 1) {
        s += wallPred(c, r) ? "#" : ".";
      }
      rows.push(s);
    }
    return rows;
  }

  // 5 handcrafted 4-way symmetric 27x19 Cyberdeck firewall boards.
  // Guaranteed: empty perimeter (r=0,18; c=0,26), clear spawn runway (r=9, c=3..15),
  // 100% single BFS component, zero dead ends (every walkable tile has degree >= 2).
  const SECTORS = Object.freeze([
    {
      id: 0,
      name: "OPEN SUBNET",
      quota: 14,
      rows: makeSectorRows(() => false),
    },
    {
      id: 1,
      name: "GATEWAY PILLARS",
      quota: 16,
      rows: makeSectorRows(
        (c, r) =>
          ((c >= 6 && c <= 8) || (c >= 18 && c <= 20)) &&
          ((r >= 4 && r <= 5) || (r >= 13 && r <= 14))
      ),
    },
    {
      id: 2,
      name: "FIREWALL RAILS",
      quota: 18,
      rows: makeSectorRows(
        (c, r) =>
          (r === 5 || r === 13) &&
          ((c >= 5 && c <= 10) || (c >= 16 && c <= 21))
      ),
    },
    {
      id: 3,
      name: "KERNEL CROSS",
      quota: 20,
      rows: makeSectorRows((c, r) => {
        // Vertical split center spine (leaves rows 7..11 wide open)
        if (c === 13 && ((r >= 3 && r <= 6) || (r >= 12 && r <= 15))) return true;
        // Four symmetric corner L-baffles (open-backed, zero dead ends)
        const hBar = (r === 4 || r === 14) && ((c >= 4 && c <= 6) || (c >= 20 && c <= 22));
        const vBar = (c === 4 || c === 22) && ((r >= 4 && r <= 6) || (r >= 12 && r <= 14));
        return hBar || vBar;
      }),
    },
    {
      id: 4,
      name: "ROOT VAULT",
      quota: 22,
      rows: makeSectorRows((c, r) => {
        // Breached outer vault frame (5-tile N/S/E/W gates)
        const topBot = (r === 3 || r === 15) && ((c >= 4 && c <= 10) || (c >= 16 && c <= 22));
        const leftRight = (c === 4 || c === 22) && ((r >= 3 && r <= 6) || (r >= 12 && r <= 15));
        // Four inner 2x2 vault pylons (leaves center cross rows 8..10 & cols 11..15 open)
        const pylons =
          ((c >= 9 && c <= 10) || (c >= 16 && c <= 17)) &&
          ((r >= 6 && r <= 7) || (r >= 11 && r <= 12));
        return topBot || leftRight || pylons;
      }),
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

  function tileToPxX(col) {
    return CONST.PLAY_LEFT + (col + 0.5) * CONST.TILE;
  }

  function tileToPxY(row) {
    return CONST.PLAY_TOP + (row + 0.5) * CONST.TILE;
  }

  function getSectorDef(sectorNum) {
    const idx = (Math.max(1, Math.floor(sectorNum || 1)) - 1) % SECTORS.length;
    return SECTORS[idx];
  }

  function sectorQuotaFor(sectorNum) {
    const s = Math.max(1, Math.floor(sectorNum || 1));
    const def = getSectorDef(s);
    const loop = Math.floor((s - 1) / SECTORS.length);
    return Math.min(34, def.quota + loop * 4);
  }

  function parseBoard(sectorDef) {
    const walls = [];
    let walkableCount = 0;
    for (let r = 0; r < CONST.ROWS; r += 1) {
      const rowStr = sectorDef.rows[r];
      const wRow = [];
      for (let c = 0; c < CONST.COLS; c += 1) {
        const isWall = rowStr[c] === "#";
        wRow.push(isWall);
        if (!isWall) walkableCount += 1;
      }
      walls.push(wRow);
    }
    return { walls, walkableCount };
  }

  function isWallAt(board, col, row) {
    if (col < 0 || col >= CONST.COLS || row < 0 || row >= CONST.ROWS) return true;
    return Boolean(board.walls[row][col]);
  }

  function bestKey(config) {
    return `snake.${config.mode}.${config.mod}.${config.walls}.${config.cap}`;
  }

  function modeBadge(config, sector = 1) {
    const m = config.mode === "sectors" ? `S${String(sector).padStart(2, "0")}` : "ENDLESS";
    const mod = (MODS[config.mod] || MODS.hack).label;
    const w = (WALL_MODES[config.walls] || WALL_MODES.solid).label;
    return `${m} · ${mod} · ${w}`;
  }

  function computeBaseTps(state) {
    const capCfg = CAPS[state.config.cap] || CAPS.fast;
    const sectorOffset =
      state.config.mode === "sectors" ? Math.min(2.4, (Math.max(1, state.sector) - 1) * 0.55) : 0;
    const raw = capCfg.baseTps + sectorOffset + (Math.max(0, state.score) / 100) * capCfg.stepPer100;
    return Math.min(capCfg.capTps, raw);
  }

  function computeEffectiveTps(state) {
    const base = computeBaseTps(state);
    if (state.config.mod !== "hack") return base;
    if (state.slwTimer > 0) {
      return Math.max(CONST.SLW_MIN_TPS, base * CONST.SLW_SPEED_MULT);
    }
    if (state.overclockActive) {
      return base * CONST.OC_SPEED_MULT;
    }
    return base;
  }

  function isCellOccupied(state, col, row) {
    if (isWallAt(state.board, col, row)) return true;
    for (const seg of state.snake.segments) {
      if (seg.c === col && seg.r === row) return true;
    }
    if (state.food && state.food.c === col && state.food.r === row) return true;
    if (state.zeroDay && state.zeroDay.c === col && state.zeroDay.r === row) return true;
    if (state.chip && state.chip.c === col && state.chip.r === row) return true;
    return false;
  }

  function findFreeCell(state, minDistFromHead = 0) {
    const head = state.snake.segments[0];
    const primary = [];
    const fallback = [];
    for (let r = 0; r < CONST.ROWS; r += 1) {
      for (let c = 0; c < CONST.COLS; c += 1) {
        if (isCellOccupied(state, c, r)) continue;
        const dist = head ? Math.abs(c - head.c) + Math.abs(r - head.r) : 99;
        if (dist >= minDistFromHead) primary.push({ c, r });
        else fallback.push({ c, r });
      }
    }
    const pool = primary.length > 0 ? primary : fallback;
    if (pool.length === 0) return null;
    return pool[Math.floor(nextRand(state) * pool.length)];
  }

  function spawnFood(state, events) {
    const cell = findFreeCell(state, 2);
    if (!cell) {
      state.food = null;
      return false;
    }
    state.food = { c: cell.c, r: cell.r };
    if (events) events.push({ type: "food_spawn", c: cell.c, r: cell.r });
    return true;
  }

  function spawnZeroDay(state, events) {
    if (state.config.mod !== "hack" || state.zeroDay) return false;
    const cell = findFreeCell(state, 6);
    if (!cell) return false;
    state.zeroDay = { c: cell.c, r: cell.r, ttl: CONST.ZERODAY_TTL_SEC, maxTtl: CONST.ZERODAY_TTL_SEC };
    if (events) events.push({ type: "zeroday_spawn", c: cell.c, r: cell.r, ttl: state.zeroDay.ttl });
    return true;
  }

  function pickExploitKind(state) {
    const len = state.snake.segments.length;
    const capCfg = CAPS[state.config.cap] || CAPS.fast;
    const speedRatio = computeBaseTps(state) / capCfg.capTps;
    const wTrim = len >= 12 ? 3.0 : len >= 7 ? 1.4 : 0.4;
    const wSlw = speedRatio >= 0.65 ? 2.6 : 1.1;
    const wGhost = len >= 10 ? 2.4 : 1.0;
    const total = wTrim + wSlw + wGhost;
    const roll = nextRand(state) * total;
    if (roll < wTrim) return "trim";
    if (roll < wTrim + wSlw) return "slw";
    return "ghost";
  }

  function spawnChip(state, events) {
    if (state.config.mod !== "hack" || state.chip) return false;
    const cell = findFreeCell(state, 5);
    if (!cell) return false;
    const kind = pickExploitKind(state);
    const def = CHIP_DEFS[kind];
    state.chip = {
      kind,
      label: def.label,
      c: cell.c,
      r: cell.r,
      ttl: CONST.CHIP_TTL_SEC,
      maxTtl: CONST.CHIP_TTL_SEC,
    };
    if (events) events.push({ type: "chip_spawn", kind, label: def.label, c: cell.c, r: cell.r });
    return true;
  }

  function buildInitialSnake() {
    const segs = [];
    for (let i = 0; i < CONST.START_LEN; i += 1) {
      segs.push({ c: CONST.SPAWN_HEAD_COL - i, r: CONST.SPAWN_ROW });
    }
    return {
      segments: segs,
      dir: "right",
      turnQueue: [],
      pendingGrowth: 0,
      prevHead: { c: segs[0].c, r: segs[0].r },
      prevTail: { c: segs[segs.length - 1].c, r: segs[segs.length - 1].r },
      grewLastTick: false,
      headWrapped: false,
      tailWrapped: false,
      wrapExit: null,
      wrapEntry: null,
    };
  }

  function loadBoard(state, sectorNum) {
    const isSectors = state.config.mode === "sectors";
    const s = isSectors ? clampInt(sectorNum, 1, 99) : 1;
    const def = isSectors ? getSectorDef(s) : SECTORS[0];

    state.sector = s;
    state.sectorId = def.id;
    state.sectorName = isSectors ? def.name : "ENDLESS SUBNET";
    state.sectorQuota = isSectors ? sectorQuotaFor(s) : 0;
    state.sectorPktsEaten = 0;
    state.board = parseBoard(def);

    state.snake = buildInitialSnake();
    state.food = null;
    state.zeroDay = null;
    state.chip = null;
    state.flowMult = 1;
    state.flowTimer = 0;
    state.overclockCharge = 100;
    state.overclockActive = false;
    state.slwTimer = 0;
    state.ghostTimer = 0;
    state.pulses = [];
    state.tickAccumulator = 0;
    state.tickAlpha = 1;
    state.crashReason = null;
    state.perfectClear = false;
    state.baseTps = computeBaseTps(state);
    state.effectiveTps = computeEffectiveTps(state);

    spawnFood(state, null);
  }

  function createInitialState(opts = {}) {
    const mode = MODES[opts.mode] ? opts.mode : "sectors";
    const walls = WALL_MODES[opts.walls] ? opts.walls : "solid";
    const mod = MODS[opts.mod] ? opts.mod : "hack";
    const cap = CAPS[opts.cap] ? opts.cap : "fast";
    const unlockedSector = clampInt(opts.unlockedSector || 1, 1, CONST.MAX_START_SECTOR);
    const startSector = clampInt(opts.startSector || 1, 1, unlockedSector);
    const seed = (opts.seed >>> 0) || 0x534e414b;

    const state = {
      phase: "title", // title | ready | playing | dying | sector_clear | paused | game_over
      pausedFrom: null,
      rngState: seed,
      config: { mode, walls, mod, cap, startSector },

      score: 0,
      sectorStartScore: 0,
      bestScore: Math.max(0, Math.floor(opts.bestScore || 0)),
      isNewBest: false,
      pktsEatenTotal: 0,
      zeroDaysEaten: 0,
      chipsCollected: 0,
      maxLength: CONST.START_LEN,
      maxFlow: 1,

      sector: startSector,
      unlockedSector,
      sectorId: 0,
      sectorName: SECTORS[0].name,
      sectorQuota: SECTORS[0].quota,
      sectorPktsEaten: 0,
      sectorClearBonus: 0,
      board: null,

      snake: null,
      food: null,
      zeroDay: null,
      chip: null,

      flowMult: 1,
      flowTimer: 0,
      overclockCharge: 100,
      overclockActive: false,
      slwTimer: 0,
      ghostTimer: 0,
      pulses: [], // digestion pulse progress indices along segments

      readyTimer: 0,
      readyElapsed: 0,
      dyingTimer: 0,
      crashReason: null, // "wall" | "self"
      perfectClear: false,

      baseTps: CAPS[cap].baseTps,
      effectiveTps: CAPS[cap].baseTps,
      tickAccumulator: 0,
      tickAlpha: 1,
    };

    loadBoard(state, startSector);
    return state;
  }

  function setConfig(state, partial = {}) {
    if (partial.mode && MODES[partial.mode]) state.config.mode = partial.mode;
    if (partial.walls && WALL_MODES[partial.walls]) state.config.walls = partial.walls;
    if (partial.mod && MODS[partial.mod]) state.config.mod = partial.mod;
    if (partial.cap && CAPS[partial.cap]) state.config.cap = partial.cap;
    if (typeof partial.unlockedSector === "number" && Number.isFinite(partial.unlockedSector)) {
      state.unlockedSector = clampInt(partial.unlockedSector, 1, CONST.MAX_START_SECTOR);
      state.config.startSector = clampInt(state.config.startSector, 1, state.unlockedSector);
    }
    if (typeof partial.startSector === "number" && Number.isFinite(partial.startSector)) {
      state.config.startSector = clampInt(partial.startSector, 1, state.unlockedSector);
    }
    if (typeof partial.bestScore === "number" && Number.isFinite(partial.bestScore)) {
      state.bestScore = Math.max(0, Math.floor(partial.bestScore));
    }
    if (state.phase === "title") {
      loadBoard(state, state.config.startSector);
    } else {
      state.baseTps = computeBaseTps(state);
      state.effectiveTps = computeEffectiveTps(state);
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

  function enqueueTurn(state, dirName) {
    if (!DIRS[dirName] || !state.snake) return false;
    const q = state.snake.turnQueue;
    const ref = q.length > 0 ? q[q.length - 1] : state.snake.dir;
    if (dirName === ref || dirName === DIRS[ref].opposite) {
      return false;
    }
    if (q.length < 2) {
      q.push(dirName);
      return true;
    }
    // Queue full (2): allow replacing 2nd slot if orthogonal to 1st slot
    const first = q[0];
    if (dirName !== first && dirName !== DIRS[first].opposite && dirName !== q[1]) {
      q[1] = dirName;
      return true;
    }
    return false;
  }

  function startRun(state, overrideSector = null) {
    const targetSector =
      state.config.mode === "sectors"
        ? overrideSector !== null && overrideSector !== undefined
          ? clampInt(overrideSector, 1, state.unlockedSector)
          : clampInt(state.config.startSector || 1, 1, state.unlockedSector)
        : 1;

    state.score = 0;
    state.sectorStartScore = 0;
    state.isNewBest = false;
    state.pktsEatenTotal = 0;
    state.zeroDaysEaten = 0;
    state.chipsCollected = 0;
    state.maxLength = CONST.START_LEN;
    state.maxFlow = 1;
    state.sectorClearBonus = 0;
    state.pausedFrom = null;

    loadBoard(state, targetSector);
    state.phase = "ready";
    state.readyTimer = CONST.READY_SEC;
    state.readyElapsed = 0;
    return [{ type: "run_start", mode: state.config.mode, sector: state.sector, sectorName: state.sectorName }];
  }

  function advanceSector(state) {
    const nextSector = state.sector + 1;
    state.sectorStartScore = state.score;
    state.sectorClearBonus = 0;
    state.pausedFrom = null;

    loadBoard(state, nextSector);
    state.phase = "ready";
    state.readyTimer = CONST.READY_SEC;
    state.readyElapsed = 0;
    return [{ type: "sector_start", sector: state.sector, sectorName: state.sectorName, quota: state.sectorQuota }];
  }

  function continueSector(state) {
    if (state.config.mode !== "sectors") {
      return startRun(state);
    }
    state.score = state.sectorStartScore;
    state.sectorClearBonus = 0;
    state.pausedFrom = null;

    loadBoard(state, state.sector);
    state.phase = "ready";
    state.readyTimer = CONST.READY_SEC;
    state.readyElapsed = 0;
    return [{ type: "sector_continue", sector: state.sector, score: state.score, sectorName: state.sectorName }];
  }

  function pauseGame(state) {
    if (state.phase === "playing" || state.phase === "ready") {
      state.pausedFrom = state.phase;
      state.phase = "paused";
      state.overclockActive = false;
      return [{ type: "paused" }];
    }
    return [];
  }

  function resumeGame(state) {
    if (state.phase === "paused") {
      state.phase = state.pausedFrom || "playing";
      state.pausedFrom = null;
      return [{ type: "resumed" }];
    }
    return [];
  }

  function returnToTitle(state) {
    state.phase = "title";
    state.pausedFrom = null;
    state.overclockActive = false;
    loadBoard(state, state.config.startSector);
    return [{ type: "returned_to_title" }];
  }

  function stepGridTick(state, events) {
    const sn = state.snake;
    const prevDir = sn.dir;
    if (sn.turnQueue.length > 0) {
      const nextDir = sn.turnQueue.shift();
      if (nextDir && DIRS[nextDir] && nextDir !== DIRS[sn.dir].opposite) {
        sn.dir = nextDir;
        if (sn.dir !== prevDir) {
          events.push({ type: "turn", dir: sn.dir });
        }
      }
    }

    const head = sn.segments[0];
    const tail = sn.segments[sn.segments.length - 1];
    sn.prevHead = { c: head.c, r: head.r };
    sn.prevTail = { c: tail.c, r: tail.r };
    sn.headWrapped = false;
    sn.tailWrapped = false;
    sn.wrapExit = null;
    sn.wrapEntry = null;

    const d = DIRS[sn.dir];
    let nc = head.c + d.dx;
    let nr = head.r + d.dy;

    // Outer perimeter check: SOLID vs WRAP
    if (nc < 0 || nc >= CONST.COLS || nr < 0 || nr >= CONST.ROWS) {
      if (state.config.walls === "wrap") {
        sn.wrapExit = { c: head.c, r: head.r, dir: sn.dir };
        nc = ((nc % CONST.COLS) + CONST.COLS) % CONST.COLS;
        nr = ((nr % CONST.ROWS) + CONST.ROWS) % CONST.ROWS;
        sn.headWrapped = true;
        sn.wrapEntry = { c: nc, r: nr, dir: sn.dir };
      } else {
        triggerCrash(state, "wall", head.c, head.r, events);
        return;
      }
    }

    // Interior firewall obstacle check (always lethal even during [GHOST]!)
    if (isWallAt(state.board, nc, nr)) {
      triggerCrash(state, "wall", nc, nr, events);
      return;
    }

    // Self-collision check (tail tip is safe when vacating on non-growth tick; [GHOST] passes through body)
    const growingNow = sn.pendingGrowth > 0;
    const checkLen = growingNow ? sn.segments.length : sn.segments.length - 1;
    if (state.ghostTimer <= 0) {
      for (let i = 0; i < checkLen; i += 1) {
        if (sn.segments[i].c === nc && sn.segments[i].r === nr) {
          triggerCrash(state, "self", nc, nr, events);
          return;
        }
      }
    }

    if (sn.headWrapped) {
      events.push({ type: "warp_wrap", exit: sn.wrapExit, entry: sn.wrapEntry });
    }

    // Advance snake body
    sn.segments.unshift({ c: nc, r: nr });
    if (growingNow) {
      sn.pendingGrowth -= 1;
      sn.grewLastTick = true;
    } else {
      const removed = sn.segments.pop();
      const newTail = sn.segments[sn.segments.length - 1];
      sn.grewLastTick = false;
      if (Math.abs(newTail.c - removed.c) > 1 || Math.abs(newTail.r - removed.r) > 1) {
        sn.tailWrapped = true;
      }
    }

    // Advance digestion pulses along spine
    for (let i = state.pulses.length - 1; i >= 0; i -= 1) {
      state.pulses[i] += 1;
      if (state.pulses[i] >= sn.segments.length - 1) {
        state.pulses.splice(i, 1);
      }
    }

    if (sn.segments.length > state.maxLength) {
      state.maxLength = sn.segments.length;
    }

    // 1. Check standard [PKT] Food collection
    if (state.food && nc === state.food.c && nr === state.food.r) {
      state.food = null;
      sn.pendingGrowth += 1;
      state.pktsEatenTotal += 1;
      state.sectorPktsEaten += 1;
      state.pulses.push(0);

      let mult = 1;
      const ocBonus = state.config.mod === "hack" && state.overclockActive ? 2 : 1;
      if (state.config.mod === "hack") {
        if (state.flowTimer > 0) {
          state.flowMult = Math.min(CONST.FLOW_MAX_MULT, state.flowMult + 1);
        } else {
          state.flowMult = 1;
        }
        state.flowTimer = CONST.FLOW_WINDOW_SEC;
        if (state.flowMult > state.maxFlow) state.maxFlow = state.flowMult;
        mult = state.flowMult;
        state.overclockCharge = Math.min(100, state.overclockCharge + CONST.OC_PKT_RECHARGE);
      }

      const pts = addScore(state, CONST.PKT_POINTS * mult * ocBonus);
      events.push({
        type: "pkt_eaten",
        c: nc,
        r: nr,
        points: pts,
        flowMult: mult,
        overclock: ocBonus > 1,
        length: sn.segments.length + 1,
      });

      // Sector Clear check (SECTORS mode)
      if (state.config.mode === "sectors" && state.sectorPktsEaten >= state.sectorQuota) {
        const bonus = CONST.SECTOR_CLEAR_BONUS * state.sector;
        state.sectorClearBonus = bonus;
        addScore(state, bonus);
        state.unlockedSector = clampInt(Math.max(state.unlockedSector, state.sector + 1), 1, CONST.MAX_START_SECTOR);
        state.sectorStartScore = state.score;
        state.overclockActive = false;
        state.phase = "sector_clear";
        events.push({
          type: "sector_clear",
          sector: state.sector,
          sectorName: state.sectorName,
          bonus,
          score: state.score,
          unlockedSector: state.unlockedSector,
        });
        return;
      }

      // Respawn food (or detect Perfect Board Clear in ENDLESS!)
      const spawned = spawnFood(state, events);
      if (!spawned) {
        state.perfectClear = true;
        state.overclockActive = false;
        state.phase = "game_over";
        events.push({
          type: "perfect_clear",
          score: state.score,
          bestScore: state.bestScore,
          length: sn.segments.length,
          isNewBest: state.isNewBest,
        });
        return;
      }

      // HACK mode milestones: [0DAY] every 4 pkts, Exploit Chip every 5 pkts
      if (state.config.mod === "hack") {
        if (state.pktsEatenTotal % CONST.ZERODAY_EVERY_PKTS === 0) {
          spawnZeroDay(state, events);
        }
        if (state.pktsEatenTotal % CONST.CHIP_EVERY_PKTS === 0) {
          spawnChip(state, events);
        }
      }
    }

    // 2. Check [0DAY] Golden Bonus collection
    if (state.zeroDay && nc === state.zeroDay.c && nr === state.zeroDay.r) {
      state.zeroDay = null;
      sn.pendingGrowth += 1;
      state.zeroDaysEaten += 1;
      state.pulses.push(0);

      const ocBonus = state.overclockActive ? 2 : 1;
      if (state.flowTimer > 0) {
        state.flowMult = Math.min(CONST.FLOW_MAX_MULT, state.flowMult + 1);
      }
      state.flowTimer = CONST.FLOW_WINDOW_SEC;
      if (state.flowMult > state.maxFlow) state.maxFlow = state.flowMult;
      state.overclockCharge = Math.min(100, state.overclockCharge + CONST.OC_ZERODAY_RECHARGE);

      const pts = addScore(state, CONST.ZERODAY_POINTS * state.flowMult * ocBonus);
      events.push({
        type: "zeroday_eaten",
        c: nc,
        r: nr,
        points: pts,
        flowMult: state.flowMult,
        overclock: ocBonus > 1,
      });
    }

    // 3. Check Exploit Chip ([TRIM] / [SLW] / [GHOST]) collection
    if (state.chip && nc === state.chip.c && nr === state.chip.r) {
      const chip = state.chip;
      state.chip = null;
      state.chipsCollected += 1;
      const def = CHIP_DEFS[chip.kind];
      const pts = addScore(state, def.points);
      let trimmedCells = [];

      if (chip.kind === "trim") {
        const curLen = sn.segments.length;
        const cutCount = Math.min(Math.max(0, curLen - CONST.MIN_TRIM_LEN), Math.floor(curLen * CONST.TRIM_FRACTION));
        if (cutCount > 0) {
          trimmedCells = sn.segments.splice(curLen - cutCount, cutCount);
          const nt = sn.segments[sn.segments.length - 1];
          sn.prevTail = { c: nt.c, r: nt.r };
        }
      } else if (chip.kind === "slw") {
        state.slwTimer = CONST.SLW_DURATION_SEC;
        state.overclockActive = false;
      } else if (chip.kind === "ghost") {
        state.ghostTimer = CONST.GHOST_DURATION_SEC;
      }

      events.push({
        type: "chip_eaten",
        kind: chip.kind,
        label: chip.label,
        c: nc,
        r: nr,
        points: pts,
        trimmedCount: trimmedCells.length,
        trimmedCells,
      });
    }

    state.baseTps = computeBaseTps(state);
    state.effectiveTps = computeEffectiveTps(state);
  }

  function triggerCrash(state, reason, c, r, events) {
    state.crashReason = reason;
    state.overclockActive = false;
    state.phase = "dying";
    state.dyingTimer = CONST.DYING_SEC;
    state.tickAccumulator = 0;
    state.tickAlpha = 1;
    events.push({
      type: "crash",
      reason,
      c,
      r,
      score: state.score,
      length: state.snake.segments.length,
    });
  }

  function step(state, input = {}, rawDt = 1 / 60) {
    const dt = clamp(Number(rawDt) || 0, 0, CONST.MAX_FRAME_DT);
    const events = [];

    if (state.phase === "title" || state.phase === "paused" || state.phase === "sector_clear" || state.phase === "game_over") {
      return events;
    }

    // Queue any directional input delivered via step()
    if (input.dir && DIRS[input.dir]) {
      enqueueTurn(state, input.dir);
    }

    if (state.phase === "ready") {
      state.readyElapsed += dt;
      state.readyTimer -= dt;
      const earlyLaunch = state.readyElapsed >= CONST.READY_EARLY_LOCK_SEC && (Boolean(input.dir) || state.snake.turnQueue.length > 0);
      if (state.readyTimer <= 0 || earlyLaunch) {
        state.readyTimer = 0;
        state.phase = "playing";
        events.push({ type: "ready_go", sector: state.sector });
      }
      return events;
    }

    if (state.phase === "dying") {
      state.dyingTimer -= dt;
      if (state.dyingTimer <= 0) {
        state.dyingTimer = 0;
        state.phase = "game_over";
        events.push({
          type: "game_over",
          reason: state.crashReason,
          score: state.score,
          bestScore: state.bestScore,
          sector: state.sector,
          sectorStartScore: state.sectorStartScore,
          length: state.snake.segments.length,
          maxLength: state.maxLength,
          isNewBest: state.isNewBest,
          perfectClear: false,
        });
      }
      return events;
    }

    if (state.phase !== "playing") return events;

    // 1. Update HACK-mode timers & Overclock capacitor
    if (state.config.mod === "hack") {
      if (state.flowTimer > 0) {
        state.flowTimer = Math.max(0, state.flowTimer - dt);
        if (state.flowTimer === 0 && state.flowMult > 1) {
          state.flowMult = 1;
          events.push({ type: "flow_reset" });
        }
      }

      if (state.slwTimer > 0) {
        state.slwTimer = Math.max(0, state.slwTimer - dt);
        if (state.slwTimer === 0) events.push({ type: "slw_end" });
      }

      if (state.ghostTimer > 0) {
        state.ghostTimer = Math.max(0, state.ghostTimer - dt);
        if (state.ghostTimer === 0) events.push({ type: "ghost_end" });
      }

      if (state.zeroDay) {
        state.zeroDay.ttl -= dt;
        if (state.zeroDay.ttl <= 0) {
          events.push({ type: "zeroday_expired", c: state.zeroDay.c, r: state.zeroDay.r });
          state.zeroDay = null;
        }
      }

      if (state.chip) {
        state.chip.ttl -= dt;
        if (state.chip.ttl <= 0) {
          events.push({ type: "chip_expired", kind: state.chip.kind });
          state.chip = null;
        }
      }

      // Overclock engagement / drain / recharge (paused during [SLW])
      const wantsOc = Boolean(input.overclock) && state.slwTimer <= 0;
      if (wantsOc) {
        if (!state.overclockActive && state.overclockCharge >= CONST.OC_MIN_ENGAGE) {
          state.overclockActive = true;
          events.push({ type: "overclock_on" });
        }
        if (state.overclockActive) {
          state.overclockCharge = Math.max(0, state.overclockCharge - CONST.OC_DRAIN_PER_SEC * dt);
          if (state.overclockCharge === 0) {
            state.overclockActive = false;
            events.push({ type: "overclock_off", depleted: true });
          }
        }
      } else {
        if (state.overclockActive) {
          state.overclockActive = false;
          events.push({ type: "overclock_off", depleted: false });
        }
        state.overclockCharge = Math.min(100, state.overclockCharge + CONST.OC_REGEN_PER_SEC * dt);
      }
    } else {
      state.overclockActive = false;
      state.slwTimer = 0;
      state.ghostTimer = 0;
      state.flowMult = 1;
      state.flowTimer = 0;
    }

    // 2. Advance discrete grid ticks according to effectiveTps
    state.baseTps = computeBaseTps(state);
    state.effectiveTps = computeEffectiveTps(state);
    state.tickAccumulator += dt;

    let guard = 0;
    while (guard < 6 && state.phase === "playing") {
      const interval = 1 / Math.max(1, computeEffectiveTps(state));
      if (state.tickAccumulator < interval) break;
      state.tickAccumulator -= interval;
      stepGridTick(state, events);
      guard += 1;
    }

    if (state.phase === "playing") {
      const interval = 1 / Math.max(1, computeEffectiveTps(state));
      state.tickAlpha = clamp(state.tickAccumulator / interval, 0, 1);
    } else {
      state.tickAlpha = 1;
    }

    return events;
  }

  return Object.freeze({
    CONST,
    MODES,
    WALL_MODES,
    MODS,
    CAPS,
    DIRS,
    DIR_ORDER,
    CHIP_DEFS,
    SECTORS,
    tileToPxX,
    tileToPxY,
    getSectorDef,
    sectorQuotaFor,
    parseBoard,
    isWallAt,
    bestKey,
    modeBadge,
    computeBaseTps,
    computeEffectiveTps,
    createInitialState,
    setConfig,
    enqueueTurn,
    startRun,
    advanceSector,
    continueSector,
    pauseGame,
    resumeGame,
    returnToTitle,
    step,
  });
});
