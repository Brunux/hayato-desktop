/* Asterix — Phaser 3.90 Cyberdeck ASCII Daemon Sweep Arena Renderer (v2)
 *
 * Uses HayatoArcade (`_shared/hayato-arcade.js`) + AsterixLogic (`logic.js`).
 * Features Phase Blink (`kill -9` Dash) with ghost afterimages & Phantom Graze,
 * tactical Hacker drops ([EMP], [MAG], [FRZ]), WORM/FORK/CRON Linux daemon
 * archetypes, fair Tier Checkpoint Continuation (`continueTier`), live
 * AUDIT_LOG & hex memory gutters, and Phaser 3.90 postFX bloom/glow/shine/ring.
 */
(() => {
  "use strict";

  const HA = window.HayatoArcade;
  const Logic = window.AsterixLogic;
  const C = Logic.CONST;

  const PREFS_KEY = "hayato.arcade.asterix.prefs";
  const UNLOCKED_KEY = "hayato.arcade.asterix.unlockedTier";

  const TITLE_ASCII = [
    "╔══╗ ╔═══ ══╦══ ╔═══ ╔══╗ ═╦═ ═╗╔═",
    "╠══╣ ╚══╗   ║   ╠══  ╠═╦╝  ║   ╠╣ ",
    "╩  ╩ ═══╝   ╩   ╚═══ ╩ ╚═ ═╩═ ═╝╚═",
  ].join("\n");

  const HEX_ROWS = Object.freeze([
    { y: 90, hex: "0x10", rail: true },
    { y: 140, hex: "0x20", rail: false },
    { y: 190, hex: "0x30", rail: true },
    { y: 240, hex: "0x40", rail: false },
    { y: 290, hex: "0x50", rail: true },
    { y: 340, hex: "0x60", rail: false },
    { y: 390, hex: "0x70", rail: true },
    { y: 440, hex: "0x80", rail: false },
    { y: 490, hex: "0x90", rail: true },
  ]);

  function loadUnlockedTier() {
    try {
      const n = Number(localStorage.getItem(UNLOCKED_KEY) || "1");
      return Number.isFinite(n) ? Math.max(1, Math.min(C.MAX_START_TIER, Math.floor(n))) : 1;
    } catch (_) {
      return 1;
    }
  }

  function saveUnlockedTier(tier) {
    const clean = Math.max(1, Math.min(C.MAX_START_TIER, Math.floor(Number(tier) || 1)));
    try {
      localStorage.setItem(UNLOCKED_KEY, String(clean));
    } catch (_) {
      /* ignore */
    }
    return clean;
  }

  function loadPrefs() {
    const unlocked = loadUnlockedTier();
    try {
      const raw = JSON.parse(localStorage.getItem(PREFS_KEY) || "{}");
      return {
        pace: Logic.PACES[raw.pace] ? raw.pace : "classic",
        startLives: Logic.LIVES_OPTIONS.includes(raw.startLives) ? raw.startLives : 3,
        startTier: Math.max(1, Math.min(unlocked, Math.floor(Number(raw.startTier) || 1))),
      };
    } catch (_) {
      return { pace: "classic", startLives: 3, startTier: 1 };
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

  function formatTier(t) {
    return String(Math.max(1, Math.floor(t || 1))).padStart(2, "0");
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

  const sfx = {
    lastTelegraphMs: 0,
    pickup(kind, combo = 1, overcharge = false) {
      const semi = Math.min(8, Math.max(0, combo - 1));
      const mult = Math.pow(2, semi / 12);
      if (kind === "prism") {
        const notes = overcharge ? [523.25, 659.25, 783.99, 1046.5] : [440, 587.33, 880];
        notes.forEach((f, i) => {
          audio.tone({ wave: "triangle", freq: f, duration: 0.09, gain: 0.62, delay: i * 0.05 });
        });
      } else if (kind === "artifact") {
        audio.tone({ wave: "triangle", freq: 523.25 * mult, duration: 0.07, gain: 0.6 });
        audio.tone({ wave: "triangle", freq: 783.99 * mult, duration: 0.11, gain: 0.64, delay: 0.055 });
      } else if (kind === "emp") {
        audio.tone({ wave: "sawtooth", freq: 420, freqEnd: 82, duration: 0.24, gain: 0.62 });
        audio.tone({ wave: "triangle", freq: 880, freqEnd: 220, duration: 0.18, gain: 0.45, delay: 0.03 });
      } else if (kind === "mag") {
        audio.tone({ wave: "sine", freq: 340, freqEnd: 780, duration: 0.14, gain: 0.5 });
        audio.tone({ wave: "triangle", freq: 520, freqEnd: 980, duration: 0.14, gain: 0.44, delay: 0.06 });
      } else if (kind === "frz") {
        audio.tone({ wave: "triangle", freq: 980, freqEnd: 460, duration: 0.16, gain: 0.5 });
        audio.tone({ wave: "sine", freq: 740, freqEnd: 320, duration: 0.18, gain: 0.42, delay: 0.05 });
      } else {
        audio.tone({ wave: "triangle", freq: 440 * mult, freqEnd: 587.33 * mult, duration: 0.065, gain: 0.56 });
      }
    },
    blink() {
      audio.tone({ wave: "sine", freq: 520, freqEnd: 1180, duration: 0.075, gain: 0.42 });
      audio.tone({ wave: "triangle", freq: 840, freqEnd: 420, duration: 0.055, gain: 0.25, delay: 0.03 });
    },
    graze(phantom = false) {
      if (phantom) {
        audio.tone({ wave: "triangle", freq: 740, freqEnd: 1320, duration: 0.065, gain: 0.36 });
      } else {
        audio.tone({ wave: "sine", freq: 860, freqEnd: 1120, duration: 0.032, gain: 0.24 });
      }
    },
    telegraph(nowMs) {
      if (nowMs - this.lastTelegraphMs < 170) return;
      this.lastTelegraphMs = nowMs;
      audio.tone({ wave: "square", freq: 310, freqEnd: 240, duration: 0.028, gain: 0.16 });
    },
    ricochet() {
      audio.tone({ wave: "square", freq: 210, freqEnd: 165, duration: 0.024, gain: 0.18 });
    },
    shieldBreak() {
      audio.tone({ wave: "sawtooth", freq: 620, freqEnd: 220, duration: 0.16, gain: 0.52 });
      audio.tone({ wave: "triangle", freq: 440, freqEnd: 880, duration: 0.14, gain: 0.38, delay: 0.04 });
    },
    tierUp() {
      const notes = [523.25, 659.25, 783.99, 1046.5];
      notes.forEach((f, i) => {
        audio.tone({ wave: "triangle", freq: f, duration: 0.1, gain: 0.64, delay: i * 0.065 });
      });
    },
    respawn() {
      audio.tone({ wave: "sine", freq: 330, freqEnd: 660, duration: 0.12, gain: 0.42 });
    },
  };

  const TITLE_KEYS = [
    { key: "↑/↓", label: "Row" },
    { key: "←/→", label: "Pick" },
    { key: "Space", label: "Start" },
    { key: "M", label: "Sound", optional: true },
  ];
  const PLAY_KEYS = [
    { key: "WASD/Arrows", label: "Move" },
    { key: "Space", label: "Blink" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
    { key: "M", label: "Sound", optional: true },
  ];

  const initPrefs = loadPrefs();
  const initBest = HA.storage.getBest(Logic.bestKey(initPrefs));

  const shell = HA.createShell({
    title: "DAEMON SWEEP",
    kpis: [
      { id: "score", label: "SCORE", short: "SCR", initial: "00000", tone: "ok" },
      { id: "tier", label: "TIER", short: "TR", initial: "01", tone: "warn" },
      { id: "best", label: "BEST", short: "HI", initial: formatScore(initBest), tone: "accent" },
    ],
    keys: TITLE_KEYS,
    onToggleMute: () => {
      audio.toggleMute();
      if (activeScene) activeScene.syncHud();
    },
  });

  let activeScene = null;

  function bakeAllTextures(scene) {
    const { bakeCanvasTexture, drawRoundedRect, bakeSparkBank } = HA.ascii;
    const strokeW = theme.isLight ? 2.1 : 1.75;

    // 1. Upgraded Cyberdeck Arena Backdrop (`bg:arena`, 960x580)
    bakeCanvasTexture(scene, "bg:arena", C.WIDTH, C.HEIGHT, (ctx) => {
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(0, 0, C.WIDTH, C.HEIGHT);

      // Outer chassis rim
      ctx.fillStyle = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.44 : 0.42).css;
      drawRoundedRect(ctx, 4, 4, C.WIDTH - 8, C.HEIGHT - 8, 6);
      ctx.fill();

      // Top & bottom telemetry strip bands
      ctx.fillStyle = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.7 : 0.58).css;
      ctx.fillRect(C.ARENA_LEFT, 4, C.ARENA_RIGHT - C.ARENA_LEFT, 18);
      ctx.fillRect(C.ARENA_LEFT, C.ARENA_BOTTOM + 2, C.ARENA_RIGHT - C.ARENA_LEFT, 18);

      // Playable arena floor
      const aw = C.ARENA_RIGHT - C.ARENA_LEFT;
      const ah = C.ARENA_BOTTOM - C.ARENA_TOP;
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(C.ARENA_LEFT, C.ARENA_TOP, aw, ah);

      // Subtle WORM rail bands
      ctx.fillStyle = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.22 : 0.16).css;
      for (const ry of Logic.RAIL_YS) {
        ctx.fillRect(C.ARENA_LEFT + 1, ry - 12, aw - 2, 24);
      }

      // Dot-matrix floor grid
      ctx.fillStyle = theme.gridDot.css;
      for (let y = 50; y <= 530; y += 40) {
        for (let x = 60; x <= 900; x += 40) {
          ctx.fillRect(x - 1, y - 1, 2, 2);
        }
      }

      // Dashed WORM sightlines & center axes
      ctx.save();
      ctx.strokeStyle = theme.border.css;
      ctx.globalAlpha = theme.isLight ? 0.24 : 0.18;
      ctx.lineWidth = 1;
      ctx.setLineDash([4, 10]);
      for (const ry of Logic.RAIL_YS) {
        ctx.beginPath();
        ctx.moveTo(C.ARENA_LEFT + 12, ry);
        ctx.lineTo(C.ARENA_RIGHT - 12, ry);
        ctx.stroke();
      }
      ctx.setLineDash([4, 8]);
      ctx.strokeStyle = theme.gridDot.css;
      ctx.globalAlpha = theme.isLight ? 0.5 : 0.36;
      ctx.beginPath();
      ctx.moveTo(C.CENTER_X, C.ARENA_TOP + 8);
      ctx.lineTo(C.CENTER_X, C.ARENA_BOTTOM - 8);
      ctx.moveTo(C.ARENA_LEFT + 8, C.CENTER_Y);
      ctx.lineTo(C.ARENA_RIGHT - 8, C.CENTER_Y);
      ctx.stroke();
      ctx.restore();

      // Quadrant micro-crosses & Sanctuary watermark
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.muted.css;
      ctx.globalAlpha = 0.24;
      for (const [qx, qy] of [
        [254, 157],
        [706, 157],
        [254, 423],
        [706, 423],
      ]) {
        ctx.fillText("+", qx, qy);
      }

      ctx.font = `700 12px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.border.css;
      ctx.globalAlpha = 0.32;
      ctx.fillText("╭", 420, 234);
      ctx.fillText("╮", 540, 234);
      ctx.fillText("╰", 420, 346);
      ctx.fillText("╯", 540, 346);

      ctx.strokeStyle = theme.border.css;
      ctx.globalAlpha = 0.22;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.arc(C.CENTER_X, C.CENTER_Y, 46, 0, Math.PI * 2);
      ctx.stroke();

      ctx.save();
      ctx.setLineDash([3, 4]);
      ctx.globalAlpha = 0.18;
      ctx.lineWidth = 0.9;
      ctx.beginPath();
      ctx.arc(C.CENTER_X, C.CENTER_Y, 18, 0, Math.PI * 2);
      ctx.stroke();
      ctx.restore();

      ctx.fillStyle = theme.muted.css;
      ctx.globalAlpha = 0.2;
      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.fillText("[ SECTOR-04 // ROOT ]", C.CENTER_X, C.CENTER_Y - 12);
      ctx.globalAlpha = 0.16;
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillText("DAEMON SWEEP", C.CENTER_X, C.CENTER_Y + 12);
      ctx.globalAlpha = 1;

      // Double-bezel walls & accentAlt corner L-brackets
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      drawRoundedRect(ctx, 4, 4, C.WIDTH - 8, C.HEIGHT - 8, 6);
      ctx.stroke();

      ctx.lineWidth = 1.8;
      ctx.strokeRect(C.ARENA_LEFT, C.ARENA_TOP, aw, ah);
      ctx.globalAlpha = 0.38;
      ctx.lineWidth = 0.8;
      ctx.strokeRect(C.ARENA_LEFT + 4, C.ARENA_TOP + 4, aw - 8, ah - 8);
      ctx.globalAlpha = 1;

      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 2.2;
      ctx.beginPath();
      ctx.moveTo(C.ARENA_LEFT, C.ARENA_TOP + 16);
      ctx.lineTo(C.ARENA_LEFT, C.ARENA_TOP);
      ctx.lineTo(C.ARENA_LEFT + 16, C.ARENA_TOP);
      ctx.moveTo(C.ARENA_RIGHT - 16, C.ARENA_TOP);
      ctx.lineTo(C.ARENA_RIGHT, C.ARENA_TOP);
      ctx.lineTo(C.ARENA_RIGHT, C.ARENA_TOP + 16);
      ctx.moveTo(C.ARENA_LEFT, C.ARENA_BOTTOM - 16);
      ctx.lineTo(C.ARENA_LEFT, C.ARENA_BOTTOM);
      ctx.lineTo(C.ARENA_LEFT + 16, C.ARENA_BOTTOM);
      ctx.moveTo(C.ARENA_RIGHT - 16, C.ARENA_BOTTOM);
      ctx.lineTo(C.ARENA_RIGHT, C.ARENA_BOTTOM);
      ctx.lineTo(C.ARENA_RIGHT, C.ARENA_BOTTOM - 16);
      ctx.stroke();

      // Corner rivets
      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("◆", 14, 13);
      ctx.fillText("◆", C.WIDTH - 14, 13);
      ctx.fillText("◆", 14, C.HEIGHT - 13);
      ctx.fillText("◆", C.WIDTH - 14, C.HEIGHT - 13);

      // Side Hex Memory Gutters (0x10..0x90)
      ctx.font = `700 8px ${HA.FONT_STACK}`;
      for (const row of HEX_ROWS) {
        ctx.fillStyle = row.rail ? theme.danger.css : theme.muted.css;
        ctx.globalAlpha = row.rail ? (theme.isLight ? 0.62 : 0.48) : theme.isLight ? 0.46 : 0.32;
        ctx.save();
        ctx.translate(12, row.y);
        ctx.rotate(-Math.PI * 0.5);
        ctx.fillText(row.hex, 0, 0);
        ctx.restore();

        ctx.save();
        ctx.translate(948, row.y);
        ctx.rotate(Math.PI * 0.5);
        ctx.fillText(row.hex, 0, 0);
        ctx.restore();
      }
      ctx.globalAlpha = 1;

      // Inner-lip spawn chevrons (unobstructed bezels)
      ctx.font = `700 9px ${HA.FONT_STACK}`;
      for (const ry of Logic.RAIL_YS) {
        ctx.fillStyle = theme.danger.css;
        ctx.globalAlpha = 0.52;
        ctx.fillText("►", C.ARENA_LEFT + 6, ry);
        ctx.fillText("◄", C.ARENA_RIGHT - 6, ry);
      }
      for (const gx of Logic.GATE_XS) {
        ctx.fillStyle = theme.warn.css;
        ctx.globalAlpha = 0.5;
        ctx.fillText("▼", gx, C.ARENA_TOP + 7);
        ctx.fillText("▲", gx, C.ARENA_BOTTOM - 7);
      }
      ctx.globalAlpha = 1;
    });

    // 2. Hero Sprites (idle, move:a/b, blink, ghost, invuln, hit, shield_ring, mag_ring)
    const drawHeroBase = (ctx, isInvuln) => {
      if (!theme.isLight) {
        ctx.fillStyle = (isInvuln ? theme.accentAlt : theme.ok).css;
        ctx.globalAlpha = 0.18;
        ctx.beginPath();
        ctx.arc(16, 16, 14.5, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = 1;
      }
      ctx.fillStyle = isInvuln ? theme.fill(theme.accentAlt).css : theme.isLight ? theme.surface.css : theme.bg.css;
      drawRoundedRect(ctx, 5, 5, 22, 22, 7);
      ctx.fill();
      ctx.strokeStyle = (isInvuln ? theme.accentAlt : theme.ok).css;
      ctx.lineWidth = strokeW;
      drawRoundedRect(ctx, 5, 5, 22, 22, 7);
      ctx.stroke();

      if (isInvuln) {
        ctx.save();
        ctx.strokeStyle = theme.accentAlt.css;
        ctx.lineWidth = 1.6;
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        ctx.arc(16, 16, 14.5, 0, Math.PI * 2);
        ctx.stroke();
        ctx.restore();
      } else {
        ctx.strokeStyle = theme.accentAlt.css;
        ctx.globalAlpha = 0.65;
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.arc(16, 16, 6.5, 0, Math.PI * 2);
        ctx.stroke();
        ctx.globalAlpha = 1;
      }
    };

    bakeCanvasTexture(scene, "hero:idle", 32, 32, (ctx) => {
      drawHeroBase(ctx, false);
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("▲", 16, 7.5);
      ctx.font = `800 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ok.css;
      ctx.fillText("◀", 7.5, 16.5);
      ctx.fillText("▶", 24.5, 16.5);
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillText("═", 16, 25);
      if (theme.glowBlur > 0) {
        ctx.shadowColor = theme.ok.css;
        ctx.shadowBlur = theme.glowBlur;
      }
      ctx.font = `800 12px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("◉", 16, 16.5);
      ctx.shadowBlur = 0;
    });

    bakeCanvasTexture(scene, "hero:move:a", 32, 32, (ctx) => {
      drawHeroBase(ctx, false);
      ctx.font = `800 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("▲", 16, 6.5);
      ctx.fillStyle = theme.ok.css;
      ctx.fillText("◄", 7, 16);
      ctx.fillText("►", 25, 16);
      ctx.font = `800 8px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.warn.css;
      ctx.fillText("▪", 12.5, 25.5);
      ctx.fillText("▪", 19.5, 25.5);
      if (theme.glowBlur > 0) {
        ctx.shadowColor = theme.ok.css;
        ctx.shadowBlur = theme.glowBlur;
      }
      ctx.font = `800 12px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("◉", 16, 16);
      ctx.shadowBlur = 0;
    });

    bakeCanvasTexture(scene, "hero:move:b", 32, 32, (ctx) => {
      drawHeroBase(ctx, false);
      ctx.font = `800 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("▲", 16, 7);
      ctx.fillStyle = theme.ok.css;
      ctx.fillText("◀", 7.5, 16.5);
      ctx.fillText("▶", 24.5, 16.5);
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("▒", 16, 25.5);
      ctx.font = `800 12px ${HA.FONT_STACK}`;
      ctx.fillText("◆", 16, 16);
    });

    bakeCanvasTexture(scene, "hero:blink", 36, 36, (ctx) => {
      if (!theme.isLight) {
        ctx.fillStyle = theme.accentAlt.css;
        ctx.globalAlpha = 0.28;
        ctx.beginPath();
        ctx.arc(18, 18, 16.5, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = 1;
      }
      ctx.fillStyle = theme.fill(theme.accentAlt).css;
      drawRoundedRect(ctx, 6, 6, 24, 24, 8);
      ctx.fill();
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = strokeW;
      drawRoundedRect(ctx, 6, 6, 24, 24, 8);
      ctx.stroke();

      ctx.save();
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 1.4;
      ctx.setLineDash([4, 3]);
      ctx.beginPath();
      ctx.arc(18, 18, 16, 0, Math.PI * 2);
      ctx.stroke();
      ctx.restore();

      ctx.font = `800 8.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("▲▲", 18, 8);
      ctx.font = `800 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("◄", 8.5, 18);
      ctx.fillText("►", 27.5, 18);
      ctx.font = `800 13px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("◉", 18, 18);
      ctx.font = `800 8.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("▒░▒", 18, 27);
    });

    bakeCanvasTexture(scene, "hero:ghost", 32, 32, (ctx) => {
      ctx.fillStyle = rgbaCss(theme.accentAlt, theme.isLight ? 0.12 : 0.16);
      drawRoundedRect(ctx, 5, 5, 22, 22, 7);
      ctx.fill();
      ctx.save();
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 1.5;
      ctx.setLineDash([4, 3]);
      drawRoundedRect(ctx, 5, 5, 22, 22, 7);
      ctx.stroke();
      ctx.restore();
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("▲", 16, 7.5);
      ctx.font = `800 12px ${HA.FONT_STACK}`;
      ctx.fillText("◇", 16, 16.5);
      ctx.font = `800 8px ${HA.FONT_STACK}`;
      ctx.fillText("░", 16, 25);
    });

    bakeCanvasTexture(scene, "hero:invuln", 32, 32, (ctx) => {
      drawHeroBase(ctx, true);
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("▲", 16, 7.5);
      ctx.font = `800 11px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("(", 7.5, 16.5);
      ctx.fillText(")", 24.5, 16.5);
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillText("═", 16, 25);
      ctx.font = `800 12px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("◎", 16, 16.5);
    });

    bakeCanvasTexture(scene, "hero:hit", 32, 32, (ctx) => {
      ctx.fillStyle = theme.fill(theme.danger).css;
      drawRoundedRect(ctx, 5, 5, 22, 22, 6);
      ctx.fill();
      ctx.save();
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 2;
      ctx.setLineDash([4, 2]);
      drawRoundedRect(ctx, 5, 5, 22, 22, 6);
      ctx.stroke();
      ctx.restore();
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.warn.css;
      ctx.fillText("*!*", 16, 8);
      ctx.font = `800 14px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.danger.css;
      ctx.fillText("×", 16, 16.5);
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillText("░▒░", 16, 25);
    });

    bakeCanvasTexture(scene, "hero:shield_ring", 42, 42, (ctx) => {
      ctx.save();
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 1.8;
      ctx.setLineDash([5, 3]);
      ctx.beginPath();
      ctx.arc(21, 21, 18.5, 0, Math.PI * 2);
      ctx.stroke();
      ctx.restore();
      ctx.font = `800 8px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ok.css;
      ctx.fillText("◆", 21, 2.5);
      ctx.fillText("◆", 21, 39.5);
      ctx.fillText("◆", 2.5, 21);
      ctx.fillText("◆", 39.5, 21);
    });

    bakeCanvasTexture(scene, "fx:mag_ring", 128, 128, (ctx) => {
      ctx.fillStyle = rgbaCss(theme.accent, theme.isLight ? 0.05 : 0.08);
      ctx.beginPath();
      ctx.arc(64, 64, 58, 0, Math.PI * 2);
      ctx.fill();

      ctx.save();
      ctx.strokeStyle = theme.accent.css;
      ctx.lineWidth = 1.8;
      ctx.setLineDash([7, 5]);
      ctx.beginPath();
      ctx.arc(64, 64, 58, 0, Math.PI * 2);
      ctx.stroke();

      ctx.strokeStyle = theme.accentAlt.css;
      ctx.globalAlpha = 0.62;
      ctx.lineWidth = 1;
      ctx.setLineDash([2, 6]);
      ctx.beginPath();
      ctx.arc(64, 64, 40, 0, Math.PI * 2);
      ctx.stroke();
      ctx.restore();

      ctx.font = `800 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("▼", 64, 12);
      ctx.fillText("▲", 64, 116);
      ctx.fillText("►", 12, 64);
      ctx.fillText("◄", 116, 64);
    });

    // 3. Standard Collectibles (relic, artifact, prism)
    for (const frame of ["a", "b"]) {
      bakeCanvasTexture(scene, `col:relic:${frame}`, 24, 24, (ctx) => {
        if (!theme.isLight) {
          ctx.fillStyle = theme.warn.css;
          ctx.globalAlpha = 0.16;
          ctx.beginPath();
          ctx.arc(12, 12, 11.5, 0, Math.PI * 2);
          ctx.fill();
          ctx.globalAlpha = 1;
        }
        ctx.fillStyle = theme.fill(theme.warn).css;
        ctx.beginPath();
        ctx.arc(12, 12, frame === "a" ? 9.5 : 10.3, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = theme.warn.css;
        ctx.globalAlpha = frame === "a" ? 0.86 : 1.0;
        ctx.lineWidth = theme.isLight ? 1.8 : 1.4;
        ctx.stroke();
        ctx.globalAlpha = 1;

        if (frame === "a") {
          ctx.font = `800 10px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("[", 4.5, 12.5);
          ctx.fillText("]", 19.5, 12.5);
          if (theme.glowBlur > 0) {
            ctx.shadowColor = theme.warn.css;
            ctx.shadowBlur = theme.glowBlur;
          }
          ctx.font = `800 13px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.warn.css;
          ctx.fillText("◆", 12, 12.5);
          ctx.shadowBlur = 0;
        } else {
          ctx.font = `800 9px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.warn.css;
          ctx.fillText("·", 5, 5);
          ctx.fillText("·", 19, 5);
          ctx.fillText("·", 5, 19);
          ctx.fillText("·", 19, 19);
          ctx.font = `800 13px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("◇", 12, 12.5);
          ctx.font = `800 11px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.warn.css;
          ctx.fillText("·", 12, 12.5);
        }
      });
    }

    for (const frame of ["a", "b"]) {
      bakeCanvasTexture(scene, `col:artifact:${frame}`, 28, 28, (ctx) => {
        if (!theme.isLight) {
          ctx.fillStyle = theme.accentAlt.css;
          ctx.globalAlpha = 0.18;
          ctx.beginPath();
          ctx.arc(14, 14, 13, 0, Math.PI * 2);
          ctx.fill();
          ctx.globalAlpha = 1;
        }
        ctx.fillStyle = theme.fill(theme.accentAlt).css;
        drawRoundedRect(ctx, 4, 4, 20, 20, 6);
        ctx.fill();
        ctx.strokeStyle = theme.accentAlt.css;
        ctx.lineWidth = theme.isLight ? 1.9 : 1.6;
        drawRoundedRect(ctx, 4, 4, 20, 20, 6);
        ctx.stroke();

        ctx.strokeStyle = theme.ink.css;
        ctx.globalAlpha = 0.45;
        ctx.lineWidth = 0.8;
        ctx.beginPath();
        ctx.arc(14, 14, 6.5, 0, Math.PI * 2);
        ctx.stroke();
        ctx.globalAlpha = 1;

        if (frame === "a") {
          ctx.font = `800 9px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.accentAlt.css;
          ctx.fillText("╭", 6, 6.5);
          ctx.fillText("╮", 22, 6.5);
          ctx.fillText("╰", 6, 22);
          ctx.fillText("╯", 22, 22);
          if (theme.glowBlur > 0) {
            ctx.shadowColor = theme.accentAlt.css;
            ctx.shadowBlur = theme.glowBlur;
          }
          ctx.font = `800 14px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("◉", 14, 14.5);
          ctx.shadowBlur = 0;
        } else {
          ctx.font = `800 9px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.accentAlt.css;
          ctx.fillText("+", 14, 4.5);
          ctx.fillText("+", 14, 24);
          ctx.fillText("+", 4.5, 14.5);
          ctx.fillText("+", 23.5, 14.5);
          ctx.font = `800 14px ${HA.FONT_STACK}`;
          ctx.fillText("◎", 14, 14.5);
          ctx.font = `800 12px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("·", 14, 14.5);
        }
      });
    }

    for (const frame of ["a", "b"]) {
      bakeCanvasTexture(scene, `col:prism:${frame}`, 30, 30, (ctx) => {
        if (!theme.isLight) {
          ctx.fillStyle = theme.ok.css;
          ctx.globalAlpha = 0.22;
          ctx.beginPath();
          ctx.arc(15, 15, 14.5, 0, Math.PI * 2);
          ctx.fill();
          ctx.globalAlpha = 1;
        }
        ctx.fillStyle = theme.fill(theme.ok).css;
        drawRoundedRect(ctx, 3, 3, 24, 24, 9);
        ctx.fill();
        ctx.strokeStyle = theme.ok.css;
        ctx.lineWidth = strokeW;
        drawRoundedRect(ctx, 3, 3, 24, 24, 9);
        ctx.stroke();

        ctx.strokeStyle = (frame === "a" ? theme.accentAlt : theme.warn).css;
        ctx.lineWidth = 1.1;
        ctx.beginPath();
        ctx.moveTo(15, 5);
        ctx.lineTo(25, 15);
        ctx.lineTo(15, 25);
        ctx.lineTo(5, 15);
        ctx.closePath();
        ctx.stroke();

        if (frame === "a") {
          ctx.font = `800 10px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.warn.css;
          ctx.fillText("*", 15, 5.5);
          ctx.fillText("*", 15, 25);
          ctx.fillText("*", 5.5, 15.5);
          ctx.fillText("*", 24.5, 15.5);
          if (theme.glowBlur > 0) {
            ctx.shadowColor = theme.ok.css;
            ctx.shadowBlur = theme.glowBlur;
          }
          ctx.font = `800 14px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("◆", 15, 15.5);
          ctx.shadowBlur = 0;
        } else {
          ctx.font = `800 10px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.accentAlt.css;
          ctx.fillText("+", 7, 7.5);
          ctx.fillText("+", 23, 7.5);
          ctx.fillText("+", 7, 23.5);
          ctx.fillText("+", 23, 23.5);
          ctx.font = `800 14px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.ok.css;
          ctx.fillText("◉", 15, 15.5);
          ctx.font = `800 12px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("·", 15, 15.5);
        }
      });
    }

    // 4. Chamfered PCB Tactical Exploit Chips (`chip:emp`, `chip:mag`, `chip:frz`, 48x24)
    const bakeChip = (key, label, role, pins, leftCh, rightCh) => {
      bakeCanvasTexture(scene, key, 48, 24, (ctx) => {
        if (!theme.isLight) {
          ctx.fillStyle = role.css;
          ctx.globalAlpha = 0.22;
          drawChipPath(ctx, 2, 2, 44, 20, 5);
          ctx.fill();
          ctx.globalAlpha = 1;
        }
        ctx.fillStyle = theme.fill(role).css;
        drawChipPath(ctx, 4, 4, 40, 16, 4);
        ctx.fill();
        ctx.strokeStyle = role.css;
        ctx.lineWidth = theme.isLight ? 2.0 : 1.7;
        drawChipPath(ctx, 4, 4, 40, 16, 4);
        ctx.stroke();

        // Subtle 1px top ink sheen
        ctx.fillStyle = theme.ink.css;
        ctx.globalAlpha = 0.18;
        ctx.fillRect(9, 5, 30, 1);
        ctx.globalAlpha = 1;

        ctx.font = `800 7px ${HA.FONT_STACK}`;
        ctx.fillStyle = role.css;
        for (const px of pins) {
          ctx.fillText("▪", px, 2);
          ctx.fillText("▪", px, 22);
        }
        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillText(leftCh, 7, 12.5);
        ctx.fillText(rightCh, 41, 12.5);

        ctx.font = `800 10px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText(label, 24, 12.5);
      });
    };
    bakeChip("chip:emp", "[EMP]", theme.warn, [14, 24, 34], "▐", "▌");
    bakeChip("chip:mag", "[MAG]", theme.accent, [16, 32], "►", "◄");
    bakeChip("chip:frz", "[FRZ]", theme.accentAlt, [12, 20, 28, 36], "║", "║");

    // 5. Spawn Telegraph & Linux Process Stencil Daemons (WORM, FORK, CRON)
    bakeCanvasTexture(scene, "fx:warn_gate", 36, 36, (ctx) => {
      ctx.fillStyle = theme.fill(theme.danger).css;
      ctx.globalAlpha = 0.34;
      drawRoundedRect(ctx, 2, 2, 32, 32, 2);
      ctx.fill();
      ctx.globalAlpha = 0.9;
      ctx.fillStyle = theme.isLight ? theme.surface.css : theme.bg.css;
      drawRoundedRect(ctx, 6, 11, 24, 14, 2);
      ctx.fill();
      ctx.globalAlpha = 1;

      ctx.font = `800 11px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.danger.css;
      ctx.fillText("┌", 6, 7);
      ctx.fillText("┐", 30, 7);
      ctx.fillText("└", 6, 29.5);
      ctx.fillText("┘", 30, 29.5);
      ctx.fillStyle = theme.isLight ? theme.danger.css : theme.warn.css;
      ctx.fillText("[!]", 18, 18.5);
    });

    // WORM (sweeper, 44x24)
    for (const frame of ["a", "b"]) {
      bakeCanvasTexture(scene, `enemy:sweeper:${frame}`, 44, 24, (ctx) => {
        ctx.beginPath();
        ctx.moveTo(1, 12);
        ctx.lineTo(7, 3);
        ctx.lineTo(37, 3);
        ctx.lineTo(43, 12);
        ctx.lineTo(37, 21);
        ctx.lineTo(7, 21);
        ctx.closePath();
        ctx.fillStyle = theme.fill(theme.danger).css;
        ctx.fill();
        ctx.strokeStyle = theme.danger.css;
        ctx.lineWidth = strokeW;
        ctx.stroke();

        ctx.fillStyle = rgbaCss(theme.isLight ? theme.surface : theme.bg, 0.86);
        ctx.fillRect(9, 7, 26, 10);

        ctx.font = `800 9px ${HA.FONT_STACK}`;
        ctx.fillStyle = (frame === "a" ? theme.danger : theme.warn).css;
        ctx.fillText(frame === "a" ? "◄" : "◀", 5, 12.5);
        ctx.fillText(frame === "a" ? "►" : "▶", 39, 12.5);

        ctx.font = `800 8.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = frame === "a" ? theme.ink.css : theme.isLight ? theme.danger.css : theme.warn.css;
        ctx.fillText("WORM", 22, 12.5);

        ctx.font = `800 7px ${HA.FONT_STACK}`;
        if (frame === "a") {
          ctx.fillStyle = theme.warn.css;
          ctx.fillText("▀", 22, 4.5);
          ctx.fillText("▄", 22, 19.5);
        } else {
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("▀", 15, 4.5);
          ctx.fillText("▀", 29, 4.5);
          ctx.fillText("▄", 15, 19.5);
          ctx.fillText("▄", 29, 19.5);
        }
      });
    }

    // FORK (bouncer, 34x32)
    for (const frame of ["a", "b"]) {
      bakeCanvasTexture(scene, `enemy:bouncer:${frame}`, 34, 32, (ctx) => {
        ctx.fillStyle = theme.fill(frame === "a" ? theme.warn : theme.danger).css;
        ctx.fillRect(4, 4, 26, 24);
        ctx.strokeStyle = (frame === "a" ? theme.warn : theme.danger).css;
        ctx.lineWidth = 2;
        ctx.strokeRect(4, 4, 26, 24);
        if (frame === "a") {
          ctx.strokeStyle = theme.danger.css;
          ctx.lineWidth = 1;
          ctx.strokeRect(7, 7, 20, 18);
        }
        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.warn.css;
        ctx.fillText(frame === "a" ? "┏━━┓" : "┣━━┫", 17, 7.5);
        ctx.fillText(frame === "a" ? "┗━━┛" : "┣━━┫", 17, 25.5);
        ctx.fillText("┃", 5.5, 16.5);
        ctx.fillText("┃", 28.5, 16.5);

        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = frame === "a" ? theme.ink.css : theme.isLight ? theme.danger.css : theme.ink.css;
        ctx.fillText("FORK", 17, 16.5);

        const stud = frame === "a" ? "▪" : "×";
        ctx.font = `800 7px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.danger.css;
        ctx.fillText(stud, 2.5, 2.5);
        ctx.fillText(stud, 31.5, 2.5);
        ctx.fillText(stud, 2.5, 29.5);
        ctx.fillText(stud, 31.5, 29.5);
      });
    }

    // CRON (seeker, 36x36, kept upright so label stays legible!)
    for (const frame of ["a", "b"]) {
      bakeCanvasTexture(scene, `enemy:seeker:${frame}`, 36, 36, (ctx) => {
        ctx.beginPath();
        ctx.moveTo(18, 2);
        ctx.lineTo(34, 18);
        ctx.lineTo(18, 34);
        ctx.lineTo(2, 18);
        ctx.closePath();
        ctx.fillStyle = theme.fill(theme.danger).css;
        ctx.fill();
        ctx.strokeStyle = theme.danger.css;
        ctx.lineWidth = strokeW;
        ctx.stroke();

        if (frame === "b") {
          ctx.beginPath();
          ctx.moveTo(18, 6);
          ctx.lineTo(30, 18);
          ctx.lineTo(18, 30);
          ctx.lineTo(6, 18);
          ctx.closePath();
          ctx.strokeStyle = theme.warn.css;
          ctx.lineWidth = 1;
          ctx.stroke();
        }

        ctx.fillStyle = rgbaCss(theme.isLight ? theme.surface : theme.bg, 0.88);
        ctx.fillRect(7, 13, 22, 10);

        ctx.font = `800 8.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = (frame === "a" ? theme.danger : theme.warn).css;
        ctx.fillText("▲", 18, 6.5);
        ctx.fillText("▼", 18, 30);
        ctx.fillText(frame === "a" ? "◄" : "◀", 5.5, 18.5);
        ctx.fillText(frame === "a" ? "►" : "▶", 30.5, 18.5);

        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = frame === "a" ? (theme.isLight ? theme.danger.css : theme.warn.css) : theme.ink.css;
        ctx.fillText("CRON", 18, 18.5);
      });
    }

    // 6. FX Textures (100% theme-derived — zero raw hex!)
    bakeCanvasTexture(scene, "fx:nova_ring", 96, 96, (ctx) => {
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.arc(48, 48, 42, 0, Math.PI * 2);
      ctx.stroke();

      ctx.save();
      ctx.strokeStyle = theme.ok.css;
      ctx.lineWidth = 1.2;
      ctx.setLineDash([6, 6]);
      ctx.beginPath();
      ctx.arc(48, 48, 34, 0, Math.PI * 2);
      ctx.stroke();
      ctx.restore();

      ctx.font = `800 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("◆", 48, 6);
      ctx.fillText("◆", 48, 90);
      ctx.fillText("◆", 6, 48);
      ctx.fillText("◆", 90, 48);
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("+", 18, 18);
      ctx.fillText("+", 78, 18);
      ctx.fillText("+", 18, 78);
      ctx.fillText("+", 78, 78);
    });

    bakeCanvasTexture(scene, "fx:frz_wash", C.ARENA_RIGHT - C.ARENA_LEFT, C.ARENA_BOTTOM - C.ARENA_TOP, (ctx, w, h) => {
      ctx.fillStyle = rgbaCss(theme.accentAlt, theme.isLight ? 0.11 : 0.13);
      ctx.fillRect(0, 0, w, h);
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.globalAlpha = 0.78;
      ctx.lineWidth = 2;
      ctx.strokeRect(2, 2, w - 4, h - 4);
      ctx.globalAlpha = 1;

      ctx.font = `800 15px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("┏", 12, 13);
      ctx.fillText("┓", w - 12, 13);
      ctx.fillText("┗", 12, h - 13);
      ctx.fillText("┛", w - 12, h - 13);

      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.globalAlpha = 0.34;
      ctx.fillText("░▒░", 34, 18);
      ctx.fillText("░▒░", w - 34, 18);
      ctx.fillText("░▒░", 34, h - 18);
      ctx.fillText("░▒░", w - 34, h - 18);
      ctx.globalAlpha = 1;
    });

    bakeCanvasTexture(scene, "fx:danger_vignette", C.WIDTH, C.HEIGHT, (ctx) => {
      const aw = C.ARENA_RIGHT - C.ARENA_LEFT;
      const ah = C.ARENA_BOTTOM - C.ARENA_TOP;
      if (!theme.isLight) {
        const gTop = ctx.createLinearGradient(0, C.ARENA_TOP, 0, C.ARENA_TOP + 16);
        gTop.addColorStop(0, rgbaCss(theme.danger, 0.22));
        gTop.addColorStop(1, rgbaCss(theme.danger, 0));
        ctx.fillStyle = gTop;
        ctx.fillRect(C.ARENA_LEFT, C.ARENA_TOP, aw, 16);

        const gBot = ctx.createLinearGradient(0, C.ARENA_BOTTOM, 0, C.ARENA_BOTTOM - 16);
        gBot.addColorStop(0, rgbaCss(theme.danger, 0.22));
        gBot.addColorStop(1, rgbaCss(theme.danger, 0));
        ctx.fillStyle = gBot;
        ctx.fillRect(C.ARENA_LEFT, C.ARENA_BOTTOM - 16, aw, 16);
      } else {
        ctx.strokeStyle = theme.danger.css;
        ctx.globalAlpha = 0.2;
        ctx.lineWidth = 6;
        ctx.strokeRect(C.ARENA_LEFT + 3, C.ARENA_TOP + 3, aw - 6, ah - 6);
        ctx.globalAlpha = 1;
      }

      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 2.5;
      ctx.strokeRect(C.ARENA_LEFT, C.ARENA_TOP, aw, ah);

      ctx.font = `800 16px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.danger.css;
      ctx.fillText("┏", 35, 34);
      ctx.fillText("┓", 925, 34);
      ctx.fillText("┗", 35, 546);
      ctx.fillText("┛", 925, 546);

      ctx.fillStyle = theme.bg.css;
      drawRoundedRect(ctx, 417, 5, 126, 15, 3);
      ctx.fill();
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 1;
      drawRoundedRect(ctx, 417, 5, 126, 15, 3);
      ctx.stroke();

      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.danger.css;
      ctx.fillText("[ ! LAST LIFE ! ]", C.CENTER_X, 13);
    });

    // Role-baked trail dots & EMP shard sprite (zero raw hex!)
    const trailRoles = [
      ["fx:trail:ok", theme.ok],
      ["fx:trail:danger", theme.danger],
      ["fx:trail:warn", theme.warn],
      ["fx:trail:blink", theme.accentAlt],
    ];
    for (const [k, col] of trailRoles) {
      bakeCanvasTexture(scene, k, 12, 12, (ctx) => {
        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = col.css;
        ctx.fillText("▪", 6, 6.5);
      });
    }

    bakeCanvasTexture(scene, "fx:shard", 16, 16, (ctx) => {
      ctx.font = `800 12px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.warn.css;
      ctx.fillText("◆", 8, 8.5);
    });

    bakeSparkBank(scene);
  }

  class AsterixScene extends Phaser.Scene {
    constructor() {
      super("AsterixScene");
      const prefs = loadPrefs();
      const unlocked = loadUnlockedTier();
      this.state = Logic.createInitialState({
        pace: prefs.pace,
        startLives: prefs.startLives,
        unlockedTier: unlocked,
        startTier: prefs.startTier,
        bestScore: HA.storage.getBest(Logic.bestKey(prefs)),
        seed: (Date.now() ^ 0x41535458) >>> 0,
      });

      this.titleRow = 0; // 0 = PACE, 1 = LIVES, 2 = START TIER
      this.lastOverlayKey = "";
      this.hitStopMs = 0;
      this.heroAnimMs = 0;
      this.trailTickMs = 0;
      this.ghostTickMs = 0;
      this.empFlashMs = 0;
      this.newRunRequested = false;

      this.collectibleSprites = new Map();
      this.enemySprites = new Map();
      this.popupPool = [];
      this.trailPool = [];
      this.ghostPool = [];
      this.shardPool = [];
      this.trailCursor = 0;
      this.ghostCursor = 0;
      this.shardCursor = 0;

      this.lastTopLeftStr = "";
      this.lastBlinkStr = "";
      this.lastEmpStr = "";
      this.lastMagStr = "";
      this.lastFrzStr = "";
      this.lastStatStr = "";
      this.freezeTintInt = theme.isLight ? theme.mix(theme.accentAlt, theme.ink, 0.35).int : theme.accentAlt.int;
    }

    create() {
      activeScene = this;
      bakeAllTextures(this);

      // Phaser 3.90 WebGL bloom + vignette atmosphere
      HA.fx.applyCameraAtmosphere(this, theme, { bloomStrength: 1.07, bloomBlur: 0.85, vignetteStrength: 0.16 });

      // Static arena backdrop
      this.add.image(C.CENTER_X, C.CENTER_Y, "bg:arena").setDisplaySize(C.WIDTH, C.HEIGHT).setDepth(0);

      // SIGSTOP Freeze arena wash
      this.frzWash = this.add
        .image(C.CENTER_X, C.CENTER_Y, "fx:frz_wash")
        .setDisplaySize(C.ARENA_RIGHT - C.ARENA_LEFT, C.ARENA_BOTTOM - C.ARENA_TOP)
        .setAlpha(0)
        .setDepth(1);

      // Pooled motion trail dots (24 sprites)
      for (let i = 0; i < 24; i += 1) {
        const sp = this.add.image(-100, -100, "fx:trail:ok").setDisplaySize(12, 12).setAlpha(0).setDepth(3);
        this.trailPool.push({ sp, active: false, life: 0, maxLife: 160, startAlpha: 0.35 });
      }

      // MAG Vacuum aura ring around hero
      this.heroMagRing = this.add
        .image(C.CENTER_X, C.CENTER_Y, "fx:mag_ring")
        .setDisplaySize(128, 128)
        .setDepth(4)
        .setVisible(false);

      // Blink ghost afterimage pool (6 sprites)
      for (let i = 0; i < 6; i += 1) {
        const sp = this.add.image(-100, -100, "hero:ghost").setDisplaySize(32, 32).setAlpha(0).setDepth(6);
        this.ghostPool.push({ sp, active: false, life: 0, maxLife: 210, startAlpha: 0.65 });
      }

      // EMP vaporized-daemon homing shard pool (14 sprites)
      for (let i = 0; i < 14; i += 1) {
        const sp = this.add.image(-100, -100, "fx:shard").setDisplaySize(16, 16).setAlpha(0).setDepth(8);
        this.shardPool.push({ sp, active: false, life: 0, maxLife: 320, sx: 0, sy: 0 });
      }

      // Hero sprite + optional Aegis shield halo
      this.heroShieldSprite = this.add
        .image(C.CENTER_X, C.CENTER_Y, "hero:shield_ring")
        .setDisplaySize(42, 42)
        .setDepth(6)
        .setVisible(false);
      this.heroSprite = this.add
        .image(C.CENTER_X, C.CENTER_Y, "hero:idle")
        .setDisplaySize(32, 32)
        .setDepth(7);
      HA.fx.applySpriteGlow(this, this.heroSprite, theme.ok.int, theme, 1.8, 7);

      // Shockwave nova ring & side hex gutter player row pips
      this.novaRing = this.add.image(C.CENTER_X, C.CENTER_Y, "fx:nova_ring").setDisplaySize(96, 96).setAlpha(0).setDepth(9);
      this.rowPipLeft = this.add
        .text(23, C.CENTER_Y, "►", { fontFamily: HA.FONT_STACK, fontSize: "9px", fontStyle: "bold", color: theme.ok.css })
        .setOrigin(0.5)
        .setDepth(9)
        .setVisible(false);
      this.rowPipRight = this.add
        .text(937, C.CENTER_Y, "◄", { fontFamily: HA.FONT_STACK, fontSize: "9px", fontStyle: "bold", color: theme.ok.css })
        .setOrigin(0.5)
        .setDepth(9)
        .setVisible(false);

      // Last-life danger border vignette
      this.dangerVignette = this.add
        .image(C.CENTER_X, C.CENTER_Y, "fx:danger_vignette")
        .setDisplaySize(C.WIDTH, C.HEIGHT)
        .setAlpha(0)
        .setDepth(11);

      // Pooled floating ASCII callouts (14 Text objects)
      for (let i = 0; i < 14; i += 1) {
        const txt = this.add
          .text(-200, -200, "", {
            fontFamily: HA.FONT_STACK,
            fontSize: "13px",
            fontStyle: "bold",
            color: theme.ink.css,
          })
          .setOrigin(0.5)
          .setDepth(12)
          .setVisible(false);
        this.popupPool.push({ txt, active: false, life: 0, maxLife: 620, vy: -38 });
      }

      // Live Top & Bottom Cyberdeck Telemetry Bezels (Depth 13)
      this.bezelTopLeft = this.add
        .text(34, 13, "root@sec04 :: T01 [░░░░░░░░] 0/6", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.ok.css,
        })
        .setOrigin(0, 0.5)
        .setDepth(13);

      this.auditLogText = this.add
        .text(926, 13, "> AUDIT_LOG: SECTOR-04 READY", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.accentAlt.css,
        })
        .setOrigin(1, 0.5)
        .setDepth(13);

      this.blinkBarText = this.add
        .text(34, 567, "BLINK [██████] READY", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.accentAlt.css,
        })
        .setOrigin(0, 0.5)
        .setDepth(13);

      this.trayEmpText = this.add
        .text(388, 567, "[EMP ···]", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.muted.css,
        })
        .setOrigin(0.5, 0.5)
        .setDepth(13);

      this.trayMagText = this.add
        .text(480, 567, "[MAG ···]", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.muted.css,
        })
        .setOrigin(0.5, 0.5)
        .setDepth(13);

      this.trayFrzText = this.add
        .text(572, 567, "[FRZ ···]", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.muted.css,
        })
        .setOrigin(0.5, 0.5)
        .setDepth(13);

      this.arenaStatText = this.add
        .text(926, 567, "COMBO ×1 · DAEMONS 00/05", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.muted.css,
        })
        .setOrigin(1, 0.5)
        .setDepth(13);

      // Shared Additive Phaser 3.90 spark emitter
      this.sparkEmitter = this.add
        .particles(0, 0, "fx:star", {
          speed: { min: 65, max: 195 },
          angle: { min: 0, max: 360 },
          gravityY: 0,
          lifespan: { min: 220, max: 440 },
          alpha: { start: 1, end: 0 },
          scale: { start: 0.65, end: 0.25 },
          emitting: false,
        })
        .setDepth(10);
      HA.fx.applySparkBlend(this.sparkEmitter, theme);

      // Subtle CRT scanlines
      HA.fx.createScanlineOverlay(this, C.WIDTH, C.HEIGHT, theme, 40);

      // Dedicated `N` key listener for New Run (Tier 01) on game_over (zero Alt conflict)
      window.addEventListener("keydown", (e) => {
        if (e.altKey || e.metaKey || e.ctrlKey) return;
        if (e.code === "KeyN" && this.state.phase === "game_over") {
          e.preventDefault();
          this.newRunRequested = true;
        }
      });

      const autoPause = () => {
        if (this.state.phase === "playing" || this.state.phase === "respawn") {
          Logic.pauseGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
        }
      };
      window.addEventListener("blur", autoPause);
      document.addEventListener("visibilitychange", () => {
        if (document.hidden) autoPause();
      });

      this.syncEntities(0);
      this.syncBezels(0);
      this.syncOverlay(true);
      this.syncHud();
    }

    setAuditLog(msg, role = theme.accentAlt) {
      if (this.auditLogText) {
        this.auditLogText.setText(`> AUDIT_LOG: ${msg}`).setColor(role.css);
      }
    }

    emitSparks(x, y, opts = {}) {
      HA.ascii.emitSparks(this.sparkEmitter, {
        x,
        y,
        angleMin: opts.angleMin !== undefined ? opts.angleMin : 0,
        angleMax: opts.angleMax !== undefined ? opts.angleMax : 360,
        speedMin: opts.speedMin !== undefined ? opts.speedMin : 65,
        speedMax: opts.speedMax !== undefined ? opts.speedMax : 195,
        colorInt: opts.colorInt !== undefined ? opts.colorInt : theme.warn.int,
        count: opts.count !== undefined ? opts.count : 8,
        keys: opts.keys || ["fx:star", "fx:plus", "fx:dot"],
        reducedMotion: theme.reducedMotion,
      });
    }

    spawnNova(x, y, tintInt = null, scaleEnd = 2.5) {
      this.tweens.killTweensOf(this.novaRing);
      if (tintInt !== null) this.novaRing.setTint(tintInt);
      else this.novaRing.clearTint();
      const s0 = theme.reducedMotion ? 0.5 : 0.25;
      const s1 = theme.reducedMotion ? Math.min(1.8, scaleEnd * 0.65) : scaleEnd;
      const dur = theme.reducedMotion ? 220 : 380;
      this.novaRing.setPosition(x, y).setDisplaySize(96 * s0, 96 * s0).setAlpha(0.95);
      this.tweens.add({
        targets: this.novaRing,
        displayWidth: 96 * s1,
        displayHeight: 96 * s1,
        alpha: 0,
        duration: dur,
        ease: "Cubic.easeOut",
      });
    }

    spawnCallout(x, y, text, colorCss, fontSize = "13px", maxLife = 620) {
      const slot = this.popupPool.find((p) => !p.active) || this.popupPool[0];
      slot.active = true;
      slot.life = 0;
      slot.maxLife = maxLife;
      slot.vy = -38;
      slot.txt
        .setText(text)
        .setColor(colorCss)
        .setFontSize(fontSize)
        .setPosition(x, y)
        .setAlpha(1)
        .setVisible(true);
    }

    spawnTrail(x, y, texKey, startAlpha = 0.36, maxLife = 155) {
      if (theme.reducedMotion) return;
      const slot = this.trailPool[this.trailCursor];
      this.trailCursor = (this.trailCursor + 1) % this.trailPool.length;
      slot.active = true;
      slot.life = 0;
      slot.maxLife = maxLife;
      slot.startAlpha = startAlpha;
      slot.sp.setTexture(texKey).setPosition(x, y).setAlpha(startAlpha);
    }

    spawnGhost(x, y, angleDeg) {
      if (theme.reducedMotion) return;
      const slot = this.ghostPool[this.ghostCursor];
      this.ghostCursor = (this.ghostCursor + 1) % this.ghostPool.length;
      slot.active = true;
      slot.life = 0;
      slot.maxLife = 210;
      slot.startAlpha = theme.isLight ? 0.55 : 0.72;
      slot.sp.setPosition(x, y).setAngle(angleDeg).setScale(1).setAlpha(slot.startAlpha);
    }

    spawnShard(x, y) {
      const slot = this.shardPool[this.shardCursor];
      this.shardCursor = (this.shardCursor + 1) % this.shardPool.length;
      slot.active = true;
      slot.life = 0;
      slot.maxLife = 320;
      slot.sx = x;
      slot.sy = y;
      slot.sp.setPosition(x, y).setAlpha(1).setScale(1);
    }

    destroySpriteSafely(sp) {
      if (!sp) return;
      if (sp.postFX) {
        try {
          sp.postFX.clear();
        } catch (_) {
          /* ignore */
        }
      }
      sp.destroy();
    }

    clearEntitySprites() {
      for (const sp of this.collectibleSprites.values()) this.destroySpriteSafely(sp);
      this.collectibleSprites.clear();
      for (const sp of this.enemySprites.values()) this.destroySpriteSafely(sp);
      this.enemySprites.clear();
      for (const t of this.trailPool) {
        t.active = false;
        t.sp.setAlpha(0);
      }
      for (const g of this.ghostPool) {
        g.active = false;
        g.sp.setAlpha(0);
      }
      for (const sh of this.shardPool) {
        sh.active = false;
        sh.sp.setAlpha(0);
      }
    }

    startNewRun(overrideTier = null) {
      savePrefs(this.state.config);
      this.state.bestScore = HA.storage.getBest(Logic.bestKey(this.state.config));
      this.clearEntitySprites();
      Logic.startRun(this.state, overrideTier);
      this.empFlashMs = 0;
      this.frzWash.setAlpha(0);
      this.heroMagRing.setVisible(false);
      this.heroSprite.setVisible(true).setAlpha(1).setAngle(0);
      this.setAuditLog(`execve("/sbin/sweep") --tier=${formatTier(this.state.tier)}`, theme.ok);
      shell.setKeys(PLAY_KEYS);
      this.syncEntities(0);
      this.syncBezels(0);
      this.syncOverlay(true);
      this.syncHud();
      audio.uiTick();
    }

    continueCurrentTier() {
      this.clearEntitySprites();
      Logic.continueTier(this.state);
      this.empFlashMs = 0;
      this.frzWash.setAlpha(0);
      this.heroMagRing.setVisible(false);
      this.heroSprite.setVisible(true).setAlpha(1).setAngle(0);
      this.setAuditLog(`checkpoint: tier=${formatTier(this.state.tier)} score=${formatScore(this.state.score)}`, theme.accentAlt);
      shell.setKeys(PLAY_KEYS);
      this.syncEntities(0);
      this.syncBezels(0);
      this.syncOverlay(true);
      this.syncHud();
      audio.uiTick();
    }

    mutateTitleOption(row, delta) {
      const cfg = this.state.config;
      if (row === 0) {
        const order = ["classic", "blitz"];
        const idx = (order.indexOf(cfg.pace) + delta + order.length) % order.length;
        Logic.setConfig(this.state, {
          pace: order[idx],
          bestScore: HA.storage.getBest(Logic.bestKey({ pace: order[idx], startLives: cfg.startLives })),
        });
      } else if (row === 1) {
        const idx = (Logic.LIVES_OPTIONS.indexOf(cfg.startLives) + delta + Logic.LIVES_OPTIONS.length) % Logic.LIVES_OPTIONS.length;
        const nextLives = Logic.LIVES_OPTIONS[idx];
        Logic.setConfig(this.state, {
          startLives: nextLives,
          bestScore: HA.storage.getBest(Logic.bestKey({ pace: cfg.pace, startLives: nextLives })),
        });
      } else if (row === 2) {
        const maxT = Math.max(1, this.state.unlockedTier);
        const nextT = ((cfg.startTier - 1 + delta + maxT) % maxT) + 1;
        Logic.setConfig(this.state, { startTier: nextT });
      }
      savePrefs(this.state.config);
      audio.uiTick();
      this.syncOverlay(true);
      this.syncHud();
    }

    handleEvents(events, nowMs) {
      for (const ev of events) {
        switch (ev.type) {
          case "telegraph":
            sfx.telegraph(nowMs);
            break;

          case "collectible_spawn":
            if (ev.tactical) {
              const tag = `[${ev.kind.toUpperCase()}]`;
              const col = ev.kind === "emp" ? theme.warn : ev.kind === "mag" ? theme.accent : theme.accentAlt;
              this.setAuditLog(`exploit dropped :: ${tag}`, col);
              HA.fx.spawnRing(this, ev.x, ev.y, col.int, { startR: 6, endR: 44, duration: 240, depth: 8, theme });
            }
            break;

          case "blink_start": {
            sfx.blink();
            this.setAuditLog("kill -9 phase_blink [0.16s]", theme.accentAlt);
            const oppDeg = (Math.atan2(-ev.dy, -ev.dx) * 180) / Math.PI;
            this.emitSparks(ev.x, ev.y, {
              angleMin: oppDeg - 35,
              angleMax: oppDeg + 35,
              colorInt: theme.accentAlt.int,
              count: 9,
              speedMin: 75,
              speedMax: 185,
              keys: ["fx:shade", "fx:dot", "fx:plus"],
            });
            HA.fx.spawnRing(this, ev.x, ev.y, theme.accentAlt.int, {
              startR: 12,
              endR: 54,
              duration: 210,
              lineWidth: 2,
              depth: 8,
              theme,
            });
            HA.fx.cameraPunch(this, 1.016, 95, theme);
            break;
          }

          case "phantom_graze":
            sfx.graze(true);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            HA.fx.spawnRing(this, ev.x, ev.y, theme.accentAlt.int, { startR: 8, endR: 42, duration: 200, depth: 9, theme });
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.accentAlt.int,
              count: 6,
              speedMin: 65,
              speedMax: 155,
              keys: ["fx:star", "fx:plus", "fx:dot"],
            });
            this.spawnCallout(ev.x, ev.y - 12, `PHANTOM +${ev.points}`, theme.accentAlt.css, "12px", 520);
            this.setAuditLog(`PHANTOM GRAZE +${ev.points}`, theme.accentAlt);
            break;

          case "emp_blast": {
            this.empFlashMs = 1400;
            if (!theme.reducedMotion) this.hitStopMs = 50;
            HA.fx.cameraPunch(this, 1.032, 160, theme);
            HA.fx.cameraShake(this, 180, 0.0065, theme);
            HA.fx.cameraFlash(this, theme.warn, 110, theme);
            this.spawnNova(ev.x, ev.y, theme.warn.int, 3.5);
            HA.fx.spawnRing(this, ev.x, ev.y, theme.warn.int, {
              startR: 18,
              endR: ev.radius || C.EMP_RADIUS,
              duration: 380,
              lineWidth: 3.0,
              depth: 9,
              theme,
            });
            this.time.delayedCall(65, () => {
              HA.fx.spawnRing(this, ev.x, ev.y, theme.accentAlt.int, {
                startR: 12,
                endR: Math.round((ev.radius || C.EMP_RADIUS) * 0.76),
                duration: 310,
                lineWidth: 1.8,
                depth: 9,
                theme,
              });
            });
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.warn.int,
              count: 22,
              speedMin: 110,
              speedMax: 290,
              keys: ["fx:star", "fx:plus", "fx:cross", "fx:chunk"],
            });
            for (const d of ev.destroyed || []) {
              this.emitSparks(d.x, d.y, {
                colorInt: theme.danger.int,
                count: 7,
                speedMin: 65,
                speedMax: 190,
                keys: ["fx:cross", "fx:slash", "fx:bslash"],
              });
              this.spawnShard(d.x, d.y);
            }
            const label = ev.count > 0 ? `[EMP] SIGKILL ×${ev.count} +${ev.totalPoints}` : "[EMP] PULSE CLEAR";
            this.spawnCallout(ev.x, ev.y - 16, label, theme.warn.css, "15px", 820);
            this.setAuditLog(
              ev.count > 0 ? `EMP r=260 :: ${ev.count} purged +${ev.totalPoints}` : "EMP r=260 :: sector clear",
              theme.warn
            );
            break;
          }

          case "mag_start":
            HA.fx.spawnRing(this, ev.x, ev.y, theme.accent.int, {
              startR: 68,
              endR: 14,
              duration: 240,
              lineWidth: 2,
              depth: 9,
              theme,
            });
            HA.fx.cameraPunch(this, 1.018, 100, theme);
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.accent.int,
              count: 12,
              speedMin: 70,
              speedMax: 180,
              keys: ["fx:star", "fx:plus", "fx:dot"],
            });
            this.spawnCallout(ev.x, ev.y - 14, "[MAG] VACUUM 8.0s", theme.accent.css, "14px", 720);
            this.setAuditLog("heap_vacuum() active [8.0s]", theme.accent);
            break;

          case "mag_end":
            this.setAuditLog("heap_vacuum() expired", theme.muted);
            break;

          case "frz_start":
            HA.fx.cameraFlash(this, theme.accentAlt, 100, theme);
            HA.fx.cameraPunch(this, 1.02, 120, theme);
            HA.fx.spawnRing(this, ev.x, ev.y, theme.accentAlt.int, {
              startR: 14,
              endR: 185,
              duration: 340,
              lineWidth: 2.2,
              depth: 9,
              theme,
            });
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.accentAlt.int,
              count: 14,
              speedMin: 80,
              speedMax: 210,
              keys: ["fx:dot", "fx:plus", "fx:shade"],
            });
            this.spawnCallout(ev.x, ev.y - 14, "[FRZ] SIGSTOP 6.0s", theme.accentAlt.css, "14px", 740);
            this.setAuditLog("kill -STOP daemons [6.0s]", theme.accentAlt);
            break;

          case "frz_end":
            this.setAuditLog("kill -CONT daemons [normal]", theme.muted);
            break;

          case "pickup": {
            sfx.pickup(ev.kind, ev.combo, ev.overcharge);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            if (ev.tactical) break; // Tactical drops emit their dedicated callouts above
            const comboTag = ev.combo >= 2 ? ` ×${ev.combo}` : "";
            if (ev.kind === "prism") {
              this.emitSparks(ev.x, ev.y, {
                colorInt: theme.ok.int,
                count: 16,
                speedMin: 80,
                speedMax: 210,
                keys: ["fx:star", "fx:plus", "fx:cross", "fx:shade"],
              });
              this.spawnNova(ev.x, ev.y, theme.ok.int);
              HA.fx.cameraFlash(this, theme.ok, 85, theme);
              const label = ev.overcharge ? `+${ev.points} OVERCHARGE!` : `+${ev.points} SHIELD!`;
              this.spawnCallout(ev.x, ev.y - 10, label, theme.ok.css, "14px", 760);
              this.setAuditLog(ev.overcharge ? "aegis overcharge +500" : "aegis_firewall.ko [SHIELD]", theme.ok);
            } else if (ev.kind === "artifact") {
              this.emitSparks(ev.x, ev.y, {
                colorInt: theme.accentAlt.int,
                count: 12,
                speedMin: 75,
                speedMax: 185,
                keys: ["fx:star", "fx:plus", "fx:chunk", "fx:dot"],
              });
              this.spawnCallout(ev.x, ev.y - 10, `+${ev.points}${comboTag}`, theme.accentAlt.css, "14px", 680);
              this.setAuditLog(`decrypted rootkey +${ev.points}`, theme.accentAlt);
            } else {
              this.emitSparks(ev.x, ev.y, {
                colorInt: theme.warn.int,
                count: 8,
                speedMin: 55,
                speedMax: 150,
                keys: ["fx:star", "fx:plus", "fx:dot"],
              });
              const col = ev.combo >= 4 ? theme.ok.css : ev.combo >= 2 ? theme.accentAlt.css : theme.warn.css;
              this.spawnCallout(ev.x, ev.y - 8, `+${ev.points}${comboTag}`, col, "13px", 560);
            }
            break;
          }

          case "graze":
            sfx.graze(false);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            HA.fx.spawnRing(this, ev.x, ev.y, theme.accentAlt.int, { startR: 8, endR: 36, duration: 180, depth: 9, theme });
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.accentAlt.int,
              count: 4,
              speedMin: 55,
              speedMax: 125,
              keys: ["fx:dot", "fx:plus"],
            });
            this.spawnCallout(ev.x, ev.y - 12, `GRAZE +${ev.points}`, theme.accentAlt.css, "11px", 460);
            break;

          case "bouncer_wall": {
            sfx.ricochet();
            let aMin = 0;
            let aMax = 360;
            if (ev.side === "left") {
              aMin = -55;
              aMax = 55;
            } else if (ev.side === "right") {
              aMin = 125;
              aMax = 235;
            } else if (ev.side === "top") {
              aMin = 35;
              aMax = 145;
            } else if (ev.side === "bottom") {
              aMin = 215;
              aMax = 325;
            }
            this.emitSparks(ev.x, ev.y, {
              angleMin: aMin,
              angleMax: aMax,
              colorInt: theme.warn.int,
              count: 5,
              speedMin: 60,
              speedMax: 145,
              keys: ["fx:dot", "fx:plus", "fx:slash"],
            });
            break;
          }

          case "enemy_expire":
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.muted.int,
              count: 5,
              speedMin: 40,
              speedMax: 100,
              keys: ["fx:dot", "fx:shade"],
            });
            break;

          case "tier_up":
            sfx.tierUp();
            saveUnlockedTier(ev.unlockedTier);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            HA.fx.cameraPunch(this, 1.028, 160, theme);
            HA.fx.cameraFlash(this, theme.ok, 110, theme);
            this.spawnNova(C.CENTER_X, C.CENTER_Y, theme.ok.int);
            HA.fx.spawnRing(this, C.CENTER_X, C.CENTER_Y, theme.warn.int, {
              startR: 20,
              endR: 220,
              duration: 420,
              lineWidth: 2.5,
              depth: 9,
              theme,
            });
            HA.fx.spawnRing(this, C.CENTER_X, C.CENTER_Y, theme.accentAlt.int, {
              startR: 14,
              endR: 150,
              duration: 340,
              lineWidth: 1.6,
              depth: 9,
              theme,
            });
            this.emitSparks(C.CENTER_X, C.CENTER_Y, {
              colorInt: theme.ok.int,
              count: 20,
              speedMin: 95,
              speedMax: 255,
              keys: ["fx:star", "fx:plus", "fx:dot", "fx:chunk"],
            });
            this.spawnCallout(
              C.CENTER_X,
              C.CENTER_Y - 46,
              `◆ TIER ${formatTier(ev.tier)}  +${ev.bonus} ◆`,
              theme.ok.css,
              "16px",
              940
            );
            this.setAuditLog(`TIER ${formatTier(ev.tier)} :: chkpt=${formatScore(ev.checkpointScore)}`, theme.ok);
            break;

          case "shield_break":
            sfx.shieldBreak();
            if (!theme.reducedMotion) this.hitStopMs = 45;
            HA.fx.cameraShake(this, 110, 0.004, theme);
            HA.fx.cameraFlash(this, theme.accentAlt, 95, theme);
            this.spawnNova(ev.x, ev.y, theme.accentAlt.int);
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.accentAlt.int,
              count: 14,
              speedMin: 90,
              speedMax: 230,
              keys: ["fx:star", "fx:plus", "fx:chunk"],
            });
            this.spawnCallout(ev.x, ev.y - 16, "SHIELD ABSORB!", theme.accentAlt.css, "14px", 720);
            this.setAuditLog("aegis absorbed impact", theme.accentAlt);
            break;

          case "hit":
            if (ev.fatal) audio.gameOver();
            else audio.lifeLost();
            if (!theme.reducedMotion) this.hitStopMs = 65;
            HA.fx.cameraShake(this, 150, 0.006, theme);
            HA.fx.cameraFlash(this, theme.danger, 120, theme);
            this.heroSprite.setTexture("hero:hit").setAngle(0);
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.danger.int,
              count: 16,
              speedMin: 85,
              speedMax: 240,
              keys: ["fx:cross", "fx:slash", "fx:bslash", "fx:chunk"],
            });
            this.spawnCallout(ev.x, ev.y - 14, ev.fatal ? "KERNEL PANIC" : "SIGSEGV!", theme.danger.css, "15px", 760);
            this.setAuditLog(ev.fatal ? `KERNEL PANIC :: T${formatTier(this.state.tier)}` : "SIGSEGV :: respawning", theme.danger);
            break;

          case "respawn_done":
            sfx.respawn();
            this.spawnNova(ev.x, ev.y, theme.ok.int);
            break;

          case "game_over":
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            break;

          default:
            break;
        }
      }
    }

    syncBezels(time) {
      const s = this.state;
      const p = s.player;

      // Top-left: root@sec04 :: T01 [▓▓▓░░░░░] 3/6
      const goal = Math.max(1, s.tierGoal);
      const prog = Math.min(goal, s.tierProgress);
      const slots = 8;
      const filled = Math.round((prog / goal) * slots);
      const bar = "▓".repeat(filled) + "░".repeat(slots - filled);
      const tlStr = `root@sec04 :: T${formatTier(s.tier)} [${bar}] ${prog}/${goal}`;
      if (tlStr !== this.lastTopLeftStr) {
        this.lastTopLeftStr = tlStr;
        const tlCol = s.lives <= 1 && !p.shield && s.phase === "playing" ? theme.danger : s.tier >= 4 ? theme.warn : theme.ok;
        this.bezelTopLeft.setText(tlStr).setColor(tlCol.css);
      }

      // Bottom-left: BLINK [██████] READY / PHASE / 1.2s
      const bPct = Math.max(0, Math.min(1, 1 - p.blinkCooldown / C.BLINK_COOLDOWN_SEC));
      const bFilled = Math.round(bPct * 6);
      const bGauge = p.blinkTimer > 0 ? "▓▓▓▓▓▓" : "█".repeat(bFilled) + "░".repeat(6 - bFilled);
      const bStr =
        p.blinkTimer > 0
          ? `BLINK [${bGauge}] PHASE`
          : p.blinkCooldown <= 0
            ? `BLINK [${bGauge}] READY`
            : `BLINK [${bGauge}] ${p.blinkCooldown.toFixed(1)}s`;
      if (bStr !== this.lastBlinkStr) {
        this.lastBlinkStr = bStr;
        const bCol = p.blinkTimer > 0 ? theme.ok : p.blinkCooldown <= 0 ? theme.accentAlt : theme.muted;
        this.blinkBarText.setText(bStr).setColor(bCol.css);
      }

      // Bottom-center Exploit Tray
      const empStr = this.empFlashMs > 0 ? "[EMP BLAST!]" : "[EMP ···]";
      if (empStr !== this.lastEmpStr) {
        this.lastEmpStr = empStr;
        this.trayEmpText.setText(empStr).setColor(this.empFlashMs > 0 ? theme.warn.css : theme.muted.css);
      }

      const magStr = s.magTimer > 0 ? `[MAG ${s.magTimer.toFixed(1)}s]` : "[MAG ···]";
      const magWarnBlink = s.magTimer > 0 && s.magTimer < 1.5 && Math.floor(time / 120) % 2 === 0;
      const magCol = s.magTimer > 0 ? (magWarnBlink ? theme.warn.css : theme.accent.css) : theme.muted.css;
      if (magStr !== this.lastMagStr || this.trayMagText.style.color !== magCol) {
        this.lastMagStr = magStr;
        this.trayMagText.setText(magStr).setColor(magCol);
      }

      const frzStr = s.frzTimer > 0 ? `[FRZ ${s.frzTimer.toFixed(1)}s]` : "[FRZ ···]";
      const frzWarnBlink = s.frzTimer > 0 && s.frzTimer < 1.2 && Math.floor(time / 120) % 2 === 0;
      const frzCol = s.frzTimer > 0 ? (frzWarnBlink ? theme.warn.css : theme.accentAlt.css) : theme.muted.css;
      if (frzStr !== this.lastFrzStr || this.trayFrzText.style.color !== frzCol) {
        this.lastFrzStr = frzStr;
        this.trayFrzText.setText(frzStr).setColor(frzCol);
      }

      // Bottom-right: COMBO ×3 · DAEMONS 05/09
      const caps = Logic.tierCaps(s.tier);
      const statStr = `COMBO ×${s.combo} · DAEMONS ${String(s.enemies.length).padStart(2, "0")}/${String(caps.maxEnemies).padStart(2, "0")}`;
      if (statStr !== this.lastStatStr) {
        this.lastStatStr = statStr;
        const sc = s.combo >= 5 ? theme.ok : s.combo >= 4 ? theme.warn : s.combo >= 2 ? theme.accentAlt : theme.muted;
        this.arenaStatText.setText(statStr).setColor(sc.css);
      }
    }

    syncEntities(time) {
      // 1. Collectibles & Tactical Exploit Chips
      const seenCol = new Set();
      const colFrame = Math.floor(time / 240) % 2 === 0 ? "a" : "b";
      for (const c of this.state.collectibles) {
        seenCol.add(c.id);
        const isChip = c.kind === "emp" || c.kind === "mag" || c.kind === "frz";
        const key = isChip ? `chip:${c.kind}` : `col:${c.kind}:${colFrame}`;
        const w = isChip ? 48 : c.kind === "prism" ? 30 : c.kind === "artifact" ? 28 : 24;
        const h = isChip ? 24 : w;

        let sp = this.collectibleSprites.get(c.id);
        if (!sp) {
          sp = this.add.image(c.x, c.y, key).setDisplaySize(w, h).setDepth(5);
          // Selective focal postFX (never on standard relics)
          if (c.kind === "emp") {
            HA.fx.applySpriteGlow(this, sp, theme.warn.int, theme, 1.9, 8);
            HA.fx.applySpriteShine(this, sp, theme, 0.65);
          } else if (c.kind === "mag") {
            HA.fx.applySpriteGlow(this, sp, theme.accent.int, theme, 1.9, 8);
            HA.fx.applySpriteShine(this, sp, theme, 0.55);
          } else if (c.kind === "frz") {
            HA.fx.applySpriteGlow(this, sp, theme.accentAlt.int, theme, 1.9, 8);
            HA.fx.applySpriteShine(this, sp, theme, 0.5);
          } else if (c.kind === "artifact") {
            HA.fx.applySpriteGlow(this, sp, theme.accentAlt.int, theme, 1.7, 7);
            HA.fx.applySpriteShine(this, sp, theme, 0.55);
          } else if (c.kind === "prism") {
            HA.fx.applySpriteGlow(this, sp, theme.ok.int, theme, 2.0, 8);
            HA.fx.applySpriteShine(this, sp, theme, 0.65);
          }
          this.collectibleSprites.set(c.id, sp);
        } else if (sp.texture.key !== key) {
          sp.setTexture(key);
        }

        const breathe = theme.reducedMotion ? 1 : 1 + 0.05 * Math.sin(time * 0.008 + c.id);
        const bobY = theme.reducedMotion ? 0 : Math.sin(time * 0.006 + c.id * 1.7) * 1.8;
        let alpha = 1;
        if (c.maxLife > 0 && c.maxLife - c.age < 2.0) {
          alpha = Math.floor(time / 95) % 2 === 0 ? 1 : 0.35;
        }
        sp.setPosition(c.x, c.y + bobY).setDisplaySize(w * breathe, h * breathe).setAlpha(alpha);
      }
      for (const [id, sp] of this.collectibleSprites.entries()) {
        if (!seenCol.has(id)) {
          this.destroySpriteSafely(sp);
          this.collectibleSprites.delete(id);
        }
      }

      // 2. Daemons (Telegraph vs Active; zero per-enemy WebGL postFX!)
      const seenEn = new Set();
      const frozen = this.state.frzTimer > 0;
      const swFrame = frozen ? "a" : Math.floor(time / 110) % 2 === 0 ? "a" : "b";
      const skFrame = frozen ? "a" : Math.floor(time / 150) % 2 === 0 ? "a" : "b";
      const bnFrame = frozen ? "a" : Math.floor(time / 180) % 2 === 0 ? "a" : "b";

      for (const e of this.state.enemies) {
        seenEn.add(e.id);
        let sp = this.enemySprites.get(e.id);
        if (e.state === "telegraph") {
          const progress = 1 - Math.max(0, e.telegraphTimer / Math.max(0.01, e.telegraphTotal));
          const scale = theme.reducedMotion ? 1.0 : 1.35 - 0.43 * progress;
          const alpha = theme.reducedMotion ? 0.85 : Math.floor(time / 75) % 2 === 0 ? 1.0 : 0.45;
          if (!sp) {
            sp = this.add.image(e.x, e.y, "fx:warn_gate").setDisplaySize(36, 36).setDepth(5);
            this.enemySprites.set(e.id, sp);
          } else if (sp.texture.key !== "fx:warn_gate") {
            sp.setTexture("fx:warn_gate");
          }
          sp.clearTint().setPosition(e.x, e.y).setAngle(0).setDisplaySize(36 * scale, 36 * scale).setAlpha(alpha);
        } else {
          let key = "enemy:sweeper:a";
          let w = 44;
          let h = 24;
          if (e.kind === "sweeper") {
            key = `enemy:sweeper:${swFrame}`;
            w = 44;
            h = 24;
          } else if (e.kind === "seeker") {
            key = `enemy:seeker:${skFrame}`;
            w = 36;
            h = 36;
          } else if (e.kind === "bouncer") {
            key = e.ricochetFlash > 0 && !frozen ? "enemy:bouncer:b" : `enemy:bouncer:${bnFrame}`;
            w = 34;
            h = 32;
          }
          if (!sp) {
            sp = this.add.image(e.x, e.y, key).setDisplaySize(w, h).setDepth(6);
            this.enemySprites.set(e.id, sp);
          } else if (sp.texture.key !== key) {
            sp.setTexture(key);
          }
          let alpha = frozen ? 0.88 : 1;
          if (e.kind !== "sweeper" && e.maxLife - e.age < 0.45) {
            alpha = Math.max(0.15, (e.maxLife - e.age) / 0.45);
          }
          if (frozen) sp.setTint(this.freezeTintInt);
          else sp.clearTint();
          sp.setPosition(e.x, e.y).setDisplaySize(w, h).setAngle(0).setAlpha(alpha);
        }
      }
      for (const [id, sp] of this.enemySprites.entries()) {
        if (!seenEn.has(id)) {
          this.destroySpriteSafely(sp);
          this.enemySprites.delete(id);
        }
      }

      // 3. Hero sprite, MAG aura ring, Shield ring, & side gutter pips
      const p = this.state.player;
      if (this.state.phase === "title") {
        this.heroSprite.setVisible(true).setTexture("hero:idle").setDisplaySize(32, 32).setPosition(C.CENTER_X, C.CENTER_Y).setAngle(0).setAlpha(0.75);
        this.heroShieldSprite.setVisible(false);
        this.heroMagRing.setVisible(false);
        this.rowPipLeft.setVisible(false);
        this.rowPipRight.setVisible(false);
        return;
      }

      const snapY = Math.max(90, Math.min(490, Math.round((p.y - 90) / 50) * 50 + 90));
      const pipCol = p.blinkTimer > 0 ? theme.accentAlt.css : theme.ok.css;
      this.rowPipLeft.setPosition(23, snapY).setColor(pipCol).setVisible(true);
      this.rowPipRight.setPosition(937, snapY).setColor(pipCol).setVisible(true);

      if (this.state.phase === "respawn") {
        const blink = Math.floor(time / 85) % 2 === 0;
        this.heroSprite
          .setVisible(true)
          .setTexture("hero:hit")
          .setDisplaySize(32, 32)
          .setPosition(p.x, p.y)
          .setAngle(0)
          .setAlpha(blink ? 0.85 : 0.25);
        this.heroShieldSprite.setVisible(false);
        this.heroMagRing.setVisible(false);
        return;
      }
      if (this.state.phase === "game_over") {
        this.heroSprite.setVisible(true).setTexture("hero:hit").setDisplaySize(32, 32).setAngle(0).setAlpha(0.7);
        this.heroShieldSprite.setVisible(false);
        this.heroMagRing.setVisible(false);
        return;
      }

      let heroTex = "hero:idle";
      let heroSize = 32;
      if (p.blinkTimer > 0) {
        heroTex = "hero:blink";
        heroSize = 36;
      } else if (p.invulnTimer > 0) {
        heroTex = "hero:invuln";
      } else if (p.moving) {
        heroTex = Math.floor(this.heroAnimMs / 110) % 2 === 0 ? "hero:move:a" : "hero:move:b";
      }
      if (this.heroSprite.texture.key !== heroTex) {
        this.heroSprite.setTexture(heroTex);
      }
      let heroAlpha = 1;
      if (p.blinkTimer <= 0 && p.invulnTimer > 0 && p.invulnTimer < 0.55 && !theme.reducedMotion) {
        heroAlpha = Math.floor(time / 65) % 2 === 0 ? 1.0 : 0.55;
      }
      this.heroSprite
        .setVisible(true)
        .setDisplaySize(heroSize, heroSize)
        .setPosition(p.x, p.y)
        .setAngle(p.headingDeg)
        .setAlpha(heroAlpha);

      if (p.shield) {
        this.heroShieldSprite
          .setVisible(true)
          .setPosition(p.x, p.y)
          .setAngle(theme.reducedMotion ? 0 : (time * 0.05) % 360)
          .setAlpha(0.92);
      } else {
        this.heroShieldSprite.setVisible(false);
      }

      if (this.state.magTimer > 0) {
        const sc = theme.reducedMotion ? 1 : 1 + 0.06 * Math.sin(time * 0.011);
        const lowBlink = this.state.magTimer < 1.5 && !theme.reducedMotion && Math.floor(time / 90) % 2 === 0;
        this.heroMagRing
          .setVisible(true)
          .setPosition(p.x, p.y)
          .setScale(sc)
          .setAngle(theme.reducedMotion ? 0 : -(time * 0.075) % 360)
          .setAlpha(lowBlink ? 0.25 : theme.isLight ? 0.8 : 0.7);
      } else {
        this.heroMagRing.setVisible(false);
      }
    }

    syncHud() {
      const s = this.state;
      const hearts = s.lives > 0 ? "◉".repeat(s.lives) : "×";
      const livesText = s.player.shield ? `${hearts} [S]` : hearts;

      shell.setHud({
        stage: Logic.modeBadge(s.config, s.phase === "playing" ? s.combo : 1),
        values: {
          score: formatScore(s.score),
          tier: formatTier(s.tier),
          best: formatScore(s.bestScore),
        },
        tones: {
          score: s.combo >= 4 ? "warn" : "ok",
          tier: s.tier >= 5 ? "danger" : "warn",
          best: s.isNewBest ? "ok" : "accent",
        },
        livesText,
        livesLow: s.phase !== "title" && s.lives <= 1 && !s.player.shield,
        muted: audio.isMuted(),
        phase: s.phase,
      });
    }

    syncOverlay(force = false) {
      const s = this.state;
      const cfgKey = `${s.phase}:${this.titleRow}:${s.config.pace}:${s.config.startLives}:${s.config.startTier}:${s.unlockedTier}:${s.tier}:${s.bestScore}`;
      if (!force && cfgKey === this.lastOverlayKey) return;
      this.lastOverlayKey = cfgKey;

      if (s.phase === "playing" || s.phase === "respawn") {
        shell.hideOverlay();
        return;
      }

      if (s.phase === "title") {
        shell.setKeys(TITLE_KEYS);
        const tierCount = Math.min(6, Math.max(1, s.unlockedTier));
        const tierOpts = Array.from({ length: tierCount }, (_, i) => {
          const tNum = Math.max(1, s.unlockedTier - tierCount + 1 + i);
          return {
            label: formatTier(tNum),
            active: s.config.startTier === tNum,
            onClick: () => {
              this.titleRow = 2;
              Logic.setConfig(s, { startTier: tNum });
              savePrefs(s.config);
              audio.uiTick();
              this.syncOverlay(true);
              this.syncHud();
            },
          };
        });

        shell.showOverlay({
          badge: "HAYATO // ARCADE-04 // v2",
          asciiArt: TITLE_ASCII,
          subtitle:
            "DAEMON SWEEP — Weave 4-way, Phase Blink [SPACE] through WORM/FORK/CRON daemons, and trigger [EMP]/[MAG]/[FRZ] exploits.",
          configRows: [
            {
              label: "PACE",
              focused: this.titleRow === 0,
              options: ["classic", "blitz"].map((pId) => ({
                label: Logic.PACES[pId].label,
                active: s.config.pace === pId,
                onClick: () => {
                  this.titleRow = 0;
                  Logic.setConfig(s, {
                    pace: pId,
                    bestScore: HA.storage.getBest(Logic.bestKey({ pace: pId, startLives: s.config.startLives })),
                  });
                  savePrefs(s.config);
                  audio.uiTick();
                  this.syncOverlay(true);
                  this.syncHud();
                },
              })),
            },
            {
              label: "LIVES",
              focused: this.titleRow === 1,
              options: Logic.LIVES_OPTIONS.map((lv) => ({
                label: lv === 1 ? "1 LIFE" : `${lv} LIVES`,
                active: s.config.startLives === lv,
                onClick: () => {
                  this.titleRow = 1;
                  Logic.setConfig(s, {
                    startLives: lv,
                    bestScore: HA.storage.getBest(Logic.bestKey({ pace: s.config.pace, startLives: lv })),
                  });
                  savePrefs(s.config);
                  audio.uiTick();
                  this.syncOverlay(true);
                  this.syncHud();
                },
              })),
            },
            {
              label: "START TIER",
              focused: this.titleRow === 2,
              options: tierOpts,
            },
          ],
          stats: [
            [`BEST (${Logic.modeBadge(s.config)})`, formatScore(s.bestScore), "accent"],
            ["UNLOCKED", `TIER ${formatTier(s.unlockedTier)}`, "ok"],
          ],
          actions: [
            {
              key: "SPACE",
              label: "Start Run",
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
          badge: "DAEMON SWEEP HALTED",
          title: "PAUSED",
          stats: [
            ["SCORE", formatScore(s.score), "ok"],
            ["TIER", `TIER ${formatTier(s.tier)} (${s.tierProgress}/${s.tierGoal})`, "warn"],
            ["CHECKPOINT", formatScore(s.tierStartScore), "accent"],
            ["COLLECTED", `${s.collectedTotal} · ×${s.maxComboReached} MAX`, "accent"],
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
              label: "Restart",
              onClick: () => this.startNewRun(),
            },
            {
              key: "T",
              label: "Setup",
              onClick: () => {
                this.clearEntitySprites();
                Logic.returnToTitle(s);
                this.frzWash.setAlpha(0);
                this.syncEntities(0);
                this.syncBezels(0);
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

      if (s.phase === "game_over") {
        shell.showOverlay({
          badge: s.isNewBest ? "◆ NEW RECORD ◆" : "KERNEL PANIC // SIGNAL LOST",
          title: `TIER ${formatTier(s.tier)} TERMINATED`,
          subtitle: `Continue restores Tier ${formatTier(s.tier)} at checkpoint score ${formatScore(s.tierStartScore)} (lives reset, arena cleared).`,
          stats: [
            ["FINAL SCORE", formatScore(s.score), s.isNewBest ? "ok" : "warn"],
            ["BEST SCORE", formatScore(s.bestScore), s.isNewBest ? "ok" : "accent"],
            ["TIER REACHED", `TIER ${formatTier(s.tier)}`, "warn"],
            ["RELICS / COMBO", `${s.collectedTotal} · ×${s.maxComboReached}`, "accent"],
            ["GRAZES / EXPLOITS", `${s.grazeCount} · ${s.dropsCollected}`, ""],
          ],
          actions: [
            {
              key: "SPACE",
              label: `Continue Tier ${formatTier(s.tier)}`,
              primary: true,
              onClick: () => this.continueCurrentTier(),
            },
            {
              key: "N",
              label: "New Run (Tier 01)",
              onClick: () => this.startNewRun(1),
            },
            {
              key: "T",
              label: "Setup",
              onClick: () => {
                this.clearEntitySprites();
                Logic.returnToTitle(s);
                this.frzWash.setAlpha(0);
                this.syncEntities(0);
                this.syncBezels(0);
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
        this.dangerVignette.setAlpha(0);
        this.frzWash.setAlpha(0);
        return;
      }

      if (this.newRunRequested) {
        this.newRunRequested = false;
        this.startNewRun(1);
        return;
      }

      if (j.escape) {
        if (phase === "paused" || phase === "game_over") {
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
        if (phase === "playing" || phase === "respawn") {
          Logic.pauseGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
          audio.uiTick();
          return;
        }
      }

      if (j.setup && (phase === "paused" || phase === "game_over")) {
        this.clearEntitySprites();
        Logic.returnToTitle(this.state);
        this.frzWash.setAlpha(0);
        this.syncEntities(time);
        this.syncBezels(time);
        this.syncOverlay(true);
        this.syncHud();
        audio.uiTick();
        return;
      }

      if (j.restart) {
        this.startNewRun(phase === "game_over" ? 1 : null);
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
        if (phase === "game_over") {
          this.continueCurrentTier();
          return;
        }
      }

      // Tick floating callouts, trails, blink ghosts, and EMP homing shards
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

      for (const t of this.trailPool) {
        if (!t.active) continue;
        t.life += delta;
        if (t.life >= t.maxLife) {
          t.active = false;
          t.sp.setAlpha(0);
        } else {
          t.sp.setAlpha(t.startAlpha * (1 - t.life / t.maxLife));
        }
      }

      for (const g of this.ghostPool) {
        if (!g.active) continue;
        g.life += delta;
        if (g.life >= g.maxLife) {
          g.active = false;
          g.sp.setAlpha(0);
        } else {
          const u = g.life / g.maxLife;
          g.sp.setAlpha(g.startAlpha * (1 - u)).setScale(1 - 0.22 * u);
        }
      }

      for (const sh of this.shardPool) {
        if (!sh.active) continue;
        sh.life += delta;
        if (sh.life >= sh.maxLife) {
          sh.active = false;
          sh.sp.setAlpha(0);
        } else {
          const u = sh.life / sh.maxLife;
          const ease = u * u;
          const px = sh.sx + (this.state.player.x - sh.sx) * ease;
          const py = sh.sy + (this.state.player.y - sh.sy) * ease;
          sh.sp.setPosition(px, py).setAlpha(1 - u * 0.45).setScale(1 - 0.35 * u);
        }
      }

      if (this.empFlashMs > 0) this.empFlashMs = Math.max(0, this.empFlashMs - delta);

      if (this.hitStopMs > 0) {
        this.hitStopMs = Math.max(0, this.hitStopMs - delta);
        return;
      }

      if (phase === "playing" || phase === "respawn") {
        const events = Logic.step(
          this.state,
          { axisX: snap.axisX, axisY: snap.axisY, blink: j.action },
          delta / 1000
        );
        if (events.length > 0) {
          this.handleEvents(events, time);
          this.syncOverlay();
        }
        if (this.state.player.moving) {
          this.heroAnimMs += delta;
        }

        // Phase Blink ghost afterimage spawning
        if (this.state.player.blinkTimer > 0 && this.state.phase === "playing") {
          this.ghostTickMs -= delta;
          if (this.ghostTickMs <= 0) {
            this.ghostTickMs = 28;
            this.spawnGhost(this.state.player.x, this.state.player.y, this.state.player.headingDeg);
          }
        } else {
          this.ghostTickMs = 0;
        }

        // Pooled motion wake dots
        this.trailTickMs += delta;
        if (this.trailTickMs >= 55 && this.state.phase === "playing") {
          this.trailTickMs = 0;
          if (this.state.player.moving) {
            const pKey = this.state.player.blinkTimer > 0 ? "fx:trail:blink" : "fx:trail:ok";
            this.spawnTrail(this.state.player.x, this.state.player.y, pKey, 0.36, 155);
          }
          for (const e of this.state.enemies) {
            if (e.state !== "active") continue;
            if (e.kind === "sweeper" || e.kind === "seeker") {
              this.spawnTrail(e.x, e.y, "fx:trail:danger", 0.28, 130);
            } else if (e.kind === "bouncer") {
              this.spawnTrail(e.x, e.y, "fx:trail:warn", 0.26, 140);
            }
          }
        }

        // FRZ SIGSTOP arena wash alpha
        if (this.state.frzTimer > 0) {
          const lowPulse = this.state.frzTimer < 1.2 && !theme.reducedMotion && Math.floor(time / 90) % 2 === 0;
          const alpha = lowPulse ? 0.28 : theme.reducedMotion ? 0.82 : 0.76 + 0.16 * Math.sin(time * 0.006);
          this.frzWash.setAlpha(alpha);
        } else {
          this.frzWash.setAlpha(0);
        }

        this.syncEntities(time);
        this.syncBezels(time);
        this.syncHud();
      }

      // Last-life danger vignette pulse
      const lastLife =
        (this.state.phase === "playing" || this.state.phase === "respawn") &&
        this.state.lives === 1 &&
        !this.state.player.shield;
      if (lastLife) {
        const alpha = theme.reducedMotion ? 0.42 : 0.43 + 0.19 * Math.sin(time * 0.0138);
        this.dangerVignette.setAlpha(alpha);
      } else {
        this.dangerVignette.setAlpha(0);
      }
    }
  }

  HA.fontsReady(350).then(() => {
    const config = HA.createPhaserConfig({
      width: C.WIDTH,
      height: C.HEIGHT,
      parent: "ha-canvas-mount",
      scene: AsterixScene,
      theme,
    });
    new Phaser.Game(config);
  });
})();
