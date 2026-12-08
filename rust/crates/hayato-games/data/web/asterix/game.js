/* Asterix — Phaser 3.90 Cyberdeck ASCII Arena Renderer & Scene Controller
 *
 * Uses HayatoArcade (`_shared/hayato-arcade.js`) + AsterixLogic (`logic.js`).
 * Pre-bakes all DPR-aware Cyberdeck ASCII arena chrome, Winged Scout hero,
 * 3 joyful collectible silhouettes, 3 angular hostile archetypes, spawn
 * telegraphs, shockwave nova ring, last-life vignette, and spark bank at boot
 * for locked 60 FPS across all 17 dark & light Hayato themes.
 */
(() => {
  "use strict";

  const HA = window.HayatoArcade;
  const Logic = window.AsterixLogic;
  const C = Logic.CONST;

  const PREFS_KEY = "hayato.arcade.asterix.prefs";

  const TITLE_ASCII = [
    "╔══╗ ╔═══ ══╦══ ╔═══ ╔══╗ ═╦═ ═╗╔═",
    "╠══╣ ╚══╗   ║   ╠══  ╠═╦╝  ║   ╠╣ ",
    "╩  ╩ ═══╝   ╩   ╚═══ ╩ ╚═ ═╩═ ═╝╚═",
  ].join("\n");

  function loadPrefs() {
    try {
      const raw = JSON.parse(localStorage.getItem(PREFS_KEY) || "{}");
      return {
        pace: Logic.PACES[raw.pace] ? raw.pace : "classic",
        startLives: Logic.LIVES_OPTIONS.includes(raw.startLives) ? raw.startLives : 3,
      };
    } catch (_) {
      return { pace: "classic", startLives: 3 };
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

  const theme = HA.resolveTheme();
  const audio = HA.createAudio();
  const input = HA.createInput(audio);

  // Local Asterix Web Audio SFX (reusing shared audio.tone compressor/mute)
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
      } else {
        audio.tone({ wave: "triangle", freq: 440 * mult, freqEnd: 587.33 * mult, duration: 0.065, gain: 0.56 });
      }
    },
    graze() {
      audio.tone({ wave: "sine", freq: 860, freqEnd: 1120, duration: 0.032, gain: 0.24 });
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
    { key: "WASD/↑↓←→", label: "Move" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
    { key: "M", label: "Sound", optional: true },
  ];

  const initPrefs = loadPrefs();
  const initBest = HA.storage.getBest(Logic.bestKey(initPrefs));

  const shell = HA.createShell({
    title: "ASTERIX",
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
    const { bakeCanvasTexture, drawRoundedRect, stampGlyphRow, bakeSparkBank } = HA.ascii;
    const strokeW = theme.isLight ? 2.1 : 1.8;

    // 1. Static Cyberdeck Arena Backdrop (`bg:arena`, 960x580)
    bakeCanvasTexture(scene, "bg:arena", C.WIDTH, C.HEIGHT, (ctx) => {
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(0, 0, C.WIDTH, C.HEIGHT);

      // Outer chassis rim band
      ctx.fillStyle = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.34 : 0.44).css;
      drawRoundedRect(ctx, 10, 8, C.WIDTH - 20, C.HEIGHT - 16, 6);
      ctx.fill();

      // Carve playable arena interior
      const aw = C.ARENA_RIGHT - C.ARENA_LEFT;
      const ah = C.ARENA_BOTTOM - C.ARENA_TOP;
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(C.ARENA_LEFT, C.ARENA_TOP, aw, ah);

      // Dot-matrix floor grid
      ctx.fillStyle = theme.gridDot.css;
      for (let y = 50; y <= 530; y += 40) {
        for (let x = 60; x <= 900; x += 40) {
          ctx.fillRect(x - 1, y - 1, 2, 2);
        }
      }

      // Subtle horizontal patrol sightlines matching Sweeper rails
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

      // Quadrant micro-crosses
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

      // Sanctuary safe-zone ticks & watermark at center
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
      ctx.globalAlpha = 0.18;
      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.fillText("[ SECTOR-04 ]", C.CENTER_X, C.CENTER_Y - 12);
      ctx.globalAlpha = 0.14;
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillText("ASTERIX", C.CENTER_X, C.CENTER_Y + 12);
      ctx.globalAlpha = 1;

      // Double-bezel walls
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      drawRoundedRect(ctx, 10, 8, C.WIDTH - 20, C.HEIGHT - 16, 6);
      ctx.stroke();

      ctx.lineWidth = 1.8;
      ctx.strokeRect(C.ARENA_LEFT, C.ARENA_TOP, aw, ah);

      ctx.globalAlpha = 0.38;
      ctx.lineWidth = 0.8;
      ctx.strokeRect(C.ARENA_LEFT + 4, C.ARENA_TOP + 4, aw - 8, ah - 8);
      ctx.globalAlpha = 1;

      // Corner L-brackets
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 2.2;
      ctx.beginPath();
      // Top-left
      ctx.moveTo(C.ARENA_LEFT, C.ARENA_TOP + 16);
      ctx.lineTo(C.ARENA_LEFT, C.ARENA_TOP);
      ctx.lineTo(C.ARENA_LEFT + 16, C.ARENA_TOP);
      // Top-right
      ctx.moveTo(C.ARENA_RIGHT - 16, C.ARENA_TOP);
      ctx.lineTo(C.ARENA_RIGHT, C.ARENA_TOP);
      ctx.lineTo(C.ARENA_RIGHT, C.ARENA_TOP + 16);
      // Bottom-left
      ctx.moveTo(C.ARENA_LEFT, C.ARENA_BOTTOM - 16);
      ctx.lineTo(C.ARENA_LEFT, C.ARENA_BOTTOM);
      ctx.lineTo(C.ARENA_LEFT + 16, C.ARENA_BOTTOM);
      // Bottom-right
      ctx.moveTo(C.ARENA_RIGHT - 16, C.ARENA_BOTTOM);
      ctx.lineTo(C.ARENA_RIGHT, C.ARENA_BOTTOM);
      ctx.lineTo(C.ARENA_RIGHT, C.ARENA_BOTTOM - 16);
      ctx.stroke();

      // Corner rivets
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("◆", 19, 16);
      ctx.fillText("◆", 941, 16);
      ctx.fillText("◆", 19, 564);
      ctx.fillText("◆", 941, 564);

      // Edge spawn-gate chevrons (Sweeper left/right & Bouncer/Seeker top/bottom)
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      for (const ry of Logic.RAIL_YS) {
        ctx.fillStyle = theme.danger.css;
        ctx.globalAlpha = 0.62;
        ctx.fillText("►", 19, ry);
        ctx.fillText("◄", 941, ry);
        ctx.strokeStyle = theme.danger.css;
        ctx.globalAlpha = 0.38;
        ctx.lineWidth = 1.2;
        ctx.beginPath();
        ctx.moveTo(C.ARENA_LEFT, ry);
        ctx.lineTo(C.ARENA_LEFT + 6, ry);
        ctx.moveTo(C.ARENA_RIGHT - 6, ry);
        ctx.lineTo(C.ARENA_RIGHT, ry);
        ctx.stroke();
      }
      for (const gx of Logic.GATE_XS) {
        ctx.fillStyle = theme.warn.css;
        ctx.globalAlpha = 0.56;
        ctx.fillText("▼", gx, 16);
        ctx.fillText("▲", gx, 564);
        ctx.strokeStyle = theme.warn.css;
        ctx.globalAlpha = 0.34;
        ctx.lineWidth = 1.2;
        ctx.beginPath();
        ctx.moveTo(gx, C.ARENA_TOP);
        ctx.lineTo(gx, C.ARENA_TOP + 5);
        ctx.moveTo(gx, C.ARENA_BOTTOM - 5);
        ctx.lineTo(gx, C.ARENA_BOTTOM);
        ctx.stroke();
      }
      ctx.globalAlpha = 1;
    });

    // 2. Hero Winged Scout Sprites (32x32, facing North, rotated cleanly in-scene)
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

    // Shield halo ring overlay (38x38, shown around hero when Aegis Shield is active)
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

    // 3. Collectibles — Rounded, Open, Joyful Silhouettes
    // Standard Relic (`col:relic:a/b`, 24x24, gold)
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

    // Bonus Artifact (`col:artifact:a/b`, 28x28, cyan)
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

    // Overcharge Prism (`col:prism:a/b`, 30x30, emerald)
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

    // 4. Spawn Telegraph & 3 Sharp, Angular Enemy Archetypes
    bakeCanvasTexture(scene, "fx:warn_gate", 32, 32, (ctx) => {
      ctx.fillStyle = theme.fill(theme.danger).css;
      ctx.globalAlpha = 0.34;
      drawRoundedRect(ctx, 2, 2, 28, 28, 2);
      ctx.fill();
      ctx.globalAlpha = 0.9;
      ctx.fillStyle = theme.isLight ? theme.surface.css : theme.bg.css;
      drawRoundedRect(ctx, 5, 10, 22, 12, 2);
      ctx.fill();
      ctx.globalAlpha = 1;

      ctx.font = `800 11px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.danger.css;
      ctx.fillText("┌", 5, 6);
      ctx.fillText("┐", 27, 6);
      ctx.fillText("└", 5, 26.5);
      ctx.fillText("┘", 27, 26.5);
      ctx.fillStyle = theme.isLight ? theme.danger.css : theme.warn.css;
      ctx.fillText("[!]", 16, 16.5);
    });

    // Sweeper (`enemy:sweeper:a/b`, 30x24)
    for (const frame of ["a", "b"]) {
      bakeCanvasTexture(scene, `enemy:sweeper:${frame}`, 30, 24, (ctx) => {
        ctx.beginPath();
        ctx.moveTo(1, 12);
        ctx.lineTo(6, 3);
        ctx.lineTo(24, 3);
        ctx.lineTo(29, 12);
        ctx.lineTo(24, 21);
        ctx.lineTo(6, 21);
        ctx.closePath();
        ctx.fillStyle = theme.fill(theme.danger).css;
        ctx.fill();
        ctx.strokeStyle = theme.danger.css;
        ctx.lineWidth = strokeW;
        ctx.stroke();

        ctx.font = `800 11px ${HA.FONT_STACK}`;
        if (frame === "a") {
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("◄", 4.5, 12.5);
          ctx.fillText("█", 10, 12.5);
          ctx.fillText("█", 20, 12.5);
          ctx.fillText("►", 25.5, 12.5);
          ctx.fillStyle = theme.warn.css;
          ctx.fillText("▓", 15, 12.5);
          ctx.font = `800 7px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("▀", 15, 4.5);
          ctx.fillText("▄", 15, 19.5);
        } else {
          ctx.fillStyle = theme.warn.css;
          ctx.fillText("◀", 4.5, 12.5);
          ctx.fillText("▶", 25.5, 12.5);
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("▓", 10, 12.5);
          ctx.fillText("▓", 20, 12.5);
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("█", 15, 12.5);
          ctx.font = `800 7px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("▀", 11, 4.5);
          ctx.fillText("▀", 19, 4.5);
          ctx.fillText("▄", 11, 19.5);
          ctx.fillText("▄", 19, 19.5);
        }
      });
    }

    // Seeker (`enemy:seeker:a/b`, 26x26)
    for (const frame of ["a", "b"]) {
      bakeCanvasTexture(scene, `enemy:seeker:${frame}`, 26, 26, (ctx) => {
        ctx.beginPath();
        ctx.moveTo(13, 2);
        ctx.lineTo(24, 13);
        ctx.lineTo(13, 24);
        ctx.lineTo(2, 13);
        ctx.closePath();
        ctx.fillStyle = theme.fill(theme.danger).css;
        ctx.fill();
        ctx.strokeStyle = theme.danger.css;
        ctx.lineWidth = strokeW;
        ctx.stroke();

        if (frame === "b") {
          ctx.beginPath();
          ctx.moveTo(13, 6);
          ctx.lineTo(20, 13);
          ctx.lineTo(13, 20);
          ctx.lineTo(6, 13);
          ctx.closePath();
          ctx.strokeStyle = theme.warn.css;
          ctx.lineWidth = 1;
          ctx.stroke();
        }

        ctx.font = `800 9px ${HA.FONT_STACK}`;
        ctx.fillStyle = (frame === "a" ? theme.danger : theme.warn).css;
        ctx.fillText("▲", 13, 5.5);
        ctx.fillText("▼", 13, 21);
        ctx.fillText(frame === "a" ? "◄" : "◀", 5.5, 13.5);
        ctx.fillText(frame === "a" ? "►" : "▶", 20.5, 13.5);

        if (frame === "a") {
          if (theme.glowBlur > 0) {
            ctx.shadowColor = theme.danger.css;
            ctx.shadowBlur = theme.glowBlur;
          }
          ctx.font = `800 12px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.warn.css;
          ctx.fillText("×", 13, 13.5);
          ctx.shadowBlur = 0;
        } else {
          ctx.font = `800 9px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("■", 13, 13.5);
          ctx.font = `800 11px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("×", 13, 13.5);
        }
      });
    }

    // Bouncer (`enemy:bouncer:a/b`, 28x28)
    for (const frame of ["a", "b"]) {
      bakeCanvasTexture(scene, `enemy:bouncer:${frame}`, 28, 28, (ctx) => {
        ctx.fillStyle = theme.fill(frame === "a" ? theme.warn : theme.danger).css;
        ctx.fillRect(4, 4, 20, 20);
        ctx.strokeStyle = (frame === "a" ? theme.warn : theme.danger).css;
        ctx.lineWidth = 2;
        ctx.strokeRect(4, 4, 20, 20);
        if (frame === "a") {
          ctx.strokeStyle = theme.danger.css;
          ctx.lineWidth = 1;
          ctx.strokeRect(7, 7, 14, 14);
        }
        stampGlyphRow(ctx, "┏━┓", 2.75, 7, 7.5, 10, theme.warn.css, 800, null, 0);
        stampGlyphRow(ctx, "┗━┛", 2.75, 22, 7.5, 10, theme.warn.css, 800, null, 0);
        ctx.font = `800 10px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.warn.css;
        ctx.fillText("┃", 6.5, 14.5);
        ctx.fillText("┃", 21.5, 14.5);
        ctx.font = `800 12px ${HA.FONT_STACK}`;
        ctx.fillStyle = (frame === "a" ? theme.danger : theme.ink).css;
        ctx.fillText(frame === "a" ? "×" : "#", 14, 14.5);

        const stud = frame === "a" ? "▪" : "×";
        ctx.font = `800 7px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.danger.css;
        ctx.fillText(stud, 2.5, 2.5);
        ctx.fillText(stud, 25.5, 2.5);
        ctx.fillText(stud, 2.5, 25.5);
        ctx.fillText(stud, 25.5, 25.5);
      });
    }

    // 5. Extra FX Textures (`fx:nova_ring`, `fx:danger_vignette`, `fx:trail_dot`)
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

    bakeCanvasTexture(scene, "fx:danger_vignette", C.WIDTH, C.HEIGHT, (ctx) => {
      const aw = C.ARENA_RIGHT - C.ARENA_LEFT;
      const ah = C.ARENA_BOTTOM - C.ARENA_TOP;
      if (!theme.isLight) {
        const gTop = ctx.createLinearGradient(0, C.ARENA_TOP, 0, C.ARENA_TOP + 16);
        gTop.addColorStop(0, "rgba(247, 118, 142, 0.22)");
        gTop.addColorStop(1, "rgba(247, 118, 142, 0)");
        ctx.fillStyle = gTop;
        ctx.fillRect(C.ARENA_LEFT, C.ARENA_TOP, aw, 16);

        const gBot = ctx.createLinearGradient(0, C.ARENA_BOTTOM, 0, C.ARENA_BOTTOM - 16);
        gBot.addColorStop(0, "rgba(247, 118, 142, 0.22)");
        gBot.addColorStop(1, "rgba(247, 118, 142, 0)");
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
      drawRoundedRect(ctx, 416, 6, 128, 17, 3);
      ctx.fill();
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 1;
      drawRoundedRect(ctx, 416, 6, 128, 17, 3);
      ctx.stroke();

      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.danger.css;
      ctx.fillText("[ ! LAST LIFE ! ]", C.CENTER_X, 15);
    });

    bakeCanvasTexture(scene, "fx:trail_dot", 12, 12, (ctx) => {
      ctx.font = `800 8px ${HA.FONT_STACK}`;
      ctx.fillStyle = "#ffffff";
      ctx.fillText("▪", 6, 6.5);
    });

    bakeSparkBank(scene);
  }

  class AsterixScene extends Phaser.Scene {
    constructor() {
      super("AsterixScene");
      const prefs = loadPrefs();
      this.state = Logic.createInitialState({
        pace: prefs.pace,
        startLives: prefs.startLives,
        bestScore: HA.storage.getBest(Logic.bestKey(prefs)),
        seed: (Date.now() ^ 0x41535458) >>> 0,
      });

      this.titleRow = 0; // 0 = PACE, 1 = LIVES
      this.lastOverlayKey = "";
      this.hitStopMs = 0;
      this.heroAnimMs = 0;
      this.trailTickMs = 0;
      this.collectibleSprites = new Map();
      this.enemySprites = new Map();
      this.popupPool = [];
      this.trailPool = [];
      this.trailCursor = 0;
      this.lastTierBarText = "";
    }

    create() {
      activeScene = this;
      bakeAllTextures(this);

      // Static arena backdrop (1 quad)
      this.add.image(C.CENTER_X, C.CENTER_Y, "bg:arena").setDisplaySize(C.WIDTH, C.HEIGHT).setDepth(0);

      // In-canvas peripheral Tier Progress bar
      this.tierBarText = this.add
        .text(C.CENTER_X, 37, "", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.muted.css,
        })
        .setOrigin(0.5)
        .setDepth(2)
        .setAlpha(0.78);

      // Pooled motion trail dots (24 sprites)
      for (let i = 0; i < 24; i += 1) {
        const sp = this.add.image(-100, -100, "fx:trail_dot").setDisplaySize(12, 12).setAlpha(0).setDepth(3);
        this.trailPool.push({ sp, active: false, life: 0, maxLife: 160, startAlpha: 0.35 });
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

      // Shockwave nova ring (respawn / prism / tier-up)
      this.novaRing = this.add
        .image(C.CENTER_X, C.CENTER_Y, "fx:nova_ring")
        .setDisplaySize(96, 96)
        .setAlpha(0)
        .setDepth(9);

      // Last-life danger border vignette
      this.dangerVignette = this.add
        .image(C.CENTER_X, C.CENTER_Y, "fx:danger_vignette")
        .setDisplaySize(C.WIDTH, C.HEIGHT)
        .setAlpha(0)
        .setDepth(11);

      // Pooled floating ASCII callouts (12 Text objects)
      for (let i = 0; i < 12; i += 1) {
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

      // Shared Phaser 3.90 spark emitter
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
      this.syncTierBar();
      this.syncOverlay(true);
      this.syncHud();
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

    spawnNova(x, y, tintInt = null) {
      this.tweens.killTweensOf(this.novaRing);
      if (tintInt !== null) this.novaRing.setTint(tintInt);
      else this.novaRing.clearTint();
      const s0 = theme.reducedMotion ? 0.5 : 0.25;
      const s1 = theme.reducedMotion ? 1.4 : 2.5;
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

    spawnTrail(x, y, tintInt, startAlpha = 0.36, maxLife = 155) {
      if (theme.reducedMotion) return;
      const slot = this.trailPool[this.trailCursor];
      this.trailCursor = (this.trailCursor + 1) % this.trailPool.length;
      slot.active = true;
      slot.life = 0;
      slot.maxLife = maxLife;
      slot.startAlpha = startAlpha;
      slot.sp.setPosition(x, y).setTint(tintInt).setAlpha(startAlpha);
    }

    clearEntitySprites() {
      for (const sp of this.collectibleSprites.values()) sp.destroy();
      this.collectibleSprites.clear();
      for (const sp of this.enemySprites.values()) sp.destroy();
      this.enemySprites.clear();
      for (const t of this.trailPool) {
        t.active = false;
        t.sp.setAlpha(0);
      }
    }

    startNewRun() {
      savePrefs(this.state.config);
      this.state.bestScore = HA.storage.getBest(Logic.bestKey(this.state.config));
      this.clearEntitySprites();
      Logic.startRun(this.state);
      this.heroSprite.setVisible(true).setAlpha(1).setAngle(0);
      shell.setKeys(PLAY_KEYS);
      this.syncEntities(0);
      this.syncTierBar();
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

          case "pickup": {
            sfx.pickup(ev.kind, ev.combo, ev.overcharge);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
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
              const label = ev.overcharge ? `+${ev.points} OVERCHARGE!` : `+${ev.points} SHIELD!`;
              this.spawnCallout(ev.x, ev.y - 10, label, theme.ok.css, "14px", 760);
            } else if (ev.kind === "artifact") {
              this.emitSparks(ev.x, ev.y, {
                colorInt: theme.accentAlt.int,
                count: 12,
                speedMin: 75,
                speedMax: 185,
                keys: ["fx:star", "fx:plus", "fx:chunk", "fx:dot"],
              });
              this.spawnCallout(ev.x, ev.y - 10, `+${ev.points}${comboTag}`, theme.accentAlt.css, "14px", 680);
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
            sfx.graze();
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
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
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            this.spawnNova(C.CENTER_X, C.CENTER_Y, theme.warn.int);
            this.emitSparks(C.CENTER_X, C.CENTER_Y, {
              colorInt: theme.ok.int,
              count: 18,
              speedMin: 90,
              speedMax: 240,
              keys: ["fx:star", "fx:plus", "fx:dot", "fx:chunk"],
            });
            this.spawnCallout(
              C.CENTER_X,
              C.CENTER_Y - 46,
              `◆ TIER ${formatTier(ev.tier)}  +${ev.bonus} ◆`,
              theme.ok.css,
              "16px",
              920
            );
            break;

          case "shield_break":
            sfx.shieldBreak();
            if (!theme.reducedMotion) {
              this.hitStopMs = 45;
              this.cameras.main.shake(110, 0.004);
            }
            this.spawnNova(ev.x, ev.y, theme.accentAlt.int);
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.accentAlt.int,
              count: 14,
              speedMin: 90,
              speedMax: 230,
              keys: ["fx:star", "fx:plus", "fx:chunk"],
            });
            this.spawnCallout(ev.x, ev.y - 16, "SHIELD ABSORB!", theme.accentAlt.css, "14px", 720);
            break;

          case "hit":
            if (ev.fatal) audio.gameOver();
            else audio.lifeLost();
            if (!theme.reducedMotion) {
              this.hitStopMs = 65;
              this.cameras.main.shake(150, 0.006);
            }
            this.heroSprite.setTexture("hero:hit").setAngle(0);
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.danger.int,
              count: 16,
              speedMin: 85,
              speedMax: 240,
              keys: ["fx:cross", "fx:slash", "fx:bslash", "fx:chunk"],
            });
            this.spawnCallout(ev.x, ev.y - 14, ev.fatal ? "SIGNAL LOST" : "IMPACT!", theme.danger.css, "15px", 760);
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

    syncTierBar() {
      if (this.state.phase === "title") {
        if (this.lastTierBarText !== "") {
          this.tierBarText.setText("");
          this.lastTierBarText = "";
        }
        return;
      }
      const goal = Math.max(1, this.state.tierGoal);
      const prog = Math.min(goal, this.state.tierProgress);
      const slots = 8;
      const filled = Math.round((prog / goal) * slots);
      const bar = "▓".repeat(filled) + "░".repeat(slots - filled);
      const text = `TIER ${formatTier(this.state.tier)}  ${bar}  ${prog}/${goal}`;
      if (text !== this.lastTierBarText) {
        this.tierBarText.setText(text);
        this.lastTierBarText = text;
      }
    }

    syncEntities(time) {
      // 1. Collectibles
      const seenCol = new Set();
      const colFrame = Math.floor(time / 240) % 2 === 0 ? "a" : "b";
      for (const c of this.state.collectibles) {
        seenCol.add(c.id);
        const key = `col:${c.kind}:${colFrame}`;
        const size = c.kind === "prism" ? 30 : c.kind === "artifact" ? 28 : 24;
        let sp = this.collectibleSprites.get(c.id);
        if (!sp) {
          sp = this.add.image(c.x, c.y, key).setDisplaySize(size, size).setDepth(5);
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
        sp.setPosition(c.x, c.y + bobY).setDisplaySize(size * breathe, size * breathe).setAlpha(alpha);
      }
      for (const [id, sp] of this.collectibleSprites.entries()) {
        if (!seenCol.has(id)) {
          sp.destroy();
          this.collectibleSprites.delete(id);
        }
      }

      // 2. Enemies (Telegraph vs Active)
      const seenEn = new Set();
      const swFrame = Math.floor(time / 110) % 2 === 0 ? "a" : "b";
      const skFrame = Math.floor(time / 150) % 2 === 0 ? "a" : "b";
      const bnFrame = Math.floor(time / 180) % 2 === 0 ? "a" : "b";

      for (const e of this.state.enemies) {
        seenEn.add(e.id);
        let sp = this.enemySprites.get(e.id);
        if (e.state === "telegraph") {
          const progress = 1 - Math.max(0, e.telegraphTimer / Math.max(0.01, e.telegraphTotal));
          const scale = theme.reducedMotion ? 1.0 : 1.35 - 0.43 * progress;
          const alpha = theme.reducedMotion ? 0.85 : Math.floor(time / 75) % 2 === 0 ? 1.0 : 0.45;
          if (!sp) {
            sp = this.add.image(e.x, e.y, "fx:warn_gate").setDisplaySize(32, 32).setDepth(5);
            this.enemySprites.set(e.id, sp);
          } else if (sp.texture.key !== "fx:warn_gate") {
            sp.setTexture("fx:warn_gate");
          }
          sp.setPosition(e.x, e.y).setAngle(0).setDisplaySize(32 * scale, 32 * scale).setAlpha(alpha);
        } else {
          let key = "enemy:sweeper:a";
          let w = 30;
          let h = 24;
          let angle = 0;
          if (e.kind === "sweeper") {
            key = `enemy:sweeper:${swFrame}`;
            w = 30;
            h = 24;
          } else if (e.kind === "seeker") {
            key = `enemy:seeker:${skFrame}`;
            w = 26;
            h = 26;
            angle = (e.angle * 180) / Math.PI + 90;
          } else if (e.kind === "bouncer") {
            key = e.ricochetFlash > 0 ? "enemy:bouncer:b" : `enemy:bouncer:${bnFrame}`;
            w = 28;
            h = 28;
          }
          if (!sp) {
            sp = this.add.image(e.x, e.y, key).setDisplaySize(w, h).setDepth(6);
            this.enemySprites.set(e.id, sp);
          } else if (sp.texture.key !== key) {
            sp.setTexture(key);
          }
          let alpha = 1;
          if (e.kind !== "sweeper" && e.maxLife - e.age < 0.45) {
            alpha = Math.max(0.15, (e.maxLife - e.age) / 0.45);
          }
          sp.setPosition(e.x, e.y).setDisplaySize(w, h).setAngle(angle).setAlpha(alpha);
        }
      }
      for (const [id, sp] of this.enemySprites.entries()) {
        if (!seenEn.has(id)) {
          sp.destroy();
          this.enemySprites.delete(id);
        }
      }

      // 3. Hero sprite
      const p = this.state.player;
      if (this.state.phase === "title") {
        this.heroSprite.setVisible(true).setTexture("hero:idle").setPosition(C.CENTER_X, C.CENTER_Y).setAngle(0).setAlpha(0.75);
        this.heroShieldSprite.setVisible(false);
        return;
      }
      if (this.state.phase === "respawn") {
        const blink = Math.floor(time / 85) % 2 === 0;
        this.heroSprite
          .setVisible(true)
          .setTexture("hero:hit")
          .setPosition(p.x, p.y)
          .setAngle(0)
          .setAlpha(blink ? 0.85 : 0.25);
        this.heroShieldSprite.setVisible(false);
        return;
      }
      if (this.state.phase === "game_over") {
        this.heroSprite.setVisible(true).setTexture("hero:hit").setAngle(0).setAlpha(0.7);
        this.heroShieldSprite.setVisible(false);
        return;
      }

      let heroTex = "hero:idle";
      if (p.invulnTimer > 0) {
        heroTex = "hero:invuln";
      } else if (p.moving) {
        heroTex = Math.floor(this.heroAnimMs / 110) % 2 === 0 ? "hero:move:a" : "hero:move:b";
      }
      if (this.heroSprite.texture.key !== heroTex) {
        this.heroSprite.setTexture(heroTex);
      }
      let heroAlpha = 1;
      if (p.invulnTimer > 0 && p.invulnTimer < 0.55 && !theme.reducedMotion) {
        heroAlpha = Math.floor(time / 65) % 2 === 0 ? 1.0 : 0.55;
      }
      this.heroSprite
        .setVisible(true)
        .setDisplaySize(32, 32)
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
    }

    syncHud() {
      const s = this.state;
      const hearts = s.lives > 0 ? "♥".repeat(s.lives) : "×";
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
      const cfgKey = `${s.phase}:${this.titleRow}:${s.config.pace}:${s.config.startLives}:${s.bestScore}`;
      if (!force && cfgKey === this.lastOverlayKey) return;
      this.lastOverlayKey = cfgKey;

      if (s.phase === "playing" || s.phase === "respawn") {
        shell.hideOverlay();
        return;
      }

      if (s.phase === "title") {
        shell.setKeys(TITLE_KEYS);
        shell.showOverlay({
          badge: "HAYATO // ARCADE-04",
          asciiArt: TITLE_ASCII,
          subtitle: "Weave in 4 directions to collect relics, build ×5 combos, and dodge telegraphed arena hazards.",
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
          badge: "ARENA HALTED",
          title: "PAUSED",
          stats: [
            ["SCORE", formatScore(s.score), "ok"],
            ["TIER", `TIER ${formatTier(s.tier)} (${s.tierProgress}/${s.tierGoal})`, "warn"],
            ["COLLECTED", `${s.collectedTotal} RELICS`, "accent"],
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
                this.syncEntities(0);
                this.syncTierBar();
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
          badge: s.isNewBest ? "★ NEW RECORD" : "SIGNAL LOST",
          title: "GAME OVER",
          stats: [
            ["FINAL SCORE", formatScore(s.score), s.isNewBest ? "ok" : "warn"],
            ["BEST SCORE", formatScore(s.bestScore), s.isNewBest ? "ok" : "accent"],
            ["TIER REACHED", `TIER ${formatTier(s.tier)}`, "warn"],
            ["RELICS / MAX COMBO", `${s.collectedTotal} · ×${s.maxComboReached}`, "accent"],
            ["GRAZES", String(s.grazeCount), ""],
          ],
          actions: [
            {
              key: "SPACE",
              label: "Play Again",
              primary: true,
              onClick: () => this.startNewRun(),
            },
            {
              key: "T",
              label: "Setup",
              onClick: () => {
                this.clearEntitySprites();
                Logic.returnToTitle(s);
                this.syncEntities(0);
                this.syncTierBar();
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

      // Title screen navigation + live attract arena behind overlay
      if (phase === "title") {
        if (j.escape) {
          HA.quitToLibrary(shell);
          return;
        }
        if (j.up || j.down) {
          this.titleRow = (this.titleRow + 1) % 2;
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
        return;
      }

      // Canonical Esc / P / R / T / Space lifecycle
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
        this.syncEntities(time);
        this.syncTierBar();
        this.syncOverlay(true);
        this.syncHud();
        audio.uiTick();
        return;
      }

      if (j.restart) {
        this.startNewRun();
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
          this.startNewRun();
          return;
        }
      }

      // Tick floating callouts & motion trails even during hit-stop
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

      if (this.hitStopMs > 0) {
        this.hitStopMs = Math.max(0, this.hitStopMs - delta);
        return;
      }

      if (phase === "playing" || phase === "respawn") {
        const events = Logic.step(this.state, snap, delta / 1000);
        if (events.length > 0) {
          this.handleEvents(events, time);
          this.syncOverlay();
        }
        if (this.state.player.moving) {
          this.heroAnimMs += delta;
        }

        // Pooled motion wake dots (every 55ms)
        this.trailTickMs += delta;
        if (this.trailTickMs >= 55 && this.state.phase === "playing") {
          this.trailTickMs = 0;
          if (this.state.player.moving) {
            this.spawnTrail(this.state.player.x, this.state.player.y, theme.ok.int, 0.36, 155);
          }
          for (const e of this.state.enemies) {
            if (e.state !== "active") continue;
            if (e.kind === "sweeper") this.spawnTrail(e.x, e.y, theme.danger.int, 0.28, 130);
            else if (e.kind === "bouncer") this.spawnTrail(e.x, e.y, theme.warn.int, 0.26, 140);
          }
        }

        this.syncEntities(time);
        this.syncTierBar();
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
