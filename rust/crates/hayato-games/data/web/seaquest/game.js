/* Seaquest — Phaser 3.90 Cyberdeck ASCII Ocean Renderer & Scene Controller
 *
 * Uses HayatoArcade (`_shared/hayato-arcade.js`) + SeaquestLogic (`logic.js`).
 * Derives its entire 4-band underwater palette strictly from Hayato's live
 * 17-theme CSS tokens (zero hardcoded hex), pre-bakes all DPR-aware east/west
 * ASCII sprites, animated waterline tile, seabed, recessed O2 + 6-diver console,
 * and keeps bubbles/sparks clean and restrained for locked 60 FPS clarity.
 */
(() => {
  "use strict";

  const HA = window.HayatoArcade;
  const Logic = window.SeaquestLogic;
  const C = Logic.CONST;

  const PREFS_KEY = "hayato.arcade.seaquest.prefs";

  const TITLE_ASCII = [
    "╔═══ ╔═══ ╔══╗ ╔══╗ ╦  ╦ ╔═══ ╔═══ ══╦══",
    "╚══╗ ╠══  ╠══╣ ║  ║ ║  ║ ╠══  ╚══╗   ║  ",
    "═══╝ ╚═══ ╩  ╩ ╚═╬╝ ╚══╝ ╚═══ ═══╝   ╩  ",
  ].join("\n");

  function loadPrefs() {
    try {
      const raw = JSON.parse(localStorage.getItem(PREFS_KEY) || "{}");
      return {
        mode: Logic.MODES[raw.mode] ? raw.mode : "standard",
        startLives: Logic.LIVES_OPTIONS.includes(raw.startLives) ? raw.startLives : 3,
      };
    } catch (_) {
      return { mode: "standard", startLives: 3 };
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

  function formatWave(w) {
    return String(Math.max(1, Math.floor(w || 1))).padStart(2, "0");
  }

  const theme = HA.resolveTheme();
  const audio = HA.createAudio();
  const input = HA.createInput(audio);

  // Track held Fire key (Space/Enter) for smooth hold-to-fire alongside tap-to-fire
  const fireKeysHeld = new Set();
  window.addEventListener("keydown", (e) => {
    if (e.altKey || e.metaKey) return;
    if (e.code === "Space" || e.code === "Enter") fireKeysHeld.add(e.code);
  });
  window.addEventListener("keyup", (e) => {
    fireKeysHeld.delete(e.code);
  });
  window.addEventListener("blur", () => {
    fireKeysHeld.clear();
  });

  function isFireHeld() {
    if (fireKeysHeld.size > 0) return true;
    if (navigator.getGamepads) {
      const pads = navigator.getGamepads();
      for (let i = 0; i < pads.length; i += 1) {
        const pad = pads[i];
        if (pad && pad.buttons && pad.buttons[0] && pad.buttons[0].pressed) {
          return true;
        }
      }
    }
    return false;
  }

  // Local Seaquest Web Audio synth SFX (reusing shared compressor & mute toggle)
  const sfx = {
    torpedo() {
      audio.tone({ wave: "square", freq: 520, freqEnd: 240, duration: 0.065, gain: 0.32 });
    },
    enemyFire() {
      audio.tone({ wave: "sawtooth", freq: 280, freqEnd: 150, duration: 0.055, gain: 0.22 });
    },
    enemyKill(kind) {
      const base = kind === "sub" ? 210 : 290;
      audio.tone({ wave: "sawtooth", freq: base, freqEnd: 78, duration: 0.14, gain: 0.48 });
      audio.tone({ wave: "triangle", freq: base * 1.6, freqEnd: base * 0.9, duration: 0.08, gain: 0.3, delay: 0.02 });
    },
    intercept() {
      audio.tone({ wave: "triangle", freq: 680, freqEnd: 960, duration: 0.05, gain: 0.34 });
    },
    diverRescue(carried) {
      const base = 440 * Math.pow(2, Math.min(5, carried - 1) / 12);
      audio.tone({ wave: "triangle", freq: base, duration: 0.065, gain: 0.52 });
      audio.tone({ wave: "triangle", freq: base * 1.25, duration: 0.09, gain: 0.56, delay: 0.055 });
    },
    diverBank(index) {
      const freq = 523.25 * Math.pow(2, Math.min(6, index - 1) / 12);
      audio.tone({ wave: "triangle", freq, duration: 0.07, gain: 0.56 });
    },
    surfaceRefill() {
      audio.tone({ wave: "sine", freq: 330, freqEnd: 660, duration: 0.18, gain: 0.38 });
    },
    waveUp() {
      const notes = [523.25, 659.25, 783.99, 1046.5];
      notes.forEach((f, i) => {
        audio.tone({ wave: "triangle", freq: f, duration: 0.1, gain: 0.62, delay: i * 0.07 });
      });
    },
    lowO2(critical) {
      audio.tone({ wave: "sine", freq: critical ? 920 : 720, duration: 0.06, gain: critical ? 0.38 : 0.26 });
    },
    cutterWarn() {
      audio.tone({ wave: "square", freq: 380, duration: 0.05, gain: 0.22 });
      audio.tone({ wave: "square", freq: 300, duration: 0.06, gain: 0.22, delay: 0.07 });
    },
    extraLife() {
      const notes = [587.33, 739.99, 880, 1174.66];
      notes.forEach((f, i) => {
        audio.tone({ wave: "triangle", freq: f, duration: 0.09, gain: 0.6, delay: i * 0.065 });
      });
    },
    oxygenDepleted() {
      const notes = [440, 349.23, 261.63, 174.61];
      notes.forEach((f, i) => {
        audio.tone({ wave: "sawtooth", freq: f, duration: 0.11, gain: 0.48, delay: i * 0.08 });
      });
    },
  };

  function deriveOceanPalette(t) {
    const L = t.isLight;
    return {
      strokeW: L ? 2.0 : 1.7,
      skyFill: t.mix(t.bg, t.surfaceAlt, L ? 0.34 : 0.44),
      skyHorizon: t.mix(t.bg, t.accentAlt, L ? 0.07 : 0.12),
      bands: [
        t.mix(t.bg, t.accentAlt, L ? 0.03 : 0.11),
        t.mix(t.bg, t.info, L ? 0.06 : 0.08),
        t.mix(t.bg, t.info, L ? 0.09 : 0.04),
        L ? t.mix(t.bg, t.info, 0.11) : t.bg,
      ],
      subFill: t.mix(t.bg, t.ok, L ? 0.1 : 0.24),
      subTower: t.mix(t.bg, t.accentAlt, L ? 0.1 : 0.24),
      diverFill: t.mix(t.bg, t.warn, L ? 0.12 : 0.24),
      hostileFill: t.mix(t.bg, t.danger, L ? 0.1 : 0.26),
      patrolBridge: t.mix(t.bg, t.warn, L ? 0.1 : 0.2),
      torpFill: t.mix(t.bg, t.accentAlt, L ? 0.12 : 0.22),
    };
  }

  const pal = deriveOceanPalette(theme);

  const TITLE_KEYS = [
    { key: "↑/↓", label: "Row" },
    { key: "←/→", label: "Pick" },
    { key: "Space", label: "Start" },
    { key: "M", label: "Sound", optional: true },
  ];
  const PLAY_KEYS = [
    { key: "WASD/↑↓←→", label: "Dive" },
    { key: "Space", label: "Fire" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
    { key: "M", label: "Sound", optional: true },
  ];

  const initPrefs = loadPrefs();
  const initBest = HA.storage.getBest(Logic.bestKey(initPrefs));

  const shell = HA.createShell({
    title: "SEAQUEST",
    kpis: [
      { id: "score", label: "SCORE", short: "SCR", initial: "00000", tone: "ok" },
      { id: "wave", label: "WAVE", short: "WV", initial: "01", tone: "warn" },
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

    // 1. Static Ocean Backdrop + Recessed Instrument Console Bay (`bg:ocean`, 960x580)
    bakeCanvasTexture(scene, "bg:ocean", C.WIDTH, C.HEIGHT, (ctx) => {
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(0, 0, C.WIDTH, C.HEIGHT);

      // Outer chassis rim
      ctx.fillStyle = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.34 : 0.44).css;
      drawRoundedRect(ctx, 10, 8, C.WIDTH - 20, C.HEIGHT - 16, 6);
      ctx.fill();

      const innerW = C.VIEW_RIGHT - C.VIEW_LEFT; // 912
      // Sky / Surface Air Strip (y = 24..104)
      ctx.fillStyle = pal.skyFill.css;
      ctx.fillRect(C.VIEW_LEFT, C.SKY_TOP, innerW, C.SURFACE_Y - C.SKY_TOP);
      ctx.fillStyle = pal.skyHorizon.css;
      ctx.globalAlpha = 0.55;
      ctx.fillRect(C.VIEW_LEFT, 76, innerW, 28);
      ctx.globalAlpha = 1;

      // Sky telemetry stamps
      ctx.save();
      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.textAlign = "left";
      ctx.fillStyle = theme.muted.css;
      ctx.globalAlpha = 0.52;
      ctx.fillText("[ SECTOR-05 // ABYSS ]", 34, 39);
      ctx.textAlign = "right";
      ctx.fillStyle = theme.accentAlt.css;
      ctx.globalAlpha = 0.72;
      ctx.fillText("000M · AIR", 926, 39);
      ctx.restore();

      // 4 Graduated Underwater Depth Bands (y = 104..484, 95px each)
      for (let i = 0; i < 4; i += 1) {
        ctx.fillStyle = pal.bands[i].css;
        ctx.fillRect(C.VIEW_LEFT, C.OCEAN_TOP + i * 95, innerW, 95);
      }

      // Sparse sonar lattice dots
      ctx.fillStyle = theme.gridDot.css;
      ctx.globalAlpha = theme.isLight ? 0.48 : 0.36;
      for (const ly of Logic.LANE_YS) {
        for (let x = 80; x <= 840; x += 80) {
          ctx.fillRect(x - 1, ly - 1, 2, 2);
        }
      }
      ctx.globalAlpha = 1;

      // Delicate dashed depth dividers & gutter markers
      ctx.save();
      ctx.strokeStyle = theme.border.css;
      ctx.globalAlpha = theme.isLight ? 0.3 : 0.22;
      ctx.lineWidth = 1;
      ctx.setLineDash([4, 12]);
      for (const dy of [199, 294, 389]) {
        ctx.beginPath();
        ctx.moveTo(34, dy);
        ctx.lineTo(874, dy);
        ctx.stroke();
      }
      ctx.restore();

      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.border.css;
      ctx.globalAlpha = 0.46;
      for (const dy of [199, 294, 389]) {
        ctx.fillText("├", 30, dy);
      }

      const depthLabels = ["┤ -25M", "┤ -50M", "┤ -75M", "┤-100M"];
      ctx.save();
      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.textAlign = "right";
      ctx.fillStyle = theme.muted.css;
      ctx.globalAlpha = theme.isLight ? 0.76 : 0.58;
      for (let i = 0; i < 4; i += 1) {
        ctx.fillText(depthLabels[i], 926, Logic.LANE_YS[i]);
      }
      ctx.restore();

      // Waterline base horizon
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.globalAlpha = 0.8;
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.moveTo(C.VIEW_LEFT, 103.5);
      ctx.lineTo(C.VIEW_RIGHT, 103.5);
      ctx.stroke();

      ctx.strokeStyle = theme.info.css;
      ctx.globalAlpha = 0.34;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(C.VIEW_LEFT, 106.5);
      ctx.lineTo(C.VIEW_RIGHT, 106.5);
      ctx.stroke();
      ctx.globalAlpha = 1;

      // ASCII seabed ridge at y = 480
      const ridgeUnit = "▄▄█▄░▄▀▄██▄░▄▄▀▄█▄░▄█▄▄░";
      const ridgeFull = ridgeUnit.repeat(5).slice(0, 113);
      ctx.globalAlpha = theme.isLight ? 0.56 : 0.44;
      stampGlyphRow(ctx, ridgeFull, 28, 480, 8, 10, theme.border.css, 700, null, 0);
      ctx.globalAlpha = 1;

      // Submarine Instrument Console Bay (y = 484..556)
      ctx.fillStyle = theme.surface.css;
      ctx.fillRect(C.VIEW_LEFT, C.BAY_TOP, innerW, C.BAY_BOTTOM - C.BAY_TOP);

      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      ctx.moveTo(C.VIEW_LEFT, C.BAY_TOP);
      ctx.lineTo(C.VIEW_RIGHT, C.BAY_TOP);
      ctx.stroke();

      ctx.strokeStyle = theme.accent.css;
      ctx.globalAlpha = 0.36;
      ctx.lineWidth = 0.9;
      ctx.beginPath();
      ctx.moveTo(C.VIEW_LEFT, C.BAY_TOP + 3);
      ctx.lineTo(C.VIEW_RIGHT, C.BAY_TOP + 3);
      ctx.stroke();
      ctx.globalAlpha = 1;

      // Left Well — OXYGEN GAUGE
      ctx.fillStyle = theme.bg.css;
      drawRoundedRect(ctx, 38, 496, 430, 48, 4);
      ctx.fill();
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.4;
      drawRoundedRect(ctx, 38, 496, 430, 48, 4);
      ctx.stroke();

      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.globalAlpha = 0.72;
      ctx.fillText("┌", 43, 503);
      ctx.fillText("┐", 463, 503);
      ctx.fillText("└", 43, 537);
      ctx.fillText("┘", 463, 537);
      ctx.globalAlpha = 1;

      ctx.save();
      ctx.textAlign = "left";
      ctx.font = `800 13px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("O2", 56, 520);
      ctx.restore();

      // Center divider
      ctx.strokeStyle = theme.border.css;
      ctx.globalAlpha = 0.55;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(C.CENTER_X, 500);
      ctx.lineTo(C.CENTER_X, 540);
      ctx.stroke();
      ctx.globalAlpha = 1;

      // Right Well — DIVER BAY
      ctx.fillStyle = theme.bg.css;
      drawRoundedRect(ctx, 492, 496, 430, 48, 4);
      ctx.fill();
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.4;
      drawRoundedRect(ctx, 492, 496, 430, 48, 4);
      ctx.stroke();

      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.warn.css;
      ctx.globalAlpha = 0.72;
      ctx.fillText("┌", 497, 503);
      ctx.fillText("┐", 917, 503);
      ctx.fillText("└", 497, 537);
      ctx.fillText("┘", 917, 537);
      ctx.globalAlpha = 1;

      ctx.save();
      ctx.textAlign = "left";
      ctx.font = `800 13px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.warn.css;
      ctx.fillText("DIVERS", 510, 520);
      ctx.restore();

      // Outer bezel & corner L-brackets
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      drawRoundedRect(ctx, 10, 8, C.WIDTH - 20, C.HEIGHT - 16, 6);
      ctx.stroke();
      ctx.lineWidth = 1.8;
      ctx.strokeRect(C.VIEW_LEFT, C.SKY_TOP, innerW, C.BAY_BOTTOM - C.SKY_TOP);

      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 2.2;
      ctx.beginPath();
      ctx.moveTo(C.VIEW_LEFT, C.SKY_TOP + 16);
      ctx.lineTo(C.VIEW_LEFT, C.SKY_TOP);
      ctx.lineTo(C.VIEW_LEFT + 16, C.SKY_TOP);
      ctx.moveTo(C.VIEW_RIGHT - 16, C.SKY_TOP);
      ctx.lineTo(C.VIEW_RIGHT, C.SKY_TOP);
      ctx.lineTo(C.VIEW_RIGHT, C.SKY_TOP + 16);
      ctx.moveTo(C.VIEW_LEFT, C.BAY_BOTTOM - 16);
      ctx.lineTo(C.VIEW_LEFT, C.BAY_BOTTOM);
      ctx.lineTo(C.VIEW_LEFT + 16, C.BAY_BOTTOM);
      ctx.moveTo(C.VIEW_RIGHT - 16, C.BAY_BOTTOM);
      ctx.lineTo(C.VIEW_RIGHT, C.BAY_BOTTOM);
      ctx.lineTo(C.VIEW_RIGHT, C.BAY_BOTTOM - 16);
      ctx.stroke();
    });

    // 2. Animated Waterline Wave Tile (`fx:wave_tile`, 128x12)
    bakeCanvasTexture(scene, "fx:wave_tile", 128, 12, (ctx) => {
      const chars = Array.from("~═▄~═▀~═▄~═▀~═▄~");
      ctx.font = `800 11px ${HA.FONT_STACK}`;
      for (let i = 0; i < chars.length; i += 1) {
        const ch = chars[i];
        const cx = i * 8 + 4;
        if (ch === "~") {
          ctx.fillStyle = theme.accentAlt.css;
          ctx.globalAlpha = 0.88;
        } else if (ch === "═") {
          ctx.fillStyle = theme.info.css;
          ctx.globalAlpha = 0.52;
        } else {
          ctx.fillStyle = theme.accentAlt.css;
          ctx.globalAlpha = 0.45;
        }
        ctx.fillText(ch, cx, 6.5);
      }
      ctx.globalAlpha = 1;
    });

    // 3. Player Submarine (`sub:east/west:a/b`, `sub:invuln:east/west`, `sub:hit`, 44x22)
    const drawSub = (ctx, dir, frame, invuln) => {
      const east = dir > 0;
      const towerX = east ? 17 : 15;
      const hullX = east ? 8 : 4;

      if (invuln) {
        ctx.save();
        ctx.strokeStyle = theme.accentAlt.css;
        ctx.lineWidth = 1.5;
        ctx.setLineDash([4, 3]);
        drawRoundedRect(ctx, 1, 1, 42, 20, 8);
        ctx.stroke();
        ctx.restore();
      }

      // Conning tower
      ctx.fillStyle = pal.subTower.css;
      drawRoundedRect(ctx, towerX, 2, 12, 6, 2);
      ctx.fill();
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 1.4;
      drawRoundedRect(ctx, towerX, 2, 12, 6, 2);
      ctx.stroke();
      stampGlyphRow(ctx, "╭▀╮", towerX, 5, 4, 8, theme.accentAlt.css, 800, null, 0);

      // Capsule hull
      ctx.fillStyle = pal.subFill.css;
      drawRoundedRect(ctx, hullX, 7, 32, 13, 6);
      ctx.fill();
      ctx.strokeStyle = theme.ok.css;
      ctx.lineWidth = pal.strokeW;
      drawRoundedRect(ctx, hullX, 7, 32, 13, 6);
      ctx.stroke();

      // Propeller
      ctx.font = `800 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = (frame === "a" ? theme.warn : theme.accentAlt).css;
      ctx.fillText(frame === "a" ? "▒" : "░", east ? 4 : 40, 13.5);

      // Hull glyphs
      const glyphs = east
        ? [
            { ch: "▌", col: theme.ok },
            { ch: "═", col: theme.ok },
            { ch: invuln ? "◎" : "◉", col: theme.ink },
            { ch: "═", col: theme.accentAlt },
            { ch: "►", col: theme.accentAlt, glow: true },
          ]
        : [
            { ch: "◄", col: theme.accentAlt, glow: true },
            { ch: "═", col: theme.accentAlt },
            { ch: invuln ? "◎" : "◉", col: theme.ink },
            { ch: "═", col: theme.ok },
            { ch: "▐", col: theme.ok },
          ];
      const originX = east ? 9.5 : 4.5;
      ctx.font = `800 11px ${HA.FONT_STACK}`;
      for (let i = 0; i < glyphs.length; i += 1) {
        const g = glyphs[i];
        ctx.fillStyle = g.col.css;
        if (g.glow && theme.glowBlur > 0) {
          ctx.shadowColor = g.col.css;
          ctx.shadowBlur = theme.glowBlur;
        } else {
          ctx.shadowBlur = 0;
        }
        ctx.fillText(g.ch, originX + i * 6 + 3, 13.5);
      }
      ctx.shadowBlur = 0;
    };

    for (const dir of [1, -1]) {
      const side = dir > 0 ? "east" : "west";
      bakeCanvasTexture(scene, `sub:${side}:a`, 44, 22, (ctx) => drawSub(ctx, dir, "a", false));
      bakeCanvasTexture(scene, `sub:${side}:b`, 44, 22, (ctx) => drawSub(ctx, dir, "b", false));
      bakeCanvasTexture(scene, `sub:invuln:${side}`, 44, 22, (ctx) => drawSub(ctx, dir, "a", true));
    }

    bakeCanvasTexture(scene, "sub:hit", 44, 22, (ctx) => {
      ctx.fillStyle = pal.hostileFill.css;
      drawRoundedRect(ctx, 4, 4, 36, 14, 4);
      ctx.fill();
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 2;
      drawRoundedRect(ctx, 4, 4, 36, 14, 4);
      ctx.stroke();
      const chars = ["*", "×", "▓", "×", "*"];
      ctx.font = `800 12px ${HA.FONT_STACK}`;
      for (let i = 0; i < chars.length; i += 1) {
        ctx.fillStyle = i === 2 ? theme.ink.css : theme.danger.css;
        ctx.fillText(chars[i], 8 + i * 7, 11.5);
      }
    });

    // 4. Rescue Divers (`diver:east/west:a/b`, 24x18)
    for (const dir of [1, -1]) {
      const side = dir > 0 ? "east" : "west";
      for (const frame of ["a", "b"]) {
        bakeCanvasTexture(scene, `diver:${side}:${frame}`, 24, 18, (ctx) => {
          ctx.fillStyle = pal.diverFill.css;
          drawRoundedRect(ctx, 2, 3, 20, 13, 6);
          ctx.fill();
          ctx.strokeStyle = theme.warn.css;
          ctx.lineWidth = 1.4;
          drawRoundedRect(ctx, 2, 3, 20, 13, 6);
          ctx.stroke();

          ctx.font = `800 7px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.accentAlt.css;
          ctx.fillText(frame === "a" ? "·" : "○", dir > 0 ? 18 : 6, 3);

          const row =
            dir > 0
              ? frame === "a"
                ? [
                    { ch: "<", col: theme.warn },
                    { ch: "═", col: theme.warn },
                    { ch: "◉", col: theme.ink },
                  ]
                : [
                    { ch: "=", col: theme.warn },
                    { ch: "═", col: theme.warn },
                    { ch: "●", col: theme.ink },
                  ]
              : frame === "a"
                ? [
                    { ch: "◉", col: theme.ink },
                    { ch: "═", col: theme.warn },
                    { ch: ">", col: theme.warn },
                  ]
                : [
                    { ch: "●", col: theme.ink },
                    { ch: "═", col: theme.warn },
                    { ch: "=", col: theme.warn },
                  ];
          ctx.font = `800 11px ${HA.FONT_STACK}`;
          for (let i = 0; i < row.length; i += 1) {
            ctx.fillStyle = row[i].col.css;
            ctx.fillText(row[i].ch, 6 + i * 6, 10);
          }
        });
      }
    }

    // 5. Shark (`shark:east/west:a/b`, 36x18)
    for (const dir of [1, -1]) {
      const side = dir > 0 ? "east" : "west";
      for (const frame of ["a", "b"]) {
        bakeCanvasTexture(scene, `shark:${side}:${frame}`, 36, 18, (ctx) => {
          ctx.beginPath();
          if (dir > 0) {
            ctx.moveTo(4, 10);
            ctx.lineTo(11, 6);
            ctx.lineTo(26, 6);
            ctx.lineTo(34, 10);
            ctx.lineTo(26, 15);
            ctx.lineTo(11, 14);
          } else {
            ctx.moveTo(32, 10);
            ctx.lineTo(25, 6);
            ctx.lineTo(10, 6);
            ctx.lineTo(2, 10);
            ctx.lineTo(10, 15);
            ctx.lineTo(25, 14);
          }
          ctx.closePath();
          ctx.fillStyle = pal.hostileFill.css;
          ctx.fill();
          ctx.strokeStyle = theme.danger.css;
          ctx.lineWidth = pal.strokeW;
          ctx.stroke();

          ctx.font = `800 9px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("▲", dir > 0 ? 19 : 17, 4.5);

          const row =
            dir > 0
              ? frame === "a"
                ? [
                    { ch: "<", col: theme.danger },
                    { ch: "▓", col: theme.danger },
                    { ch: "█", col: theme.danger },
                    { ch: "▪", col: theme.warn },
                    { ch: ">", col: theme.warn },
                  ]
                : [
                    { ch: "▐", col: theme.danger },
                    { ch: "▓", col: theme.danger },
                    { ch: "█", col: theme.danger },
                    { ch: "▪", col: theme.warn },
                    { ch: "►", col: theme.danger },
                  ]
              : frame === "a"
                ? [
                    { ch: "<", col: theme.warn },
                    { ch: "▪", col: theme.warn },
                    { ch: "█", col: theme.danger },
                    { ch: "▓", col: theme.danger },
                    { ch: ">", col: theme.danger },
                  ]
                : [
                    { ch: "◄", col: theme.danger },
                    { ch: "▪", col: theme.warn },
                    { ch: "█", col: theme.danger },
                    { ch: "▓", col: theme.danger },
                    { ch: "▌", col: theme.danger },
                  ];
          ctx.font = `800 11px ${HA.FONT_STACK}`;
          for (let i = 0; i < row.length; i += 1) {
            ctx.fillStyle = row[i].col.css;
            ctx.fillText(row[i].ch, 5.5 + i * 6.2, 11);
          }
        });
      }
    }

    // 6. Enemy Sub (`esub:east/west:a/b`, 42x20)
    for (const dir of [1, -1]) {
      const side = dir > 0 ? "east" : "west";
      for (const frame of ["a", "b"]) {
        bakeCanvasTexture(scene, `esub:${side}:${frame}`, 42, 20, (ctx) => {
          ctx.fillStyle = pal.hostileFill.css;
          ctx.fillRect(15, 2, 12, 5);
          ctx.strokeStyle = theme.danger.css;
          ctx.lineWidth = 1.3;
          ctx.strokeRect(15, 2, 12, 5);
          ctx.font = `800 8px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.warn.css;
          ctx.fillText(dir > 0 ? "┏━" : "━┓", 21, 4.5);

          ctx.beginPath();
          ctx.moveTo(6, 7);
          ctx.lineTo(35, 7);
          ctx.lineTo(39, 10);
          ctx.lineTo(39, 15);
          ctx.lineTo(35, 18);
          ctx.lineTo(6, 18);
          ctx.lineTo(4, 15);
          ctx.lineTo(4, 10);
          ctx.closePath();
          ctx.fillStyle = pal.hostileFill.css;
          ctx.fill();
          ctx.strokeStyle = theme.danger.css;
          ctx.lineWidth = pal.strokeW;
          ctx.stroke();

          ctx.strokeStyle = theme.warn.css;
          ctx.globalAlpha = 0.65;
          ctx.lineWidth = 0.8;
          ctx.beginPath();
          ctx.moveTo(8, 9);
          ctx.lineTo(34, 9);
          ctx.stroke();
          ctx.globalAlpha = 1;

          ctx.font = `800 9px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.danger.css;
          ctx.fillText(frame === "a" ? "░" : "▒", dir > 0 ? 2.5 : 39.5, 13);

          const midCol = frame === "a" ? theme.warn : theme.ink;
          const row =
            dir > 0
              ? [
                  { ch: "║", col: theme.danger },
                  { ch: "▓", col: theme.danger },
                  { ch: "◆", col: midCol },
                  { ch: "▓", col: theme.danger },
                  { ch: "►", col: theme.warn },
                ]
              : [
                  { ch: "◄", col: theme.warn },
                  { ch: "▓", col: theme.danger },
                  { ch: "◆", col: midCol },
                  { ch: "▓", col: theme.danger },
                  { ch: "║", col: theme.danger },
                ];
          const startX = dir > 0 ? 10.5 : 6.5;
          ctx.font = `800 11px ${HA.FONT_STACK}`;
          for (let i = 0; i < row.length; i += 1) {
            ctx.fillStyle = row[i].col.css;
            ctx.fillText(row[i].ch, startX + i * 6.2, 13);
          }
        });
      }
    }

    // 7. Surface Patrol Cutter (`patrol:east/west`, 52x20)
    for (const dir of [1, -1]) {
      const side = dir > 0 ? "east" : "west";
      bakeCanvasTexture(scene, `patrol:${side}`, 52, 20, (ctx) => {
        const bx = dir > 0 ? 14 : 20;
        ctx.fillStyle = pal.patrolBridge.css;
        ctx.fillRect(bx, 4, 18, 6);
        ctx.strokeStyle = theme.warn.css;
        ctx.lineWidth = 1.2;
        ctx.strokeRect(bx, 4, 18, 6);
        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.warn.css;
        ctx.fillText(dir > 0 ? "┼┬" : "┬┼", bx + 9, 4);

        ctx.beginPath();
        ctx.moveTo(3, 10);
        ctx.lineTo(49, 10);
        ctx.lineTo(dir > 0 ? 44 : 45, 18);
        ctx.lineTo(dir > 0 ? 7 : 8, 18);
        ctx.closePath();
        ctx.fillStyle = pal.hostileFill.css;
        ctx.fill();
        ctx.strokeStyle = theme.danger.css;
        ctx.lineWidth = pal.strokeW;
        ctx.stroke();

        const row =
          dir > 0
            ? [
                { ch: "═", col: theme.warn },
                { ch: "▓", col: theme.danger },
                { ch: "█", col: theme.danger },
                { ch: "▓", col: theme.danger },
                { ch: "═", col: theme.warn },
                { ch: "►", col: theme.warn },
              ]
            : [
                { ch: "◄", col: theme.warn },
                { ch: "═", col: theme.warn },
                { ch: "▓", col: theme.danger },
                { ch: "█", col: theme.danger },
                { ch: "▓", col: theme.danger },
                { ch: "═", col: theme.warn },
              ];
        ctx.font = `800 10px ${HA.FONT_STACK}`;
        for (let i = 0; i < row.length; i += 1) {
          ctx.fillStyle = row[i].col.css;
          ctx.fillText(row[i].ch, 9.5 + i * 6.6, 14.5);
        }

        ctx.strokeStyle = theme.accentAlt.css;
        ctx.globalAlpha = 0.72;
        ctx.lineWidth = 1.2;
        ctx.beginPath();
        ctx.moveTo(4, 19);
        ctx.lineTo(48, 19);
        ctx.stroke();
        ctx.globalAlpha = 1;
      });
    }

    // 8. Projectiles & Restrained FX
    for (const dir of [1, -1]) {
      const side = dir > 0 ? "east" : "west";
      bakeCanvasTexture(scene, `torp:player:${side}`, 18, 8, (ctx) => {
        ctx.fillStyle = pal.torpFill.css;
        drawRoundedRect(ctx, 1, 1, 16, 6, 3);
        ctx.fill();
        ctx.font = `800 10px ${HA.FONT_STACK}`;
        if (dir > 0) {
          ctx.fillStyle = theme.accentAlt.css;
          ctx.fillText("══", 6.5, 4.5);
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("►", 14.5, 4.5);
        } else {
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("◄", 3.5, 4.5);
          ctx.fillStyle = theme.accentAlt.css;
          ctx.fillText("══", 11.5, 4.5);
        }
      });

      bakeCanvasTexture(scene, `torp:enemy:${side}`, 16, 8, (ctx) => {
        ctx.font = `800 10px ${HA.FONT_STACK}`;
        if (dir > 0) {
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("═", 3, 4.5);
          ctx.fillStyle = theme.warn.css;
          ctx.fillText("×", 8, 4.5);
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("►", 13, 4.5);
        } else {
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("◄", 3, 4.5);
          ctx.fillStyle = theme.warn.css;
          ctx.fillText("×", 8, 4.5);
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("═", 13, 4.5);
        }
      });
    }

    bakeCanvasTexture(scene, "fx:bubble", 8, 8, (ctx) => {
      ctx.font = `700 8px ${HA.FONT_STACK}`;
      ctx.fillStyle = "#ffffff";
      ctx.fillText("○", 4, 4.5);
    });

    bakeCanvasTexture(scene, "fx:bubble_sm", 8, 8, (ctx) => {
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = "#ffffff";
      ctx.fillText("·", 4, 4.5);
    });

    bakeCanvasTexture(scene, "fx:muzzle", 14, 14, (ctx) => {
      ctx.font = `800 12px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.warn.css;
      ctx.fillText("*", 7, 7.5);
    });

    bakeCanvasTexture(scene, "fx:cutter_warn", 32, 22, (ctx) => {
      ctx.fillStyle = theme.bg.css;
      ctx.globalAlpha = 0.9;
      drawRoundedRect(ctx, 2, 2, 28, 18, 3);
      ctx.fill();
      ctx.globalAlpha = 1;
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 1.5;
      drawRoundedRect(ctx, 2, 2, 28, 18, 3);
      ctx.stroke();
      ctx.font = `800 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.danger.css;
      ctx.fillText("[!]", 16, 11.5);
    });

    const bakeSurfacePill = (key, label, col) => {
      bakeCanvasTexture(scene, key, 152, 22, (ctx) => {
        ctx.fillStyle = theme.bg.css;
        ctx.globalAlpha = 0.92;
        drawRoundedRect(ctx, 2, 2, 148, 18, 4);
        ctx.fill();
        ctx.globalAlpha = 1;
        ctx.strokeStyle = col.css;
        ctx.lineWidth = 1.4;
        drawRoundedRect(ctx, 2, 2, 148, 18, 4);
        ctx.stroke();
        ctx.font = `800 10px ${HA.FONT_STACK}`;
        ctx.fillStyle = col.css;
        ctx.fillText(label, 76, 11.5);
      });
    };
    bakeSurfacePill("fx:surface_arrow_warn", "▲ SURFACE · O2 ▲", theme.danger);
    bakeSurfacePill("fx:surface_arrow_ok", "▲ SURFACE · 6/6 ▲", theme.ok);

    bakeCanvasTexture(scene, "fx:low_o2_frame", C.WIDTH, C.HEIGHT, (ctx) => {
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 2.4;
      ctx.strokeRect(C.VIEW_LEFT, C.OCEAN_TOP, C.VIEW_RIGHT - C.VIEW_LEFT, C.OCEAN_BOTTOM - C.OCEAN_TOP);
      ctx.font = `800 14px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.danger.css;
      ctx.fillText("┏", C.VIEW_LEFT + 8, C.OCEAN_TOP + 10);
      ctx.fillText("┓", C.VIEW_RIGHT - 8, C.OCEAN_TOP + 10);
      ctx.fillText("┗", C.VIEW_LEFT + 8, C.OCEAN_BOTTOM - 10);
      ctx.fillText("┛", C.VIEW_RIGHT - 8, C.OCEAN_BOTTOM - 10);
    });

    bakeSparkBank(scene);
  }

  class SeaquestScene extends Phaser.Scene {
    constructor() {
      super("SeaquestScene");
      const prefs = loadPrefs();
      this.state = Logic.createInitialState({
        mode: prefs.mode,
        startLives: prefs.startLives,
        bestScore: HA.storage.getBest(Logic.bestKey(prefs)),
        seed: (Date.now() ^ 0x53454151) >>> 0,
      });

      this.titleRow = 0; // 0 = MODE, 1 = LIVES
      this.lastOverlayKey = "";
      this.hitStopMs = 0;
      this.bubbleTickMs = 0;

      this.enemySprites = new Map();
      this.muzzleSprites = new Map();
      this.diverSprites = new Map();
      this.playerTorpSprites = new Map();
      this.enemyTorpSprites = new Map();
      this.bubblePool = [];
      this.bubbleCursor = 0;
      this.popupPool = [];

      this.lastO2Key = "";
      this.lastDiverKey = "";
    }

    create() {
      activeScene = this;
      bakeAllTextures(this);

      // Static ocean backdrop + console bay
      this.add.image(C.CENTER_X, C.CENTER_Y, "bg:ocean").setDisplaySize(C.WIDTH, C.HEIGHT).setDepth(0);

      // Animated waterline ASCII wave tile
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      this.waveTile = this.add
        .tileSprite(C.CENTER_X, 103, C.VIEW_RIGHT - C.VIEW_LEFT, 12, "fx:wave_tile")
        .setTileScale(1 / dpr, 1 / dpr)
        .setDepth(2);

      // Restrained bubble wake pool (8 sprites max)
      for (let i = 0; i < 8; i += 1) {
        const sp = this.add.image(-100, -100, "fx:bubble_sm").setDisplaySize(8, 8).setTint(theme.accentAlt.int).setAlpha(0).setDepth(3);
        this.bubblePool.push({ sp, active: false, life: 0, maxLife: 620, vy: -24, startAlpha: 0.45 });
      }

      // Player Submarine
      this.subSprite = this.add.image(this.state.player.x, this.state.player.y, "sub:east:a").setDisplaySize(44, 22).setDepth(7);

      // Surface cue beacons (Low O2 or Full 6/6)
      this.surfaceBeacon = this.add
        .image(C.CENTER_X, 122, "fx:surface_arrow_warn")
        .setDisplaySize(152, 22)
        .setDepth(9)
        .setVisible(false);

      // Low-O2 danger frame overlay
      this.lowO2Frame = this.add
        .image(C.CENTER_X, C.CENTER_Y, "fx:low_o2_frame")
        .setDisplaySize(C.WIDTH, C.HEIGHT)
        .setAlpha(0)
        .setDepth(10);

      // Dirty-checked Submarine Instrument Console Texts
      const textRes = Math.min(window.devicePixelRatio || 1, 2);
      this.o2BarText = this.add
        .text(248, 520, "", {
          fontFamily: HA.FONT_STACK,
          fontSize: "13px",
          fontStyle: "bold",
          color: theme.accentAlt.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(8);
      this.o2ValText = this.add
        .text(456, 520, "", {
          fontFamily: HA.FONT_STACK,
          fontSize: "13px",
          fontStyle: "bold",
          color: theme.accentAlt.css,
          resolution: textRes,
        })
        .setOrigin(1, 0.5)
        .setDepth(8);
      this.diverSlotsText = this.add
        .text(716, 520, "", {
          fontFamily: HA.FONT_STACK,
          fontSize: "14px",
          fontStyle: "bold",
          color: theme.warn.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(8);
      this.diverCountText = this.add
        .text(908, 520, "", {
          fontFamily: HA.FONT_STACK,
          fontSize: "13px",
          fontStyle: "bold",
          color: theme.warn.css,
          resolution: textRes,
        })
        .setOrigin(1, 0.5)
        .setDepth(8);

      // Pooled floating ASCII callouts (10 Text objects)
      for (let i = 0; i < 10; i += 1) {
        const txt = this.add
          .text(-200, -200, "", {
            fontFamily: HA.FONT_STACK,
            fontSize: "13px",
            fontStyle: "bold",
            color: theme.ink.css,
            resolution: textRes,
          })
          .setOrigin(0.5)
          .setDepth(12)
          .setVisible(false);
        this.popupPool.push({ txt, active: false, life: 0, maxLife: 650, vy: -34 });
      }

      // Shared Phaser 3.90 spark emitter (restrained particle bursts)
      this.sparkEmitter = this.add
        .particles(0, 0, "fx:star", {
          speed: { min: 45, max: 140 },
          angle: { min: 0, max: 360 },
          gravityY: 0,
          lifespan: { min: 220, max: 360 },
          alpha: { start: 1, end: 0 },
          scale: { start: 0.62, end: 0.25 },
          emitting: false,
        })
        .setDepth(10);

      const autoPause = () => {
        if (this.state.phase === "playing" || this.state.phase === "surfacing" || this.state.phase === "respawn") {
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
      this.syncConsole(0);
      this.syncOverlay(true);
      this.syncHud();
    }

    emitSparks(x, y, opts = {}) {
      HA.ascii.emitSparks(this.sparkEmitter, {
        x,
        y,
        angleMin: opts.angleMin !== undefined ? opts.angleMin : 0,
        angleMax: opts.angleMax !== undefined ? opts.angleMax : 360,
        speedMin: opts.speedMin !== undefined ? opts.speedMin : 50,
        speedMax: opts.speedMax !== undefined ? opts.speedMax : 135,
        colorInt: opts.colorInt !== undefined ? opts.colorInt : theme.warn.int,
        count: opts.count !== undefined ? opts.count : 6,
        keys: opts.keys || ["fx:plus", "fx:star", "fx:dot"],
        reducedMotion: theme.reducedMotion,
      });
    }

    spawnBubble(x, y, big = false) {
      if (theme.reducedMotion) return;
      const slot = this.bubblePool[this.bubbleCursor];
      this.bubbleCursor = (this.bubbleCursor + 1) % this.bubblePool.length;
      slot.active = true;
      slot.life = 0;
      slot.maxLife = big ? 420 : 620;
      slot.vy = big ? -32 : -22;
      slot.startAlpha = big ? 0.55 : 0.42;
      slot.sp
        .setTexture(big ? "fx:bubble" : "fx:bubble_sm")
        .setDisplaySize(8, 8)
        .setPosition(x, y)
        .setAlpha(slot.startAlpha);
    }

    spawnCallout(x, y, text, colorCss, fontSize = "13px", maxLife = 680) {
      const slot = this.popupPool.find((p) => !p.active) || this.popupPool[0];
      slot.active = true;
      slot.life = 0;
      slot.maxLife = maxLife;
      slot.vy = -32;
      slot.txt
        .setText(text)
        .setColor(colorCss)
        .setFontSize(fontSize)
        .setPosition(x, y)
        .setAlpha(1)
        .setVisible(true);
    }

    clearSprites() {
      for (const map of [this.enemySprites, this.muzzleSprites, this.diverSprites, this.playerTorpSprites, this.enemyTorpSprites]) {
        for (const sp of map.values()) sp.destroy();
        map.clear();
      }
      for (const b of this.bubblePool) {
        b.active = false;
        b.sp.setAlpha(0);
      }
    }

    startNewRun() {
      savePrefs(this.state.config);
      this.state.bestScore = HA.storage.getBest(Logic.bestKey(this.state.config));
      this.clearSprites();
      Logic.startRun(this.state);
      shell.setKeys(PLAY_KEYS);
      this.syncEntities(0);
      this.syncConsole(0);
      this.syncOverlay(true);
      this.syncHud();
      audio.uiTick();
    }

    mutateTitleOption(row, delta) {
      const cfg = this.state.config;
      if (row === 0) {
        const order = ["standard", "deep_sea"];
        const idx = (order.indexOf(cfg.mode) + delta + order.length) % order.length;
        Logic.setConfig(this.state, {
          mode: order[idx],
          bestScore: HA.storage.getBest(Logic.bestKey({ mode: order[idx], startLives: cfg.startLives })),
        });
      } else if (row === 1) {
        const idx = (Logic.LIVES_OPTIONS.indexOf(cfg.startLives) + delta + Logic.LIVES_OPTIONS.length) % Logic.LIVES_OPTIONS.length;
        const nextLives = Logic.LIVES_OPTIONS[idx];
        Logic.setConfig(this.state, {
          startLives: nextLives,
          bestScore: HA.storage.getBest(Logic.bestKey({ mode: cfg.mode, startLives: nextLives })),
        });
      }
      savePrefs(this.state.config);
      audio.uiTick();
      this.syncOverlay(true);
      this.syncHud();
    }

    handleEvents(events) {
      for (const ev of events) {
        switch (ev.type) {
          case "torpedo_fired":
            sfx.torpedo();
            break;

          case "enemy_fired":
            sfx.enemyFire();
            break;

          case "cutter_warn":
            sfx.cutterWarn();
            break;

          case "enemy_killed":
            sfx.enemyKill(ev.kind);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            if (!theme.reducedMotion) this.hitStopMs = 28;
            this.emitSparks(ev.x, ev.y, {
              colorInt: ev.kind === "sub" ? theme.warn.int : theme.danger.int,
              count: 8,
              speedMin: 60,
              speedMax: 140,
              keys: ["fx:cross", "fx:chunk", "fx:shade", "fx:dot"],
            });
            this.spawnCallout(ev.x, ev.y - 10, `+${ev.points}`, theme.accentAlt.css, "12px", 560);
            break;

          case "torpedo_intercept":
            sfx.intercept();
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.accentAlt.int,
              count: 4,
              speedMin: 40,
              speedMax: 95,
              keys: ["fx:plus", "fx:dot"],
            });
            this.spawnCallout(ev.x, ev.y - 8, `+${ev.points}`, theme.accentAlt.css, "11px", 440);
            break;

          case "diver_rescued":
            sfx.diverRescue(ev.carried);
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.warn.int,
              count: 6,
              speedMin: 45,
              speedMax: 95,
              keys: ["fx:plus", "fx:star", "fx:dot"],
            });
            this.spawnCallout(
              ev.x,
              ev.y - 12,
              ev.full ? "6/6 FULL! SURFACE ▲" : `DIVER ${ev.carried}/6`,
              ev.full ? theme.ok.css : theme.warn.css,
              ev.full ? "13px" : "12px",
              ev.full ? 840 : 580
            );
            break;

          case "cargo_full_hint":
            this.spawnCallout(ev.x, ev.y, "CARGO FULL · SURFACE ▲", theme.ok.css, "12px", 680);
            break;

          case "surface_start":
            sfx.surfaceRefill();
            for (let i = 0; i < 4; i += 1) {
              this.spawnBubble(ev.x + (i - 1.5) * 10, ev.y + 4, true);
            }
            if (ev.carried === 0) {
              this.spawnCallout(ev.x, ev.y + 26, "O2 REFILLED", theme.accentAlt.css, "12px", 650);
            } else if (ev.fullHaul) {
              this.spawnCallout(C.CENTER_X, 146, "◆ FULL HAUL ×2 BONUS! ◆", theme.ok.css, "15px", 960);
            } else {
              this.spawnCallout(ev.x, ev.y + 26, `BANKING ${ev.carried} DIVERS`, theme.warn.css, "12px", 700);
            }
            break;

          case "diver_banked":
            sfx.diverBank(ev.index);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            this.spawnCallout(ev.x, ev.y + 20, `+${ev.points}`, ev.fullHaul ? theme.ok.css : theme.warn.css, "12px", 480);
            break;

          case "wave_up":
            sfx.waveUp();
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            this.spawnCallout(
              C.CENTER_X,
              186,
              ev.cutterUnlocked ? `◆ WAVE ${formatWave(ev.wave)} · PATROL CUTTER! ◆` : `◆ WAVE ${formatWave(ev.wave)} · O2 +${ev.o2Bonus} ◆`,
              theme.ok.css,
              "15px",
              1050
            );
            break;

          case "extra_life":
            sfx.extraLife();
            this.spawnCallout(C.CENTER_X, 230, "★ EXTRA SUB +1 ♥ ★", theme.ok.css, "15px", 980);
            break;

          case "low_o2_ping":
            sfx.lowO2(ev.critical);
            break;

          case "life_lost":
            if (ev.reason === "oxygen") {
              sfx.oxygenDepleted();
            } else if (ev.fatal) {
              audio.gameOver();
            } else {
              audio.lifeLost();
            }
            if (!theme.reducedMotion) {
              this.hitStopMs = 65;
              this.cameras.main.shake(125, 0.0045);
            }
            this.subSprite.setTexture("sub:hit");
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.danger.int,
              count: 10,
              speedMin: 60,
              speedMax: 165,
              keys: ["fx:cross", "fx:star", "fx:slash", "fx:bslash"],
            });
            this.spawnCallout(
              ev.x,
              ev.y - 16,
              ev.reason === "oxygen" ? "OXYGEN DEPLETED!" : "HULL BREACH!",
              theme.danger.css,
              "15px",
              900
            );
            break;

          case "game_over":
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            break;

          default:
            break;
        }
      }
    }

    syncConsole(time) {
      const s = this.state;
      const pct = Math.max(0, Math.min(100, Math.round(s.oxygen)));
      const filled = Math.round((pct / 100) * 20);
      const isLow = pct <= C.O2_LOW_THRESHOLD;
      const isCrit = pct <= C.O2_CRITICAL_THRESHOLD;
      const flashLow = isCrit && s.phase === "playing" && !theme.reducedMotion && Math.floor(time / 240) % 2 === 1;

      const block = s.phase === "surfacing" ? "█" : isLow ? "▒" : pct <= 45 ? "▓" : "█";
      const barStr = `[${block.repeat(filled)}${"░".repeat(20 - filled)}]`;
      const valStr = flashLow ? "LOW!" : `${String(pct).padStart(3, " ")}%`;
      const o2Col =
        s.phase === "surfacing"
          ? theme.ok.css
          : isLow
            ? theme.danger.css
            : pct <= 45
              ? theme.warn.css
              : theme.accentAlt.css;
      const o2Key = `${barStr}|${valStr}|${o2Col}`;
      if (o2Key !== this.lastO2Key) {
        this.lastO2Key = o2Key;
        this.o2BarText.setText(barStr).setColor(o2Col);
        this.o2ValText.setText(valStr).setColor(o2Col);
      }

      const n = Math.max(0, Math.min(C.MAX_CARRIED_DIVERS, s.carriedDivers));
      const slots = [];
      for (let i = 0; i < C.MAX_CARRIED_DIVERS; i += 1) {
        slots.push(i < n ? "●" : "○");
      }
      const slotsStr = `[ ${slots.join("  ")} ]`;
      const countStr = `${n}/${C.MAX_CARRIED_DIVERS}`;
      const dCol = n >= C.MAX_CARRIED_DIVERS ? theme.ok.css : n > 0 ? theme.warn.css : theme.muted.css;
      const dKey = `${slotsStr}|${dCol}`;
      if (dKey !== this.lastDiverKey) {
        this.lastDiverKey = dKey;
        this.diverSlotsText.setText(slotsStr).setColor(dCol);
        this.diverCountText.setText(countStr).setColor(dCol);
      }
    }

    syncEntities(time) {
      const frame = Math.floor(time / 160) % 2 === 0 ? "a" : "b";
      const fastFrame = Math.floor(time / 100) % 2 === 0 ? "a" : "b";

      // 1. Enemies (sharks, enemy subs, patrol cutter)
      const seenEn = new Set();
      const seenMuz = new Set();
      for (const e of this.state.enemies) {
        seenEn.add(e.id);
        const side = e.dir > 0 ? "east" : "west";
        let sp = this.enemySprites.get(e.id);

        if (e.kind === "cutter" && e.telegraph > 0) {
          const warnX = e.dir > 0 ? C.VIEW_LEFT + 22 : C.VIEW_RIGHT - 22;
          if (!sp) {
            sp = this.add.image(warnX, C.CUTTER_Y, "fx:cutter_warn").setDisplaySize(32, 22).setDepth(6);
            this.enemySprites.set(e.id, sp);
          } else if (sp.texture.key !== "fx:cutter_warn") {
            sp.setTexture("fx:cutter_warn");
          }
          const a = theme.reducedMotion ? 0.9 : Math.floor(time / 85) % 2 === 0 ? 1 : 0.4;
          sp.setPosition(warnX, C.CUTTER_Y).setDisplaySize(32, 22).setAlpha(a);
          continue;
        }

        let key = `shark:${side}:${frame}`;
        let w = 36;
        let h = 18;
        if (e.kind === "sub") {
          key = `esub:${side}:${frame}`;
          w = 42;
          h = 20;
        } else if (e.kind === "cutter") {
          key = `patrol:${side}`;
          w = 52;
          h = 20;
        }
        if (!sp) {
          sp = this.add.image(e.x, e.y, key).setDisplaySize(w, h).setDepth(5);
          this.enemySprites.set(e.id, sp);
        } else if (sp.texture.key !== key) {
          sp.setTexture(key);
        }
        sp.setPosition(e.x, e.y).setDisplaySize(w, h).setAlpha(1);

        if (e.kind === "sub" && e.muzzleFlash > 0) {
          seenMuz.add(e.id);
          let ms = this.muzzleSprites.get(e.id);
          const mx = e.x + e.dir * 22;
          if (!ms) {
            ms = this.add.image(mx, e.y + 1, "fx:muzzle").setDisplaySize(14, 14).setDepth(6);
            this.muzzleSprites.set(e.id, ms);
          }
          ms.setPosition(mx, e.y + 1).setAlpha(0.95);
        }
      }
      for (const [id, sp] of this.enemySprites.entries()) {
        if (!seenEn.has(id)) {
          sp.destroy();
          this.enemySprites.delete(id);
        }
      }
      for (const [id, sp] of this.muzzleSprites.entries()) {
        if (!seenMuz.has(id)) {
          sp.destroy();
          this.muzzleSprites.delete(id);
        }
      }

      // 2. Divers
      const seenDiv = new Set();
      for (const d of this.state.divers) {
        seenDiv.add(d.id);
        const key = `diver:${d.dir > 0 ? "east" : "west"}:${frame}`;
        let sp = this.diverSprites.get(d.id);
        if (!sp) {
          sp = this.add.image(d.x, d.y, key).setDisplaySize(24, 18).setDepth(5);
          this.diverSprites.set(d.id, sp);
        } else if (sp.texture.key !== key) {
          sp.setTexture(key);
        }
        sp.setPosition(d.x, d.y);
      }
      for (const [id, sp] of this.diverSprites.entries()) {
        if (!seenDiv.has(id)) {
          sp.destroy();
          this.diverSprites.delete(id);
        }
      }

      // 3. Torpedoes
      const syncTorps = (list, map, prefix, w, h) => {
        const seen = new Set();
        for (const t of list) {
          seen.add(t.id);
          const key = `${prefix}:${t.dir > 0 ? "east" : "west"}`;
          let sp = map.get(t.id);
          if (!sp) {
            sp = this.add.image(t.x, t.y, key).setDisplaySize(w, h).setDepth(6);
            map.set(t.id, sp);
          } else if (sp.texture.key !== key) {
            sp.setTexture(key);
          }
          sp.setPosition(t.x, t.y);
        }
        for (const [id, sp] of map.entries()) {
          if (!seen.has(id)) {
            sp.destroy();
            map.delete(id);
          }
        }
      };
      syncTorps(this.state.playerTorpedoes, this.playerTorpSprites, "torp:player", 18, 8);
      syncTorps(this.state.enemyTorpedoes, this.enemyTorpSprites, "torp:enemy", 16, 8);

      // 4. Player Submarine
      const p = this.state.player;
      const side = p.facing > 0 ? "east" : "west";
      if (this.state.phase === "respawn") {
        const blink = Math.floor(time / 90) % 2 === 0;
        this.subSprite.setTexture("sub:hit").setPosition(p.x, p.y).setAlpha(blink ? 0.85 : 0.25);
      } else if (this.state.phase === "game_over") {
        this.subSprite.setTexture("sub:hit").setPosition(p.x, p.y).setAlpha(0.75);
      } else {
        const tex = p.invulnTimer > 0 ? `sub:invuln:${side}` : `sub:${side}:${p.moving ? fastFrame : frame}`;
        if (this.subSprite.texture.key !== tex) this.subSprite.setTexture(tex);
        let alpha = 1;
        if (p.invulnTimer > 0 && p.invulnTimer < 0.55 && !theme.reducedMotion) {
          alpha = Math.floor(time / 65) % 2 === 0 ? 1 : 0.55;
        }
        this.subSprite.setDisplaySize(44, 22).setPosition(p.x, p.y).setAlpha(alpha);
      }

      // 5. Surface Cue Beacon & Low-O2 Frame
      if (this.state.phase === "playing") {
        const lowO2 = this.state.oxygen <= C.O2_LOW_THRESHOLD;
        const fullCargo = this.state.carriedDivers >= C.MAX_CARRIED_DIVERS;
        if (lowO2 || fullCargo) {
          const bKey = lowO2 ? "fx:surface_arrow_warn" : "fx:surface_arrow_ok";
          if (this.surfaceBeacon.texture.key !== bKey) this.surfaceBeacon.setTexture(bKey);
          const pulse = theme.reducedMotion ? 0.88 : 0.65 + 0.35 * Math.sin(time * 0.01);
          this.surfaceBeacon.setVisible(true).setAlpha(pulse);
        } else {
          this.surfaceBeacon.setVisible(false);
        }

        if (lowO2) {
          const frameA = theme.reducedMotion ? 0.4 : 0.28 + 0.26 * Math.sin(time * 0.014);
          this.lowO2Frame.setAlpha(frameA);
        } else {
          this.lowO2Frame.setAlpha(0);
        }
      } else {
        this.surfaceBeacon.setVisible(false);
        this.lowO2Frame.setAlpha(0);
      }
    }

    syncHud() {
      const s = this.state;
      const hearts = s.lives > 0 ? "♥".repeat(s.lives) : "×";
      shell.setHud({
        stage: Logic.modeBadge(s.config, s.wave),
        values: {
          score: formatScore(s.score),
          wave: formatWave(s.wave),
          best: formatScore(s.bestScore),
        },
        tones: {
          score: "ok",
          wave: s.wave >= 4 ? "danger" : "warn",
          best: s.isNewBest ? "ok" : "accent",
        },
        livesText: hearts,
        livesLow: s.phase !== "title" && s.lives <= 1,
        muted: audio.isMuted(),
        phase: s.phase,
      });
    }

    syncOverlay(force = false) {
      const s = this.state;
      const cfgKey = `${s.phase}:${this.titleRow}:${s.config.mode}:${s.config.startLives}:${s.bestScore}`;
      if (!force && cfgKey === this.lastOverlayKey) return;
      this.lastOverlayKey = cfgKey;

      if (s.phase === "playing" || s.phase === "surfacing" || s.phase === "respawn") {
        shell.hideOverlay();
        return;
      }

      if (s.phase === "title") {
        shell.setKeys(TITLE_KEYS);
        shell.showOverlay({
          badge: "HAYATO // ARCADE-05",
          asciiArt: TITLE_ASCII,
          subtitle: "Rescue up to 6 divers, battle sharks & subs, and surface before oxygen runs dry.",
          configRows: [
            {
              label: "MODE",
              focused: this.titleRow === 0,
              options: ["standard", "deep_sea"].map((mId) => ({
                label: Logic.MODES[mId].label,
                active: s.config.mode === mId,
                onClick: () => {
                  this.titleRow = 0;
                  Logic.setConfig(s, {
                    mode: mId,
                    bestScore: HA.storage.getBest(Logic.bestKey({ mode: mId, startLives: s.config.startLives })),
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
                    bestScore: HA.storage.getBest(Logic.bestKey({ mode: s.config.mode, startLives: lv })),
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
              label: "Dive In",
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
          badge: "MISSION HALTED",
          title: "PAUSED",
          stats: [
            ["SCORE", formatScore(s.score), "ok"],
            ["WAVE", `WAVE ${formatWave(s.wave)}`, "warn"],
            ["CARGO", `${s.carriedDivers}/${C.MAX_CARRIED_DIVERS} DIVERS`, "warn"],
            ["OXYGEN", `${Math.round(s.oxygen)}%`, s.oxygen <= C.O2_LOW_THRESHOLD ? "danger" : "accent"],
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
                this.clearSprites();
                Logic.returnToTitle(s);
                this.syncEntities(0);
                this.syncConsole(0);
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
        const badge = s.isNewBest
          ? "★ NEW RECORD"
          : s.lastDeathReason === "oxygen"
            ? "OXYGEN DEPLETED"
            : "HULL DESTROYED";
        shell.showOverlay({
          badge,
          title: "GAME OVER",
          stats: [
            ["FINAL SCORE", formatScore(s.score), s.isNewBest ? "ok" : "warn"],
            ["BEST SCORE", formatScore(s.bestScore), s.isNewBest ? "ok" : "accent"],
            ["WAVE REACHED", `WAVE ${formatWave(s.wave)}`, "warn"],
            ["DIVERS RESCUED", String(s.rescuedTotal), "ok"],
            ["HOSTILES SUNK", String(s.hostilesSunk), "accent"],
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
                this.clearSprites();
                Logic.returnToTitle(s);
                this.syncEntities(0);
                this.syncConsole(0);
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

      // Gently scroll ASCII waterline wave
      if (!theme.reducedMotion && phase !== "paused") {
        this.waveTile.tilePositionX += (delta / 1000) * 16;
      }

      // Title screen config navigation + live ocean attract mode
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
        this.syncConsole(time);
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
        if (phase === "playing" || phase === "surfacing" || phase === "respawn") {
          Logic.pauseGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
          audio.uiTick();
          return;
        }
      }

      if (j.setup && (phase === "paused" || phase === "game_over")) {
        this.clearSprites();
        Logic.returnToTitle(this.state);
        this.syncEntities(time);
        this.syncConsole(time);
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

      // Update floating callouts & subtle bubbles even during brief hit-stop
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

      for (const b of this.bubblePool) {
        if (!b.active) continue;
        b.life += delta;
        if (b.life >= b.maxLife || b.sp.y <= C.SURFACE_Y + 4) {
          b.active = false;
          b.sp.setAlpha(0);
        } else {
          b.sp.y += (b.vy * delta) / 1000;
          b.sp.setAlpha(b.startAlpha * (1 - b.life / b.maxLife));
        }
      }

      if (this.hitStopMs > 0) {
        this.hitStopMs = Math.max(0, this.hitStopMs - delta);
        return;
      }

      if (phase === "playing" || phase === "surfacing" || phase === "respawn") {
        const simInput = {
          axisX: snap.axisX,
          axisY: snap.axisY,
          fire: isFireHeld() || j.action,
          justPressed: j,
        };
        const events = Logic.step(this.state, simInput, delta / 1000);
        if (events.length > 0) {
          this.handleEvents(events);
          this.syncOverlay();
        }

        // Restrained submarine propeller wake bubble (1 every 180ms while moving)
        if (this.state.phase === "playing" && this.state.player.moving) {
          this.bubbleTickMs += delta;
          if (this.bubbleTickMs >= 180) {
            this.bubbleTickMs = 0;
            const tailX = this.state.player.x - this.state.player.facing * 20;
            this.spawnBubble(tailX, this.state.player.y + 1, false);
          }
        }

        this.syncEntities(time);
        this.syncConsole(time);
        this.syncHud();
      }
    }
  }

  HA.fontsReady(350).then(() => {
    const config = HA.createPhaserConfig({
      width: C.WIDTH,
      height: C.HEIGHT,
      parent: "ha-canvas-mount",
      scene: SeaquestScene,
      theme,
    });
    new Phaser.Game(config);
  });
})();
