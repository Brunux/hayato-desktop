/* Breakout v2 — Pure Deterministic Hacker ICE-Breach Engine
 *
 * Zero DOM or Phaser dependencies so every collision, multi-ball drain,
 * exploit capsule (FRK/EXP/LSR/PIN/SU/SLW), Logic-Bomb 3x3 EMP chain BFS,
 * Encrypted Vault drop, Overclock Root Surge, anti-horizontal-trap, and
 * stage-checkpoint continuation is verified headlessly under `node --test`.
 */
((root, factory) => {
  const api = factory();
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else {
    root.BreakoutLogic = api;
  }
})(typeof globalThis !== "undefined" ? globalThis : window, () => {
  "use strict";

  const CONST = Object.freeze({
    WIDTH: 960,
    HEIGHT: 580,
    WALL_LEFT: 30,
    WALL_RIGHT: 930,
    WALL_TOP: 28,
    DANGER_Y: 549,
    LOSS_Y: 562,

    COLS: 12,
    BRICK_W: 70,
    BRICK_H: 28,
    GAP_X: 4,
    GAP_Y: 4,
    GRID_X: 38,
    GRID_Y: 58,

    PADDLE_Y: 520,
    PADDLE_H: 20,
    PADDLE_SPEED: 620,
    BALL_R: 7,

    FIXED_DT: 1 / 120,
    MAX_SUBSTEP_DIST: 3.0,
    MAX_FRAME_DT: 0.05,
    MAX_PADDLE_ANGLE_RAD: (62 * Math.PI) / 180,
    MIN_VY_RATIO: Math.sin((16 * Math.PI) / 180),
    STALL_LIMIT: 24,
    MAX_SPEED: 680,
    START_LIVES: 3,
    MAX_LIVES: 5,

    // Bounded Entity Caps
    MAX_BALLS: 5,
    MAX_CAPSULES: 4,
    MAX_LASERS: 8,

    // Exploit Capsules, Weapons & Overclock
    CAPSULE_W: 42,
    CAPSULE_H: 18,
    CAPSULE_SPEED: 145,
    CAPSULE_MIN_SPACING_SEC: 0.6,
    DROP_PITY_LIMIT: 9,
    DROP_CHANCE_BASE: 0.2,
    DROP_CHANCE_BOMB: 0.25,
    DROP_CHANCE_ARMOR: 0.28,
    DROP_CHANCE_REACTOR: 0.38,

    LASER_W: 6,
    LASER_H: 16,
    LASER_SPEED: 740,
    LASER_COOLDOWN: 0.24,

    CATCH_AUTO_RELEASE: 3.0,
    SLOW_FACTOR: 0.75,
    FORK_ANGLE_DEG: 22,
    FORK_OVERFLOW_BONUS: 300,
    CAPSULE_COLLECT_BONUS: 100,
    CAPSULE_REFRESH_BONUS: 150,

    OVERCLOCK_COMBO_STEP: 8,
    OVERCLOCK_DURATION: 3.0,
  });

  const BRICK_TYPES = Object.freeze({
    D: { kind: "D", name: "DATA", hp: 1, points: 50, crackPoints: 0, tier: 1, breakable: true, role: "ok" },
    P: { kind: "P", name: "PULSE", hp: 1, points: 100, crackPoints: 0, tier: 2, breakable: true, role: "accent" },
    F: { kind: "F", name: "FLUX", hp: 1, points: 150, crackPoints: 0, tier: 3, breakable: true, role: "accentAlt" },
    A: { kind: "A", name: "ARMOR", hp: 2, points: 250, crackPoints: 25, tier: 4, breakable: true, role: "warn" },
    R: { kind: "R", name: "REACTOR", hp: 3, points: 400, crackPoints: 35, tier: 5, breakable: true, role: "danger" },
    S: { kind: "S", name: "FIREWALL", hp: Infinity, points: 0, crackPoints: 0, tier: 0, breakable: false, role: "border" },
    B: { kind: "B", name: "LOGIC-BOMB", hp: 1, points: 200, crackPoints: 0, tier: 4, breakable: true, role: "danger" },
    V: { kind: "V", name: "VAULT", hp: 1, points: 300, crackPoints: 30, tier: 4, breakable: true, role: "accentAlt" },
  });

  const EXPLOIT_SPECS = Object.freeze({
    FRK: { code: "FRK", label: "FORK BOMB", pill: "[FRK]", role: "accentAlt", duration: 0, weight: 22 },
    EXP: { code: "EXP", label: "BUFFER EXPAND", pill: "[EXP]", role: "ok", duration: 14.0, weight: 20 },
    LSR: { code: "LSR", label: "PORT SCANNER", pill: "[LSR]", role: "danger", duration: 12.0, weight: 18 },
    PIN: { code: "PIN", label: "PACKET CATCH", pill: "[PIN]", role: "accent", duration: 14.0, weight: 16 },
    SU: { code: "SU", label: "SUDO PIERCE", pill: "[$SU]", role: "warn", duration: 8.0, weight: 12 },
    SLW: { code: "SLW", label: "CLOCK THROTTLE", pill: "[SLW]", role: "info", duration: 10.0, weight: 12 },
  });

  const EXPLOIT_ORDER = Object.freeze(["FRK", "EXP", "LSR", "PIN", "SU", "SLW"]);

  const STAGES = Object.freeze([
    {
      code: "01",
      name: "DMZ PROXY",
      paddleTier: "md",
      rows: [
        ".AAAAAAAAAA.",
        ".FFVFFFFVFF.",
        "PPPP.BB.PPPP",
        "PPPPPPPPPPPP",
        "DDDDDDDDDDDD",
        ".DDDDDDDDDD.",
      ],
    },
    {
      code: "02",
      name: "HAYATO WING",
      paddleTier: "md",
      rows: [
        "R..AAAAAA..R",
        "VA..FFFF..AV",
        ".FF.BPPB.FF.",
        "..PP.DD.PP..",
        "...DDDDDD...",
        "..P..VV..P..",
        ".D........D.",
      ],
    },
    {
      code: "03",
      name: "TWIN VAULTS",
      paddleTier: "md",
      rows: [
        ".AAAA..AAAA.",
        ".ARRA..ARRA.",
        ".ABVA..AVBA.",
        ".S..S..S..S.",
        ".PPPP..PPPP.",
        "DDDDV..VDDDD",
        "..FF....FF..",
      ],
    },
    {
      code: "04",
      name: "KERNEL LATTICE",
      paddleTier: "sm",
      rows: [
        "F.A.R..R.A.F",
        ".P.V.AA.V.P.",
        "A.P.B..B.P.A",
        ".S.D.FF.D.S.",
        "D.P.A..A.P.D",
        ".B.D.VV.D.B.",
        "P.D.S..S.D.P",
        ".D..FFFF..D.",
      ],
    },
    {
      code: "05",
      name: "ROOT MAINFRAME",
      paddleTier: "sm",
      rows: [
        "..AAVVVVAA..",
        ".AFFFFFFFFA.",
        ".ABARRRRABA.",
        ".AFARRRRAFA.",
        ".SS.ABBA.SS.",
        "PPPVFFFFVPPP",
        ".DDDD..DDDD.",
        "..PP....PP..",
      ],
    },
  ]);

  const PADDLE_WIDTHS = Object.freeze({
    sm: 90,
    md: 110,
    lg: 150,
  });

  function clamp(v, lo, hi) {
    return Math.max(lo, Math.min(hi, v));
  }

  function nextRand(state) {
    state.rngState = (state.rngState + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state.rngState ^ (state.rngState >>> 15), 1 | state.rngState);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  }

  function paddleTierForStage(stageIndex, loop) {
    if (loop >= 2) return "sm";
    return STAGES[stageIndex % STAGES.length].paddleTier;
  }

  function baseSpeedForStage(stageIndex, loop) {
    return Math.min(560, 340 + stageIndex * 26 + (loop - 1) * 45);
  }

  function stageCoordsFromNumber(stageNumber) {
    const clean = Math.max(1, Math.floor(Number(stageNumber) || 1));
    const stageIndex = (clean - 1) % STAGES.length;
    const loop = Math.floor((clean - 1) / STAGES.length) + 1;
    return { stageIndex, loop, stageNumber: clean };
  }

  function buildStageBricks(stageIndex, loop) {
    const spec = STAGES[stageIndex % STAGES.length];
    const bricks = [];
    let id = 0;

    for (let r = 0; r < spec.rows.length; r += 1) {
      const rowStr = spec.rows[r];
      for (let c = 0; c < Math.min(CONST.COLS, rowStr.length); c += 1) {
        let code = rowStr[c];
        if (code === "." || code === " ") continue;
        if (loop >= 2 && code === "D") code = "P";
        if (loop >= 3 && code === "P" && r <= 2) code = "A";

        const def = BRICK_TYPES[code];
        if (!def) continue;
        const hp = code === "V" && loop >= 2 ? 2 : def.hp;
        const x = CONST.GRID_X + c * (CONST.BRICK_W + CONST.GAP_X);
        const y = CONST.GRID_Y + r * (CONST.BRICK_H + CONST.GAP_Y);
        bricks.push({
          id: id++,
          row: r,
          col: c,
          x,
          y,
          w: CONST.BRICK_W,
          h: CONST.BRICK_H,
          kind: def.kind,
          tier: def.tier,
          role: def.role,
          hp,
          maxHp: hp,
          points: def.points,
          crackPoints: def.crackPoints,
          breakable: def.breakable,
          alive: true,
        });
      }
    }
    return bricks;
  }

  function countRemainingBreakable(bricks) {
    let n = 0;
    for (let i = 0; i < bricks.length; i += 1) {
      if (bricks[i].alive && bricks[i].breakable) n += 1;
    }
    return n;
  }

  function stageLabel(state) {
    const spec = STAGES[state.stageIndex % STAGES.length];
    const num = String(state.stageNumber).padStart(2, "0");
    return state.loop > 1 ? `${num} // ${spec.name} [L${state.loop}]` : `${num} // ${spec.name}`;
  }

  function stageNameForNumber(stageNumber) {
    const { stageIndex, loop, stageNumber: num } = stageCoordsFromNumber(stageNumber);
    const spec = STAGES[stageIndex];
    const pad = String(num).padStart(2, "0");
    return loop > 1 ? `${pad} // ${spec.name} [L${loop}]` : `${pad} // ${spec.name}`;
  }

  function createEmptyEffects() {
    return { EXP: 0, LSR: 0, PIN: 0, SU: 0, SLW: 0 };
  }

  function syncPaddleWidth(state) {
    const tier = state.effects.EXP > 0 ? "lg" : state.paddle.baseTier;
    state.paddle.tier = tier;
    state.paddle.w = PADDLE_WIDTHS[tier];
    const halfW = state.paddle.w * 0.5;
    state.paddle.x = clamp(state.paddle.x, CONST.WALL_LEFT + halfW, CONST.WALL_RIGHT - halfW);
  }

  function makeBall(state, x, y, vx, vy, speed) {
    return {
      id: state.nextEntityId++,
      x,
      y,
      vx,
      vy,
      r: CONST.BALL_R,
      speed,
      stallBounces: 0,
      caught: false,
      catchOffset: 0,
      catchTimer: 0,
    };
  }

  function syncPrimaryBallAlias(state) {
    if (state.balls.length > 0) {
      state.ball = state.balls[0];
    }
  }

  function dockBall(state) {
    const bx = state.paddle.x;
    const by = state.paddle.y - CONST.PADDLE_H * 0.5 - CONST.BALL_R - 1;
    const b = makeBall(state, bx, by, 0, 0, state.baseSpeed);
    state.balls = [b];
    state.ball = b;
    state.aimBias = 0;
    state.stallBounces = 0;
  }

  function clearVolatileRunState(state) {
    state.effects = createEmptyEffects();
    state.overclockTimer = 0;
    state.laserCooldown = 0;
    state.capsuleDropCooldown = 0;
    state.capsules = [];
    state.lasers = [];
    syncPaddleWidth(state);
  }

  function loadStage(state, stageIndex, loop) {
    state.stageIndex = stageIndex % STAGES.length;
    state.loop = loop;
    state.stageNumber = (loop - 1) * STAGES.length + state.stageIndex + 1;
    state.unlockedStage = Math.max(state.unlockedStage || 1, state.stageNumber);
    state.baseSpeed = baseSpeedForStage(state.stageIndex, state.loop);
    state.paddle.baseTier = paddleTierForStage(state.stageIndex, state.loop);
    state.paddle.tier = state.paddle.baseTier;
    state.paddle.w = PADDLE_WIDTHS[state.paddle.tier];
    state.paddle.x = (CONST.WALL_LEFT + CONST.WALL_RIGHT) * 0.5;
    state.paddle.y = CONST.PADDLE_Y;
    state.bricks = buildStageBricks(state.stageIndex, state.loop);
    state.remaining = countRemainingBreakable(state.bricks);
    state.totalBreakable = state.remaining;
    state.combo = 0;
    state.missDropStreak = 0;
    state.accumulator = 0;
    clearVolatileRunState(state);
    dockBall(state);
  }

  function createInitialState(bestScore = 0, unlockedStage = 1, seed = 0x42524b32) {
    const state = {
      phase: "title", // title | ready | playing | paused | stage_clear | game_over
      resumePhase: "ready",
      rngState: (seed >>> 0) || 0x42524b32,
      nextEntityId: 1,

      score: 0,
      best: Math.max(0, Math.floor(bestScore || 0)),
      isNewBest: false,
      stageStartScore: 0,
      unlockedStage: Math.max(1, Math.floor(unlockedStage || 1)),
      continuesUsed: 0,

      lives: CONST.START_LIVES,
      combo: 0,
      maxCombo: 0,
      stageIndex: 0,
      loop: 1,
      stageNumber: 1,
      baseSpeed: 340,
      aimBias: 0,
      stallBounces: 0,
      stageBonus: 0,
      accumulator: 0,
      missDropStreak: 0,
      capsuleDropCooldown: 0,
      laserCooldown: 0,
      overclockTimer: 0,

      effects: createEmptyEffects(),
      paddle: {
        x: (CONST.WALL_LEFT + CONST.WALL_RIGHT) * 0.5,
        y: CONST.PADDLE_Y,
        w: PADDLE_WIDTHS.md,
        h: CONST.PADDLE_H,
        tier: "md",
        baseTier: "md",
      },
      balls: [],
      ball: null,
      capsules: [],
      lasers: [],
      bricks: [],
      remaining: 0,
      totalBreakable: 0,
    };
    loadStage(state, 0, 1);
    return state;
  }

  function startNewGame(state, startStageNumber = 1) {
    const { stageIndex, loop } = stageCoordsFromNumber(startStageNumber);
    state.score = 0;
    state.stageStartScore = 0;
    state.isNewBest = false;
    state.continuesUsed = 0;
    state.lives = CONST.START_LIVES;
    state.combo = 0;
    state.maxCombo = 0;
    state.stageBonus = 0;
    loadStage(state, stageIndex, loop);
    state.phase = "ready";
    state.resumePhase = "ready";
    return [{ type: "new_game", stageNumber: state.stageNumber }];
  }

  function continueStage(state) {
    if (state.phase !== "game_over" && state.phase !== "paused") return [];
    state.lives = CONST.START_LIVES;
    state.score = state.stageStartScore;
    state.continuesUsed += 1;
    state.combo = 0;
    state.stageBonus = 0;
    loadStage(state, state.stageIndex, state.loop);
    state.phase = "ready";
    state.resumePhase = "ready";
    return [{ type: "stage_continued", stageNumber: state.stageNumber, score: state.score }];
  }

  function launchAngleRad(aimBias) {
    const deg = 14 + clamp(aimBias, -1, 1) * 26;
    return (clamp(deg, -34, 34) * Math.PI) / 180;
  }

  function launchBall(state, axisX = 0) {
    if (state.phase !== "ready") return [];
    const bias = Math.abs(axisX) > 0.05 ? axisX : state.aimBias;
    const theta = launchAngleRad(bias);
    const ball = state.balls[0];
    if (!ball) return [];
    ball.speed = state.baseSpeed;
    ball.vx = ball.speed * Math.sin(theta);
    ball.vy = -ball.speed * Math.cos(theta);
    ball.caught = false;
    ball.stallBounces = 0;
    state.phase = "playing";
    state.resumePhase = "playing";
    state.stallBounces = 0;
    syncPrimaryBallAlias(state);
    return [{ type: "launch", x: ball.x, y: ball.y }];
  }

  function releaseCaughtBalls(state, axisX = 0) {
    const events = [];
    for (const ball of state.balls) {
      if (!ball.caught) continue;
      const rawOffset = ball.catchOffset / Math.max(1, state.paddle.w * 0.5);
      const u = clamp(rawOffset + clamp(axisX, -1, 1) * 0.16, -0.95, 0.95);
      const theta = u * CONST.MAX_PADDLE_ANGLE_RAD;
      ball.vx = ball.speed * Math.sin(theta);
      ball.vy = -ball.speed * Math.cos(theta);
      ball.caught = false;
      ball.catchTimer = 0;
      ball.y = state.paddle.y - CONST.PADDLE_H * 0.5 - ball.r - 0.5;
      enforceBallSpeedAndAngle(ball);
      events.push({ type: "ball_released", x: ball.x, y: ball.y });
    }
    return events;
  }

  function fireLasers(state, events) {
    if (state.phase !== "playing") return false;
    if (state.effects.LSR <= 0 || state.laserCooldown > 0) return false;
    if (state.lasers.length + 2 > CONST.MAX_LASERS) return false;

    const offsetX = Math.max(14, state.paddle.w * 0.5 - 12);
    const y = state.paddle.y - CONST.PADDLE_H * 0.5 - 6;
    const lx1 = state.paddle.x - offsetX;
    const lx2 = state.paddle.x + offsetX;
    state.lasers.push({ id: state.nextEntityId++, x: lx1, y, vy: -CONST.LASER_SPEED });
    state.lasers.push({ id: state.nextEntityId++, x: lx2, y, vy: -CONST.LASER_SPEED });
    state.laserCooldown = CONST.LASER_COOLDOWN;
    if (events) {
      events.push({ type: "laser_fire", x1: lx1, x2: lx2, y });
    }
    return true;
  }

  function pauseGame(state) {
    if (state.phase === "ready" || state.phase === "playing" || state.phase === "stage_clear") {
      state.resumePhase = state.phase;
      state.phase = "paused";
      return [{ type: "paused" }];
    }
    return [];
  }

  function resumeGame(state) {
    if (state.phase === "paused") {
      state.phase = state.resumePhase;
      return [{ type: "resumed" }];
    }
    return [];
  }

  function advanceStage(state) {
    if (state.phase !== "stage_clear") return [];
    const nextIdx = (state.stageIndex + 1) % STAGES.length;
    const nextLoop = nextIdx === 0 ? state.loop + 1 : state.loop;
    let extraLife = false;
    if (nextIdx === 0 && state.lives < CONST.MAX_LIVES) {
      state.lives += 1;
      extraLife = true;
    }
    state.stageStartScore = state.score;
    loadStage(state, nextIdx, nextLoop);
    state.phase = "ready";
    state.resumePhase = "ready";
    return [{ type: "stage_started", stageNumber: state.stageNumber, extraLife }];
  }

  function comboMultiplier(combo, overclockActive = false) {
    const base = combo <= 0 ? 1 : 1 + Math.min(4, Math.floor((combo - 1) / 3));
    return overclockActive ? Math.max(5, base) : base;
  }

  function isRootPierceActive(state) {
    return state.effects.SU > 0 || state.overclockTimer > 0;
  }

  function effectiveBallSpeed(state, ball) {
    return ball.speed * (state.effects.SLW > 0 ? CONST.SLOW_FACTOR : 1.0);
  }

  function addScore(state, delta) {
    state.score += delta;
    if (state.score > state.best) {
      state.best = state.score;
      state.isNewBest = true;
    }
  }

  function enforceBallSpeedAndAngle(ball) {
    const mag = Math.hypot(ball.vx, ball.vy);
    if (mag < 1e-6) {
      ball.vx = 0;
      ball.vy = -ball.speed;
      return;
    }
    let nx = ball.vx / mag;
    let ny = ball.vy / mag;
    if (Math.abs(ny) < CONST.MIN_VY_RATIO) {
      const signY = ny < 0 ? -1 : 1;
      const signX = nx < 0 ? -1 : 1;
      ny = signY * CONST.MIN_VY_RATIO;
      nx = signX * Math.sqrt(Math.max(0, 1 - ny * ny));
    }
    ball.vx = nx * ball.speed;
    ball.vy = ny * ball.speed;
  }

  function applyStallNudge(ball) {
    if (ball.stallBounces < CONST.STALL_LIMIT) return;
    ball.stallBounces = 0;
    const angle = Math.atan2(ball.vy, ball.vx) + (ball.vx >= 0 ? -0.07 : 0.07);
    ball.vx = Math.cos(angle) * ball.speed;
    ball.vy = Math.sin(angle) * ball.speed;
    enforceBallSpeedAndAngle(ball);
  }

  function movePaddle(state, input, dt) {
    const halfW = state.paddle.w * 0.5;
    const minX = CONST.WALL_LEFT + halfW;
    const maxX = CONST.WALL_RIGHT - halfW;
    const prevX = state.paddle.x;

    if (typeof input.pointerX === "number" && Number.isFinite(input.pointerX)) {
      const target = clamp(input.pointerX, minX, maxX);
      const maxMove = CONST.PADDLE_SPEED * 1.65 * dt;
      const diff = target - state.paddle.x;
      state.paddle.x += clamp(diff, -maxMove, maxMove);
    } else if (input.axisX) {
      state.paddle.x = clamp(
        state.paddle.x + clamp(input.axisX, -1, 1) * CONST.PADDLE_SPEED * dt,
        minX,
        maxX
      );
    }
    return state.paddle.x - prevX;
  }

  function circleIntersectsRect(cx, cy, r, rx, ry, rw, rh) {
    const closestX = clamp(cx, rx, rx + rw);
    const closestY = clamp(cy, ry, ry + rh);
    const dx = cx - closestX;
    const dy = cy - closestY;
    const distSq = dx * dx + dy * dy;
    if (distSq > r * r) return null;
    return { closestX, closestY, dx, dy, distSq };
  }

  function rollExploitCode(state) {
    const entries = [];
    let total = 0;
    for (const code of EXPLOIT_ORDER) {
      const spec = EXPLOIT_SPECS[code];
      const w = code === "FRK" && state.balls.length >= CONST.MAX_BALLS ? 0 : spec.weight;
      if (w > 0) {
        entries.push({ code, w });
        total += w;
      }
    }
    let roll = nextRand(state) * total;
    for (const entry of entries) {
      roll -= entry.w;
      if (roll <= 0) return entry.code;
    }
    return entries[entries.length - 1].code;
  }

  function maybeSpawnCapsule(state, brick, events) {
    if (state.capsules.length >= CONST.MAX_CAPSULES) return null;

    const isVault = brick.kind === "V";
    if (!isVault && state.capsuleDropCooldown > 0) return null;

    let drop = isVault;
    if (!drop) {
      state.missDropStreak += 1;
      const chance =
        brick.kind === "R"
          ? CONST.DROP_CHANCE_REACTOR
          : brick.kind === "A"
            ? CONST.DROP_CHANCE_ARMOR
            : brick.kind === "B"
              ? CONST.DROP_CHANCE_BOMB
              : CONST.DROP_CHANCE_BASE;
      if (state.missDropStreak >= CONST.DROP_PITY_LIMIT || nextRand(state) < chance) {
        drop = true;
      }
    }
    if (!drop) return null;

    state.missDropStreak = 0;
    if (!isVault) state.capsuleDropCooldown = CONST.CAPSULE_MIN_SPACING_SEC;

    const code = rollExploitCode(state);
    const spec = EXPLOIT_SPECS[code];
    const cap = {
      id: state.nextEntityId++,
      code,
      role: spec.role,
      x: brick.x + brick.w * 0.5,
      y: brick.y + brick.h * 0.5,
      w: CONST.CAPSULE_W,
      h: CONST.CAPSULE_H,
      vy: CONST.CAPSULE_SPEED,
    };
    state.capsules.push(cap);
    events.push({ type: "capsule_spawn", id: cap.id, code: cap.code, role: cap.role, x: cap.x, y: cap.y });
    return cap;
  }

  function applyExploit(state, code, x, y, events) {
    const spec = EXPLOIT_SPECS[code];
    if (!spec) return;

    let points = CONST.CAPSULE_COLLECT_BONUS;
    let refreshed = false;

    if (code === "FRK") {
      const source = state.balls.find((b) => !b.caught) || state.balls[0];
      if (!source || state.balls.length >= CONST.MAX_BALLS) {
        points = CONST.FORK_OVERFLOW_BONUS;
      } else {
        const baseAng = Math.atan2(source.vy, source.vx);
        const deltaRad = (CONST.FORK_ANGLE_DEG * Math.PI) / 180;
        for (const sign of [-1, 1]) {
          if (state.balls.length >= CONST.MAX_BALLS) break;
          const a = baseAng + sign * deltaRad;
          const nb = makeBall(state, source.x, source.y, Math.cos(a) * source.speed, Math.sin(a) * source.speed, source.speed);
          enforceBallSpeedAndAngle(nb);
          state.balls.push(nb);
        }
        syncPrimaryBallAlias(state);
      }
    } else {
      refreshed = state.effects[code] > 0;
      points = refreshed ? CONST.CAPSULE_REFRESH_BONUS : CONST.CAPSULE_COLLECT_BONUS;
      state.effects[code] = spec.duration;
      if (code === "EXP") {
        syncPaddleWidth(state);
      }
    }

    addScore(state, points);
    events.push({
      type: "capsule_collect",
      code,
      label: spec.label,
      role: spec.role,
      x,
      y,
      points,
      refreshed,
      ballCount: state.balls.length,
    });
  }

  function checkStageClear(state, events) {
    if (state.remaining > 0) return false;
    const bonus = 250 * state.stageNumber + state.lives * 50;
    state.stageBonus = bonus;
    addScore(state, bonus);
    state.unlockedStage = Math.max(state.unlockedStage, state.stageNumber + 1);
    state.phase = "stage_clear";
    state.resumePhase = "stage_clear";
    events.push({
      type: "stage_clear",
      stageNumber: state.stageNumber,
      bonus,
    });
    return true;
  }

  function detonateBombChain(state, originBomb, mult, events) {
    const queue = [originBomb];
    const detonatedIds = new Set([originBomb.id]);

    while (queue.length > 0) {
      const bomb = queue.shift();
      const bx = bomb.x + bomb.w * 0.5;
      const by = bomb.y + bomb.h * 0.5;
      events.push({ type: "bomb_explode", brickId: bomb.id, x: bx, y: by, row: bomb.row, col: bomb.col });

      // Row-major deterministic 3x3 scan
      const neighbors = [];
      for (const b of state.bricks) {
        if (!b.alive || !b.breakable) continue;
        if (Math.abs(b.row - bomb.row) <= 1 && Math.abs(b.col - bomb.col) <= 1) {
          neighbors.push(b);
        }
      }
      neighbors.sort((a, b) => (a.row !== b.row ? a.row - b.row : a.col - b.col));

      for (const nb of neighbors) {
        if (!nb.alive) continue;
        nb.hp -= 2;
        const cx = nb.x + nb.w * 0.5;
        const cy = nb.y + nb.h * 0.5;
        if (nb.hp <= 0) {
          nb.alive = false;
          state.remaining -= 1;
          const gained = nb.points * mult;
          addScore(state, gained);
          events.push({
            type: "brick_break",
            brickId: nb.id,
            kind: nb.kind,
            tier: nb.tier,
            role: nb.role,
            x: cx,
            y: cy,
            points: gained,
            combo: state.combo,
            mult,
            fromBlast: true,
          });
          maybeSpawnCapsule(state, nb, events);
          if (nb.kind === "B" && !detonatedIds.has(nb.id)) {
            detonatedIds.add(nb.id);
            queue.push(nb);
          }
        } else {
          const gained = nb.crackPoints * mult;
          addScore(state, gained);
          events.push({
            type: "brick_crack",
            brickId: nb.id,
            kind: nb.kind,
            hp: nb.hp,
            role: nb.role,
            x: cx,
            y: cy,
            points: gained,
            combo: state.combo,
            mult,
          });
        }
      }
    }
  }

  function damageBrick(state, brick, events, { incrementCombo = true } = {}) {
    if (!brick.alive || !brick.breakable) return false;

    if (incrementCombo) {
      state.combo += 1;
      if (state.combo > state.maxCombo) state.maxCombo = state.combo;
      if (state.combo > 0 && state.combo % CONST.OVERCLOCK_COMBO_STEP === 0) {
        state.overclockTimer = CONST.OVERCLOCK_DURATION;
        events.push({ type: "overclock_trigger", combo: state.combo });
      }
    }

    const mult = comboMultiplier(state.combo, state.overclockTimer > 0);
    brick.hp -= 1;
    const cx = brick.x + brick.w * 0.5;
    const cy = brick.y + brick.h * 0.5;

    if (brick.hp <= 0) {
      brick.alive = false;
      state.remaining -= 1;
      const gained = brick.points * mult;
      addScore(state, gained);
      events.push({
        type: "brick_break",
        brickId: brick.id,
        kind: brick.kind,
        tier: brick.tier,
        role: brick.role,
        x: cx,
        y: cy,
        points: gained,
        combo: state.combo,
        mult,
      });
      maybeSpawnCapsule(state, brick, events);
      if (brick.kind === "B") {
        detonateBombChain(state, brick, mult, events);
      }
      return checkStageClear(state, events);
    }

    const gained = brick.crackPoints * mult;
    addScore(state, gained);
    events.push({
      type: "brick_crack",
      brickId: brick.id,
      kind: brick.kind,
      hp: brick.hp,
      role: brick.role,
      x: cx,
      y: cy,
      points: gained,
      combo: state.combo,
      mult,
    });
    return false;
  }

  function stepFixed(state, input, dt, events) {
    const paddleDx = movePaddle(state, input, dt);

    if (state.phase === "ready") {
      if (Math.abs(input.axisX || 0) > 0.05) {
        state.aimBias = clamp(state.aimBias + input.axisX * dt * 2.4, -1, 1);
      } else if (Math.abs(paddleDx) > 0.2) {
        state.aimBias = clamp(state.aimBias + Math.sign(paddleDx) * dt * 1.5, -1, 1);
      }
      const b = state.balls[0];
      if (b) {
        b.x = state.paddle.x;
        b.y = state.paddle.y - CONST.PADDLE_H * 0.5 - CONST.BALL_R - 1;
      }
      return;
    }

    if (state.phase !== "playing") return;

    // 1. Tick exploit timers, Overclock & cooldowns
    if (state.capsuleDropCooldown > 0) state.capsuleDropCooldown = Math.max(0, state.capsuleDropCooldown - dt);
    if (state.laserCooldown > 0) state.laserCooldown = Math.max(0, state.laserCooldown - dt);
    if (state.overclockTimer > 0) state.overclockTimer = Math.max(0, state.overclockTimer - dt);

    const prevExp = state.effects.EXP > 0;
    const prevPin = state.effects.PIN > 0;
    for (const key of ["EXP", "LSR", "PIN", "SU", "SLW"]) {
      if (state.effects[key] > 0) {
        state.effects[key] = Math.max(0, state.effects[key] - dt);
      }
    }
    if (prevExp && state.effects.EXP <= 0) {
      syncPaddleWidth(state);
    }
    if (prevPin && state.effects.PIN <= 0) {
      const rel = releaseCaughtBalls(state, input.axisX || 0);
      for (const ev of rel) events.push(ev);
    }

    // Auto-fire lasers if holding Space/A and no ball is caught
    const anyCaught = state.balls.some((b) => b.caught);
    if (!anyCaught && input.actionHeld && state.effects.LSR > 0) {
      fireLasers(state, events);
    }

    // 2. Step falling Exploit Capsules
    const pLeft = state.paddle.x - state.paddle.w * 0.5;
    const pRight = state.paddle.x + state.paddle.w * 0.5;
    const pTop = state.paddle.y - state.paddle.h * 0.5;
    const pBot = state.paddle.y + state.paddle.h * 0.5;

    for (let i = state.capsules.length - 1; i >= 0; i -= 1) {
      const cap = state.capsules[i];
      cap.y += cap.vy * dt;
      if (cap.y - cap.h * 0.5 > CONST.LOSS_Y + 6) {
        state.capsules.splice(i, 1);
        continue;
      }
      const cLeft = cap.x - cap.w * 0.5;
      const cRight = cap.x + cap.w * 0.5;
      const cTop = cap.y - cap.h * 0.5;
      const cBot = cap.y + cap.h * 0.5;
      if (cRight >= pLeft && cLeft <= pRight && cBot >= pTop && cTop <= pBot) {
        state.capsules.splice(i, 1);
        applyExploit(state, cap.code, cap.x, pTop, events);
      }
    }

    // 3. Step Twin Laser Bolts
    for (let i = state.lasers.length - 1; i >= 0; i -= 1) {
      const bolt = state.lasers[i];
      bolt.y += bolt.vy * dt;
      if (bolt.y + CONST.LASER_H * 0.5 < CONST.WALL_TOP) {
        state.lasers.splice(i, 1);
        continue;
      }
      let hit = null;
      for (let j = 0; j < state.bricks.length; j += 1) {
        const b = state.bricks[j];
        if (!b.alive) continue;
        if (
          bolt.x + CONST.LASER_W * 0.5 >= b.x &&
          bolt.x - CONST.LASER_W * 0.5 <= b.x + b.w &&
          bolt.y - CONST.LASER_H * 0.5 <= b.y + b.h &&
          bolt.y + CONST.LASER_H * 0.5 >= b.y
        ) {
          hit = b;
          break;
        }
      }
      if (hit) {
        state.lasers.splice(i, 1);
        if (!hit.breakable) {
          events.push({
            type: "steel_hit",
            brickId: hit.id,
            x: hit.x + hit.w * 0.5,
            y: hit.y + hit.h * 0.5,
          });
        } else if (damageBrick(state, hit, events, { incrementCombo: false })) {
          return;
        }
      }
    }

    // 4. Step each active Ball with sub-stepped tunneling protection
    const pierceActive = isRootPierceActive(state);
    for (let bi = state.balls.length - 1; bi >= 0; bi -= 1) {
      const ball = state.balls[bi];

      if (ball.caught) {
        ball.x = clamp(
          state.paddle.x + ball.catchOffset,
          CONST.WALL_LEFT + ball.r,
          CONST.WALL_RIGHT - ball.r
        );
        ball.y = state.paddle.y - CONST.PADDLE_H * 0.5 - ball.r - 1;
        ball.catchTimer -= dt;
        if (ball.catchTimer <= 0) {
          const rel = releaseCaughtBalls(state, input.axisX || 0);
          for (const ev of rel) events.push(ev);
        }
        continue;
      }

      const speedScale = state.effects.SLW > 0 ? CONST.SLOW_FACTOR : 1.0;
      const dist = ball.speed * speedScale * dt;
      const substeps = Math.max(1, Math.ceil(dist / CONST.MAX_SUBSTEP_DIST));
      const subDt = (dt * speedScale) / substeps;

      let drained = false;
      for (let s = 0; s < substeps; s += 1) {
        ball.x += ball.vx * subDt;
        ball.y += ball.vy * subDt;

        // 4a. Arena wall reflections
        if (ball.x - ball.r < CONST.WALL_LEFT) {
          ball.x = CONST.WALL_LEFT + ball.r;
          ball.vx = Math.abs(ball.vx);
          ball.stallBounces += 1;
          enforceBallSpeedAndAngle(ball);
          applyStallNudge(ball);
          events.push({ type: "wall_hit", x: ball.x, y: ball.y });
        } else if (ball.x + ball.r > CONST.WALL_RIGHT) {
          ball.x = CONST.WALL_RIGHT - ball.r;
          ball.vx = -Math.abs(ball.vx);
          ball.stallBounces += 1;
          enforceBallSpeedAndAngle(ball);
          applyStallNudge(ball);
          events.push({ type: "wall_hit", x: ball.x, y: ball.y });
        }

        if (ball.y - ball.r < CONST.WALL_TOP) {
          ball.y = CONST.WALL_TOP + ball.r;
          ball.vy = Math.abs(ball.vy);
          ball.stallBounces += 1;
          enforceBallSpeedAndAngle(ball);
          applyStallNudge(ball);
          events.push({ type: "wall_hit", x: ball.x, y: ball.y });
        }

        // 4b. Paddle deflection (or PIN Packet Catch)
        if (ball.vy > 0) {
          const px = state.paddle.x - state.paddle.w * 0.5;
          const py = state.paddle.y - state.paddle.h * 0.5;
          if (circleIntersectsRect(ball.x, ball.y, ball.r, px, py, state.paddle.w, state.paddle.h)) {
            const rawOffset = (ball.x - state.paddle.x) / (state.paddle.w * 0.5);
            if (state.effects.PIN > 0) {
              ball.caught = true;
              ball.catchOffset = clamp(ball.x - state.paddle.x, -state.paddle.w * 0.44, state.paddle.w * 0.44);
              ball.catchTimer = CONST.CATCH_AUTO_RELEASE;
              ball.y = py - ball.r - 1;
              ball.stallBounces = 0;
              state.combo = 0;
              events.push({ type: "ball_caught", x: ball.x, y: py });
              break;
            }
            const english = clamp(input.axisX || 0, -1, 1) * 0.08;
            const u = clamp(rawOffset + english, -1, 1);
            const theta = u * CONST.MAX_PADDLE_ANGLE_RAD;
            ball.vx = ball.speed * Math.sin(theta);
            ball.vy = -ball.speed * Math.cos(theta);
            ball.y = py - ball.r - 0.01;
            ball.stallBounces = 0;
            state.combo = 0;
            enforceBallSpeedAndAngle(ball);
            events.push({ type: "paddle_hit", x: ball.x, y: py, offset: u });
          }
        }

        // 4c. Deterministic closest-brick resolution
        let hitBrick = null;
        let hitInfo = null;
        let bestCenterDistSq = Infinity;

        for (let i = 0; i < state.bricks.length; i += 1) {
          const b = state.bricks[i];
          if (!b.alive) continue;
          const info = circleIntersectsRect(ball.x, ball.y, ball.r, b.x, b.y, b.w, b.h);
          if (!info) continue;
          const bCx = b.x + b.w * 0.5;
          const bCy = b.y + b.h * 0.5;
          const cDistSq = (ball.x - bCx) * (ball.x - bCx) + (ball.y - bCy) * (ball.y - bCy);
          if (
            cDistSq < bestCenterDistSq ||
            (cDistSq === bestCenterDistSq &&
              hitBrick &&
              (b.row < hitBrick.row || (b.row === hitBrick.row && b.col < hitBrick.col)))
          ) {
            bestCenterDistSq = cDistSq;
            hitBrick = b;
            hitInfo = info;
          }
        }

        if (hitBrick && hitInfo) {
          const shouldPierce = pierceActive && hitBrick.breakable && hitBrick.hp <= 1;

          if (!shouldPierce) {
            const overlapX = Math.min(ball.x + ball.r - hitBrick.x, hitBrick.x + hitBrick.w - (ball.x - ball.r));
            const overlapY = Math.min(ball.y + ball.r - hitBrick.y, hitBrick.y + hitBrick.h - (ball.y - ball.r));
            const flipX =
              Math.abs(hitInfo.dx) > Math.abs(hitInfo.dy) + 0.01 ||
              (Math.abs(hitInfo.dx - hitInfo.dy) <= 0.01 && overlapX < overlapY);

            if (flipX) {
              if (ball.x < hitBrick.x + hitBrick.w * 0.5) {
                ball.x = hitBrick.x - ball.r - 0.01;
                ball.vx = -Math.abs(ball.vx);
              } else {
                ball.x = hitBrick.x + hitBrick.w + ball.r + 0.01;
                ball.vx = Math.abs(ball.vx);
              }
            } else if (ball.y < hitBrick.y + hitBrick.h * 0.5) {
              ball.y = hitBrick.y - ball.r - 0.01;
              ball.vy = -Math.abs(ball.vy);
            } else {
              ball.y = hitBrick.y + hitBrick.h + ball.r + 0.01;
              ball.vy = Math.abs(ball.vy);
            }
          }

          if (!hitBrick.breakable) {
            ball.stallBounces += 1;
            enforceBallSpeedAndAngle(ball);
            applyStallNudge(ball);
            events.push({
              type: "steel_hit",
              brickId: hitBrick.id,
              x: hitBrick.x + hitBrick.w * 0.5,
              y: hitBrick.y + hitBrick.h * 0.5,
            });
          } else {
            ball.stallBounces = 0;
            ball.speed = Math.min(state.baseSpeed + 150, CONST.MAX_SPEED, ball.speed + 2.6);
            enforceBallSpeedAndAngle(ball);
            if (damageBrick(state, hitBrick, events, { incrementCombo: true })) {
              return;
            }
          }
        }

        // 4d. Loss plane check
        if (ball.y - ball.r > CONST.LOSS_Y) {
          drained = true;
          break;
        }
      }

      if (drained) {
        state.balls.splice(bi, 1);
        events.push({ type: "ball_lost", remainingBalls: state.balls.length });
        if (state.balls.length === 0) {
          state.lives = Math.max(0, state.lives - 1);
          state.combo = 0;
          clearVolatileRunState(state);
          if (state.lives <= 0) {
            state.phase = "game_over";
            events.push({
              type: "game_over",
              score: state.score,
              best: state.best,
              stageNumber: state.stageNumber,
              stageStartScore: state.stageStartScore,
            });
          } else {
            state.phase = "ready";
            state.resumePhase = "ready";
            dockBall(state);
            events.push({ type: "life_lost", lives: state.lives });
          }
          return;
        }
        syncPrimaryBallAlias(state);
      }
    }
    syncPrimaryBallAlias(state);
  }

  function step(state, input = {}, rawDt = CONST.FIXED_DT) {
    const dt = clamp(Number(rawDt) || 0, 0, CONST.MAX_FRAME_DT);
    const events = [];
    if (state.phase !== "ready" && state.phase !== "playing") {
      return events;
    }
    state.accumulator += dt;
    while (state.accumulator >= CONST.FIXED_DT) {
      state.accumulator -= CONST.FIXED_DT;
      stepFixed(state, input, CONST.FIXED_DT, events);
      if (state.phase !== "ready" && state.phase !== "playing") {
        state.accumulator = 0;
        break;
      }
    }
    return events;
  }

  return Object.freeze({
    CONST,
    BRICK_TYPES,
    EXPLOIT_SPECS,
    EXPLOIT_ORDER,
    STAGES,
    PADDLE_WIDTHS,
    createInitialState,
    startNewGame,
    continueStage,
    launchBall,
    releaseCaughtBalls,
    fireLasers,
    launchAngleRad,
    pauseGame,
    resumeGame,
    advanceStage,
    stageLabel,
    stageNameForNumber,
    comboMultiplier,
    isRootPierceActive,
    effectiveBallSpeed,
    applyExploit,
    step,
  });
});
