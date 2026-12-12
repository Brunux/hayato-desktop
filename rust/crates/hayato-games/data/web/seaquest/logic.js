/* Seaquest — Pure Deterministic Deep Kernel Sub-Shell Simulation (v2)
 *
 * Zero DOM or Phaser dependencies so 4-way submarine piloting, single + [TWIN]
 * dual-core torpedoes, tactical enemy-sub drops ([TWIN], [O2+], [SHD]), Active
 * Sonar Pulse (torpedo 0.5x slow + diver PID lock bonus), diver rescue & 6/6
 * surfacing wave escalation, Wave Checkpoint Continuation (`continueWave`),
 * O2 depletion failure, and entity caps are verified under `node --test`.
 */
((root, factory) => {
  const api = factory();
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else {
    root.SeaquestLogic = api;
  }
})(typeof globalThis !== "undefined" ? globalThis : window, () => {
  "use strict";

  const CONST = Object.freeze({
    WIDTH: 960,
    HEIGHT: 580,
    VIEW_LEFT: 24,
    VIEW_RIGHT: 936,
    CENTER_X: 480,

    SKY_TOP: 24,
    SURFACE_Y: 104,
    OCEAN_TOP: 104,
    OCEAN_BOTTOM: 484,
    BAY_TOP: 484,
    BAY_BOTTOM: 556,

    SUB_MIN_X: 56,
    SUB_MAX_X: 904,
    SUB_MIN_Y: 106,
    SUB_MAX_Y: 466,
    SUB_START_X: 480,
    SUB_START_Y: 152,
    SURFACE_TRIGGER_Y: 112,
    SURFACE_REARM_Y: 138,
    CUTTER_Y: 94,

    SUB_SPEED_X: 275,
    SUB_SPEED_Y: 225,
    SUB_HIT_HW: 17,
    SUB_HIT_HH: 7,
    SUB_RESCUE_HW: 28,
    SUB_RESCUE_HH: 15,

    TORPEDO_COOLDOWN: 0.2,
    PLAYER_TORPEDO_SPEED: 560,
    PLAYER_TORP_HW: 9,
    PLAYER_TORP_HH: 4,
    ENEMY_TORP_HW: 8,
    ENEMY_TORP_HH: 4,

    MAX_CARRIED_DIVERS: 6,
    MAX_LIVES: 5,
    EXTRA_LIFE_STEP: 10000,

    MAX_ENEMIES: 10,
    MAX_UNDERWATER: 9,
    MAX_DIVERS: 3,
    MAX_SINGLE_TORPEDOES: 3,
    MAX_PLAYER_TORPEDOES: 6,
    MAX_ENEMY_TORPEDOES: 4,

    // Tactical Exploit Drops from Sunk Enemy Subs
    MAX_DROPS: 2,
    DROP_CHANCE_SUB: 0.42,
    DROP_PITY_SUBS: 3,
    DROP_TTL: 9.0,
    DROP_DRIFT_SPEED: 18,
    DROP_HW: 14,
    DROP_HH: 10,

    TWIN_DURATION: 10.0,
    TWIN_BONUS_PTS: 100,
    TWIN_STAGGER_Y: 5,

    O2_DROP_REFILL: 30,
    O2_DROP_BONUS: 150,

    SHD_PICKUP_BONUS: 100,
    SHD_OVERCHARGE_BONUS: 400,
    SHD_BREAK_INVULN_SEC: 1.0,
    SHD_SHOCKWAVE_RADIUS: 130,

    // Active Sonar Pulse
    SONAR_COOLDOWN: 4.5,
    SONAR_SLOW_DURATION: 2.5,
    SONAR_SLOW_MULT: 0.5,
    SONAR_PING_DURATION: 4.0,
    SONAR_DIVER_BONUS: 50,

    // Wave Checkpoint Continuation
    MAX_START_WAVE: 12,
    INVULN_CONTINUE_SEC: 2.0,

    O2_MAX: 100,
    O2_LOW_THRESHOLD: 25,
    O2_CRITICAL_THRESHOLD: 12,
    RESPAWN_SEC: 1.25,
    INVULN_RESPAWN_SEC: 1.8,
    INVULN_SURFACE_SEC: 0.95,

    FIXED_DT: 1 / 120,
    MAX_FRAME_DT: 0.05,
  });

  const LANE_YS = Object.freeze([152, 247, 342, 437]);
  const LIVES_OPTIONS = Object.freeze([3, 1]);

  const MODES = Object.freeze({
    standard: {
      id: "standard",
      label: "STANDARD",
      shortLabel: "STD",
      speedMult: 1.0,
      o2BaseDrain: 3.3,
      o2WaveDrain: 0.22,
      o2MaxDrain: 5.2,
      spawnMult: 1.0,
      fireMult: 1.0,
      cutterMinWave: 2,
      baseUnderwaterCap: 4,
    },
    deep_sea: {
      id: "deep_sea",
      label: "DEEP SEA",
      shortLabel: "DEEP",
      speedMult: 1.18,
      o2BaseDrain: 4.0,
      o2WaveDrain: 0.26,
      o2MaxDrain: 6.0,
      spawnMult: 0.85,
      fireMult: 0.82,
      cutterMinWave: 1,
      baseUnderwaterCap: 5,
    },
  });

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

  function randRange(state, lo, hi) {
    return lo + nextRand(state) * (hi - lo);
  }

  function o2DrainRate(wave, modeId = "standard") {
    const m = MODES[modeId] || MODES.standard;
    const w = Math.max(1, Math.floor(wave || 1));
    return Math.min(m.o2MaxDrain, m.o2BaseDrain + (w - 1) * m.o2WaveDrain);
  }

  function underwaterCap(wave, modeId = "standard") {
    const m = MODES[modeId] || MODES.standard;
    const w = Math.max(1, Math.floor(wave || 1));
    return Math.min(CONST.MAX_UNDERWATER, m.baseUnderwaterCap + w);
  }

  function enemySpawnInterval(wave, modeId = "standard") {
    const m = MODES[modeId] || MODES.standard;
    const w = Math.max(1, Math.floor(wave || 1));
    return Math.max(0.68, (1.85 - (w - 1) * 0.14) * m.spawnMult);
  }

  function enemySubFireCooldown(wave, modeId = "standard") {
    const m = MODES[modeId] || MODES.standard;
    const w = Math.max(1, Math.floor(wave || 1));
    return Math.max(1.05, (2.6 - (w - 1) * 0.18) * m.fireMult);
  }

  function diverSpawnInterval(wave) {
    const w = Math.max(1, Math.floor(wave || 1));
    return Math.max(2.4, 3.6 - (w - 1) * 0.14);
  }

  function sharkPoints(wave) {
    return 20 + (Math.min(8, Math.max(1, wave)) - 1) * 10;
  }

  function enemySubPoints(wave) {
    return 30 + (Math.min(8, Math.max(1, wave)) - 1) * 10;
  }

  function modeBadge(config, wave = 1) {
    const m = MODES[config.mode] || MODES.standard;
    const w = String(Math.max(1, Math.floor(wave || 1))).padStart(2, "0");
    return config.startLives === 1 ? `${m.shortLabel} 1UP · W${w}` : `${m.shortLabel} · W${w}`;
  }

  function bestKey(config) {
    return `seaquest.${config.mode}.${config.startLives}`;
  }

  function boxesOverlap(ax, ay, ahw, ahh, bx, by, bhw, bhh) {
    return Math.abs(ax - bx) <= ahw + bhw && Math.abs(ay - by) <= ahh + bhh;
  }

  function createInitialState(opts = {}) {
    const mode = MODES[opts.mode] ? opts.mode : "standard";
    const startLives = LIVES_OPTIONS.includes(opts.startLives) ? opts.startLives : 3;
    const unlockedWave = clampInt(opts.unlockedWave || 1, 1, CONST.MAX_START_WAVE);
    const startWave = clampInt(opts.startWave || 1, 1, unlockedWave);
    const seed = (opts.seed >>> 0) || 0x53454151;

    const state = {
      phase: "title", // title | playing | surfacing | respawn | paused | game_over
      pausedFrom: null,
      rngState: seed,
      config: { mode, startLives, startWave },

      score: 0,
      waveStartScore: 0,
      bestScore: Math.max(0, Math.floor(opts.bestScore || 0)),
      isNewBest: false,
      lives: startLives,
      nextExtraLifeScore: CONST.EXTRA_LIFE_STEP,
      wave: startWave,
      unlockedWave,
      oxygen: CONST.O2_MAX,
      carriedDivers: 0,
      rescuedTotal: 0,
      hostilesSunk: 0,
      dropsCollected: 0,
      sonarUses: 0,
      subsSinceDrop: 0,
      lastDeathReason: "collision", // "collision" | "oxygen"

      // Active Hacker exploit timers
      twinTimer: 0,
      sonarCd: 0,
      sonarSlowTimer: 0,

      elapsedSec: 0,
      accumulator: 0,
      nextEntityId: 1,

      respawnTimer: 0,
      enemySpawnTimer: 0.9,
      diverSpawnTimer: 1.1,
      cutterSpawnTimer: 2.2,
      lowO2PingTimer: 0,
      cargoFullHintCd: 0,

      surface: {
        active: false,
        timer: 0,
        duration: 0,
        fullHaul: false,
        diversToBank: 0,
        diversBanked: 0,
        bankTickTimer: 0,
        o2AtSurface: 100,
      },

      player: {
        x: CONST.SUB_START_X,
        y: CONST.SUB_START_Y,
        vx: 0,
        vy: 0,
        facing: 1,
        moving: false,
        fireCd: 0,
        invulnTimer: 0,
        canSurface: true,
        shield: false,
      },

      enemies: [],
      divers: [],
      drops: [], // { id, kind: "twin"|"o2"|"shd", x, y, baseY, vx, hw, hh, ttl, age, phase }
      playerTorpedoes: [],
      enemyTorpedoes: [],
    };

    seedAttractOcean(state);
    return state;
  }

  function setConfig(state, partial = {}) {
    if (partial.mode && MODES[partial.mode]) {
      state.config.mode = partial.mode;
    }
    if (LIVES_OPTIONS.includes(partial.startLives)) {
      state.config.startLives = partial.startLives;
    }
    if (typeof partial.unlockedWave === "number" && Number.isFinite(partial.unlockedWave)) {
      state.unlockedWave = clampInt(partial.unlockedWave, 1, CONST.MAX_START_WAVE);
      state.config.startWave = clampInt(state.config.startWave, 1, state.unlockedWave);
    }
    if (typeof partial.startWave === "number" && Number.isFinite(partial.startWave)) {
      state.config.startWave = clampInt(partial.startWave, 1, state.unlockedWave);
      if (state.phase === "title") {
        state.wave = state.config.startWave;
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
    if (state.config.startLives > 1 && state.score >= state.nextExtraLifeScore) {
      while (state.score >= state.nextExtraLifeScore) {
        state.nextExtraLifeScore += CONST.EXTRA_LIFE_STEP;
        if (state.lives < CONST.MAX_LIVES) {
          state.lives += 1;
          if (events) events.push({ type: "extra_life", lives: state.lives });
        }
      }
    }
    return clean;
  }

  function countUnderwaterEnemies(state) {
    let n = 0;
    for (const e of state.enemies) {
      if (e.kind !== "cutter") n += 1;
    }
    return n;
  }

  function hasCutter(state) {
    for (const e of state.enemies) {
      if (e.kind === "cutter") return true;
    }
    return false;
  }

  function spawnUnderwaterEnemy(state, forcedKind = null) {
    const cap = underwaterCap(state.wave, state.config.mode);
    if (countUnderwaterEnemies(state) >= cap || state.enemies.length >= CONST.MAX_ENEMIES) {
      return null;
    }
    const m = MODES[state.config.mode] || MODES.standard;
    const sharkRatio = Math.max(0.45, 0.7 - (state.wave - 1) * 0.05);
    const kind = forcedKind || (nextRand(state) < sharkRatio ? "shark" : "sub");

    const dir = nextRand(state) < 0.5 ? 1 : -1;
    const spawnX = dir > 0 ? CONST.VIEW_LEFT - 24 : CONST.VIEW_RIGHT + 24;

    const candidates = LANE_YS.filter((ly) => {
      const sameBandAsPlayer = Math.abs(state.player.y - ly) < 42;
      const nearPlayerEdge = Math.abs(state.player.x - (dir > 0 ? CONST.VIEW_LEFT : CONST.VIEW_RIGHT)) < 220;
      if (sameBandAsPlayer && nearPlayerEdge) return false;
      for (const e of state.enemies) {
        if (e.kind !== "cutter" && Math.abs(e.baseY - ly) < 20 && Math.abs(e.x - spawnX) < 100) {
          return false;
        }
      }
      return true;
    });
    const pool = candidates.length > 0 ? candidates : LANE_YS;
    const laneY = pool[Math.floor(nextRand(state) * pool.length)];

    const speed =
      kind === "shark"
        ? Math.min(225, (110 + (state.wave - 1) * 14) * m.speedMult) * randRange(state, 0.94, 1.06)
        : Math.min(180, (88 + (state.wave - 1) * 11) * m.speedMult) * randRange(state, 0.95, 1.05);

    const enemy = {
      id: state.nextEntityId++,
      kind,
      x: spawnX,
      y: laneY,
      baseY: laneY,
      vx: dir * speed,
      dir,
      hw: kind === "shark" ? 15 : 18,
      hh: kind === "shark" ? 7 : 8,
      age: 0,
      phase: nextRand(state) * Math.PI * 2,
      weaveAmp: kind === "shark" && state.wave >= 3 ? Math.min(18, 10 + (state.wave - 3) * 2) : 0,
      fireCd: kind === "sub" ? randRange(state, 0.9, enemySubFireCooldown(state.wave, state.config.mode)) : 0,
      muzzleFlash: 0,
      telegraph: 0,
      taggedTimer: 0,
    };
    state.enemies.push(enemy);
    return enemy;
  }

  function spawnCutter(state, events) {
    const m = MODES[state.config.mode] || MODES.standard;
    if (state.wave < m.cutterMinWave || hasCutter(state) || state.enemies.length >= CONST.MAX_ENEMIES) {
      return null;
    }
    const dir = nextRand(state) < 0.5 ? 1 : -1;
    const spawnX = dir > 0 ? CONST.VIEW_LEFT - 28 : CONST.VIEW_RIGHT + 28;
    const speed = Math.min(230, (125 + Math.max(0, state.wave - 2) * 16) * m.speedMult);
    const cutter = {
      id: state.nextEntityId++,
      kind: "cutter",
      x: spawnX,
      y: CONST.CUTTER_Y,
      baseY: CONST.CUTTER_Y,
      vx: dir * speed,
      dir,
      hw: 23,
      hh: 9,
      age: 0,
      phase: 0,
      weaveAmp: 0,
      fireCd: 0,
      muzzleFlash: 0,
      telegraph: 0.6,
      taggedTimer: 0,
    };
    state.enemies.push(cutter);
    if (events) {
      events.push({
        type: "cutter_warn",
        dir,
        x: dir > 0 ? CONST.VIEW_LEFT + 22 : CONST.VIEW_RIGHT - 22,
        y: CONST.CUTTER_Y,
      });
    }
    return cutter;
  }

  function spawnDiver(state) {
    if (state.divers.length >= CONST.MAX_DIVERS) return null;
    const dir = nextRand(state) < 0.5 ? 1 : -1;
    const spawnX = dir > 0 ? CONST.VIEW_LEFT - 18 : CONST.VIEW_RIGHT + 18;
    const laneY = LANE_YS[Math.floor(nextRand(state) * LANE_YS.length)];
    const speed = randRange(state, 58, 78);
    const diver = {
      id: state.nextEntityId++,
      x: spawnX,
      y: laneY,
      baseY: laneY,
      vx: dir * speed,
      dir,
      hw: 12,
      hh: 8,
      age: 0,
      phase: nextRand(state) * Math.PI * 2,
      pingedTimer: 0,
    };
    state.divers.push(diver);
    return diver;
  }

  function chooseDropKind(state) {
    let wTwin = 40;
    let wO2 = 35;
    let wShd = 25;
    if (state.oxygen <= 38) {
      wO2 = 50;
      wTwin = 25;
      wShd = 25;
    } else if (state.player.shield) {
      wTwin = 50;
      wO2 = 35;
      wShd = 15;
    }
    const roll = nextRand(state) * (wTwin + wO2 + wShd);
    if (roll < wTwin) return "twin";
    if (roll < wTwin + wO2) return "o2";
    return "shd";
  }

  function spawnDrop(state, x, y, forcedKind = null, events = null) {
    if (state.drops.length >= CONST.MAX_DROPS) return null;
    const kind = forcedKind || chooseDropKind(state);
    const clampedX = clamp(x, CONST.VIEW_LEFT + 44, CONST.VIEW_RIGHT - 44);
    const clampedY = clamp(y, CONST.OCEAN_TOP + 28, CONST.OCEAN_BOTTOM - 28);
    const driftDir = clampedX < CONST.CENTER_X ? 1 : -1;
    const drop = {
      id: state.nextEntityId++,
      kind,
      x: clampedX,
      y: clampedY,
      baseY: clampedY,
      vx: driftDir * CONST.DROP_DRIFT_SPEED,
      hw: CONST.DROP_HW,
      hh: CONST.DROP_HH,
      ttl: CONST.DROP_TTL,
      age: 0,
      phase: nextRand(state) * Math.PI * 2,
    };
    state.drops.push(drop);
    if (events) {
      events.push({ type: "drop_spawn", id: drop.id, kind: drop.kind, x: drop.x, y: drop.y });
    }
    return drop;
  }

  function maybeSpawnSubDrop(state, x, y, events) {
    state.subsSinceDrop += 1;
    if (state.drops.length >= CONST.MAX_DROPS) return null;
    const shouldDrop = state.subsSinceDrop >= CONST.DROP_PITY_SUBS || nextRand(state) < CONST.DROP_CHANCE_SUB;
    if (!shouldDrop) return null;
    state.subsSinceDrop = 0;
    return spawnDrop(state, x, y, null, events);
  }

  function seedAttractOcean(state) {
    state.enemies = [];
    state.divers = [];
    state.drops = [];
    state.playerTorpedoes = [];
    state.enemyTorpedoes = [];
    state.twinTimer = 0;
    state.sonarCd = 0;
    state.sonarSlowTimer = 0;
    state.oxygen = 76;
    state.carriedDivers = 3;
    state.player.x = 300;
    state.player.y = LANE_YS[1];
    state.player.facing = 1;
    state.player.moving = false;
    state.player.shield = false;

    const s1 = spawnUnderwaterEnemy(state, "shark");
    if (s1) {
      s1.x = 640;
      s1.y = LANE_YS[1];
      s1.baseY = LANE_YS[1];
      s1.dir = -1;
      s1.vx = -115;
    }
    const s2 = spawnUnderwaterEnemy(state, "sub");
    if (s2) {
      s2.x = 740;
      s2.y = LANE_YS[2];
      s2.baseY = LANE_YS[2];
      s2.dir = -1;
      s2.vx = -92;
    }
    const d1 = spawnDiver(state);
    if (d1) {
      d1.x = 460;
      d1.y = LANE_YS[0];
      d1.baseY = LANE_YS[0];
    }
    const d2 = spawnDiver(state);
    if (d2) {
      d2.x = 260;
      d2.y = LANE_YS[3];
      d2.baseY = LANE_YS[3];
    }
  }

  function startRun(state, overrideWave = null) {
    const targetWave =
      overrideWave !== null && overrideWave !== undefined
        ? clampInt(overrideWave, 1, CONST.MAX_START_WAVE)
        : clampInt(state.config.startWave || 1, 1, Math.max(1, state.unlockedWave || 1));

    state.phase = "playing";
    state.pausedFrom = null;
    state.score = 0;
    state.waveStartScore = 0;
    state.isNewBest = false;
    state.lives = state.config.startLives;
    state.nextExtraLifeScore = CONST.EXTRA_LIFE_STEP;
    state.wave = targetWave;
    state.oxygen = CONST.O2_MAX;
    state.carriedDivers = 0;
    state.rescuedTotal = 0;
    state.hostilesSunk = 0;
    state.dropsCollected = 0;
    state.sonarUses = 0;
    state.subsSinceDrop = 0;
    state.lastDeathReason = "collision";
    state.twinTimer = 0;
    state.sonarCd = 0;
    state.sonarSlowTimer = 0;
    state.elapsedSec = 0;
    state.accumulator = 0;

    state.respawnTimer = 0;
    state.enemySpawnTimer = 0.75;
    state.diverSpawnTimer = 0.9;
    state.cutterSpawnTimer = 2.0;
    state.lowO2PingTimer = 0;
    state.cargoFullHintCd = 0;
    state.surface.active = false;

    state.player.x = CONST.SUB_START_X;
    state.player.y = CONST.SUB_START_Y;
    state.player.vx = 0;
    state.player.vy = 0;
    state.player.facing = 1;
    state.player.moving = false;
    state.player.fireCd = 0;
    state.player.invulnTimer = 1.1;
    state.player.canSurface = false;
    state.player.shield = false;

    state.enemies = [];
    state.divers = [];
    state.drops = [];
    state.playerTorpedoes = [];
    state.enemyTorpedoes = [];

    spawnDiver(state);
    spawnUnderwaterEnemy(state, "shark");
    return [{ type: "run_start", mode: state.config.mode, lives: state.lives, wave: state.wave }];
  }

  function continueWave(state) {
    state.phase = "playing";
    state.pausedFrom = null;
    state.score = state.waveStartScore;
    state.nextExtraLifeScore = (Math.floor(state.score / CONST.EXTRA_LIFE_STEP) + 1) * CONST.EXTRA_LIFE_STEP;
    state.lives = state.config.startLives;
    state.oxygen = CONST.O2_MAX;
    state.carriedDivers = 0;
    state.subsSinceDrop = 0;
    state.twinTimer = 0;
    state.sonarCd = 0;
    state.sonarSlowTimer = 0;
    state.respawnTimer = 0;
    state.enemySpawnTimer = 0.75;
    state.diverSpawnTimer = 0.9;
    state.cutterSpawnTimer = 2.2;
    state.lowO2PingTimer = 0;
    state.cargoFullHintCd = 0;
    state.surface.active = false;
    state.accumulator = 0;

    state.player.x = CONST.SUB_START_X;
    state.player.y = CONST.SUB_START_Y;
    state.player.vx = 0;
    state.player.vy = 0;
    state.player.facing = 1;
    state.player.moving = false;
    state.player.fireCd = 0;
    state.player.invulnTimer = CONST.INVULN_CONTINUE_SEC;
    state.player.canSurface = false;
    state.player.shield = false;

    state.enemies = [];
    state.divers = [];
    state.drops = [];
    state.playerTorpedoes = [];
    state.enemyTorpedoes = [];

    spawnDiver(state);
    spawnUnderwaterEnemy(state, "shark");
    return [{ type: "wave_continued", wave: state.wave, score: state.score, lives: state.lives }];
  }

  function pauseGame(state) {
    if (state.phase === "playing" || state.phase === "surfacing" || state.phase === "respawn") {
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
    seedAttractOcean(state);
    return [{ type: "returned_to_title" }];
  }

  function firePlayerTorpedo(state, events) {
    if (state.phase !== "playing") return false;
    if (state.player.fireCd > 0) return false;

    const p = state.player;
    const isTwin = state.twinTimer > 0;
    const cap = isTwin ? CONST.MAX_PLAYER_TORPEDOES : CONST.MAX_SINGLE_TORPEDOES;
    if (state.playerTorpedoes.length >= cap) return false;

    if (isTwin) {
      const slots = Math.min(2, CONST.MAX_PLAYER_TORPEDOES - state.playerTorpedoes.length);
      const offsets = [
        { dx: 24, dy: -CONST.TWIN_STAGGER_Y },
        { dx: 21, dy: CONST.TWIN_STAGGER_Y },
      ];
      for (let k = 0; k < slots; k += 1) {
        const tx = p.x + p.facing * offsets[k].dx;
        const ty = clamp(p.y + offsets[k].dy, CONST.OCEAN_TOP + 6, CONST.OCEAN_BOTTOM - 6);
        state.playerTorpedoes.push({
          id: state.nextEntityId++,
          x: tx,
          y: ty,
          vx: p.facing * CONST.PLAYER_TORPEDO_SPEED,
          dir: p.facing,
          hw: CONST.PLAYER_TORP_HW,
          hh: CONST.PLAYER_TORP_HH,
          twin: true,
        });
      }
      p.fireCd = CONST.TORPEDO_COOLDOWN;
      if (events) events.push({ type: "torpedo_fired", x: p.x + p.facing * 24, y: p.y, dir: p.facing, twin: true });
      return true;
    }

    const tx = p.x + p.facing * 24;
    const ty = p.y + 1;
    state.playerTorpedoes.push({
      id: state.nextEntityId++,
      x: tx,
      y: ty,
      vx: p.facing * CONST.PLAYER_TORPEDO_SPEED,
      dir: p.facing,
      hw: CONST.PLAYER_TORP_HW,
      hh: CONST.PLAYER_TORP_HH,
      twin: false,
    });
    p.fireCd = CONST.TORPEDO_COOLDOWN;
    if (events) events.push({ type: "torpedo_fired", x: tx, y: ty, dir: p.facing, twin: false });
    return true;
  }

  function triggerSonar(state, events) {
    if (state.phase !== "playing") return false;
    if (state.sonarCd > 0) return false;

    state.sonarCd = CONST.SONAR_COOLDOWN;
    state.sonarSlowTimer = CONST.SONAR_SLOW_DURATION;
    state.sonarUses += 1;

    let diversPinged = 0;
    for (const d of state.divers) {
      d.pingedTimer = CONST.SONAR_PING_DURATION;
      diversPinged += 1;
    }
    let hostilesTagged = 0;
    for (const e of state.enemies) {
      e.taggedTimer = CONST.SONAR_SLOW_DURATION;
      hostilesTagged += 1;
    }
    const torpsSlowed = state.enemyTorpedoes.length;

    if (events) {
      events.push({
        type: "sonar_pulse",
        x: state.player.x,
        y: state.player.y,
        radius: 320,
        diversPinged,
        hostilesTagged,
        torpsSlowed,
      });
    }
    return true;
  }

  function absorbShieldHit(state, events, fromCutter = false) {
    const p = state.player;
    p.shield = false;
    p.invulnTimer = CONST.SHD_BREAK_INVULN_SEC;
    if (fromCutter) {
      p.y = Math.max(p.y, CONST.SURFACE_REARM_Y);
    }

    let clearedTorps = 0;
    for (let i = state.enemyTorpedoes.length - 1; i >= 0; i -= 1) {
      const et = state.enemyTorpedoes[i];
      if (Math.hypot(et.x - p.x, et.y - p.y) <= CONST.SHD_SHOCKWAVE_RADIUS) {
        state.enemyTorpedoes.splice(i, 1);
        clearedTorps += 1;
      }
    }

    if (events) {
      events.push({
        type: "shield_break",
        x: p.x,
        y: p.y,
        radius: CONST.SHD_SHOCKWAVE_RADIUS,
        clearedTorps,
      });
    }
  }

  function beginSurfacing(state, events) {
    const fullHaul = state.carriedDivers >= CONST.MAX_CARRIED_DIVERS;
    const count = state.carriedDivers;
    const duration = fullHaul ? 1.45 : count > 0 ? 0.45 + count * 0.14 : 0.6;

    state.phase = "surfacing";
    state.player.y = CONST.SUB_MIN_Y;
    state.player.vx = 0;
    state.player.vy = 0;
    state.player.moving = false;
    state.surface = {
      active: true,
      timer: 0,
      duration,
      fullHaul,
      diversToBank: count,
      diversBanked: 0,
      bankTickTimer: 0.12,
      o2AtSurface: state.oxygen,
    };
    events.push({
      type: "surface_start",
      carried: count,
      fullHaul,
      x: state.player.x,
      y: state.player.y,
    });
  }

  function triggerLifeLost(state, reason, events) {
    state.lives -= 1;
    state.lastDeathReason = reason;
    state.carriedDivers = Math.max(0, state.carriedDivers - 1);
    state.player.shield = false;
    state.twinTimer = 0;
    state.playerTorpedoes = [];
    state.enemyTorpedoes = [];

    if (state.lives <= 0) {
      state.lives = 0;
      state.phase = "game_over";
      events.push({
        type: "life_lost",
        reason,
        x: state.player.x,
        y: state.player.y,
        livesLeft: 0,
        fatal: true,
      });
      events.push({
        type: "game_over",
        reason,
        score: state.score,
        bestScore: state.bestScore,
        wave: state.wave,
        waveStartScore: state.waveStartScore,
        rescuedTotal: state.rescuedTotal,
        hostilesSunk: state.hostilesSunk,
        isNewBest: state.isNewBest,
      });
      return;
    }

    state.phase = "respawn";
    state.respawnTimer = CONST.RESPAWN_SEC;
    events.push({
      type: "life_lost",
      reason,
      x: state.player.x,
      y: state.player.y,
      livesLeft: state.lives,
      fatal: false,
    });
  }

  function stepSurfacing(state, dt, events) {
    const sf = state.surface;
    sf.timer += dt;

    const t = clamp(sf.timer / Math.max(0.01, sf.duration), 0, 1);
    state.oxygen = sf.o2AtSurface + (CONST.O2_MAX - sf.o2AtSurface) * t;

    if (sf.diversBanked < sf.diversToBank) {
      sf.bankTickTimer -= dt;
      if (sf.bankTickTimer <= 0) {
        sf.bankTickTimer = 0.13;
        sf.diversBanked += 1;
        state.carriedDivers = Math.max(0, state.carriedDivers - 1);
        state.rescuedTotal += 1;
        const unit = (sf.fullHaul ? 100 : 50) * Math.min(10, state.wave);
        const pts = addScore(state, unit, events);
        events.push({
          type: "diver_banked",
          index: sf.diversBanked,
          total: sf.diversToBank,
          points: pts,
          fullHaul: sf.fullHaul,
          x: state.player.x,
          y: state.player.y,
        });
      }
    }

    if (sf.timer >= sf.duration) {
      while (sf.diversBanked < sf.diversToBank) {
        sf.diversBanked += 1;
        state.carriedDivers = Math.max(0, state.carriedDivers - 1);
        state.rescuedTotal += 1;
        const unit = (sf.fullHaul ? 100 : 50) * Math.min(10, state.wave);
        addScore(state, unit, events);
      }

      state.oxygen = CONST.O2_MAX;
      state.surface.active = false;
      state.player.canSurface = false;

      if (sf.fullHaul) {
        const o2Bonus = addScore(state, Math.round(sf.o2AtSurface) * 5 * Math.min(5, state.wave), events);
        state.wave += 1;
        state.waveStartScore = state.score;
        state.unlockedWave = Math.max(state.unlockedWave, Math.min(CONST.MAX_START_WAVE, state.wave));
        state.enemies = [];
        state.drops = [];
        state.enemyTorpedoes = [];
        state.playerTorpedoes = [];
        state.player.invulnTimer = 1.15;
        state.phase = "playing";
        events.push({
          type: "wave_up",
          wave: state.wave,
          unlockedWave: state.unlockedWave,
          checkpointScore: state.waveStartScore,
          o2Bonus,
          cutterUnlocked: state.wave === (MODES[state.config.mode] || MODES.standard).cutterMinWave,
        });
      } else {
        for (let i = state.enemies.length - 1; i >= 0; i -= 1) {
          const e = state.enemies[i];
          if (e.kind === "cutter" && Math.abs(e.x - state.player.x) < 150) {
            state.enemies.splice(i, 1);
          }
        }
        state.player.invulnTimer = CONST.INVULN_SURFACE_SEC;
        state.phase = "playing";
        events.push({ type: "surface_done", diversBanked: sf.diversBanked });
      }
    }
  }

  function stepFixed(state, input, dt, events) {
    if (state.phase === "title") {
      for (const e of state.enemies) {
        e.age += dt;
        e.x += e.vx * dt;
        if (e.dir > 0 && e.x > CONST.VIEW_RIGHT + 36) e.x = CONST.VIEW_LEFT - 36;
        else if (e.dir < 0 && e.x < CONST.VIEW_LEFT - 36) e.x = CONST.VIEW_RIGHT + 36;
      }
      for (const d of state.divers) {
        d.age += dt;
        d.x += d.vx * dt;
        d.y = d.baseY + Math.sin(d.age * 2.2 + d.phase) * 5;
        if (d.dir > 0 && d.x > CONST.VIEW_RIGHT + 24) d.x = CONST.VIEW_LEFT - 24;
        else if (d.dir < 0 && d.x < CONST.VIEW_LEFT - 24) d.x = CONST.VIEW_RIGHT + 24;
      }
      return;
    }

    if (state.phase === "surfacing") {
      stepSurfacing(state, dt, events);
      return;
    }

    if (state.phase === "respawn") {
      state.respawnTimer -= dt;
      if (state.respawnTimer <= 0) {
        state.respawnTimer = 0;
        state.oxygen = CONST.O2_MAX;
        state.player.x = CONST.SUB_START_X;
        state.player.y = CONST.SUB_START_Y;
        state.player.vx = 0;
        state.player.vy = 0;
        state.player.invulnTimer = CONST.INVULN_RESPAWN_SEC;
        state.player.canSurface = false;
        for (let i = state.enemies.length - 1; i >= 0; i -= 1) {
          const e = state.enemies[i];
          if (Math.hypot(e.x - state.player.x, e.y - state.player.y) < 190) {
            state.enemies.splice(i, 1);
          }
        }
        state.phase = "playing";
        events.push({ type: "respawn_done", x: state.player.x, y: state.player.y });
      }
      return;
    }

    if (state.phase !== "playing") return;

    const m = MODES[state.config.mode] || MODES.standard;
    state.elapsedSec += dt;
    if (state.cargoFullHintCd > 0) state.cargoFullHintCd = Math.max(0, state.cargoFullHintCd - dt);
    if (state.twinTimer > 0) state.twinTimer = Math.max(0, state.twinTimer - dt);
    if (state.sonarCd > 0) state.sonarCd = Math.max(0, state.sonarCd - dt);
    if (state.sonarSlowTimer > 0) state.sonarSlowTimer = Math.max(0, state.sonarSlowTimer - dt);

    const p = state.player;
    if (p.fireCd > 0) p.fireCd = Math.max(0, p.fireCd - dt);
    if (p.invulnTimer > 0) p.invulnTimer = Math.max(0, p.invulnTimer - dt);

    // 1. Player 4-way normalized submarine piloting + facing flip
    let ax = clamp(Number(input.axisX) || 0, -1, 1);
    let ay = clamp(Number(input.axisY) || 0, -1, 1);
    const mag = Math.hypot(ax, ay);
    if (mag > 1) {
      ax /= mag;
      ay /= mag;
    }
    if (ax > 0.15) p.facing = 1;
    else if (ax < -0.15) p.facing = -1;

    p.vx = ax * CONST.SUB_SPEED_X;
    p.vy = ay * CONST.SUB_SPEED_Y;
    p.moving = mag > 0.05;
    p.x = clamp(p.x + p.vx * dt, CONST.SUB_MIN_X, CONST.SUB_MAX_X);
    p.y = clamp(p.y + p.vy * dt, CONST.SUB_MIN_Y, CONST.SUB_MAX_Y);

    if (p.y >= CONST.SURFACE_REARM_Y) {
      p.canSurface = true;
    }

    // 2. Fire torpedo & Active Sonar Pulse
    if (input.fire || (input.justPressed && input.justPressed.action)) {
      firePlayerTorpedo(state, events);
    }
    if (input.sonar || (input.justPressed && input.justPressed.sonar)) {
      triggerSonar(state, events);
    }

    // 3. Oxygen drain, low-O2 sonar warning & depletion failure (shield NEVER blocks oxygen!)
    state.oxygen = Math.max(0, state.oxygen - o2DrainRate(state.wave, state.config.mode) * dt);
    if (state.oxygen <= CONST.O2_LOW_THRESHOLD && state.oxygen > 0) {
      state.lowO2PingTimer -= dt;
      if (state.lowO2PingTimer <= 0) {
        const critical = state.oxygen <= CONST.O2_CRITICAL_THRESHOLD;
        state.lowO2PingTimer = critical ? 0.55 : 1.1;
        events.push({ type: "low_o2_ping", oxygen: state.oxygen, critical });
      }
    } else {
      state.lowO2PingTimer = 0;
    }
    if (state.oxygen <= 0) {
      triggerLifeLost(state, "oxygen", events);
      return;
    }

    // 4. Surface check
    if (p.y <= CONST.SURFACE_TRIGGER_Y && p.canSurface && (state.carriedDivers > 0 || state.oxygen <= 85)) {
      let cutterHit = false;
      if (p.invulnTimer <= 0) {
        for (const e of state.enemies) {
          if (e.kind === "cutter" && e.telegraph <= 0 && boxesOverlap(p.x, p.y, CONST.SUB_HIT_HW, CONST.SUB_HIT_HH, e.x, e.y, e.hw, e.hh)) {
            cutterHit = true;
            break;
          }
        }
      }
      if (cutterHit) {
        if (p.shield) {
          absorbShieldHit(state, events, true);
          return;
        }
        triggerLifeLost(state, "collision", events);
        return;
      }
      beginSurfacing(state, events);
      return;
    }

    // 5. Spawners (strictly bounded)
    state.enemySpawnTimer -= dt;
    if (state.enemySpawnTimer <= 0) {
      spawnUnderwaterEnemy(state);
      state.enemySpawnTimer = enemySpawnInterval(state.wave, state.config.mode);
    }

    if (state.wave >= m.cutterMinWave && !hasCutter(state)) {
      state.cutterSpawnTimer -= dt;
      if (state.cutterSpawnTimer <= 0) {
        spawnCutter(state, events);
        state.cutterSpawnTimer = Math.max(1.1, 2.3 - (state.wave - 2) * 0.18);
      }
    }

    state.diverSpawnTimer -= dt;
    if (state.divers.length === 0 && state.carriedDivers < CONST.MAX_CARRIED_DIVERS && state.diverSpawnTimer > 1.35) {
      state.diverSpawnTimer = 1.35;
    }
    if (state.diverSpawnTimer <= 0) {
      spawnDiver(state);
      state.diverSpawnTimer = diverSpawnInterval(state.wave);
    }

    // 6. Move player torpedoes
    for (let i = state.playerTorpedoes.length - 1; i >= 0; i -= 1) {
      const t = state.playerTorpedoes[i];
      t.x += t.vx * dt;
      if (t.x < CONST.VIEW_LEFT - 20 || t.x > CONST.VIEW_RIGHT + 20) {
        state.playerTorpedoes.splice(i, 1);
      }
    }

    // 7. Move enemy torpedoes (0.5x slowed during Sonar!) & check intercept/collision
    const torpMult = state.sonarSlowTimer > 0 ? CONST.SONAR_SLOW_MULT : 1;
    for (let i = state.enemyTorpedoes.length - 1; i >= 0; i -= 1) {
      const et = state.enemyTorpedoes[i];
      et.x += et.vx * torpMult * dt;
      if (et.x < CONST.VIEW_LEFT - 20 || et.x > CONST.VIEW_RIGHT + 20) {
        state.enemyTorpedoes.splice(i, 1);
        continue;
      }
      let intercepted = false;
      for (let j = state.playerTorpedoes.length - 1; j >= 0; j -= 1) {
        const pt = state.playerTorpedoes[j];
        if (boxesOverlap(pt.x, pt.y, pt.hw, pt.hh, et.x, et.y, et.hw, et.hh)) {
          state.playerTorpedoes.splice(j, 1);
          state.enemyTorpedoes.splice(i, 1);
          const pts = addScore(state, 10, events);
          events.push({ type: "torpedo_intercept", x: et.x, y: et.y, points: pts });
          intercepted = true;
          break;
        }
      }
      if (intercepted) continue;

      if (p.invulnTimer <= 0 && boxesOverlap(p.x, p.y, CONST.SUB_HIT_HW, CONST.SUB_HIT_HH, et.x, et.y, et.hw, et.hh)) {
        state.enemyTorpedoes.splice(i, 1);
        if (p.shield) {
          absorbShieldHit(state, events, false);
          return;
        }
        triggerLifeLost(state, "collision", events);
        return;
      }
    }

    // 8. Move enemies, enemy sub firing, kills (+ tactical drops), & player collisions
    const eTorpSpeed = Math.min(330, (220 + (state.wave - 1) * 16) * m.speedMult);
    for (let i = state.enemies.length - 1; i >= 0; i -= 1) {
      const e = state.enemies[i];
      if ((e.taggedTimer || 0) > 0) e.taggedTimer = Math.max(0, e.taggedTimer - dt);
      if (e.telegraph > 0) {
        e.telegraph = Math.max(0, e.telegraph - dt);
        continue;
      }
      if (e.muzzleFlash > 0) e.muzzleFlash = Math.max(0, e.muzzleFlash - dt);

      e.age += dt;
      e.x += e.vx * dt;
      if (e.kind === "shark" && e.weaveAmp > 0) {
        e.y = clamp(e.baseY + Math.sin(e.age * 2.0 + e.phase) * e.weaveAmp, CONST.OCEAN_TOP + 16, CONST.OCEAN_BOTTOM - 16);
      }

      if ((e.dir > 0 && e.x > CONST.VIEW_RIGHT + 42) || (e.dir < 0 && e.x < CONST.VIEW_LEFT - 42)) {
        state.enemies.splice(i, 1);
        continue;
      }

      if (e.kind === "sub" && e.x >= 110 && e.x <= 850) {
        e.fireCd -= dt;
        if (e.fireCd <= 0.22 && e.fireCd > 0 && e.muzzleFlash <= 0) {
          e.muzzleFlash = 0.22;
        }
        if (e.fireCd <= 0) {
          e.fireCd = enemySubFireCooldown(state.wave, state.config.mode);
          if (state.enemyTorpedoes.length < CONST.MAX_ENEMY_TORPEDOES) {
            const tx = e.x + e.dir * 22;
            const ty = e.y + 1;
            state.enemyTorpedoes.push({
              id: state.nextEntityId++,
              x: tx,
              y: ty,
              vx: e.dir * eTorpSpeed,
              dir: e.dir,
              hw: CONST.ENEMY_TORP_HW,
              hh: CONST.ENEMY_TORP_HH,
            });
            events.push({ type: "enemy_fired", x: tx, y: ty, dir: e.dir });
          }
        }
      }

      if (e.kind !== "cutter") {
        let destroyed = false;
        for (let j = state.playerTorpedoes.length - 1; j >= 0; j -= 1) {
          const pt = state.playerTorpedoes[j];
          if (boxesOverlap(pt.x, pt.y, pt.hw, pt.hh, e.x, e.y, e.hw, e.hh)) {
            state.playerTorpedoes.splice(j, 1);
            state.enemies.splice(i, 1);
            state.hostilesSunk += 1;
            const pts = addScore(state, e.kind === "shark" ? sharkPoints(state.wave) : enemySubPoints(state.wave), events);
            events.push({ type: "enemy_killed", kind: e.kind, x: e.x, y: e.y, points: pts });
            if (e.kind === "sub") {
              maybeSpawnSubDrop(state, e.x, e.y, events);
            }
            destroyed = true;
            break;
          }
        }
        if (destroyed) continue;
      }

      if (p.invulnTimer <= 0 && boxesOverlap(p.x, p.y, CONST.SUB_HIT_HW, CONST.SUB_HIT_HH, e.x, e.y, e.hw, e.hh)) {
        if (e.kind !== "cutter") {
          state.enemies.splice(i, 1);
        }
        if (p.shield) {
          absorbShieldHit(state, events, e.kind === "cutter");
          return;
        }
        triggerLifeLost(state, "collision", events);
        return;
      }
    }

    // 9. Move & collect tactical exploit drops ([TWIN], [O2+], [SHD])
    for (let i = state.drops.length - 1; i >= 0; i -= 1) {
      const dr = state.drops[i];
      dr.age += dt;
      dr.ttl -= dt;
      dr.x = clamp(dr.x + dr.vx * dt, CONST.VIEW_LEFT + 34, CONST.VIEW_RIGHT - 34);
      dr.y = clamp(dr.baseY + Math.sin(dr.age * 2.6 + dr.phase) * 5, CONST.OCEAN_TOP + 22, CONST.OCEAN_BOTTOM - 22);
      if (dr.ttl <= 0) {
        state.drops.splice(i, 1);
        continue;
      }

      if (boxesOverlap(p.x, p.y, CONST.SUB_RESCUE_HW, CONST.SUB_RESCUE_HH, dr.x, dr.y, dr.hw, dr.hh)) {
        state.drops.splice(i, 1);
        state.dropsCollected += 1;
        if (dr.kind === "twin") {
          state.twinTimer = CONST.TWIN_DURATION;
          const pts = addScore(state, CONST.TWIN_BONUS_PTS, events);
          events.push({ type: "drop_collect", kind: "twin", x: dr.x, y: dr.y, points: pts, duration: CONST.TWIN_DURATION });
        } else if (dr.kind === "o2") {
          const before = state.oxygen;
          state.oxygen = Math.min(CONST.O2_MAX, state.oxygen + CONST.O2_DROP_REFILL);
          const pts = addScore(state, CONST.O2_DROP_BONUS, events);
          events.push({
            type: "drop_collect",
            kind: "o2",
            x: dr.x,
            y: dr.y,
            points: pts,
            refilled: Math.round(state.oxygen - before),
            oxygen: Math.round(state.oxygen),
          });
        } else {
          const overcharge = p.shield;
          p.shield = true;
          const pts = addScore(state, overcharge ? CONST.SHD_OVERCHARGE_BONUS : CONST.SHD_PICKUP_BONUS, events);
          events.push({ type: "drop_collect", kind: "shd", x: dr.x, y: dr.y, points: pts, overcharge });
        }
      }
    }

    // 10. Move divers & rescue pickup (torpedoes pass harmlessly through divers)
    for (let i = state.divers.length - 1; i >= 0; i -= 1) {
      const d = state.divers[i];
      if ((d.pingedTimer || 0) > 0) d.pingedTimer = Math.max(0, d.pingedTimer - dt);
      d.age += dt;
      d.x += d.vx * dt;
      d.y = clamp(d.baseY + Math.sin(d.age * 2.2 + d.phase) * 6, CONST.OCEAN_TOP + 18, CONST.OCEAN_BOTTOM - 18);

      if ((d.dir > 0 && d.x > CONST.VIEW_RIGHT + 26) || (d.dir < 0 && d.x < CONST.VIEW_LEFT - 26)) {
        state.divers.splice(i, 1);
        continue;
      }

      if (boxesOverlap(p.x, p.y, CONST.SUB_RESCUE_HW, CONST.SUB_RESCUE_HH, d.x, d.y, d.hw, d.hh)) {
        if (state.carriedDivers < CONST.MAX_CARRIED_DIVERS) {
          state.divers.splice(i, 1);
          state.carriedDivers += 1;
          let pingBonus = 0;
          if ((d.pingedTimer || 0) > 0) {
            pingBonus = addScore(state, CONST.SONAR_DIVER_BONUS, events);
          }
          events.push({
            type: "diver_rescued",
            carried: state.carriedDivers,
            full: state.carriedDivers >= CONST.MAX_CARRIED_DIVERS,
            pingBonus,
            x: d.x,
            y: d.y,
          });
        } else if (state.cargoFullHintCd <= 0) {
          state.cargoFullHintCd = 1.5;
          events.push({ type: "cargo_full_hint", x: p.x, y: p.y - 18 });
        }
      }
    }
  }

  function step(state, input = {}, rawDt = CONST.FIXED_DT) {
    const dt = clamp(Number(rawDt) || 0, 0, CONST.MAX_FRAME_DT);
    const events = [];
    if (state.phase === "paused" || state.phase === "game_over") {
      return events;
    }
    let sonarPending = Boolean(input.sonar || (input.justPressed && input.justPressed.sonar));
    state.accumulator += dt;
    while (state.accumulator >= CONST.FIXED_DT) {
      state.accumulator -= CONST.FIXED_DT;
      stepFixed(
        state,
        sonarPending ? { ...input, sonar: true } : { ...input, sonar: false, justPressed: input.justPressed ? { ...input.justPressed, sonar: false } : undefined },
        CONST.FIXED_DT,
        events
      );
      sonarPending = false;
      if (state.phase === "paused" || state.phase === "game_over") {
        state.accumulator = 0;
        break;
      }
    }
    return events;
  }

  return Object.freeze({
    CONST,
    LANE_YS,
    MODES,
    LIVES_OPTIONS,
    o2DrainRate,
    underwaterCap,
    enemySpawnInterval,
    enemySubFireCooldown,
    diverSpawnInterval,
    sharkPoints,
    enemySubPoints,
    modeBadge,
    bestKey,
    createInitialState,
    setConfig,
    startRun,
    continueWave,
    pauseGame,
    resumeGame,
    returnToTitle,
    firePlayerTorpedo,
    triggerSonar,
    spawnUnderwaterEnemy,
    spawnCutter,
    spawnDiver,
    spawnDrop,
    step,
  });
});
