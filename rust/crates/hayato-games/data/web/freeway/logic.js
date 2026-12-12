/* Freeway — Pure Deterministic 10-Lane Kernel Bus Simulation & Gap-Safe Spawner
 *
 * Zero DOM or Phaser dependencies so 10-lane geometry, 4-way smooth stride +
 * lateral weave, `nice -20` phase dash with near-miss cooldown refund, bounded
 * tactical pickups ([KEY] & [SLP]), TIMED + SECTORS checkpoint continuation,
 * and the mathematical passable-gap invariant are verified under `node --test`.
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
    PLAYER_MIN_X: 58,
    PLAYER_MAX_X: 902,

    LANE_HEIGHT: 40,
    WRAP_MIN_X: -180,
    WRAP_MAX_X: 1140,
    TRACK_SPAN: 1320,

    // Player movement & forgiving inner hitbox
    PLAYER_HIT_W: 18,
    PLAYER_HIT_H: 20,
    SPEED_UP: 215,
    SPEED_DOWN: 185,
    SPEED_SIDE: 210,
    DIAGONAL_SCALE: 0.78,
    NUDGE_MIN_SEC: 0.055,
    STEP_STRIDE_PX: 22,

    // `nice -20` Phase Dash
    DASH_DURATION_SEC: 0.18,
    DASH_SPEED_MULT: 2.3,
    DASH_COOLDOWN_SEC: 2.2,
    DASH_NEAR_MISS_REFUND: 0.6,

    // Tactical Pickups ([KEY] & [SLP]) — strictly bounded
    MAX_PICKUPS: 2,
    PICKUP_SPAWN_MIN_SEC: 6.5,
    PICKUP_SPAWN_MAX_SEC: 10.5,
    PICKUP_TTL_SEC: 11.0,
    PICKUP_HIT_W: 44,
    PICKUP_HIT_H: 24,
    KEY_POINTS: 150,
    KEY_MAX_MULT: 4,
    KEY_MULT_DURATION_SEC: 14.0,
    SLP_DURATION_SEC: 6.0,
    SLP_SPEED_MULT: 0.68,

    // Sectors campaign checkpoints
    SECTOR_CROSSINGS: 3,
    SECTOR_LIVES: 3,
    MAX_SECTORS: 12,
    CROSSING_BASE_POINTS: 100,
    NEAR_MISS_POINTS: 50,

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

  const MODES = Object.freeze(["timed", "sectors"]);
  const DURATIONS = Object.freeze([60, 90, 120]);

  const TRAFFIC_TIERS = Object.freeze({
    normal: { id: "normal", label: "NORMAL", mult: 1.0 },
    rush: { id: "rush", label: "RUSH", mult: 1.24 },
  });

  const VEHICLE_SPECS = Object.freeze({
    racer: { kind: "racer", tag: "DMA", w: 64, h: 28, hitW: 56, hitH: 22, role: "danger" },
    coupe: { kind: "coupe", tag: "SSH", w: 76, h: 28, hitW: 68, hitH: 22, role: "accentAlt" },
    sedan: { kind: "sedan", tag: "TCP", w: 92, h: 28, hitW: 84, hitH: 22, role: "accent" },
    semi: { kind: "semi", tag: "ISO", w: 148, h: 30, hitW: 140, hitH: 24, role: "warn" },
  });

  // Lanes 0..4 are Westbound (top half, y=92..252); Lanes 5..9 are Eastbound (bottom half, y=328..488).
  const LANE_SPECS = Object.freeze([
    { index: 0, hex: "0x00", centerY: 92, dir: -1, kind: "coupe", baseSpeed: 145, startCount: 3, maxCount: 4 },
    { index: 1, hex: "0x01", centerY: 132, dir: -1, kind: "sedan", baseSpeed: 190, startCount: 3, maxCount: 4 },
    { index: 2, hex: "0x02", centerY: 172, dir: -1, kind: "semi", baseSpeed: 135, startCount: 2, maxCount: 3 },
    { index: 3, hex: "0x03", centerY: 212, dir: -1, kind: "sedan", baseSpeed: 240, startCount: 2, maxCount: 3 },
    { index: 4, hex: "0x04", centerY: 252, dir: -1, kind: "racer", baseSpeed: 305, startCount: 2, maxCount: 3 },
    { index: 5, hex: "0x05", centerY: 328, dir: 1, kind: "racer", baseSpeed: 295, startCount: 2, maxCount: 3 },
    { index: 6, hex: "0x06", centerY: 368, dir: 1, kind: "sedan", baseSpeed: 230, startCount: 2, maxCount: 3 },
    { index: 7, hex: "0x07", centerY: 408, dir: 1, kind: "semi", baseSpeed: 130, startCount: 2, maxCount: 3 },
    { index: 8, hex: "0x08", centerY: 448, dir: 1, kind: "sedan", baseSpeed: 180, startCount: 3, maxCount: 4 },
    { index: 9, hex: "0x09", centerY: 488, dir: 1, kind: "coupe", baseSpeed: 140, startCount: 3, maxCount: 4 },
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

  function sectorEscalation(sector, sectorCrossings) {
    const base = clamp((Math.max(1, sector) - 1) * 0.14, 0, 0.86);
    const intra = clamp((sectorCrossings || 0) * 0.045, 0, 0.14);
    return clamp(base + intra, 0, 1);
  }

  function laneSpeed(laneSpec, trafficId, escalation, slpActive = false) {
    const tier = TRAFFIC_TIERS[trafficId] || TRAFFIC_TIERS.normal;
    const raw = Math.min(CONST.MAX_VEHICLE_SPEED, laneSpec.baseSpeed * tier.mult * (1 + 0.45 * escalation));
    return slpActive ? raw * CONST.SLP_SPEED_MULT : raw;
  }

  function modeBadge(config, sector = null) {
    const tier = TRAFFIC_TIERS[config.traffic] || TRAFFIC_TIERS.normal;
    if (config.mode === "sectors") {
      const sec = Math.max(1, Math.floor(sector || config.startSector || 1));
      return `SEC-${String(sec).padStart(2, "0")} · ${tier.label}`;
    }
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

  function activeLaneIndex(y) {
    for (let i = 0; i < LANE_SPECS.length; i += 1) {
      if (Math.abs(y - LANE_SPECS[i].centerY) <= CONST.LANE_HEIGHT * 0.5) {
        return i;
      }
    }
    return -1;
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
        const peakV = laneSpeed(spec, state.config.traffic, 1, false);
        const minPitch = vSpec.w + minGapForSpeed(peakV);
        const slack = Math.max(0, (slot - minPitch) * 0.32);
        const jitter = (nextRand(state) * 2 - 1) * slack;
        const x =
          CONST.WRAP_MIN_X +
          (((phaseOffset + i * slot + jitter) % CONST.TRACK_SPAN) + CONST.TRACK_SPAN) % CONST.TRACK_SPAN;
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
    const peakSpeed = laneSpeed(lane.spec, trafficId, 1, false);
    const requiredGap = minGapForSpeed(peakSpeed);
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

  function scheduleNextPickupTimer(state) {
    return CONST.PICKUP_SPAWN_MIN_SEC + nextRand(state) * (CONST.PICKUP_SPAWN_MAX_SEC - CONST.PICKUP_SPAWN_MIN_SEC);
  }

  function createInitialState(opts = {}) {
    const mode = MODES.includes(opts.mode) ? opts.mode : "timed";
    const duration = DURATIONS.includes(opts.duration) ? opts.duration : 90;
    const traffic = TRAFFIC_TIERS[opts.traffic] ? opts.traffic : "normal";
    const unlockedSector = clamp(Math.floor(opts.unlockedSector || 1), 1, CONST.MAX_SECTORS);
    const startSector = clamp(Math.floor(opts.startSector || 1), 1, unlockedSector);
    const seed = (opts.seed >>> 0) || 0x46525759;

    const state = {
      phase: "title", // title | playing | paused | sector_clear | round_over
      resumePhase: null,
      rngState: seed,
      nextVehId: 1,
      nextPickupId: 1,
      config: { mode, duration, traffic, startSector },

      timeRemaining: duration,
      elapsed: 0,
      lastCountdownSec: 11,
      surgeAnnounced: 0,
      escalation: 0,
      reinforcementsUnlocked: 0,

      // Sectors campaign checkpoint state
      sector: startSector,
      unlockedSector,
      sectorCrossings: 0,
      lives: CONST.SECTOR_LIVES,
      sectorStartScore: 0,
      sectorStartCrossings: 0,

      // Score & telemetry
      score: 0,
      bestScore: Math.max(0, Math.floor(opts.bestScore || 0)),
      crossings: 0,
      best: Math.max(0, Math.floor(opts.best || 0)),
      isNewBest: false,
      streak: 0,
      bestStreak: 0,
      hits: 0,
      nearMisses: 0,
      dashesUsed: 0,
      pickupsCollected: 0,
      roundOverReason: null,
      accumulator: 0,

      // Active Hacker exploit states
      keyMult: 1,
      keyMultTimer: 0,
      slpTimer: 0,
      pickupSpawnTimer: 5.0,
      pickups: [],

      player: {
        x: CONST.CENTER_X,
        y: CONST.PLAYER_START_Y,
        vx: 0,
        vy: 0,
        nudgeDir: 0,
        nudgeTimer: 0,
        strideDist: 0,
        strideFrame: 0,
        goalFreezeTimer: 0,
        stunTimer: 0,
        invulnTimer: 0,
        nearMissCooldown: 0,
        dashTimer: 0,
        dashCooldown: 0,
        dashDirX: 0,
        dashDirY: -1,
      },
      lanes: [],
    };
    state.lanes = buildInitialLanes(state);
    return state;
  }

  function setConfig(state, partial = {}) {
    if (partial.mode && MODES.includes(partial.mode)) {
      state.config.mode = partial.mode;
    }
    if (DURATIONS.includes(partial.duration)) {
      state.config.duration = partial.duration;
      if (state.phase === "title") {
        state.timeRemaining = partial.duration;
      }
    }
    if (partial.traffic && TRAFFIC_TIERS[partial.traffic]) {
      state.config.traffic = partial.traffic;
    }
    if (typeof partial.unlockedSector === "number" && Number.isFinite(partial.unlockedSector)) {
      state.unlockedSector = clamp(Math.floor(partial.unlockedSector), 1, CONST.MAX_SECTORS);
      state.config.startSector = clamp(state.config.startSector, 1, state.unlockedSector);
    }
    if (typeof partial.startSector === "number" && Number.isFinite(partial.startSector)) {
      state.config.startSector = clamp(Math.floor(partial.startSector), 1, state.unlockedSector);
      if (state.phase === "title") {
        state.sector = state.config.startSector;
      }
    }
    if (typeof partial.best === "number" && Number.isFinite(partial.best)) {
      state.best = Math.max(0, Math.floor(partial.best));
    }
    if (typeof partial.bestScore === "number" && Number.isFinite(partial.bestScore)) {
      state.bestScore = Math.max(0, Math.floor(partial.bestScore));
    }
    return state.config;
  }

  function resetPlayerToStart(state) {
    const p = state.player;
    p.x = CONST.CENTER_X;
    p.y = CONST.PLAYER_START_Y;
    p.vx = 0;
    p.vy = 0;
    p.nudgeDir = 0;
    p.nudgeTimer = 0;
    p.strideDist = 0;
    p.strideFrame = 0;
    p.dashTimer = 0;
    p.dashDirX = 0;
    p.dashDirY = -1;
    for (const lane of state.lanes) {
      for (const v of lane.vehicles) {
        v.nearMissed = false;
      }
    }
  }

  function prepareSectorPlayfield(state, sectorNumber) {
    state.sector = clamp(Math.floor(sectorNumber), 1, CONST.MAX_SECTORS);
    state.sectorCrossings = 0;
    state.lives = CONST.SECTOR_LIVES;
    state.escalation = sectorEscalation(state.sector, 0);
    state.reinforcementsUnlocked = 0;
    state.surgeAnnounced = 0;
    state.keyMult = 1;
    state.keyMultTimer = 0;
    state.slpTimer = 0;
    state.pickups = [];
    state.pickupSpawnTimer = 4.5;
    state.roundOverReason = null;
    state.accumulator = 0;

    state.lanes = buildInitialLanes(state);
    resetPlayerToStart(state);
    state.player.goalFreezeTimer = 0;
    state.player.stunTimer = 0;
    state.player.invulnTimer = 0;
    state.player.nearMissCooldown = 0;
    state.player.dashCooldown = 0;
    state.phase = "playing";
    state.resumePhase = null;
  }

  function startRound(state, opts = {}) {
    state.timeRemaining = state.config.duration;
    state.elapsed = 0;
    state.lastCountdownSec = 11;
    state.surgeAnnounced = 0;
    state.escalation = 0;
    state.reinforcementsUnlocked = 0;
    state.score = 0;
    state.crossings = 0;
    state.isNewBest = false;
    state.streak = 0;
    state.bestStreak = 0;
    state.hits = 0;
    state.nearMisses = 0;
    state.dashesUsed = 0;
    state.pickupsCollected = 0;
    state.keyMult = 1;
    state.keyMultTimer = 0;
    state.slpTimer = 0;
    state.pickups = [];
    state.pickupSpawnTimer = 4.5;
    state.roundOverReason = null;
    state.accumulator = 0;

    if (state.config.mode === "sectors") {
      const startSec =
        typeof opts.sector === "number"
          ? clamp(Math.floor(opts.sector), 1, state.unlockedSector)
          : state.config.startSector;
      state.sectorStartScore = 0;
      state.sectorStartCrossings = 0;
      prepareSectorPlayfield(state, startSec);
      return [{ type: "round_start", mode: "sectors", sector: state.sector }];
    }

    state.sector = 1;
    state.sectorCrossings = 0;
    state.lives = CONST.SECTOR_LIVES;
    state.sectorStartScore = 0;
    state.sectorStartCrossings = 0;
    state.lanes = buildInitialLanes(state);
    resetPlayerToStart(state);
    state.player.goalFreezeTimer = 0;
    state.player.stunTimer = 0;
    state.player.invulnTimer = 0;
    state.player.nearMissCooldown = 0;
    state.player.dashCooldown = 0;

    state.phase = "playing";
    state.resumePhase = null;
    return [{ type: "round_start", mode: "timed" }];
  }

  function advanceSector(state) {
    if (state.config.mode !== "sectors") return [];
    const nextSec = clamp(state.sector + 1, 1, CONST.MAX_SECTORS);
    state.sectorStartScore = state.score;
    state.sectorStartCrossings = state.crossings;
    prepareSectorPlayfield(state, nextSec);
    return [{ type: "sector_start", sector: state.sector }];
  }

  function continueSector(state) {
    if (state.config.mode !== "sectors") return [];
    state.score = state.sectorStartScore;
    state.crossings = state.sectorStartCrossings;
    state.streak = 0;
    prepareSectorPlayfield(state, state.sector);
    return [{ type: "sector_continue", sector: state.sector, score: state.score }];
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
    state.slpTimer = 0;
    state.pickups = [];
    state.accumulator = 0;
    resetPlayerToStart(state);
    return [{ type: "returned_to_title" }];
  }

  function spawnPickup(state, events) {
    if (state.pickups.length >= CONST.MAX_PICKUPS) return false;
    const kind = nextRand(state) < 0.62 ? "key" : "slp";
    // Avoid duplicating two SLP pickups simultaneously
    const finalKind = kind === "slp" && state.pickups.some((pk) => pk.kind === "slp") ? "key" : kind;

    for (let attempt = 0; attempt < 8; attempt += 1) {
      const laneIdx = Math.floor(nextRand(state) * LANE_SPECS.length);
      const laneSpec = LANE_SPECS[laneIdx];
      const x = 130 + nextRand(state) * 700;
      const y = laneSpec.centerY;

      const tooCloseToPlayer = Math.hypot(x - state.player.x, y - state.player.y) < 96;
      const tooCloseToPickup = state.pickups.some((pk) => Math.hypot(x - pk.x, y - pk.y) < 120);
      if (tooCloseToPlayer || tooCloseToPickup) continue;

      const pickup = {
        id: state.nextPickupId++,
        kind: finalKind,
        laneIndex: laneIdx,
        x,
        y,
        ttl: CONST.PICKUP_TTL_SEC,
        maxTtl: CONST.PICKUP_TTL_SEC,
      };
      state.pickups.push(pickup);
      events.push({ type: "pickup_spawn", id: pickup.id, kind: pickup.kind, x, y, laneIndex: laneIdx });
      return true;
    }
    return false;
  }

  function updatePickups(state, dt, events) {
    // Tick active pickup TTLs
    for (let i = state.pickups.length - 1; i >= 0; i -= 1) {
      const pk = state.pickups[i];
      pk.ttl -= dt;
      if (pk.ttl <= 0) {
        state.pickups.splice(i, 1);
      }
    }

    // Spawn timer
    state.pickupSpawnTimer -= dt;
    if (state.pickupSpawnTimer <= 0) {
      spawnPickup(state, events);
      state.pickupSpawnTimer = scheduleNextPickupTimer(state);
    }

    // Tick active exploit buffs
    if (state.keyMultTimer > 0) {
      state.keyMultTimer = Math.max(0, state.keyMultTimer - dt);
      if (state.keyMultTimer === 0 && state.keyMult > 1) {
        state.keyMult = 1;
      }
    }
    if (state.slpTimer > 0) {
      const prev = state.slpTimer;
      state.slpTimer = Math.max(0, state.slpTimer - dt);
      if (prev > 0 && state.slpTimer === 0) {
        events.push({ type: "slp_end" });
      }
    }
  }

  function updateTraffic(state, dt, attractMode) {
    const esc = attractMode ? 0.15 : state.escalation;
    const slpActive = !attractMode && state.slpTimer > 0;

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
      const speed = laneSpeed(lane.spec, state.config.traffic, esc, slpActive) * (attractMode ? 0.65 : 1);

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

  function recordBest(state) {
    if (state.score > state.bestScore) {
      state.bestScore = state.score;
      if (state.config.mode === "sectors") {
        state.isNewBest = true;
      }
    }
    if (state.config.mode === "timed") {
      if (state.crossings > state.best) {
        state.best = state.crossings;
        state.isNewBest = true;
      }
    } else if (state.score > state.best) {
      state.best = state.score;
      state.isNewBest = true;
    }
  }

  function stepFixed(state, input, dt, events) {
    if (state.phase === "title") {
      updateTraffic(state, dt, true);
      return;
    }
    if (state.phase !== "playing") return;

    const isSectors = state.config.mode === "sectors";

    // 1. Advance round clock & escalation
    state.elapsed += dt;
    if (!isSectors) {
      state.timeRemaining = Math.max(0, state.timeRemaining - dt);
      state.escalation = escalationScalar(state.elapsed, state.config.duration, state.crossings);

      const ceilSec = Math.ceil(state.timeRemaining);
      if (ceilSec <= 10 && ceilSec >= 1 && ceilSec < state.lastCountdownSec) {
        state.lastCountdownSec = ceilSec;
        events.push({ type: "countdown_tick", secondsLeft: ceilSec });
      }

      if (state.surgeAnnounced < 1 && state.escalation >= 0.35) {
        state.surgeAnnounced = 1;
        events.push({ type: "traffic_surge", level: 1, label: "◆ BUS OVERCLOCK ◆" });
      } else if (state.surgeAnnounced < 2 && state.escalation >= 0.72) {
        state.surgeAnnounced = 2;
        events.push({ type: "traffic_surge", level: 2, label: "◆ IRQ FLOOD! ◆" });
      }
    } else {
      state.escalation = sectorEscalation(state.sector, state.sectorCrossings);
    }

    // 2. Move traffic smoothly across all 10 lanes & update tactical pickups
    updateTraffic(state, dt, false);
    updatePickups(state, dt, events);

    // 3. Timed round expiry check
    if (!isSectors && state.timeRemaining <= 0) {
      state.phase = "round_over";
      state.roundOverReason = "time_up";
      events.push({
        type: "round_over",
        reason: "time_up",
        crossings: state.crossings,
        score: state.score,
        best: state.best,
        isNewBest: state.isNewBest,
      });
      return;
    }

    // 4. Player timers, `nice -20` phase dash, & 4-way movement
    const p = state.player;
    if (p.invulnTimer > 0) p.invulnTimer = Math.max(0, p.invulnTimer - dt);
    if (p.nearMissCooldown > 0) p.nearMissCooldown = Math.max(0, p.nearMissCooldown - dt);
    if (p.dashCooldown > 0) p.dashCooldown = Math.max(0, p.dashCooldown - dt);

    if (p.goalFreezeTimer > 0) {
      p.goalFreezeTimer = Math.max(0, p.goalFreezeTimer - dt);
      if (p.goalFreezeTimer === 0) {
        resetPlayerToStart(state);
      }
      return;
    }

    if (p.stunTimer > 0) {
      p.stunTimer = Math.max(0, p.stunTimer - dt);
      p.vx = 0;
      p.vy = 0;
      return;
    }

    // Read directional axes
    let moveY = 0;
    let moveX = 0;
    const axisY = Number(input.axisY || 0);
    const axisX = Number(input.axisX || 0);
    if (axisY < -0.15) moveY = -1;
    else if (axisY > 0.15) moveY = 1;
    else if (typeof input.pointerY === "number" && Number.isFinite(input.pointerY)) {
      const diffY = input.pointerY - p.y;
      if (Math.abs(diffY) > 10) moveY = diffY < 0 ? -1 : 1;
    }

    if (axisX < -0.15) moveX = -1;
    else if (axisX > 0.15) moveX = 1;
    else if (typeof input.pointerX === "number" && Number.isFinite(input.pointerX)) {
      const diffX = input.pointerX - p.x;
      if (Math.abs(diffX) > 14) moveX = diffX < 0 ? -1 : 1;
    }

    // Trigger `nice -20` Phase Dash
    if (input.dash && p.dashTimer <= 0 && p.dashCooldown <= 0) {
      let dx = moveX;
      let dy = moveY;
      if (dx === 0 && dy === 0) {
        dy = -1;
      } else if (dx !== 0 && dy !== 0) {
        dx *= CONST.DIAGONAL_SCALE;
        dy *= CONST.DIAGONAL_SCALE;
      }
      p.dashDirX = dx;
      p.dashDirY = dy;
      p.dashTimer = CONST.DASH_DURATION_SEC;
      p.dashCooldown = CONST.DASH_COOLDOWN_SEC;
      state.dashesUsed += 1;
      events.push({ type: "phase_dash", x: p.x, y: p.y, dirX: dx, dirY: dy });
    }

    if (p.dashTimer > 0) {
      p.dashTimer = Math.max(0, p.dashTimer - dt);
      const prevX = p.x;
      const prevY = p.y;
      const spdY = p.dashDirY < 0 ? CONST.SPEED_UP : CONST.SPEED_DOWN;
      p.x = clamp(p.x + p.dashDirX * CONST.SPEED_SIDE * CONST.DASH_SPEED_MULT * dt, CONST.PLAYER_MIN_X, CONST.PLAYER_MAX_X);
      p.y = clamp(p.y + p.dashDirY * spdY * CONST.DASH_SPEED_MULT * dt, CONST.PLAYER_MIN_Y, CONST.PLAYER_MAX_Y);
      p.vx = (p.x - prevX) / dt;
      p.vy = (p.y - prevY) / dt;
    } else {
      // Vertical micro-nudge floor for crisp lane-tapping
      if (moveY !== 0) {
        if (p.nudgeDir !== moveY) {
          p.nudgeDir = moveY;
          p.nudgeTimer = CONST.NUDGE_MIN_SEC;
        } else if (p.nudgeTimer > 0) {
          p.nudgeTimer = Math.max(0, p.nudgeTimer - dt);
        }
      } else if (p.nudgeTimer > 0) {
        p.nudgeTimer = Math.max(0, p.nudgeTimer - dt);
        moveY = p.nudgeDir;
        if (p.nudgeTimer === 0) p.nudgeDir = 0;
      } else {
        p.nudgeDir = 0;
      }

      if (moveX !== 0 || moveY !== 0) {
        const diag = moveX !== 0 && moveY !== 0 ? CONST.DIAGONAL_SCALE : 1;
        const spdY = moveY < 0 ? CONST.SPEED_UP : CONST.SPEED_DOWN;
        const prevX = p.x;
        const prevY = p.y;
        p.x = clamp(p.x + moveX * CONST.SPEED_SIDE * diag * dt, CONST.PLAYER_MIN_X, CONST.PLAYER_MAX_X);
        p.y = clamp(p.y + moveY * spdY * diag * dt, CONST.PLAYER_MIN_Y, CONST.PLAYER_MAX_Y);
        p.vx = (p.x - prevX) / dt;
        p.vy = (p.y - prevY) / dt;
        const moved = Math.hypot(p.x - prevX, p.y - prevY);
        if (moved > 0.01) {
          p.strideDist += moved;
          if (p.strideDist >= CONST.STEP_STRIDE_PX) {
            p.strideDist -= CONST.STEP_STRIDE_PX;
            p.strideFrame = p.strideFrame === 0 ? 1 : 0;
            events.push({ type: "step", x: p.x, y: p.y, parity: p.strideFrame });
          }
        }
      } else {
        p.vx = 0;
        p.vy = 0;
      }
    }

    // 5. Pickup Collection check
    const pHalfW = CONST.PLAYER_HIT_W * 0.5;
    const pHalfH = CONST.PLAYER_HIT_H * 0.5;
    for (let i = state.pickups.length - 1; i >= 0; i -= 1) {
      const pk = state.pickups[i];
      if (
        Math.abs(p.x - pk.x) < pHalfW + CONST.PICKUP_HIT_W * 0.5 &&
        Math.abs(p.y - pk.y) < pHalfH + CONST.PICKUP_HIT_H * 0.5
      ) {
        state.pickups.splice(i, 1);
        state.pickupsCollected += 1;
        if (pk.kind === "key") {
          state.keyMult = Math.min(CONST.KEY_MAX_MULT, state.keyMult + 1);
          state.keyMultTimer = CONST.KEY_MULT_DURATION_SEC;
          const pts = CONST.KEY_POINTS * state.keyMult;
          state.score += pts;
          recordBest(state);
          events.push({ type: "pickup_collect", kind: "key", x: pk.x, y: pk.y, points: pts, mult: state.keyMult });
        } else {
          state.slpTimer = CONST.SLP_DURATION_SEC;
          const pts = 75 * state.keyMult;
          state.score += pts;
          recordBest(state);
          events.push({
            type: "pickup_collect",
            kind: "slp",
            x: pk.x,
            y: pk.y,
            points: pts,
            duration: CONST.SLP_DURATION_SEC,
          });
        }
      }
    }

    // 6. North Finish Curb crossing check
    if (p.y <= CONST.FINISH_Y) {
      state.crossings += 1;
      state.streak += 1;
      if (state.streak > state.bestStreak) state.bestStreak = state.streak;
      const crossPts = (CONST.CROSSING_BASE_POINTS + Math.min(5, state.streak - 1) * 25) * state.keyMult;
      state.score += crossPts;
      recordBest(state);
      p.y = CONST.PLAYER_MIN_Y;
      p.vx = 0;
      p.vy = 0;
      p.dashTimer = 0;

      events.push({
        type: "crossing",
        x: p.x,
        y: p.y,
        crossings: state.crossings,
        streak: state.streak,
        points: crossPts,
        mult: state.keyMult,
      });

      if (isSectors) {
        state.sectorCrossings += 1;
        if (state.sectorCrossings >= CONST.SECTOR_CROSSINGS) {
          const bonus = 300 * state.sector;
          state.score += bonus;
          state.unlockedSector = clamp(Math.max(state.unlockedSector, state.sector + 1), 1, CONST.MAX_SECTORS);
          recordBest(state);
          state.phase = "sector_clear";
          events.push({
            type: "sector_clear",
            sector: state.sector,
            unlockedSector: state.unlockedSector,
            bonus,
            score: state.score,
          });
          return;
        }
      }

      p.goalFreezeTimer = CONST.GOAL_FREEZE_SEC;
      return;
    }

    // 7. Forgiving inner AABB vehicle collision & near-miss graze detection
    const isPhasing = p.dashTimer > 0;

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
          if (isPhasing) {
            // Phase-ghosting straight through a bus awards near-miss + dash refund!
            if (!v.nearMissed) {
              v.nearMissed = true;
              state.nearMisses += 1;
              p.dashCooldown = Math.max(0, p.dashCooldown - CONST.DASH_NEAR_MISS_REFUND);
              const pts = CONST.NEAR_MISS_POINTS * state.keyMult;
              state.score += pts;
              recordBest(state);
              events.push({
                type: "near_miss",
                x: p.x,
                y: p.y,
                dir: v.dir,
                vehicleKind: v.kind,
                phased: true,
                points: pts,
              });
            }
          } else if (p.invulnTimer <= 0) {
            const hitX = p.x;
            const hitY = p.y;
            state.hits += 1;
            state.streak = 0;
            state.keyMult = 1;
            state.keyMultTimer = 0;
            resetPlayerToStart(state);
            p.stunTimer = CONST.HIT_STUN_SEC;
            p.invulnTimer = CONST.HIT_INVULN_SEC;

            if (isSectors) {
              state.lives = Math.max(0, state.lives - 1);
            }

            events.push({
              type: "collision",
              x: hitX,
              y: hitY,
              dir: v.dir,
              vehicleKind: v.kind,
              livesLeft: state.lives,
            });

            if (isSectors && state.lives <= 0) {
              state.phase = "round_over";
              state.roundOverReason = "out_of_lives";
              events.push({
                type: "round_over",
                reason: "out_of_lives",
                sector: state.sector,
                crossings: state.crossings,
                score: state.score,
                best: state.best,
                isNewBest: state.isNewBest,
              });
            }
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
          p.dashCooldown = Math.max(0, p.dashCooldown - CONST.DASH_NEAR_MISS_REFUND);
          state.nearMisses += 1;
          const pts = CONST.NEAR_MISS_POINTS * state.keyMult;
          state.score += pts;
          recordBest(state);
          events.push({
            type: "near_miss",
            x: p.x,
            y: p.y,
            dir: v.dir,
            vehicleKind: v.kind,
            phased: false,
            points: pts,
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
    let dashPending = Boolean(input.dash);
    state.accumulator += dt;
    while (state.accumulator >= CONST.FIXED_DT) {
      state.accumulator -= CONST.FIXED_DT;
      stepFixed(state, dashPending ? { ...input, dash: true } : { ...input, dash: false }, CONST.FIXED_DT, events);
      dashPending = false;
      if (state.phase !== "title" && state.phase !== "playing") {
        state.accumulator = 0;
        break;
      }
    }
    return events;
  }

  return Object.freeze({
    CONST,
    MODES,
    DURATIONS,
    TRAFFIC_TIERS,
    VEHICLE_SPECS,
    LANE_SPECS,
    createInitialState,
    setConfig,
    startRound,
    advanceSector,
    continueSector,
    pauseGame,
    resumeGame,
    returnToTitle,
    minGapForSpeed,
    escalationScalar,
    sectorEscalation,
    laneSpeed,
    modeBadge,
    formatClock,
    activeLaneIndex,
    circularBumperGap,
    step,
  });
});
