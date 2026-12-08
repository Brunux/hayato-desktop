/* Freeway — Pure Deterministic 10-Lane Highway Simulation & Gap-Safe Spawner
 *
 * Zero DOM or Phaser dependencies so lane geometry, smooth vertical stride +
 * micro-nudge movement, forgiving inner hitbox, collision curb reset + grace,
 * near-miss detection, timer escalation, and the mathematical passable-gap
 * invariant are verified headlessly under `node --test`.
 */
((root, factory) => {
  const api = factory();
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else {
    root.FreewayLogic = api;
  }
})(typeof globalThis !== "undefined" ? globalThis : window, () => {
  "use strict";

  const CONST = Object.freeze({
    WIDTH: 960,
    HEIGHT: 580,
    CENTER_X: 480,
    CENTER_Y: 290,
    ROAD_LEFT: 24,
    ROAD_RIGHT: 936,

    // Exact symmetric 10-lane divided highway geometry around y=290
    GOAL_TOP: 24,
    GOAL_BOTTOM: 72,
    FINISH_Y: 56,
    PLAYER_MIN_Y: 48,
    MEDIAN_TOP: 272,
    MEDIAN_BOTTOM: 308,
    START_TOP: 508,
    START_BOTTOM: 556,
    PLAYER_START_Y: 532,
    PLAYER_MAX_Y: 538,

    LANE_HEIGHT: 40,
    WRAP_MIN_X: -180,
    WRAP_MAX_X: 1140,
    TRACK_SPAN: 1320,

    // Player movement & forgiving inner hitbox
    PLAYER_HIT_W: 18,
    PLAYER_HIT_H: 20,
    SPEED_UP: 215,
    SPEED_DOWN: 185,
    NUDGE_MIN_SEC: 0.055,
    STEP_STRIDE_PX: 22,

    // Timers & feedback windows
    GOAL_FREEZE_SEC: 0.18,
    HIT_STUN_SEC: 0.14,
    HIT_INVULN_SEC: 0.35,
    NEAR_MISS_MARGIN_X: 14,
    NEAR_MISS_COOLDOWN_SEC: 0.55,

    FIXED_DT: 1 / 120,
    MAX_FRAME_DT: 0.05,
    MAX_VEHICLE_SPEED: 460,
  });

  const DURATIONS = Object.freeze([60, 90, 120]);

  const TRAFFIC_TIERS = Object.freeze({
    normal: { id: "normal", label: "NORMAL", mult: 1.0 },
    rush: { id: "rush", label: "RUSH", mult: 1.24 },
  });

  const VEHICLE_SPECS = Object.freeze({
    racer: { kind: "racer", w: 64, h: 28, hitW: 56, hitH: 22, role: "danger" },
    coupe: { kind: "coupe", w: 76, h: 28, hitW: 68, hitH: 22, role: "accentAlt" },
    sedan: { kind: "sedan", w: 92, h: 28, hitW: 84, hitH: 22, role: "accent" },
    semi: { kind: "semi", w: 148, h: 30, hitW: 140, hitH: 24, role: "warn" },
  });

  // Lanes 0..4 are Westbound (top half, y=92..252); Lanes 5..9 are Eastbound (bottom half, y=328..488).
  // Inner lanes flanking the median (4 & 5) run Express Interceptors; mid-outer lanes carry Semis & Cruisers.
  const LANE_SPECS = Object.freeze([
    { index: 0, centerY: 92, dir: -1, kind: "coupe", baseSpeed: 145, startCount: 3, maxCount: 4 },
    { index: 1, centerY: 132, dir: -1, kind: "sedan", baseSpeed: 190, startCount: 3, maxCount: 4 },
    { index: 2, centerY: 172, dir: -1, kind: "semi", baseSpeed: 135, startCount: 2, maxCount: 3 },
    { index: 3, centerY: 212, dir: -1, kind: "sedan", baseSpeed: 240, startCount: 2, maxCount: 3 },
    { index: 4, centerY: 252, dir: -1, kind: "racer", baseSpeed: 305, startCount: 2, maxCount: 3 },
    { index: 5, centerY: 328, dir: 1, kind: "racer", baseSpeed: 295, startCount: 2, maxCount: 3 },
    { index: 6, centerY: 368, dir: 1, kind: "sedan", baseSpeed: 230, startCount: 2, maxCount: 3 },
    { index: 7, centerY: 408, dir: 1, kind: "semi", baseSpeed: 130, startCount: 2, maxCount: 3 },
    { index: 8, centerY: 448, dir: 1, kind: "sedan", baseSpeed: 180, startCount: 3, maxCount: 4 },
    { index: 9, centerY: 488, dir: 1, kind: "coupe", baseSpeed: 140, startCount: 3, maxCount: 4 },
  ]);

  const REINFORCEMENT_ORDER = Object.freeze([9, 0, 6, 3, 8, 1, 5, 4, 7, 2]);
  const REINFORCEMENT_THRESHOLDS = Object.freeze([0.12, 0.20, 0.28, 0.36, 0.44, 0.52, 0.60, 0.68, 0.76, 0.84]);

  function clamp(v, lo, hi) {
    return Math.max(lo, Math.min(hi, v));
  }

  function nextRand(state) {
    state.rngState = (state.rngState + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state.rngState ^ (state.rngState >>> 15), 1 | state.rngState);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  }

  /** Minimum bumper-to-bumper clear gap guaranteeing >= 0.41s crossing window. */
  function minGapForSpeed(speed) {
    return Math.max(125, Math.ceil(speed * 0.34 + 34));
  }

  function escalationScalar(elapsed, duration, crossings) {
    const timePart = duration > 0 ? clamp(elapsed / duration, 0, 1) : 0;
    const scorePart = clamp(crossings / 20, 0, 1);
    return clamp(timePart * 0.65 + scorePart * 0.35, 0, 1);
  }

  function laneSpeed(laneSpec, trafficId, escalation) {
    const tier = TRAFFIC_TIERS[trafficId] || TRAFFIC_TIERS.normal;
    return Math.min(CONST.MAX_VEHICLE_SPEED, laneSpec.baseSpeed * tier.mult * (1 + 0.45 * escalation));
  }

  function modeBadge(config) {
    const tier = TRAFFIC_TIERS[config.traffic] || TRAFFIC_TIERS.normal;
    return `${config.duration}s · ${tier.label}`;
  }

  function formatClock(sec) {
    const s = Math.max(0, sec);
    if (s <= 10) {
      return `${s.toFixed(1).padStart(4, "0")}s`;
    }
    const whole = Math.ceil(s);
    const mm = String(Math.floor(whole / 60)).padStart(2, "0");
    const ss = String(whole % 60).padStart(2, "0");
    return `${mm}:${ss}`;
  }

  function buildInitialLanes(state) {
    const lanes = [];
    let nextVehId = 1;
    for (const spec of LANE_SPECS) {
      const vSpec = VEHICLE_SPECS[spec.kind];
      const count = spec.startCount;
      const slot = CONST.TRACK_SPAN / count;
      const phaseOffset = nextRand(state) * slot;
      const vehicles = [];
      for (let i = 0; i < count; i += 1) {
        // Small jitter bounded well inside slot - vSpec.w - minGap so gaps stay generous
        const peakV = laneSpeed(spec, state.config.traffic, 1);
        const minPitch = vSpec.w + minGapForSpeed(peakV);
        const slack = Math.max(0, (slot - minPitch) * 0.32);
        const jitter = (nextRand(state) * 2 - 1) * slack;
        let x = CONST.WRAP_MIN_X + ((phaseOffset + i * slot + jitter) % CONST.TRACK_SPAN + CONST.TRACK_SPAN) % CONST.TRACK_SPAN;
        vehicles.push({
          id: nextVehId++,
          laneIndex: spec.index,
          kind: spec.kind,
          dir: spec.dir,
          x,
          y: spec.centerY,
          w: vSpec.w,
          h: vSpec.h,
          hitW: vSpec.hitW,
          hitH: vSpec.hitH,
          role: vSpec.role,
          nearMissed: false,
        });
      }
      lanes.push({
        spec,
        vehicles,
        queuedReinforcement: false,
      });
    }
    state.nextVehId = nextVehId;
    return lanes;
  }

  function circularBumperGap(aCenterX, aW, bCenterX, bW) {
    let dist = Math.abs(aCenterX - bCenterX);
    if (dist > CONST.TRACK_SPAN * 0.5) {
      dist = CONST.TRACK_SPAN - dist;
    }
    return dist - (aW + bW) * 0.5;
  }

  function canSpawnAtPortal(lane, portalX, trafficId) {
    const vSpec = VEHICLE_SPECS[lane.spec.kind];
    const peakSpeed = laneSpeed(lane.spec, trafficId, 1);
    const requiredGap = minGapForSpeed(peakSpeed);
    // Also verify total track still accommodates all vehicles with requiredGap
    const totalNeeded = (lane.vehicles.length + 1) * (vSpec.w + requiredGap);
    if (totalNeeded > CONST.TRACK_SPAN) return false;

    for (let i = 0; i < lane.vehicles.length; i += 1) {
      const other = lane.vehicles[i];
      if (circularBumperGap(portalX, vSpec.w, other.x, other.w) < requiredGap) {
        return false;
      }
    }
    return true;
  }

  function createInitialState(opts = {}) {
    const duration = DURATIONS.includes(opts.duration) ? opts.duration : 90;
    const traffic = TRAFFIC_TIERS[opts.traffic] ? opts.traffic : "normal";
    const seed = (opts.seed >>> 0) || 0x46525759;

    const state = {
      phase: "title", // title | playing | paused | round_over
      resumePhase: null,
      rngState: seed,
      nextVehId: 1,
      config: { duration, traffic },

      timeRemaining: duration,
      elapsed: 0,
      lastCountdownSec: 11,
      surgeAnnounced: 0, // 0=none, 1=rush hour, 2=traffic surge
      escalation: 0,
      reinforcementsUnlocked: 0,

      crossings: 0,
      best: Math.max(0, Math.floor(opts.best || 0)),
      isNewBest: false,
      streak: 0,
      bestStreak: 0,
      hits: 0,
      nearMisses: 0,
      accumulator: 0,

      player: {
        x: CONST.CENTER_X,
        y: CONST.PLAYER_START_Y,
        vy: 0,
        nudgeDir: 0,
        nudgeTimer: 0,
        strideDist: 0,
        strideFrame: 0,
        goalFreezeTimer: 0,
        stunTimer: 0,
        invulnTimer: 0,
        nearMissCooldown: 0,
      },
      lanes: [],
    };
    state.lanes = buildInitialLanes(state);
    return state;
  }

  function setConfig(state, partial = {}) {
    if (DURATIONS.includes(partial.duration)) {
      state.config.duration = partial.duration;
      if (state.phase === "title") {
        state.timeRemaining = partial.duration;
      }
    }
    if (partial.traffic && TRAFFIC_TIERS[partial.traffic]) {
      state.config.traffic = partial.traffic;
    }
    if (typeof partial.best === "number" && Number.isFinite(partial.best)) {
      state.best = Math.max(0, Math.floor(partial.best));
    }
    return state.config;
  }

  function resetPlayerToStart(state) {
    const p = state.player;
    p.x = CONST.CENTER_X;
    p.y = CONST.PLAYER_START_Y;
    p.vy = 0;
    p.nudgeDir = 0;
    p.nudgeTimer = 0;
    p.strideDist = 0;
    p.strideFrame = 0;
    for (const lane of state.lanes) {
      for (const v of lane.vehicles) {
        v.nearMissed = false;
      }
    }
  }

  function startRound(state) {
    state.timeRemaining = state.config.duration;
    state.elapsed = 0;
    state.lastCountdownSec = 11;
    state.surgeAnnounced = 0;
    state.escalation = 0;
    state.reinforcementsUnlocked = 0;
    state.crossings = 0;
    state.isNewBest = false;
    state.streak = 0;
    state.bestStreak = 0;
    state.hits = 0;
    state.nearMisses = 0;
    state.accumulator = 0;

    state.lanes = buildInitialLanes(state);
    resetPlayerToStart(state);
    state.player.goalFreezeTimer = 0;
    state.player.stunTimer = 0;
    state.player.invulnTimer = 0;
    state.player.nearMissCooldown = 0;

    state.phase = "playing";
    state.resumePhase = null;
    return [{ type: "round_start" }];
  }

  function pauseGame(state) {
    if (state.phase === "playing") {
      state.resumePhase = "playing";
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
    state.timeRemaining = state.config.duration;
    state.accumulator = 0;
    resetPlayerToStart(state);
    return [{ type: "returned_to_title" }];
  }

  function updateTraffic(state, dt, attractMode) {
    const esc = attractMode ? 0.15 : state.escalation;

    // Unlock queued density reinforcements as escalation climbs
    if (!attractMode) {
      while (
        state.reinforcementsUnlocked < REINFORCEMENT_THRESHOLDS.length &&
        esc >= REINFORCEMENT_THRESHOLDS[state.reinforcementsUnlocked]
      ) {
        const laneIdx = REINFORCEMENT_ORDER[state.reinforcementsUnlocked];
        const lane = state.lanes[laneIdx];
        if (lane && lane.vehicles.length < lane.spec.maxCount) {
          lane.queuedReinforcement = true;
        }
        state.reinforcementsUnlocked += 1;
      }
    }

    for (let l = 0; l < state.lanes.length; l += 1) {
      const lane = state.lanes[l];
      const speed = laneSpeed(lane.spec, state.config.traffic, esc) * (attractMode ? 0.65 : 1);

      for (let i = 0; i < lane.vehicles.length; i += 1) {
        const v = lane.vehicles[i];
        v.x += lane.spec.dir * speed * dt;
        if (lane.spec.dir > 0 && v.x > CONST.WRAP_MAX_X) {
          v.x -= CONST.TRACK_SPAN;
          v.nearMissed = false;
        } else if (lane.spec.dir < 0 && v.x < CONST.WRAP_MIN_X) {
          v.x += CONST.TRACK_SPAN;
          v.nearMissed = false;
        }
      }

      // Offscreen-only reinforcement entry when circular gap is mathematically safe
      if (!attractMode && lane.queuedReinforcement && lane.vehicles.length < lane.spec.maxCount) {
        const portalX = lane.spec.dir > 0 ? -120 : 1080;
        if (canSpawnAtPortal(lane, portalX, state.config.traffic)) {
          const vSpec = VEHICLE_SPECS[lane.spec.kind];
          lane.vehicles.push({
            id: state.nextVehId++,
            laneIndex: lane.spec.index,
            kind: lane.spec.kind,
            dir: lane.spec.dir,
            x: portalX,
            y: lane.spec.centerY,
            w: vSpec.w,
            h: vSpec.h,
            hitW: vSpec.hitW,
            hitH: vSpec.hitH,
            role: vSpec.role,
            nearMissed: false,
          });
          lane.queuedReinforcement = false;
        }
      }
    }
  }

  function stepFixed(state, input, dt, events) {
    if (state.phase === "title") {
      updateTraffic(state, dt, true);
      return;
    }
    if (state.phase !== "playing") return;

    // 1. Advance round clock & escalation
    state.elapsed += dt;
    state.timeRemaining = Math.max(0, state.timeRemaining - dt);
    state.escalation = escalationScalar(state.elapsed, state.config.duration, state.crossings);

    // Final 10-second urgent countdown ticks
    const ceilSec = Math.ceil(state.timeRemaining);
    if (ceilSec <= 10 && ceilSec >= 1 && ceilSec < state.lastCountdownSec) {
      state.lastCountdownSec = ceilSec;
      events.push({ type: "countdown_tick", secondsLeft: ceilSec });
    }

    // Rush-hour surge banners at 35% & 70% escalation
    if (state.surgeAnnounced < 1 && state.escalation >= 0.35) {
      state.surgeAnnounced = 1;
      events.push({ type: "traffic_surge", level: 1, label: "◆ RUSH HOUR ◆" });
    } else if (state.surgeAnnounced < 2 && state.escalation >= 0.72) {
      state.surgeAnnounced = 2;
      events.push({ type: "traffic_surge", level: 2, label: "◆ TRAFFIC SURGE! ◆" });
    }

    // 2. Move traffic smoothly across all 10 lanes
    updateTraffic(state, dt, false);

    // 3. Round expiry check
    if (state.timeRemaining <= 0) {
      state.phase = "round_over";
      events.push({
        type: "round_over",
        crossings: state.crossings,
        best: state.best,
        isNewBest: state.isNewBest,
      });
      return;
    }

    // 4. Player timers & smooth vertical stride + micro-nudge floor
    const p = state.player;
    if (p.invulnTimer > 0) p.invulnTimer = Math.max(0, p.invulnTimer - dt);
    if (p.nearMissCooldown > 0) p.nearMissCooldown = Math.max(0, p.nearMissCooldown - dt);

    if (p.goalFreezeTimer > 0) {
      p.goalFreezeTimer = Math.max(0, p.goalFreezeTimer - dt);
      if (p.goalFreezeTimer === 0) {
        resetPlayerToStart(state);
      }
      return;
    }

    if (p.stunTimer > 0) {
      p.stunTimer = Math.max(0, p.stunTimer - dt);
      p.vy = 0;
      return;
    }

    let moveDir = 0;
    const axisY = Number(input.axisY || 0);
    if (axisY < -0.15) {
      moveDir = -1;
    } else if (axisY > 0.15) {
      moveDir = 1;
    } else if (typeof input.pointerY === "number" && Number.isFinite(input.pointerY)) {
      const diff = input.pointerY - p.y;
      if (Math.abs(diff) > 10) moveDir = diff < 0 ? -1 : 1;
    }

    if (moveDir !== 0) {
      if (p.nudgeDir !== moveDir) {
        p.nudgeDir = moveDir;
        p.nudgeTimer = CONST.NUDGE_MIN_SEC;
      } else if (p.nudgeTimer > 0) {
        p.nudgeTimer = Math.max(0, p.nudgeTimer - dt);
      }
    } else if (p.nudgeTimer > 0) {
      p.nudgeTimer = Math.max(0, p.nudgeTimer - dt);
      moveDir = p.nudgeDir;
      if (p.nudgeTimer === 0) p.nudgeDir = 0;
    } else {
      p.nudgeDir = 0;
    }

    if (moveDir !== 0) {
      const spd = moveDir < 0 ? CONST.SPEED_UP : CONST.SPEED_DOWN;
      const prevY = p.y;
      p.y = clamp(p.y + moveDir * spd * dt, CONST.PLAYER_MIN_Y, CONST.PLAYER_MAX_Y);
      p.vy = (p.y - prevY) / dt;
      const moved = Math.abs(p.y - prevY);
      if (moved > 0.01) {
        p.strideDist += moved;
        if (p.strideDist >= CONST.STEP_STRIDE_PX) {
          p.strideDist -= CONST.STEP_STRIDE_PX;
          p.strideFrame = p.strideFrame === 0 ? 1 : 0;
          events.push({ type: "step", x: p.x, y: p.y, parity: p.strideFrame });
        }
      }
    } else {
      p.vy = 0;
    }

    // 5. North Finish Curb crossing check
    if (p.y <= CONST.FINISH_Y) {
      state.crossings += 1;
      state.streak += 1;
      if (state.streak > state.bestStreak) state.bestStreak = state.streak;
      if (state.crossings > state.best) {
        state.best = state.crossings;
        state.isNewBest = true;
      }
      p.y = CONST.PLAYER_MIN_Y;
      p.vy = 0;
      p.goalFreezeTimer = CONST.GOAL_FREEZE_SEC;
      events.push({
        type: "crossing",
        x: p.x,
        y: p.y,
        crossings: state.crossings,
        streak: state.streak,
      });
      return;
    }

    // 6. Forgiving inner AABB vehicle collision & near-miss graze detection
    const pHalfW = CONST.PLAYER_HIT_W * 0.5;
    const pHalfH = CONST.PLAYER_HIT_H * 0.5;

    for (let l = 0; l < state.lanes.length; l += 1) {
      const lane = state.lanes[l];
      if (Math.abs(p.y - lane.spec.centerY) > 26) continue;

      for (let i = 0; i < lane.vehicles.length; i += 1) {
        const v = lane.vehicles[i];
        const vHalfW = v.hitW * 0.5;
        const vHalfH = v.hitH * 0.5;
        const dx = Math.abs(p.x - v.x);
        const dy = Math.abs(p.y - v.y);

        if (dx < pHalfW + vHalfW && dy < pHalfH + vHalfH) {
          if (p.invulnTimer <= 0) {
            const hitX = p.x;
            const hitY = p.y;
            state.hits += 1;
            state.streak = 0;
            resetPlayerToStart(state);
            p.stunTimer = CONST.HIT_STUN_SEC;
            p.invulnTimer = CONST.HIT_INVULN_SEC;
            events.push({
              type: "collision",
              x: hitX,
              y: hitY,
              dir: v.dir,
              vehicleKind: v.kind,
            });
            return;
          }
        } else if (
          !v.nearMissed &&
          p.invulnTimer <= 0 &&
          p.nearMissCooldown <= 0 &&
          dy < pHalfH + vHalfH &&
          dx < pHalfW + vHalfW + CONST.NEAR_MISS_MARGIN_X
        ) {
          v.nearMissed = true;
          p.nearMissCooldown = CONST.NEAR_MISS_COOLDOWN_SEC;
          state.nearMisses += 1;
          events.push({
            type: "near_miss",
            x: p.x,
            y: p.y,
            dir: v.dir,
            vehicleKind: v.kind,
          });
        }
      }
    }
  }

  function step(state, input = {}, rawDt = CONST.FIXED_DT) {
    const dt = clamp(Number(rawDt) || 0, 0, CONST.MAX_FRAME_DT);
    const events = [];
    if (state.phase !== "title" && state.phase !== "playing") {
      return events;
    }
    state.accumulator += dt;
    while (state.accumulator >= CONST.FIXED_DT) {
      state.accumulator -= CONST.FIXED_DT;
      stepFixed(state, input, CONST.FIXED_DT, events);
      if (state.phase !== "title" && state.phase !== "playing") {
        state.accumulator = 0;
        break;
      }
    }
    return events;
  }

  return Object.freeze({
    CONST,
    DURATIONS,
    TRAFFIC_TIERS,
    VEHICLE_SPECS,
    LANE_SPECS,
    createInitialState,
    setConfig,
    startRound,
    pauseGame,
    resumeGame,
    returnToTitle,
    minGapForSpeed,
    escalationScalar,
    laneSpeed,
    modeBadge,
    formatClock,
    circularBumperGap,
    step,
  });
});
