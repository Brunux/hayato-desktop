/* Pong — Pure Deterministic Simulation, Spin Physics & 3-Tier CPU AI
 *
 * Zero DOM or Phaser dependencies so every collision, spin deflection,
 * Magnus curve, Rally Heat speed escalation, CPU intercept fold, scoring
 * transition, and Phase invariant is tested headlessly under `node --test`.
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
  });

  const WIN_SCORES = Object.freeze([5, 7, 11, 15]);

  const DIFFICULTIES = Object.freeze({
    easy: {
      id: "easy",
      label: "EASY",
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
      maxSpeed: 525,
      reactionSec: 0.045,
      errorPx: 7,
      predictBounces: 2,
      tacticalBias: 0.55,
      deadbandPx: 3,
      idleSpeedFactor: 0.68,
    },
  });

  function clamp(v, lo, hi) {
    return Math.max(lo, Math.min(hi, v));
  }

  function nextRand(state) {
    // Inline deterministic mulberry32 stored directly on state.rngState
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

  function minPaddleY() {
    return CONST.WALL_TOP + CONST.PADDLE_H * 0.5;
  }

  function maxPaddleY() {
    return CONST.WALL_BOTTOM - CONST.PADDLE_H * 0.5;
  }

  /**
   * Predict vertical intercept coordinate at `targetX` folding across up to
   * `maxBounces` top/bottom rail reflections (intentionally ignores Magnus spin
   * so skillful curve shots can beat even Hard CPU).
   */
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
      if (y < lo) {
        y = lo + (lo - y);
      } else if (y > hi) {
        y = hi - (y - hi);
      }
      bounces += 1;
    }
    // If more reflections remained beyond the CPU's horizon, clamp gently inside court
    if (y < lo || y > hi) {
      const mod = ((y - lo) % (span * 2) + span * 2) % (span * 2);
      const folded = mod <= span ? lo + mod : hi - (mod - span);
      // Blend halfway toward center when beyond CPU's bounce lookahead
      y = folded * 0.5 + CONST.CENTER_Y * 0.5;
    }
    return clamp(y, minPaddleY(), maxPaddleY());
  }

  function modeBadge(config) {
    if (config.mode === "2p") return "2P · LOCAL";
    const diff = DIFFICULTIES[config.difficulty] || DIFFICULTIES.medium;
    return `1P · ${diff.label}`;
  }

  function createInitialState(opts = {}) {
    const mode = opts.mode === "2p" ? "2p" : "1p";
    const difficulty = DIFFICULTIES[opts.difficulty] ? opts.difficulty : "medium";
    const winScore = WIN_SCORES.includes(opts.winScore) ? opts.winScore : 7;
    const seed = (opts.seed >>> 0) || 0x4859544f;

    return {
      phase: "title", // title | serve | playing | point_scored | paused | match_over
      resumePhase: null,
      rngState: seed,
      config: { mode, difficulty, winScore },

      score: { p1: 0, p2: 0 },
      winner: null, // "p1" | "p2" | null
      serveDir: 1, // +1 toward P2, -1 toward P1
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

      p1: { x: CONST.P1_X, y: CONST.CENTER_Y, vy: 0, w: CONST.PADDLE_W, h: CONST.PADDLE_H },
      p2: { x: CONST.P2_X, y: CONST.CENTER_Y, vy: 0, w: CONST.PADDLE_W, h: CONST.PADDLE_H },
      ball: {
        x: CONST.CENTER_X,
        y: CONST.CENTER_Y,
        vx: 0,
        vy: 0,
        r: CONST.BALL_R,
        speed: CONST.BASE_SPEED,
        spin: 0,
      },
      ai: {
        planActive: false,
        reactionTimer: 0,
        targetY: CONST.CENTER_Y,
        aimError: 0,
        tacticalBias: 0,
        idleOffset: 0,
      },
    };
  }

  function setConfig(state, partial = {}) {
    if (partial.mode === "1p" || partial.mode === "2p") {
      state.config.mode = partial.mode;
    }
    if (partial.difficulty && DIFFICULTIES[partial.difficulty]) {
      state.config.difficulty = partial.difficulty;
    }
    if (WIN_SCORES.includes(partial.winScore)) {
      state.config.winScore = partial.winScore;
    }
    return state.config;
  }

  function resetCenterForServe(state, dir) {
    state.serveDir = dir >= 0 ? 1 : -1;
    state.serveTimer = CONST.SERVE_DELAY_SEC;
    state.rally = 0;
    state.ball.x = CONST.CENTER_X;
    state.ball.y = CONST.CENTER_Y;
    state.ball.vx = 0;
    state.ball.vy = 0;
    state.ball.speed = CONST.BASE_SPEED;
    state.ball.spin = 0;
    state.ai.planActive = false;
    state.ai.reactionTimer = 0;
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
    const deg = 14 + nextRand(state) * 12; // [14..26] deg — never flat
    const signY = nextRand(state) < 0.5 ? -1 : 1;
    const rad = (deg * Math.PI) / 180;
    state.ball.speed = CONST.BASE_SPEED;
    state.ball.vx = state.serveDir * state.ball.speed * Math.cos(rad);
    state.ball.vy = signY * state.ball.speed * Math.sin(rad);
    state.ball.spin = 0;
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
    // Triangular distribution in [-errorPx, +errorPx] for human-like variance
    const aimError = (nextRand(state) + nextRand(state) - 1) * preset.errorPx;
    // Tactical offset: aim toward the court half opposite P1
    const awayDir = state.p1.y < CONST.CENTER_Y ? 1 : -1;
    const tactical = awayDir * preset.tacticalBias * (CONST.PADDLE_H * 0.42);

    state.ai.planActive = true;
    state.ai.reactionTimer = preset.reactionSec;
    state.ai.aimError = aimError;
    state.ai.tacticalBias = tactical;
    state.ai.targetY = clamp(predicted + aimError + tactical, minPaddleY(), maxPaddleY());
  }

  function updateCpuPaddle(state, dt) {
    const preset = DIFFICULTIES[state.config.difficulty] || DIFFICULTIES.medium;
    const prevY = state.p2.y;
    let targetY = CONST.CENTER_Y + state.ai.idleOffset;
    let maxSpeed = preset.maxSpeed * preset.idleSpeedFactor;

    if (state.phase === "playing" && state.ball.vx > 0) {
      if (!state.ai.planActive) {
        planCpuIntercept(state);
      }
      if (state.ai.reactionTimer > 0) {
        state.ai.reactionTimer = Math.max(0, state.ai.reactionTimer - dt);
        targetY = state.ai.targetY;
        maxSpeed = preset.maxSpeed * 0.35;
      } else {
        targetY = state.ai.targetY;
        maxSpeed = preset.maxSpeed;
      }
    } else {
      state.ai.planActive = false;
    }

    const diff = targetY - state.p2.y;
    if (Math.abs(diff) > preset.deadbandPx) {
      const stepY = clamp(diff, -maxSpeed * dt, maxSpeed * dt);
      state.p2.y = clamp(state.p2.y + stepY, minPaddleY(), maxPaddleY());
    }
    state.p2.vy = (state.p2.y - prevY) / dt;
  }

  function movePlayerPaddle(paddle, axisY, pointerY, dt) {
    const prevY = paddle.y;
    if (typeof pointerY === "number" && Number.isFinite(pointerY)) {
      const target = clamp(pointerY, minPaddleY(), maxPaddleY());
      const maxMove = CONST.PADDLE_SPEED * 1.6 * dt;
      paddle.y = clamp(paddle.y + clamp(target - paddle.y, -maxMove, maxMove), minPaddleY(), maxPaddleY());
    } else if (axisY) {
      paddle.y = clamp(
        paddle.y + clamp(axisY, -1, 1) * CONST.PADDLE_SPEED * dt,
        minPaddleY(),
        maxPaddleY()
      );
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

    const isSmash =
      (Math.abs(offset) <= 0.18 && Math.abs(spinNorm) >= 0.4) || Math.abs(offset) >= 0.84;
    const nextSpeed = Math.min(
      CONST.MAX_SPEED,
      targetSpeedForRally(state.rally) + (isSmash ? CONST.SMASH_BONUS : 0)
    );
    ball.speed = Math.max(ball.speed, nextSpeed);
    if (ball.speed > state.peakSpeed) {
      state.peakSpeed = Math.round(ball.speed);
    }

    ball.vx = dirOut * ball.speed * Math.cos(angle);
    ball.vy = ball.speed * Math.sin(angle);
    ball.spin = clamp(spinNorm * 0.7 + offset * 0.15, -1, 1);
    enforceBallVector(ball);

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
      heat: heatTier(state.rally),
      isSmash,
      isSpinCut: Math.abs(offset) > 0.72 && state.rally >= 4,
    });
  }

  function stepFixed(state, input, dt, events) {
    // Allow paddles to position cleanly during serve, playing, and point_scored
    const p1Axis =
      state.config.mode === "1p"
        ? input.p1AxisY || input.axisY || 0
        : input.p1AxisY || 0;
    movePlayerPaddle(state.p1, p1Axis, input.pointerLeftY, dt);

    if (state.config.mode === "2p") {
      movePlayerPaddle(state.p2, input.p2AxisY || 0, input.pointerRightY, dt);
    } else {
      updateCpuPaddle(state, dt);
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
          // Fair classic serve: serve toward the player who was just scored on
          const nextDir = state.lastScorer === "p1" ? 1 : -1;
          resetCenterForServe(state, nextDir);
          state.phase = "serve";
          events.push({ type: "serve_ready", serveDir: state.serveDir });
        }
      }
      return;
    }

    if (state.phase !== "playing") return;

    const ball = state.ball;
    const dist = ball.speed * dt;
    const substeps = Math.max(1, Math.ceil(dist / CONST.MAX_SUBSTEP_DIST));
    const subDt = dt / substeps;

    for (let s = 0; s < substeps; s += 1) {
      // Subtle Magnus curve from paddle spin
      if (Math.abs(ball.spin) > 0.01) {
        ball.vy += ball.spin * CONST.SPIN_CURVE_ACCEL * subDt;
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
        events.push({ type: "wall_hit", side: "top", x: ball.x, y: CONST.WALL_TOP, heat: heatTier(state.rally) });
      } else if (ball.y + ball.r > CONST.WALL_BOTTOM) {
        ball.y = CONST.WALL_BOTTOM - ball.r;
        ball.vy = -Math.abs(ball.vy);
        ball.spin *= 0.78;
        enforceBallVector(ball);
        events.push({
          type: "wall_hit",
          side: "bottom",
          x: ball.x,
          y: CONST.WALL_BOTTOM,
          heat: heatTier(state.rally),
        });
      }

      // Paddle reflections (approach-direction guarded)
      if (ball.vx < 0 && circleIntersectsPaddle(ball, state.p1)) {
        resolvePaddleHit(state, "p1", state.p1, events);
      } else if (ball.vx > 0 && circleIntersectsPaddle(ball, state.p2)) {
        resolvePaddleHit(state, "p2", state.p2, events);
      }

      // Goal line checks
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
    DIFFICULTIES,
    createInitialState,
    setConfig,
    startMatch,
    serveBall,
    pauseGame,
    resumeGame,
    returnToTitle,
    modeBadge,
    targetSpeedForRally,
    heatTier,
    predictInterceptY,
    step,
  });
});
