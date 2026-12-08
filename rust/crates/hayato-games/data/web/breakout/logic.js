/* Breakout — Pure Deterministic Simulation & Collision Engine
 *
 * Zero DOM or Phaser dependencies so every collision, bounce angle, combo
 * score, brick HP crack, anti-horizontal-trap, and stage loop transition is
 * tested headlessly under `node --test`.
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
    WALL_TOP: 22,
    DANGER_Y: 552,
    LOSS_Y: 566,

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
  });

  const BRICK_TYPES = Object.freeze({
    D: { kind: "D", name: "DATA", hp: 1, points: 50, crackPoints: 0, tier: 1, breakable: true, role: "ok" },
    P: { kind: "P", name: "PULSE", hp: 1, points: 100, crackPoints: 0, tier: 2, breakable: true, role: "accent" },
    F: { kind: "F", name: "FLUX", hp: 1, points: 150, crackPoints: 0, tier: 3, breakable: true, role: "accentAlt" },
    A: { kind: "A", name: "ARMOR", hp: 2, points: 250, crackPoints: 25, tier: 4, breakable: true, role: "warn" },
    R: { kind: "R", name: "REACTOR", hp: 3, points: 400, crackPoints: 35, tier: 5, breakable: true, role: "danger" },
    S: { kind: "S", name: "STEEL", hp: Infinity, points: 0, crackPoints: 0, tier: 0, breakable: false, role: "border" },
  });

  const STAGES = Object.freeze([
    {
      code: "01",
      name: "CLASSIC BARS",
      paddleTier: "md",
      rows: [
        ".AAAAAAAAAA.",
        ".FFFFFFFFFF.",
        "PPPPPPPPPPPP",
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
        "AA..FFFF..AA",
        ".FF..PP..FF.",
        "..PP.DD.PP..",
        "...DDDDDD...",
        "..P..FF..P..",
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
        ".AFFA..AFFA.",
        ".S..S..S..S.",
        ".PPPP..PPPP.",
        "DDDDD..DDDDD",
        "..FF....FF..",
      ],
    },
    {
      code: "04",
      name: "CYBER LATTICE",
      paddleTier: "sm",
      rows: [
        "F.A.R..R.A.F",
        ".P.F.AA.F.P.",
        "A.P.P..P.P.A",
        ".S.D.FF.D.S.",
        "D.P.A..A.P.D",
        ".F.D.PP.D.F.",
        "P.D.S..S.D.P",
        ".D..FFFF..D.",
      ],
    },
    {
      code: "05",
      name: "FORTRESS REACTOR",
      paddleTier: "sm",
      rows: [
        "..AAAAAAAA..",
        ".AFFFFFFFFA.",
        ".AFARRRRAFA.",
        ".AFARRRRAFA.",
        ".SS.AAAA.SS.",
        "PPPPFFFFPPPP",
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

  function paddleTierForStage(stageIndex, loop) {
    if (loop >= 2) return "sm";
    return STAGES[stageIndex % STAGES.length].paddleTier;
  }

  function baseSpeedForStage(stageIndex, loop) {
    return Math.min(560, 340 + stageIndex * 26 + (loop - 1) * 45);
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
        // Loop 2+ upgrades difficulty cleanly: Data -> Pulse, Loop 3+ Pulse -> Armor on top rows
        if (loop >= 2 && code === "D") code = "P";
        if (loop >= 3 && code === "P" && r <= 2) code = "A";

        const def = BRICK_TYPES[code];
        if (!def) continue;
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
          hp: def.hp,
          maxHp: def.hp,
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

  function dockBall(state) {
    state.ball.x = state.paddle.x;
    state.ball.y = state.paddle.y - CONST.PADDLE_H * 0.5 - CONST.BALL_R - 1;
    state.ball.vx = 0;
    state.ball.vy = 0;
    state.ball.speed = state.baseSpeed;
    state.aimBias = 0;
    state.stallBounces = 0;
  }

  function loadStage(state, stageIndex, loop) {
    state.stageIndex = stageIndex % STAGES.length;
    state.loop = loop;
    state.stageNumber = (loop - 1) * STAGES.length + state.stageIndex + 1;
    state.baseSpeed = baseSpeedForStage(state.stageIndex, state.loop);
    state.paddle.tier = paddleTierForStage(state.stageIndex, state.loop);
    state.paddle.w = PADDLE_WIDTHS[state.paddle.tier];
    state.paddle.x = (CONST.WALL_LEFT + CONST.WALL_RIGHT) * 0.5;
    state.paddle.y = CONST.PADDLE_Y;
    state.bricks = buildStageBricks(state.stageIndex, state.loop);
    state.remaining = countRemainingBreakable(state.bricks);
    state.combo = 0;
    state.accumulator = 0;
    dockBall(state);
  }

  function createInitialState(bestScore = 0) {
    const state = {
      phase: "title", // title | ready | playing | paused | stage_clear | game_over
      resumePhase: "ready",
      score: 0,
      best: Math.max(0, Math.floor(bestScore || 0)),
      isNewBest: false,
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
      paddle: {
        x: (CONST.WALL_LEFT + CONST.WALL_RIGHT) * 0.5,
        y: CONST.PADDLE_Y,
        w: PADDLE_WIDTHS.md,
        h: CONST.PADDLE_H,
        tier: "md",
      },
      ball: {
        x: (CONST.WALL_LEFT + CONST.WALL_RIGHT) * 0.5,
        y: CONST.PADDLE_Y - CONST.PADDLE_H * 0.5 - CONST.BALL_R - 1,
        vx: 0,
        vy: 0,
        r: CONST.BALL_R,
        speed: 340,
      },
      bricks: [],
      remaining: 0,
    };
    loadStage(state, 0, 1);
    return state;
  }

  function startNewGame(state) {
    state.score = 0;
    state.isNewBest = false;
    state.lives = CONST.START_LIVES;
    state.combo = 0;
    state.maxCombo = 0;
    state.stageBonus = 0;
    loadStage(state, 0, 1);
    state.phase = "ready";
    state.resumePhase = "ready";
    return [{ type: "new_game" }];
  }

  function launchAngleRad(aimBias) {
    // Default -14 deg right-of-vertical, steerable +/-26 deg with paddle nudge
    const deg = 14 + clamp(aimBias, -1, 1) * 26;
    return (clamp(deg, -34, 34) * Math.PI) / 180;
  }

  function launchBall(state, axisX = 0) {
    if (state.phase !== "ready") return [];
    const bias = Math.abs(axisX) > 0.05 ? axisX : state.aimBias;
    const theta = launchAngleRad(bias);
    state.ball.speed = state.baseSpeed;
    state.ball.vx = state.ball.speed * Math.sin(theta);
    state.ball.vy = -state.ball.speed * Math.cos(theta);
    state.phase = "playing";
    state.resumePhase = "playing";
    state.stallBounces = 0;
    return [{ type: "launch", x: state.ball.x, y: state.ball.y }];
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
    loadStage(state, nextIdx, nextLoop);
    state.phase = "ready";
    state.resumePhase = "ready";
    return [{ type: "stage_started", stageNumber: state.stageNumber, extraLife }];
  }

  function comboMultiplier(combo) {
    if (combo <= 0) return 1;
    return 1 + Math.min(4, Math.floor((combo - 1) / 3));
  }

  function addScore(state, delta) {
    state.score += delta;
    if (state.score > state.best) {
      state.best = state.score;
      state.isNewBest = true;
    }
  }

  function enforceBallSpeedAndAngle(ball) {
    let mag = Math.hypot(ball.vx, ball.vy);
    if (mag < 1e-6) {
      ball.vx = 0;
      ball.vy = -ball.speed;
      return;
    }
    let nx = ball.vx / mag;
    let ny = ball.vy / mag;
    // Anti-horizontal-trap invariant: |ny| >= sin(16 deg)
    if (Math.abs(ny) < CONST.MIN_VY_RATIO) {
      const signY = ny < 0 ? -1 : 1;
      const signX = nx < 0 ? -1 : 1;
      ny = signY * CONST.MIN_VY_RATIO;
      nx = signX * Math.sqrt(Math.max(0, 1 - ny * ny));
    }
    ball.vx = nx * ball.speed;
    ball.vy = ny * ball.speed;
  }

  function applyStallNudge(state) {
    if (state.stallBounces < CONST.STALL_LIMIT) return;
    state.stallBounces = 0;
    const angle = Math.atan2(state.ball.vy, state.ball.vx) + (state.ball.vx >= 0 ? -0.07 : 0.07);
    state.ball.vx = Math.cos(angle) * state.ball.speed;
    state.ball.vy = Math.sin(angle) * state.ball.speed;
    enforceBallSpeedAndAngle(state.ball);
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

  function stepFixed(state, input, dt, events) {
    const paddleDx = movePaddle(state, input, dt);

    if (state.phase === "ready") {
      if (Math.abs(input.axisX || 0) > 0.05) {
        state.aimBias = clamp(state.aimBias + input.axisX * dt * 2.4, -1, 1);
      } else if (Math.abs(paddleDx) > 0.2) {
        state.aimBias = clamp(state.aimBias + Math.sign(paddleDx) * dt * 1.5, -1, 1);
      }
      state.ball.x = state.paddle.x;
      state.ball.y = state.paddle.y - CONST.PADDLE_H * 0.5 - CONST.BALL_R - 1;
      return;
    }

    if (state.phase !== "playing") return;

    const ball = state.ball;
    const dist = ball.speed * dt;
    const substeps = Math.max(1, Math.ceil(dist / CONST.MAX_SUBSTEP_DIST));
    const subDt = dt / substeps;

    for (let s = 0; s < substeps; s += 1) {
      ball.x += ball.vx * subDt;
      ball.y += ball.vy * subDt;

      // 1. Arena wall reflections
      if (ball.x - ball.r < CONST.WALL_LEFT) {
        ball.x = CONST.WALL_LEFT + ball.r;
        ball.vx = Math.abs(ball.vx);
        state.stallBounces += 1;
        enforceBallSpeedAndAngle(ball);
        applyStallNudge(state);
        events.push({ type: "wall_hit", x: ball.x, y: ball.y });
      } else if (ball.x + ball.r > CONST.WALL_RIGHT) {
        ball.x = CONST.WALL_RIGHT - ball.r;
        ball.vx = -Math.abs(ball.vx);
        state.stallBounces += 1;
        enforceBallSpeedAndAngle(ball);
        applyStallNudge(state);
        events.push({ type: "wall_hit", x: ball.x, y: ball.y });
      }

      if (ball.y - ball.r < CONST.WALL_TOP) {
        ball.y = CONST.WALL_TOP + ball.r;
        ball.vy = Math.abs(ball.vy);
        state.stallBounces += 1;
        enforceBallSpeedAndAngle(ball);
        applyStallNudge(state);
        events.push({ type: "wall_hit", x: ball.x, y: ball.y });
      }

      // 2. Paddle deflection (only when descending)
      if (ball.vy > 0) {
        const px = state.paddle.x - state.paddle.w * 0.5;
        const py = state.paddle.y - state.paddle.h * 0.5;
        if (circleIntersectsRect(ball.x, ball.y, ball.r, px, py, state.paddle.w, state.paddle.h)) {
          const rawOffset = (ball.x - state.paddle.x) / (state.paddle.w * 0.5);
          const english = clamp(input.axisX || 0, -1, 1) * 0.08;
          const u = clamp(rawOffset + english, -1, 1);
          const theta = u * CONST.MAX_PADDLE_ANGLE_RAD;
          ball.vx = ball.speed * Math.sin(theta);
          ball.vy = -ball.speed * Math.cos(theta);
          ball.y = py - ball.r - 0.01;
          state.combo = 0;
          state.stallBounces = 0;
          enforceBallSpeedAndAngle(ball);
          events.push({ type: "paddle_hit", x: ball.x, y: py, offset: u });
        }
      }

      // 3. Deterministic closest-brick resolution (at most 1 brick per substep)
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

        if (!hitBrick.breakable) {
          state.stallBounces += 1;
          enforceBallSpeedAndAngle(ball);
          applyStallNudge(state);
          events.push({
            type: "steel_hit",
            brickId: hitBrick.id,
            x: hitBrick.x + hitBrick.w * 0.5,
            y: hitBrick.y + hitBrick.h * 0.5,
          });
        } else {
          state.stallBounces = 0;
          state.combo += 1;
          if (state.combo > state.maxCombo) state.maxCombo = state.combo;
          const mult = comboMultiplier(state.combo);
          ball.speed = Math.min(state.baseSpeed + 150, CONST.MAX_SPEED, ball.speed + 2.6);
          enforceBallSpeedAndAngle(ball);

          hitBrick.hp -= 1;
          const cx = hitBrick.x + hitBrick.w * 0.5;
          const cy = hitBrick.y + hitBrick.h * 0.5;

          if (hitBrick.hp <= 0) {
            hitBrick.alive = false;
            state.remaining -= 1;
            const gained = hitBrick.points * mult;
            addScore(state, gained);
            events.push({
              type: "brick_break",
              brickId: hitBrick.id,
              kind: hitBrick.kind,
              tier: hitBrick.tier,
              role: hitBrick.role,
              x: cx,
              y: cy,
              points: gained,
              combo: state.combo,
              mult,
            });
            if (state.remaining <= 0) {
              const bonus = 250 * state.stageNumber + state.lives * 50;
              state.stageBonus = bonus;
              addScore(state, bonus);
              state.phase = "stage_clear";
              state.resumePhase = "stage_clear";
              events.push({
                type: "stage_clear",
                stageNumber: state.stageNumber,
                bonus,
              });
              return;
            }
          } else {
            const gained = hitBrick.crackPoints * mult;
            addScore(state, gained);
            events.push({
              type: "brick_crack",
              brickId: hitBrick.id,
              kind: hitBrick.kind,
              hp: hitBrick.hp,
              role: hitBrick.role,
              x: cx,
              y: cy,
              points: gained,
              combo: state.combo,
              mult,
            });
          }
        }
      }

      // 4. Loss plane check
      if (ball.y - ball.r > CONST.LOSS_Y) {
        state.lives = Math.max(0, state.lives - 1);
        state.combo = 0;
        if (state.lives <= 0) {
          state.phase = "game_over";
          events.push({ type: "game_over", score: state.score, best: state.best });
        } else {
          state.phase = "ready";
          state.resumePhase = "ready";
          dockBall(state);
          events.push({ type: "life_lost", lives: state.lives });
        }
        return;
      }
    }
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
    STAGES,
    PADDLE_WIDTHS,
    createInitialState,
    startNewGame,
    launchBall,
    launchAngleRad,
    pauseGame,
    resumeGame,
    advanceStage,
    stageLabel,
    comboMultiplier,
    step,
  });
});
