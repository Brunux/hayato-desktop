/* Seaquest — Phaser 3.90 Cyberdeck Deep Kernel Sub-Shell Renderer (v2)
 *
 * Uses HayatoArcade (`_shared/hayato-arcade.js`) + SeaquestLogic (`logic.js`).
 * Features Active Sonar Pulse (Shift/E/Pad X) slowing enemy torpedoes & locking
 * PID divers, tactical enemy-sub exploit chips ([TWIN], [O2+], [SHD]), Wave
 * Checkpoint Continuation (`continueWave`), top sub0@ring0 + KERNEL_LOG bezel,
 * RING-0..3 depth markers, 3-well Console Bay, and Phaser 3.90 postFX polish.
 */
(() => {
  "use strict";

  const HA = window.HayatoArcade;
  const Logic = window.SeaquestLogic;
  const C = Logic.CONST;

  const PREFS_KEY = "hayato.arcade.seaquest.prefs";
  const UNLOCKED_KEY = "hayato.arcade.seaquest.unlockedWave";

  const TITLE_ASCII = [
    "╔═══ ╔═══ ╔══╗ ╔══╗ ╦  ╦ ╔═══ ╔═══ ══╦══",
    "╚══╗ ╠══  ╠══╣ ║  ║ ║  ║ ╠══  ╚══╗   ║  ",
    "═══╝ ╚═══ ╩  ╩ ╚═╬╝ ╚══╝ ╚═══ ═══╝   ╩  ",
  ].join("\n");

  function loadUnlockedWave() {
    try {
      const n = Number(localStorage.getItem(UNLOCKED_KEY) || "1");
      return Number.isFinite(n) ? Math.max(1, Math.min(C.MAX_START_WAVE, Math.floor(n))) : 1;
    } catch (_) {
      return 1;
    }
  }

  function saveUnlockedWave(wave) {
    const clean = Math.max(1, Math.min(C.MAX_START_WAVE, Math.floor(Number(wave) || 1)));
    try {
      localStorage.setItem(UNLOCKED_KEY, String(clean));
    } catch (_) {
      /* ignore */
    }
    return clean;
  }

  function loadPrefs() {
    const unlocked = loadUnlockedWave();
    try {
      const raw = JSON.parse(localStorage.getItem(PREFS_KEY) || "{}");
      return {
        mode: Logic.MODES[raw.mode] ? raw.mode : "standard",
        startLives: Logic.LIVES_OPTIONS.includes(raw.startLives) ? raw.startLives : 3,
        startWave: Math.max(1, Math.min(unlocked, Math.floor(Number(raw.startWave) || 1))),
      };
    } catch (_) {
      return { mode: "standard", startLives: 3, startWave: 1 };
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

  function rgbaCss(col, alpha) {
    return `rgba(${col.rgb.r}, ${col.rgb.g}, ${col.rgb.b}, ${alpha})`;
  }

  const theme = HA.resolveTheme();
  const audio = HA.createAudio();
  const input = HA.createInput(audio);

  // Track held Fire key (Space/Enter), Sonar key (Shift/E), and Game Over `N` key (zero Alt bindings!)
  const fireKeysHeld = new Set();
  let sonarQueued = false;
  let newRunQueued = false;
  let prevPadX = false;

  window.addEventListener("keydown", (e) => {
    if (e.altKey || e.metaKey || e.ctrlKey) return;
    if (e.code === "Space" || e.code === "Enter") {
      fireKeysHeld.add(e.code);
    } else if ((e.code === "ShiftLeft" || e.code === "ShiftRight" || e.code === "KeyE") && !e.repeat) {
      e.preventDefault();
      audio.unlock();
      sonarQueued = true;
    } else if (e.code === "KeyN" && !e.repeat) {
      if (activeScene && activeScene.state.phase === "game_over") {
        e.preventDefault();
        newRunQueued = true;
      }
    }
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

  function pollSonarInput() {
    let triggered = sonarQueued;
    sonarQueued = false;
    let padXDown = false;
    if (navigator.getGamepads) {
      const pads = navigator.getGamepads();
      for (let i = 0; i < pads.length; i += 1) {
        const pad = pads[i];
        if (pad && pad.buttons && pad.buttons[2] && pad.buttons[2].pressed) {
          padXDown = true;
          break;
        }
      }
    }
    if (padXDown && !prevPadX) {
      audio.unlock();
      triggered = true;
    }
    prevPadX = padXDown;
    return triggered;
  }

  const sfx = {
    torpedo(twin = false) {
      audio.tone({ wave: "square", freq: twin ? 620 : 520, freqEnd: twin ? 290 : 240, duration: 0.065, gain: 0.32 });
      if (twin) {
        audio.tone({ wave: "triangle", freq: 780, freqEnd: 360, duration: 0.055, gain: 0.22, delay: 0.015 });
      }
    },
    sonar() {
      audio.tone({ wave: "sine", freq: 1180, freqEnd: 940, duration: 0.16, gain: 0.44 });
      audio.tone({ wave: "sine", freq: 1180, freqEnd: 880, duration: 0.14, gain: 0.22, delay: 0.17 });
    },
    dropSpawn() {
      audio.tone({ wave: "triangle", freq: 620, freqEnd: 860, duration: 0.07, gain: 0.26 });
    },
    dropCollect(kind) {
      if (kind === "o2") {
        audio.tone({ wave: "sine", freq: 420, freqEnd: 880, duration: 0.14, gain: 0.48 });
      } else if (kind === "shd") {
        const notes = [440, 587.33, 880];
        notes.forEach((f, i) => audio.tone({ wave: "triangle", freq: f, duration: 0.08, gain: 0.5, delay: i * 0.045 }));
      } else {
        audio.tone({ wave: "square", freq: 520, freqEnd: 780, duration: 0.08, gain: 0.36 });
        audio.tone({ wave: "triangle", freq: 780, freqEnd: 1046.5, duration: 0.1, gain: 0.44, delay: 0.06 });
      }
    },
    shieldBreak() {
      audio.tone({ wave: "sawtooth", freq: 580, freqEnd: 180, duration: 0.18, gain: 0.52 });
      audio.tone({ wave: "triangle", freq: 440, freqEnd: 880, duration: 0.14, gain: 0.36, delay: 0.04 });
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
      chassisFill: t.mix(t.bg, t.surface, L ? 0.34 : 0.44),
      topBarFill: t.mix(t.bg, t.surface, L ? 0.48 : 0.62),
      skyFill: t.mix(t.bg, t.surfaceAlt, L ? 0.34 : 0.44),
      skyHorizon: t.mix(t.bg, t.accentAlt, L ? 0.08 : 0.13),
      bands: [
        t.mix(t.bg, t.accentAlt, L ? 0.03 : 0.12),
        t.mix(t.bg, t.info, L ? 0.06 : 0.08),
        t.mix(t.bg, t.info, L ? 0.09 : 0.04),
        L ? t.mix(t.bg, t.info, 0.12) : t.bg,
      ],
      subFill: t.mix(t.bg, t.ok, L ? 0.12 : 0.24),
      subTower: t.mix(t.bg, t.accentAlt, L ? 0.12 : 0.24),
      shieldFill: t.mix(t.bg, t.accentAlt, L ? 0.1 : 0.16),
      diverFill: t.mix(t.bg, t.warn, L ? 0.12 : 0.24),
      hostileFill: t.mix(t.bg, t.danger, L ? 0.1 : 0.26),
      patrolBridge: t.mix(t.bg, t.warn, L ? 0.1 : 0.2),
      torpFill: t.mix(t.bg, t.accentAlt, L ? 0.12 : 0.22),
      twinFill: t.mix(t.bg, t.accent, L ? 0.14 : 0.28),
      chipTwinFill: t.mix(t.bg, t.accent, L ? 0.14 : 0.26),
      chipO2Fill: t.mix(t.bg, t.accentAlt, L ? 0.14 : 0.26),
      chipShdFill: t.mix(t.bg, t.ok, L ? 0.14 : 0.26),
    };
  }

  const pal = deriveOceanPalette(theme);

  const TITLE_KEYS = [
    { key: "↑/↓", label: "Row" },
    { key: "←/→", label: "Pick" },
    { key: "Space", label: "Dive" },
    { key: "M", label: "Sound", optional: true },
  ];
  const PLAY_KEYS = [
    { key: "WASD/Arrows", label: "Dive" },
    { key: "Space", label: "Fire" },
    { key: "Shift/E", label: "Sonar" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
  ];

  const initPrefs = loadPrefs();
  const initBest = HA.storage.getBest(Logic.bestKey(initPrefs));

  const shell = HA.createShell({
    title: "DEEP KERNEL",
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

  function drawChipOctagon(ctx, x, y, w, h, cut = 4) {
    ctx.beginPath();
    ctx.moveTo(x + cut, y);
    ctx.lineTo(x + w - cut, y);
    ctx.lineTo(x + w, y + cut);
    ctx.lineTo(x + w, y + h - cut);
    ctx.lineTo(x + w - cut, y + h);
    ctx.lineTo(x + cut, y + h);
    ctx.lineTo(x, y + h - cut);
    ctx.lineTo(x, y + cut);
    ctx.closePath();
  }

  function bakeAllTextures(scene) {
    const { bakeCanvasTexture, drawRoundedRect, stampGlyphRow, bakeSparkBank } = HA.ascii;

    // 1. Upgraded Cyberdeck Deep-Kernel Ocean Backdrop + 3-Well Console Bay (`bg:ocean`, 960x580)
    bakeCanvasTexture(scene, "bg:ocean", C.WIDTH, C.HEIGHT, (ctx) => {
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(0, 0, C.WIDTH, C.HEIGHT);

      // Outer chassis rim
      ctx.fillStyle = pal.chassisFill.css;
      drawRoundedRect(ctx, 10, 8, C.WIDTH - 20, C.HEIGHT - 16, 6);
      ctx.fill();

      const innerW = C.VIEW_RIGHT - C.VIEW_LEFT; // 912

      // Top Terminal Bezel Strip (y = 24..46)
      ctx.fillStyle = pal.topBarFill.css;
      ctx.fillRect(C.VIEW_LEFT, C.SKY_TOP, innerW, 22);
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.globalAlpha = 0.32;
      ctx.lineWidth = 0.8;
      ctx.beginPath();
      ctx.moveTo(C.VIEW_LEFT, 45.5);
      ctx.lineTo(C.VIEW_RIGHT, 45.5);
      ctx.stroke();
      ctx.strokeStyle = theme.border.css;
      ctx.globalAlpha = 0.65;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(C.VIEW_LEFT, 46.5);
      ctx.lineTo(C.VIEW_RIGHT, 46.5);
      ctx.stroke();
      ctx.globalAlpha = 1;

      ctx.save();
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.textAlign = "left";
      ctx.fillStyle = theme.ok.css;
      ctx.fillText("sub0@ring0", 34, 35);
      ctx.fillStyle = theme.muted.css;
      ctx.fillText(":", 96, 35);
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("~/abyss$", 103, 35);
      ctx.textAlign = "right";
      ctx.fillStyle = theme.accentAlt.css;
      ctx.globalAlpha = theme.isLight ? 0.92 : 0.82;
      ctx.fillText("[ RING-0 // 000M · AIR ]", 926, 35);
      ctx.restore();

      // Sky / Surface Air Band (y = 46..104)
      ctx.fillStyle = pal.skyFill.css;
      ctx.fillRect(C.VIEW_LEFT, 46, innerW, 32);
      ctx.fillStyle = pal.skyHorizon.css;
      ctx.globalAlpha = 0.55;
      ctx.fillRect(C.VIEW_LEFT, 78, innerW, 26);
      ctx.globalAlpha = 1;

      // Subtle radar ruler ticks below top terminal bezel
      ctx.strokeStyle = theme.border.css;
      ctx.globalAlpha = 0.28;
      ctx.lineWidth = 1;
      ctx.beginPath();
      for (let x = 48; x <= 912; x += 48) {
        ctx.moveTo(x, 47);
        ctx.lineTo(x, 51);
      }
      ctx.stroke();
      ctx.globalAlpha = 1;

      // 4 Graduated Underwater Depth Bands (y = 104..484, 95px each)
      for (let i = 0; i < 4; i += 1) {
        ctx.fillStyle = pal.bands[i].css;
        ctx.fillRect(C.VIEW_LEFT, C.OCEAN_TOP + i * 95, innerW, 95);
      }

      // Sparse sonar lattice dots + center axis crosshair pips
      ctx.fillStyle = theme.gridDot.css;
      ctx.globalAlpha = theme.isLight ? 0.46 : 0.34;
      for (const ly of Logic.LANE_YS) {
        for (let x = 96; x <= 816; x += 80) {
          ctx.fillRect(x - 1, ly - 1, 2, 2);
        }
      }
      ctx.font = `700 8px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.border.css;
      ctx.globalAlpha = 0.25;
      for (const ly of Logic.LANE_YS) {
        ctx.fillText("┼", C.CENTER_X, ly);
      }
      ctx.globalAlpha = 1;

      // Dashed depth dividers
      ctx.save();
      ctx.strokeStyle = theme.border.css;
      ctx.globalAlpha = theme.isLight ? 0.34 : 0.24;
      ctx.lineWidth = 1;
      ctx.setLineDash([4, 12]);
      for (const dy of [199, 294, 389]) {
        ctx.beginPath();
        ctx.moveTo(36, dy);
        ctx.lineTo(828, dy);
        ctx.stroke();
      }
      ctx.restore();

      // Left gutter markers & hex ring tags
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.border.css;
      ctx.globalAlpha = 0.5;
      for (const dy of [199, 294, 389]) {
        ctx.fillText("├", 30, dy);
      }
      ctx.save();
      ctx.font = `700 8px ${HA.FONT_STACK}`;
      ctx.textAlign = "left";
      ctx.fillStyle = theme.muted.css;
      ctx.globalAlpha = theme.isLight ? 0.45 : 0.3;
      const hexTags = ["0x00", "0x10", "0x20", "0x30"];
      for (let i = 0; i < 4; i += 1) {
        ctx.fillText(hexTags[i], 34, Logic.LANE_YS[i]);
      }
      ctx.restore();

      // Right-Gutter Ring Depth Markers (columnar aligned)
      const ringLabels = ["RING-0  -25M", "RING-1  -50M", "RING-2  -75M", "RING-3 -100M"];
      ctx.save();
      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.textAlign = "left";
      for (let i = 0; i < 4; i += 1) {
        ctx.fillStyle = theme.border.css;
        ctx.globalAlpha = 0.62;
        ctx.fillText("┤", 834, Logic.LANE_YS[i]);
        ctx.fillStyle = theme.muted.css;
        ctx.globalAlpha = theme.isLight ? 0.8 : 0.64;
        ctx.fillText(ringLabels[i], 844, Logic.LANE_YS[i]);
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

      // 3-Well Submarine Instrument Console Bay (y = 484..556)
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

      const drawWell = (x, w, cornerCol, title) => {
        ctx.fillStyle = theme.bg.css;
        drawRoundedRect(ctx, x, 494, w, 52, 4);
        ctx.fill();
        ctx.strokeStyle = theme.border.css;
        ctx.lineWidth = 1.4;
        drawRoundedRect(ctx, x, 494, w, 52, 4);
        ctx.stroke();

        ctx.font = `700 10px ${HA.FONT_STACK}`;
        ctx.fillStyle = cornerCol.css;
        ctx.globalAlpha = 0.7;
        ctx.fillText("┌", x + 5, 501);
        ctx.fillText("┐", x + w - 5, 501);
        ctx.fillText("└", x + 5, 539);
        ctx.fillText("┘", x + w - 5, 539);
        ctx.globalAlpha = 1;

        ctx.save();
        ctx.textAlign = "left";
        ctx.font = `800 11px ${HA.FONT_STACK}`;
        ctx.fillStyle = cornerCol.css;
        ctx.fillText(title, x + 12, 507);
        ctx.restore();
      };

      drawWell(34, 312, theme.accentAlt, "O2 BUFFER");
      drawWell(356, 288, theme.warn, "PID BAY");
      drawWell(654, 272, theme.ok, "SONAR");

      ctx.save();
      ctx.textAlign = "left";
      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.muted.css;
      ctx.fillText("MODS", 666, 530);
      ctx.restore();

      // Outer bezel, corner rivets & L-brackets
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      drawRoundedRect(ctx, 10, 8, C.WIDTH - 20, C.HEIGHT - 16, 6);
      ctx.stroke();
      ctx.lineWidth = 1.8;
      ctx.strokeRect(C.VIEW_LEFT, C.SKY_TOP, innerW, C.BAY_BOTTOM - C.SKY_TOP);

      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("◆", 17, 15);
      ctx.fillText("◆", 943, 15);
      ctx.fillText("◆", 17, 565);
      ctx.fillText("◆", 943, 565);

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

    // 3. Player Submarine + Kernel Hull Shield (`sub:shield`, 56x34)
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

      ctx.fillStyle = pal.subTower.css;
      drawRoundedRect(ctx, towerX, 2, 12, 6, 2);
      ctx.fill();
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 1.4;
      drawRoundedRect(ctx, towerX, 2, 12, 6, 2);
      ctx.stroke();
      stampGlyphRow(ctx, "╭▀╮", towerX, 5, 4, 8, theme.accentAlt.css, 800, null, 0);

      ctx.fillStyle = pal.subFill.css;
      drawRoundedRect(ctx, hullX, 7, 32, 13, 6);
      ctx.fill();
      ctx.strokeStyle = theme.ok.css;
      ctx.lineWidth = pal.strokeW;
      drawRoundedRect(ctx, hullX, 7, 32, 13, 6);
      ctx.stroke();

      ctx.font = `800 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = (frame === "a" ? theme.warn : theme.accentAlt).css;
      ctx.fillText(frame === "a" ? "▒" : "░", east ? 4 : 40, 13.5);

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

    bakeCanvasTexture(scene, "sub:shield", 56, 34, (ctx) => {
      drawChipOctagon(ctx, 3, 3, 50, 28, 7);
      ctx.fillStyle = rgbaCss(theme.accentAlt, theme.isLight ? 0.14 : 0.16);
      ctx.fill();

      ctx.save();
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = theme.isLight ? 2.0 : 1.6;
      ctx.setLineDash([8, 4]);
      drawChipOctagon(ctx, 3, 3, 50, 28, 7);
      ctx.stroke();
      ctx.restore();

      ctx.strokeStyle = theme.ok.css;
      ctx.globalAlpha = 0.6;
      ctx.lineWidth = 0.9;
      drawChipOctagon(ctx, 6, 6, 44, 22, 5);
      ctx.stroke();
      ctx.globalAlpha = 1;

      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("╭", 7, 7);
      ctx.fillText("╮", 49, 7);
      ctx.fillText("╰", 7, 27);
      ctx.fillText("╯", 49, 27);
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("◆", 28, 3.5);
      ctx.fillText("◆", 28, 30.5);
    });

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

    // 4. Rescue Divers (`diver:east/west:a/b`, 24x18) + Sonar PID Lock Reticle (`fx:diver_ping`, 40x34)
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

    bakeCanvasTexture(scene, "fx:diver_ping", 40, 34, (ctx) => {
      ctx.save();
      ctx.strokeStyle = theme.warn.css;
      ctx.lineWidth = 1.2;
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      ctx.ellipse(20, 17, 15, 11, 0, 0, Math.PI * 2);
      ctx.stroke();
      ctx.restore();

      ctx.font = `800 11px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("┌", 6, 7);
      ctx.fillText("┐", 34, 7);
      ctx.fillText("└", 6, 28);
      ctx.fillText("┘", 34, 28);

      ctx.fillStyle = theme.bg.css;
      drawRoundedRect(ctx, 11, 0, 18, 8, 2);
      ctx.fill();
      ctx.font = `800 7px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ok.css;
      ctx.fillText("PID", 20, 4.5);
    });

    // 5. Cyber-Stencil Shark (`shark:east/west:a/b`, 36x18)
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
                    { ch: ">", col: theme.ink },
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
                    { ch: "<", col: theme.ink },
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

    // 6. Cyber-Stencil Enemy Sub (`esub:east/west:a/b`, 42x20)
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

          ctx.save();
          ctx.strokeStyle = theme.warn.css;
          ctx.globalAlpha = 0.75;
          ctx.lineWidth = 0.9;
          ctx.setLineDash([4, 3]);
          ctx.beginPath();
          ctx.moveTo(8, 8.8);
          ctx.lineTo(34, 8.8);
          ctx.stroke();
          ctx.restore();

          ctx.font = `800 9px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.danger.css;
          ctx.fillText(frame === "a" ? "░" : "▒", dir > 0 ? 2.5 : 39.5, 13);

          const midCh = frame === "a" ? "◆" : "◉";
          const midCol = frame === "a" ? theme.warn : theme.ink;
          const row =
            dir > 0
              ? [
                  { ch: "║", col: theme.danger },
                  { ch: "▓", col: theme.danger },
                  { ch: midCh, col: midCol },
                  { ch: "▓", col: theme.danger },
                  { ch: "►", col: theme.warn },
                ]
              : [
                  { ch: "◄", col: theme.warn },
                  { ch: "▓", col: theme.danger },
                  { ch: midCh, col: midCol },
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

    // 8. Chamfered Silicon Tactical Drop Chips (`chip:twin`, `chip:o2`, `chip:shd`, 44x22)
    const bakeChip = (key, label, fillCol, roleCol, pipCh) => {
      bakeCanvasTexture(scene, key, 44, 22, (ctx) => {
        drawChipOctagon(ctx, 2, 2, 40, 18, 4);
        ctx.fillStyle = fillCol.css;
        ctx.fill();
        ctx.strokeStyle = roleCol.css;
        ctx.lineWidth = pal.strokeW;
        drawChipOctagon(ctx, 2, 2, 40, 18, 4);
        ctx.stroke();

        ctx.fillStyle = roleCol.css;
        for (const px of [14, 22, 30]) {
          ctx.fillRect(px - 1, 0, 2, 2);
          ctx.fillRect(px - 1, 20, 2, 2);
        }
        ctx.font = `800 9px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText(label, 22, 11.5);
        ctx.font = `800 6px ${HA.FONT_STACK}`;
        ctx.fillStyle = roleCol.css;
        ctx.fillText(pipCh, 22, 5);
      });
    };
    bakeChip("chip:twin", "[TWIN]", pal.chipTwinFill, theme.accent, "═");
    bakeChip("chip:o2", "[O2+]", pal.chipO2Fill, theme.accentAlt, "○");
    bakeChip("chip:shd", "[SHD]", pal.chipShdFill, theme.ok, "◆");

    // 9. Projectiles (standard, [TWIN] dual-core, enemy) & Zero-Hex Bubbles/FX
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

      bakeCanvasTexture(scene, `torp:twin:${side}`, 20, 10, (ctx) => {
        ctx.fillStyle = pal.twinFill.css;
        drawRoundedRect(ctx, 1, 1, 18, 8, 4);
        ctx.fill();
        ctx.strokeStyle = theme.accent.css;
        ctx.lineWidth = 1.2;
        drawRoundedRect(ctx, 1, 1, 18, 8, 4);
        ctx.stroke();
        ctx.font = `800 10px ${HA.FONT_STACK}`;
        if (dir > 0) {
          ctx.fillStyle = theme.accent.css;
          ctx.fillText("═", 4.5, 5.5);
          ctx.fillStyle = theme.accentAlt.css;
          ctx.fillText("◆", 10, 5.5);
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("►", 15.5, 5.5);
        } else {
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("◄", 4.5, 5.5);
          ctx.fillStyle = theme.accentAlt.css;
          ctx.fillText("◆", 10, 5.5);
          ctx.fillStyle = theme.accent.css;
          ctx.fillText("═", 15.5, 5.5);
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

    // Zero raw hex bubbles baked directly in theme.accentAlt
    bakeCanvasTexture(scene, "fx:bubble", 8, 8, (ctx) => {
      ctx.font = `700 8px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("○", 4, 4.5);
    });

    bakeCanvasTexture(scene, "fx:bubble_sm", 8, 8, (ctx) => {
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("·", 4, 4.5);
    });

    bakeCanvasTexture(scene, "fx:sonar_wash", C.VIEW_RIGHT - C.VIEW_LEFT, C.OCEAN_BOTTOM - C.OCEAN_TOP, (ctx, w, h) => {
      ctx.fillStyle = rgbaCss(theme.accentAlt, theme.isLight ? 0.06 : 0.08);
      ctx.fillRect(0, 0, w, h);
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
      const unlocked = loadUnlockedWave();
      this.state = Logic.createInitialState({
        mode: prefs.mode,
        startLives: prefs.startLives,
        unlockedWave: unlocked,
        startWave: prefs.startWave,
        bestScore: HA.storage.getBest(Logic.bestKey(prefs)),
        seed: (Date.now() ^ 0x53454151) >>> 0,
      });

      this.titleRow = 0; // 0 = MODE, 1 = LIVES, 2 = START WAVE
      this.lastOverlayKey = "";
      this.hitStopMs = 0;
      this.bubbleTickMs = 0;

      this.enemySprites = new Map();
      this.muzzleSprites = new Map();
      this.diverSprites = new Map();
      this.diverPingSprites = new Map();
      this.dropSprites = new Map();
      this.playerTorpSprites = new Map();
      this.enemyTorpSprites = new Map();
      this.bubblePool = [];
      this.bubbleCursor = 0;
      this.popupPool = [];

      this.lastO2Key = "";
      this.lastDiverKey = "";
      this.lastSonarKey = "";
      this.lastModsKey = "";
      this.lastFooterKey = "";
      this.subGlow = null;
    }

    create() {
      activeScene = this;
      bakeAllTextures(this);

      // Phaser 3.90 WebGL bloom + vignette atmosphere
      HA.fx.applyCameraAtmosphere(this, theme, { bloomStrength: 1.06, bloomBlur: 0.85, vignetteStrength: 0.16 });

      // Static ocean backdrop + 3-well console bay
      this.add.image(C.CENTER_X, C.CENTER_Y, "bg:ocean").setDisplaySize(C.WIDTH, C.HEIGHT).setDepth(0);

      // Subtle cyan sonar wash during active Sonar Slow
      this.sonarWash = this.add
        .image(C.CENTER_X, (C.OCEAN_TOP + C.OCEAN_BOTTOM) * 0.5, "fx:sonar_wash")
        .setDisplaySize(C.VIEW_RIGHT - C.VIEW_LEFT, C.OCEAN_BOTTOM - C.OCEAN_TOP)
        .setAlpha(0)
        .setDepth(1);

      // Animated waterline ASCII wave tile
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      this.waveTile = this.add
        .tileSprite(C.CENTER_X, 103, C.VIEW_RIGHT - C.VIEW_LEFT, 12, "fx:wave_tile")
        .setTileScale(1 / dpr, 1 / dpr)
        .setDepth(2);

      // Restrained bubble wake pool (8 sprites max, baked in theme.accentAlt)
      for (let i = 0; i < 8; i += 1) {
        const sp = this.add.image(-100, -100, "fx:bubble_sm").setDisplaySize(8, 8).setAlpha(0).setDepth(3);
        this.bubblePool.push({ sp, active: false, life: 0, maxLife: 620, vy: -24, startAlpha: 0.45 });
      }

      // Player Submarine + Kernel Hull Shield overlay (Focal PostFX #1)
      this.subSprite = this.add.image(this.state.player.x, this.state.player.y, "sub:east:a").setDisplaySize(44, 22).setDepth(7);
      this.subGlow = HA.fx.applySpriteGlow(this, this.subSprite, theme.ok.int, theme, 1.8, 7);
      this.shieldSprite = this.add
        .image(this.state.player.x, this.state.player.y, "sub:shield")
        .setDisplaySize(56, 34)
        .setDepth(8)
        .setVisible(false);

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

      // Top Bezel Live KERNEL_LOG + 3-Well Instrument Console Texts
      const textRes = Math.min(window.devicePixelRatio || 1, 2);

      this.kernelLogText = this.add
        .text(166, 35, "> KERNEL_LOG: sub0 online · sweep ring0-ring3", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.muted.css,
          resolution: textRes,
        })
        .setOrigin(0, 0.5)
        .setDepth(8);

      // Well 1: O2 Buffer
      this.o2ValText = this.add
        .text(336, 507, "100%", {
          fontFamily: HA.FONT_STACK,
          fontSize: "11px",
          fontStyle: "bold",
          color: theme.accentAlt.css,
          resolution: textRes,
        })
        .setOrigin(1, 0.5)
        .setDepth(8);
      this.o2BarText = this.add
        .text(190, 530, "", {
          fontFamily: HA.FONT_STACK,
          fontSize: "12px",
          fontStyle: "bold",
          color: theme.accentAlt.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(8);

      // Well 2: 6-PID Bay
      this.diverCountText = this.add
        .text(634, 507, "0/6", {
          fontFamily: HA.FONT_STACK,
          fontSize: "11px",
          fontStyle: "bold",
          color: theme.warn.css,
          resolution: textRes,
        })
        .setOrigin(1, 0.5)
        .setDepth(8);
      this.diverSlotsText = this.add
        .text(500, 530, "", {
          fontFamily: HA.FONT_STACK,
          fontSize: "14px",
          fontStyle: "bold",
          color: theme.warn.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(8);

      // Well 3: Sonar & Active Mod Chips
      this.sonarBarText = this.add
        .text(916, 507, "[████████] [E]", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.ok.css,
          resolution: textRes,
        })
        .setOrigin(1, 0.5)
        .setDepth(8);
      this.twinChipText = this.add
        .text(764, 530, "[TWIN ---]", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.muted.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(8);
      this.shdChipText = this.add
        .text(868, 530, "[SHD --]", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.muted.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(8);

      // Bottom chassis contextual status line (y = 567)
      this.footerStatusText = this.add
        .text(C.CENTER_X, 567, "SHIFT/E: SONAR · SPACE: FIRE · SURFACE AT 6/6 PIDS", {
          fontFamily: HA.FONT_STACK,
          fontSize: "9px",
          fontStyle: "bold",
          color: theme.muted.css,
          resolution: textRes,
        })
        .setOrigin(0.5)
        .setDepth(8);

      // Pooled floating ASCII callouts (12 Text objects)
      for (let i = 0; i < 12; i += 1) {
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

      // Shared Additive Phaser 3.90 spark emitter
      this.sparkEmitter = this.add
        .particles(0, 0, "fx:star", {
          speed: { min: 45, max: 145 },
          angle: { min: 0, max: 360 },
          gravityY: 0,
          lifespan: { min: 220, max: 360 },
          alpha: { start: 1, end: 0 },
          scale: { start: 0.62, end: 0.25 },
          emitting: false,
        })
        .setDepth(10);
      HA.fx.applySparkBlend(this.sparkEmitter, theme);

      // Subtle CRT scanlines
      HA.fx.createScanlineOverlay(this, C.WIDTH, C.HEIGHT, theme, 40);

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

    setKernelLog(msg, role = theme.muted) {
      if (this.kernelLogText) {
        this.kernelLogText.setText(`> KERNEL_LOG: ${msg}`).setColor(role.css);
      }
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

    clearSprites() {
      for (const map of [
        this.enemySprites,
        this.muzzleSprites,
        this.diverSprites,
        this.diverPingSprites,
        this.dropSprites,
        this.playerTorpSprites,
        this.enemyTorpSprites,
      ]) {
        for (const sp of map.values()) this.destroySpriteSafely(sp);
        map.clear();
      }
      for (const b of this.bubblePool) {
        b.active = false;
        b.sp.setAlpha(0);
      }
    }

    startNewRun(overrideWave = null) {
      savePrefs(this.state.config);
      this.state.bestScore = HA.storage.getBest(Logic.bestKey(this.state.config));
      this.clearSprites();
      Logic.startRun(this.state, overrideWave);
      this.sonarWash.setAlpha(0);
      this.setKernelLog(`mount /dev/sub0 --wave=${formatWave(this.state.wave)}`, theme.ok);
      shell.setKeys(PLAY_KEYS);
      this.syncEntities(0);
      this.syncConsole(0);
      this.syncOverlay(true);
      this.syncHud();
      audio.uiTick();
    }

    continueCurrentWave() {
      this.clearSprites();
      Logic.continueWave(this.state);
      this.sonarWash.setAlpha(0);
      this.setKernelLog(`checkpoint :: wave=${formatWave(this.state.wave)} score=${formatScore(this.state.score)}`, theme.accentAlt);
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
      } else if (row === 2) {
        const maxW = Math.max(1, this.state.unlockedWave);
        const nextW = ((cfg.startWave - 1 + delta + maxW) % maxW) + 1;
        Logic.setConfig(this.state, { startWave: nextW });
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
            sfx.torpedo(ev.twin);
            if (ev.twin) {
              this.emitSparks(ev.x, ev.y, {
                angleMin: ev.dir > 0 ? -24 : 156,
                angleMax: ev.dir > 0 ? 24 : 204,
                speedMin: 110,
                speedMax: 210,
                colorInt: theme.accent.int,
                count: 4,
                keys: ["fx:plus", "fx:dot"],
              });
            }
            break;

          case "sonar_pulse":
            sfx.sonar();
            this.setKernelLog(
              `[SONAR] ping :: ${ev.diversPinged} PIDs · ${ev.torpsSlowed} torps 0.5x`,
              theme.accentAlt
            );
            HA.fx.spawnRing(this, ev.x, ev.y, theme.accentAlt.int, {
              startR: 16,
              endR: ev.radius || 320,
              duration: 480,
              lineWidth: 2.6,
              depth: 9,
              theme,
            });
            HA.fx.spawnRing(this, ev.x, ev.y, theme.ink.int, {
              startR: 8,
              endR: 54,
              duration: 200,
              lineWidth: 1.8,
              depth: 9,
              theme,
            });
            if (!theme.reducedMotion) {
              this.time.delayedCall(85, () => {
                HA.fx.spawnRing(this, ev.x, ev.y, theme.ok.int, {
                  startR: 12,
                  endR: Math.round((ev.radius || 320) * 0.78),
                  duration: 420,
                  lineWidth: 1.5,
                  depth: 9,
                  theme,
                });
              });
            }
            HA.fx.cameraPunch(this, 1.014, 100, theme);
            HA.fx.cameraFlash(this, theme.accentAlt, 65, theme);
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.accentAlt.int,
              count: 8,
              speedMin: 90,
              speedMax: 190,
              keys: ["fx:dot", "fx:plus"],
            });
            for (const d of this.state.divers) {
              this.spawnCallout(d.x, d.y - 16, "PID LOCK", theme.warn.css, "10px", 520);
            }
            break;

          case "drop_spawn": {
            sfx.dropSpawn();
            const tag = ev.kind === "twin" ? "[TWIN]" : ev.kind === "o2" ? "[O2+]" : "[SHD]";
            const col = ev.kind === "twin" ? theme.accent : ev.kind === "o2" ? theme.accentAlt : theme.ok;
            this.setKernelLog(`exploit dropped :: ${tag}`, col);
            HA.fx.spawnRing(this, ev.x, ev.y, col.int, { startR: 6, endR: 38, duration: 220, depth: 8, theme });
            break;
          }

          case "drop_collect":
            sfx.dropCollect(ev.kind);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            if (ev.kind === "twin") {
              HA.fx.spawnRing(this, ev.x, ev.y, theme.accent.int, { startR: 10, endR: 64, duration: 240, depth: 9, theme });
              HA.fx.cameraPunch(this, 1.018, 95, theme);
              this.emitSparks(ev.x, ev.y, { colorInt: theme.accent.int, count: 10, keys: ["fx:star", "fx:plus", "fx:chunk"] });
              this.spawnCallout(ev.x, ev.y - 14, "[TWIN] DUAL-CORE 10s", theme.accent.css, "13px", 760);
              this.setKernelLog("[TWIN] dual-core torpedoes online", theme.accent);
            } else if (ev.kind === "o2") {
              HA.fx.spawnRing(this, ev.x, ev.y, theme.accentAlt.int, { startR: 10, endR: 72, duration: 280, depth: 9, theme });
              HA.fx.cameraFlash(this, theme.accentAlt, 60, theme);
              for (let i = 0; i < 5; i += 1) {
                this.spawnBubble(ev.x + (i - 2) * 8, ev.y, true);
              }
              this.emitSparks(ev.x, ev.y, {
                angleMin: 245,
                angleMax: 295,
                speedMin: 60,
                speedMax: 135,
                colorInt: theme.accentAlt.int,
                count: 8,
                keys: ["fx:dot", "fx:plus"],
              });
              this.spawnCallout(ev.x, ev.y - 14, `[O2+] +${ev.refilled}% BUFFER`, theme.accentAlt.css, "13px", 740);
              this.setKernelLog(`[O2+] +${ev.refilled}% buffer -> ${ev.oxygen}%`, theme.accentAlt);
            } else {
              HA.fx.spawnRing(this, ev.x, ev.y, theme.ok.int, { startR: 34, endR: 12, duration: 220, depth: 9, theme });
              this.emitSparks(ev.x, ev.y, { colorInt: theme.ok.int, count: 10, keys: ["fx:star", "fx:plus"] });
              const lbl = ev.overcharge ? `[SHD] OVERCHARGE +${ev.points}` : "[SHD] HULL RING ARMED";
              this.spawnCallout(ev.x, ev.y - 14, lbl, theme.ok.css, "13px", 760);
              this.setKernelLog(ev.overcharge ? `[SHD] overcharge +${ev.points}` : "[SHD] kernel hull ring armed", theme.ok);
            }
            break;

          case "shield_break":
            sfx.shieldBreak();
            if (!theme.reducedMotion) this.hitStopMs = 42;
            HA.fx.spawnRing(this, ev.x, ev.y, theme.accentAlt.int, {
              startR: 18,
              endR: ev.radius || C.SHD_SHOCKWAVE_RADIUS,
              duration: 320,
              lineWidth: 3.0,
              depth: 10,
              theme,
            });
            HA.fx.spawnRing(this, ev.x, ev.y, theme.ok.int, {
              startR: 12,
              endR: 74,
              duration: 220,
              lineWidth: 2.0,
              depth: 10,
              theme,
            });
            HA.fx.cameraShake(this, 130, 0.0055, theme);
            HA.fx.cameraFlash(this, theme.accentAlt, 95, theme);
            HA.fx.cameraPunch(this, 1.028, 120, theme);
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.accentAlt.int,
              count: 14,
              speedMin: 75,
              speedMax: 190,
              keys: ["fx:slash", "fx:bslash", "fx:cross", "fx:star"],
            });
            this.spawnCallout(ev.x, ev.y - 16, "[SHD] IMPACT ABSORBED!", theme.accentAlt.css, "14px", 820);
            this.setKernelLog(`[SHD] absorbed · cleared ${ev.clearedTorps} torps`, theme.accentAlt);
            break;

          case "enemy_fired":
            sfx.enemyFire();
            break;

          case "cutter_warn":
            sfx.cutterWarn();
            this.setKernelLog("WARN :: surface firewall cutter inbound", theme.danger);
            break;

          case "enemy_killed":
            sfx.enemyKill(ev.kind);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            if (!theme.reducedMotion) this.hitStopMs = 28;
            HA.fx.spawnRing(this, ev.x, ev.y, ev.kind === "sub" ? theme.warn.int : theme.danger.int, {
              startR: 8,
              endR: 40,
              duration: 200,
              depth: 9,
              theme,
            });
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

          case "diver_rescued": {
            sfx.diverRescue(ev.carried);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.warn.int,
              count: 6,
              speedMin: 45,
              speedMax: 95,
              keys: ["fx:plus", "fx:star", "fx:dot"],
            });
            const bonusTxt = ev.pingBonus > 0 ? ` +${ev.pingBonus}` : "";
            this.spawnCallout(
              ev.x,
              ev.y - 12,
              ev.full ? "6/6 PIDS! SURFACE ▲" : `PID ${ev.carried}/6${bonusTxt}`,
              ev.full ? theme.ok.css : theme.warn.css,
              ev.full ? "13px" : "12px",
              ev.full ? 840 : 580
            );
            this.setKernelLog(
              ev.full ? "6/6 PIDs loaded — surface to sync!" : `PID ${ev.carried}/6 attached${bonusTxt}`,
              ev.full ? theme.ok : theme.warn
            );
            break;
          }

          case "cargo_full_hint":
            this.spawnCallout(ev.x, ev.y, "PID BAY FULL · SURFACE ▲", theme.ok.css, "12px", 680);
            break;

          case "surface_start":
            sfx.surfaceRefill();
            for (let i = 0; i < 6; i += 1) {
              this.spawnBubble(ev.x + (i - 2.5) * 9, ev.y + 4, true);
            }
            if (ev.carried === 0) {
              this.spawnCallout(ev.x, ev.y + 26, "O2 BUFFER FLUSHED", theme.accentAlt.css, "12px", 650);
              this.setKernelLog("O2 buffer refilled at surface", theme.accentAlt);
            } else if (ev.fullHaul) {
              HA.fx.cameraPunch(this, 1.026, 140, theme);
              HA.fx.cameraFlash(this, theme.ok, 110, theme);
              HA.fx.spawnRing(this, ev.x, C.SURFACE_Y, theme.ok.int, {
                startR: 16,
                endR: 120,
                duration: 360,
                lineWidth: 2.4,
                depth: 9,
                theme,
              });
              this.emitSparks(ev.x, C.SURFACE_Y, {
                angleMin: 200,
                angleMax: 340,
                speedMin: 70,
                speedMax: 175,
                colorInt: theme.ok.int,
                count: 12,
              });
              this.spawnCallout(C.CENTER_X, 146, "◆ 6/6 PID SYNC · ×2 BONUS ◆", theme.ok.css, "15px", 980);
              this.setKernelLog("[SYNC] 6/6 PIDs banking · wave++", theme.ok);
            } else {
              this.spawnCallout(ev.x, ev.y + 26, `BANKING ${ev.carried} PIDS`, theme.warn.css, "12px", 700);
              this.setKernelLog(`banking ${ev.carried} PIDs + refilling O2`, theme.warn);
            }
            break;

          case "diver_banked":
            sfx.diverBank(ev.index);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            HA.fx.spawnRing(this, ev.x, ev.y, ev.fullHaul ? theme.ok.int : theme.warn.int, {
              startR: 8,
              endR: 32 + ev.index * 6,
              duration: 180,
              depth: 9,
              theme,
            });
            this.spawnCallout(ev.x, ev.y + 20, `+${ev.points}`, ev.fullHaul ? theme.ok.css : theme.warn.css, "12px", 480);
            break;

          case "wave_up":
            sfx.waveUp();
            saveUnlockedWave(ev.unlockedWave);
            HA.storage.setBest(Logic.bestKey(this.state.config), this.state.bestScore);
            HA.fx.cameraPunch(this, 1.032, 160, theme);
            HA.fx.cameraFlash(this, theme.ok, 120, theme);
            HA.fx.spawnRing(this, C.CENTER_X, 220, theme.ok.int, {
              startR: 16,
              endR: 165,
              duration: 420,
              lineWidth: 2.5,
              depth: 9,
              theme,
            });
            if (!theme.reducedMotion) {
              this.time.delayedCall(90, () => {
                HA.fx.spawnRing(this, 300, 220, theme.accentAlt.int, { startR: 12, endR: 120, duration: 360, depth: 9, theme });
              });
              this.time.delayedCall(180, () => {
                HA.fx.spawnRing(this, 660, 220, theme.warn.int, { startR: 12, endR: 120, duration: 360, depth: 9, theme });
              });
            }
            this.emitSparks(C.CENTER_X, 200, { colorInt: theme.ok.int, count: 12, keys: ["fx:star", "fx:plus", "fx:chunk"] });
            this.emitSparks(C.CENTER_X, 200, { colorInt: theme.warn.int, count: 8, keys: ["fx:star", "fx:plus"] });
            this.spawnCallout(
              C.CENTER_X,
              186,
              ev.cutterUnlocked
                ? `◆ WAVE ${formatWave(ev.wave)} · PATROL CUTTER ◆`
                : `◆ WAVE ${formatWave(ev.wave)} · O2 +${ev.o2Bonus} ◆`,
              ev.cutterUnlocked ? theme.warn.css : theme.ok.css,
              "15px",
              1120
            );
            this.setKernelLog(`wave ${formatWave(ev.wave)} unlocked · chkpt ${formatScore(ev.checkpointScore)}`, theme.ok);
            break;

          case "extra_life":
            sfx.extraLife();
            this.spawnCallout(C.CENTER_X, 230, "◆ EXTRA SUB +1 ◆", theme.ok.css, "15px", 980);
            break;

          case "low_o2_ping":
            sfx.lowO2(ev.critical);
            if (ev.critical) {
              this.setKernelLog(`[WARN] O2 critical (${Math.round(ev.oxygen)}%) · surface!`, theme.danger);
            }
            break;

          case "life_lost":
            if (ev.reason === "oxygen") {
              sfx.oxygenDepleted();
            } else if (ev.fatal) {
              audio.gameOver();
            } else {
              audio.lifeLost();
            }
            if (!theme.reducedMotion) this.hitStopMs = 65;
            HA.fx.cameraShake(this, 135, 0.005, theme);
            HA.fx.cameraFlash(this, theme.danger, 115, theme);
            HA.fx.spawnRing(this, ev.x, ev.y, theme.danger.int, { startR: 10, endR: 84, duration: 280, depth: 10, theme });
            this.subSprite.setTexture("sub:hit");
            this.emitSparks(ev.x, ev.y, {
              colorInt: theme.danger.int,
              count: 12,
              speedMin: 60,
              speedMax: 165,
              keys: ["fx:cross", "fx:star", "fx:slash", "fx:bslash"],
            });
            this.spawnCallout(
              ev.x,
              ev.y - 16,
              ev.reason === "oxygen" ? "O2 BUFFER UNDERRUN!" : "KERNEL HULL BREACH!",
              theme.danger.css,
              "15px",
              900
            );
            this.setKernelLog(ev.reason === "oxygen" ? "SIGKILL :: O2 underrun" : "SIGSEGV :: hull breach", theme.danger);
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

      // Well 1: O2 Buffer (18-cell gauge)
      const pct = Math.max(0, Math.min(100, Math.round(s.oxygen)));
      const filled = Math.round((pct / 100) * 18);
      const isLow = pct <= C.O2_LOW_THRESHOLD;
      const isCrit = pct <= C.O2_CRITICAL_THRESHOLD;
      const flashLow = isCrit && s.phase === "playing" && !theme.reducedMotion && Math.floor(time / 240) % 2 === 1;

      const block = s.phase === "surfacing" ? "█" : isLow ? "▒" : pct <= 45 ? "▓" : "█";
      const barStr = `[${block.repeat(filled)}${"░".repeat(18 - filled)}]`;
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

      // Well 2: 6-PID Bay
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

      // Well 3: Sonar Gauge + Active Mod Chips
      const sonarPct = Math.max(0, Math.min(1, 1 - s.sonarCd / C.SONAR_COOLDOWN));
      const sFilled = Math.round(sonarPct * 8);
      const sGauge = s.sonarSlowTimer > 0 ? "▓▓▓▓▓▓▓▓" : "█".repeat(sFilled) + "░".repeat(8 - sFilled);
      const sText =
        s.sonarSlowTimer > 0
          ? `[${sGauge}] PING`
          : s.sonarCd <= 0
            ? `[${sGauge}] [E]`
            : `[${sGauge}] ${s.sonarCd.toFixed(1)}s`;
      const sCol = s.sonarSlowTimer > 0 ? theme.accentAlt.css : s.sonarCd <= 0 ? theme.ok.css : theme.muted.css;
      const sKey = `${sText}|${sCol}`;
      if (sKey !== this.lastSonarKey) {
        this.lastSonarKey = sKey;
        this.sonarBarText.setText(sText).setColor(sCol);
      }

      const twinStr = s.twinTimer > 0 ? `[TWIN ${s.twinTimer.toFixed(1)}s]` : "[TWIN ---]";
      const shdStr = s.player.shield ? "[SHD ON]" : "[SHD --]";
      const modsKey = `${twinStr}|${shdStr}`;
      if (modsKey !== this.lastModsKey) {
        this.lastModsKey = modsKey;
        this.twinChipText
          .setText(twinStr)
          .setColor(s.twinTimer > 0 ? theme.accent.css : theme.muted.css)
          .setAlpha(s.twinTimer > 0 ? 1 : 0.42);
        this.shdChipText
          .setText(shdStr)
          .setColor(s.player.shield ? theme.ok.css : theme.muted.css)
          .setAlpha(s.player.shield ? 1 : 0.42);
      }

      // Contextual Bottom Chassis Footer
      let fStr = `CHK ${formatScore(s.waveStartScore)}  ·  SHIFT/E: SONAR  ·  SPACE: FIRE  ·  SURFACE AT 6/6 PIDS`;
      let fCol = theme.muted.css;
      if (isLow && s.phase === "playing") {
        fStr = "▲ LOW O2 BUFFER · ASCEND TO SURFACE IMMEDIATELY ▲";
        fCol = theme.danger.css;
      } else if (n >= C.MAX_CARRIED_DIVERS && s.phase === "playing") {
        fStr = "▲ 6/6 PIDS LOADED · SURFACE FOR ×2 BONUS & WAVE++ ▲";
        fCol = theme.ok.css;
      }
      const fKey = `${fStr}|${fCol}`;
      if (fKey !== this.lastFooterKey) {
        this.lastFooterKey = fKey;
        this.footerStatusText.setText(fStr).setColor(fCol);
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
        if ((e.taggedTimer || 0) > 0 && !theme.isLight) sp.setTint(theme.warn.int);
        else sp.clearTint();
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
          this.destroySpriteSafely(sp);
          this.enemySprites.delete(id);
        }
      }
      for (const [id, sp] of this.muzzleSprites.entries()) {
        if (!seenMuz.has(id)) {
          this.destroySpriteSafely(sp);
          this.muzzleSprites.delete(id);
        }
      }

      // 2. Divers + Active Sonar PID Lock Reticle
      const seenDiv = new Set();
      const seenPing = new Set();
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

        if ((d.pingedTimer || 0) > 0) {
          seenPing.add(d.id);
          let ps = this.diverPingSprites.get(d.id);
          if (!ps) {
            ps = this.add.image(d.x, d.y, "fx:diver_ping").setDisplaySize(40, 34).setDepth(6);
            if (!theme.reducedMotion) {
              ps.setScale(1.42);
              this.tweens.add({ targets: ps, scale: 1.0, duration: 180, ease: "Back.easeOut" });
            }
            this.diverPingSprites.set(d.id, ps);
          }
          const pulseA = theme.reducedMotion ? 0.9 : 0.72 + 0.28 * Math.sin(time * 0.012);
          ps.setPosition(d.x, d.y).setAlpha(pulseA);
        }
      }
      for (const [id, sp] of this.diverSprites.entries()) {
        if (!seenDiv.has(id)) {
          this.destroySpriteSafely(sp);
          this.diverSprites.delete(id);
        }
      }
      for (const [id, sp] of this.diverPingSprites.entries()) {
        if (!seenPing.has(id)) {
          this.destroySpriteSafely(sp);
          this.diverPingSprites.delete(id);
        }
      }

      // 3. Tactical Exploit Drops ([TWIN], [O2+], [SHD] — Focal PostFX #2..#3)
      const seenDrops = new Set();
      for (const dr of this.state.drops) {
        seenDrops.add(dr.id);
        const key = `chip:${dr.kind}`;
        let sp = this.dropSprites.get(dr.id);
        if (!sp) {
          sp = this.add.image(dr.x, dr.y, key).setDisplaySize(44, 22).setDepth(6);
          HA.fx.applySpriteShine(this, sp, theme, 0.65);
          this.dropSprites.set(dr.id, sp);
        }
        const blink = dr.ttl < 2.2 && !theme.reducedMotion && Math.floor(time / 95) % 2 === 0 ? 0.35 : 1;
        sp.setPosition(dr.x, dr.y).setAlpha(blink);
      }
      for (const [id, sp] of this.dropSprites.entries()) {
        if (!seenDrops.has(id)) {
          this.destroySpriteSafely(sp);
          this.dropSprites.delete(id);
        }
      }

      // 4. Torpedoes (Standard, [TWIN] dual-core, & Sonar-slowed enemy torpedoes)
      const seenPT = new Set();
      for (const t of this.state.playerTorpedoes) {
        seenPT.add(t.id);
        const side = t.dir > 0 ? "east" : "west";
        const key = t.twin ? `torp:twin:${side}` : `torp:player:${side}`;
        const w = t.twin ? 20 : 18;
        const h = t.twin ? 10 : 8;
        let sp = this.playerTorpSprites.get(t.id);
        if (!sp) {
          sp = this.add.image(t.x, t.y, key).setDisplaySize(w, h).setDepth(6);
          this.playerTorpSprites.set(t.id, sp);
        } else if (sp.texture.key !== key) {
          sp.setTexture(key).setDisplaySize(w, h);
        }
        sp.setPosition(t.x, t.y);
      }
      for (const [id, sp] of this.playerTorpSprites.entries()) {
        if (!seenPT.has(id)) {
          this.destroySpriteSafely(sp);
          this.playerTorpSprites.delete(id);
        }
      }

      const seenET = new Set();
      const torpsSlowed = this.state.sonarSlowTimer > 0;
      for (const t of this.state.enemyTorpedoes) {
        seenET.add(t.id);
        const key = `torp:enemy:${t.dir > 0 ? "east" : "west"}`;
        let sp = this.enemyTorpSprites.get(t.id);
        if (!sp) {
          sp = this.add.image(t.x, t.y, key).setDisplaySize(16, 8).setDepth(6);
          this.enemyTorpSprites.set(t.id, sp);
        } else if (sp.texture.key !== key) {
          sp.setTexture(key);
        }
        if (torpsSlowed) sp.setTint(theme.accentAlt.int);
        else sp.clearTint();
        sp.setPosition(t.x, t.y);
      }
      for (const [id, sp] of this.enemyTorpSprites.entries()) {
        if (!seenET.has(id)) {
          this.destroySpriteSafely(sp);
          this.enemyTorpSprites.delete(id);
        }
      }

      // 5. Player Submarine + Kernel Hull Shield Ring + Dynamic Glow Color Swap
      const p = this.state.player;
      const side = p.facing > 0 ? "east" : "west";
      if (this.state.phase === "respawn") {
        const blink = Math.floor(time / 90) % 2 === 0;
        this.subSprite.setTexture("sub:hit").setPosition(p.x, p.y).setAlpha(blink ? 0.85 : 0.25);
        this.shieldSprite.setVisible(false);
        if (this.subGlow) this.subGlow.color = theme.danger.int;
      } else if (this.state.phase === "game_over") {
        this.subSprite.setTexture("sub:hit").setPosition(p.x, p.y).setAlpha(0.75);
        this.shieldSprite.setVisible(false);
        if (this.subGlow) this.subGlow.color = theme.danger.int;
      } else {
        const tex = p.invulnTimer > 0 ? `sub:invuln:${side}` : `sub:${side}:${p.moving ? fastFrame : frame}`;
        if (this.subSprite.texture.key !== tex) this.subSprite.setTexture(tex);
        let alpha = 1;
        if (p.invulnTimer > 0 && p.invulnTimer < 0.55 && !theme.reducedMotion) {
          alpha = Math.floor(time / 65) % 2 === 0 ? 1 : 0.55;
        }
        this.subSprite.setDisplaySize(44, 22).setPosition(p.x, p.y).setAlpha(alpha);

        if (p.shield) {
          const breathe = theme.reducedMotion ? 1 : 1 + 0.025 * Math.sin(time * 0.01);
          this.shieldSprite.setVisible(true).setPosition(p.x, p.y).setScale(breathe).setAlpha(0.92);
        } else {
          this.shieldSprite.setVisible(false);
        }

        if (this.subGlow) {
          this.subGlow.color =
            this.state.oxygen <= C.O2_LOW_THRESHOLD
              ? theme.danger.int
              : p.shield
                ? theme.accentAlt.int
                : theme.ok.int;
        }
      }

      // 6. Sonar Slow Ocean Wash, Surface Cue Beacon & Low-O2 Frame
      if (this.state.phase === "playing") {
        this.sonarWash.setAlpha(this.state.sonarSlowTimer > 0 ? (theme.reducedMotion ? 0.7 : 0.65 + 0.2 * Math.sin(time * 0.01)) : 0);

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
        this.sonarWash.setAlpha(0);
        this.surfaceBeacon.setVisible(false);
        this.lowO2Frame.setAlpha(0);
      }
    }

    syncHud() {
      const s = this.state;
      const hearts = s.lives > 0 ? "◉".repeat(s.lives) : "×";
      const livesText = s.player.shield ? `${hearts} [S]` : hearts;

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
        livesText,
        livesLow: s.phase !== "title" && s.lives <= 1 && !s.player.shield,
        muted: audio.isMuted(),
        phase: s.phase,
      });
    }

    syncOverlay(force = false) {
      const s = this.state;
      const cfgKey = `${s.phase}:${this.titleRow}:${s.config.mode}:${s.config.startLives}:${s.config.startWave}:${s.unlockedWave}:${s.wave}:${s.bestScore}`;
      if (!force && cfgKey === this.lastOverlayKey) return;
      this.lastOverlayKey = cfgKey;

      if (s.phase === "playing" || s.phase === "surfacing" || s.phase === "respawn") {
        shell.hideOverlay();
        return;
      }

      if (s.phase === "title") {
        shell.setKeys(TITLE_KEYS);
        const wCount = Math.min(6, Math.max(1, s.unlockedWave));
        const waveOpts = Array.from({ length: wCount }, (_, i) => {
          const wNum = Math.max(1, s.unlockedWave - wCount + 1 + i);
          return {
            label: formatWave(wNum),
            active: s.config.startWave === wNum,
            onClick: () => {
              this.titleRow = 2;
              Logic.setConfig(s, { startWave: wNum });
              savePrefs(s.config);
              audio.uiTick();
              this.syncOverlay(true);
              this.syncHud();
            },
          };
        });

        shell.showOverlay({
          badge: "HAYATO // ARCADE-05 // v2",
          asciiArt: TITLE_ASCII,
          subtitle:
            "DEEP KERNEL // SUB-SHELL — Rescue 6 PIDs per wave, pulse Sonar [SHIFT/E] to slow torpedoes, and grab [TWIN]/[O2+]/[SHD] chips.",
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
            {
              label: "START WAVE",
              focused: this.titleRow === 2,
              options: waveOpts,
            },
          ],
          stats: [
            [`BEST (${Logic.modeBadge(s.config, s.config.startWave)})`, formatScore(s.bestScore), "accent"],
            ["UNLOCKED", `WAVE ${formatWave(s.unlockedWave)}`, "ok"],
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
          badge: "SUB-SHELL HALTED",
          title: "PAUSED",
          stats: [
            ["SCORE", formatScore(s.score), "ok"],
            ["WAVE", `WAVE ${formatWave(s.wave)}`, "warn"],
            ["CHECKPOINT", formatScore(s.waveStartScore), "accent"],
            ["PIDS / O2", `${s.carriedDivers}/${C.MAX_CARRIED_DIVERS} · ${Math.round(s.oxygen)}%`, s.oxygen <= C.O2_LOW_THRESHOLD ? "danger" : "warn"],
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
          ? "◆ NEW RECORD ◆"
          : s.lastDeathReason === "oxygen"
            ? "O2 BUFFER UNDERRUN"
            : "KERNEL HULL PANIC";
        shell.showOverlay({
          badge,
          title: `WAVE ${formatWave(s.wave)} TERMINATED`,
          subtitle: `Continue restores Wave ${formatWave(s.wave)} at checkpoint score ${formatScore(s.waveStartScore)} (lives & O2 reset, abyss cleared).`,
          stats: [
            ["FINAL SCORE", formatScore(s.score), s.isNewBest ? "ok" : "warn"],
            ["BEST SCORE", formatScore(s.bestScore), s.isNewBest ? "ok" : "accent"],
            ["WAVE REACHED", `WAVE ${formatWave(s.wave)}`, "warn"],
            ["PIDS / HOSTILES", `${s.rescuedTotal} · ${s.hostilesSunk}`, "ok"],
            ["EXPLOITS / SONAR", `${s.dropsCollected} · ${s.sonarUses}`, "accent"],
          ],
          actions: [
            {
              key: "SPACE",
              label: `Continue Wave ${formatWave(s.wave)}`,
              primary: true,
              onClick: () => this.continueCurrentWave(),
            },
            {
              key: "N",
              label: "New Run (Wave 01)",
              onClick: () => this.startNewRun(1),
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
      const sonarJustPressed = pollSonarInput();
      const phase = this.state.phase;

      if (j.mute) {
        audio.toggleMute();
        this.syncHud();
      }

      if (!theme.reducedMotion && phase !== "paused") {
        this.waveTile.tilePositionX += (delta / 1000) * 16;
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
        this.syncConsole(time);
        return;
      }

      if (newRunQueued) {
        newRunQueued = false;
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
          this.continueCurrentWave();
          return;
        }
      }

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
          sonar: sonarJustPressed,
          justPressed: j,
        };
        const events = Logic.step(this.state, simInput, delta / 1000);
        if (events.length > 0) {
          this.handleEvents(events);
          this.syncOverlay();
        }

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
