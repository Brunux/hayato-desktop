/* Snake // Root Worm — Phaser 3.90 Cyberdeck ASCII Renderer & FX
 *
 * Uses HayatoArcade (`_shared/hayato-arcade.js`) + SnakeLogic (`logic.js`).
 * Pre-bakes 6-pass PCB circuit-trace firewall boards once per sector (1 quad/frame),
 * renders seamless connected box-drawing body conduits (`═ ║ ╔ ╗ ╚ ╝`) with
 * smooth 60 FPS sub-cell head/tail interpolation, digestion pulse waves,
 * directional open-fang lunge, [0DAY] radial decay ring, [TRIM]/[SLW]/[GHOST]
 * exploit chips, flanking Cyberdeck telemetry bays, live KERNEL_LOG, and
 * Phaser 3.90 HA.fx bloom/glow/shine/ring polish (zero raw hex, <= 4 focal FX).
 */
(() => {
  "use strict";

  const HA = window.HayatoArcade;
  const Logic = window.SnakeLogic;
  const C = Logic.CONST;

  const PREFS_KEY = "hayato.arcade.snake.prefs";
  const UNLOCKED_KEY = "hayato.arcade.snake.unlockedSector";

  const TITLE_ASCII = [
    "╔═══ ╔╗ ╔╗ ╔══╗ ╔╗╔═ ╔═══",
    "╚══╗ ║╚╗║║ ╠══╣ ╠╩╗  ╠══ ",
    "═══╝ ╩ ╚═╝ ╩  ╩ ╩ ╚═ ╚═══",
  ].join("\n");

  const LEFT_BAY = Object.freeze({ x: 12, y: 43, w: 108, h: 494, cx: 66 });
  const RIGHT_BAY = Object.freeze({ x: 840, y: 43, w: 108, h: 494, cx: 894 });
  const TOP_STRIP = Object.freeze({ x: 12, y: 6, w: 936, h: 26, cy: 19 });
  const BOT_STRIP = Object.freeze({ x: 12, y: 548, w: 936, h: 26, cy: 561 });

  const HEAD_DIRS = Object.freeze({
    right: { rad: 0, tip: "►", fang: "<" },
    down: { rad: Math.PI * 0.5, tip: "▼", fang: "^" },
    left: { rad: Math.PI, tip: "◄", fang: ">" },
    up: { rad: -Math.PI * 0.5, tip: "▲", fang: "v" },
  });

  const TAIL_DIRS = Object.freeze({
    right: { rad: 0, tip: "►" },
    down: { rad: Math.PI * 0.5, tip: "▼" },
    left: { rad: Math.PI, tip: "◄" },
    up: { rad: -Math.PI * 0.5, tip: "▲" },
  });

  const PIPE_SPECS = Object.freeze({
    h: { n: 0, s: 0, w: 1, e: 1, ch: "═" },
    v: { n: 1, s: 1, w: 0, e: 0, ch: "║" },
    ne: { n: 1, s: 0, w: 0, e: 1, ch: "╚" },
    nw: { n: 1, s: 0, w: 1, e: 0, ch: "╝" },
    se: { n: 0, s: 1, w: 0, e: 1, ch: "╔" },
    sw: { n: 0, s: 1, w: 1, e: 0, ch: "╗" },
  });

  const DIR_ARROWS = Object.freeze({ up: "▲", down: "▼", left: "◄", right: "►" });

  function loadUnlockedSector() {
    try {
      const n = Number(localStorage.getItem(UNLOCKED_KEY) || "1");
      return Number.isFinite(n) ? Math.max(1, Math.min(C.MAX_START_SECTOR, Math.floor(n))) : 1;
    } catch (_) {
      return 1;
    }
  }

  function saveUnlockedSector(sec) {
    const clean = Math.max(1, Math.min(C.MAX_START_SECTOR, Math.floor(Number(sec) || 1)));
    try {
      localStorage.setItem(UNLOCKED_KEY, String(clean));
    } catch (_) {
      /* ignore */
    }
    return clean;
  }

  function loadPrefs() {
    const unlocked = loadUnlockedSector();
    try {
      const raw = JSON.parse(localStorage.getItem(PREFS_KEY) || "{}");
      return {
        mode: Logic.MODES[raw.mode] ? raw.mode : "sectors",
        walls: Logic.WALL_MODES[raw.walls] ? raw.walls : "solid",
        mod: Logic.MODS[raw.mod] ? raw.mod : "hack",
        cap: Logic.CAPS[raw.cap] ? raw.cap : "fast",
        startSector: Math.max(1, Math.min(unlocked, Math.floor(Number(raw.startSector) || 1))),
      };
    } catch (_) {
      return { mode: "sectors", walls: "solid", mod: "hack", cap: "fast", startSector: 1 };
    }
  }

  function savePrefs(cfg) {
    try {
      localStorage.setItem(PREFS_KEY, JSON.stringify(cfg));
    } catch (_) {
      /* ignore */
    }
  }

  function formatScore(n) {
    return String(Math.max(0, Math.floor(n || 0))).padStart(5, "0");
  }

  function formatSector(s) {
    return String(Math.max(1, Math.floor(s || 1))).padStart(2, "0");
  }

  function asciiBar(frac, slots = 8) {
    const filled = Math.max(0, Math.min(slots, Math.round(frac * slots)));
    return `[${"█".repeat(filled)}${"░".repeat(slots - filled)}]`;
  }

  function rgbaCss(col, alpha) {
    return `rgba(${col.rgb.r}, ${col.rgb.g}, ${col.rgb.b}, ${alpha})`;
  }

  function drawChipPath(ctx, x, y, w, h, c = 4) {
    ctx.beginPath();
    ctx.moveTo(x + c, y);
    ctx.lineTo(x + w - c, y);
    ctx.lineTo(x + w, y + c);
    ctx.lineTo(x + w, y + h - c);
    ctx.lineTo(x + w - c, y + h);
    ctx.lineTo(x + c, y + h);
    ctx.lineTo(x, y + h - c);
    ctx.lineTo(x, y + c);
    ctx.closePath();
  }

  function wrapDelta(diff, size) {
    if (diff > 1) return -1;
    if (diff < -1) return 1;
    return diff;
  }

  function resolvePipeShape(prev, cur, next) {
    const d1x = wrapDelta(prev.c - cur.c, C.COLS);
    const d1y = wrapDelta(prev.r - cur.r, C.ROWS);
    const d2x = wrapDelta(next.c - cur.c, C.COLS);
    const d2y = wrapDelta(next.r - cur.r, C.ROWS);
    const n = d1y < 0 || d2y < 0;
    const s = d1y > 0 || d2y > 0;
    const w = d1x < 0 || d2x < 0;
    const e = d1x > 0 || d2x > 0;
    if (w && e) return "h";
    if (n && s) return "v";
    if (n && e) return "ne";
    if (n && w) return "nw";
    if (s && e) return "se";
    if (s && w) return "sw";
    return Math.abs(d1x) + Math.abs(d2x) > 0 ? "h" : "v";
  }

  function resolveTailOutDir(prev, tail) {
    const dx = wrapDelta(tail.c - prev.c, C.COLS);
    const dy = wrapDelta(tail.r - prev.r, C.ROWS);
    if (dx > 0) return "right";
    if (dx < 0) return "left";
    if (dy > 0) return "down";
    return "up";
  }

  const theme = HA.resolveTheme();
  const audio = HA.createAudio();
  const input = HA.createInput(audio);

  const sfx = {
    turnParity: 0,
    turn() {
      const f = this.turnParity ? 320 : 280;
      this.turnParity = 1 - this.turnParity;
      audio.tone({ wave: "square", freq: f, freqEnd: f * 0.76, duration: 0.016, gain: 0.14 });
    },
    eat(combo = 1) {
      const semi = Math.min(12, Math.max(0, combo - 1));
      const base = 330 * Math.pow(2, semi / 12);
      audio.tone({ wave: "triangle", freq: base, freqEnd: base * 1.24, duration: 0.065, gain: 0.54 });
      audio.tone({ wave: "sine", freq: base * 1.5, duration: 0.05, gain: 0.26, delay: 0.025 });
    },
    zeroDay() {
      [523.25, 659.25, 783.99, 1046.5].forEach((f, i) => {
        audio.tone({ wave: "triangle", freq: f, duration: 0.095, gain: 0.6, delay: i * 0.048 });
      });
      audio.tone({ wave: "square", freq: 1046.5, freqEnd: 1318.5, duration: 0.11, gain: 0.24, delay: 0.16 });
    },
    boostHum(chargeNorm = 1) {
      const f = 96 + (1 - Math.min(1, chargeNorm)) * 54;
      audio.tone({ wave: "sawtooth", freq: f, freqEnd: f * 1.06, duration: 0.042, gain: 0.11 });
    },
    exploit(kind) {
      if (kind === "trim") {
        audio.tone({ wave: "square", freq: 680, freqEnd: 240, duration: 0.08, gain: 0.36 });
        audio.tone({ wave: "triangle", freq: 520, freqEnd: 180, duration: 0.09, gain: 0.4, delay: 0.045 });
      } else if (kind === "slw") {
        audio.tone({ wave: "sine", freq: 580, freqEnd: 260, duration: 0.16, gain: 0.46 });
        audio.tone({ wave: "triangle", freq: 440, freqEnd: 220, duration: 0.18, gain: 0.32, delay: 0.05 });
      } else {
        audio.tone({ wave: "sine", freq: 440, freqEnd: 880, duration: 0.14, gain: 0.42 });
        audio.tone({ wave: "sine", freq: 660, freqEnd: 990, duration: 0.16, gain: 0.32, delay: 0.05 });
      }
    },
    warp() {
      audio.tone({ wave: "sine", freq: 340, freqEnd: 860, duration: 0.08, gain: 0.25 });
    },
    sectorClear() {
      [523.25, 659.25, 783.99, 1046.5, 1318.5].forEach((f, i) => {
        audio.tone({ wave: "triangle", freq: f, duration: 0.1, gain: 0.6, delay: i * 0.062 });
      });
    },
    crash() {
      audio.tone({ wave: "sawtooth", freq: 220, freqEnd: 62, duration: 0.26, gain: 0.58 });
      audio.tone({ wave: "square", freq: 145, freqEnd: 48, duration: 0.3, gain: 0.44, delay: 0.04 });
      audio.tone({ wave: "sawtooth", freq: 110, freqEnd: 52, duration: 0.14, gain: 0.36, delay: 0.14 });
    },
  };

  const TITLE_KEYS = [
    { key: "↑/↓", label: "Row" },
    { key: "←/→", label: "Pick" },
    { key: "Space", label: "Start" },
    { key: "M", label: "Sound", optional: true },
  ];
  const PLAY_KEYS_HACK = [
    { key: "WASD/Arrows", label: "Steer" },
    { key: "Hold Space", label: "Overclock" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
    { key: "M", label: "Sound", optional: true },
  ];
  const PLAY_KEYS_PURE = [
    { key: "WASD/Arrows", label: "Steer" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
    { key: "M", label: "Sound", optional: true },
  ];

  const initPrefs = loadPrefs();
  const initBest = HA.storage.getBest(Logic.bestKey(initPrefs));

  const shell = HA.createShell({
    title: "ROOT WORM",
    kpis: [
      { id: "score", label: "SCORE", short: "SCR", initial: "00000" },
      { id: "speed", label: "SPEED", short: "SPD", initial: `${Logic.CAPS[initPrefs.cap].baseTps.toFixed(1)}` },
      { id: "best", label: "BEST", short: "HI", initial: formatScore(initBest) },
    ],
    keys: TITLE_KEYS,
    onToggleMute: () => {
      audio.toggleMute();
      shell.setHud({ muted: audio.isMuted() });
    },
  });

  const STAGE_WALL_ROLES = [theme.accent, theme.accentAlt, theme.ok, theme.warn, theme.danger];

  function bakeChrome(scene) {
    HA.ascii.bakeCanvasTexture(scene, "bg:chrome", C.WIDTH, C.HEIGHT, (ctx, w, h) => {
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(0, 0, w, h);

      // Outer Cyberdeck chassis
      ctx.fillStyle = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.44 : 0.42).css;
      HA.ascii.drawRoundedRect(ctx, 4, 4, w - 8, h - 8, 6);
      ctx.fill();
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      HA.ascii.drawRoundedRect(ctx, 4, 4, w - 8, h - 8, 6);
      ctx.stroke();

      // Top & bottom telemetry strips
      ctx.fillStyle = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.7 : 0.58).css;
      HA.ascii.drawRoundedRect(ctx, TOP_STRIP.x, TOP_STRIP.y, TOP_STRIP.w, TOP_STRIP.h, 4);
      ctx.fill();
      HA.ascii.drawRoundedRect(ctx, BOT_STRIP.x, BOT_STRIP.y, BOT_STRIP.w, BOT_STRIP.h, 4);
      ctx.fill();
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1;
      HA.ascii.drawRoundedRect(ctx, TOP_STRIP.x, TOP_STRIP.y, TOP_STRIP.w, TOP_STRIP.h, 4);
      ctx.stroke();
      HA.ascii.drawRoundedRect(ctx, BOT_STRIP.x, BOT_STRIP.y, BOT_STRIP.w, BOT_STRIP.h, 4);
      ctx.stroke();

      // Flanking bays
      for (const bay of [LEFT_BAY, RIGHT_BAY]) {
        ctx.fillStyle = theme.bg.css;
        HA.ascii.drawRoundedRect(ctx, bay.x, bay.y, bay.w, bay.h, 4);
        ctx.fill();
        ctx.strokeStyle = theme.border.css;
        ctx.lineWidth = 1.4;
        HA.ascii.drawRoundedRect(ctx, bay.x, bay.y, bay.w, bay.h, 4);
        ctx.stroke();

        // Section dividers
        ctx.strokeStyle = theme.border.css;
        ctx.globalAlpha = 0.55;
        ctx.lineWidth = 1;
        for (const dy of [28, 152, 276, 386]) {
          ctx.beginPath();
          ctx.moveTo(bay.x + 8, bay.y + dy);
          ctx.lineTo(bay.x + bay.w - 8, bay.y + dy);
          ctx.stroke();
        }
        ctx.globalAlpha = 1;
      }

      // Playfield well frame + Cyan L-brackets
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.6;
      ctx.strokeRect(C.PLAY_LEFT - 1, C.PLAY_TOP - 1, C.PLAY_W + 2, C.PLAY_H + 2);

      const lx = C.PLAY_LEFT - 2;
      const rx = C.PLAY_LEFT + C.PLAY_W + 2;
      const ty = C.PLAY_TOP - 2;
      const by = C.PLAY_TOP + C.PLAY_H + 2;
      const leg = 14;
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 2.2;
      ctx.beginPath();
      ctx.moveTo(lx, ty + leg); ctx.lineTo(lx, ty); ctx.lineTo(lx + leg, ty);
      ctx.moveTo(rx - leg, ty); ctx.lineTo(rx, ty); ctx.lineTo(rx, ty + leg);
      ctx.moveTo(lx, by - leg); ctx.lineTo(lx, by); ctx.lineTo(lx + leg, by);
      ctx.moveTo(rx - leg, by); ctx.lineTo(rx, by); ctx.lineTo(rx, by - leg);
      ctx.stroke();

      // Corner rivets
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      for (const [rxp, ryp] of [[22, TOP_STRIP.cy], [938, TOP_STRIP.cy], [22, BOT_STRIP.cy], [938, BOT_STRIP.cy]]) {
        ctx.fillText("◆", rxp, ryp + 0.5);
      }

      // Embedded hex coordinate ticks along outer playfield lip
      ctx.font = `700 7.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.muted.css;
      ctx.globalAlpha = 0.65;
      for (let col = 0; col < C.COLS; col += 4) {
        const label = `0x${col.toString(16).toUpperCase().padStart(2, "0")}`;
        ctx.fillText(label, C.PLAY_LEFT + (col + 0.5) * C.TILE, C.PLAY_TOP - 6);
      }
      ctx.globalAlpha = 1;
    });
  }

  function bakeArena(scene, sectorId, wallsMode, isFlash) {
    const key = `bg:arena:${sectorId}:${wallsMode}:${isFlash ? "1" : "0"}`;
    if (scene.textures.exists(key)) return key;

    const def = Logic.SECTORS[sectorId % Logic.SECTORS.length];
    const board = Logic.parseBoard(def);
    const T = C.TILE;
    const baseRole = STAGE_WALL_ROLES[sectorId % STAGE_WALL_ROLES.length];
    const wallRole = isFlash ? theme.ok : baseRole;
    const strokeW = theme.isLight ? 2.1 : 1.75;

    HA.ascii.bakeCanvasTexture(scene, key, C.PLAY_W, C.PLAY_H, (ctx, w, h) => {
      // Pass 1: Circuit floor + center dot grid + 4-tile alignment crosshairs
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(0, 0, w, h);

      ctx.fillStyle = theme.gridDot.css;
      ctx.globalAlpha = theme.isLight ? 0.34 : 0.25;
      for (let r = 0; r < C.ROWS; r += 1) {
        for (let c = 0; c < C.COLS; c += 1) {
          if (board.walls[r][c]) continue;
          ctx.fillRect(c * T + T * 0.5 - 1, r * T + T * 0.5 - 1, 2, 2);
        }
      }
      ctx.font = `700 8px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.border.css;
      ctx.globalAlpha = 0.24;
      for (let r = 3; r < C.ROWS - 1; r += 4) {
        for (let c = 3; c < C.COLS - 1; c += 4) {
          if (!board.walls[r][c]) ctx.fillText("+", c * T + T * 0.5, r * T + T * 0.5 + 0.5);
        }
      }
      ctx.globalAlpha = 1;

      const hasW = (c, r) => c >= 0 && c < C.COLS && r >= 0 && r < C.ROWS && board.walls[r][c];

      // Pass 2: Connected wall substrate
      ctx.fillStyle = theme.fill(wallRole).css;
      for (let r = 0; r < C.ROWS; r += 1) {
        for (let c = 0; c < C.COLS; c += 1) {
          if (!board.walls[r][c]) continue;
          const n = hasW(c, r - 1);
          const s = hasW(c, r + 1);
          const l = hasW(c - 1, r);
          const ri = hasW(c + 1, r);
          const x0 = c * T + (l ? 0 : 2);
          const y0 = r * T + (n ? 0 : 2);
          const x1 = (c + 1) * T - (ri ? 0 : 2);
          const y1 = (r + 1) * T - (s ? 0 : 2);
          HA.ascii.drawRoundedRect(ctx, x0, y0, x1 - x0, y1 - y0, !n && !s && !l && !ri ? 5 : 2.5);
          ctx.fill();
        }
      }

      // Pass 3: Color-blind-safe ASCII firewall glyph stamp
      ctx.font = `800 8.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = wallRole.css;
      ctx.globalAlpha = theme.isLight ? 0.2 : 0.26;
      for (let r = 0; r < C.ROWS; r += 1) {
        for (let c = 0; c < C.COLS; c += 1) {
          if (!board.walls[r][c]) continue;
          const n = hasW(c, r - 1);
          const s = hasW(c, r + 1);
          const l = hasW(c - 1, r);
          const ri = hasW(c + 1, r);
          let ch = "▓";
          if ((l || ri) && !n && !s) ch = "═";
          else if ((n || s) && !l && !ri) ch = "║";
          else if (!n || !s || !l || !ri) ch = "╬";
          ctx.fillText(ch, c * T + T * 0.5, r * T + T * 0.5 + 0.5);
        }
      }
      ctx.globalAlpha = 1;

      // Pass 4: Double-bevel exposed PCB rails
      const drawEdges = (inset, lw, css, alpha, blur) => {
        ctx.save();
        ctx.strokeStyle = css;
        ctx.lineWidth = lw;
        ctx.globalAlpha = alpha;
        ctx.lineCap = "square";
        if (blur > 0) {
          ctx.shadowColor = css;
          ctx.shadowBlur = blur;
        }
        ctx.beginPath();
        for (let r = 0; r < C.ROWS; r += 1) {
          for (let c = 0; c < C.COLS; c += 1) {
            if (!board.walls[r][c]) continue;
            const n = hasW(c, r - 1);
            const s = hasW(c, r + 1);
            const l = hasW(c - 1, r);
            const ri = hasW(c + 1, r);
            const x = c * T;
            const y = r * T;
            if (!n) { ctx.moveTo(x + (l ? 0 : inset), y + inset); ctx.lineTo(x + T - (ri ? 0 : inset), y + inset); }
            if (!s) { ctx.moveTo(x + (l ? 0 : inset), y + T - inset); ctx.lineTo(x + T - (ri ? 0 : inset), y + T - inset); }
            if (!l) { ctx.moveTo(x + inset, y + (n ? 0 : inset)); ctx.lineTo(x + inset, y + T - (s ? 0 : inset)); }
            if (!ri) { ctx.moveTo(x + T - inset, y + (n ? 0 : inset)); ctx.lineTo(x + T - inset, y + T - (s ? 0 : inset)); }
          }
        }
        ctx.stroke();
        ctx.restore();
      };
      drawEdges(2.5, strokeW, wallRole.css, 0.95, theme.isLight ? 0 : theme.glowBlur * 0.55);
      drawEdges(5.2, 0.85, theme.mix(wallRole, theme.ink, 0.35).css, 0.44, 0);

      // Pass 5: Convex corner solder nodes
      ctx.fillStyle = theme.accentAlt.css;
      ctx.globalAlpha = 0.78;
      for (let r = 0; r < C.ROWS; r += 1) {
        for (let c = 0; c < C.COLS; c += 1) {
          if (!board.walls[r][c]) continue;
          const n = hasW(c, r - 1);
          const s = hasW(c, r + 1);
          const l = hasW(c - 1, r);
          const ri = hasW(c + 1, r);
          const x = c * T;
          const y = r * T;
          if (!n && !l) ctx.fillRect(x + 2, y + 2, 2, 2);
          if (!n && !ri) ctx.fillRect(x + T - 4, y + 2, 2, 2);
          if (!s && !l) ctx.fillRect(x + 2, y + T - 4, 2, 2);
          if (!s && !ri) ctx.fillRect(x + T - 4, y + T - 4, 2, 2);
        }
      }
      ctx.globalAlpha = 1;

      // Pass 6: Perimeter wall-mode signifier (SOLID double rail vs WRAP dashed portal chevrons)
      if (wallsMode === "wrap") {
        ctx.save();
        ctx.strokeStyle = theme.accentAlt.css;
        ctx.lineWidth = 1.5;
        ctx.globalAlpha = 0.55;
        ctx.setLineDash([8, 6]);
        ctx.strokeRect(1.5, 1.5, w - 3, h - 3);
        ctx.setLineDash([]);
        ctx.font = `800 8.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.accentAlt.css;
        ctx.globalAlpha = 0.7;
        for (let r = 2; r < C.ROWS - 1; r += 3) {
          const py = (r + 0.5) * T + 0.5;
          ctx.fillText("◄", 6, py);
          ctx.fillText("►", w - 6, py);
        }
        for (let c = 3; c < C.COLS - 1; c += 4) {
          const px = (c + 0.5) * T;
          ctx.fillText("▲", px, 7);
          ctx.fillText("▼", px, h - 6);
        }
        ctx.restore();
      } else {
        ctx.strokeStyle = wallRole.css;
        ctx.lineWidth = 2;
        ctx.strokeRect(1.5, 1.5, w - 3, h - 3);
        ctx.strokeStyle = theme.danger.css;
        ctx.globalAlpha = 0.42;
        ctx.lineWidth = 0.9;
        ctx.strokeRect(4, 4, w - 8, h - 8);
        ctx.globalAlpha = 1;
      }
    });

    return key;
  }

  function bakeSnakeHead(scene, stateName, dirName) {
    const isOpen = stateName.endsWith("open");
    const isBoost = stateName.startsWith("boost");
    const isGhost = stateName.startsWith("ghost");
    const role = isGhost ? theme.accentAlt : isBoost ? theme.warn : theme.ok;
    const fillCol = isGhost
      ? rgbaCss(role, theme.isLight ? 0.12 : 0.18)
      : theme.mix(theme.surface, role, theme.isLight ? 0.26 : 0.36).css;
    const strokeW = theme.isLight ? 2.1 : 1.7;
    const spec = HEAD_DIRS[dirName];

    HA.ascii.bakeCanvasTexture(scene, `head:${stateName}:${dirName}`, 30, 30, (ctx) => {
      ctx.save();
      ctx.translate(15, 15);
      ctx.rotate(spec.rad);

      if (!theme.isLight) {
        ctx.fillStyle = role.css;
        ctx.globalAlpha = isBoost ? 0.26 : 0.16;
        ctx.beginPath();
        ctx.arc(1, 0, isBoost ? 13.5 : 12, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = 1;
      }

      ctx.fillStyle = fillCol;
      ctx.strokeStyle = role.css;
      ctx.lineWidth = strokeW;
      if (isGhost) ctx.setLineDash([4, 2]);
      ctx.beginPath();
      ctx.moveTo(-13, -9.5);
      ctx.lineTo(3, -9.5);
      if (isOpen) {
        ctx.lineTo(12.5, -6.5);
        ctx.lineTo(12.5, -3);
        ctx.lineTo(4.5, 0);
        ctx.lineTo(12.5, 3);
        ctx.lineTo(12.5, 6.5);
      } else {
        ctx.lineTo(12.5, -4.8);
        ctx.lineTo(12.5, 4.8);
      }
      ctx.lineTo(3, 9.5);
      ctx.lineTo(-13, 9.5);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();
      ctx.setLineDash([]);

      // Rear spine connector rail
      ctx.strokeStyle = isBoost ? theme.danger.css : theme.mix(role, theme.accentAlt, 0.45).css;
      ctx.lineWidth = 1.3;
      ctx.beginPath();
      ctx.moveTo(-13, 0);
      ctx.lineTo(-4, 0);
      ctx.stroke();

      if (isBoost) {
        ctx.font = `800 6.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.danger.css;
        ctx.fillText(">>", -9, 0.5);
      } else if (isGhost) {
        ctx.font = `700 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = role.css;
        ctx.globalAlpha = 0.48;
        ctx.fillText("░", -6.5, 0.5);
        ctx.globalAlpha = 1;
      }

      // Twin brow visor optics
      const eyeGlyph = isGhost ? "▫" : isBoost ? "◆" : "◉";
      ctx.font = `800 7px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText(eyeGlyph, 0.5, -4.8);
      ctx.fillText(eyeGlyph, 0.5, 4.8);
      ctx.restore();

      // Upright snout chevron/fang
      const dx = dirName === "right" ? 8.5 : dirName === "left" ? -8.5 : 0;
      const dy = dirName === "down" ? 8.5 : dirName === "up" ? -8.5 : 0;
      ctx.font = `800 ${isOpen ? 9 : 7.5}px ${HA.FONT_STACK}`;
      ctx.fillStyle = isOpen ? theme.ink.css : theme.accentAlt.css;
      ctx.fillText(isOpen ? spec.fang : spec.tip, 15 + dx, 15.5 + dy);
    });
  }

  function bakePipeSegment(scene, stateName, shape) {
    const T = C.TILE;
    const mid = T * 0.5;
    const p = PIPE_SPECS[shape];
    const isPulse = stateName === "pulse";
    const isBoost = stateName === "boost";
    const isGhost = stateName === "ghost";
    const pad = isPulse ? 2.2 : 3.6;
    const role = isGhost ? theme.accentAlt : isPulse ? theme.accentAlt : isBoost ? theme.warn : theme.ok;
    const strokeW = theme.isLight ? 1.95 : 1.6;

    HA.ascii.bakeCanvasTexture(scene, `seg:${stateName}:${shape}`, T, T, (ctx) => {
      ctx.fillStyle = isGhost
        ? rgbaCss(role, theme.isLight ? 0.1 : 0.16)
        : theme.fill(role).css;
      ctx.fillRect(pad, pad, T - pad * 2, T - pad * 2);
      if (p.n) ctx.fillRect(pad, 0, T - pad * 2, pad + 1);
      if (p.s) ctx.fillRect(pad, T - pad - 1, T - pad * 2, pad + 1);
      if (p.w) ctx.fillRect(0, pad, pad + 1, T - pad * 2);
      if (p.e) ctx.fillRect(T - pad - 1, pad, pad + 1, T - pad * 2);

      // Outer jacket rails on non-connected boundaries + inner corner notches
      ctx.save();
      ctx.strokeStyle = role.css;
      ctx.lineWidth = strokeW;
      ctx.lineCap = "square";
      if (isGhost) ctx.setLineDash([3, 3]);
      ctx.beginPath();
      if (!p.n) { ctx.moveTo(p.w ? 0 : pad, pad); ctx.lineTo(p.e ? T : T - pad, pad); }
      if (!p.s) { ctx.moveTo(p.w ? 0 : pad, T - pad); ctx.lineTo(p.e ? T : T - pad, T - pad); }
      if (!p.w) { ctx.moveTo(pad, p.n ? 0 : pad); ctx.lineTo(pad, p.s ? T : T - pad); }
      if (!p.e) { ctx.moveTo(T - pad, p.n ? 0 : pad); ctx.lineTo(T - pad, p.s ? T : T - pad); }
      if (p.n && p.e) { ctx.moveTo(T - pad, 0); ctx.lineTo(T - pad, pad); ctx.lineTo(T, pad); }
      if (p.n && p.w) { ctx.moveTo(pad, 0); ctx.lineTo(pad, pad); ctx.lineTo(0, pad); }
      if (p.s && p.e) { ctx.moveTo(T - pad, T); ctx.lineTo(T - pad, T - pad); ctx.lineTo(T, T - pad); }
      if (p.s && p.w) { ctx.moveTo(pad, T); ctx.lineTo(pad, T - pad); ctx.lineTo(0, T - pad); }
      ctx.stroke();
      ctx.restore();

      // Centerline data-bus trace
      ctx.strokeStyle = isBoost ? theme.danger.css : theme.mix(role, theme.ink, 0.25).css;
      ctx.globalAlpha = isGhost ? 0.42 : 0.55;
      ctx.lineWidth = 1.1;
      ctx.beginPath();
      if (p.n) { ctx.moveTo(mid, 0); ctx.lineTo(mid, mid); }
      if (p.s) { ctx.moveTo(mid, T); ctx.lineTo(mid, mid); }
      if (p.w) { ctx.moveTo(0, mid); ctx.lineTo(mid, mid); }
      if (p.e) { ctx.moveTo(T, mid); ctx.lineTo(mid, mid); }
      ctx.stroke();
      ctx.globalAlpha = 1;

      if (isPulse) {
        ctx.font = `800 10.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText("◆", mid, mid + 0.5);
      } else if (isGhost) {
        ctx.font = `700 8.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = role.css;
        ctx.globalAlpha = 0.72;
        ctx.fillText("░", mid, mid + 0.5);
        ctx.globalAlpha = 1;
      } else {
        ctx.font = `800 9.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = isBoost ? theme.ink.css : theme.mix(role, theme.ink, 0.45).css;
        ctx.fillText(p.ch, mid, mid + 0.5);
      }

      if (shape !== "h" && shape !== "v") {
        ctx.fillStyle = theme.accentAlt.css;
        ctx.globalAlpha = 0.85;
        const vx = !p.w ? pad + 1.5 : T - pad - 3.5;
        const vy = !p.n ? pad + 1.5 : T - pad - 3.5;
        ctx.fillRect(vx, vy, 2, 2);
        ctx.globalAlpha = 1;
      }
    });
  }

  function bakeTailCap(scene, stateName, dirName) {
    const T = C.TILE;
    const mid = T * 0.5;
    const isBoost = stateName === "boost";
    const isGhost = stateName === "ghost";
    const role = isGhost ? theme.accentAlt : isBoost ? theme.warn : theme.ok;
    const spec = TAIL_DIRS[dirName];
    const pad = 3.6;
    const strokeW = theme.isLight ? 1.95 : 1.6;

    HA.ascii.bakeCanvasTexture(scene, `tail:${stateName}:${dirName}`, T, T, (ctx) => {
      ctx.save();
      ctx.translate(mid, mid);
      ctx.rotate(spec.rad);
      ctx.fillStyle = isGhost
        ? rgbaCss(role, theme.isLight ? 0.1 : 0.16)
        : theme.fill(role).css;
      ctx.strokeStyle = theme.mix(role, theme.muted, 0.2).css;
      ctx.lineWidth = strokeW;
      if (isGhost) ctx.setLineDash([3, 2]);
      ctx.beginPath();
      ctx.moveTo(-mid, -(mid - pad));
      ctx.lineTo(4, -2.5);
      ctx.lineTo(4, 2.5);
      ctx.lineTo(-mid, mid - pad);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.restore();

      const dx = dirName === "right" ? 7.5 : dirName === "left" ? -7.5 : 0;
      const dy = dirName === "down" ? 7.5 : dirName === "up" ? -7.5 : 0;
      ctx.font = `800 7.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.mix(role, theme.muted, 0.25).css;
      ctx.fillText(spec.tip, mid + dx, mid + 0.5 + dy);
    });
  }

  function bakeAllSprites(scene) {
    const strokeW = theme.isLight ? 2.0 : 1.7;

    // 1. Heads (6 states x 4 dirs) + 4 crash frames
    for (const st of ["norm", "open", "boost", "boost_open", "ghost", "ghost_open"]) {
      for (const dir of Logic.DIR_ORDER) bakeSnakeHead(scene, st, dir);
    }

    const crashSpecs = [
      (ctx) => {
        ctx.strokeStyle = theme.danger.css;
        ctx.lineWidth = 2.2;
        ctx.beginPath();
        ctx.arc(17, 17, 10.5, 0.4, Math.PI * 1.8);
        ctx.stroke();
        ctx.font = `800 10px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.warn.css;
        ctx.fillText("[!]", 17, 17.5);
      },
      (ctx) => {
        ctx.strokeStyle = theme.danger.css;
        ctx.lineWidth = 1.8;
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        ctx.arc(17, 17, 12, 0, Math.PI * 2);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.font = `800 10px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.danger.css;
        ctx.fillText("▒×▒", 17, 17.5);
      },
      (ctx) => {
        ctx.font = `800 9px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.danger.css;
        ctx.fillText("┌", 8, 9);
        ctx.fillText("┐", 26, 9);
        ctx.fillText("└", 8, 26);
        ctx.fillText("┘", 26, 26);
        ctx.fillStyle = theme.ink.css;
        ctx.fillText("×", 17, 17.5);
      },
      (ctx) => {
        ctx.font = `800 9px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.warn.css;
        ctx.fillText("*", 7, 10);
        ctx.fillText("+", 27, 25);
        ctx.fillStyle = theme.danger.css;
        ctx.fillText("+", 26, 10);
        ctx.fillText("*", 8, 25);
        ctx.fillStyle = theme.ink.css;
        ctx.fillText("·", 17, 17.5);
      },
    ];
    crashSpecs.forEach((fn, idx) => {
      HA.ascii.bakeCanvasTexture(scene, `head:crash:${idx}`, 34, 34, fn);
    });

    // 2. Body pipes (4 states x 6 shapes) + Tail caps (3 states x 4 dirs)
    for (const st of ["norm", "pulse", "boost", "ghost"]) {
      for (const sh of Object.keys(PIPE_SPECS)) bakePipeSegment(scene, st, sh);
    }
    for (const st of ["norm", "boost", "ghost"]) {
      for (const dir of Logic.DIR_ORDER) bakeTailCap(scene, st, dir);
    }

    // 3. Standard Data Packet [PKT] (2-frame rotated crimson diamond)
    for (const frame of ["a", "b"]) {
      HA.ascii.bakeCanvasTexture(scene, `item:pkt:${frame}`, 26, 26, (ctx) => {
        if (frame === "b") {
          ctx.fillStyle = rgbaCss(theme.danger, 0.22);
          ctx.beginPath();
          ctx.moveTo(13, 1); ctx.lineTo(25, 13); ctx.lineTo(13, 25); ctx.lineTo(1, 13);
          ctx.closePath();
          ctx.fill();
        }
        ctx.fillStyle = theme.fill(theme.danger).css;
        ctx.strokeStyle = theme.danger.css;
        ctx.lineWidth = strokeW;
        ctx.beginPath();
        ctx.moveTo(13, 3); ctx.lineTo(23, 13); ctx.lineTo(13, 23); ctx.lineTo(3, 13);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();

        ctx.font = `800 10px ${HA.FONT_STACK}`;
        if (frame === "a") {
          ctx.fillStyle = theme.warn.css;
          for (const [cx, cy] of [[4.5, 5], [21.5, 5], [4.5, 22], [21.5, 22]]) ctx.fillText("·", cx, cy);
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("◆", 13, 13.5);
        } else {
          ctx.fillStyle = theme.warn.css;
          ctx.fillText("◇", 13, 13.5);
          ctx.font = `800 7px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("▪", 13, 13.5);
        }
      });
    }

    // 4. Golden [0DAY] Root Payload (2-frame double-rail octagon)
    for (const frame of ["a", "b"]) {
      const accent = frame === "a" ? theme.warn : theme.ok;
      HA.ascii.bakeCanvasTexture(scene, `item:0day:${frame}`, 44, 26, (ctx) => {
        drawChipPath(ctx, 2, 2, 40, 22, 5);
        ctx.fillStyle = theme.fill(theme.warn).css;
        ctx.fill();
        ctx.strokeStyle = accent.css;
        ctx.lineWidth = strokeW;
        drawChipPath(ctx, 2, 2, 40, 22, 5);
        ctx.stroke();

        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText("[0DAY]", 22, 13.5);

        ctx.font = `700 6.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = accent.css;
        ctx.fillText("◆", 6, 13.5);
        ctx.fillText("◆", 38, 13.5);
      });
    }

    // 5. Three Bounded Exploit Chips ([TRIM], [SLW], [GHOST]) — distinct shapes + glyphs!
    HA.ascii.bakeCanvasTexture(scene, "item:chip:trim", 42, 26, (ctx) => {
      drawChipPath(ctx, 2, 3, 38, 20, 4);
      ctx.fillStyle = theme.fill(theme.ok).css;
      ctx.fill();
      ctx.strokeStyle = theme.ok.css;
      ctx.lineWidth = strokeW;
      drawChipPath(ctx, 2, 3, 38, 20, 4);
      ctx.stroke();

      ctx.font = `800 7.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ok.css;
      ctx.fillText("├", 2, 13.5);
      ctx.fillText("┤", 40, 13.5);
      ctx.font = `800 6px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.warn.css;
      ctx.fillText("-×-", 21, 6);
      ctx.font = `800 8px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("[TRIM]", 21, 14.5);
    });

    HA.ascii.bakeCanvasTexture(scene, "item:chip:slw", 42, 26, (ctx) => {
      ctx.fillStyle = theme.fill(theme.info).css;
      ctx.fillRect(2, 3, 38, 20);
      ctx.strokeStyle = theme.info.css;
      ctx.lineWidth = strokeW;
      ctx.strokeRect(2, 3, 38, 20);
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 0.85;
      ctx.strokeRect(5, 6, 32, 14);

      ctx.font = `800 6px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("◄◄", 21, 6.5);
      ctx.font = `800 8.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("[SLW]", 21, 14.5);
    });

    HA.ascii.bakeCanvasTexture(scene, "item:chip:ghost", 44, 26, (ctx) => {
      ctx.save();
      drawChipPath(ctx, 2, 3, 40, 20, 5);
      ctx.fillStyle = rgbaCss(theme.accentAlt, theme.isLight ? 0.14 : 0.2);
      ctx.fill();
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = strokeW;
      ctx.setLineDash([4, 2]);
      drawChipPath(ctx, 2, 3, 40, 20, 5);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.restore();

      ctx.font = `800 6.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("◇", 22, 6);
      ctx.font = `800 7.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("[GHOST]", 22, 14.5);
    });

    // 6. Mode washes & wrap portal flares
    HA.ascii.bakeCanvasTexture(scene, "fx:ghost_wash", C.PLAY_W, C.PLAY_H, (ctx, w, h) => {
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 3;
      ctx.globalAlpha = 0.55;
      ctx.setLineDash([8, 6]);
      ctx.strokeRect(2, 2, w - 4, h - 4);
      ctx.setLineDash([]);
      ctx.fillStyle = rgbaCss(theme.accentAlt, theme.isLight ? 0.04 : 0.07);
      ctx.fillRect(0, 0, w, h);
      ctx.globalAlpha = 1;
    });

    HA.ascii.bakeCanvasTexture(scene, "fx:slw_wash", C.PLAY_W, C.PLAY_H, (ctx, w, h) => {
      ctx.strokeStyle = theme.info.css;
      ctx.lineWidth = 3;
      ctx.globalAlpha = 0.5;
      ctx.strokeRect(2, 2, w - 4, h - 4);
      ctx.fillStyle = rgbaCss(theme.info, theme.isLight ? 0.04 : 0.06);
      ctx.fillRect(0, 0, w, h);
      ctx.globalAlpha = 1;
    });

    HA.ascii.bakeCanvasTexture(scene, "fx:warp_v", 10, 26, (ctx) => {
      ctx.fillStyle = rgbaCss(theme.accentAlt, 0.35);
      ctx.fillRect(0, 0, 10, 26);
      ctx.font = `800 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("║", 5, 13.5);
    });

    HA.ascii.bakeCanvasTexture(scene, "fx:warp_h", 26, 10, (ctx) => {
      ctx.fillStyle = rgbaCss(theme.accentAlt, 0.35);
      ctx.fillRect(0, 0, 26, 10);
      ctx.font = `800 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("═", 13, 5.5);
    });

    HA.ascii.bakeSparkBank(scene);
  }

  class SnakeScene extends Phaser.Scene {
    constructor() {
      super({ key: "SnakeScene" });
      this.state = Logic.createInitialState({
        ...initPrefs,
        unlockedSector: loadUnlockedSector(),
        bestScore: initBest,
      });
      this.titleRow = 0;
      this.lastOverlayPhase = null;
      this.syslogText = "root@worm07 :: ready — WASD/Arrows steer, hold SPACE to overclock";
      this.hitStopMs = 0;
      this.sectorFlashMs = 0;
      this.boostSparkMs = 0;
      this.boostHumMs = 0;
      this.newRunQueued = false;
      this.pointerOverclock = false;
      this.swipeAnchor = null;
      this.hudSig = "";
      this.arenaBaseKey = "";
      this.arenaFlashKey = "";
      this.chipFxRole = null;
    }

    create() {
      bakeChrome(this);
      bakeAllSprites(this);

      HA.fx.applyCameraAtmosphere(this, theme, { bloomStrength: 1.05, bloomBlur: 0.8, vignetteStrength: 0.15 });
      HA.fx.createScanlineOverlay(this, C.WIDTH, C.HEIGHT, theme, 40);

      // Depth 0: static chrome
      this.add.image(C.CENTER_X, C.CENTER_Y, "bg:chrome").setDepth(0);

      // Depth 1: pre-baked 1-quad arena
      this.arenaImg = this.add.image(C.PLAY_LEFT + C.PLAY_W * 0.5, C.PLAY_TOP + C.PLAY_H * 0.5, "bg:chrome").setDepth(1);
      this.rebuildArenaVisuals();

      // Depth 2: subtle mode washes
      this.ghostWash = this.add.image(C.PLAY_LEFT + C.PLAY_W * 0.5, C.PLAY_TOP + C.PLAY_H * 0.5, "fx:ghost_wash").setDepth(2).setAlpha(0);
      this.slwWash = this.add.image(C.PLAY_LEFT + C.PLAY_W * 0.5, C.PLAY_TOP + C.PLAY_H * 0.5, "fx:slw_wash").setDepth(2).setAlpha(0);

      // Depth 3: pooled wrap portal flares
      this.warpFlares = [];
      for (let i = 0; i < 4; i += 1) {
        const sp = this.add.image(-50, -50, "fx:warp_v").setDepth(3).setAlpha(0);
        this.warpFlares.push({ sp, life: 0, maxLife: 240, active: false });
      }
      this.warpCursor = 0;

      // Depth 3.5: seamless 60 FPS sub-cell neck/tail connector graphics (zero alloc per frame)
      this.bridgeGfx = this.add.graphics().setDepth(3.5);

      // Depth 4: pre-allocated segment + tail pool (max 515 cells)
      this.segPool = [];
      for (let i = 0; i < C.COLS * C.ROWS + 2; i += 1) {
        this.segPool.push(this.add.image(-50, -50, "seg:norm:h").setDepth(4).setVisible(false));
      }

      // Depth 5: [0DAY] decay ring + pickup sprites (Focal postFX slots #2, #3, #4)
      this.decayGfx = this.add.graphics().setDepth(5);
      this.pktSprite = this.add.image(-50, -50, "item:pkt:a").setDepth(5).setVisible(false);
      HA.fx.applySpriteGlow(this, this.pktSprite, theme.danger.int, theme, 1.7, 7);

      this.goldSprite = this.add.image(-50, -50, "item:0day:a").setDepth(5).setVisible(false);
      HA.fx.applySpriteShine(this, this.goldSprite, theme, 0.7);

      this.chipSprite = this.add.image(-50, -50, "item:chip:trim").setDepth(5).setVisible(false);
      this.chipGlow = HA.fx.applySpriteGlow(this, this.chipSprite, theme.ok.int, theme, 1.5, 6);

      // Depth 6: Snake Head sprite (Focal postFX slot #1 — mutate glow color in-place!)
      this.headSprite = this.add.image(-50, -50, "head:norm:right").setDepth(6);
      this.headGlow = HA.fx.applySpriteGlow(this, this.headSprite, theme.ok.int, theme, 1.7, 7);

      // Depth 10: Shared Phaser 3.90 ASCII spark emitter
      this.sparkEmitter = this.add.particles(0, 0, "fx:star", {
        emitting: false,
        lifespan: { min: 180, max: 380 },
        speed: { min: 55, max: 195 },
        scale: { start: 1.0, end: 0.2 },
        alpha: { start: 1, end: 0 },
        rotate: { min: -40, max: 40 },
      });
      this.sparkEmitter.setDepth(10);
      HA.fx.applySparkBlend(this.sparkEmitter, theme);

      // Depth 12: Pooled floating ASCII callouts + READY banner
      const textRes = Math.min(window.devicePixelRatio || 1, 2);
      this.popupPool = [];
      for (let i = 0; i < 12; i += 1) {
        const txt = this.add
          .text(-100, -100, "", {
            fontFamily: HA.FONT_STACK,
            fontSize: "12px",
            fontStyle: "bold",
            color: theme.ink.css,
            stroke: theme.bg.css,
            strokeThickness: 4,
          })
          .setOrigin(0.5)
          .setDepth(12)
          .setResolution(textRes)
          .setVisible(false);
        this.popupPool.push({ txt, active: false, life: 0, maxLife: 680, vy: -32 });
      }
      this.popupCursor = 0;

      this.readyBanner = this.add
        .text(C.PLAY_LEFT + C.PLAY_W * 0.5, C.PLAY_TOP + C.PLAY_H * 0.5 - 48, "", {
          fontFamily: HA.FONT_STACK,
          fontSize: "16px",
          fontStyle: "bold",
          color: theme.warn.css,
          stroke: theme.bg.css,
          strokeThickness: 6,
        })
        .setOrigin(0.5)
        .setDepth(12)
        .setResolution(textRes)
        .setVisible(false);

      // Depth 13: Top/Bottom Bezel & Flanking Cyberdeck Telemetry Bays
      this.buildTelemetryHud(textRes);

      // Direct keyboard turn-queue + N shortcut (zero Alt bindings!)
      this.onKeyDown = (e) => {
        if (e.altKey || e.ctrlKey || e.metaKey) return;
        const p = this.state.phase;
        if (e.code === "KeyN" && p === "game_over") {
          this.newRunQueued = true;
          return;
        }
        if (e.repeat) return;
        if (p === "playing" || p === "ready") {
          let dir = null;
          if (e.code === "ArrowUp" || e.code === "KeyW") dir = "up";
          else if (e.code === "ArrowDown" || e.code === "KeyS") dir = "down";
          else if (e.code === "ArrowLeft" || e.code === "KeyA") dir = "left";
          else if (e.code === "ArrowRight" || e.code === "KeyD") dir = "right";
          if (dir) {
            audio.unlock();
            Logic.enqueueTurn(this.state, dir);
          }
        }
      };
      window.addEventListener("keydown", this.onKeyDown);

      // Canvas swipe steering + Left-Bay Overclock touch/pointer hold
      this.bindPointerControls();

      this.events.once("shutdown", () => {
        window.removeEventListener("keydown", this.onKeyDown);
      });

      this.syncEntities(0);
      this.syncTelemetry();
      this.syncHud();
      this.syncOverlay(true);
    }

    buildTelemetryHud(res) {
      const mk = (x, y, text, size, color, ox = 0.5, oy = 0.5) =>
        this.add
          .text(x, y, text, {
            fontFamily: HA.FONT_STACK,
            fontSize: `${size}px`,
            fontStyle: "bold",
            color,
          })
          .setOrigin(ox, oy)
          .setDepth(13)
          .setResolution(res);

      // Top bezel strip
      this.topLeftTxt = mk(34, TOP_STRIP.cy, "", 10.5, theme.accent.css, 0, 0.5);
      this.topMidTxt = mk(C.CENTER_X, TOP_STRIP.cy, "", 10.5, theme.accentAlt.css, 0.5, 0.5);
      this.topRightTxt = mk(926, TOP_STRIP.cy, "", 10.5, theme.muted.css, 1, 0.5);

      // Bottom syslog strip
      this.botLogTxt = mk(34, BOT_STRIP.cy, "", 10, theme.text.css, 0, 0.5);

      // Left Bay: WORM // SYS
      const lx = LEFT_BAY.cx;
      const ly = LEFT_BAY.y;
      mk(lx, ly + 14, "WORM // SYS", 10, theme.accentAlt.css);
      mk(lx, ly + 44, "SPEED", 9, theme.muted.css);
      this.spdValTxt = mk(lx, ly + 62, "7.5 TPS", 11.5, theme.ink.css);
      this.spdBarTxt = mk(lx, ly + 82, "[████░░░░]", 9.5, theme.ok.css);
      this.capValTxt = mk(lx, ly + 102, "CAP 13.5", 9, theme.muted.css);
      this.wallModeTxt = mk(lx, ly + 124, "WALL: SOLID", 9, theme.accent.css);

      mk(lx, ly + 168, "OVERCLOCK", 9, theme.muted.css);
      this.ocBarTxt = mk(lx, ly + 188, "[████████]", 9.5, theme.warn.css);
      this.ocPctTxt = mk(lx, ly + 208, "100% READY", 9.5, theme.warn.css);
      this.ocHintTxt = mk(lx, ly + 228, "[SPC] x2", 8.5, theme.muted.css);
      this.ocSubTxt = mk(lx, ly + 248, "HOLD BOOST", 8, theme.muted.css);

      mk(lx, ly + 292, "LENGTH", 9, theme.muted.css);
      this.lenValTxt = mk(lx, ly + 312, "LEN 004", 11.5, theme.ok.css);
      mk(lx, ly + 338, "TURN BUF", 8.5, theme.muted.css);
      this.bufValTxt = mk(lx, ly + 358, "[ ·  · ]", 11, theme.accentAlt.css);

      mk(lx, ly + 402, "MOD STATUS", 8.5, theme.muted.css);
      this.modStateTxt = mk(lx, ly + 424, "NOMINAL", 10, theme.ok.css);
      this.modTimerTxt = mk(lx, ly + 446, "", 9.5, theme.accentAlt.css);

      // Right Bay: TELEMETRY
      const rx = RIGHT_BAY.cx;
      const ry = RIGHT_BAY.y;
      mk(rx, ry + 14, "TELEMETRY", 10, theme.accentAlt.css);
      this.quotaHeadTxt = mk(rx, ry + 44, "QUOTA", 9, theme.muted.css);
      this.quotaBarTxt = mk(rx, ry + 64, "[░░░░░░░░]", 9.5, theme.ok.css);
      this.quotaValTxt = mk(rx, ry + 84, "00 / 14", 11, theme.ink.css);
      this.quotaSubTxt = mk(rx, ry + 106, "SECTOR 01", 8.5, theme.muted.css);

      mk(rx, ry + 168, "FLOW CHAIN", 9, theme.muted.css);
      this.flowValTxt = mk(rx, ry + 190, "×1 BASE", 11.5, theme.warn.css);
      this.flowBarTxt = mk(rx, ry + 212, "[░░░░░░░░]", 9.5, theme.warn.css);
      this.flowSubTxt = mk(rx, ry + 234, "5.0s LINK", 8.5, theme.muted.css);

      mk(rx, ry + 292, "[0DAY]", 9.5, theme.warn.css);
      this.zeroDayValTxt = mk(rx, ry + 314, "STANDBY", 9.5, theme.muted.css);
      this.zeroDaySubTxt = mk(rx, ry + 334, "EVERY 4 PKT", 8, theme.muted.css);

      mk(rx, ry + 402, "EXPLOIT", 9, theme.muted.css);
      this.chipValTxt = mk(rx, ry + 424, "SCANNING", 9.5, theme.muted.css);
      this.chipSubTxt = mk(rx, ry + 446, "TRM/SLW/GHS", 8, theme.muted.css);
    }

    bindPointerControls() {
      const canvas = this.game && this.game.canvas;
      if (!canvas) return;

      const toLogical = (e) => {
        const rect = canvas.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) return null;
        return {
          x: ((e.clientX - rect.left) / rect.width) * C.WIDTH,
          y: ((e.clientY - rect.top) / rect.height) * C.HEIGHT,
        };
      };

      canvas.addEventListener("pointerdown", (e) => {
        audio.unlock();
        const pt = toLogical(e);
        if (!pt) return;
        // Pressing left-bay Overclock card engages boost on touch/pointer
        if (
          pt.x >= LEFT_BAY.x &&
          pt.x <= LEFT_BAY.x + LEFT_BAY.w &&
          pt.y >= LEFT_BAY.y + 150 &&
          pt.y <= LEFT_BAY.y + 276
        ) {
          this.pointerOverclock = true;
          return;
        }
        if (e.button === 2) {
          this.pointerOverclock = true;
          return;
        }
        this.swipeAnchor = { x: e.clientX, y: e.clientY, id: e.pointerId };
      });

      canvas.addEventListener("pointermove", (e) => {
        if (!this.swipeAnchor || this.swipeAnchor.id !== e.pointerId) return;
        const p = this.state.phase;
        if (p !== "playing" && p !== "ready") return;
        const dx = e.clientX - this.swipeAnchor.x;
        const dy = e.clientY - this.swipeAnchor.y;
        if (Math.hypot(dx, dy) < 22) return;
        const dir = Math.abs(dx) >= Math.abs(dy) ? (dx > 0 ? "right" : "left") : dy > 0 ? "down" : "up";
        Logic.enqueueTurn(this.state, dir);
        this.swipeAnchor.x = e.clientX;
        this.swipeAnchor.y = e.clientY;
      });

      const endPtr = (e) => {
        if (this.swipeAnchor && this.swipeAnchor.id === e.pointerId) this.swipeAnchor = null;
        this.pointerOverclock = false;
      };
      canvas.addEventListener("pointerup", endPtr);
      canvas.addEventListener("pointercancel", endPtr);
      canvas.addEventListener("contextmenu", (e) => e.preventDefault());
    }

    rebuildArenaVisuals() {
      const s = this.state;
      this.arenaBaseKey = bakeArena(this, s.sectorId, s.config.walls, false);
      this.arenaFlashKey = bakeArena(this, s.sectorId, s.config.walls, true);
      this.arenaImg.setTexture(this.arenaBaseKey);
      this.sectorFlashMs = 0;
    }

    spawnPopup(x, y, text, colorCss) {
      const slot = this.popupPool[this.popupCursor];
      this.popupCursor = (this.popupCursor + 1) % this.popupPool.length;
      slot.active = true;
      slot.life = 0;
      slot.txt.setText(text).setColor(colorCss).setPosition(x, y).setAlpha(1).setVisible(true);
    }

    spawnWarpFlare(cell, dirName) {
      if (!cell || theme.reducedMotion) return;
      const slot = this.warpFlares[this.warpCursor];
      this.warpCursor = (this.warpCursor + 1) % this.warpFlares.length;
      const isHoriz = dirName === "left" || dirName === "right";
      let px = Logic.tileToPxX(cell.c);
      let py = Logic.tileToPxY(cell.r);
      if (isHoriz) px = cell.c === 0 ? C.PLAY_LEFT + 5 : C.PLAY_LEFT + C.PLAY_W - 5;
      else py = cell.r === 0 ? C.PLAY_TOP + 5 : C.PLAY_TOP + C.PLAY_H - 5;
      slot.active = true;
      slot.life = 0;
      slot.sp.setTexture(isHoriz ? "fx:warp_v" : "fx:warp_h").setPosition(px, py).setAlpha(0.95);
    }

    setSyslog(msg) {
      this.syslogText = msg;
    }

    persistBest() {
      const key = Logic.bestKey(this.state.config);
      const saved = HA.storage.setBest(key, this.state.bestScore);
      this.state.bestScore = Math.max(this.state.bestScore, saved);
    }

    startNewRun(overrideSector = null) {
      audio.unlock();
      savePrefs(this.state.config);
      const best = HA.storage.getBest(Logic.bestKey(this.state.config));
      Logic.setConfig(this.state, { bestScore: best });
      Logic.startRun(this.state, overrideSector);
      this.rebuildArenaVisuals();
      this.setSyslog(
        this.state.config.mode === "sectors"
          ? `boot S${formatSector(this.state.sector)} :: ${this.state.sectorName} (quota ${this.state.sectorQuota})`
          : `boot ENDLESS :: ${this.state.config.walls.toUpperCase()} walls · CAP ${Logic.CAPS[this.state.config.cap].capTps} TPS`
      );
      audio.uiTick();
      this.syncEntities(this.time.now);
      this.syncTelemetry();
      this.syncHud();
      this.syncOverlay(true);
    }

    continueCurrentSector() {
      audio.unlock();
      Logic.continueSector(this.state);
      this.rebuildArenaVisuals();
      this.setSyslog(`checkpoint S${formatSector(this.state.sector)} :: resumed at ${formatScore(this.state.score)}`);
      audio.uiTick();
      this.syncEntities(this.time.now);
      this.syncTelemetry();
      this.syncHud();
      this.syncOverlay(true);
    }

    proceedNextSector() {
      audio.unlock();
      Logic.advanceSector(this.state);
      this.rebuildArenaVisuals();
      this.setSyslog(`mounted S${formatSector(this.state.sector)} :: ${this.state.sectorName} (quota ${this.state.sectorQuota})`);
      audio.uiTick();
      this.syncEntities(this.time.now);
      this.syncTelemetry();
      this.syncHud();
      this.syncOverlay(true);
    }

    mutateTitleOption(row, delta) {
      const cfg = this.state.config;
      if (row === 0) {
        // MODE + START SECTOR combined single row: [S01..S0N, ENDLESS]
        const choices = [];
        for (let i = 1; i <= this.state.unlockedSector; i += 1) {
          choices.push({ mode: "sectors", startSector: i });
        }
        choices.push({ mode: "endless", startSector: cfg.startSector });
        let curIdx =
          cfg.mode === "endless"
            ? choices.length - 1
            : Math.max(0, Math.min(this.state.unlockedSector - 1, cfg.startSector - 1));
        curIdx = (curIdx + delta + choices.length) % choices.length;
        Logic.setConfig(this.state, choices[curIdx]);
      } else if (row === 1) {
        const list = ["solid", "wrap"];
        const next = list[(list.indexOf(cfg.walls) + delta + list.length) % list.length];
        Logic.setConfig(this.state, { walls: next });
      } else if (row === 2) {
        const list = ["hack", "pure"];
        const next = list[(list.indexOf(cfg.mod) + delta + list.length) % list.length];
        Logic.setConfig(this.state, { mod: next });
      } else if (row === 3) {
        const list = ["normal", "fast", "turbo"];
        const next = list[(list.indexOf(cfg.cap) + delta + list.length) % list.length];
        Logic.setConfig(this.state, { cap: next });
      }

      savePrefs(this.state.config);
      const best = HA.storage.getBest(Logic.bestKey(this.state.config));
      Logic.setConfig(this.state, { bestScore: best });
      this.rebuildArenaVisuals();
      this.syncEntities(this.time.now);
      this.syncTelemetry();
      this.syncHud();
      this.syncOverlay(true);
      audio.uiTick();
    }

    handleEvents(events) {
      for (const ev of events) {
        if (ev.type === "turn") {
          sfx.turn();
        } else if (ev.type === "pkt_eaten") {
          sfx.eat(ev.flowMult);
          const px = Logic.tileToPxX(ev.c);
          const py = Logic.tileToPxY(ev.r);
          const col = ev.overclock ? theme.warn : ev.flowMult >= 3 ? theme.ok : theme.danger;
          HA.fx.cameraPunch(this, 1.014, 90, theme);
          HA.fx.spawnRing(this, px, py, col.int, { startR: 8, endR: 44, duration: 220, lineWidth: 2.2, depth: 9, theme });
          HA.ascii.emitSparks(this.sparkEmitter, {
            x: px,
            y: py,
            colorInt: col.int,
            count: 8,
            keys: ["fx:star", "fx:plus", "fx:dot"],
            reducedMotion: theme.reducedMotion,
          });
          const tag = ev.overclock ? `+${ev.points} OC` : ev.flowMult > 1 ? `+${ev.points} ×${ev.flowMult}` : `+${ev.points}`;
          this.spawnPopup(px, py - 10, tag, col.css);
          this.setSyslog(`rx PKT (+${ev.points}) :: len ${String(ev.length).padStart(3, "0")} · flow ×${ev.flowMult}`);
        } else if (ev.type === "zeroday_spawn") {
          this.setSyslog(`alert: golden [0DAY] payload spawned (${ev.ttl.toFixed(1)}s window)`);
        } else if (ev.type === "zeroday_eaten") {
          sfx.zeroDay();
          const px = Logic.tileToPxX(ev.c);
          const py = Logic.tileToPxY(ev.r);
          this.hitStopMs = 35;
          HA.fx.cameraPunch(this, 1.026, 140, theme);
          HA.fx.cameraFlash(this, theme.warn, 90, theme);
          HA.fx.spawnRing(this, px, py, theme.warn.int, { startR: 10, endR: 80, duration: 280, lineWidth: 2.5, depth: 9, theme });
          this.time.delayedCall(65, () => {
            HA.fx.spawnRing(this, px, py, theme.accentAlt.int, { startR: 8, endR: 56, duration: 230, lineWidth: 2, depth: 9, theme });
          });
          HA.ascii.emitSparks(this.sparkEmitter, {
            x: px,
            y: py,
            colorInt: theme.warn.int,
            count: 18,
            keys: ["fx:star", "fx:plus", "fx:chunk", "fx:dot"],
            reducedMotion: theme.reducedMotion,
          });
          this.spawnPopup(px, py - 12, `[0DAY] +${ev.points}!`, theme.warn.css);
          this.setSyslog(`captured [0DAY] (+${ev.points}) :: overclock capacitor +50%`);
        } else if (ev.type === "chip_spawn") {
          this.setSyslog(`exploit drop: ${ev.label} detected on bus`);
        } else if (ev.type === "chip_eaten") {
          sfx.exploit(ev.kind);
          const px = Logic.tileToPxX(ev.c);
          const py = Logic.tileToPxY(ev.r);
          const col = ev.kind === "trim" ? theme.ok : ev.kind === "slw" ? theme.info : theme.accentAlt;
          HA.fx.cameraPunch(this, 1.02, 110, theme);
          HA.fx.cameraFlash(this, col, 75, theme);
          HA.fx.spawnRing(this, px, py, col.int, { startR: 10, endR: 72, duration: 280, lineWidth: 2.4, depth: 9, theme });
          HA.ascii.emitSparks(this.sparkEmitter, {
            x: px,
            y: py,
            colorInt: col.int,
            count: 14,
            keys: ["fx:star", "fx:shade", "fx:dot"],
            reducedMotion: theme.reducedMotion,
          });
          if (ev.kind === "trim") {
            for (const tc of ev.trimmedCells || []) {
              HA.ascii.emitSparks(this.sparkEmitter, {
                x: Logic.tileToPxX(tc.c),
                y: Logic.tileToPxY(tc.r),
                colorInt: theme.ok.int,
                count: 4,
                keys: ["fx:cross", "fx:shade"],
                reducedMotion: theme.reducedMotion,
              });
            }
            this.spawnPopup(px, py - 12, `[TRIM] -${ev.trimmedCount} SEG`, theme.ok.css);
            this.setSyslog(`[TRIM] gc shed ${ev.trimmedCount} tail segments (+${ev.points})`);
          } else if (ev.kind === "slw") {
            this.spawnPopup(px, py - 12, "[SLW] 0.62×", theme.info.css);
            this.setSyslog(`[SLW] clock throttle 0.62x (${C.SLW_DURATION_SEC.toFixed(0)}s) :: flow preserved`);
          } else {
            this.spawnPopup(px, py - 12, "[GHOST] PHASE", theme.accentAlt.css);
            this.setSyslog(`[GHOST] self-body phase active (${C.GHOST_DURATION_SEC.toFixed(0)}s) — walls still lethal`);
          }
        } else if (ev.type === "warp_wrap") {
          sfx.warp();
          this.spawnWarpFlare(ev.exit, ev.exit.dir);
          this.spawnWarpFlare(ev.entry, ev.entry.dir);
          const ex = Logic.tileToPxX(ev.entry.c);
          const ey = Logic.tileToPxY(ev.entry.r);
          HA.fx.spawnRing(this, ex, ey, theme.accentAlt.int, { startR: 6, endR: 30, duration: 180, lineWidth: 1.8, depth: 9, theme });
          HA.ascii.emitSparks(this.sparkEmitter, {
            x: ex,
            y: ey,
            colorInt: theme.accentAlt.int,
            count: 6,
            keys: ["fx:dot", "fx:plus"],
            reducedMotion: theme.reducedMotion,
          });
        } else if (ev.type === "overclock_on") {
          this.setSyslog("OVERCLOCK engaged :: 1.45x bus clock · 2x packet score");
        } else if (ev.type === "overclock_off" && ev.depleted) {
          this.setSyslog("OVERCLOCK capacitor depleted :: recharging...");
        } else if (ev.type === "sector_clear") {
          sfx.sectorClear();
          saveUnlockedSector(ev.unlockedSector);
          this.persistBest();
          this.sectorFlashMs = 840;
          HA.fx.cameraPunch(this, 1.03, 180, theme);
          HA.fx.cameraFlash(this, theme.ok, 140, theme);
          const cx = C.PLAY_LEFT + C.PLAY_W * 0.5;
          const cy = C.PLAY_TOP + C.PLAY_H * 0.5;
          HA.fx.spawnRing(this, cx, cy, theme.ok.int, { startR: 16, endR: 120, duration: 380, lineWidth: 2.8, depth: 9, theme });
          this.time.delayedCall(90, () => {
            HA.fx.spawnRing(this, cx, cy, theme.accentAlt.int, { startR: 12, endR: 86, duration: 320, lineWidth: 2.2, depth: 9, theme });
          });
          HA.ascii.emitSparks(this.sparkEmitter, {
            x: cx,
            y: cy,
            colorInt: theme.ok.int,
            count: 24,
            keys: ["fx:star", "fx:plus", "fx:chunk"],
            reducedMotion: theme.reducedMotion,
          });
          this.setSyslog(`S${formatSector(ev.sector)} CLEARED :: +${ev.bonus} bonus · unlocked S${formatSector(ev.unlockedSector)}`);
        } else if (ev.type === "crash") {
          sfx.crash();
          const px = Logic.tileToPxX(ev.c);
          const py = Logic.tileToPxY(ev.r);
          this.hitStopMs = 60;
          if (!theme.reducedMotion) this.cameras.main.shake(180, 0.007);
          HA.fx.cameraFlash(this, theme.danger, 120, theme);
          HA.fx.spawnRing(this, px, py, theme.danger.int, { startR: 10, endR: 76, duration: 320, lineWidth: 2.6, depth: 9, theme });
          HA.ascii.emitSparks(this.sparkEmitter, {
            x: px,
            y: py,
            colorInt: theme.danger.int,
            count: 20,
            keys: ["fx:cross", "fx:slash", "fx:bslash", "fx:chunk"],
            reducedMotion: theme.reducedMotion,
          });
          const why = ev.reason === "wall" ? "FIREWALL IMPACT" : "SELF-COLLISION SEGFAULT";
          this.setSyslog(`FATAL: ${why} at len ${String(ev.length).padStart(3, "0")}`);
        } else if (ev.type === "game_over" || ev.type === "perfect_clear") {
          this.persistBest();
          if (ev.type === "perfect_clear") {
            sfx.sectorClear();
            this.setSyslog("PERFECT CLEAR :: 100% subnet consumed!");
          }
        }
      }
    }

    syncEntities(time) {
      const s = this.state;
      const sn = s.snake;
      const segs = sn.segments;
      const alpha = theme.reducedMotion || s.phase !== "playing" ? 1 : s.tickAlpha;

      const isGhost = s.ghostTimer > 0;
      const ghostBlink = isGhost && s.ghostTimer <= C.GHOST_WARN_SEC && Math.floor(time / 120) % 2 === 0;
      const isBoost = s.overclockActive && !isGhost;
      const bodyState = isGhost ? "ghost" : isBoost ? "boost" : "norm";
      const wormAlpha = isGhost ? (ghostBlink ? 0.45 : 0.8) : s.phase === "dying" ? 0.45 : 1;

      // Mode washes
      this.ghostWash.setAlpha(isGhost ? (ghostBlink ? 0.35 : 0.8) : 0);
      this.slwWash.setAlpha(s.slwTimer > 0 && !isGhost ? 0.8 : 0);

      // Pulse lookup set
      const pulseSet = new Set(s.pulses);

      // Compute smooth 60 FPS head & tail positions (with wrap split guard!)
      const headCell = segs[0];
      const prevHead = sn.prevHead || headCell;
      let headPxX = Logic.tileToPxX(headCell.c);
      let headPxY = Logic.tileToPxY(headCell.r);
      const hd = Logic.DIRS[sn.dir];
      if (s.phase === "playing") {
        if (sn.headWrapped) {
          if (alpha < 0.5) {
            headPxX = Logic.tileToPxX(prevHead.c + hd.dx * alpha);
            headPxY = Logic.tileToPxY(prevHead.r + hd.dy * alpha);
          } else {
            headPxX = Logic.tileToPxX(headCell.c - hd.dx * (1 - alpha));
            headPxY = Logic.tileToPxY(headCell.r - hd.dy * (1 - alpha));
          }
        } else {
          headPxX = Logic.tileToPxX(prevHead.c + (headCell.c - prevHead.c) * alpha);
          headPxY = Logic.tileToPxY(prevHead.r + (headCell.r - prevHead.r) * alpha);
        }
      }

      const tailIdx = segs.length - 1;
      const tailCell = segs[tailIdx];
      const prevTail = sn.prevTail || tailCell;
      let tailPxX = Logic.tileToPxX(tailCell.c);
      let tailPxY = Logic.tileToPxY(tailCell.r);
      if (s.phase === "playing" && !sn.grewLastTick && !sn.tailWrapped) {
        tailPxX = Logic.tileToPxX(prevTail.c + (tailCell.c - prevTail.c) * alpha);
        tailPxY = Logic.tileToPxY(prevTail.r + (tailCell.r - prevTail.r) * alpha);
      }

      // Draw seamless sub-cell connector bridges behind interpolated head & tail
      this.bridgeGfx.clear();
      const bridgeRole = isGhost ? theme.accentAlt : isBoost ? theme.warn : theme.ok;
      const halfPipe = C.TILE * 0.5 - 3.6;
      if (segs.length >= 2 && s.phase === "playing") {
        const neck = segs[1];
        const neckX = Logic.tileToPxX(neck.c);
        const neckY = Logic.tileToPxY(neck.r);
        if (!sn.headWrapped && Math.hypot(headPxX - neckX, headPxY - neckY) <= C.TILE * 1.15) {
          this.drawConnector(neckX, neckY, headPxX, headPxY, halfPipe, bridgeRole, wormAlpha);
        }
        const preTail = segs[tailIdx - 1];
        const preTailX = Logic.tileToPxX(preTail.c);
        const preTailY = Logic.tileToPxY(preTail.r);
        if (!sn.tailWrapped && Math.hypot(tailPxX - preTailX, tailPxY - preTailY) <= C.TILE * 1.15) {
          this.drawConnector(preTailX, preTailY, tailPxX, tailPxY, halfPipe - 0.5, bridgeRole, wormAlpha);
        }
      }

      // Render interior body segments (1 .. tailIdx - 1) + tail (tailIdx)
      let used = 0;
      for (let i = 1; i < segs.length; i += 1) {
        const sp = this.segPool[used];
        if (!sp) break;
        used += 1;
        const cur = segs[i];
        const prev = segs[i - 1];
        if (i === tailIdx) {
          const outDir = resolveTailOutDir(prev, cur);
          sp.setTexture(`tail:${bodyState}:${outDir}`)
            .setPosition(tailPxX, tailPxY)
            .setAlpha(wormAlpha)
            .setVisible(true);
        } else {
          const next = segs[i + 1];
          const shape = resolvePipeShape(prev, cur, next);
          const segState = pulseSet.has(i) && !isGhost ? "pulse" : bodyState;
          sp.setTexture(`seg:${segState}:${shape}`)
            .setPosition(Logic.tileToPxX(cur.c), Logic.tileToPxY(cur.r))
            .setAlpha(wormAlpha)
            .setVisible(true);
        }
      }
      for (let i = used; i < this.segPool.length; i += 1) {
        if (this.segPool[i].visible) this.segPool[i].setVisible(false);
        else break;
      }

      // Mouth-open lunge check (<= 2 Manhattan tiles from any active pickup)
      let mouthOpen = false;
      const nearTarget = (t) => t && Math.abs(t.c - headCell.c) + Math.abs(t.r - headCell.r) <= 2;
      if (nearTarget(s.food) || nearTarget(s.zeroDay) || nearTarget(s.chip)) {
        mouthOpen = true;
      }

      // Update Head sprite + mutate single postFX glow color in-place (zero pipeline leaks)
      if (s.phase === "dying") {
        const progress = 1 - s.dyingTimer / C.DYING_SEC;
        const frame = Math.min(3, Math.floor(progress * 4));
        this.headSprite.setTexture(`head:crash:${frame}`).setPosition(headPxX, headPxY).setAlpha(1);
        if (this.headGlow) this.headGlow.color = theme.danger.int;
      } else {
        const hState = isGhost
          ? mouthOpen
            ? "ghost_open"
            : "ghost"
          : isBoost
            ? mouthOpen
              ? "boost_open"
              : "boost"
            : mouthOpen
              ? "open"
              : "norm";
        this.headSprite.setTexture(`head:${hState}:${sn.dir}`).setPosition(headPxX, headPxY).setAlpha(wormAlpha);
        if (this.headGlow) {
          this.headGlow.color = isGhost ? theme.accentAlt.int : isBoost ? theme.warn.int : theme.ok.int;
        }
      }

      // Standard Data Packet [PKT]
      if (s.food) {
        const fKey = Math.floor(time / 280) % 2 === 0 ? "item:pkt:a" : "item:pkt:b";
        const sc = theme.reducedMotion ? 1 : 1 + 0.06 * Math.sin(time * 0.006);
        this.pktSprite
          .setTexture(fKey)
          .setPosition(Logic.tileToPxX(s.food.c), Logic.tileToPxY(s.food.r))
          .setScale(sc)
          .setVisible(true);
      } else {
        this.pktSprite.setVisible(false);
      }

      // Golden [0DAY] Bonus + Radial Decay Ring
      this.decayGfx.clear();
      if (s.zeroDay) {
        const gx = Logic.tileToPxX(s.zeroDay.c);
        const gy = Logic.tileToPxY(s.zeroDay.r);
        const frac = Math.max(0, Math.min(1, s.zeroDay.ttl / s.zeroDay.maxTtl));
        const blink = frac < 0.3 && Math.floor(time / 110) % 2 === 0;
        const gKey = Math.floor(time / 200) % 2 === 0 ? "item:0day:a" : "item:0day:b";
        this.goldSprite.setTexture(gKey).setPosition(gx, gy).setAlpha(blink ? 0.5 : 1).setVisible(true);

        const ringCol = frac < 0.3 ? theme.danger.int : theme.warn.int;
        this.decayGfx.lineStyle(2.2, ringCol, blink ? 0.5 : 0.85);
        this.decayGfx.beginPath();
        this.decayGfx.arc(gx, gy, 21, -Math.PI * 0.5, -Math.PI * 0.5 + Math.PI * 2 * frac, false);
        this.decayGfx.strokePath();
      } else {
        this.goldSprite.setVisible(false);
      }

      // Bounded Exploit Chip ([TRIM] / [SLW] / [GHOST])
      if (s.chip) {
        const cx = Logic.tileToPxX(s.chip.c);
        const cy = Logic.tileToPxY(s.chip.r);
        const frac = s.chip.ttl / s.chip.maxTtl;
        const blink = frac < 0.25 && Math.floor(time / 120) % 2 === 0;
        const role = s.chip.kind === "trim" ? theme.ok : s.chip.kind === "slw" ? theme.info : theme.accentAlt;
        if (this.chipGlow && this.chipFxRole !== s.chip.kind) {
          this.chipGlow.color = role.int;
          this.chipFxRole = s.chip.kind;
        }
        this.chipSprite
          .setTexture(`item:chip:${s.chip.kind}`)
          .setPosition(cx, cy)
          .setAlpha(blink ? 0.5 : 1)
          .setVisible(true);
      } else {
        this.chipSprite.setVisible(false);
      }

      // READY in-arena banner
      if (s.phase === "ready") {
        const label =
          s.config.mode === "sectors"
            ? `SECTOR ${formatSector(s.sector)} :: ${s.sectorName}\nREADY!`
            : `ENDLESS SUBNET :: ${s.config.walls.toUpperCase()}\nREADY!`;
        this.readyBanner.setText(label).setVisible(true);
      } else {
        this.readyBanner.setVisible(false);
      }
    }

    drawConnector(x1, y1, x2, y2, halfW, role, alpha) {
      const minX = Math.min(x1, x2) - halfW;
      const minY = Math.min(y1, y2) - halfW;
      const w = Math.abs(x2 - x1) + halfW * 2;
      const h = Math.abs(y2 - y1) + halfW * 2;
      this.bridgeGfx.fillStyle(theme.fill(role).int, alpha);
      this.bridgeGfx.fillRect(minX, minY, w, h);
      this.bridgeGfx.lineStyle(1.6, role.int, alpha * 0.9);
      this.bridgeGfx.strokeRect(minX, minY, w, h);
    }

    syncTelemetry() {
      const s = this.state;
      const capCfg = Logic.CAPS[s.config.cap] || Logic.CAPS.fast;

      // Top bezel
      const leftHead =
        s.config.mode === "sectors"
          ? `SECTOR ${formatSector(s.sector)} :: ${s.sectorName}`
          : `ENDLESS :: OPEN SUBNET`;
      this.topLeftTxt.setText(leftHead);

      if (s.ghostTimer > 0) {
        this.topMidTxt.setText(`[GHOST] PHASE ${s.ghostTimer.toFixed(1)}s`).setColor(theme.accentAlt.css);
      } else if (s.slwTimer > 0) {
        this.topMidTxt.setText(`[SLW] THROTTLE ${s.slwTimer.toFixed(1)}s`).setColor(theme.info.css);
      } else if (s.overclockActive) {
        this.topMidTxt.setText("OVERCLOCK :: 1.45× · 2× PTS").setColor(theme.warn.css);
      } else {
        this.topMidTxt.setText(`WALLS: ${s.config.walls.toUpperCase()} · ${s.config.mod.toUpperCase()}`).setColor(theme.accentAlt.css);
      }
      this.topRightTxt.setText(`CAP ${capCfg.capTps.toFixed(1)} TPS`);

      // Bottom syslog
      this.botLogTxt.setText(`> KERNEL_LOG: ${this.syslogText}`);

      // Left Bay: SPEED / OVERCLOCK / LENGTH / BUF / MOD
      this.spdValTxt.setText(`${s.effectiveTps.toFixed(1)} TPS`).setColor(s.overclockActive ? theme.warn.css : s.slwTimer > 0 ? theme.info.css : theme.ink.css);
      const spdFrac = (s.baseTps - capCfg.baseTps) / Math.max(0.1, capCfg.capTps - capCfg.baseTps);
      this.spdBarTxt.setText(asciiBar(Math.max(0.12, spdFrac), 8)).setColor(s.overclockActive ? theme.warn.css : theme.ok.css);
      this.capValTxt.setText(`CAP ${capCfg.capTps.toFixed(1)}`);
      this.wallModeTxt.setText(`WALL: ${s.config.walls.toUpperCase()}`).setColor(s.config.walls === "wrap" ? theme.accentAlt.css : theme.accent.css);

      if (s.config.mod === "hack") {
        this.ocBarTxt.setText(asciiBar(s.overclockCharge / 100, 8)).setColor(s.overclockActive ? theme.danger.css : theme.warn.css);
        this.ocPctTxt
          .setText(s.overclockActive ? `${Math.round(s.overclockCharge)}% ACTIVE` : `${Math.round(s.overclockCharge)}% READY`)
          .setColor(s.overclockActive ? theme.danger.css : theme.warn.css);
        this.ocHintTxt.setText("[SPC] x2 PTS");
        this.ocSubTxt.setText("HOLD BOOST");
      } else {
        this.ocBarTxt.setText("[────────]").setColor(theme.muted.css);
        this.ocPctTxt.setText("PURE MODE").setColor(theme.muted.css);
        this.ocHintTxt.setText("NO BOOST");
        this.ocSubTxt.setText("CLASSIC RULES");
      }

      this.lenValTxt.setText(`LEN ${String(s.snake.segments.length).padStart(3, "0")}`);
      const q = s.snake.turnQueue;
      const b0 = q[0] ? DIR_ARROWS[q[0]] : "·";
      const b1 = q[1] ? DIR_ARROWS[q[1]] : "·";
      this.bufValTxt.setText(`[ ${b0}  ${b1} ]`);

      if (s.ghostTimer > 0) {
        this.modStateTxt.setText("[GHOST]").setColor(theme.accentAlt.css);
        this.modTimerTxt.setText(`${s.ghostTimer.toFixed(1)}s LEFT`).setColor(theme.accentAlt.css);
      } else if (s.slwTimer > 0) {
        this.modStateTxt.setText("[SLW]").setColor(theme.info.css);
        this.modTimerTxt.setText(`${s.slwTimer.toFixed(1)}s LEFT`).setColor(theme.info.css);
      } else {
        this.modStateTxt.setText("NOMINAL").setColor(theme.ok.css);
        this.modTimerTxt.setText(s.config.mod === "hack" ? "HACK BUS" : "PURE BUS").setColor(theme.muted.css);
      }

      // Right Bay: QUOTA / FLOW / [0DAY] / EXPLOIT
      if (s.config.mode === "sectors") {
        this.quotaHeadTxt.setText("QUOTA");
        const qFrac = s.sectorQuota > 0 ? s.sectorPktsEaten / s.sectorQuota : 0;
        this.quotaBarTxt.setText(asciiBar(qFrac, 8));
        this.quotaValTxt.setText(`${String(s.sectorPktsEaten).padStart(2, "0")} / ${String(s.sectorQuota).padStart(2, "0")}`);
        this.quotaSubTxt.setText(`SECTOR ${formatSector(s.sector)}`);
      } else {
        this.quotaHeadTxt.setText("SUBNET FILL");
        const fillFrac = s.snake.segments.length / Math.max(1, s.board.walkableCount);
        this.quotaBarTxt.setText(asciiBar(fillFrac, 8));
        this.quotaValTxt.setText(`${(fillFrac * 100).toFixed(1)}%`);
        this.quotaSubTxt.setText(`MAX ${String(s.maxLength).padStart(3, "0")}`);
      }

      if (s.config.mod === "hack") {
        this.flowValTxt.setText(`×${s.flowMult} CHAIN`).setColor(s.flowMult >= 3 ? theme.ok.css : theme.warn.css);
        this.flowBarTxt.setText(asciiBar(s.flowTimer / C.FLOW_WINDOW_SEC, 8)).setColor(s.flowMult >= 3 ? theme.ok.css : theme.warn.css);
        this.flowSubTxt.setText(s.flowTimer > 0 ? `${s.flowTimer.toFixed(1)}s WINDOW` : "EAT TO LINK");

        if (s.zeroDay) {
          this.zeroDayValTxt.setText(`LIVE ${s.zeroDay.ttl.toFixed(1)}s`).setColor(theme.warn.css);
          this.zeroDaySubTxt.setText(`+${C.ZERODAY_POINTS * s.flowMult} PTS`).setColor(theme.ink.css);
        } else {
          const rem = C.ZERODAY_EVERY_PKTS - (s.pktsEatenTotal % C.ZERODAY_EVERY_PKTS);
          this.zeroDayValTxt.setText("STANDBY").setColor(theme.muted.css);
          this.zeroDaySubTxt.setText(`IN ${rem} PKT`).setColor(theme.muted.css);
        }

        if (s.chip) {
          const col = s.chip.kind === "trim" ? theme.ok : s.chip.kind === "slw" ? theme.info : theme.accentAlt;
          this.chipValTxt.setText(s.chip.label).setColor(col.css);
          this.chipSubTxt.setText(`${s.chip.ttl.toFixed(1)}s TTL`).setColor(col.css);
        } else {
          this.chipValTxt.setText("SCANNING").setColor(theme.muted.css);
          this.chipSubTxt.setText("TRM/SLW/GHS").setColor(theme.muted.css);
        }
      } else {
        this.flowValTxt.setText("×1 PURE").setColor(theme.muted.css);
        this.flowBarTxt.setText("[────────]").setColor(theme.muted.css);
        this.flowSubTxt.setText("MODS OFF");
        this.zeroDayValTxt.setText("DISABLED").setColor(theme.muted.css);
        this.zeroDaySubTxt.setText("PURE RULES").setColor(theme.muted.css);
        this.chipValTxt.setText("DISABLED").setColor(theme.muted.css);
        this.chipSubTxt.setText("PURE RULES").setColor(theme.muted.css);
      }
    }

    syncHud() {
      const s = this.state;
      const rightText =
        s.config.mode === "sectors"
          ? `${String(s.sectorPktsEaten).padStart(2, "0")}/${String(s.sectorQuota).padStart(2, "0")}`
          : `LEN ${String(s.snake.segments.length).padStart(3, "0")}`;
      const badge = Logic.modeBadge(s.config, s.sector);
      const muted = audio.isMuted();
      const sig = `${s.phase}|${badge}|${s.score}|${s.effectiveTps.toFixed(1)}|${s.bestScore}|${rightText}|${muted}`;
      if (sig === this.hudSig) return;
      this.hudSig = sig;

      shell.setHud({
        phase: s.phase,
        stage: badge,
        values: {
          score: formatScore(s.score),
          speed: s.effectiveTps.toFixed(1),
          best: formatScore(s.bestScore),
        },
        tones: {
          speed: s.overclockActive ? "warn" : s.slwTimer > 0 ? "info" : "",
        },
        livesText: rightText,
        livesLow: false,
        muted,
      });

      if (s.phase === "title") shell.setKeys(TITLE_KEYS);
      else shell.setKeys(s.config.mod === "hack" ? PLAY_KEYS_HACK : PLAY_KEYS_PURE);
    }

    syncOverlay(force = false) {
      const s = this.state;
      if (!force && this.lastOverlayPhase === s.phase) return;
      this.lastOverlayPhase = s.phase;

      if (s.phase === "playing" || s.phase === "ready" || s.phase === "dying") {
        shell.hideOverlay();
        return;
      }

      if (s.phase === "title") {
        const cfg = s.config;
        const activeModeId =
          cfg.mode === "endless" ? "endless" : s.unlockedSector === 1 ? "sectors" : `s${cfg.startSector}`;
        const pickMode = (id) => {
          this.titleRow = 0;
          if (id === "endless") Logic.setConfig(s, { mode: "endless" });
          else if (id === "sectors") Logic.setConfig(s, { mode: "sectors", startSector: 1 });
          else Logic.setConfig(s, { mode: "sectors", startSector: Number(id.slice(1)) || 1 });
          savePrefs(s.config);
          Logic.setConfig(s, { bestScore: HA.storage.getBest(Logic.bestKey(s.config)) });
          this.rebuildArenaVisuals();
          this.syncEntities(this.time.now);
          this.syncTelemetry();
          this.syncHud();
          this.syncOverlay(true);
          audio.uiTick();
        };

        const modeOpts = [];
        if (s.unlockedSector === 1) {
          modeOpts.push({ label: "SECTORS", active: activeModeId === "sectors", onClick: () => pickMode("sectors") });
        } else {
          for (let i = 1; i <= s.unlockedSector; i += 1) {
            const id = `s${i}`;
            modeOpts.push({ label: `S${formatSector(i)}`, active: activeModeId === id, onClick: () => pickMode(id) });
          }
        }
        modeOpts.push({ label: "ENDLESS", active: activeModeId === "endless", onClick: () => pickMode("endless") });

        const pickOpt = (rowIdx, key, val, rebuild = false) => {
          this.titleRow = rowIdx;
          Logic.setConfig(s, { [key]: val });
          savePrefs(s.config);
          Logic.setConfig(s, { bestScore: HA.storage.getBest(Logic.bestKey(s.config)) });
          if (rebuild) {
            this.rebuildArenaVisuals();
            this.syncEntities(this.time.now);
          }
          this.syncTelemetry();
          this.syncHud();
          this.syncOverlay(true);
          audio.uiTick();
        };

        const startLabel =
          cfg.mode === "sectors" ? `Start Sector ${formatSector(cfg.startSector)}` : "Start Endless";

        shell.showOverlay({
          badge: "HAYATO // ARCADE-07",
          asciiArt: TITLE_ASCII,
          subtitle: "Consume packets, chain flow, hold SPACE to overclock.",
          configRows: [
            { label: "MODE", focused: this.titleRow === 0, options: modeOpts },
            {
              label: "WALLS",
              focused: this.titleRow === 1,
              options: [
                { label: "SOLID", active: cfg.walls === "solid", onClick: () => pickOpt(1, "walls", "solid", true) },
                { label: "WRAP", active: cfg.walls === "wrap", onClick: () => pickOpt(1, "walls", "wrap", true) },
              ],
            },
            {
              label: "MODS",
              focused: this.titleRow === 2,
              options: [
                { label: "HACK", active: cfg.mod === "hack", onClick: () => pickOpt(2, "mod", "hack", false) },
                { label: "PURE", active: cfg.mod === "pure", onClick: () => pickOpt(2, "mod", "pure", false) },
              ],
            },
            {
              label: "CAP",
              focused: this.titleRow === 3,
              options: [
                { label: "NORMAL", active: cfg.cap === "normal", onClick: () => pickOpt(3, "cap", "normal", false) },
                { label: "FAST", active: cfg.cap === "fast", onClick: () => pickOpt(3, "cap", "fast", false) },
                { label: "TURBO", active: cfg.cap === "turbo", onClick: () => pickOpt(3, "cap", "turbo", false) },
              ],
            },
          ],
          stats: [
            ["BEST", formatScore(s.bestScore), "ok"],
            ["UNLOCKED", `S${formatSector(s.unlockedSector)}`, "accent"],
            ["SPEED CAP", `${Logic.CAPS[cfg.cap].capTps.toFixed(1)} TPS`, ""],
          ],
          actions: [
            { key: "SPACE", label: startLabel, primary: true, onClick: () => this.startNewRun() },
            { key: "ESC", label: "Library", onClick: () => HA.quitToLibrary(shell) },
          ],
        });
        return;
      }

      if (s.phase === "paused") {
        shell.showOverlay({
          badge: "BUS SUSPENDED",
          title: "PAUSED",
          subtitle: `${Logic.modeBadge(s.config, s.sector)} · ${s.sectorName}`,
          stats: [
            ["SCORE", formatScore(s.score), ""],
            ["LENGTH", String(s.snake.segments.length).padStart(3, "0"), "ok"],
            ["SPEED", `${s.effectiveTps.toFixed(1)} TPS`, "accent"],
          ],
          actions: [
            {
              key: "SPACE",
              label: "Resume",
              primary: true,
              onClick: () => {
                Logic.resumeGame(s);
                this.syncOverlay(true);
                this.syncHud();
                audio.uiTick();
              },
            },
            { key: "R", label: "Restart", onClick: () => this.startNewRun(1) },
            {
              key: "T",
              label: "Setup",
              onClick: () => {
                Logic.returnToTitle(s);
                this.rebuildArenaVisuals();
                this.syncEntities(this.time.now);
                this.syncTelemetry();
                this.syncOverlay(true);
                this.syncHud();
                audio.uiTick();
              },
            },
            { key: "ESC", label: "Library", onClick: () => HA.quitToLibrary(shell) },
          ],
        });
        return;
      }

      if (s.phase === "sector_clear") {
        shell.showOverlay({
          badge: `SECTOR ${formatSector(s.sector)} BREACHED`,
          title: `${s.sectorName} CLEAR`,
          subtitle: `Checkpoint locked · Next: Sector ${formatSector(s.sector + 1)}`,
          stats: [
            ["SECTOR BONUS", `+${s.sectorClearBonus}`, "ok"],
            ["MAX FLOW", `×${s.maxFlow}`, "warn"],
            ["SCORE", formatScore(s.score), ""],
          ],
          actions: [
            {
              key: "SPACE",
              label: `Enter Sector ${formatSector(s.sector + 1)}`,
              primary: true,
              onClick: () => this.proceedNextSector(),
            },
            { key: "ESC", label: "Library", onClick: () => HA.quitToLibrary(shell) },
          ],
        });
        return;
      }

      if (s.phase === "game_over") {
        const isSectors = s.config.mode === "sectors";
        const headline = s.perfectClear ? "SUBNET CONSUMED" : "SEGFAULT // HALT";
        const sub = s.perfectClear
          ? "100% of grid cells occupied — perfect Endless run!"
          : s.crashReason === "wall"
            ? `Firewall impact on ${s.sectorName}`
            : `Self-collision at length ${String(s.snake.segments.length).padStart(3, "0")}`;

        const actions = [];
        if (isSectors) {
          actions.push({
            key: "SPACE",
            label: `Continue S${formatSector(s.sector)}`,
            primary: true,
            onClick: () => this.continueCurrentSector(),
          });
          actions.push({
            key: "N",
            label: "New Run S01",
            onClick: () => this.startNewRun(1),
          });
        } else {
          actions.push({
            key: "SPACE",
            label: "Play Again",
            primary: true,
            onClick: () => this.startNewRun(1),
          });
        }
        actions.push({
          key: "T",
          label: "Setup",
          onClick: () => {
            Logic.returnToTitle(s);
            this.rebuildArenaVisuals();
            this.syncEntities(this.time.now);
            this.syncTelemetry();
            this.syncOverlay(true);
            this.syncHud();
            audio.uiTick();
          },
        });
        actions.push({ key: "ESC", label: "Library", onClick: () => HA.quitToLibrary(shell) });

        shell.showOverlay({
          badge: s.isNewBest ? "NEW HIGH SCORE!" : "BUS TERMINATED",
          title: headline,
          subtitle: sub,
          stats: [
            ["SCORE", formatScore(s.score), ""],
            ["BEST", formatScore(s.bestScore), s.isNewBest ? "ok" : ""],
            ["MAX LEN", String(s.maxLength).padStart(3, "0"), "accent"],
            ["MAX FLOW", `×${s.maxFlow}`, "warn"],
          ],
          actions,
        });
      }
    }

    update(time, delta) {
      const snap = input.poll();
      const j = snap.justPressed;
      const phase = this.state.phase;

      if (j.mute) {
        audio.toggleMute();
        shell.setHud({ muted: audio.isMuted() });
      }

      if (phase === "title") {
        if (j.escape) {
          HA.quitToLibrary(shell);
          return;
        }
        if (j.up) {
          this.titleRow = (this.titleRow + 3) % 4;
          audio.uiTick();
          this.syncOverlay(true);
        } else if (j.down) {
          this.titleRow = (this.titleRow + 1) % 4;
          audio.uiTick();
          this.syncOverlay(true);
        }
        if (j.left || j.right) {
          this.mutateTitleOption(this.titleRow, j.right ? 1 : -1);
        }
        if (j.action) {
          this.startNewRun();
          return;
        }
        this.syncEntities(time);
        this.syncTelemetry();
        return;
      }

      if (this.newRunQueued) {
        this.newRunQueued = false;
        this.startNewRun(1);
        return;
      }

      if (j.escape) {
        if (phase === "paused" || phase === "sector_clear" || phase === "game_over") {
          HA.quitToLibrary(shell);
          return;
        }
        Logic.pauseGame(this.state);
        this.syncOverlay(true);
        this.syncHud();
        return;
      }

      if (j.pause) {
        if (phase === "paused") {
          Logic.resumeGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
          audio.uiTick();
          return;
        }
        if (phase === "playing" || phase === "ready") {
          Logic.pauseGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
          audio.uiTick();
          return;
        }
      }

      if (j.setup && (phase === "paused" || phase === "game_over")) {
        Logic.returnToTitle(this.state);
        this.rebuildArenaVisuals();
        this.syncEntities(time);
        this.syncTelemetry();
        this.syncOverlay(true);
        this.syncHud();
        audio.uiTick();
        return;
      }

      if (j.restart) {
        this.startNewRun(1);
        return;
      }

      if (j.action) {
        if (phase === "paused") {
          Logic.resumeGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
          audio.uiTick();
          return;
        }
        if (phase === "sector_clear") {
          this.proceedNextSector();
          return;
        }
        if (phase === "game_over") {
          if (this.state.config.mode === "sectors") this.continueCurrentSector();
          else this.startNewRun(1);
          return;
        }
      }

      // Gamepad / edge directional fallback into 2-deep turn queue
      if (phase === "playing" || phase === "ready") {
        if (j.up) Logic.enqueueTurn(this.state, "up");
        else if (j.down) Logic.enqueueTurn(this.state, "down");
        else if (j.left) Logic.enqueueTurn(this.state, "left");
        else if (j.right) Logic.enqueueTurn(this.state, "right");
      }

      // Sector clear wall flash
      if (this.sectorFlashMs > 0) {
        this.sectorFlashMs = Math.max(0, this.sectorFlashMs - delta);
        const useFlash = !theme.reducedMotion && Math.floor(this.sectorFlashMs / 120) % 2 === 1;
        this.arenaImg.setTexture(useFlash ? this.arenaFlashKey : this.arenaBaseKey);
      }

      // Floating callouts & warp portal flares
      for (const p of this.popupPool) {
        if (!p.active) continue;
        p.life += delta;
        if (p.life >= p.maxLife) {
          p.active = false;
          p.txt.setVisible(false);
        } else {
          const u = p.life / p.maxLife;
          p.txt.y += (p.vy * delta) / 1000;
          p.txt.setAlpha(1 - u * u);
        }
      }

      for (const fl of this.warpFlares) {
        if (!fl.active) continue;
        fl.life += delta;
        if (fl.life >= fl.maxLife) {
          fl.active = false;
          fl.sp.setAlpha(0);
        } else {
          fl.sp.setAlpha(0.95 * (1 - fl.life / fl.maxLife));
        }
      }

      if (this.hitStopMs > 0) {
        this.hitStopMs = Math.max(0, this.hitStopMs - delta);
        return;
      }

      if (phase === "playing" || phase === "ready" || phase === "dying") {
        const overclockHeld = phase === "playing" && (snap.actionHeld || this.pointerOverclock);
        const events = Logic.step(this.state, { overclock: overclockHeld }, delta / 1000);
        if (events.length > 0) {
          this.handleEvents(events);
          this.syncOverlay();
        }

        // Overclock exhaust sparks & subtle synth hum
        if (this.state.phase === "playing" && this.state.overclockActive) {
          this.boostSparkMs += delta;
          if (!theme.reducedMotion && this.boostSparkMs >= 90) {
            this.boostSparkMs = 0;
            const head = this.state.snake.segments[0];
            const d = Logic.DIRS[this.state.snake.dir];
            const ang = (Math.atan2(-d.dy, -d.dx) * 180) / Math.PI;
            HA.ascii.emitSparks(this.sparkEmitter, {
              x: Logic.tileToPxX(head.c) - d.dx * 10,
              y: Logic.tileToPxY(head.r) - d.dy * 10,
              angleMin: ang - 35,
              angleMax: ang + 35,
              speedMin: 40,
              speedMax: 110,
              colorInt: theme.warn.int,
              count: 2,
              keys: ["fx:dot", "fx:shade"],
              reducedMotion: false,
            });
          }
          this.boostHumMs += delta;
          if (this.boostHumMs >= 130) {
            this.boostHumMs = 0;
            sfx.boostHum(this.state.overclockCharge / 100);
          }
        }

        this.syncEntities(time);
        this.syncTelemetry();
        this.syncHud();
      }
    }
  }

  HA.fontsReady(350).then(() => {
    const config = HA.createPhaserConfig({
      width: C.WIDTH,
      height: C.HEIGHT,
      parent: "ha-canvas-mount",
      scene: SnakeScene,
      theme,
    });
    new Phaser.Game(config);
  });
})();
