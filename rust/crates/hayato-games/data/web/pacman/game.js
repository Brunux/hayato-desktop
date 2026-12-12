/* Pac-Man // Root Maze — Phaser 3.90 Cyberdeck ASCII Maze & Daemon Renderer
 *
 * Uses HayatoArcade (`_shared/hayato-arcade.js`) + PacmanLogic (`logic.js`).
 * Pre-bakes 6-pass circuit-trace PCB maze walls once per stage (1 quad/frame),
 * renders 4 distinct ASCII daemon archetypes (ROOT/FORK/PIPE/CRON) in normal,
 * frightened, and returning-eye states, drives flanking Cyberdeck telemetry
 * bays & live SYSLOG, and uses Phaser 3.90 HA.fx bloom/glow/shine/ring juice.
 */
(() => {
  "use strict";

  const HA = window.HayatoArcade;
  const Logic = window.PacmanLogic;
  const C = Logic.CONST;

  const PREFS_KEY = "hayato.arcade.pacman.prefs";
  const UNLOCKED_KEY = "hayato.arcade.pacman.unlockedStage";

  const TITLE_ASCII = [
    "╔══╗ ╔══╗ ╔═══     ╔╗ ╔╗ ╔══╗ ╔╗ ╔╗",
    "╠══╝ ╠══╣ ║    ═══ ║╚╦╝║ ╠══╣ ║╚╗║║",
    "╩    ╩  ╩ ╚═══     ╩ ╩ ╩ ╩  ╩ ╩ ╚═╝",
  ].join("\n");

  function loadUnlockedStage() {
    try {
      const n = Number(localStorage.getItem(UNLOCKED_KEY) || "1");
      return Number.isFinite(n) ? Math.max(1, Math.min(C.MAX_START_STAGE, Math.floor(n))) : 1;
    } catch (_) {
      return 1;
    }
  }

  function saveUnlockedStage(st) {
    const clean = Math.max(1, Math.min(C.MAX_START_STAGE, Math.floor(Number(st) || 1)));
    try {
      localStorage.setItem(UNLOCKED_KEY, String(clean));
    } catch (_) {
      /* ignore */
    }
    return clean;
  }

  function loadPrefs() {
    const unlocked = loadUnlockedStage();
    try {
      const raw = JSON.parse(localStorage.getItem(PREFS_KEY) || "{}");
      return {
        mod: Logic.MODS[raw.mod] ? raw.mod : "hack",
        speed: Logic.SPEEDS[raw.speed] ? raw.speed : "classic",
        startStage: Math.max(1, Math.min(unlocked, Math.floor(Number(raw.startStage) || 1))),
      };
    } catch (_) {
      return { mod: "hack", speed: "classic", startStage: 1 };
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

  function formatStage(s) {
    return String(Math.max(1, Math.floor(s || 1))).padStart(2, "0");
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

  const theme = HA.resolveTheme();
  const audio = HA.createAudio();
  const input = HA.createInput(audio);

  // Retro Pac-Man Cyberdeck Web Audio synth (reuses shared audio compressor & mute)
  const sfx = {
    wakaParity: 0,
    dot() {
      const f = this.wakaParity ? 440 : 340;
      this.wakaParity = 1 - this.wakaParity;
      audio.tone({ wave: "triangle", freq: f, freqEnd: f * 1.18, duration: 0.036, gain: 0.22 });
    },
    sudo() {
      const notes = [330, 440, 587.33, 880];
      notes.forEach((f, i) => audio.tone({ wave: "triangle", freq: f, duration: 0.085, gain: 0.56, delay: i * 0.045 }));
    },
    eatDaemon(chain = 1) {
      const base = 392 * Math.pow(1.22, Math.min(4, chain - 1));
      audio.tone({ wave: "square", freq: base, freqEnd: base * 1.9, duration: 0.14, gain: 0.45 });
      audio.tone({ wave: "triangle", freq: base * 1.5, freqEnd: base * 2.2, duration: 0.11, gain: 0.4, delay: 0.04 });
    },
    emp() {
      audio.tone({ wave: "sawtooth", freq: 380, freqEnd: 74, duration: 0.26, gain: 0.6 });
      audio.tone({ wave: "triangle", freq: 760, freqEnd: 200, duration: 0.18, gain: 0.4, delay: 0.03 });
    },
    bonus() {
      const notes = [523.25, 659.25, 783.99, 1046.5];
      notes.forEach((f, i) => audio.tone({ wave: "triangle", freq: f, duration: 0.08, gain: 0.52, delay: i * 0.05 }));
    },
    warp() {
      audio.tone({ wave: "sine", freq: 360, freqEnd: 920, duration: 0.09, gain: 0.28 });
    },
    hit() {
      const notes = [440, 392, 349.23, 293.66, 220, 146.83];
      notes.forEach((f, i) => audio.tone({ wave: "sawtooth", freq: f, duration: 0.11, gain: 0.44, delay: i * 0.08 }));
    },
    stageClear() {
      const notes = [523.25, 659.25, 783.99, 1046.5, 1318.5];
      notes.forEach((f, i) => audio.tone({ wave: "triangle", freq: f, duration: 0.1, gain: 0.62, delay: i * 0.065 }));
    },
    extraLife() {
      const notes = [587.33, 739.99, 880, 1174.66];
      notes.forEach((f, i) => audio.tone({ wave: "triangle", freq: f, duration: 0.09, gain: 0.58, delay: i * 0.06 }));
    },
  };

  const TITLE_KEYS = [
    { key: "↑/↓", label: "Row" },
    { key: "←/→", label: "Pick" },
    { key: "Space", label: "Start" },
    { key: "M", label: "Sound", optional: true },
  ];
  const PLAY_KEYS_HACK = [
    { key: "WASD/Arrows", label: "Move" },
    { key: "Space", label: "EMP" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
    { key: "M", label: "Sound", optional: true },
  ];
  const PLAY_KEYS_PURE = [
    { key: "WASD/Arrows", label: "Move" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
    { key: "M", label: "Sound", optional: true },
  ];

  const initPrefs = loadPrefs();
  const initBest = HA.storage.getBest(Logic.bestKey(initPrefs));

  const shell = HA.createShell({
    title: "ROOT MAZE",
    kpis: [
      { id: "score", label: "SCORE", short: "SCR", initial: "00000", tone: "ok" },
      { id: "stage", label: "NODE", short: "ND", initial: "01", tone: "warn" },
      { id: "best", label: "BEST", short: "HI", initial: formatScore(initBest), tone: "accent" },
    ],
    keys: TITLE_KEYS,
    onToggleMute: () => {
      audio.toggleMute();
      if (activeScene) activeScene.syncHud();
    },
  });

  let activeScene = null;

  const DAEMON_ROLES = {
    root: theme.danger,
    fork: theme.accent,
    pipe: theme.accentAlt,
    cron: theme.warn,
  };

  const STAGE_WALL_ROLES = [theme.accent, theme.accentAlt, theme.ok, theme.warn];

  function bakeMazeTexture(scene, key, grid, wallRole, isFlash) {
    const { bakeCanvasTexture, drawRoundedRect } = HA.ascii;
    const T = C.TILE;
    const strokeW = theme.isLight ? 2.1 : 1.75;
    const isWallAt = (c, r) => {
      if (r < 0 || r >= C.ROWS) return false;
      if (c < 0 || c >= C.COLS) return false;
      return grid.walls[r][c] === "#";
    };

    if (scene.textures.exists(key)) {
      scene.textures.remove(key);
    }

    bakeCanvasTexture(scene, key, C.MAZE_W, C.MAZE_H, (ctx) => {
      // Subtle floor dot-matrix aligned to tile centers
      ctx.fillStyle = theme.gridDot.css;
      ctx.globalAlpha = theme.isLight ? 0.35 : 0.28;
      for (let r = 0; r < C.ROWS; r += 1) {
        for (let c = 0; c < C.COLS; c += 1) {
          if (!isWallAt(c, r)) {
            ctx.fillRect(c * T + T * 0.5 - 1, r * T + T * 0.5 - 1, 2, 2);
          }
        }
      }
      ctx.globalAlpha = 1;

      // /var/run Daemon Pen floor tint & watermark
      ctx.fillStyle = rgbaCss(theme.danger, theme.isLight ? 0.06 : 0.08);
      ctx.fillRect(10 * T, 8 * T, 3 * T, T);
      ctx.font = `700 8px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.muted.css;
      ctx.globalAlpha = 0.38;
      ctx.fillText("/var/run", 11.5 * T, 8.5 * T + 0.5);
      ctx.globalAlpha = 1;

      // Pass 1 & 2: Wall substrate fills + subtle PCB ASCII texture
      const fillCol = isFlash ? theme.fill(theme.ok) : theme.fill(wallRole);
      for (let r = 0; r < C.ROWS; r += 1) {
        for (let c = 0; c < C.COLS; c += 1) {
          if (!isWallAt(c, r)) continue;
          const x = c * T;
          const y = r * T;
          const n = isWallAt(c, r - 1);
          const s = isWallAt(c, r + 1);
          const w = isWallAt(c - 1, r);
          const e = isWallAt(c + 1, r);

          const padN = n ? 0 : 2;
          const padS = s ? 0 : 2;
          const padW = w ? 0 : 2;
          const padE = e ? 0 : 2;
          const rad = !n && !s && !w && !e ? 6 : 3;

          ctx.fillStyle = fillCol.css;
          drawRoundedRect(ctx, x + padW, y + padN, T - padW - padE, T - padN - padS, rad);
          ctx.fill();

          if (!isFlash) {
            ctx.font = `700 8px ${HA.FONT_STACK}`;
            ctx.fillStyle = wallRole.css;
            ctx.globalAlpha = theme.isLight ? 0.14 : 0.18;
            const ch = n && s && w && e ? "░" : w && e && !n && !s ? "─" : n && s && !w && !e ? "│" : "·";
            ctx.fillText(ch, x + T * 0.5, y + T * 0.5 + 0.5);
            ctx.globalAlpha = 1;
          }
        }
      }

      // Pass 3 & 4: Outer circuit trace & inner double-rail hairline on exposed edges
      const edgeStroke = (inset, width, colCss, alpha, useGlow) => {
        ctx.save();
        ctx.strokeStyle = colCss;
        ctx.lineWidth = width;
        ctx.lineCap = "round";
        ctx.globalAlpha = alpha;
        if (useGlow && theme.glowBlur > 0) {
          ctx.shadowColor = colCss;
          ctx.shadowBlur = theme.glowBlur;
        }
        ctx.beginPath();
        for (let r = 0; r < C.ROWS; r += 1) {
          for (let c = 0; c < C.COLS; c += 1) {
            if (!isWallAt(c, r)) continue;
            const x = c * T;
            const y = r * T;
            const n = isWallAt(c, r - 1);
            const s = isWallAt(c, r + 1);
            const w = isWallAt(c - 1, r);
            const e = isWallAt(c + 1, r);

            if (!n) {
              ctx.moveTo(x + (w ? 0 : inset), y + inset);
              ctx.lineTo(x + T - (e ? 0 : inset), y + inset);
            }
            if (!s) {
              ctx.moveTo(x + (w ? 0 : inset), y + T - inset);
              ctx.lineTo(x + T - (e ? 0 : inset), y + T - inset);
            }
            if (!w) {
              ctx.moveTo(x + inset, y + (n ? 0 : inset));
              ctx.lineTo(x + inset, y + T - (s ? 0 : inset));
            }
            if (!e) {
              ctx.moveTo(x + T - inset, y + (n ? 0 : inset));
              ctx.lineTo(x + T - inset, y + T - (s ? 0 : inset));
            }
          }
        }
        ctx.stroke();
        ctx.restore();
      };

      edgeStroke(2.5, strokeW, isFlash ? theme.ink.css : wallRole.css, 1, !isFlash);
      edgeStroke(5.5, 0.85, theme.mix(wallRole, theme.ink, 0.35).css, 0.42, false);

      // Pass 5: Convex outer-corner PCB solder nodes
      ctx.fillStyle = theme.accentAlt.css;
      ctx.globalAlpha = 0.72;
      for (let r = 0; r < C.ROWS; r += 1) {
        for (let c = 0; c < C.COLS; c += 1) {
          if (!isWallAt(c, r)) continue;
          const x = c * T;
          const y = r * T;
          const n = isWallAt(c, r - 1);
          const s = isWallAt(c, r + 1);
          const w = isWallAt(c - 1, r);
          const e = isWallAt(c + 1, r);
          if (!n && !w) ctx.fillRect(x + 2, y + 2, 2, 2);
          if (!n && !e) ctx.fillRect(x + T - 4, y + 2, 2, 2);
          if (!s && !w) ctx.fillRect(x + 2, y + T - 4, 2, 2);
          if (!s && !e) ctx.fillRect(x + T - 4, y + T - 4, 2, 2);
        }
      }
      ctx.globalAlpha = 1;

      // Pass 6: Pen laser gate (`=`) & Warp portal mouth accents
      const gx = C.PEN_GATE_COL * T;
      const gy = C.PEN_GATE_ROW * T + T * 0.5;
      ctx.strokeStyle = theme.warn.css;
      ctx.lineWidth = 2.4;
      ctx.beginPath();
      ctx.moveTo(gx + 2, gy - 2);
      ctx.lineTo(gx + T - 2, gy - 2);
      ctx.moveTo(gx + 2, gy + 2);
      ctx.lineTo(gx + T - 2, gy + 2);
      ctx.stroke();
      ctx.font = `800 8px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.warn.css;
      ctx.fillText("◆", gx + 2, gy + 0.5);
      ctx.fillText("◆", gx + T - 2, gy + 0.5);

      // Warp tunnel mouth arrows on active warp rows
      ctx.font = `800 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.globalAlpha = 0.72;
      for (const wr of grid.warpRows) {
        const wy = wr * T + T * 0.5 + 0.5;
        ctx.fillText("◄", 6, wy);
        ctx.fillText("►", C.MAZE_W - 6, wy);
      }
      ctx.globalAlpha = 1;
    });
  }

  function bakeAllTextures(scene) {
    const { bakeCanvasTexture, drawRoundedRect, bakeSparkBank } = HA.ascii;
    const strokeW = theme.isLight ? 2.1 : 1.75;

    // 1. Static Cyberdeck Chrome Backdrop (`bg:chrome`, 960x580)
    bakeCanvasTexture(scene, "bg:chrome", C.WIDTH, C.HEIGHT, (ctx) => {
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(0, 0, C.WIDTH, C.HEIGHT);

      // Outer chassis rim
      ctx.fillStyle = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.44 : 0.42).css;
      drawRoundedRect(ctx, 4, 4, C.WIDTH - 8, C.HEIGHT - 8, 6);
      ctx.fill();

      // Top & bottom telemetry strips
      ctx.fillStyle = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.7 : 0.58).css;
      ctx.fillRect(12, 6, C.WIDTH - 24, 22);
      ctx.fillRect(12, 552, C.WIDTH - 24, 22);

      // Left & right Cyberdeck telemetry bay panels
      const bayFill = theme.bg.css;
      ctx.fillStyle = bayFill;
      drawRoundedRect(ctx, 12, C.MAZE_TOP, 114, C.MAZE_H, 4);
      ctx.fill();
      drawRoundedRect(ctx, 834, C.MAZE_TOP, 114, C.MAZE_H, 4);
      ctx.fill();

      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.4;
      drawRoundedRect(ctx, 12, C.MAZE_TOP, 114, C.MAZE_H, 4);
      ctx.stroke();
      drawRoundedRect(ctx, 834, C.MAZE_TOP, 114, C.MAZE_H, 4);
      ctx.stroke();

      // Bay section dividers & static headers
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("DAEMONS", 69, C.MAZE_TOP + 16);
      ctx.fillText("TELEMETRY", 891, C.MAZE_TOP + 16);

      ctx.strokeStyle = theme.border.css;
      ctx.globalAlpha = 0.55;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(20, C.MAZE_TOP + 28);
      ctx.lineTo(118, C.MAZE_TOP + 28);
      ctx.moveTo(842, C.MAZE_TOP + 28);
      ctx.lineTo(940, C.MAZE_TOP + 28);
      ctx.moveTo(842, C.MAZE_TOP + 140);
      ctx.lineTo(940, C.MAZE_TOP + 140);
      ctx.moveTo(842, C.MAZE_TOP + 260);
      ctx.lineTo(940, C.MAZE_TOP + 260);
      ctx.stroke();
      ctx.globalAlpha = 1;

      // Center Maze Playfield Well
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(C.MAZE_LEFT, C.MAZE_TOP, C.MAZE_W, C.MAZE_H);
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.6;
      ctx.strokeRect(C.MAZE_LEFT - 1, C.MAZE_TOP - 1, C.MAZE_W + 2, C.MAZE_H + 2);

      // Outer bezel & corner L-brackets
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      drawRoundedRect(ctx, 4, 4, C.WIDTH - 8, C.HEIGHT - 8, 6);
      ctx.stroke();

      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 2.2;
      ctx.beginPath();
      ctx.moveTo(C.MAZE_LEFT - 1, C.MAZE_TOP + 15);
      ctx.lineTo(C.MAZE_LEFT - 1, C.MAZE_TOP - 1);
      ctx.lineTo(C.MAZE_LEFT + 15, C.MAZE_TOP - 1);
      ctx.moveTo(C.MAZE_LEFT + C.MAZE_W - 15, C.MAZE_TOP - 1);
      ctx.lineTo(C.MAZE_LEFT + C.MAZE_W + 1, C.MAZE_TOP - 1);
      ctx.lineTo(C.MAZE_LEFT + C.MAZE_W + 1, C.MAZE_TOP + 15);
      ctx.moveTo(C.MAZE_LEFT - 1, C.MAZE_TOP + C.MAZE_H - 15);
      ctx.lineTo(C.MAZE_LEFT - 1, C.MAZE_TOP + C.MAZE_H + 1);
      ctx.lineTo(C.MAZE_LEFT + 15, C.MAZE_TOP + C.MAZE_H + 1);
      ctx.moveTo(C.MAZE_LEFT + C.MAZE_W - 15, C.MAZE_TOP + C.MAZE_H + 1);
      ctx.lineTo(C.MAZE_LEFT + C.MAZE_W + 1, C.MAZE_TOP + C.MAZE_H + 1);
      ctx.lineTo(C.MAZE_LEFT + C.MAZE_W + 1, C.MAZE_TOP + C.MAZE_H - 15);
      ctx.stroke();

      // Corner rivets
      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("◆", 14, 17);
      ctx.fillText("◆", C.WIDTH - 14, 17);
      ctx.fillText("◆", 14, C.HEIGHT - 17);
      ctx.fillText("◆", C.WIDTH - 14, C.HEIGHT - 17);
    });

    // 2. Hero Packet Chomper Sprites (open/half/closed + sudo variants + 4-frame death)
    const bakeHero = (key, mouthDeg, isSudo) => {
      const sz = isSudo ? 32 : 28;
      const mid = sz * 0.5;
      const r = 10.5;
      const strokeCol = isSudo ? theme.ok : theme.warn;
      const fillCol = theme.mix(theme.surface, strokeCol, theme.isLight ? 0.24 : 0.34);

      bakeCanvasTexture(scene, key, sz, sz, (ctx) => {
        if (!theme.isLight) {
          ctx.fillStyle = strokeCol.css;
          ctx.globalAlpha = isSudo ? 0.22 : 0.16;
          ctx.beginPath();
          ctx.arc(mid, mid, r + 3, 0, Math.PI * 2);
          ctx.fill();
          ctx.globalAlpha = 1;
        }
        if (isSudo) {
          ctx.save();
          ctx.strokeStyle = theme.accentAlt.css;
          ctx.lineWidth = 1.4;
          ctx.setLineDash([4, 3]);
          ctx.beginPath();
          ctx.arc(mid, mid, 14.5, 0, Math.PI * 2);
          ctx.stroke();
          ctx.restore();
        }

        const rad = (mouthDeg * Math.PI) / 180;
        ctx.fillStyle = fillCol.css;
        ctx.strokeStyle = strokeCol.css;
        ctx.lineWidth = strokeW;
        ctx.beginPath();
        if (mouthDeg > 2) {
          ctx.moveTo(mid - 1.5, mid);
          ctx.arc(mid, mid, r, rad, Math.PI * 2 - rad);
          ctx.closePath();
        } else {
          ctx.arc(mid, mid, r, 0, Math.PI * 2);
        }
        ctx.fill();
        ctx.stroke();

        // Dorsal optic & intake glyph
        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText(isSudo ? "#" : "◉", mid - 1, mid - 5);

        if (mouthDeg >= 28) {
          ctx.font = `800 10px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("<", mid + 5, mid + 0.5);
        } else if (mouthDeg > 4) {
          ctx.font = `800 8px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.accentAlt.css;
          ctx.fillText("◀", mid + 6, mid + 0.5);
        } else {
          ctx.strokeStyle = strokeCol.css;
          ctx.lineWidth = 1.3;
          ctx.beginPath();
          ctx.moveTo(mid, mid);
          ctx.lineTo(mid + r, mid);
          ctx.stroke();
        }

        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ok.css;
        ctx.fillText(mouthDeg >= 28 ? "▐" : "▒", mid - 9.5, mid + 0.5);
      });
    };

    bakeHero("hero:open", 36, false);
    bakeHero("hero:half", 18, false);
    bakeHero("hero:closed", 0, false);
    bakeHero("hero:sudo:open", 36, true);
    bakeHero("hero:sudo:half", 18, true);
    bakeHero("hero:sudo:closed", 0, true);

    for (let f = 0; f < 4; f += 1) {
      bakeCanvasTexture(scene, `hero:death:${f}`, 32, 32, (ctx) => {
        ctx.font = `800 11px ${HA.FONT_STACK}`;
        if (f === 0) {
          ctx.strokeStyle = theme.danger.css;
          ctx.lineWidth = 2;
          ctx.beginPath();
          ctx.arc(16, 16, 10, 1.0, Math.PI * 2 - 1.0);
          ctx.stroke();
          ctx.fillStyle = theme.warn.css;
          ctx.fillText("[!]", 16, 16.5);
        } else if (f === 1) {
          ctx.save();
          ctx.strokeStyle = theme.danger.css;
          ctx.lineWidth = 1.8;
          ctx.setLineDash([4, 3]);
          ctx.beginPath();
          ctx.arc(16, 16, 9, 1.8, Math.PI * 2 - 1.8);
          ctx.stroke();
          ctx.restore();
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("▒×▒", 16, 16.5);
        } else if (f === 2) {
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("╭", 7, 8);
          ctx.fillText("╮", 25, 8);
          ctx.fillText("╰", 7, 25);
          ctx.fillText("╯", 25, 25);
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("×", 16, 16.5);
        } else {
          ctx.fillStyle = theme.warn.css;
          ctx.fillText("*", 8, 9);
          ctx.fillText("*", 24, 24);
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("+", 24, 9);
          ctx.fillText("+", 8, 24);
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("·", 16, 16.5);
        }
      });
    }

    // 3. Four Distinct Hacker Daemons (ROOT, FORK, PIPE, CRON) + Frightened + Returning Eyes
    const bakeDaemon = (id, role, frame) => {
      bakeCanvasTexture(scene, `daemon:${id}:${frame}`, 28, 28, (ctx) => {
        if (!theme.isLight) {
          ctx.fillStyle = role.css;
          ctx.globalAlpha = 0.16;
          ctx.beginPath();
          ctx.arc(14, 14, 13, 0, Math.PI * 2);
          ctx.fill();
          ctx.globalAlpha = 1;
        }
        ctx.fillStyle = theme.fill(role).css;
        ctx.strokeStyle = role.css;
        ctx.lineWidth = strokeW;

        if (id === "pipe") {
          drawChipPath(ctx, 4, 5, 20, 17, 5);
          ctx.fill();
          ctx.stroke();
        } else {
          drawRoundedRect(ctx, 4, 5, 20, 17, id === "fork" ? 3 : 7);
          ctx.fill();
          ctx.stroke();
        }

        // Distinct color-independent top crests & side accents
        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = role.css;
        if (id === "root") {
          ctx.fillText("▲", 8, 4.5);
          ctx.fillText("▲", 20, 4.5);
        } else if (id === "fork") {
          ctx.fillText("╔╦╗", 14, 4.5);
        } else if (id === "pipe") {
          ctx.fillText("◄", 2.5, 14);
          ctx.fillText("►", 25.5, 14);
        } else {
          ctx.fillText("◆", 14, 4);
        }

        // Distinct eye glyphs
        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        const eyeCh = id === "root" ? "◆" : id === "fork" ? "◉" : id === "pipe" ? "■" : "◎";
        ctx.fillText(eyeCh, 10, 11.5);
        ctx.fillText(eyeCh, 18, 11.5);

        // 2-char process tag
        const tag = id === "root" ? "R#" : id === "fork" ? "F2" : id === "pipe" ? "P|" : "C*";
        ctx.font = `800 7.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText(tag, 14, 18);

        // Animated 2-frame skirt
        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = role.css;
        const skirt =
          id === "root"
            ? frame === "a"
              ? "▄▀▄"
              : "▀▄▀"
            : id === "fork"
              ? frame === "a"
                ? "▌ ▐"
                : "▐ ▌"
              : id === "pipe"
                ? frame === "a"
                  ? "╞═╡"
                  : "═╪═"
                : frame === "a"
                  ? "▪▫▪"
                  : "▫▪▫";
        ctx.fillText(skirt, 14, 24);
      });
    };

    for (const def of Logic.DAEMON_DEFS) {
      bakeDaemon(def.id, DAEMON_ROLES[def.id], "a");
      bakeDaemon(def.id, DAEMON_ROLES[def.id], "b");
    }

    // Frightened hollow dashed cages (a, b, warn)
    for (const frame of ["a", "b"]) {
      bakeCanvasTexture(scene, `daemon:fright:${frame}`, 28, 28, (ctx) => {
        ctx.fillStyle = rgbaCss(theme.info, theme.isLight ? 0.14 : 0.22);
        drawRoundedRect(ctx, 4, 4, 20, 20, 5);
        ctx.fill();
        ctx.save();
        ctx.strokeStyle = theme.info.css;
        ctx.lineWidth = strokeW;
        ctx.setLineDash([4, 2]);
        drawRoundedRect(ctx, 4, 4, 20, 20, 5);
        ctx.stroke();
        ctx.restore();

        ctx.font = `800 7px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.accentAlt.css;
        ctx.fillText("[!]", 14, 5.5);
        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText("▫", 10, 12);
        ctx.fillText("▫", 18, 12);
        ctx.fillStyle = theme.accentAlt.css;
        ctx.fillText(frame === "a" ? "~~~" : "╌╌╌", 14, 19);
      });
    }

    bakeCanvasTexture(scene, "daemon:fright:warn", 28, 28, (ctx) => {
      ctx.fillStyle = theme.fill(theme.warn).css;
      drawRoundedRect(ctx, 4, 4, 20, 20, 5);
      ctx.fill();
      ctx.strokeStyle = theme.warn.css;
      ctx.lineWidth = strokeW;
      drawRoundedRect(ctx, 4, 4, 20, 20, 5);
      ctx.stroke();

      ctx.font = `800 7px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.danger.css;
      ctx.fillText("[!]", 14, 5.5);
      ctx.font = `800 8px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("×", 10, 12);
      ctx.fillText("×", 18, 12);
      ctx.fillText("~~~", 14, 19);
    });

    // Returning optic eyes (4 directions)
    const eyeOffsets = {
      right: [1.8, 0],
      left: [-1.8, 0],
      up: [0, -1.8],
      down: [0, 1.8],
    };
    for (const [dirName, [ox, oy]] of Object.entries(eyeOffsets)) {
      bakeCanvasTexture(scene, `daemon:eyes:${dirName}`, 28, 28, (ctx) => {
        ctx.font = `700 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.muted.css;
        ctx.globalAlpha = 0.34;
        ctx.fillText("╭", 5, 7);
        ctx.fillText("╮", 23, 7);
        ctx.fillText("╰", 5, 22);
        ctx.fillText("╯", 23, 22);
        ctx.globalAlpha = 1;

        for (const ex of [10, 18]) {
          ctx.fillStyle = theme.bg.css;
          ctx.beginPath();
          ctx.arc(ex, 14, 4.4, 0, Math.PI * 2);
          ctx.fill();
          ctx.strokeStyle = theme.ink.css;
          ctx.lineWidth = 1.5;
          ctx.stroke();
          ctx.font = `800 7px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.accentAlt.css;
          ctx.fillText("▪", ex + ox, 14 + oy);
        }
      });
    }

    // 4. Data Packet Dot, [SU] Sudo Root Pellets, Bonus Exploit Chips, & FX
    bakeCanvasTexture(scene, "item:dot", 12, 12, (ctx) => {
      ctx.font = `800 8px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.mix(theme.ink, theme.accentAlt, 0.32).css;
      ctx.fillText("▪", 6, 6.5);
    });

    for (const frame of ["a", "b"]) {
      const role = frame === "a" ? theme.ok : theme.warn;
      const alt = frame === "a" ? theme.warn : theme.ok;
      bakeCanvasTexture(scene, `item:sudo:${frame}`, 26, 26, (ctx) => {
        if (!theme.isLight) {
          ctx.fillStyle = role.css;
          ctx.globalAlpha = 0.2;
          drawChipPath(ctx, 1, 1, 24, 24, 5);
          ctx.fill();
          ctx.globalAlpha = 1;
        }
        ctx.fillStyle = theme.fill(role).css;
        drawChipPath(ctx, 2, 2, 22, 22, 5);
        ctx.fill();
        ctx.strokeStyle = role.css;
        ctx.lineWidth = strokeW;
        drawChipPath(ctx, 2, 2, 22, 22, 5);
        ctx.stroke();

        ctx.font = `800 7px ${HA.FONT_STACK}`;
        ctx.fillStyle = alt.css;
        ctx.fillText("┌", 5, 6);
        ctx.fillText("┐", 21, 6);
        ctx.fillText("└", 5, 20.5);
        ctx.fillText("┘", 21, 20.5);

        ctx.font = `800 9px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText("[SU]", 13, 13.5);
      });
    }

    const chipDefs = [
      ["ssh", "[SSH]", theme.accentAlt],
      ["gpg", "[GPG]", theme.ok],
      ["key", "[KEY]", theme.warn],
      ["0day", "[0DAY]", theme.danger],
    ];
    for (const [k, label, role] of chipDefs) {
      bakeCanvasTexture(scene, `item:chip:${k}`, 36, 22, (ctx) => {
        drawChipPath(ctx, 2, 2, 32, 18, 4);
        ctx.fillStyle = theme.fill(role).css;
        ctx.fill();
        ctx.strokeStyle = role.css;
        ctx.lineWidth = strokeW;
        drawChipPath(ctx, 2, 2, 32, 18, 4);
        ctx.stroke();

        ctx.font = `800 8.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText(label, 18, 11.5);
      });
    }

    bakeCanvasTexture(scene, "fx:sudo_wash", C.MAZE_W, C.MAZE_H, (ctx, w, h) => {
      ctx.strokeStyle = theme.ok.css;
      ctx.lineWidth = 4;
      ctx.globalAlpha = 0.55;
      ctx.strokeRect(2, 2, w - 4, h - 4);
      ctx.fillStyle = rgbaCss(theme.ok, theme.isLight ? 0.06 : 0.09);
      ctx.fillRect(0, 0, w, h);
      ctx.globalAlpha = 1;
    });

    bakeCanvasTexture(scene, "fx:warp_gate", 10, 28, (ctx) => {
      ctx.fillStyle = rgbaCss(theme.accentAlt, 0.35);
      ctx.fillRect(0, 0, 10, 28);
      ctx.font = `800 11px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("║", 5, 14.5);
    });

    bakeCanvasTexture(scene, "fx:trail_eyes", 12, 12, (ctx) => {
      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("░", 6, 6.5);
    });

    bakeSparkBank(scene);
  }

  class PacmanScene extends Phaser.Scene {
    constructor() {
      super("PacmanScene");
      const prefs = loadPrefs();
      const unlocked = loadUnlockedStage();
      this.state = Logic.createInitialState({
        mod: prefs.mod,
        speed: prefs.speed,
        unlockedStage: unlocked,
        startStage: prefs.startStage,
        bestScore: HA.storage.getBest(Logic.bestKey(prefs)),
        seed: (Date.now() ^ 0x5041434d) >>> 0,
      });

      this.titleRow = 0; // 0=MODS, 1=SPEED, 2=START NODE
      this.lastOverlayKey = "";
      this.hitStopMs = 0;
      this.newRunQueued = false;
      this.builtMazeKey = "";
      this.focalFxCount = 0;

      this.dotSprites = new Map();
      this.sudoSprites = new Map();
      this.daemonSprites = new Map();
      this.daemonBayTexts = [];
      this.popupPool = [];
      this.eyeTrailPool = [];
      this.eyeTrailCursor = 0;
      this.eyeTrailTickMs = 0;
      this.stageFlashMs = 0;
      this.bonusSprite = null;
      this.bonusHasShine = false;
      this.heroGlow = null;
    }

    create() {
      activeScene = this;
      bakeAllTextures(this);

      HA.fx.applyCameraAtmosphere(this, theme, { bloomStrength: 1.05, bloomBlur: 0.8, vignetteStrength: 0.15 });

      // Static chrome backdrop
      this.add.image(C.CENTER_X, C.CENTER_Y, "bg:chrome").setDisplaySize(C.WIDTH, C.HEIGHT).setDepth(0);

      // Maze image (1 static quad per stage!)
      this.mazeImg = this.add.image(C.MAZE_LEFT + C.MAZE_W * 0.5, C.MAZE_TOP + C.MAZE_H * 0.5, "bg:chrome").setDepth(1);

      // Sudo Overclock subtle maze wash
      this.sudoWash = this.add
        .image(C.MAZE_LEFT + C.MAZE_W * 0.5, C.MAZE_TOP + C.MAZE_H * 0.5, "fx:sudo_wash")
        .setDisplaySize(C.MAZE_W, C.MAZE_H)
        .setAlpha(0)
        .setDepth(2);

      // Warp flare strips
      this.warpFlareL = this.add.image(C.MAZE_LEFT + 5, C.CENTER_Y, "fx:warp_gate").setAlpha(0).setDepth(3);
      this.warpFlareR = this.add.image(C.MAZE_LEFT + C.MAZE_W - 5, C.CENTER_Y, "fx:warp_gate").setAlpha(0).setDepth(3);

      // Returning-eyes trail pool (12 sprites)
      for (let i = 0; i < 12; i += 1) {
        const sp = this.add.image(-100, -100, "fx:trail_eyes").setDisplaySize(12, 12).setAlpha(0).setDepth(5);
        this.eyeTrailPool.push({ sp, active: false, life: 0, maxLife: 220 });
      }

      // Hero Packet Chomper (Focal PostFX Slot #1)
      this.heroSprite = this.add
        .image(Logic.tileToPxX(this.state.player.x), Logic.tileToPxY(this.state.player.y), "hero:open")
        .setDisplaySize(28, 28)
        .setDepth(6);
      this.heroGlow = HA.fx.applySpriteGlow(this, this.heroSprite, theme.warn.int, theme, 1.7, 7);
      if (this.heroGlow) this.focalFxCount += 1;

      // 4 Daemon sprites
      for (const def of Logic.DAEMON_DEFS) {
        const sp = this.add.image(-100, -100, `daemon:${def.id}:a`).setDisplaySize(28, 28).setDepth(7);
        this.daemonSprites.set(def.id, sp);
      }

      // In-maze READY banner
      this.readyBanner = this.add
        .text(Logic.tileToPxX(11.5), Logic.tileToPxY(10.5), "READY!", {
          fontFamily: HA.FONT_STACK,
          fontSize: "14px",
          fontStyle: "bold",
          color: theme.warn.css,
          stroke: theme.bg.css,
          strokeThickness: 4,
        })
        .setOrigin(0.5)
        .setDepth(12)
        .setVisible(false);

      // Top & Bottom Bezel Telemetry Strips (Depth 13)
      const textRes = Math.min(window.devicePixelRatio || 1, 2);
      this.topLeftText = this.add
        .text(28, 17, "NODE 01 :: DMZ RING", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.ok.css,
          resolution: textRes,
        })
        .setOrigin(0, 0.5)
        .setDepth(13);

      this.topMidText = this.add
        .text(C.CENTER_X, 17, "WAVE: SCATTER 07.0s", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.accentAlt.css,
          resolution: textRes,
        })
        .setOrigin(0.5, 0.5)
        .setDepth(13);

      this.topRightText = this.add
        .text(932, 17, "root@maze06", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.muted.css,
          resolution: textRes,
        })
        .setOrigin(1, 0.5)
        .setDepth(13);

      this.syslogText = this.add
        .text(28, 563, "> SYSLOG: ROOT MAZE ONLINE :: SELECT START NODE", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.accentAlt.css,
          resolution: textRes,
        })
        .setOrigin(0, 0.5)
        .setDepth(13);

      // Left Bay: Live Daemon PID/State Monitor
      this.daemonBayTexts = Logic.DAEMON_DEFS.map((def, idx) => {
        const y0 = C.MAZE_TOP + 52 + idx * 82;
        const nameTxt = this.add
          .text(22, y0, `0${idx + 1} ${def.name} [${def.tag}]`, {
            fontFamily: HA.FONT_STACK,
            fontSize: "10px",
            fontStyle: "bold",
            color: DAEMON_ROLES[def.id].css,
            resolution: textRes,
          })
          .setOrigin(0, 0.5)
          .setDepth(13);
        const stateTxt = this.add
          .text(22, y0 + 18, "   PEN", {
            fontFamily: HA.FONT_STACK,
            fontSize: "9.5px",
            fontStyle: "bold",
            color: theme.muted.css,
            resolution: textRes,
          })
          .setOrigin(0, 0.5)
          .setDepth(13);
        return { id: def.id, nameTxt, stateTxt, last: "" };
      });

      // Right Bay: Packets, [EMP] Skill, & Stage Exploit Monitor
      this.pktTitle = this.add
        .text(891, C.MAZE_TOP + 48, "PACKETS", {
          fontFamily: HA.FONT_STACK,
          fontSize: "9px",
          fontStyle: "bold",
          color: theme.muted.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(13);
      this.pktBar = this.add
        .text(891, C.MAZE_TOP + 72, "[░░░░░░░░]", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.ok.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(13);
      this.pktCount = this.add
        .text(891, C.MAZE_TOP + 94, "000 / 150", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.ink.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(13);

      this.empTitle = this.add
        .text(891, C.MAZE_TOP + 162, "SKILL [EMP]", {
          fontFamily: HA.FONT_STACK,
          fontSize: "9px",
          fontStyle: "bold",
          color: theme.accentAlt.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(13);
      this.empPips = this.add
        .text(891, C.MAZE_TOP + 190, "◉ ○", {
          fontFamily: HA.FONT_STACK,
          fontSize: "15px",
          fontStyle: "bold",
          color: theme.accentAlt.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(13);
      this.empHint = this.add
        .text(891, C.MAZE_TOP + 216, "[SPACE] PULSE", {
          fontFamily: HA.FONT_STACK,
          fontSize: "9px",
          fontStyle: "bold",
          color: theme.muted.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(13);

      this.expTitle = this.add
        .text(891, C.MAZE_TOP + 282, "EXPLOIT", {
          fontFamily: HA.FONT_STACK,
          fontSize: "9px",
          fontStyle: "bold",
          color: theme.warn.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(13);
      this.expVal = this.add
        .text(891, C.MAZE_TOP + 308, "[SSH] +300", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.warn.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(13);
      this.expSub = this.add
        .text(891, C.MAZE_TOP + 332, "30% / 70% PKTS", {
          fontFamily: HA.FONT_STACK,
          fontSize: "8.5px",
          fontStyle: "bold",
          color: theme.muted.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(13);

      // Pooled floating ASCII callouts (12 Text objects, bg-stroked for maze readability)
      for (let i = 0; i < 12; i += 1) {
        const txt = this.add
          .text(-200, -200, "", {
            fontFamily: HA.FONT_STACK,
            fontSize: "14px",
            fontStyle: "bold",
            color: theme.ink.css,
            stroke: theme.bg.css,
            strokeThickness: 3,
            resolution: textRes,
          })
          .setOrigin(0.5)
          .setDepth(12)
          .setVisible(false);
        this.popupPool.push({ txt, active: false, life: 0, maxLife: 720, vy: -34 });
      }

      // Shared Additive Phaser 3.90 spark emitter
      this.sparkEmitter = this.add
        .particles(0, 0, "fx:star", {
          speed: { min: 65, max: 210 },
          angle: { min: 0, max: 360 },
          gravityY: 0,
          lifespan: { min: 220, max: 420 },
          alpha: { start: 1, end: 0 },
          scale: { start: 0.65, end: 0.24 },
          emitting: false,
        })
        .setDepth(10);
      HA.fx.applySparkBlend(this.sparkEmitter, theme);

      // Subtle CRT scanlines
      HA.fx.createScanlineOverlay(this, C.WIDTH, C.HEIGHT, theme, 40);

      // Dedicated `N` key listener for New Run (Stage 01) on game_over (zero Alt conflict!)
      window.addEventListener("keydown", (e) => {
        if (e.altKey || e.metaKey || e.ctrlKey) return;
        if (e.code === "KeyN" && !e.repeat && this.state.phase === "game_over") {
          e.preventDefault();
          this.newRunQueued = true;
        }
      });

      const autoPause = () => {
        if (this.state.phase === "playing" || this.state.phase === "ready" || this.state.phase === "respawn") {
          Logic.pauseGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
        }
      };
      window.addEventListener("blur", autoPause);
      document.addEventListener("visibilitychange", () => {
        if (document.hidden) autoPause();
      });

      this.rebuildMazeVisuals();
      this.syncEntities(0);
      this.syncTelemetry();
      this.syncOverlay(true);
      this.syncHud();
    }

    setSyslog(msg, role = theme.accentAlt) {
      if (this.syslogText) {
        this.syslogText.setText(`> SYSLOG: ${msg}`).setColor(role.css);
      }
    }

    emitSparks(x, y, opts = {}) {
      HA.ascii.emitSparks(this.sparkEmitter, {
        x,
        y,
        angleMin: opts.angleMin !== undefined ? opts.angleMin : 0,
        angleMax: opts.angleMax !== undefined ? opts.angleMax : 360,
        speedMin: opts.speedMin !== undefined ? opts.speedMin : 65,
        speedMax: opts.speedMax !== undefined ? opts.speedMax : 200,
        colorInt: opts.colorInt !== undefined ? opts.colorInt : theme.warn.int,
        count: opts.count !== undefined ? opts.count : 10,
        keys: opts.keys || ["fx:star", "fx:plus", "fx:dot"],
        reducedMotion: theme.reducedMotion,
      });
    }

    spawnCallout(x, y, text, colorCss, fontSize = "14px", maxLife = 720) {
      const slot = this.popupPool.find((p) => !p.active) || this.popupPool[0];
      slot.active = true;
      slot.life = 0;
      slot.maxLife = maxLife;
      slot.vy = -34;
      slot.txt
        .setText(text)
        .setColor(colorCss)
        .setFontSize(fontSize)
        .setPosition(x, y)
        .setAlpha(1)
        .setVisible(true);
    }

    destroyWithFx(sp, trackFocal = false) {
      if (!sp) return;
      if (sp.postFX) {
        try {
          sp.postFX.clear();
        } catch (_) {
          /* ignore */
        }
      }
      if (trackFocal && this.focalFxCount > 0) this.focalFxCount -= 1;
      sp.destroy();
    }

    rebuildMazeVisuals() {
      const s = this.state;
      const wallRole = STAGE_WALL_ROLES[(s.stage - 1) % STAGE_WALL_ROLES.length];
      const baseKey = `bg:maze:${s.mazeId}:${(s.stage - 1) % STAGE_WALL_ROLES.length}`;
      const flashKey = `${baseKey}:flash`;

      if (this.builtMazeKey !== baseKey) {
        bakeMazeTexture(this, baseKey, s.grid, wallRole, false);
        bakeMazeTexture(this, flashKey, s.grid, wallRole, true);
        this.builtMazeKey = baseKey;
      }
      this.mazeBaseKey = baseKey;
      this.mazeFlashKey = flashKey;
      this.mazeImg.setTexture(baseKey).setDisplaySize(C.MAZE_W, C.MAZE_H);

      // Clear old dot, [SU], and bonus sprites cleanly
      for (const sp of this.dotSprites.values()) sp.destroy();
      this.dotSprites.clear();
      for (const sp of this.sudoSprites.values()) this.destroyWithFx(sp, true);
      this.sudoSprites.clear();
      if (this.bonusSprite) {
        this.destroyWithFx(this.bonusSprite, this.bonusHasShine);
        this.bonusSprite = null;
        this.bonusHasShine = false;
      }

      // Create current stage dot & 4 [SU] pellet sprites
      for (let r = 0; r < C.ROWS; r += 1) {
        for (let c = 0; c < C.COLS; c += 1) {
          const v = s.grid.items[r][c];
          const px = Logic.tileToPxX(c + 0.5);
          const py = Logic.tileToPxY(r + 0.5);
          const k = `${c},${r}`;
          if (v === 1) {
            const sp = this.add.image(px, py, "item:dot").setDisplaySize(12, 12).setDepth(3);
            this.dotSprites.set(k, sp);
          } else if (v === 2) {
            const sp = this.add.image(px, py, "item:sudo:a").setDisplaySize(24, 24).setDepth(4);
            if (this.focalFxCount < 5) {
              const fx = HA.fx.applySpriteGlow(this, sp, theme.ok.int, theme, 1.5, 6);
              if (fx) this.focalFxCount += 1;
            }
            this.sudoSprites.set(k, sp);
          }
        }
      }
    }

    startNewRun(overrideStage = null) {
      savePrefs(this.state.config);
      this.state.bestScore = HA.storage.getBest(Logic.bestKey(this.state.config));
      Logic.startRun(this.state, overrideStage);
      this.stageFlashMs = 0;
      this.rebuildMazeVisuals();
      shell.setKeys(this.state.config.mod === "hack" ? PLAY_KEYS_HACK : PLAY_KEYS_PURE);
      this.setSyslog(`mounted node ${formatStage(this.state.stage)} (${this.state.mazeName}) :: ${this.state.totalPackets} pkts`, theme.ok);
      this.syncEntities(0);
      this.syncTelemetry();
      this.syncOverlay(true);
      this.syncHud();
      audio.uiTick();
    }

    proceedNextStage() {
      Logic.advanceStage(this.state);
      this.stageFlashMs = 0;
      this.rebuildMazeVisuals();
      shell.setKeys(this.state.config.mod === "hack" ? PLAY_KEYS_HACK : PLAY_KEYS_PURE);
      this.setSyslog(`mounted node ${formatStage(this.state.stage)} (${this.state.mazeName})`, theme.ok);
      this.syncEntities(0);
      this.syncTelemetry();
      this.syncOverlay(true);
      this.syncHud();
      audio.uiTick();
    }

    continueCurrentStage() {
      Logic.continueStage(this.state);
      this.stageFlashMs = 0;
      this.rebuildMazeVisuals();
      shell.setKeys(this.state.config.mod === "hack" ? PLAY_KEYS_HACK : PLAY_KEYS_PURE);
      this.setSyslog(`checkpoint :: node ${formatStage(this.state.stage)} score ${formatScore(this.state.score)}`, theme.accentAlt);
      this.syncEntities(0);
      this.syncTelemetry();
      this.syncOverlay(true);
      this.syncHud();
      audio.uiTick();
    }

    mutateTitleOption(row, delta) {
      const cfg = this.state.config;
      if (row === 0) {
        const nextMod = cfg.mod === "hack" ? "pure" : "hack";
        Logic.setConfig(this.state, {
          mod: nextMod,
          bestScore: HA.storage.getBest(Logic.bestKey({ mod: nextMod, speed: cfg.speed })),
        });
      } else if (row === 1) {
        const nextSpd = cfg.speed === "classic" ? "turbo" : "classic";
        Logic.setConfig(this.state, {
          speed: nextSpd,
          bestScore: HA.storage.getBest(Logic.bestKey({ mod: cfg.mod, speed: nextSpd })),
        });
      } else if (row === 2) {
        const maxS = Math.max(1, this.state.unlockedStage);
        const nextS = ((cfg.startStage - 1 + delta + maxS) % maxS) + 1;
        Logic.setConfig(this.state, { startStage: nextS });
        this.rebuildMazeVisuals();
      }
      savePrefs(this.state.config);
      audio.uiTick();
      this.syncOverlay(true);
      this.syncHud();
    }

    handleEvents(events) {
      for (const ev of events) {
        switch (ev.type) {
          case "dot_eaten": {
            sfx.dot();
            const sp = this.dotSprites.get(`${ev.col},${ev.row}`);
            if (sp) {
              sp.destroy();
              this.dotSprites.delete(`${ev.col},${ev.row}`);
            }
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            break;
          }

          case "sudo_eaten": {
            sfx.sudo();
            const k = `${ev.col},${ev.row}`;
            const sp = this.sudoSprites.get(k);
            if (sp) {
              this.destroyWithFx(sp, true);
              this.sudoSprites.delete(k);
            }
            const px = Logic.tileToPxX(ev.col + 0.5);
            const py = Logic.tileToPxY(ev.row + 0.5);
            if (!theme.reducedMotion) this.hitStopMs = 35;
            HA.fx.cameraPunch(this, 1.024, 140, theme);
            HA.fx.cameraFlash(this, theme.ok, 95, theme);
            HA.fx.spawnRing(this, px, py, theme.ok.int, { startR: 10, endR: 92, duration: 320, lineWidth: 2.5, depth: 9, theme });
            this.time.delayedCall(70, () => {
              HA.fx.spawnRing(this, px, py, theme.accentAlt.int, { startR: 8, endR: 62, duration: 260, depth: 9, theme });
            });
            this.emitSparks(px, py, { colorInt: theme.ok.int, count: 16, keys: ["fx:star", "fx:plus", "fx:chunk", "fx:dot"] });
            this.spawnCallout(px, py - 14, "SUDO!", theme.ok.css, "14px", 680);
            this.setSyslog(`sudo root key active :: daemons vulnerable (${ev.duration.toFixed(1)}s)`, theme.ok);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            break;
          }

          case "sudo_end":
            this.setSyslog(`sudo window expired :: daemons in ${ev.waveMode.toUpperCase()}`, theme.muted);
            break;

          case "wave_switch":
            this.setSyslog(
              ev.mode === "chase" ? "daemons entered CHASE mode :: watch flanks" : "daemons scattering to perimeter",
              ev.mode === "chase" ? theme.warn : theme.accentAlt
            );
            break;

          case "elroy_engaged":
            this.setSyslog("WARNING :: pid 01 (ROOT) overdrive engaged!", theme.danger);
            break;

          case "daemon_eaten": {
            sfx.eatDaemon(ev.chain);
            const px = Logic.tileToPxX(ev.x);
            const py = Logic.tileToPxY(ev.y);
            const punches = [1.018, 1.024, 1.03, 1.038];
            const shakes = [0.003, 0.004, 0.005, 0.0065];
            const idx = Math.min(3, Math.max(0, ev.chain - 1));
            HA.fx.cameraPunch(this, punches[idx], 130 + idx * 15, theme);
            HA.fx.cameraShake(this, 90 + idx * 20, shakes[idx], theme);
            HA.fx.cameraFlash(this, ev.chain >= 4 ? theme.warn : theme.accentAlt, 90, theme);
            HA.fx.spawnRing(this, px, py, ev.chain >= 4 ? theme.warn.int : theme.accentAlt.int, {
              startR: 10,
              endR: 54 + idx * 18,
              duration: 280,
              lineWidth: 2.4,
              depth: 9,
              theme,
            });
            this.emitSparks(px, py, {
              colorInt: (DAEMON_ROLES[ev.id] || theme.accentAlt).int,
              count: 12 + ev.chain * 4,
              keys: ["fx:cross", "fx:star", "fx:chunk", "fx:slash", "fx:bslash"],
            });
            const lbl = ev.chain >= 4 ? `+${ev.points}!` : `+${ev.points}`;
            this.spawnCallout(px, py - 12, lbl, ev.chain >= 4 ? theme.warn.css : theme.accentAlt.css, ev.chain >= 4 ? "17px" : "14px", 760);
            this.setSyslog(`kill -9 ${ev.name} :: +${ev.points}${ev.chain >= 2 ? ` (×${ev.chain})` : ""}`, theme.warn);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            break;
          }

          case "emp_pulse": {
            sfx.emp();
            const px = Logic.tileToPxX(ev.x);
            const py = Logic.tileToPxY(ev.y);
            if (!theme.reducedMotion) this.hitStopMs = 55;
            HA.fx.cameraPunch(this, 1.03, 150, theme);
            HA.fx.cameraShake(this, 160, 0.006, theme);
            HA.fx.cameraFlash(this, theme.accentAlt, 110, theme);
            HA.fx.spawnRing(this, px, py, theme.accentAlt.int, {
              startR: 16,
              endR: ev.radiusPx,
              duration: 360,
              lineWidth: 3.0,
              depth: 9,
              theme,
            });
            this.emitSparks(px, py, {
              colorInt: theme.accentAlt.int,
              count: 20,
              speedMin: 100,
              speedMax: 260,
              keys: ["fx:star", "fx:plus", "fx:cross", "fx:chunk"],
            });
            for (const d of ev.rebooted || []) {
              const dx = Logic.tileToPxX(d.x);
              const dy = Logic.tileToPxY(d.y);
              this.emitSparks(dx, dy, { colorInt: theme.warn.int, count: 8, keys: ["fx:cross", "fx:slash"] });
            }
            this.spawnCallout(px, py - 16, ev.count > 0 ? `[EMP] REBOOT ×${ev.count}` : "[EMP] PULSE!", theme.accentAlt.css, "15px", 780);
            this.setSyslog(`[EMP] SIGTERM pulse :: ${ev.count} daemon${ev.count === 1 ? "" : "s"} rebooted`, theme.accentAlt);
            break;
          }

          case "bonus_spawn":
            this.setSyslog(`exploit dropped ${ev.label} below /var/run`, theme.warn);
            break;

          case "bonus_eaten": {
            sfx.bonus();
            const px = Logic.tileToPxX(ev.x);
            const py = Logic.tileToPxY(ev.y);
            HA.fx.spawnRing(this, px, py, theme.warn.int, { startR: 8, endR: 62, duration: 260, depth: 9, theme });
            HA.fx.cameraPunch(this, 1.018, 100, theme);
            this.emitSparks(px, py, { colorInt: theme.warn.int, count: 14, keys: ["fx:star", "fx:plus", "fx:chunk"] });
            const tag = ev.empGained ? `${ev.label} +${ev.points} +EMP` : `${ev.label} +${ev.points}`;
            this.spawnCallout(px, py - 12, tag, theme.warn.css, "14px", 820);
            this.setSyslog(`captured ${ev.label} +${ev.points}${ev.empGained ? " (+1 EMP)" : ""}`, theme.warn);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            break;
          }

          case "warp_wrap": {
            sfx.warp();
            const wy = Logic.tileToPxY(ev.row + 0.5);
            this.warpFlareL.setY(wy).setAlpha(0.95);
            this.warpFlareR.setY(wy).setAlpha(0.95);
            this.tweens.killTweensOf([this.warpFlareL, this.warpFlareR]);
            this.tweens.add({ targets: [this.warpFlareL, this.warpFlareR], alpha: 0, duration: 260, ease: "Quad.easeOut" });
            const destX = ev.to === "right" ? C.MAZE_LEFT + C.MAZE_W - 14 : C.MAZE_LEFT + 14;
            HA.fx.spawnRing(this, destX, wy, theme.accentAlt.int, { startR: 6, endR: 34, duration: 190, depth: 9, theme });
            this.setSyslog(`tunnel wrap :: row 0x${ev.row.toString(16).padStart(2, "0")}`, theme.accentAlt);
            break;
          }

          case "extra_life":
            sfx.extraLife();
            this.spawnCallout(C.CENTER_X, C.CENTER_Y - 40, "◆ 10,000 PTS · +1UP ◆", theme.ok.css, "16px", 1000);
            this.setSyslog("10,000 pts milestone :: +1UP granted", theme.ok);
            break;

          case "player_hit": {
            sfx.hit();
            const px = Logic.tileToPxX(ev.x);
            const py = Logic.tileToPxY(ev.y);
            HA.fx.cameraShake(this, 160, 0.006, theme);
            HA.fx.cameraFlash(this, theme.danger, 120, theme);
            HA.fx.spawnRing(this, px, py, theme.danger.int, { startR: 8, endR: 72, duration: 300, depth: 9, theme });
            this.emitSparks(px, py, { colorInt: theme.danger.int, count: 16, keys: ["fx:cross", "fx:slash", "fx:bslash"] });
            this.setSyslog(`segfault by ${ev.byName} :: ${ev.livesRemainingAfter > 0 ? "respawning..." : "kernel panic!"}`, theme.danger);
            break;
          }

          case "stage_clear":
            sfx.stageClear();
            saveUnlockedStage(ev.unlockedStage);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            HA.fx.cameraFlash(this, theme.ok, 140, theme);
            HA.fx.cameraPunch(this, 1.03, 180, theme);
            this.stageFlashMs = 950;
            this.emitSparks(C.CENTER_X, C.CENTER_Y, { colorInt: theme.ok.int, count: 22, keys: ["fx:star", "fx:plus", "fx:chunk"] });
            this.setSyslog(`node ${formatStage(ev.stage)} flushed :: +${ev.cleanRouteBonus} EMP bonus`, theme.ok);
            break;

          case "game_over":
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            break;

          default:
            break;
        }
      }
    }

    syncTelemetry() {
      const s = this.state;

      // Top bezel
      this.topLeftText.setText(`NODE ${formatStage(s.stage)} :: ${s.mazeName}`);
      if (s.frightTimer > 0) {
        this.topMidText.setText(`SUDO OVERCLOCK ${s.frightTimer.toFixed(1)}s`).setColor(theme.ok.css);
      } else {
        const tStr = Number.isFinite(s.waveTimer) ? ` ${s.waveTimer.toFixed(1)}s` : " MAX";
        this.topMidText
          .setText(`WAVE: ${s.waveMode.toUpperCase()}${tStr}`)
          .setColor(s.waveMode === "chase" ? theme.warn.css : theme.accentAlt.css);
      }

      // Left Bay: Live Daemon States
      for (const row of this.daemonBayTexts) {
        const d = s.daemons.find((x) => x.id === row.id);
        if (!d) continue;
        let stLabel = d.state.toUpperCase();
        let stCol = theme.muted.css;
        if (d.state === "frightened") {
          stLabel = "VULN!";
          stCol = theme.info.css;
        } else if (d.state === "returning") {
          stLabel = "EYES";
          stCol = theme.accentAlt.css;
        } else if (d.state === "chase") {
          stLabel = d.elroyTier > 0 ? "ELROY!" : "CHASE";
          stCol = d.elroyTier > 0 ? theme.danger.css : theme.warn.css;
        } else if (d.state === "scatter") {
          stLabel = "SCATTER";
          stCol = theme.ok.css;
        } else if (d.state === "in_pen" || d.state === "exiting") {
          stLabel = d.state === "exiting" ? "EXIT" : "PEN";
          stCol = theme.muted.css;
        }
        const txt = `   ${stLabel}`;
        if (row.last !== `${txt}|${stCol}`) {
          row.last = `${txt}|${stCol}`;
          row.stateTxt.setText(txt).setColor(stCol);
        }
      }

      // Right Bay: Packets, [EMP], Bonus Exploit
      const eaten = s.dotsEaten;
      const total = Math.max(1, s.totalPackets);
      const filled = Math.round((eaten / total) * 8);
      this.pktBar.setText(`[${"█".repeat(filled)}${"░".repeat(8 - filled)}]`);
      this.pktCount.setText(`${String(eaten).padStart(3, "0")} / ${String(total).padStart(3, "0")}`);

      if (s.config.mod === "hack") {
        const pips = "◉ ".repeat(s.empCharges) + "○ ".repeat(Math.max(0, C.EMP_MAX_CHARGES - s.empCharges));
        this.empPips.setText(pips.trim()).setColor(s.empCharges > 0 ? theme.accentAlt.css : theme.muted.css);
        this.empHint.setText(s.empCharges > 0 ? "[SPACE] PULSE" : "GET EXPLOIT");
      } else {
        this.empPips.setText("PURE").setColor(theme.muted.css);
        this.empHint.setText("NO MODS");
      }

      const spec = Logic.bonusForStage(s.stage);
      if (s.bonus) {
        this.expVal.setText(`${s.bonus.label} +${s.bonus.points}`).setColor(theme.ok.css);
        this.expSub.setText(`LIVE ${s.bonus.ttl.toFixed(1)}s`).setColor(theme.warn.css);
      } else {
        this.expVal.setText(`${spec.label} +${spec.points}`).setColor(theme.warn.css);
        this.expSub.setText(s.bonusSpawnsDone >= 2 ? "ALL DROPPED" : "30% / 70% PKTS").setColor(theme.muted.css);
      }
    }

    syncEntities(time) {
      const s = this.state;

      // 1. Pulse 4 [SU] pellets
      const sudoFrame = Math.floor(time / 220) % 2 === 0 ? "a" : "b";
      const sudoKey = `item:sudo:${sudoFrame}`;
      for (const sp of this.sudoSprites.values()) {
        if (sp.texture.key !== sudoKey) sp.setTexture(sudoKey);
      }

      // 2. Bonus Exploit chip sprite
      if (s.bonus) {
        const cKey = `item:chip:${s.bonus.kind}`;
        const bx = Logic.tileToPxX(s.bonus.x);
        const by = Logic.tileToPxY(s.bonus.y);
        if (!this.bonusSprite) {
          this.bonusSprite = this.add.image(bx, by, cKey).setDisplaySize(36, 22).setDepth(4);
          if (this.focalFxCount < 5) {
            const sh = HA.fx.applySpriteShine(this, this.bonusSprite, theme, 0.65);
            if (sh) {
              this.bonusHasShine = true;
              this.focalFxCount += 1;
            }
          }
        } else if (this.bonusSprite.texture.key !== cKey) {
          this.bonusSprite.setTexture(cKey);
        }
        const bob = theme.reducedMotion ? 0 : Math.sin(time * 0.008) * 2;
        const blink = s.bonus.ttl < 2.2 && !theme.reducedMotion && Math.floor(time / 90) % 2 === 0 ? 0.35 : 1;
        this.bonusSprite.setPosition(bx, by + bob).setAlpha(blink);
      } else if (this.bonusSprite) {
        this.destroyWithFx(this.bonusSprite, this.bonusHasShine);
        this.bonusSprite = null;
        this.bonusHasShine = false;
      }

      // 3. Hero Packet Chomper
      const p = s.player;
      const hx = Logic.tileToPxX(p.x);
      const hy = Logic.tileToPxY(p.y);
      const isSudo = s.frightTimer > 0;
      if (this.heroGlow) {
        this.heroGlow.color = isSudo ? theme.ok.int : theme.warn.int;
      }

      if (s.phase === "respawn") {
        const progress = 1 - Math.max(0, s.respawnTimer / C.RESPAWN_SEC);
        const df = Math.min(3, Math.floor(progress * 4));
        this.heroSprite.setTexture(`hero:death:${df}`).setDisplaySize(32, 32).setPosition(hx, hy).setAngle(0).setFlipX(false).setAlpha(1);
      } else {
        const chompIdx = p.moving ? Math.floor(p.chompDist * 4.5) % 4 : 0;
        const pose = chompIdx === 0 ? "open" : chompIdx === 2 ? "closed" : "half";
        const tex = isSudo ? `hero:sudo:${pose}` : `hero:${pose}`;
        const sz = isSudo ? 32 : 28;
        if (this.heroSprite.texture.key !== tex) this.heroSprite.setTexture(tex);
        let angle = 0;
        let flipX = false;
        if (p.dir === "left") flipX = true;
        else if (p.dir === "down") angle = 90;
        else if (p.dir === "up") angle = -90;
        this.heroSprite.setDisplaySize(sz, sz).setPosition(hx, hy).setAngle(angle).setFlipX(flipX).setAlpha(s.phase === "title" ? 0.8 : 1);
      }

      // 4. Four Daemons
      const dFrame = Math.floor(time / 160) % 2 === 0 ? "a" : "b";
      const frightFlash = s.frightTimer > 0 && s.frightTimer <= C.FRIGHT_WARN_SEC && Math.floor(time / 140) % 2 === 0;
      for (const d of s.daemons) {
        const sp = this.daemonSprites.get(d.id);
        if (!sp) continue;
        let key = `daemon:${d.id}:${dFrame}`;
        let depth = 7;
        if (d.state === "returning") {
          key = `daemon:eyes:${d.dir}`;
          depth = 8;
        } else if (d.state === "frightened") {
          key = frightFlash ? "daemon:fright:warn" : `daemon:fright:${dFrame}`;
        }
        if (sp.texture.key !== key) sp.setTexture(key);
        const penBob = d.state === "in_pen" && !theme.reducedMotion ? Math.sin(time * 0.008 + d.x) * 2.5 : 0;
        sp.setPosition(Logic.tileToPxX(d.x), Logic.tileToPxY(d.y) + penBob).setDepth(depth).setAlpha(s.phase === "stage_clear" ? 0.25 : 1);
      }

      // 5. Sudo Overclock maze wash & READY banner
      if (s.frightTimer > 0 && s.phase === "playing") {
        const rate = s.frightTimer <= C.FRIGHT_WARN_SEC ? 0.022 : 0.008;
        const a = theme.reducedMotion ? 0.65 : 0.55 + 0.3 * Math.sin(time * rate);
        this.sudoWash.setAlpha(a);
      } else {
        this.sudoWash.setAlpha(0);
      }

      if (s.phase === "ready") {
        this.readyBanner.setText(`NODE ${formatStage(s.stage)} // READY!`).setVisible(true);
      } else {
        this.readyBanner.setVisible(false);
      }
    }

    syncHud() {
      const s = this.state;
      const livesText = s.lives > 0 ? "◉".repeat(s.lives) : "×";
      shell.setHud({
        stage: Logic.modeBadge(s.config, s.frightTimer > 0),
        values: {
          score: formatScore(s.score),
          stage: formatStage(s.stage),
          best: formatScore(s.bestScore),
        },
        tones: {
          score: s.frightChain > 0 ? "warn" : "ok",
          stage: s.daemons[0] && s.daemons[0].elroyTier > 0 ? "danger" : "warn",
          best: s.isNewBest ? "ok" : "accent",
        },
        livesText,
        livesLow: s.phase !== "title" && s.lives <= 1,
        muted: audio.isMuted(),
        phase: s.phase,
      });
    }

    syncOverlay(force = false) {
      const s = this.state;
      const cfgKey = `${s.phase}:${this.titleRow}:${s.config.mod}:${s.config.speed}:${s.config.startStage}:${s.unlockedStage}:${s.stage}:${s.bestScore}`;
      if (!force && cfgKey === this.lastOverlayKey) return;
      this.lastOverlayKey = cfgKey;

      if (s.phase === "playing" || s.phase === "ready" || s.phase === "respawn") {
        shell.hideOverlay();
        return;
      }

      if (s.phase === "title") {
        shell.setKeys(TITLE_KEYS);
        const sCount = Math.min(6, Math.max(1, s.unlockedStage));
        const stageOpts = Array.from({ length: sCount }, (_, i) => {
          const stNum = Math.max(1, s.unlockedStage - sCount + 1 + i);
          return {
            label: formatStage(stNum),
            active: s.config.startStage === stNum,
            onClick: () => {
              this.titleRow = 2;
              Logic.setConfig(s, { startStage: stNum });
              savePrefs(s.config);
              this.rebuildMazeVisuals();
              audio.uiTick();
              this.syncOverlay(true);
              this.syncHud();
            },
          };
        });

        shell.showOverlay({
          badge: "HAYATO // ARCADE-06 // ROOT MAZE",
          asciiArt: TITLE_ASCII,
          subtitle: "Sweep all packets, grab [SU] root keys to purge daemons, and fire [EMP] [SPACE] in tight corridors.",
          configRows: [
            {
              label: "MODS",
              focused: this.titleRow === 0,
              options: ["hack", "pure"].map((mId) => ({
                label: Logic.MODS[mId].label,
                active: s.config.mod === mId,
                onClick: () => {
                  this.titleRow = 0;
                  Logic.setConfig(s, {
                    mod: mId,
                    bestScore: HA.storage.getBest(Logic.bestKey({ mod: mId, speed: s.config.speed })),
                  });
                  savePrefs(s.config);
                  audio.uiTick();
                  this.syncOverlay(true);
                  this.syncHud();
                },
              })),
            },
            {
              label: "SPEED",
              focused: this.titleRow === 1,
              options: ["classic", "turbo"].map((spId) => ({
                label: Logic.SPEEDS[spId].label,
                active: s.config.speed === spId,
                onClick: () => {
                  this.titleRow = 1;
                  Logic.setConfig(s, {
                    speed: spId,
                    bestScore: HA.storage.getBest(Logic.bestKey({ mod: s.config.mod, speed: spId })),
                  });
                  savePrefs(s.config);
                  audio.uiTick();
                  this.syncOverlay(true);
                  this.syncHud();
                },
              })),
            },
            {
              label: "START NODE",
              focused: this.titleRow === 2,
              options: stageOpts,
            },
          ],
          stats: [
            [`BEST (${Logic.modeBadge(s.config)})`, formatScore(s.bestScore), "accent"],
            ["UNLOCKED", `NODE ${formatStage(s.unlockedStage)}`, "ok"],
          ],
          actions: [
            {
              key: "SPACE",
              label: `Start Node ${formatStage(s.config.startStage)}`,
              primary: true,
              onClick: () => this.startNewRun(),
            },
            {
              key: "ESC",
              label: "Library",
              onClick: () => HA.quitToLibrary(shell),
            },
          ],
        });
        return;
      }

      if (s.phase === "paused") {
        shell.showOverlay({
          badge: `PAUSED // NODE ${formatStage(s.stage)}`,
          title: "PAUSED",
          stats: [
            ["SCORE", formatScore(s.score), "ok"],
            ["PACKETS", `${s.dotsEaten}/${s.totalPackets}`, "warn"],
            ["SKILL", s.config.mod === "hack" ? `EMP ×${s.empCharges}` : "PURE", "accent"],
            ["CHECKPOINT", formatScore(s.stageStartScore), "accent"],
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
            {
              key: "R",
              label: "Restart Node 01",
              onClick: () => this.startNewRun(1),
            },
            {
              key: "T",
              label: "Setup",
              onClick: () => {
                Logic.returnToTitle(s);
                this.rebuildMazeVisuals();
                this.syncEntities(0);
                this.syncTelemetry();
                this.syncOverlay(true);
                this.syncHud();
                audio.uiTick();
              },
            },
            {
              key: "ESC",
              label: "Library",
              onClick: () => HA.quitToLibrary(shell),
            },
          ],
        });
        return;
      }

      if (s.phase === "stage_clear") {
        const nextNum = s.stage + 1;
        shell.showOverlay({
          badge: `NODE ${formatStage(s.stage)} CLEARED // ${s.mazeName}`,
          title: "MAZE FLUSHED",
          subtitle: `Checkpoint locked at ${formatScore(s.score)}. Next layout: ${Logic.getMazeDef(nextNum).name}.`,
          stats: [
            ["TOTAL SCORE", formatScore(s.score), "ok"],
            ["DAEMONS PURGED", String(s.stageDaemonsEaten), "warn"],
            ["CLEAN ROUTE EMP", s.config.mod === "hack" ? `+${s.cleanRouteBonus}` : "PURE", "accent"],
            ["NEXT NODE", `NODE ${formatStage(nextNum)}`, "ok"],
          ],
          actions: [
            {
              key: "SPACE",
              label: `Next Node ${formatStage(nextNum)}`,
              primary: true,
              onClick: () => this.proceedNextStage(),
            },
            {
              key: "ESC",
              label: "Library",
              onClick: () => HA.quitToLibrary(shell),
            },
          ],
        });
        return;
      }

      if (s.phase === "game_over") {
        shell.showOverlay({
          badge: s.isNewBest ? "◆ NEW HIGH SCORE ◆" : `KERNEL PANIC // NODE ${formatStage(s.stage)}`,
          title: `NODE ${formatStage(s.stage)} TERMINATED`,
          subtitle: `Continue restores Node ${formatStage(s.stage)} at checkpoint score ${formatScore(s.stageStartScore)} (3 lives, fresh packets).`,
          stats: [
            ["FINAL SCORE", formatScore(s.score), s.isNewBest ? "ok" : "warn"],
            ["CHECKPOINT", formatScore(s.stageStartScore), "accent"],
            ["NODE REACHED", `NODE ${formatStage(s.stage)}`, "warn"],
            ["DAEMONS PURGED", String(s.daemonsEatenTotal), "ok"],
            ["BEST", formatScore(s.bestScore), "accent"],
          ],
          actions: [
            {
              key: "SPACE",
              label: `Continue Stage ${formatStage(s.stage)}`,
              primary: true,
              onClick: () => this.continueCurrentStage(),
            },
            {
              key: "N",
              label: "New Run (Stage 01)",
              onClick: () => this.startNewRun(1),
            },
            {
              key: "T",
              label: "Setup",
              onClick: () => {
                Logic.returnToTitle(s);
                this.rebuildMazeVisuals();
                this.syncEntities(0);
                this.syncTelemetry();
                this.syncOverlay(true);
                this.syncHud();
                audio.uiTick();
              },
            },
            {
              key: "ESC",
              label: "Library",
              onClick: () => HA.quitToLibrary(shell),
            },
          ],
        });
      }
    }

    update(time, delta) {
      const snap = input.poll();
      const j = snap.justPressed;
      const phase = this.state.phase;

      if (j.mute) {
        audio.toggleMute();
        this.syncHud();
      }

      if (phase === "title") {
        if (j.escape) {
          HA.quitToLibrary(shell);
          return;
        }
        if (j.up) {
          this.titleRow = (this.titleRow + 2) % 3;
          audio.uiTick();
          this.syncOverlay(true);
        }
        if (j.down) {
          this.titleRow = (this.titleRow + 1) % 3;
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
        Logic.step(this.state, {}, delta / 1000);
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
        if (phase === "paused" || phase === "stage_clear" || phase === "game_over") {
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
        if (phase === "playing" || phase === "ready" || phase === "respawn") {
          Logic.pauseGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
          audio.uiTick();
          return;
        }
      }

      if (j.setup && (phase === "paused" || phase === "game_over")) {
        Logic.returnToTitle(this.state);
        this.rebuildMazeVisuals();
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
        if (phase === "stage_clear") {
          this.proceedNextStage();
          return;
        }
        if (phase === "game_over") {
          this.continueCurrentStage();
          return;
        }
      }

      // Stage clear wall flash animation
      if (this.stageFlashMs > 0) {
        this.stageFlashMs = Math.max(0, this.stageFlashMs - delta);
        const useFlash = !theme.reducedMotion && Math.floor(this.stageFlashMs / 150) % 2 === 1;
        this.mazeImg.setTexture(useFlash ? this.mazeFlashKey : this.mazeBaseKey);
      }

      // Update floating callouts & returning-eye trails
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

      for (const tr of this.eyeTrailPool) {
        if (!tr.active) continue;
        tr.life += delta;
        if (tr.life >= tr.maxLife) {
          tr.active = false;
          tr.sp.setAlpha(0);
        } else {
          tr.sp.setAlpha(0.55 * (1 - tr.life / tr.maxLife));
        }
      }

      if (this.hitStopMs > 0) {
        this.hitStopMs = Math.max(0, this.hitStopMs - delta);
        return;
      }

      if (phase === "playing" || phase === "ready" || phase === "respawn") {
        const events = Logic.step(
          this.state,
          { axisX: snap.axisX, axisY: snap.axisY, emp: phase === "playing" && j.action },
          delta / 1000
        );
        if (events.length > 0) {
          this.handleEvents(events);
          this.syncOverlay();
        }

        // Returning daemon eye trail pips
        if (!theme.reducedMotion && phase === "playing") {
          this.eyeTrailTickMs += delta;
          if (this.eyeTrailTickMs >= 55) {
            this.eyeTrailTickMs = 0;
            for (const d of this.state.daemons) {
              if (d.state === "returning") {
                const slot = this.eyeTrailPool[this.eyeTrailCursor];
                this.eyeTrailCursor = (this.eyeTrailCursor + 1) % this.eyeTrailPool.length;
                slot.active = true;
                slot.life = 0;
                slot.sp.setPosition(Logic.tileToPxX(d.x), Logic.tileToPxY(d.y)).setAlpha(0.55);
              }
            }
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
      scene: PacmanScene,
      theme,
    });
    new Phaser.Game(config);
  });
})();
