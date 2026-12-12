/* Pong v2 — NETCAT // PACKET DUEL Pure Deterministic Simulation
 *
 * Zero DOM or Phaser dependencies so every collision, spin deflection,
 * Magnus curve, Rally Heat escalation, timed SYN-FLOOD smash, mid-court
 * Kernel Node ([MTU], [FW], [LAG], [SYN]), Center Firewall deflection,
 * 3-tier CPU AI, and Phase invariant is tested headlessly under `node --test`.
 */
((root, factory) => {
  const api = factory();
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else {
    root.PongLogic = api;
  }
})(typeof globalThis !== "undefined" ? globalThis : window, () => {
  "use strict";

  const CONST = Object.freeze({
    WIDTH: 960,
    HEIGHT: 580,
    WALL_TOP: 28,
    WALL_BOTTOM: 552,
    CENTER_X: 480,
    CENTER_Y: 290,
    GOAL_LEFT: 24,
    GOAL_RIGHT: 936,

    P1_X: 52,
    P2_X: 908,
    PADDLE_W: 18,
    PADDLE_H: 104,
    PADDLE_H_MTU: 148,
    PADDLE_SPEED: 540,
    BALL_R: 8,

    BASE_SPEED: 430,
    MAX_SPEED: 880,
    RALLY_TAU: 10.5,
    SMASH_BONUS: 28,

    FIXED_DT: 1 / 120,
    MAX_SUBSTEP_DIST: 3.0,
    MAX_FRAME_DT: 0.05,
    MAX_BOUNCE_ANGLE_RAD: (54 * Math.PI) / 180,
    SPIN_ANGLE_RAD: (10 * Math.PI) / 180,
    MAX_TOTAL_ANGLE_RAD: (60 * Math.PI) / 180,
    MIN_VX_RATIO: Math.cos((62 * Math.PI) / 180),
    SPIN_CURVE_ACCEL: 90,

    SERVE_DELAY_SEC: 1.25,
    POINT_DELAY_SEC: 0.85,
    POINT_SKIP_GUARD_SEC: 0.25,

    // Pong v2 Hacker/Netcat Mechanics
    SURGE_WINDOW_SEC: 0.18,
    SURGE_POST_GRACE_SEC: 0.06,
    SURGE_COOLDOWN_SEC: 1.8,
    SYN_SPEED_BONUS: 160,
    SYN_CURVE_MULT: 1.65,

    NODE_SPAWN_MIN_SEC: 5.0,
    NODE_SPAWN_MAX_SEC: 7.0,
    NODE_RADIUS: 18,
    NODE_TTL_SEC: 11.0,
    NODE_X_MIN: 340,
    NODE_X_MAX: 620,

    MTU_DURATION_SEC: 9.0,
    FW_DURATION_SEC: 8.0,
    FW_WIDTH: 16,
    FW_HEIGHT: 72,
    FW_HIT_COOLDOWN_SEC: 0.12,
    LAG_DURATION_SEC: 7.0,
    LAG_SPEED_FACTOR: 0.72,
  });

  const WIN_SCORES = Object.freeze([5, 7, 11, 15]);
  const MODS_MODES = Object.freeze(["hack", "pure"]);

  const DIFFICULTIES = Object.freeze({
    easy: {
      id: "easy",
      label: "EASY",
      daemon: "cron",
      port: "0022",
      synChance: 0.0,
      maxSpeed: 310,
      reactionSec: 0.21,
      errorPx: 38,
      predictBounces: 0,
      tacticalBias: 0.0,
      deadbandPx: 10,
      idleSpeedFactor: 0.42,
    },
    medium: {
      id: "medium",
      label: "MEDIUM",
      daemon: "sshd",
      port: "0443",
      synChance: 0.24,
      maxSpeed: 435,
      reactionSec: 0.11,
      errorPx: 18,
      predictBounces: 1,
      tacticalBias: 0.28,
      deadbandPx: 6,
      idleSpeedFactor: 0.55,
    },
    hard: {
      id: "hard",
      label: "HARD",
      daemon: "systemd",
      port: "8080",
      synChance: 0.52,
      maxSpeed: 525,
      reactionSec: 0.045,
      errorPx: 7,
      predictBounces: 2,
      tacticalBias: 0.55,
      deadbandPx: 3,
      idleSpeedFactor: 0.68,
    },
  });

  const KERNEL_NODES = Object.freeze({
    MTU: { code: "MTU", label: "BUFFER EXPAND", role: "ok", weight: 28 },
    FW: { code: "FW", label: "NET FIREWALL", role: "accentAlt", weight: 24 },
    LAG: { code: "LAG", label: "QoS THROTTLE", role: "warn", weight: 24 },
    SYN: { code: "SYN", label: "OVERCLOCK PKT", role: "danger", weight: 24 },
  });

  const NODE_ORDER = Object.freeze(["MTU", "FW", "LAG", "SYN"]);

  function clamp(v, lo, hi) {
    return Math.max(lo, Math.min(hi, v));
  }

  function nextRand(state) {
    state.rngState = (state.rngState + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state.rngState ^ (state.rngState >>> 15), 1 | state.rngState);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  }

  function targetSpeedForRally(rally) {
    const r = Math.max(0, rally);
    return Math.round(
      CONST.BASE_SPEED + (CONST.MAX_SPEED - CONST.BASE_SPEED) * (1 - Math.exp(-r / CONST.RALLY_TAU))
    );
  }

  /** 0 = normal (0-5), 1 = warm (6-11), 2 = overdrive (12+) */
  function heatTier(rally) {
    if (rally >= 12) return 2;
    if (rally >= 6) return 1;
    return 0;
  }

  function effectiveHeat(state) {
    if (state.ball && state.ball.overclockForced) return 2;
    return heatTier(state.rally);
  }

  function minPaddleY(h = CONST.PADDLE_H) {
    return CONST.WALL_TOP + h * 0.5;
  }

  function maxPaddleY(h = CONST.PADDLE_H) {
    return CONST.WALL_BOTTOM - h * 0.5;
  }

  function syncPaddleHeight(paddle) {
    paddle.h = paddle.mtuTimer > 0 ? CONST.PADDLE_H_MTU : CONST.PADDLE_H;
    paddle.y = clamp(paddle.y, minPaddleY(paddle.h), maxPaddleY(paddle.h));
  }

  function predictInterceptY(ballX, ballY, vx, vy, targetX, maxBounces = 2) {
    if (vx <= 1e-4) return CONST.CENTER_Y;
    const dx = targetX - ballX;
    if (dx <= 0) return clamp(ballY, minPaddleY(), maxPaddleY());

    const lo = CONST.WALL_TOP + CONST.BALL_R;
    const hi = CONST.WALL_BOTTOM - CONST.BALL_R;
    const span = hi - lo;

    let y = ballY + vy * (dx / vx);
    let bounces = 0;
    while ((y < lo || y > hi) && bounces < maxBounces) {
      if (y < lo) y = lo + (lo - y);
      else if (y > hi) y = hi - (y - hi);
      bounces += 1;
    }
    if (y < lo || y > hi) {
      const mod = (((y - lo) % (span * 2)) + span * 2) % (span * 2);
      const folded = mod <= span ? lo + mod : hi - (mod - span);
      y = folded * 0.5 + CONST.CENTER_Y * 0.5;
    }
    return clamp(y, minPaddleY(), maxPaddleY());
  }

  function modeBadge(config) {
    const modTag = config.mods === "pure" ? "PURE" : "HACK";
    if (config.mode === "2p") return `2P · LOCAL · ${modTag}`;
    const diff = DIFFICULTIES[config.difficulty] || DIFFICULTIES.medium;
    return `1P · ${diff.label} · ${modTag}`;
  }

  function linkBadge(config) {
    if (config.mode === "2p") return { peer: "pts/1", port: "9000" };
    const diff = DIFFICULTIES[config.difficulty] || DIFFICULTIES.medium;
    return { peer: diff.daemon, port: diff.port };
  }

  function makePaddle(x) {
    return {
      x,
      y: CONST.CENTER_Y,
      vy: 0,
      w: CONST.PADDLE_W,
      h: CONST.PADDLE_H,
      surgeWindow: 0,
      surgeCooldown: 0,
      mtuTimer: 0,
      lagTimer: 0,
    };
  }

  function createInitialState(opts = {}) {
    const mode = opts.mode === "2p" ? "2p" : "1p";
    const difficulty = DIFFICULTIES[opts.difficulty] ? opts.difficulty : "medium";
    const mods = opts.mods === "pure" ? "pure" : "hack";
    const winScore = WIN_SCORES.includes(opts.winScore) ? opts.winScore : 7;
    const seed = (opts.seed >>> 0) || 0x4859544f;

    return {
      phase: "title", // title | serve | playing | point_scored | paused | match_over
      resumePhase: null,
      rngState: seed,
      nextEntityId: 1,
      config: { mode, difficulty, mods, winScore },

      score: { p1: 0, p2: 0 },
      winner: null,
      serveDir: 1,
      serveTimer: CONST.SERVE_DELAY_SEC,
      pointTimer: 0,
      lastScorer: null,

      rally: 0,
      longestRally: 0,
      bestRally: Math.max(0, Math.floor(opts.bestRally || 0)),
      isNewBestRally: false,
      peakSpeed: CONST.BASE_SPEED,
      matchPointAnnounced: false,
      accumulator: 0,

      synCount: { p1: 0, p2: 0 },
      nodesClaimed: 0,
      kernelNode: null,
      nodeSpawnTimer: 6.0,
      firewall: null,

      p1: makePaddle(CONST.P1_X),
      p2: makePaddle(CONST.P2_X),
      ball: {
        x: CONST.CENTER_X,
        y: CONST.CENTER_Y,
        vx: 0,
        vy: 0,
        r: CONST.BALL_R,
        speed: CONST.BASE_SPEED,
        spin: 0,
        lastHitBy: null,
        sinceHitSec: 99,
        synActive: false,
        overclockForced: false,
      },
      ai: {
        planActive: false,
        reactionTimer: 0,
        targetY: CONST.CENTER_Y,
        aimError: 0,
        tacticalBias: 0,
        idleOffset: 0,
        willSurge: false,
      },
    };
  }

  function setConfig(state, partial = {}) {
    if (partial.mode === "1p" || partial.mode === "2p") state.config.mode = partial.mode;
    if (partial.difficulty && DIFFICULTIES[partial.difficulty]) state.config.difficulty = partial.difficulty;
    if (partial.mods === "hack" || partial.mods === "pure") state.config.mods = partial.mods;
    if (WIN_SCORES.includes(partial.winScore)) state.config.winScore = partial.winScore;
    return state.config;
  }

  function resetPaddleModifiers(paddle) {
    paddle.surgeWindow = 0;
    paddle.surgeCooldown = 0;
    paddle.mtuTimer = 0;
    paddle.lagTimer = 0;
    syncPaddleHeight(paddle);
  }

  function resetCenterForServe(state, dir) {
    state.serveDir = dir >= 0 ? 1 : -1;
    state.serveTimer = CONST.SERVE_DELAY_SEC;
    state.rally = 0;
    state.kernelNode = null;
    state.firewall = null;
    state.nodeSpawnTimer = CONST.NODE_SPAWN_MIN_SEC + nextRand(state) * (CONST.NODE_SPAWN_MAX_SEC - CONST.NODE_SPAWN_MIN_SEC);
    resetPaddleModifiers(state.p1);
    resetPaddleModifiers(state.p2);
    state.ball.x = CONST.CENTER_X;
    state.ball.y = CONST.CENTER_Y;
    state.ball.vx = 0;
    state.ball.vy = 0;
    state.ball.speed = CONST.BASE_SPEED;
    state.ball.spin = 0;
    state.ball.lastHitBy = null;
    state.ball.sinceHitSec = 99;
    state.ball.synActive = false;
    state.ball.overclockForced = false;
    state.ai.planActive = false;
    state.ai.reactionTimer = 0;
    state.ai.willSurge = false;
    state.ai.idleOffset = (nextRand(state) * 2 - 1) * 34;
  }

  function startMatch(state) {
    state.score.p1 = 0;
    state.score.p2 = 0;
    state.winner = null;
    state.lastScorer = null;
    state.longestRally = 0;
    state.isNewBestRally = false;
    state.peakSpeed = CONST.BASE_SPEED;
    state.matchPointAnnounced = false;
    state.accumulator = 0;
    state.synCount.p1 = 0;
    state.synCount.p2 = 0;
    state.nodesClaimed = 0;
    state.p1.y = CONST.CENTER_Y;
    state.p1.vy = 0;
    state.p2.y = CONST.CENTER_Y;
    state.p2.vy = 0;
    const firstDir = nextRand(state) < 0.5 ? 1 : -1;
    resetCenterForServe(state, firstDir);
    state.phase = "serve";
    state.resumePhase = null;
    return [{ type: "match_start", serveDir: state.serveDir }];
  }

  function serveBall(state) {
    if (state.phase !== "serve") return [];
    const deg = 14 + nextRand(state) * 12;
    const signY = nextRand(state) < 0.5 ? -1 : 1;
    const rad = (deg * Math.PI) / 180;
    state.ball.speed = CONST.BASE_SPEED;
    state.ball.vx = state.serveDir * state.ball.speed * Math.cos(rad);
    state.ball.vy = signY * state.ball.speed * Math.sin(rad);
    state.ball.spin = 0;
    state.ball.lastHitBy = state.serveDir > 0 ? "p1" : "p2";
    state.ball.sinceHitSec = 99;
    state.ball.synActive = false;
    state.ball.overclockForced = false;
    state.phase = "playing";
    state.resumePhase = null;
    if (state.ball.vx > 0 && state.config.mode === "1p") {
      planCpuIntercept(state);
    }
    return [{ type: "serve_launch", x: state.ball.x, y: state.ball.y, dir: state.serveDir }];
  }

  function pauseGame(state) {
    if (state.phase === "serve" || state.phase === "playing" || state.phase === "point_scored") {
      state.resumePhase = state.phase;
      state.phase = "paused";
      return [{ type: "paused" }];
    }
    return [];
  }

  function resumeGame(state) {
    if (state.phase === "paused" && state.resumePhase) {
      state.phase = state.resumePhase;
      state.resumePhase = null;
      return [{ type: "resumed" }];
    }
    return [];
  }

  function returnToTitle(state) {
    state.phase = "title";
    state.resumePhase = null;
    state.accumulator = 0;
    resetCenterForServe(state, 1);
    return [{ type: "returned_to_title" }];
  }

  function enforceBallVector(ball) {
    const mag = Math.hypot(ball.vx, ball.vy);
    if (mag < 1e-6) {
      ball.vx = ball.speed;
      ball.vy = 0;
      return;
    }
    let nx = ball.vx / mag;
    let ny = ball.vy / mag;
    if (Math.abs(nx) < CONST.MIN_VX_RATIO) {
      const sx = nx < 0 ? -1 : 1;
      const sy = ny < 0 ? -1 : 1;
      nx = sx * CONST.MIN_VX_RATIO;
      ny = sy * Math.sqrt(Math.max(0, 1 - nx * nx));
    }
    ball.vx = nx * ball.speed;
    ball.vy = ny * ball.speed;
  }

  function applySynFloodBoost(state, side, events, lateGrace = false) {
    const ball = state.ball;
    ball.speed = Math.min(CONST.MAX_SPEED, Math.max(ball.speed, targetSpeedForRally(state.rally)) + CONST.SYN_SPEED_BONUS);
    if (ball.speed > state.peakSpeed) state.peakSpeed = Math.round(ball.speed);
    ball.spin = clamp(ball.spin + Math.sign(ball.vy || 1) * 0.35, -1, 1);
    ball.synActive = true;
    enforceBallVector(ball);
    state.synCount[side] += 1;
    if (side === "p1" && state.config.mode === "1p") {
      planCpuIntercept(state);
    }
    events.push({
      type: "syn_flood",
      side,
      x: ball.x,
      y: ball.y,
      speed: Math.round(ball.speed),
      rally: state.rally,
      lateGrace,
    });
  }

  function triggerSurge(state, side) {
    if (state.config.mods !== "hack" || state.phase !== "playing") return [];
    const paddle = side === "p1" ? state.p1 : state.p2;
    if (!paddle || paddle.surgeCooldown > 0 || paddle.surgeWindow > 0) return [];

    const events = [];
    paddle.surgeCooldown = CONST.SURGE_COOLDOWN_SEC;

    // Post-contact grace window: boosts freshly struck packet if Space was tapped a split second late
    if (
      state.ball.lastHitBy === side &&
      state.ball.sinceHitSec <= CONST.SURGE_POST_GRACE_SEC &&
      !state.ball.synActive
    ) {
      applySynFloodBoost(state, side, events, true);
      return events;
    }

    paddle.surgeWindow = CONST.SURGE_WINDOW_SEC;
    events.push({ type: "surge_armed", side, x: paddle.x, y: paddle.y });
    return events;
  }

  function planCpuIntercept(state) {
    const preset = DIFFICULTIES[state.config.difficulty] || DIFFICULTIES.medium;
    const frontX = CONST.P2_X - CONST.PADDLE_W * 0.5 - CONST.BALL_R;
    const predicted = predictInterceptY(
      state.ball.x,
      state.ball.y,
      state.ball.vx,
      state.ball.vy,
      frontX,
      preset.predictBounces
    );
    const aimError = (nextRand(state) + nextRand(state) - 1) * preset.errorPx;
    const awayDir = state.p1.y < CONST.CENTER_Y ? 1 : -1;
    const tactical = awayDir * preset.tacticalBias * (state.p2.h * 0.42);

    state.ai.planActive = true;
    state.ai.reactionTimer = preset.reactionSec;
    state.ai.aimError = aimError;
    state.ai.tacticalBias = tactical;
    state.ai.targetY = clamp(predicted + aimError + tactical, minPaddleY(state.p2.h), maxPaddleY(state.p2.h));
    state.ai.willSurge = state.config.mods === "hack" && nextRand(state) < preset.synChance;
  }

  function updateCpuPaddle(state, dt, events) {
    const preset = DIFFICULTIES[state.config.difficulty] || DIFFICULTIES.medium;
    const speedMult = state.p2.lagTimer > 0 ? CONST.LAG_SPEED_FACTOR : 1.0;
    const prevY = state.p2.y;
    let targetY = CONST.CENTER_Y + state.ai.idleOffset;
    let maxSpeed = preset.maxSpeed * preset.idleSpeedFactor * speedMult;

    if (state.phase === "playing" && state.ball.vx > 0) {
      if (!state.ai.planActive) planCpuIntercept(state);
      if (state.ai.reactionTimer > 0) {
        state.ai.reactionTimer = Math.max(0, state.ai.reactionTimer - dt);
        targetY = state.ai.targetY;
        maxSpeed = preset.maxSpeed * 0.35 * speedMult;
      } else {
        targetY = state.ai.targetY;
        maxSpeed = preset.maxSpeed * speedMult;
      }

      // Skilled CPU timed SYN-FLOOD smash on Medium/Hard
      if (state.config.mods === "hack" && state.ai.willSurge && state.p2.surgeCooldown <= 0) {
        const frontX = CONST.P2_X - CONST.PADDLE_W * 0.5 - CONST.BALL_R;
        const tti = (frontX - state.ball.x) / Math.max(1, state.ball.vx);
        if (tti > 0 && tti <= 0.11 && Math.abs(state.p2.y - state.ball.y) <= state.p2.h * 0.55) {
          state.ai.willSurge = false;
          const sevs = triggerSurge(state, "p2");
          for (const ev of sevs) events.push(ev);
        }
      }
    } else {
      state.ai.planActive = false;
    }

    const diff = targetY - state.p2.y;
    if (Math.abs(diff) > preset.deadbandPx) {
      const stepY = clamp(diff, -maxSpeed * dt, maxSpeed * dt);
      state.p2.y = clamp(state.p2.y + stepY, minPaddleY(state.p2.h), maxPaddleY(state.p2.h));
    }
    state.p2.vy = (state.p2.y - prevY) / dt;
  }

  function movePlayerPaddle(paddle, axisY, pointerY, dt) {
    const speedMult = paddle.lagTimer > 0 ? CONST.LAG_SPEED_FACTOR : 1.0;
    const effSpeed = CONST.PADDLE_SPEED * speedMult;
    const lo = minPaddleY(paddle.h);
    const hi = maxPaddleY(paddle.h);
    const prevY = paddle.y;
    if (typeof pointerY === "number" && Number.isFinite(pointerY)) {
      const target = clamp(pointerY, lo, hi);
      const maxMove = effSpeed * 1.6 * dt;
      paddle.y = clamp(paddle.y + clamp(target - paddle.y, -maxMove, maxMove), lo, hi);
    } else if (axisY) {
      paddle.y = clamp(paddle.y + clamp(axisY, -1, 1) * effSpeed * dt, lo, hi);
    }
    paddle.vy = (paddle.y - prevY) / dt;
  }

  function circleIntersectsPaddle(ball, paddle) {
    const left = paddle.x - paddle.w * 0.5;
    const top = paddle.y - paddle.h * 0.5;
    const cx = clamp(ball.x, left, left + paddle.w);
    const cy = clamp(ball.y, top, top + paddle.h);
    const dx = ball.x - cx;
    const dy = ball.y - cy;
    return dx * dx + dy * dy <= ball.r * ball.r;
  }

  function spawnKernelNode(state, events) {
    let total = 0;
    for (const k of NODE_ORDER) total += KERNEL_NODES[k].weight;
    let roll = nextRand(state) * total;
    let picked = KERNEL_NODES.MTU;
    for (const k of NODE_ORDER) {
      roll -= KERNEL_NODES[k].weight;
      if (roll <= 0) {
        picked = KERNEL_NODES[k];
        break;
      }
    }

    let nx = CONST.CENTER_X;
    let ny = CONST.CENTER_Y;
    for (let attempt = 0; attempt < 8; attempt += 1) {
      const cx = CONST.NODE_X_MIN + nextRand(state) * (CONST.NODE_X_MAX - CONST.NODE_X_MIN);
      const cy = 96 + nextRand(state) * (484 - 96);
      const farBall = Math.hypot(cx - state.ball.x, cy - state.ball.y) >= 90;
      const farFw = !state.firewall || Math.abs(cx - CONST.CENTER_X) >= 44;
      nx = cx;
      ny = cy;
      if (farBall && farFw) break;
    }

    state.kernelNode = {
      id: state.nextEntityId++,
      code: picked.code,
      label: picked.label,
      role: picked.role,
      x: nx,
      y: ny,
      r: CONST.NODE_RADIUS,
      ttl: CONST.NODE_TTL_SEC,
      maxTtl: CONST.NODE_TTL_SEC,
    };
    events.push({
      type: "kernel_node_spawn",
      id: state.kernelNode.id,
      code: picked.code,
      label: picked.label,
      role: picked.role,
      x: nx,
      y: ny,
    });
  }

  function claimKernelNode(state, events) {
    const node = state.kernelNode;
    if (!node) return;
    const owner = state.ball.lastHitBy || (state.ball.vx >= 0 ? "p1" : "p2");
    const opponent = owner === "p1" ? "p2" : "p1";
    const ownerPaddle = owner === "p1" ? state.p1 : state.p2;
    const oppPaddle = opponent === "p1" ? state.p1 : state.p2;

    if (node.code === "MTU") {
      ownerPaddle.mtuTimer = CONST.MTU_DURATION_SEC;
      syncPaddleHeight(ownerPaddle);
    } else if (node.code === "FW") {
      state.firewall = {
        owner,
        x: CONST.CENTER_X,
        y: clamp(node.y, CONST.WALL_TOP + 64, CONST.WALL_BOTTOM - 64),
        w: CONST.FW_WIDTH,
        h: CONST.FW_HEIGHT,
        ttl: CONST.FW_DURATION_SEC,
        maxTtl: CONST.FW_DURATION_SEC,
        hitCooldown: 0,
      };
    } else if (node.code === "LAG") {
      oppPaddle.lagTimer = CONST.LAG_DURATION_SEC;
    } else if (node.code === "SYN") {
      state.ball.overclockForced = true;
      state.ball.synActive = true;
      state.ball.speed = Math.min(CONST.MAX_SPEED, Math.max(state.ball.speed + 140, targetSpeedForRally(12)));
      if (state.ball.speed > state.peakSpeed) state.peakSpeed = Math.round(state.ball.speed);
      state.ball.spin = clamp(state.ball.spin + Math.sign(state.ball.vy || 1) * 0.5, -1, 1);
      enforceBallVector(state.ball);
      ownerPaddle.surgeCooldown = 0;
    }

    state.kernelNode = null;
    state.nodeSpawnTimer = CONST.NODE_SPAWN_MIN_SEC + nextRand(state) * (CONST.NODE_SPAWN_MAX_SEC - CONST.NODE_SPAWN_MIN_SEC);
    state.nodesClaimed += 1;

    events.push({
      type: "kernel_node_claim",
      code: node.code,
      label: node.label,
      role: node.role,
      owner,
      opponent,
      x: node.x,
      y: node.y,
    });
  }

  function resolvePaddleHit(state, side, paddle, events) {
    const ball = state.ball;
    const dirOut = side === "p1" ? 1 : -1;
    ball.x =
      side === "p1"
        ? paddle.x + paddle.w * 0.5 + ball.r + 0.5
        : paddle.x - paddle.w * 0.5 - ball.r - 0.5;

    const offset = clamp((ball.y - paddle.y) / (paddle.h * 0.5), -1, 1);
    const shaped = Math.sign(offset) * Math.pow(Math.abs(offset), 1.15) * CONST.MAX_BOUNCE_ANGLE_RAD;
    const spinNorm = clamp(paddle.vy / CONST.PADDLE_SPEED, -1, 1);
    const angle = clamp(
      shaped + spinNorm * CONST.SPIN_ANGLE_RAD,
      -CONST.MAX_TOTAL_ANGLE_RAD,
      CONST.MAX_TOTAL_ANGLE_RAD
    );

    state.rally += 1;
    if (state.rally > state.longestRally) {
      state.longestRally = state.rally;
      if (state.longestRally > state.bestRally) {
        state.bestRally = state.longestRally;
        state.isNewBestRally = true;
      }
    }

    const isSynFlood = state.config.mods === "hack" && paddle.surgeWindow > 0;
    if (isSynFlood) paddle.surgeWindow = 0;

    const isSmash =
      isSynFlood || (Math.abs(offset) <= 0.18 && Math.abs(spinNorm) >= 0.4) || Math.abs(offset) >= 0.84;
    const bonus = isSynFlood ? CONST.SYN_SPEED_BONUS : isSmash ? CONST.SMASH_BONUS : 0;
    const nextSpeed = Math.min(CONST.MAX_SPEED, targetSpeedForRally(state.rally) + bonus);
    ball.speed = Math.max(ball.speed, nextSpeed);
    if (ball.speed > state.peakSpeed) state.peakSpeed = Math.round(ball.speed);

    ball.vx = dirOut * ball.speed * Math.cos(angle);
    ball.vy = ball.speed * Math.sin(angle);
    ball.spin = isSynFlood
      ? clamp(spinNorm * 0.95 + offset * 0.35 + (Math.abs(spinNorm) < 0.1 ? Math.sign(offset || 1) * 0.3 : 0), -1, 1)
      : clamp(spinNorm * 0.7 + offset * 0.15, -1, 1);
    ball.lastHitBy = side;
    ball.sinceHitSec = 0;
    ball.synActive = isSynFlood;
    enforceBallVector(ball);

    if (isSynFlood) state.synCount[side] += 1;

    if (side === "p1" && state.config.mode === "1p") {
      planCpuIntercept(state);
    } else if (side === "p2") {
      state.ai.planActive = false;
    }

    events.push({
      type: "paddle_hit",
      side,
      x: side === "p1" ? paddle.x + paddle.w * 0.5 : paddle.x - paddle.w * 0.5,
      y: ball.y,
      offset,
      rally: state.rally,
      heat: effectiveHeat(state),
      isSmash,
      isSynFlood,
      speed: Math.round(ball.speed),
      isSpinCut: Math.abs(offset) > 0.72 && state.rally >= 4,
    });
  }

  function stepFixed(state, input, dt, events) {
    // Tick paddle timers & modifiers
    for (const paddle of [state.p1, state.p2]) {
      if (paddle.surgeWindow > 0) paddle.surgeWindow = Math.max(0, paddle.surgeWindow - dt);
      if (paddle.surgeCooldown > 0) paddle.surgeCooldown = Math.max(0, paddle.surgeCooldown - dt);
      if (paddle.lagTimer > 0) paddle.lagTimer = Math.max(0, paddle.lagTimer - dt);
      if (paddle.mtuTimer > 0) {
        paddle.mtuTimer = Math.max(0, paddle.mtuTimer - dt);
        if (paddle.mtuTimer <= 0) syncPaddleHeight(paddle);
      }
    }

    const p1Axis = state.config.mode === "1p" ? input.p1AxisY || input.axisY || 0 : input.p1AxisY || 0;
    movePlayerPaddle(state.p1, p1Axis, input.pointerLeftY, dt);

    if (state.config.mode === "2p") {
      movePlayerPaddle(state.p2, input.p2AxisY || 0, input.pointerRightY, dt);
    } else {
      updateCpuPaddle(state, dt, events);
    }

    if (state.phase === "serve") {
      state.serveTimer -= dt;
      if (state.serveTimer <= 0) {
        const launchEvents = serveBall(state);
        for (const e of launchEvents) events.push(e);
      }
      return;
    }

    if (state.phase === "point_scored") {
      state.pointTimer -= dt;
      if (state.pointTimer <= 0) {
        if (Math.max(state.score.p1, state.score.p2) >= state.config.winScore) {
          state.winner = state.score.p1 >= state.config.winScore ? "p1" : "p2";
          state.phase = "match_over";
          events.push({
            type: "match_over",
            winner: state.winner,
            p1: state.score.p1,
            p2: state.score.p2,
            longestRally: state.longestRally,
            peakSpeed: state.peakSpeed,
          });
        } else {
          const nextDir = state.lastScorer === "p1" ? 1 : -1;
          resetCenterForServe(state, nextDir);
          state.phase = "serve";
          events.push({ type: "serve_ready", serveDir: state.serveDir });
        }
      }
      return;
    }

    if (state.phase !== "playing") return;

    state.ball.sinceHitSec += dt;

    // Optional surge inputs (HACK mode only)
    if (input.p1Surge) {
      const sevs = triggerSurge(state, "p1");
      for (const e of sevs) events.push(e);
    }
    if (input.p2Surge && state.config.mode === "2p") {
      const sevs = triggerSurge(state, "p2");
      for (const e of sevs) events.push(e);
    }

    // Kernel Node & Firewall timers (HACK mode only)
    if (state.config.mods === "hack") {
      if (state.firewall) {
        state.firewall.ttl -= dt;
        if (state.firewall.hitCooldown > 0) state.firewall.hitCooldown = Math.max(0, state.firewall.hitCooldown - dt);
        if (state.firewall.ttl <= 0) {
          events.push({ type: "firewall_expire", owner: state.firewall.owner });
          state.firewall = null;
        }
      }

      if (state.kernelNode) {
        state.kernelNode.ttl -= dt;
        if (state.kernelNode.ttl <= 0) {
          events.push({ type: "kernel_node_expire", id: state.kernelNode.id, x: state.kernelNode.x, y: state.kernelNode.y });
          state.kernelNode = null;
          state.nodeSpawnTimer = CONST.NODE_SPAWN_MIN_SEC + nextRand(state) * (CONST.NODE_SPAWN_MAX_SEC - CONST.NODE_SPAWN_MIN_SEC);
        }
      } else {
        state.nodeSpawnTimer -= dt;
        if (state.nodeSpawnTimer <= 0) {
          spawnKernelNode(state, events);
        }
      }
    }

    const ball = state.ball;
    const dist = ball.speed * dt;
    const substeps = Math.max(1, Math.ceil(dist / CONST.MAX_SUBSTEP_DIST));
    const subDt = dt / substeps;
    const curveMult = ball.synActive ? CONST.SYN_CURVE_MULT : 1.0;

    for (let s = 0; s < substeps; s += 1) {
      if (Math.abs(ball.spin) > 0.01) {
        ball.vy += ball.spin * CONST.SPIN_CURVE_ACCEL * curveMult * subDt;
        enforceBallVector(ball);
      }

      ball.x += ball.vx * subDt;
      ball.y += ball.vy * subDt;

      // Top & bottom rail reflections
      if (ball.y - ball.r < CONST.WALL_TOP) {
        ball.y = CONST.WALL_TOP + ball.r;
        ball.vy = Math.abs(ball.vy);
        ball.spin *= 0.78;
        enforceBallVector(ball);
        events.push({ type: "wall_hit", side: "top", x: ball.x, y: CONST.WALL_TOP, heat: effectiveHeat(state) });
      } else if (ball.y + ball.r > CONST.WALL_BOTTOM) {
        ball.y = CONST.WALL_BOTTOM - ball.r;
        ball.vy = -Math.abs(ball.vy);
        ball.spin *= 0.78;
        enforceBallVector(ball);
        events.push({ type: "wall_hit", side: "bottom", x: ball.x, y: CONST.WALL_BOTTOM, heat: effectiveHeat(state) });
      }

      // Mid-court Kernel Node pickup (HACK mode)
      if (state.kernelNode) {
        const nd = state.kernelNode;
        const rr = ball.r + nd.r;
        const dx = ball.x - nd.x;
        const dy = ball.y - nd.y;
        if (dx * dx + dy * dy <= rr * rr) {
          claimKernelNode(state, events);
        }
      }

      // Center-net Firewall Bumper (reflects opponent returns only!)
      if (state.firewall && state.firewall.hitCooldown <= 0) {
        const fw = state.firewall;
        const hitsOpponentShot = (fw.owner === "p1" && ball.vx < 0) || (fw.owner === "p2" && ball.vx > 0);
        if (hitsOpponentShot && circleIntersectsPaddle(ball, fw)) {
          const dirOut = fw.owner === "p1" ? 1 : -1;
          ball.x = dirOut > 0 ? fw.x + fw.w * 0.5 + ball.r + 0.5 : fw.x - fw.w * 0.5 - ball.r - 0.5;
          const baseAng = Math.atan2(ball.vy, Math.abs(ball.vx));
          const jitter = (nextRand(state) * 2 - 1) * ((24 * Math.PI) / 180);
          const outAng = clamp(baseAng + jitter, (-52 * Math.PI) / 180, (52 * Math.PI) / 180);
          ball.vx = dirOut * ball.speed * Math.cos(outAng);
          ball.vy = ball.speed * Math.sin(outAng);
          ball.lastHitBy = fw.owner;
          ball.synActive = false;
          fw.hitCooldown = CONST.FW_HIT_COOLDOWN_SEC;
          enforceBallVector(ball);
          if (dirOut > 0 && state.config.mode === "1p") planCpuIntercept(state);
          events.push({ type: "firewall_hit", owner: fw.owner, x: fw.x, y: ball.y });
        }
      }

      // Paddle reflections
      if (ball.vx < 0 && circleIntersectsPaddle(ball, state.p1)) {
        resolvePaddleHit(state, "p1", state.p1, events);
      } else if (ball.vx > 0 && circleIntersectsPaddle(ball, state.p2)) {
        resolvePaddleHit(state, "p2", state.p2, events);
      }

      // Goal lines
      if (ball.x + ball.r < CONST.GOAL_LEFT) {
        scoreGoal(state, "p2", CONST.GOAL_LEFT, ball.y, events);
        return;
      }
      if (ball.x - ball.r > CONST.GOAL_RIGHT) {
        scoreGoal(state, "p1", CONST.GOAL_RIGHT, ball.y, events);
        return;
      }
    }
  }

  function scoreGoal(state, scorer, goalX, goalY, events) {
    const isAce = state.rally <= 1;
    state.score[scorer] += 1;
    state.lastScorer = scorer;
    state.pointTimer = CONST.POINT_DELAY_SEC;
    state.phase = "point_scored";

    const maxScore = Math.max(state.score.p1, state.score.p2);
    const isMatchPointNow = maxScore === state.config.winScore - 1;
    let enteredMatchPoint = false;
    if (isMatchPointNow && !state.matchPointAnnounced) {
      state.matchPointAnnounced = true;
      enteredMatchPoint = true;
    }

    events.push({
      type: "point_scored",
      scorer,
      goalSide: scorer === "p1" ? "right" : "left",
      x: goalX,
      y: clamp(goalY, CONST.WALL_TOP + 20, CONST.WALL_BOTTOM - 20),
      p1: state.score.p1,
      p2: state.score.p2,
      rally: state.rally,
      isAce,
      enteredMatchPoint,
    });
  }

  function step(state, input = {}, rawDt = CONST.FIXED_DT) {
    const dt = clamp(Number(rawDt) || 0, 0, CONST.MAX_FRAME_DT);
    const events = [];
    if (state.phase !== "serve" && state.phase !== "playing" && state.phase !== "point_scored") {
      return events;
    }
    state.accumulator += dt;
    while (state.accumulator >= CONST.FIXED_DT) {
      state.accumulator -= CONST.FIXED_DT;
      stepFixed(state, input, CONST.FIXED_DT, events);
      if (state.phase !== "serve" && state.phase !== "playing" && state.phase !== "point_scored") {
        state.accumulator = 0;
        break;
      }
    }
    return events;
  }

  return Object.freeze({
    CONST,
    WIN_SCORES,
    MODS_MODES,
    DIFFICULTIES,
    KERNEL_NODES,
    createInitialState,
    setConfig,
    startMatch,
    serveBall,
    triggerSurge,
    pauseGame,
    resumeGame,
    returnToTitle,
    modeBadge,
    linkBadge,
    targetSpeedForRally,
    heatTier,
    effectiveHeat,
    predictInterceptY,
    step,
  });
});
