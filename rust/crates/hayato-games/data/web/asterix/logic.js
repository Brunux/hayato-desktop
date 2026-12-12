/* Asterix — Pure Deterministic 4-Way Daemon Sweep Arena Simulation (v2)
 *
 * Zero DOM or Phaser dependencies so 4-way normalized movement, Phase Blink
 * (`kill -9` Dash) with pickup cooldown refund & Phantom Graze, bounded
 * tactical exploits ([EMP], [MAG], [FRZ]), spawn telegraph safety, Tier
 * Checkpoint Continuation (`continueTier`), and hard entity caps are verified
 * headlessly under `node --test`.
 */
((root, factory) => {
  const api = factory();
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else {
    root.AsterixLogic = api;
  }
})(typeof globalThis !== "undefined" ? globalThis : window, () => {
  "use strict";

  const CONST = Object.freeze({
    WIDTH: 960,
    HEIGHT: 580,
    ARENA_LEFT: 28,
    ARENA_RIGHT: 932,
    ARENA_TOP: 24,
    ARENA_BOTTOM: 556,
    CENTER_X: 480,
    CENTER_Y: 290,

    PLAYER_MARGIN: 18,
    PLAYER_R: 8,
    PLAYER_PICKUP_R: 16,
    MAGNET_R: 56,
    MAGNET_SPEED: 155,
    GRAZE_R: 25,
    GRAZE_COOLDOWN_SEC: 0.55,
    GRAZE_POINTS: 25,

    // Phase Blink (`kill -9` Dash)
    BLINK_DURATION_SEC: 0.16,
    BLINK_SPEED_MULT: 3.15,
    BLINK_COOLDOWN_SEC: 2.2,
    BLINK_REFUND_SEC: 0.5,
    BLINK_POST_INVULN_SEC: 0.06,
    PHANTOM_GRAZE_R: 38,
    PHANTOM_GRAZE_POINTS: 50,

    // Tactical Hacker Drops (bounded inside MAX_COLLECTIBLES_HARD = 5)
    DROP_LIFESPAN_SEC: 10.5,
    DROP_BASE_SCORE: 150,
    DROP_MIN_INTERVAL_SEC: 14.0,
    DROP_MAX_INTERVAL_SEC: 19.0,
    DROP_COMBO_COOLDOWN_SEC: 12.0,
    MAX_TACTICAL_DROPS: 1,

    EMP_RADIUS: 260,
    EMP_SHARD_BASE: 75,

    MAG_DURATION_SEC: 8.0,
    MAG_RADIUS: 340,
    MAG_SPEED: 420,

    FRZ_DURATION_SEC: 6.0,
    FRZ_SPEED_MULT: 0.5,

    RESPAWN_SEC: 0.85,
    INVULN_RESPAWN_SEC: 2.0,
    INVULN_SHIELD_SEC: 1.0,
    SANCTUARY_CLEAR_R: 175,
    SANCTUARY_PUSH_R: 192,
    SHIELD_PUSH_R: 185,
    OVERCHARGE_BONUS: 500,

    MAX_COMBO: 5,
    MAX_ENEMIES_HARD: 14,
    MAX_COLLECTIBLES_HARD: 5,
    MAX_START_TIER: 12,

    FIXED_DT: 1 / 120,
    MAX_FRAME_DT: 0.05,
  });

  const RAIL_YS = Object.freeze([90, 190, 290, 390, 490]);
  const GATE_XS = Object.freeze([160, 320, 480, 640, 800]);
  const LIVES_OPTIONS = Object.freeze([3, 1]);

  const PACES = Object.freeze({
    classic: {
      id: "classic",
      label: "CLASSIC",
      playerSpeed: 265,
      scoreMult: 1.0,
      telegraphSec: 0.75,
      comboSec: 4.5,
      artifactLife: 8.5,
      baseSpeedScale: 1.0,
      speedStep: 0.11,
      maxSpeedScale: 1.85,
      baseSpawnInterval: 1.85,
      spawnStep: 0.16,
      minSpawnInterval: 0.68,
    },
    blitz: {
      id: "blitz",
      label: "BLITZ",
      playerSpeed: 285,
      scoreMult: 1.25,
      telegraphSec: 0.6,
      comboSec: 3.8,
      artifactLife: 7.0,
      baseSpeedScale: 1.18,
      speedStep: 0.13,
      maxSpeedScale: 2.05,
      baseSpawnInterval: 1.45,
      spawnStep: 0.14,
      minSpawnInterval: 0.55,
    },
  });

  const COLLECTIBLE_SPECS = Object.freeze({
    relic: { kind: "relic", tactical: false, baseScore: 100, tierCredit: 1, r: 12, lifespan: 0 },
    artifact: { kind: "artifact", tactical: false, baseScore: 350, tierCredit: 2, r: 14, lifespan: 8.5 },
    prism: { kind: "prism", tactical: false, baseScore: 250, tierCredit: 1, r: 15, lifespan: 9.0 },
    emp: { kind: "emp", tactical: true, baseScore: 150, tierCredit: 0, r: 15, lifespan: 10.5 },
    mag: { kind: "mag", tactical: true, baseScore: 150, tierCredit: 0, r: 15, lifespan: 10.5 },
    frz: { kind: "frz", tactical: true, baseScore: 150, tierCredit: 0, r: 15, lifespan: 10.5 },
  });

  const ENEMY_SPECS = Object.freeze({
    sweeper: { kind: "sweeper", tag: "WORM", baseSpeed: 165, hw: 11, hh: 7, r: 11, maxLife: 12.0 },
    bouncer: { kind: "bouncer", tag: "FORK", baseSpeed: 135, r: 9, maxLife: 16.0, maxBounces: 10 },
    seeker: { kind: "seeker", tag: "CRON", baseSpeed: 112, maxSpeed: 185, turnRate: 1.9, r: 9, maxLife: 13.0 },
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

  function tierQuota(tier) {
    const t = Math.max(1, Math.floor(tier || 1));
    return 6 + Math.min(6, (t - 1) * 2);
  }

  function tierCaps(tier) {
    const t = Math.max(1, Math.floor(tier || 1));
    if (t === 1) return { maxEnemies: 5, sweeper: 5, bouncer: 0, seeker: 0, maxRelics: 2, maxCollectibles: 4 };
    if (t === 2) return { maxEnemies: 7, sweeper: 5, bouncer: 2, seeker: 0, maxRelics: 3, maxCollectibles: 5 };
    if (t === 3) return { maxEnemies: 9, sweeper: 5, bouncer: 2, seeker: 2, maxRelics: 3, maxCollectibles: 5 };
    if (t === 4) return { maxEnemies: 11, sweeper: 6, bouncer: 3, seeker: 2, maxRelics: 3, maxCollectibles: 5 };
    if (t === 5) return { maxEnemies: 12, sweeper: 6, bouncer: 3, seeker: 3, maxRelics: 3, maxCollectibles: 5 };
    return {
      maxEnemies: CONST.MAX_ENEMIES_HARD,
      sweeper: 7,
      bouncer: 4,
      seeker: 3,
      maxRelics: 3,
      maxCollectibles: CONST.MAX_COLLECTIBLES_HARD,
    };
  }

  function speedScale(tier, paceId = "classic") {
    const p = PACES[paceId] || PACES.classic;
    const t = Math.max(1, Math.floor(tier || 1));
    return Math.min(p.maxSpeedScale, p.baseSpeedScale + (t - 1) * p.speedStep);
  }

  function spawnInterval(tier, paceId = "classic") {
    const p = PACES[paceId] || PACES.classic;
    const t = Math.max(1, Math.floor(tier || 1));
    return Math.max(p.minSpawnInterval, p.baseSpawnInterval - (t - 1) * p.spawnStep);
  }

  function modeBadge(config, combo = 1) {
    const p = PACES[config.pace] || PACES.classic;
    const base = config.startLives === 1 ? `${p.label} · 1UP` : p.label;
    return combo >= 2 ? `${base} · ×${combo}` : base;
  }

  function bestKey(config) {
    return `asterix.${config.pace}.${config.startLives}`;
  }

  function countByKind(list, kind) {
    let n = 0;
    for (let i = 0; i < list.length; i += 1) {
      if (list[i].kind === kind) n += 1;
    }
    return n;
  }

  function countTacticalDrops(list) {
    let n = 0;
    for (let i = 0; i < list.length; i += 1) {
      const spec = COLLECTIBLE_SPECS[list[i].kind];
      if (spec && spec.tactical) n += 1;
    }
    return n;
  }

  function dist(ax, ay, bx, by) {
    return Math.hypot(ax - bx, ay - by);
  }

  function createInitialState(opts = {}) {
    const pace = PACES[opts.pace] ? opts.pace : "classic";
    const startLives = LIVES_OPTIONS.includes(opts.startLives) ? opts.startLives : 3;
    const unlockedTier = clampInt(opts.unlockedTier || 1, 1, CONST.MAX_START_TIER);
    const startTier = clampInt(opts.startTier || 1, 1, unlockedTier);
    const seed = (opts.seed >>> 0) || 0x41535458;

    const state = {
      phase: "title", // title | playing | respawn | paused | game_over
      pausedFrom: null,
      rngState: seed,
      config: { pace, startLives, startTier },

      score: 0,
      tierStartScore: 0,
      bestScore: Math.max(0, Math.floor(opts.bestScore || 0)),
      isNewBest: false,
      lives: startLives,
      tier: startTier,
      unlockedTier,
      tierProgress: 0,
      tierGoal: tierQuota(startTier),
      combo: 1,
      maxComboReached: 1,
      comboTimer: 0,
      collectedTotal: 0,
      grazeCount: 0,
      phantomGrazeCount: 0,
      empKills: 0,
      dropsCollected: 0,
      blinkSeq: 0,
      elapsedSec: 0,
      accumulator: 0,

      // Active Hacker exploit timers
      magTimer: 0,
      frzTimer: 0,
      dropSpawnTimer: 14.0,
      comboDropCooldown: 0,

      nextEntityId: 1,
      respawnTimer: 0,
      relicSpawnTimer: 0,
      artifactSpawnTimer: 11.5,
      prismSpawnTimer: 22.0,
      enemySpawnTimer: 0.9,

      player: {
        x: CONST.CENTER_X,
        y: CONST.CENTER_Y,
        vx: 0,
        vy: 0,
        headingDeg: 0,
        moving: false,
        shield: false,
        invulnTimer: 0,
        blinkTimer: 0,
        blinkCooldown: 0,
        blinkDx: 0,
        blinkDy: -1,
      },
      collectibles: [],
      enemies: [],
    };

    seedAttractArena(state);
    return state;
  }

  function setConfig(state, partial = {}) {
    if (partial.pace && PACES[partial.pace]) {
      state.config.pace = partial.pace;
    }
    if (LIVES_OPTIONS.includes(partial.startLives)) {
      state.config.startLives = partial.startLives;
    }
    if (typeof partial.unlockedTier === "number" && Number.isFinite(partial.unlockedTier)) {
      state.unlockedTier = clampInt(partial.unlockedTier, 1, CONST.MAX_START_TIER);
      state.config.startTier = clampInt(state.config.startTier, 1, state.unlockedTier);
    }
    if (typeof partial.startTier === "number" && Number.isFinite(partial.startTier)) {
      state.config.startTier = clampInt(partial.startTier, 1, state.unlockedTier);
      if (state.phase === "title") {
        state.tier = state.config.startTier;
        state.tierGoal = tierQuota(state.tier);
      }
    }
    if (typeof partial.bestScore === "number" && Number.isFinite(partial.bestScore)) {
      state.bestScore = Math.max(0, Math.floor(partial.bestScore));
    }
    return state.config;
  }

  function pickSafeCollectiblePos(state, minPlayerDist = 130, minPeerDist = 85) {
    const minX = CONST.ARENA_LEFT + 38;
    const maxX = CONST.ARENA_RIGHT - 38;
    const minY = CONST.ARENA_TOP + 42;
    const maxY = CONST.ARENA_BOTTOM - 38;

    let best = { x: CONST.CENTER_X + 180, y: CONST.CENTER_Y };
    let bestScore = -1;

    for (let attempt = 0; attempt < 24; attempt += 1) {
      const x = randRange(state, minX, maxX);
      const y = randRange(state, minY, maxY);
      const dp = dist(x, y, state.player.x, state.player.y);
      let dPeer = Infinity;
      for (const c of state.collectibles) {
        dPeer = Math.min(dPeer, dist(x, y, c.x, c.y));
      }
      if (dp >= minPlayerDist && dPeer >= minPeerDist) {
        return { x, y };
      }
      const score = Math.min(dp, dPeer);
      if (score > bestScore) {
        bestScore = score;
        best = { x, y };
      }
    }
    return best;
  }

  function chooseTacticalKind(state) {
    let activeEnemies = 0;
    for (const e of state.enemies) {
      if (e.state === "active") activeEnemies += 1;
    }
    const weights = [{ kind: "emp", w: 38 + (activeEnemies >= 5 ? 18 : 0) }];
    if (state.magTimer <= 0) weights.push({ kind: "mag", w: 32 });
    if (state.frzTimer <= 0) weights.push({ kind: "frz", w: 30 + (activeEnemies >= 5 ? 12 : 0) });

    let total = 0;
    for (const item of weights) total += item.w;
    let roll = nextRand(state) * total;
    for (const item of weights) {
      roll -= item.w;
      if (roll <= 0) return item.kind;
    }
    return "emp";
  }

  function spawnCollectible(state, kind, events) {
    const caps = tierCaps(state.tier);
    if (state.collectibles.length >= caps.maxCollectibles || state.collectibles.length >= CONST.MAX_COLLECTIBLES_HARD) {
      return null;
    }
    const spec = COLLECTIBLE_SPECS[kind];
    if (!spec) return null;

    if (kind === "relic" && countByKind(state.collectibles, "relic") >= caps.maxRelics) return null;
    if (kind === "artifact" && countByKind(state.collectibles, "artifact") >= 1) return null;
    if (kind === "prism" && countByKind(state.collectibles, "prism") >= 1) return null;
    if (spec.tactical && countTacticalDrops(state.collectibles) >= CONST.MAX_TACTICAL_DROPS) return null;

    const pace = PACES[state.config.pace] || PACES.classic;
    const minPlayerDist = kind === "artifact" || spec.tactical ? 200 : 130;
    const pos = pickSafeCollectiblePos(state, minPlayerDist, 85);
    const maxLife = kind === "artifact" ? pace.artifactLife : spec.lifespan;

    const item = {
      id: state.nextEntityId++,
      kind,
      x: pos.x,
      y: pos.y,
      r: spec.r,
      age: 0,
      maxLife,
    };
    state.collectibles.push(item);
    if (events) {
      events.push({ type: "collectible_spawn", id: item.id, kind: item.kind, tactical: spec.tactical, x: item.x, y: item.y });
    }
    return item;
  }

  function chooseEnemyKind(state) {
    const caps = tierCaps(state.tier);
    const weights = [];
    const curS = countByKind(state.enemies, "sweeper");
    const curB = countByKind(state.enemies, "bouncer");
    const curK = countByKind(state.enemies, "seeker");

    if (curS < caps.sweeper) {
      weights.push({ kind: "sweeper", w: state.tier === 1 ? 100 : state.tier === 2 ? 65 : 50 });
    }
    if (curB < caps.bouncer) {
      weights.push({ kind: "bouncer", w: state.tier === 2 ? 35 : 28 });
    }
    if (curK < caps.seeker) {
      weights.push({ kind: "seeker", w: 22 });
    }
    if (weights.length === 0) return null;

    let total = 0;
    for (const entry of weights) total += entry.w;
    let roll = nextRand(state) * total;
    for (const entry of weights) {
      roll -= entry.w;
      if (roll <= 0) return entry.kind;
    }
    return weights[weights.length - 1].kind;
  }

  function spawnEnemy(state, forcedKind, events) {
    const caps = tierCaps(state.tier);
    if (state.enemies.length >= caps.maxEnemies || state.enemies.length >= CONST.MAX_ENEMIES_HARD) {
      return null;
    }
    const kind = forcedKind || chooseEnemyKind(state);
    if (!kind) return null;

    const pace = PACES[state.config.pace] || PACES.classic;
    const mult = speedScale(state.tier, state.config.pace);
    const id = state.nextEntityId++;

    if (kind === "sweeper") {
      const dir = nextRand(state) < 0.5 ? 1 : -1;
      const startX = dir > 0 ? CONST.ARENA_LEFT + 18 : CONST.ARENA_RIGHT - 18;
      const safeRails = RAIL_YS.filter((ry) => {
        const nearEntry = Math.abs(state.player.x - startX) < 220;
        return !nearEntry || Math.abs(state.player.y - ry) >= 75;
      });
      const pool = safeRails.length > 0 ? safeRails : RAIL_YS;
      const y = pool[Math.floor(nextRand(state) * pool.length)];
      const spd = ENEMY_SPECS.sweeper.baseSpeed * mult * randRange(state, 0.94, 1.08);
      const enemy = {
        id,
        kind: "sweeper",
        state: "telegraph",
        telegraphTimer: pace.telegraphSec,
        telegraphTotal: pace.telegraphSec,
        x: startX,
        y,
        vx: dir * spd,
        vy: 0,
        speed: spd,
        dir,
        hw: ENEMY_SPECS.sweeper.hw,
        hh: ENEMY_SPECS.sweeper.hh,
        r: ENEMY_SPECS.sweeper.r,
        age: 0,
        maxLife: ENEMY_SPECS.sweeper.maxLife,
        bounces: 0,
        grazeCd: 0,
        lastBlinkGrazeSeq: -1,
        ricochetFlash: 0,
      };
      state.enemies.push(enemy);
      if (events) events.push({ type: "telegraph", id, kind, x: startX, y });
      return enemy;
    }

    if (kind === "bouncer") {
      let sx = GATE_XS[Math.floor(nextRand(state) * GATE_XS.length)];
      let sy = nextRand(state) < 0.5 ? CONST.ARENA_TOP + 28 : CONST.ARENA_BOTTOM - 28;
      for (let attempt = 0; attempt < 16; attempt += 1) {
        const cx = GATE_XS[Math.floor(nextRand(state) * GATE_XS.length)];
        const cy = nextRand(state) < 0.5 ? CONST.ARENA_TOP + 28 : CONST.ARENA_BOTTOM - 28;
        if (dist(cx, cy, state.player.x, state.player.y) >= 200) {
          sx = cx;
          sy = cy;
          break;
        }
      }
      const spd = ENEMY_SPECS.bouncer.baseSpeed * mult;
      const angleDeg = randRange(state, 35, 55);
      const rad = (angleDeg * Math.PI) / 180;
      const dirX = sx < CONST.CENTER_X ? 1 : -1;
      const dirY = sy < CONST.CENTER_Y ? 1 : -1;
      const enemy = {
        id,
        kind: "bouncer",
        state: "telegraph",
        telegraphTimer: pace.telegraphSec,
        telegraphTotal: pace.telegraphSec,
        x: sx,
        y: sy,
        vx: dirX * spd * Math.cos(rad),
        vy: dirY * spd * Math.sin(rad),
        speed: spd,
        dir: dirX,
        r: ENEMY_SPECS.bouncer.r,
        age: 0,
        maxLife: ENEMY_SPECS.bouncer.maxLife,
        bounces: 0,
        grazeCd: 0,
        lastBlinkGrazeSeq: -1,
        ricochetFlash: 0,
      };
      state.enemies.push(enemy);
      if (events) events.push({ type: "telegraph", id, kind, x: sx, y: sy });
      return enemy;
    }

    const corners = [
      { x: CONST.ARENA_LEFT + 32, y: CONST.ARENA_TOP + 32 },
      { x: CONST.ARENA_RIGHT - 32, y: CONST.ARENA_TOP + 32 },
      { x: CONST.ARENA_LEFT + 32, y: CONST.ARENA_BOTTOM - 32 },
      { x: CONST.ARENA_RIGHT - 32, y: CONST.ARENA_BOTTOM - 32 },
    ];
    let bestCorner = corners[0];
    let bestDist = -1;
    const startIdx = Math.floor(nextRand(state) * corners.length);
    for (let i = 0; i < corners.length; i += 1) {
      const c = corners[(startIdx + i) % corners.length];
      const d = dist(c.x, c.y, state.player.x, state.player.y);
      if (d >= 220) {
        bestCorner = c;
        break;
      }
      if (d > bestDist) {
        bestDist = d;
        bestCorner = c;
      }
    }
    const spd = Math.min(ENEMY_SPECS.seeker.maxSpeed, ENEMY_SPECS.seeker.baseSpeed * mult);
    const ang = Math.atan2(state.player.y - bestCorner.y, state.player.x - bestCorner.x);
    const enemy = {
      id,
      kind: "seeker",
      state: "telegraph",
      telegraphTimer: pace.telegraphSec,
      telegraphTotal: pace.telegraphSec,
      x: bestCorner.x,
      y: bestCorner.y,
      vx: Math.cos(ang) * spd,
      vy: Math.sin(ang) * spd,
      speed: spd,
      angle: ang,
      r: ENEMY_SPECS.seeker.r,
      age: 0,
      maxLife: ENEMY_SPECS.seeker.maxLife,
      bounces: 0,
      grazeCd: 0,
      lastBlinkGrazeSeq: -1,
      ricochetFlash: 0,
    };
    state.enemies.push(enemy);
    if (events) events.push({ type: "telegraph", id, kind, x: bestCorner.x, y: bestCorner.y });
    return enemy;
  }

  function seedAttractArena(state) {
    state.collectibles = [];
    state.enemies = [];
    state.magTimer = 0;
    state.frzTimer = 0;
    state.player.x = CONST.CENTER_X;
    state.player.y = CONST.CENTER_Y;
    state.player.vx = 0;
    state.player.vy = 0;
    state.player.headingDeg = 0;
    state.player.moving = false;
    state.player.shield = false;
    state.player.invulnTimer = 0;
    state.player.blinkTimer = 0;
    state.player.blinkCooldown = 0;

    spawnCollectible(state, "relic", null);
    spawnCollectible(state, "relic", null);
    spawnCollectible(state, "artifact", null);

    const e1 = spawnEnemy(state, "sweeper", null);
    if (e1) {
      e1.state = "active";
      e1.telegraphTimer = 0;
      e1.x = 220;
    }
    const e2 = spawnEnemy(state, "sweeper", null);
    if (e2) {
      e2.state = "active";
      e2.telegraphTimer = 0;
      e2.x = 700;
    }
    const e3 = spawnEnemy(state, "bouncer", null);
    if (e3) {
      e3.state = "active";
      e3.telegraphTimer = 0;
      e3.x = 280;
      e3.y = 160;
    }
  }

  function startRun(state, overrideTier = null) {
    const pace = PACES[state.config.pace] || PACES.classic;
    const targetTier =
      overrideTier !== null && overrideTier !== undefined
        ? clampInt(overrideTier, 1, state.unlockedTier)
        : clampInt(state.config.startTier || 1, 1, state.unlockedTier);

    state.phase = "playing";
    state.pausedFrom = null;
    state.score = 0;
    state.tierStartScore = 0;
    state.isNewBest = false;
    state.lives = state.config.startLives;
    state.tier = targetTier;
    state.tierProgress = 0;
    state.tierGoal = tierQuota(targetTier);
    state.combo = 1;
    state.maxComboReached = 1;
    state.comboTimer = 0;
    state.collectedTotal = 0;
    state.grazeCount = 0;
    state.phantomGrazeCount = 0;
    state.empKills = 0;
    state.dropsCollected = 0;
    state.blinkSeq = 0;
    state.elapsedSec = 0;
    state.accumulator = 0;

    state.magTimer = 0;
    state.frzTimer = 0;
    state.dropSpawnTimer = randRange(state, 13, 17);
    state.comboDropCooldown = 0;

    state.respawnTimer = 0;
    state.relicSpawnTimer = 0.25;
    state.artifactSpawnTimer = randRange(state, 11, 14);
    state.prismSpawnTimer = randRange(state, 20, 26);
    state.enemySpawnTimer = 0.75;

    state.player.x = CONST.CENTER_X;
    state.player.y = CONST.CENTER_Y;
    state.player.vx = 0;
    state.player.vy = 0;
    state.player.headingDeg = 0;
    state.player.moving = false;
    state.player.shield = false;
    state.player.invulnTimer = 1.1;
    state.player.blinkTimer = 0;
    state.player.blinkCooldown = 0;
    state.player.blinkDx = 0;
    state.player.blinkDy = -1;

    state.collectibles = [];
    state.enemies = [];

    const events = [{ type: "run_start", pace: pace.id, lives: state.lives, tier: state.tier }];
    spawnCollectible(state, "relic", events);
    spawnCollectible(state, "relic", events);
    spawnEnemy(state, "sweeper", events);
    return events;
  }

  function continueTier(state) {
    state.phase = "playing";
    state.pausedFrom = null;
    state.score = state.tierStartScore;
    state.lives = state.config.startLives;
    state.tierProgress = 0;
    state.tierGoal = tierQuota(state.tier);
    state.combo = 1;
    state.comboTimer = 0;
    state.magTimer = 0;
    state.frzTimer = 0;
    state.dropSpawnTimer = randRange(state, 13, 17);
    state.comboDropCooldown = 0;
    state.respawnTimer = 0;
    state.relicSpawnTimer = 0.25;
    state.enemySpawnTimer = 0.75;
    state.accumulator = 0;

    state.player.x = CONST.CENTER_X;
    state.player.y = CONST.CENTER_Y;
    state.player.vx = 0;
    state.player.vy = 0;
    state.player.headingDeg = 0;
    state.player.moving = false;
    state.player.shield = false;
    state.player.invulnTimer = CONST.INVULN_RESPAWN_SEC;
    state.player.blinkTimer = 0;
    state.player.blinkCooldown = 0;
    state.player.blinkDx = 0;
    state.player.blinkDy = -1;

    state.collectibles = [];
    state.enemies = [];

    const events = [{ type: "tier_continue", tier: state.tier, score: state.score, lives: state.lives }];
    spawnCollectible(state, "relic", events);
    spawnCollectible(state, "relic", events);
    spawnEnemy(state, "sweeper", events);
    return events;
  }

  function pauseGame(state) {
    if (state.phase === "playing" || state.phase === "respawn") {
      state.pausedFrom = state.phase;
      state.phase = "paused";
      return [{ type: "paused" }];
    }
    return [];
  }

  function resumeGame(state) {
    if (state.phase === "paused") {
      state.phase = state.pausedFrom === "respawn" ? "respawn" : "playing";
      state.pausedFrom = null;
      return [{ type: "resumed" }];
    }
    return [];
  }

  function returnToTitle(state) {
    state.phase = "title";
    state.pausedFrom = null;
    state.accumulator = 0;
    seedAttractArena(state);
    return [{ type: "returned_to_title" }];
  }

  function recordScore(state, pts) {
    const clean = Math.max(0, Math.round(pts));
    state.score += clean;
    if (state.score > state.bestScore) {
      state.bestScore = state.score;
      state.isNewBest = true;
    }
    return clean;
  }

  function pushEnemiesAway(state, cx, cy, minDist, targetDist, removeCloseSweepers = false) {
    const minX = CONST.ARENA_LEFT + 18;
    const maxX = CONST.ARENA_RIGHT - 18;
    const minY = CONST.ARENA_TOP + 18;
    const maxY = CONST.ARENA_BOTTOM - 18;

    for (let i = state.enemies.length - 1; i >= 0; i -= 1) {
      const e = state.enemies[i];
      const dx = e.x - cx;
      const dy = e.y - cy;
      const d = Math.hypot(dx, dy);
      if (d >= minDist) continue;
      if (e.state === "telegraph" || (removeCloseSweepers && e.kind === "sweeper" && d < minDist * 0.8)) {
        state.enemies.splice(i, 1);
        continue;
      }
      const ang = d > 1e-3 ? Math.atan2(dy, dx) : (i * 1.1) % (Math.PI * 2);
      e.x = clamp(cx + Math.cos(ang) * targetDist, minX, maxX);
      e.y = clamp(cy + Math.sin(ang) * targetDist, minY, maxY);
      if (e.kind === "bouncer") {
        e.vx = Math.cos(ang) * e.speed;
        e.vy = Math.sin(ang) * e.speed;
      }
    }
  }

  function circleIntersectsAabb(cx, cy, cr, bx, by, hw, hh) {
    const closestX = clamp(cx, bx - hw, bx + hw);
    const closestY = clamp(cy, by - hh, by + hh);
    const dx = cx - closestX;
    const dy = cy - closestY;
    return dx * dx + dy * dy <= cr * cr;
  }

  function enemyHitsPlayer(e, p) {
    if (e.kind === "sweeper") {
      return circleIntersectsAabb(p.x, p.y, CONST.PLAYER_R, e.x, e.y, e.hw, e.hh);
    }
    const dx = e.x - p.x;
    const dy = e.y - p.y;
    const rr = CONST.PLAYER_R + e.r;
    return dx * dx + dy * dy <= rr * rr;
  }

  function enemyDistToPlayer(e, p) {
    if (e.kind === "sweeper") {
      const closestX = clamp(p.x, e.x - e.hw, e.x + e.hw);
      const closestY = clamp(p.y, e.y - e.hh, e.y + e.hh);
      return Math.hypot(p.x - closestX, p.y - closestY);
    }
    return Math.max(0, Math.hypot(e.x - p.x, e.y - p.y) - e.r);
  }

  function stepEnemies(state, dt, events, isAttract) {
    const minX = CONST.ARENA_LEFT + 14;
    const maxX = CONST.ARENA_RIGHT - 14;
    const minY = CONST.ARENA_TOP + 14;
    const maxY = CONST.ARENA_BOTTOM - 14;
    const moveDt = !isAttract && state.frzTimer > 0 ? dt * CONST.FRZ_SPEED_MULT : dt;

    for (let i = state.enemies.length - 1; i >= 0; i -= 1) {
      const e = state.enemies[i];
      if (e.grazeCd > 0) e.grazeCd = Math.max(0, e.grazeCd - dt);
      if (e.ricochetFlash > 0) e.ricochetFlash = Math.max(0, e.ricochetFlash - dt);

      if (e.state === "telegraph") {
        e.telegraphTimer -= dt;
        if (e.telegraphTimer <= 0) {
          e.state = "active";
          e.telegraphTimer = 0;
          if (events) events.push({ type: "enemy_spawn", id: e.id, kind: e.kind, x: e.x, y: e.y });
        }
        continue;
      }

      e.age += moveDt;
      if (e.kind === "sweeper") {
        e.x += e.vx * moveDt;
        if (isAttract) {
          if (e.dir > 0 && e.x > CONST.WIDTH + 24) e.x = -24;
          else if (e.dir < 0 && e.x < -24) e.x = CONST.WIDTH + 24;
        } else if (e.x < CONST.ARENA_LEFT - 26 || e.x > CONST.ARENA_RIGHT + 26 || e.age >= e.maxLife) {
          state.enemies.splice(i, 1);
        }
      } else if (e.kind === "bouncer") {
        e.x += e.vx * moveDt;
        e.y += e.vy * moveDt;
        let bounced = false;
        let bx = e.x;
        let by = e.y;
        let side = "";
        if (e.x < minX) {
          e.x = minX;
          e.vx = Math.abs(e.vx);
          bounced = true;
          bx = CONST.ARENA_LEFT;
          side = "left";
        } else if (e.x > maxX) {
          e.x = maxX;
          e.vx = -Math.abs(e.vx);
          bounced = true;
          bx = CONST.ARENA_RIGHT;
          side = "right";
        }
        if (e.y < minY) {
          e.y = minY;
          e.vy = Math.abs(e.vy);
          bounced = true;
          by = CONST.ARENA_TOP;
          side = "top";
        } else if (e.y > maxY) {
          e.y = maxY;
          e.vy = -Math.abs(e.vy);
          bounced = true;
          by = CONST.ARENA_BOTTOM;
          side = "bottom";
        }
        if (bounced) {
          e.bounces += 1;
          e.ricochetFlash = 0.095;
          if (events && !isAttract) {
            events.push({ type: "bouncer_wall", id: e.id, x: bx, y: by, side });
          }
        }
        if (!isAttract && (e.age >= e.maxLife || e.bounces >= ENEMY_SPECS.bouncer.maxBounces)) {
          if (events) events.push({ type: "enemy_expire", id: e.id, kind: e.kind, x: e.x, y: e.y });
          state.enemies.splice(i, 1);
        }
      } else if (e.kind === "seeker") {
        if (!isAttract) {
          const desired = Math.atan2(state.player.y - e.y, state.player.x - e.x);
          let diff = desired - e.angle;
          while (diff > Math.PI) diff -= Math.PI * 2;
          while (diff < -Math.PI) diff += Math.PI * 2;
          const maxTurn = ENEMY_SPECS.seeker.turnRate * moveDt;
          e.angle += clamp(diff, -maxTurn, maxTurn);
          e.vx = Math.cos(e.angle) * e.speed;
          e.vy = Math.sin(e.angle) * e.speed;
        }
        e.x = clamp(e.x + e.vx * moveDt, minX, maxX);
        e.y = clamp(e.y + e.vy * moveDt, minY, maxY);
        if (!isAttract && e.age >= e.maxLife) {
          if (events) events.push({ type: "enemy_expire", id: e.id, kind: e.kind, x: e.x, y: e.y });
          state.enemies.splice(i, 1);
        }
      }
    }
  }

  function stepFixed(state, input, dt, events) {
    if (state.phase === "title") {
      stepEnemies(state, dt, null, true);
      for (const c of state.collectibles) c.age += dt;
      return;
    }

    const pace = PACES[state.config.pace] || PACES.classic;

    if (state.phase === "respawn") {
      stepEnemies(state, dt, events, false);
      state.respawnTimer -= dt;
      if (state.respawnTimer <= 0) {
        state.respawnTimer = 0;
        pushEnemiesAway(state, CONST.CENTER_X, CONST.CENTER_Y, CONST.SANCTUARY_CLEAR_R, CONST.SANCTUARY_PUSH_R, true);
        state.player.x = CONST.CENTER_X;
        state.player.y = CONST.CENTER_Y;
        state.player.vx = 0;
        state.player.vy = 0;
        state.player.moving = false;
        state.player.blinkTimer = 0;
        state.player.invulnTimer = CONST.INVULN_RESPAWN_SEC;
        state.phase = "playing";
        events.push({ type: "respawn_done", x: state.player.x, y: state.player.y });
      }
      return;
    }

    if (state.phase !== "playing") return;

    state.elapsedSec += dt;
    const p = state.player;
    if (p.invulnTimer > 0) p.invulnTimer = Math.max(0, p.invulnTimer - dt);
    if (p.blinkCooldown > 0) p.blinkCooldown = Math.max(0, p.blinkCooldown - dt);
    if (state.comboDropCooldown > 0) state.comboDropCooldown = Math.max(0, state.comboDropCooldown - dt);

    // Tick active Hacker buffs
    if (state.magTimer > 0) {
      const prev = state.magTimer;
      state.magTimer = Math.max(0, state.magTimer - dt);
      if (prev > 0 && state.magTimer === 0) events.push({ type: "mag_end" });
    }
    if (state.frzTimer > 0) {
      const prev = state.frzTimer;
      state.frzTimer = Math.max(0, state.frzTimer - dt);
      if (prev > 0 && state.frzTimer === 0) events.push({ type: "frz_end" });
    }

    // Combo decay timer
    if (state.combo > 1) {
      state.comboTimer -= dt;
      if (state.comboTimer <= 0) {
        state.combo = 1;
        state.comboTimer = 0;
      }
    }

    // 1. Player 4-way movement & Phase Blink (`kill -9` Dash)
    let ax = clamp(Number(input.axisX) || 0, -1, 1);
    let ay = clamp(Number(input.axisY) || 0, -1, 1);
    const mag = Math.hypot(ax, ay);
    if (mag > 1) {
      ax /= mag;
      ay /= mag;
    }

    if ((input.blink || input.dash) && p.blinkTimer <= 0 && p.blinkCooldown <= 0) {
      let bdx = ax;
      let bdy = ay;
      const bmag = Math.hypot(bdx, bdy);
      if (bmag > 0.05) {
        bdx /= bmag;
        bdy /= bmag;
      } else {
        const rad = ((p.headingDeg - 90) * Math.PI) / 180;
        bdx = Math.cos(rad);
        bdy = Math.sin(rad);
      }
      p.blinkDx = bdx;
      p.blinkDy = bdy;
      p.blinkTimer = CONST.BLINK_DURATION_SEC;
      p.blinkCooldown = CONST.BLINK_COOLDOWN_SEC;
      state.blinkSeq += 1;
      events.push({ type: "blink_start", x: p.x, y: p.y, dx: bdx, dy: bdy });
    }

    if (p.blinkTimer > 0) {
      p.blinkTimer = Math.max(0, p.blinkTimer - dt);
      const bSpd = pace.playerSpeed * CONST.BLINK_SPEED_MULT;
      p.vx = p.blinkDx * bSpd;
      p.vy = p.blinkDy * bSpd;
      p.moving = true;
      const deg = (Math.atan2(p.blinkDy, p.blinkDx) * 180) / Math.PI + 90;
      p.headingDeg = Math.round(deg / 45) * 45;
      p.x = clamp(p.x + p.vx * dt, CONST.ARENA_LEFT + CONST.PLAYER_MARGIN, CONST.ARENA_RIGHT - CONST.PLAYER_MARGIN);
      p.y = clamp(p.y + p.vy * dt, CONST.ARENA_TOP + CONST.PLAYER_MARGIN, CONST.ARENA_BOTTOM - CONST.PLAYER_MARGIN);
      if (p.blinkTimer === 0) {
        p.invulnTimer = Math.max(p.invulnTimer, CONST.BLINK_POST_INVULN_SEC);
      }
    } else {
      p.vx = ax * pace.playerSpeed;
      p.vy = ay * pace.playerSpeed;
      p.moving = mag > 0.05;
      if (p.moving) {
        const deg = (Math.atan2(ay, ax) * 180) / Math.PI + 90;
        p.headingDeg = Math.round(deg / 45) * 45;
      }
      p.x = clamp(p.x + p.vx * dt, CONST.ARENA_LEFT + CONST.PLAYER_MARGIN, CONST.ARENA_RIGHT - CONST.PLAYER_MARGIN);
      p.y = clamp(p.y + p.vy * dt, CONST.ARENA_TOP + CONST.PLAYER_MARGIN, CONST.ARENA_BOTTOM - CONST.PLAYER_MARGIN);
    }

    // 2. Collectible & Tactical Drop timers, magnetism & collection
    const caps = tierCaps(state.tier);
    const relicCount = countByKind(state.collectibles, "relic");
    if (relicCount < caps.maxRelics) {
      state.relicSpawnTimer -= dt;
      if (state.relicSpawnTimer <= 0) {
        spawnCollectible(state, "relic", events);
        state.relicSpawnTimer = 0.45;
      }
    }

    state.artifactSpawnTimer -= dt;
    if (state.artifactSpawnTimer <= 0) {
      spawnCollectible(state, "artifact", events);
      state.artifactSpawnTimer = randRange(state, 11, 14);
    }

    if (state.tier >= 2 || state.lives === 1) {
      state.prismSpawnTimer -= dt;
      if (state.prismSpawnTimer <= 0) {
        spawnCollectible(state, "prism", events);
        state.prismSpawnTimer = state.lives === 1 ? randRange(state, 16, 20) : randRange(state, 22, 28);
      }
    }

    state.dropSpawnTimer -= dt;
    if (state.dropSpawnTimer <= 0) {
      spawnCollectible(state, chooseTacticalKind(state), events);
      state.dropSpawnTimer = randRange(state, CONST.DROP_MIN_INTERVAL_SEC, CONST.DROP_MAX_INTERVAL_SEC);
    }

    const activeMagR = state.magTimer > 0 ? CONST.MAG_RADIUS : CONST.MAGNET_R;
    const activeMagSpd = state.magTimer > 0 ? CONST.MAG_SPEED : CONST.MAGNET_SPEED;

    for (let i = state.collectibles.length - 1; i >= 0; i -= 1) {
      const c = state.collectibles[i];
      c.age += dt;
      if (c.maxLife > 0 && c.age >= c.maxLife) {
        state.collectibles.splice(i, 1);
        continue;
      }

      const dx = p.x - c.x;
      const dy = p.y - c.y;
      const d = Math.hypot(dx, dy);
      if (d > 1e-3 && d < activeMagR) {
        const pull = Math.min(d, activeMagSpd * dt);
        c.x += (dx / d) * pull;
        c.y += (dy / d) * pull;
      }

      const collectDist = CONST.PLAYER_PICKUP_R + c.r;
      if (dist(p.x, p.y, c.x, c.y) <= collectDist) {
        state.collectibles.splice(i, 1);
        state.collectedTotal += 1;
        state.comboTimer = pace.comboSec;
        // Every pickup refunds Phase Blink cooldown!
        p.blinkCooldown = Math.max(0, p.blinkCooldown - CONST.BLINK_REFUND_SEC);

        const spec = COLLECTIBLE_SPECS[c.kind];
        let awarded = recordScore(state, spec.baseScore * state.combo * pace.scoreMult);
        let overcharge = false;

        if (c.kind === "prism") {
          if (!p.shield) {
            p.shield = true;
          } else {
            overcharge = true;
            awarded += recordScore(state, CONST.OVERCHARGE_BONUS);
            pushEnemiesAway(state, p.x, p.y, 160, 185, true);
          }
        } else if (c.kind === "emp") {
          state.dropsCollected += 1;
          // Purge all active daemons within EMP_RADIUS -> convert into chained score shards
          const hits = [];
          for (let ei = state.enemies.length - 1; ei >= 0; ei -= 1) {
            const e = state.enemies[ei];
            if (e.state !== "active") continue;
            const ed = dist(e.x, e.y, c.x, c.y);
            if (ed <= CONST.EMP_RADIUS) {
              hits.push({ idx: ei, dist: ed, enemy: e });
            }
          }
          hits.sort((a, b) => a.dist - b.dist);
          const idxSet = new Set(hits.map((h) => h.idx));
          const destroyed = [];
          let totalEmpPts = 0;
          for (let k = 0; k < hits.length; k += 1) {
            const e = hits[k].enemy;
            const chain = k + 1;
            const pts = recordScore(state, CONST.EMP_SHARD_BASE * chain);
            totalEmpPts += pts;
            destroyed.push({ id: e.id, kind: e.kind, x: e.x, y: e.y, chain, points: pts });
          }
          for (let ei = state.enemies.length - 1; ei >= 0; ei -= 1) {
            if (idxSet.has(ei)) state.enemies.splice(ei, 1);
          }
          state.empKills += destroyed.length;
          events.push({
            type: "emp_blast",
            x: c.x,
            y: c.y,
            radius: CONST.EMP_RADIUS,
            count: destroyed.length,
            totalPoints: totalEmpPts,
            destroyed,
          });
        } else if (c.kind === "mag") {
          state.dropsCollected += 1;
          state.magTimer = CONST.MAG_DURATION_SEC;
          events.push({ type: "mag_start", x: c.x, y: c.y, duration: CONST.MAG_DURATION_SEC });
        } else if (c.kind === "frz") {
          state.dropsCollected += 1;
          state.frzTimer = CONST.FRZ_DURATION_SEC;
          events.push({ type: "frz_start", x: c.x, y: c.y, duration: CONST.FRZ_DURATION_SEC });
        }

        const usedCombo = state.combo;
        const prevCombo = state.combo;
        state.combo = Math.min(CONST.MAX_COMBO, state.combo + 1);
        if (state.combo > state.maxComboReached) state.maxComboReached = state.combo;

        events.push({
          type: "pickup",
          id: c.id,
          kind: c.kind,
          tactical: spec.tactical,
          x: c.x,
          y: c.y,
          points: awarded,
          combo: usedCombo,
          overcharge,
          shieldGranted: c.kind === "prism" && !overcharge,
        });

        // Combo milestone tactical drop when reaching MAX_COMBO
        if (prevCombo < CONST.MAX_COMBO && state.combo === CONST.MAX_COMBO && state.comboDropCooldown <= 0) {
          if (spawnCollectible(state, chooseTacticalKind(state), events)) {
            state.comboDropCooldown = CONST.DROP_COMBO_COOLDOWN_SEC;
          }
        }

        // Advance Tier progress (relics, artifacts, prisms)
        if (spec.tierCredit > 0) {
          state.tierProgress += spec.tierCredit;
          if (state.tierProgress >= state.tierGoal) {
            state.tier += 1;
            state.tierProgress -= state.tierGoal;
            state.tierGoal = tierQuota(state.tier);
            const bonus = recordScore(state, 250 * state.tier);
            state.tierStartScore = state.score;
            state.unlockedTier = Math.max(state.unlockedTier, Math.min(CONST.MAX_START_TIER, state.tier));
            events.push({
              type: "tier_up",
              tier: state.tier,
              bonus,
              checkpointScore: state.tierStartScore,
              unlockedTier: state.unlockedTier,
            });
            if (countByKind(state.collectibles, "artifact") === 0) {
              spawnCollectible(state, "artifact", events);
            }
          }
        }
      }
    }

    // 3. Enemy spawning & simulation
    state.enemySpawnTimer -= dt;
    if (state.enemySpawnTimer <= 0) {
      spawnEnemy(state, null, events);
      state.enemySpawnTimer = spawnInterval(state.tier, state.config.pace);
    }

    stepEnemies(state, dt, events, false);

    // 4. Collision, Phantom Blink Graze, & Near-Miss Graze checks against active enemies only
    const isBlinking = p.blinkTimer > 0;

    for (let i = state.enemies.length - 1; i >= 0; i -= 1) {
      const e = state.enemies[i];
      if (e.state !== "active") continue;

      if (isBlinking) {
        if (e.lastBlinkGrazeSeq !== state.blinkSeq) {
          const gap = enemyDistToPlayer(e, p);
          if (gap <= CONST.PHANTOM_GRAZE_R) {
            e.lastBlinkGrazeSeq = state.blinkSeq;
            state.grazeCount += 1;
            state.phantomGrazeCount += 1;
            const pts = recordScore(state, CONST.PHANTOM_GRAZE_POINTS);
            events.push({
              type: "phantom_graze",
              id: e.id,
              x: (p.x + e.x) * 0.5,
              y: (p.y + e.y) * 0.5,
              points: pts,
              phantom: true,
            });
          }
        }
        continue;
      }

      if (p.invulnTimer <= 0 && enemyHitsPlayer(e, p)) {
        if (p.shield) {
          p.shield = false;
          p.invulnTimer = CONST.INVULN_SHIELD_SEC;
          pushEnemiesAway(state, p.x, p.y, CONST.SHIELD_PUSH_R, CONST.SHIELD_PUSH_R + 12, true);
          events.push({ type: "shield_break", x: p.x, y: p.y });
          return;
        }

        state.lives -= 1;
        state.combo = 1;
        state.comboTimer = 0;

        if (state.lives <= 0) {
          state.lives = 0;
          state.phase = "game_over";
          events.push({
            type: "hit",
            x: p.x,
            y: p.y,
            livesLeft: 0,
            fatal: true,
          });
          events.push({
            type: "game_over",
            score: state.score,
            bestScore: state.bestScore,
            tier: state.tier,
            tierStartScore: state.tierStartScore,
            collected: state.collectedTotal,
            isNewBest: state.isNewBest,
          });
          return;
        }

        state.phase = "respawn";
        state.respawnTimer = CONST.RESPAWN_SEC;
        pushEnemiesAway(state, CONST.CENTER_X, CONST.CENTER_Y, CONST.SANCTUARY_CLEAR_R, CONST.SANCTUARY_PUSH_R, true);
        events.push({
          type: "hit",
          x: p.x,
          y: p.y,
          livesLeft: state.lives,
          fatal: false,
        });
        return;
      }

      // Near-miss Graze bonus (active enemy within GRAZE_R without hitting)
      if (p.invulnTimer <= 0 && e.grazeCd <= 0) {
        const gap = enemyDistToPlayer(e, p);
        if (gap > CONST.PLAYER_R && gap <= CONST.GRAZE_R) {
          e.grazeCd = CONST.GRAZE_COOLDOWN_SEC;
          state.grazeCount += 1;
          const pts = recordScore(state, CONST.GRAZE_POINTS);
          events.push({ type: "graze", x: (p.x + e.x) * 0.5, y: (p.y + e.y) * 0.5, points: pts, phantom: false });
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
    let blinkPending = Boolean(input.blink || input.dash);
    state.accumulator += dt;
    while (state.accumulator >= CONST.FIXED_DT) {
      state.accumulator -= CONST.FIXED_DT;
      stepFixed(state, blinkPending ? { ...input, blink: true } : { ...input, blink: false, dash: false }, CONST.FIXED_DT, events);
      blinkPending = false;
      if (state.phase === "paused" || state.phase === "game_over") {
        state.accumulator = 0;
        break;
      }
    }
    return events;
  }

  return Object.freeze({
    CONST,
    RAIL_YS,
    GATE_XS,
    PACES,
    LIVES_OPTIONS,
    COLLECTIBLE_SPECS,
    ENEMY_SPECS,
    tierQuota,
    tierCaps,
    speedScale,
    spawnInterval,
    modeBadge,
    bestKey,
    createInitialState,
    setConfig,
    startRun,
    continueTier,
    pauseGame,
    resumeGame,
    returnToTitle,
    spawnCollectible,
    spawnEnemy,
    step,
  });
});
