/* Pac-Man // Root Maze — Pure Deterministic 23x17 Maze & 4-Daemon AI Simulation
 *
 * Zero DOM or Phaser dependencies so maze symmetry/BFS connectivity, buffered
 * sub-tile movement & cornering, warp tunnels, 6-state deterministic Ghost AI
 * (ROOT/FORK/PIPE/CRON + Cruise Elroy), Sudo Overclock 200->1600 chain, [EMP]
 * SIGTERM pulse, Bonus Exploit drops, and fair Stage Checkpoint Continuation
 * (`continueStage`) are verified headlessly under `node --test`.
 */
((root, factory) => {
  const api = factory();
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else {
    root.PacmanLogic = api;
  }
})(typeof globalThis !== "undefined" ? globalThis : window, () => {
  "use strict";

  const CONST = Object.freeze({
    WIDTH: 960,
    HEIGHT: 580,
    CENTER_X: 480,
    CENTER_Y: 290,

    COLS: 23,
    ROWS: 17,
    TILE: 30,
    MAZE_LEFT: 135,
    MAZE_TOP: 35,
    MAZE_W: 690,
    MAZE_H: 510,

    // Canonical pen coordinates shared across all 4 mazes
    PEN_GATE_COL: 11,
    PEN_GATE_ROW: 7,
    PEN_EXIT_X: 11.5,
    PEN_EXIT_Y: 6.5,
    PEN_HOME_X: 11.5,
    PEN_HOME_Y: 8.5,
    BONUS_COL: 11,
    BONUS_ROW: 10,

    // Movement & cornering responsiveness
    PLAYER_BASE_SPEED: 7.4,
    DAEMON_BASE_SPEED: 6.9,
    TURN_BUFFER_SEC: 0.28,
    CORNER_WINDOW: 0.34,
    HIT_RADIUS_TILES: 0.56,
    PICKUP_RADIUS_TILES: 0.44,

    // Timers & Scoring
    READY_SEC: 1.35,
    RESPAWN_SEC: 1.15,
    EAT_FREEZE_SEC: 0.22,
    PEN_REGEN_SEC: 0.55,
    DOT_POINTS: 10,
    SUDO_POINTS: 50,
    FRIGHT_WARN_SEC: 2.0,
    BONUS_TTL_SEC: 9.5,
    EXTRA_LIFE_SCORE: 10000,
    START_LIVES: 3,
    MAX_LIVES: 5,
    MAX_START_STAGE: 12,

    // [EMP] SIGTERM Pulse (HACK mode)
    EMP_START_CHARGES: 1,
    EMP_MAX_CHARGES: 2,
    EMP_RADIUS_TILES: 6.0,
    EMP_CLEAN_BONUS: 500,

    FIXED_DT: 1 / 120,
    MAX_FRAME_DT: 0.05,
  });

  const MODS = Object.freeze({
    hack: { id: "hack", label: "HACK" },
    pure: { id: "pure", label: "PURE" },
  });

  const SPEEDS = Object.freeze({
    classic: { id: "classic", label: "CLASSIC", mult: 1.0 },
    turbo: { id: "turbo", label: "TURBO", mult: 1.16 },
  });

  const DIRS = Object.freeze({
    up: { name: "up", dx: 0, dy: -1, opposite: "down" },
    left: { name: "left", dx: -1, dy: 0, opposite: "right" },
    down: { name: "down", dx: 0, dy: 1, opposite: "up" },
    right: { name: "right", dx: 1, dy: 0, opposite: "left" },
  });

  // Authentic Pac-Man tie-breaking priority: UP > LEFT > DOWN > RIGHT
  const DIR_ORDER = Object.freeze(["up", "left", "down", "right"]);

  const MAZES = Object.freeze([
    {
      id: 0,
      name: "DMZ RING",
      rows: [
        "#######################",
        "#..........#..........#",
        "#.###.####.#.####.###.#",
        "#O###.####.#.####.###O#",
        "#.....................#",
        "#.###.##.#####.##.###.#",
        "#.....##.     .##.....#",
        "#####.## ##=## ##.#####",
        "     .   #---#   .     ",
        "#####.## ##### ##.#####",
        "#.....##.  B  .##.....#",
        "#.###.##.#####.##.###.#",
        "#O.........P.........O#",
        "#.###.####.#.####.###.#",
        "#.#...####.#.####...#.#",
        "#...#.............#...#",
        "#######################",
      ],
    },
    {
      id: 1,
      name: "KERNEL LATTICE",
      rows: [
        "#######################",
        "#O....#.........#....O#",
        "#.###.#.###.###.#.###.#",
        "#.....#.........#.....#",
        "###.#.##.#####.##.#.###",
        "#...#....#####....#...#",
        "#.###.##.     .##.###.#",
        "#.....## ##=## ##.....#",
        " .###.   #---#   .###. ",
        "#.....## ##### ##.....#",
        "#.###.##.  B  .##.###.#",
        "#...#....#####....#...#",
        "###.#.##.#####.##.#.###",
        "#.....#....P....#.....#",
        "#.###.#.###.###.#.###.#",
        "#O....#.........#....O#",
        "#######################",
      ],
    },
    {
      id: 2,
      name: "FIREWALL CROSS",
      rows: [
        "#######################",
        "#.....##.......##.....#",
        "#.###.##.#####.##.###.#",
        "#O..#.............#..O#",
        "   .#.##.#####.##.#.   ",
        "####..##.#####.##..####",
        "#....###.     .###....#",
        "#.##.### ##=## ###.##.#",
        "#......  #---#  ......#",
        "#.##.### ##### ###.##.#",
        "#....###.  B  .###....#",
        "####..##.##.##.##..####",
        "   .#.##...P...##.#.   ",
        "#O..#.##.#####.##.#..O#",
        "#.###.##.#####.##.###.#",
        "#.....##.......##.....#",
        "#######################",
      ],
    },
    {
      id: 3,
      name: "ROOT SANCTUM",
      rows: [
        "#######################",
        "#O.....#.......#.....O#",
        "#.####.#.#####.#.####.#",
        "#.#....#.......#....#.#",
        "#.#.##.#.#####.#.##.#.#",
        "#...##...#####...##...#",
        "###.##.#.     .#.##.###",
        "###.##.# ##=## #.##.###",
        "   ....  #---#  ....   ",
        "###.##.# ##### #.##.###",
        "###.##.#.  B  .#.##.###",
        "#...##...#####...##...#",
        "#.#.##.#.#####.#.##.#.#",
        "#.#....#...P...#....#.#",
        "#.####.#.#####.#.####.#",
        "#O.....#.......#.....O#",
        "#######################",
      ],
    },
  ]);

  const DAEMON_DEFS = Object.freeze([
    { id: "root", name: "ROOT", tag: "R#", scatter: { col: 21, row: -1 }, startX: 11.5, startY: 6.5, startDir: "left", inPen: false, releaseDots: 0, releaseSec: 0 },
    { id: "fork", name: "FORK", tag: "F2", scatter: { col: 1, row: -1 }, startX: 11.5, startY: 8.5, startDir: "up", inPen: true, releaseDots: 0, releaseSec: 0.5 },
    { id: "pipe", name: "PIPE", tag: "P|", scatter: { col: 22, row: 17 }, startX: 10.5, startY: 8.5, startDir: "up", inPen: true, releaseDots: 18, releaseSec: 5.5 },
    { id: "cron", name: "CRON", tag: "C*", scatter: { col: 0, row: 17 }, startX: 12.5, startY: 8.5, startDir: "up", inPen: true, releaseDots: 42, releaseSec: 10.0 },
  ]);

  const BONUS_SPECS = Object.freeze([
    { kind: "ssh", label: "[SSH]", points: 300 },
    { kind: "gpg", label: "[GPG]", points: 500 },
    { kind: "key", label: "[KEY]", points: 1000 },
    { kind: "0day", label: "[0DAY]", points: 2000 },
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

  function stageMult(stage) {
    const s = Math.max(1, Math.floor(stage || 1));
    return Math.min(1.28, 1.0 + (s - 1) * 0.045);
  }

  function frightDuration(stage) {
    const s = Math.max(1, Math.floor(stage || 1));
    if (s === 1) return 7.0;
    if (s === 2) return 6.0;
    if (s === 3) return 5.0;
    if (s === 4) return 4.5;
    if (s <= 7) return 3.5;
    if (s <= 10) return 2.5;
    return 1.5;
  }

  function bonusForStage(stage) {
    const s = Math.max(1, Math.floor(stage || 1));
    if (s === 1) return BONUS_SPECS[0];
    if (s === 2) return BONUS_SPECS[1];
    if (s <= 4) return BONUS_SPECS[2];
    return BONUS_SPECS[3];
  }

  function waveScheduleForStage(stage) {
    const s = Math.max(1, Math.floor(stage || 1));
    if (s === 1) {
      return [
        { mode: "scatter", dur: 7 },
        { mode: "chase", dur: 20 },
        { mode: "scatter", dur: 7 },
        { mode: "chase", dur: 20 },
        { mode: "scatter", dur: 5 },
        { mode: "chase", dur: 20 },
        { mode: "scatter", dur: 5 },
        { mode: "chase", dur: Infinity },
      ];
    }
    if (s <= 4) {
      return [
        { mode: "scatter", dur: 6 },
        { mode: "chase", dur: 20 },
        { mode: "scatter", dur: 6 },
        { mode: "chase", dur: 20 },
        { mode: "scatter", dur: 4 },
        { mode: "chase", dur: Infinity },
      ];
    }
    return [
      { mode: "scatter", dur: 5 },
      { mode: "chase", dur: 22 },
      { mode: "scatter", dur: 4 },
      { mode: "chase", dur: 24 },
      { mode: "scatter", dur: 3 },
      { mode: "chase", dur: Infinity },
    ];
  }

  function modeBadge(config, frightActive = false) {
    const m = MODS[config.mod] || MODS.hack;
    const sp = SPEEDS[config.speed] || SPEEDS.classic;
    const base = `${m.label} · ${sp.label}`;
    return frightActive ? `${base} · SUDO` : base;
  }

  function bestKey(config) {
    return `pacman.${config.mod}.${config.speed}`;
  }

  function tileToPxX(tx) {
    return CONST.MAZE_LEFT + tx * CONST.TILE;
  }

  function tileToPxY(ty) {
    return CONST.MAZE_TOP + ty * CONST.TILE;
  }

  function getMazeDef(stage) {
    const idx = (Math.max(1, Math.floor(stage || 1)) - 1) % MAZES.length;
    return MAZES[idx];
  }

  function parseMaze(mazeDef) {
    const walls = [];
    const items = []; // 0=empty, 1=dot, 2=sudo
    const warpRows = [];
    let playerSpawn = { col: 11, row: 12 };
    let bonusSpawn = { col: CONST.BONUS_COL, row: CONST.BONUS_ROW };
    let totalPackets = 0;

    for (let r = 0; r < CONST.ROWS; r += 1) {
      const rowStr = mazeDef.rows[r];
      const wRow = [];
      const iRow = [];
      if (rowStr[0] !== "#" && rowStr[CONST.COLS - 1] !== "#") {
        warpRows.push(r);
      }
      for (let c = 0; c < CONST.COLS; c += 1) {
        const ch = rowStr[c];
        wRow.push(ch);
        if (ch === ".") {
          iRow.push(1);
          totalPackets += 1;
        } else if (ch === "O") {
          iRow.push(2);
          totalPackets += 1;
        } else {
          iRow.push(0);
        }
        if (ch === "P") playerSpawn = { col: c, row: r };
        if (ch === "B") bonusSpawn = { col: c, row: r };
      }
      walls.push(wRow);
      items.push(iRow);
    }

    // Precompute shortest-path BFS distance to pen exit (11, 6) for returning eyes
    const returnDist = Array.from({ length: CONST.ROWS }, () => Array(CONST.COLS).fill(Infinity));
    const exitCol = CONST.PEN_GATE_COL;
    const exitRow = CONST.PEN_GATE_ROW - 1;
    const bfsQ = [[exitCol, exitRow]];
    returnDist[exitRow][exitCol] = 0;
    const parsedGrid = { walls, items, warpRows, playerSpawn, bonusSpawn, totalPackets, returnDist };
    while (bfsQ.length > 0) {
      const [bc, br] = bfsQ.shift();
      const nd = returnDist[br][bc] + 1;
      for (const dirName of DIR_ORDER) {
        const info = DIRS[dirName];
        const nr = br + info.dy;
        const ncRaw = bc + info.dx;
        if (nr < 0 || nr >= CONST.ROWS) continue;
        if ((ncRaw < 0 || ncRaw >= CONST.COLS) && walls[nr][0] === "#") continue;
        const nc = ((ncRaw % CONST.COLS) + CONST.COLS) % CONST.COLS;
        const ch = walls[nr][nc];
        if (ch === "#" || ch === "=" || ch === "-") continue;
        if (nd < returnDist[nr][nc]) {
          returnDist[nr][nc] = nd;
          bfsQ.push([nc, nr]);
        }
      }
    }

    return parsedGrid;
  }

  function tileChar(grid, col, row) {
    if (row < 0 || row >= CONST.ROWS) return "#";
    const wrappedCol = ((col % CONST.COLS) + CONST.COLS) % CONST.COLS;
    if ((col < 0 || col >= CONST.COLS) && grid.walls[row][0] === "#") {
      return "#";
    }
    return grid.walls[row][wrappedCol];
  }

  function isWalkableForPlayer(grid, col, row) {
    const ch = tileChar(grid, col, row);
    return ch !== "#" && ch !== "=" && ch !== "-";
  }

  function isWalkableForDaemon(grid, col, row, stateName) {
    const ch = tileChar(grid, col, row);
    if (ch === "#") return false;
    if (ch === "=" || ch === "-") {
      return stateName === "exiting" || stateName === "returning" || stateName === "in_pen";
    }
    return true;
  }

  function buildDaemons(stage) {
    const releaseScale = Math.max(0.45, 1 - (Math.max(1, stage) - 1) * 0.1);
    return DAEMON_DEFS.map((def) => ({
      id: def.id,
      name: def.name,
      tag: def.tag,
      x: def.startX,
      y: def.startY,
      dir: def.startDir,
      state: def.inPen ? "in_pen" : "scatter",
      scatterTarget: { col: def.scatter.col, row: def.scatter.row },
      penX: def.startX,
      penY: def.startY,
      releaseDots: Math.round(def.releaseDots * releaseScale),
      releaseSec: def.releaseSec * releaseScale,
      regenTimer: 0,
      lastDecisionKey: "",
      elroyTier: 0,
    }));
  }

  function loadStageLayout(state, stageNum, resetProgress = true) {
    const stage = clampInt(stageNum, 1, 99);
    const def = getMazeDef(stage);
    const parsed = parseMaze(def);

    state.stage = stage;
    state.mazeId = def.id;
    state.mazeName = def.name;
    state.grid = parsed;
    state.warpRows = parsed.warpRows;
    state.totalPackets = parsed.totalPackets;
    state.remainingPackets = parsed.totalPackets;
    state.dotsEaten = 0;
    state.stageElapsed = 0;
    state.stageDaemonsEaten = 0;
    state.bonusSpawnsDone = 0;
    state.bonus = null;
    state.elroyAnnounced = false;

    state.waveSchedule = waveScheduleForStage(stage);
    state.waveIndex = 0;
    state.waveTimer = state.waveSchedule[0].dur;
    state.waveMode = state.waveSchedule[0].mode;
    state.frightTimer = 0;
    state.frightChain = 0;
    state.eatFreezeTimer = 0;

    if (resetProgress) {
      state.empCharges = state.config.mod === "hack" ? CONST.EMP_START_CHARGES : 0;
    }

    resetActorsForStage(state);
  }

  function resetActorsForStage(state) {
    const ps = state.grid.playerSpawn;
    state.player.x = ps.col + 0.5;
    state.player.y = ps.row + 0.5;
    state.player.dir = "left";
    state.player.queuedDir = null;
    state.player.queueTimer = 0;
    state.player.eatSlowTimer = 0;
    state.player.moving = false;
    state.player.chompDist = 0;

    state.daemons = buildDaemons(state.stage);
    for (const d of state.daemons) {
      if (d.state !== "in_pen") d.state = state.waveMode;
    }
    state.frightTimer = 0;
    state.frightChain = 0;
    state.eatFreezeTimer = 0;
    state.stageElapsed = 0;
  }

  function createInitialState(opts = {}) {
    const mod = MODS[opts.mod] ? opts.mod : "hack";
    const speed = SPEEDS[opts.speed] ? opts.speed : "classic";
    const unlockedStage = clampInt(opts.unlockedStage || 1, 1, CONST.MAX_START_STAGE);
    const startStage = clampInt(opts.startStage || 1, 1, unlockedStage);
    const seed = (opts.seed >>> 0) || 0x5041434d;

    const state = {
      phase: "title", // title | ready | playing | respawn | stage_clear | paused | game_over
      pausedFrom: null,
      rngState: seed,
      config: { mod, speed, startStage },

      score: 0,
      stageStartScore: 0,
      bestScore: Math.max(0, Math.floor(opts.bestScore || 0)),
      isNewBest: false,
      extraLifeAwarded: false,
      lives: CONST.START_LIVES,

      stage: startStage,
      unlockedStage,
      mazeId: 0,
      mazeName: MAZES[0].name,
      grid: null,
      warpRows: [],
      totalPackets: 0,
      remainingPackets: 0,
      dotsEaten: 0,
      stageElapsed: 0,
      daemonsEatenTotal: 0,
      stageDaemonsEaten: 0,
      cleanRouteBonus: 0,

      empCharges: mod === "hack" ? CONST.EMP_START_CHARGES : 0,
      empUsedTotal: 0,

      waveSchedule: [],
      waveIndex: 0,
      waveTimer: 7,
      waveMode: "scatter",
      frightTimer: 0,
      frightChain: 0,
      eatFreezeTimer: 0,
      readyTimer: 0,
      respawnTimer: 0,
      bonusSpawnsDone: 0,
      bonus: null, // { kind, label, points, x, y, ttl }
      elroyAnnounced: false,
      killedBy: null,
      accumulator: 0,

      player: {
        x: 11.5,
        y: 12.5,
        dir: "left",
        queuedDir: null,
        queueTimer: 0,
        eatSlowTimer: 0,
        moving: false,
        chompDist: 0,
      },
      daemons: [],
    };

    loadStageLayout(state, startStage, true);
    return state;
  }

  function setConfig(state, partial = {}) {
    if (partial.mod && MODS[partial.mod]) {
      state.config.mod = partial.mod;
    }
    if (partial.speed && SPEEDS[partial.speed]) {
      state.config.speed = partial.speed;
    }
    if (typeof partial.unlockedStage === "number" && Number.isFinite(partial.unlockedStage)) {
      state.unlockedStage = clampInt(partial.unlockedStage, 1, CONST.MAX_START_STAGE);
      state.config.startStage = clampInt(state.config.startStage, 1, state.unlockedStage);
    }
    if (typeof partial.startStage === "number" && Number.isFinite(partial.startStage)) {
      state.config.startStage = clampInt(partial.startStage, 1, state.unlockedStage);
      if (state.phase === "title") {
        loadStageLayout(state, state.config.startStage, true);
      }
    }
    if (typeof partial.bestScore === "number" && Number.isFinite(partial.bestScore)) {
      state.bestScore = Math.max(0, Math.floor(partial.bestScore));
    }
    return state.config;
  }

  function addScore(state, pts, events) {
    const clean = Math.max(0, Math.round(pts));
    state.score += clean;
    if (state.score > state.bestScore) {
      state.bestScore = state.score;
      state.isNewBest = true;
    }
    if (!state.extraLifeAwarded && state.score >= CONST.EXTRA_LIFE_SCORE) {
      state.extraLifeAwarded = true;
      if (state.lives < CONST.MAX_LIVES) {
        state.lives += 1;
        if (events) events.push({ type: "extra_life", lives: state.lives });
      }
    }
    return clean;
  }

  function startRun(state, overrideStage = null) {
    const targetStage =
      overrideStage !== null && overrideStage !== undefined
        ? clampInt(overrideStage, 1, state.unlockedStage)
        : clampInt(state.config.startStage || 1, 1, state.unlockedStage);

    state.score = 0;
    state.stageStartScore = 0;
    state.isNewBest = false;
    state.extraLifeAwarded = false;
    state.lives = CONST.START_LIVES;
    state.daemonsEatenTotal = 0;
    state.empUsedTotal = 0;
    state.cleanRouteBonus = 0;
    state.killedBy = null;
    state.pausedFrom = null;
    state.accumulator = 0;

    loadStageLayout(state, targetStage, true);
    state.phase = "ready";
    state.readyTimer = CONST.READY_SEC;
    return [{ type: "run_start", stage: state.stage, mazeName: state.mazeName, totalPackets: state.totalPackets }];
  }

  function advanceStage(state) {
    const nextStage = state.stage + 1;
    state.stageStartScore = state.score;
    state.cleanRouteBonus = 0;
    state.killedBy = null;
    state.pausedFrom = null;
    state.accumulator = 0;

    loadStageLayout(state, nextStage, true);
    state.phase = "ready";
    state.readyTimer = CONST.READY_SEC;
    return [{ type: "stage_start", stage: state.stage, mazeName: state.mazeName, totalPackets: state.totalPackets }];
  }

  function continueStage(state) {
    state.score = state.stageStartScore;
    state.lives = CONST.START_LIVES;
    state.cleanRouteBonus = 0;
    state.killedBy = null;
    state.pausedFrom = null;
    state.accumulator = 0;

    loadStageLayout(state, state.stage, true);
    state.phase = "ready";
    state.readyTimer = CONST.READY_SEC;
    return [{ type: "stage_continue", stage: state.stage, score: state.score, mazeName: state.mazeName }];
  }

  function pauseGame(state) {
    if (state.phase === "playing" || state.phase === "ready" || state.phase === "respawn") {
      state.pausedFrom = state.phase;
      state.phase = "paused";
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
    state.accumulator = 0;
    loadStageLayout(state, state.config.startStage, true);
    return [{ type: "returned_to_title" }];
  }

  function triggerEmp(state, events) {
    if (state.phase !== "playing") return false;
    if (state.config.mod !== "hack") return false;
    if (state.empCharges <= 0) return false;

    state.empCharges -= 1;
    state.empUsedTotal += 1;
    const rebooted = [];
    for (const d of state.daemons) {
      if (d.state === "in_pen" || d.state === "exiting" || d.state === "returning") continue;
      const dist = Math.hypot(d.x - state.player.x, d.y - state.player.y);
      if (dist <= CONST.EMP_RADIUS_TILES) {
        d.state = "returning";
        d.lastDecisionKey = "";
        rebooted.push({ id: d.id, name: d.name, x: d.x, y: d.y });
      }
    }
    if (events) {
      events.push({
        type: "emp_pulse",
        x: state.player.x,
        y: state.player.y,
        radiusPx: CONST.EMP_RADIUS_TILES * CONST.TILE,
        count: rebooted.length,
        rebooted,
      });
    }
    return true;
  }

  function resolveInputDir(input) {
    if (input.dir && DIRS[input.dir]) return input.dir;
    const ax = Number(input.axisX || 0);
    const ay = Number(input.axisY || 0);
    if (Math.abs(ax) < 0.2 && Math.abs(ay) < 0.2) return null;
    if (Math.abs(ax) >= Math.abs(ay)) return ax > 0 ? "right" : "left";
    return ay > 0 ? "down" : "up";
  }

  function stepPlayer(state, input, dt, events) {
    const p = state.player;
    const req = resolveInputDir(input);
    if (req) {
      p.queuedDir = req;
      p.queueTimer = CONST.TURN_BUFFER_SEC;
    } else if (p.queueTimer > 0) {
      p.queueTimer = Math.max(0, p.queueTimer - dt);
      if (p.queueTimer === 0) p.queuedDir = null;
    }

    if (p.eatSlowTimer > 0) p.eatSlowTimer = Math.max(0, p.eatSlowTimer - dt);

    const speedCfg = SPEEDS[state.config.speed] || SPEEDS.classic;
    const slowMult = p.eatSlowTimer > 0 ? 0.92 : 1.0;
    const stepDist = CONST.PLAYER_BASE_SPEED * stageMult(state.stage) * speedCfg.mult * slowMult * dt;

    const col = Math.floor(p.x);
    const row = Math.floor(p.y);
    const cx = col + 0.5;
    const cy = row + 0.5;

    // Buffered turn / cornering forgiveness
    if (p.queuedDir && p.queuedDir !== p.dir) {
      const curD = DIRS[p.dir];
      const nxtD = DIRS[p.queuedDir];
      if (nxtD.opposite === p.dir) {
        p.dir = p.queuedDir;
        p.queuedDir = null;
        p.queueTimer = 0;
      } else {
        const travelErr = curD.dx !== 0 ? Math.abs(p.x - cx) : Math.abs(p.y - cy);
        const targetCol = col + nxtD.dx;
        const targetRow = row + nxtD.dy;
        if (travelErr <= CONST.CORNER_WINDOW && isWalkableForPlayer(state.grid, targetCol, targetRow)) {
          p.dir = p.queuedDir;
          p.queuedDir = null;
          p.queueTimer = 0;
        }
      }
    }

    const d = DIRS[p.dir];
    const prevX = p.x;
    const prevY = p.y;

    // Gently center perpendicular axis for smooth cornering
    if (d.dx !== 0) {
      const dyErr = cy - p.y;
      if (Math.abs(dyErr) > 1e-4) {
        const pull = Math.min(Math.abs(dyErr), stepDist * 1.45);
        p.y += Math.sign(dyErr) * pull;
      }
      const nextCol = col + d.dx;
      const canAdvance = isWalkableForPlayer(state.grid, nextCol, row);
      let nx = p.x + d.dx * stepDist;
      if (!canAdvance) {
        if (d.dx > 0 && nx > cx) nx = cx;
        if (d.dx < 0 && nx < cx) nx = cx;
      }
      p.x = nx;
    } else {
      const dxErr = cx - p.x;
      if (Math.abs(dxErr) > 1e-4) {
        const pull = Math.min(Math.abs(dxErr), stepDist * 1.45);
        p.x += Math.sign(dxErr) * pull;
      }
      const nextRow = row + d.dy;
      const canAdvance = isWalkableForPlayer(state.grid, col, nextRow);
      let ny = p.y + d.dy * stepDist;
      if (!canAdvance) {
        if (d.dy > 0 && ny > cy) ny = cy;
        if (d.dy < 0 && ny < cy) ny = cy;
      }
      p.y = ny;
    }

    // Horizontal wrap-around warp tunnels
    if (p.x < 0) {
      p.x += CONST.COLS;
      if (events) events.push({ type: "warp_wrap", entity: "player", row, from: "left", to: "right" });
    } else if (p.x >= CONST.COLS) {
      p.x -= CONST.COLS;
      if (events) events.push({ type: "warp_wrap", entity: "player", row, from: "right", to: "left" });
    }

    const moved = Math.hypot(p.x - prevX, p.y - prevY);
    p.moving = moved > 1e-4;
    if (p.moving && moved < 2) {
      p.chompDist += moved;
    }
  }

  function computeDaemonTarget(state, d) {
    if (d.state === "returning") {
      return { col: CONST.PEN_GATE_COL, row: CONST.PEN_GATE_ROW - 1 };
    }
    if (d.state === "scatter" && d.elroyTier === 0) {
      return d.scatterTarget;
    }
    // Chase target per daemon personality
    const pCol = Math.floor(state.player.x);
    const pRow = Math.floor(state.player.y);
    const pDir = DIRS[state.player.dir];

    if (d.id === "root") {
      return { col: pCol, row: pRow };
    }
    if (d.id === "fork") {
      return { col: pCol + 4 * pDir.dx, row: pRow + 4 * pDir.dy };
    }
    if (d.id === "pipe") {
      const rootD = state.daemons[0];
      const rCol = rootD ? Math.floor(rootD.x) : pCol;
      const rRow = rootD ? Math.floor(rootD.y) : pRow;
      const pivotX = pCol + 2 * pDir.dx;
      const pivotY = pRow + 2 * pDir.dy;
      return { col: 2 * pivotX - rCol, row: 2 * pivotY - rRow };
    }
    // cron: chases player if > 8 tiles away, else retreats to scatter corner
    const distToPlayer = Math.hypot(Math.floor(d.x) - pCol, Math.floor(d.y) - pRow);
    return distToPlayer > 8 ? { col: pCol, row: pRow } : d.scatterTarget;
  }

  function chooseDaemonDirection(state, d, col, row) {
    const rev = DIRS[d.dir].opposite;
    const valid = [];
    for (const dirName of DIR_ORDER) {
      if (dirName === rev) continue;
      const info = DIRS[dirName];
      const nc = col + info.dx;
      const nr = row + info.dy;
      // Don't re-enter pen gate unless returning
      if (tileChar(state.grid, nc, nr) === "=" && d.state !== "returning") continue;
      if (isWalkableForDaemon(state.grid, nc, nr, d.state)) {
        valid.push(dirName);
      }
    }
    if (d.state === "returning") {
      // Follow exact BFS shortest path back to pen gate (11, 6), allowing instant reversal if needed
      const candidates = [...valid];
      const rInfo = DIRS[rev];
      if (isWalkableForDaemon(state.grid, col + rInfo.dx, row + rInfo.dy, d.state)) {
        candidates.push(rev);
      }
      let bestDir = candidates[0] || d.dir;
      let bestDist = Infinity;
      for (const dirName of candidates) {
        const info = DIRS[dirName];
        const nr = row + info.dy;
        const ncRaw = col + info.dx;
        if (nr < 0 || nr >= CONST.ROWS) continue;
        if (tileChar(state.grid, ncRaw, nr) === "=") continue;
        const nc = ((ncRaw % CONST.COLS) + CONST.COLS) % CONST.COLS;
        const dist = state.grid.returnDist[nr][nc];
        if (dist < bestDist) {
          bestDist = dist;
          bestDir = dirName;
        }
      }
      return bestDir;
    }

    if (valid.length === 0) {
      // Fallback: reverse if cornered
      const rInfo = DIRS[rev];
      if (isWalkableForDaemon(state.grid, col + rInfo.dx, row + rInfo.dy, d.state)) return rev;
      return d.dir;
    }
    if (valid.length === 1) return valid[0];

    if (d.state === "frightened") {
      return valid[Math.floor(nextRand(state) * valid.length)];
    }

    const target = computeDaemonTarget(state, d);
    let bestDir = valid[0];
    let bestDistSq = Infinity;
    for (const dirName of valid) {
      const info = DIRS[dirName];
      const dx = col + info.dx - target.col;
      const dy = row + info.dy - target.row;
      const dSq = dx * dx + dy * dy;
      if (dSq < bestDistSq) {
        bestDistSq = dSq;
        bestDir = dirName;
      }
    }
    return bestDir;
  }

  function daemonSpeed(state, d) {
    const speedCfg = SPEEDS[state.config.speed] || SPEEDS.classic;
    let spd = CONST.DAEMON_BASE_SPEED * stageMult(state.stage) * speedCfg.mult;
    if (d.state === "returning") return spd * 1.85;
    if (d.state === "exiting") return spd * 0.72;
    if (d.state === "frightened") return spd * 0.58;

    const col = Math.floor(d.x);
    const row = Math.floor(d.y);
    if (state.warpRows.includes(row) && (col <= 2 || col >= CONST.COLS - 3)) {
      return spd * 0.55;
    }
    if (d.id === "root") {
      if (d.elroyTier >= 2) spd *= 1.12;
      else if (d.elroyTier === 1) spd *= 1.06;
    }
    return spd;
  }

  function stepDaemons(state, dt, isAttract, events) {
    for (const d of state.daemons) {
      if (d.state === "in_pen") {
        if (d.regenTimer > 0) {
          d.regenTimer = Math.max(0, d.regenTimer - dt);
          if (d.regenTimer === 0) {
            d.state = "exiting";
            d.lastDecisionKey = "";
          }
          continue;
        }
        // Release check (dots OR elapsed fallback)
        if (!isAttract && (state.dotsEaten >= d.releaseDots || state.stageElapsed >= d.releaseSec)) {
          d.state = "exiting";
          d.lastDecisionKey = "";
        }
        continue;
      }

      const spd = daemonSpeed(state, d);
      const stepDist = spd * dt;

      if (d.state === "exiting") {
        if (Math.abs(d.x - CONST.PEN_EXIT_X) > 0.04) {
          const moveX = Math.min(Math.abs(CONST.PEN_EXIT_X - d.x), stepDist);
          d.x += Math.sign(CONST.PEN_EXIT_X - d.x) * moveX;
          d.dir = CONST.PEN_EXIT_X > d.x ? "right" : "left";
        } else {
          d.x = CONST.PEN_EXIT_X;
          d.dir = "up";
          const moveY = Math.min(Math.abs(d.y - CONST.PEN_EXIT_Y), stepDist);
          d.y -= moveY;
          if (d.y <= CONST.PEN_EXIT_Y + 0.02) {
            d.y = CONST.PEN_EXIT_Y;
            d.dir = "left";
            d.state = state.frightTimer > 0 ? "frightened" : state.waveMode;
            d.lastDecisionKey = "";
          }
        }
        continue;
      }

      // Returning eyes drop straight into the pen once over the gate
      if (d.state === "returning") {
        if (Math.abs(d.x - CONST.PEN_EXIT_X) < 0.28 && Math.abs(d.y - CONST.PEN_EXIT_Y) < 0.28) {
          d.x = CONST.PEN_EXIT_X;
          d.dir = "down";
          d.y += stepDist;
          if (d.y >= CONST.PEN_HOME_Y) {
            d.y = CONST.PEN_HOME_Y;
            d.state = "in_pen";
            d.regenTimer = CONST.PEN_REGEN_SEC;
            d.lastDecisionKey = "";
            if (events) events.push({ type: "daemon_regen", id: d.id, name: d.name });
          }
          continue;
        }
        if (d.x === CONST.PEN_EXIT_X && d.y > CONST.PEN_EXIT_Y && d.y < CONST.PEN_HOME_Y) {
          d.dir = "down";
          d.y = Math.min(CONST.PEN_HOME_Y, d.y + stepDist);
          if (d.y >= CONST.PEN_HOME_Y) {
            d.state = "in_pen";
            d.regenTimer = CONST.PEN_REGEN_SEC;
            d.lastDecisionKey = "";
            if (events) events.push({ type: "daemon_regen", id: d.id, name: d.name });
          }
          continue;
        }
      }

      const col = Math.floor(d.x);
      const row = Math.floor(d.y);
      const cx = col + 0.5;
      const cy = row + 0.5;
      const key = `${col},${row}`;
      const curD = DIRS[d.dir];

      // Decide next turn when crossing or sitting at tile center
      const prevOff = curD.dx !== 0 ? d.x - cx : d.y - cy;
      const nextOff = prevOff + (curD.dx !== 0 ? curD.dx : curD.dy) * stepDist;
      const crossingCenter =
        (prevOff === 0) ||
        (Math.sign(prevOff) !== Math.sign(nextOff)) ||
        Math.abs(prevOff) < 0.04;

      if (crossingCenter && d.lastDecisionKey !== key) {
        d.x = cx;
        d.y = cy;
        d.dir = chooseDaemonDirection(state, d, col, row);
        d.lastDecisionKey = key;
        const chosen = DIRS[d.dir];
        const rem = Math.max(0, stepDist - Math.abs(prevOff));
        d.x += chosen.dx * rem;
        d.y += chosen.dy * rem;
      } else {
        d.x += curD.dx * stepDist;
        d.y += curD.dy * stepDist;
        // Clamp against wall if somehow blocked
        const aheadCol = col + curD.dx;
        const aheadRow = row + curD.dy;
        if (!isWalkableForDaemon(state.grid, aheadCol, aheadRow, d.state)) {
          if (curD.dx > 0 && d.x > cx) {
            d.x = cx;
            d.dir = chooseDaemonDirection(state, d, col, row);
            d.lastDecisionKey = key;
          } else if (curD.dx < 0 && d.x < cx) {
            d.x = cx;
            d.dir = chooseDaemonDirection(state, d, col, row);
            d.lastDecisionKey = key;
          } else if (curD.dy > 0 && d.y > cy) {
            d.y = cy;
            d.dir = chooseDaemonDirection(state, d, col, row);
            d.lastDecisionKey = key;
          } else if (curD.dy < 0 && d.y < cy) {
            d.y = cy;
            d.dir = chooseDaemonDirection(state, d, col, row);
            d.lastDecisionKey = key;
          }
        }
      }

      // Horizontal warp wrap for daemons
      if (d.x < 0) {
        d.x += CONST.COLS;
        d.lastDecisionKey = "";
      } else if (d.x >= CONST.COLS) {
        d.x -= CONST.COLS;
        d.lastDecisionKey = "";
      }
    }
  }

  function reverseActiveDaemons(state) {
    for (const d of state.daemons) {
      if (d.state === "scatter" || d.state === "chase" || d.state === "frightened") {
        const rev = DIRS[d.dir].opposite;
        const col = Math.floor(d.x);
        const row = Math.floor(d.y);
        const rInfo = DIRS[rev];
        if (isWalkableForDaemon(state.grid, col + rInfo.dx, row + rInfo.dy, d.state)) {
          d.dir = rev;
          d.lastDecisionKey = "";
        }
      }
    }
  }

  function stepFixed(state, input, dt, events) {
    if (state.phase === "title") {
      // Gentle attract motion behind Title card
      stepDaemons(state, dt * 0.75, true, null);
      return;
    }

    if (state.phase === "ready") {
      // Allow pre-buffering opening direction during READY banner!
      const req = resolveInputDir(input);
      if (req) {
        state.player.queuedDir = req;
        state.player.queueTimer = CONST.TURN_BUFFER_SEC;
      }
      state.readyTimer -= dt;
      if (state.readyTimer <= 0) {
        state.readyTimer = 0;
        state.phase = "playing";
        events.push({ type: "ready_go", stage: state.stage });
      }
      return;
    }

    if (state.phase === "respawn") {
      state.respawnTimer -= dt;
      if (state.respawnTimer <= 0) {
        state.respawnTimer = 0;
        state.lives -= 1;
        if (state.lives <= 0) {
          state.lives = 0;
          state.phase = "game_over";
          events.push({
            type: "game_over",
            score: state.score,
            bestScore: state.bestScore,
            stage: state.stage,
            stageStartScore: state.stageStartScore,
            daemonsEaten: state.daemonsEatenTotal,
            isNewBest: state.isNewBest,
          });
          return;
        }
        resetActorsForStage(state);
        state.phase = "ready";
        state.readyTimer = CONST.READY_SEC;
        events.push({ type: "respawn_ready", lives: state.lives });
      }
      return;
    }

    if (state.phase !== "playing") return;

    // Brief arcade freeze-frame on eating a frightened daemon
    if (state.eatFreezeTimer > 0) {
      state.eatFreezeTimer = Math.max(0, state.eatFreezeTimer - dt);
      return;
    }

    state.stageElapsed += dt;

    // 1. Trigger [EMP] SIGTERM Pulse if requested
    if (input.emp) {
      triggerEmp(state, events);
    }

    // 2. Frightened countdown OR global Scatter/Chase wave schedule
    if (state.frightTimer > 0) {
      state.frightTimer = Math.max(0, state.frightTimer - dt);
      if (state.frightTimer === 0) {
        state.frightChain = 0;
        for (const d of state.daemons) {
          if (d.state === "frightened") {
            d.state = state.waveMode;
          }
        }
        events.push({ type: "sudo_end", waveMode: state.waveMode });
      }
    } else if (Number.isFinite(state.waveTimer)) {
      state.waveTimer -= dt;
      if (state.waveTimer <= 0 && state.waveIndex + 1 < state.waveSchedule.length) {
        state.waveIndex += 1;
        const nextWave = state.waveSchedule[state.waveIndex];
        state.waveMode = nextWave.mode;
        state.waveTimer = nextWave.dur;
        reverseActiveDaemons(state);
        for (const d of state.daemons) {
          if (d.state === "scatter" || d.state === "chase") {
            d.state = state.waveMode;
          }
        }
        events.push({ type: "wave_switch", mode: state.waveMode });
      }
    }

    // 3. Move Player & eat packet / [SU] root key / bonus exploit
    stepPlayer(state, input, dt, events);

    const pCol = clampInt(Math.floor(state.player.x), 0, CONST.COLS - 1);
    const pRow = clampInt(Math.floor(state.player.y), 0, CONST.ROWS - 1);
    const tileDist = Math.hypot(state.player.x - (pCol + 0.5), state.player.y - (pRow + 0.5));
    const item = state.grid.items[pRow][pCol];
    if (item !== 0 && tileDist <= CONST.PICKUP_RADIUS_TILES) {
      state.grid.items[pRow][pCol] = 0;
      state.remainingPackets -= 1;
      state.dotsEaten += 1;

      if (item === 1) {
        state.player.eatSlowTimer = 0.04;
        const pts = addScore(state, CONST.DOT_POINTS, events);
        events.push({ type: "dot_eaten", col: pCol, row: pRow, points: pts, remaining: state.remainingPackets });
      } else if (item === 2) {
        state.player.eatSlowTimer = 0.08;
        const pts = addScore(state, CONST.SUDO_POINTS, events);
        const dur = frightDuration(state.stage);
        state.frightTimer = dur;
        state.frightChain = 0;
        reverseActiveDaemons(state);
        for (const d of state.daemons) {
          if (d.state === "scatter" || d.state === "chase") {
            d.state = "frightened";
          }
        }
        events.push({ type: "sudo_eaten", col: pCol, row: pRow, points: pts, duration: dur, remaining: state.remainingPackets });
      }

      // Cruise Elroy update on `root` daemon
      const rootD = state.daemons[0];
      if (rootD) {
        const t1 = Math.min(36, 20 + state.stage * 2);
        const t2 = Math.min(20, 10 + state.stage);
        const prevTier = rootD.elroyTier;
        rootD.elroyTier = state.remainingPackets <= t2 ? 2 : state.remainingPackets <= t1 ? 1 : 0;
        if (rootD.elroyTier > 0 && prevTier === 0 && !state.elroyAnnounced) {
          state.elroyAnnounced = true;
          events.push({ type: "elroy_engaged", tier: rootD.elroyTier });
        }
      }

      // Bonus Exploit drop milestones (30% & 70% packets eaten)
      const pctEaten = state.dotsEaten / Math.max(1, state.totalPackets);
      if ((state.bonusSpawnsDone === 0 && pctEaten >= 0.3) || (state.bonusSpawnsDone === 1 && pctEaten >= 0.7)) {
        state.bonusSpawnsDone += 1;
        const spec = bonusForStage(state.stage);
        state.bonus = {
          kind: spec.kind,
          label: spec.label,
          points: spec.points,
          x: state.grid.bonusSpawn.col + 0.5,
          y: state.grid.bonusSpawn.row + 0.5,
          ttl: CONST.BONUS_TTL_SEC,
        };
        events.push({ type: "bonus_spawn", ...state.bonus });
      }

      // Stage Clear check!
      if (state.remainingPackets <= 0) {
        const cleanBonus = state.config.mod === "hack" ? state.empCharges * CONST.EMP_CLEAN_BONUS : 0;
        state.cleanRouteBonus = cleanBonus;
        if (cleanBonus > 0) addScore(state, cleanBonus, events);
        state.unlockedStage = clampInt(Math.max(state.unlockedStage, state.stage + 1), 1, CONST.MAX_START_STAGE);
        state.stageStartScore = state.score;
        state.phase = "stage_clear";
        events.push({
          type: "stage_clear",
          stage: state.stage,
          mazeName: state.mazeName,
          cleanRouteBonus: cleanBonus,
          score: state.score,
          unlockedStage: state.unlockedStage,
        });
        return;
      }
    }

    // 4. Bonus Exploit TTL & collection
    if (state.bonus) {
      state.bonus.ttl -= dt;
      if (state.bonus.ttl <= 0) {
        state.bonus = null;
      } else if (Math.hypot(state.player.x - state.bonus.x, state.player.y - state.bonus.y) <= CONST.HIT_RADIUS_TILES) {
        const b = state.bonus;
        state.bonus = null;
        const pts = addScore(state, b.points, events);
        let empGained = false;
        if (state.config.mod === "hack" && state.empCharges < CONST.EMP_MAX_CHARGES) {
          state.empCharges += 1;
          empGained = true;
        }
        events.push({ type: "bonus_eaten", kind: b.kind, label: b.label, x: b.x, y: b.y, points: pts, empGained });
      }
    }

    // 5. Move Daemons & check player-daemon collisions
    stepDaemons(state, dt, false, events);

    for (const d of state.daemons) {
      if (d.state === "in_pen" || d.state === "exiting" || d.state === "returning") continue;
      const dist = Math.hypot(state.player.x - d.x, state.player.y - d.y);
      if (dist <= CONST.HIT_RADIUS_TILES) {
        if (d.state === "frightened") {
          state.frightChain = Math.min(4, state.frightChain + 1);
          const pts = addScore(state, 200 * (1 << (state.frightChain - 1)), events);
          d.state = "returning";
          d.lastDecisionKey = "";
          state.daemonsEatenTotal += 1;
          state.stageDaemonsEaten += 1;
          state.eatFreezeTimer = CONST.EAT_FREEZE_SEC;
          events.push({
            type: "daemon_eaten",
            id: d.id,
            name: d.name,
            x: d.x,
            y: d.y,
            chain: state.frightChain,
            points: pts,
          });
          return;
        }

        // Lethal hit -> respawn phase
        state.killedBy = d.name;
        state.phase = "respawn";
        state.respawnTimer = CONST.RESPAWN_SEC;
        events.push({
          type: "player_hit",
          byId: d.id,
          byName: d.name,
          x: state.player.x,
          y: state.player.y,
          livesRemainingAfter: Math.max(0, state.lives - 1),
        });
        return;
      }
    }
  }

  function step(state, input = {}, rawDt = CONST.FIXED_DT) {
    const dt = clamp(Number(rawDt) || 0, 0, CONST.MAX_FRAME_DT);
    const events = [];
    if (state.phase === "paused" || state.phase === "stage_clear" || state.phase === "game_over") {
      return events;
    }
    let empPending = Boolean(input.emp);
    state.accumulator += dt;
    while (state.accumulator >= CONST.FIXED_DT) {
      state.accumulator -= CONST.FIXED_DT;
      stepFixed(state, empPending ? { ...input, emp: true } : { ...input, emp: false }, CONST.FIXED_DT, events);
      empPending = false;
      if (state.phase === "paused" || state.phase === "stage_clear" || state.phase === "game_over") {
        state.accumulator = 0;
        break;
      }
    }
    return events;
  }

  return Object.freeze({
    CONST,
    MODS,
    SPEEDS,
    DIRS,
    DIR_ORDER,
    MAZES,
    DAEMON_DEFS,
    BONUS_SPECS,
    stageMult,
    frightDuration,
    bonusForStage,
    modeBadge,
    bestKey,
    tileToPxX,
    tileToPxY,
    getMazeDef,
    parseMaze,
    tileChar,
    isWalkableForPlayer,
    isWalkableForDaemon,
    computeDaemonTarget,
    createInitialState,
    setConfig,
    startRun,
    advanceStage,
    continueStage,
    pauseGame,
    resumeGame,
    returnToTitle,
    triggerEmp,
    step,
  });
});
