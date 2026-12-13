/* Frozen Bubble // Packet Purge — Phaser 3.90 Cyberdeck ASCII Hex-Lattice Renderer
 *
 * Uses HayatoArcade (`_shared/hayato-arcade.js`) + FrozenBubbleLogic (`logic.js`).
 * Pre-bakes 6 color-blind-safe geometric+ASCII bubble archetypes (+ frozen & shatter
 * variants), 3 Cyberdeck exploit payloads ([SU]/[EMP]/[FRZ]), armored bank-shot
 * chamber rails, movable hydraulic compressor truss with twin piston rods, rotating
 * ASCII railgun turret with recoil, marching bank-shot laser guide, gravity-arc
 * avalanche drops, flanking telemetry bays, and Phaser 3.90 HA.fx polish.
 * Strictly zero mouse aiming on playfield, zero raw hex, <= 4 focal postFX slots.
 */
(() => {
  "use strict";

  const HA = window.HayatoArcade;
  const Logic = window.FrozenBubbleLogic;
  const C = Logic.CONST;

  const PREFS_KEY = "hayato.arcade.frozen-bubble.prefs";
  const UNLOCKED_KEY = "hayato.arcade.frozen-bubble.unlockedStage";

  const TITLE_ASCII = [
    "╔═══ ╔══╗ ╔══╗ ═══╗ ╔═══ ╔╗ ╔╗",
    "╠══  ╠═╦╝ ║  ║  ╔═╝ ╠══  ║╚╗║║",
    "╩    ╩ ╚═ ╚══╝ ╚═══ ╚═══ ╩ ╚═╝",
  ].join("\n");

  const LAYOUT = Object.freeze({
    TOP_STRIP: { x: 12, y: 6, w: 936, h: 26, cy: 19 },
    BOT_STRIP: { x: 12, y: 548, w: 936, h: 26, cy: 561 },
    LEFT_BAY: { x: 12, y: 42, w: 296, h: 498, cx: 160 },
    RIGHT_BAY: { x: 652, y: 42, w: 296, h: 498, cx: 800 },
    RAIL_W: 14,
    CHAMBER_OUTER_LEFT: 322,
    CHAMBER_H: 498,
    PISTON_LX: 384,
    PISTON_RX: 576,
    HOPPER_X: 376,
    HOPPER_Y: 508,
    PRESS_X: 584,
    PRESS_Y: 508,
    TEX_SIZE: 40,
  });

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
        mode: Logic.MODES[raw.mode] ? raw.mode : "nodes",
        mod: Logic.MODS[raw.mod] ? raw.mod : "hack",
        pressure: Logic.PRESSURES[raw.pressure] ? raw.pressure : "classic",
        aim: Logic.AIM_MODES[raw.aim] ? raw.aim : "bank",
        startStage: Math.max(1, Math.min(unlocked, Math.floor(Number(raw.startStage) || 1))),
      };
    } catch (_) {
      return { mode: "nodes", mod: "hack", pressure: "classic", aim: "bank", startStage: 1 };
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

  function asciiBar(frac, slots = 8) {
    const filled = Math.max(0, Math.min(slots, Math.round(Math.max(0, Math.min(1, frac)) * slots)));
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

  const theme = HA.resolveTheme();
  const audio = HA.createAudio();
  const input = HA.createInput(audio);

  const PALETTE = [
    { id: 0, code: "SIG", name: "DIAMOND", role: theme.danger, glyph: "◆", shape: "diamond" },
    { id: 1, code: "SYN", name: "TRIANGLE", role: theme.ok, glyph: "▲", shape: "triangle" },
    { id: 2, code: "BLK", name: "SQUARE", role: theme.accent, glyph: "■", shape: "square" },
    { id: 3, code: "NOD", name: "CIRCLE", role: theme.warn, glyph: "◉", shape: "circle" },
    { id: 4, code: "XOR", name: "OCTAGON", role: theme.accentAlt, glyph: "×", shape: "octagon" },
    { id: 5, code: "HEX", name: "HEXAGON", role: theme.mix(theme.danger, theme.accent, 0.52), glyph: "◇", shape: "hexagon" },
  ];

  function roleForBubble(b) {
    if (!b) return theme.accentAlt;
    if (b.kind === "su") return theme.accentAlt;
    if (b.kind === "emp") return theme.danger;
    if (b.kind === "frz") return theme.accentAlt;
    return (PALETTE[b.color] || PALETTE[0]).role;
  }

  function textureKeyForBubble(b, timeMs = 0, frozen = false) {
    if (!b) return "bubble:norm:0";
    if (b.kind === "su" || b.kind === "emp" || b.kind === "frz") {
      const fr = Math.floor(timeMs / 280) % 2 === 0 ? "a" : "b";
      return `bubble:exp:${b.kind}:${fr}`;
    }
    const id = Math.max(0, Math.min(5, b.color || 0));
    return frozen ? `bubble:frozen:${id}` : `bubble:norm:${id}`;
  }

  function labelForBubble(b) {
    if (!b) return "EMPTY";
    if (b.kind === "su") return "[SU] WILDCARD";
    if (b.kind === "emp") return "[EMP] 1-RING";
    if (b.kind === "frz") return "[FRZ] CRYO +3";
    const meta = PALETTE[b.color] || PALETTE[0];
    return `${meta.glyph} ${meta.code} // ${meta.name}`;
  }

  const sfx = {
    aimParity: 0,
    aimClick() {
      const f = this.aimParity ? 540 : 480;
      this.aimParity = 1 - this.aimParity;
      audio.tone({ wave: "sine", freq: f, freqEnd: f * 0.85, duration: 0.012, gain: 0.1 });
    },
    swap() {
      audio.tone({ wave: "triangle", freq: 340, freqEnd: 510, duration: 0.04, gain: 0.34 });
      audio.tone({ wave: "triangle", freq: 510, freqEnd: 680, duration: 0.04, gain: 0.28, delay: 0.032 });
    },
    launch(isExploit = false) {
      audio.tone({ wave: "triangle", freq: 165, freqEnd: 390, duration: 0.075, gain: 0.54 });
      audio.tone({ wave: isExploit ? "sawtooth" : "square", freq: 240, freqEnd: isExploit ? 720 : 520, duration: 0.065, gain: 0.26, delay: 0.01 });
    },
    ricochet(bounceIdx = 1) {
      const base = bounceIdx > 1 ? 880 : 720;
      audio.tone({ wave: "square", freq: base, freqEnd: base * 1.18, duration: 0.038, gain: 0.34 });
      audio.tone({ wave: "sine", freq: base * 1.5, duration: 0.032, gain: 0.2, delay: 0.012 });
    },
    snap() {
      audio.tone({ wave: "triangle", freq: 290, freqEnd: 185, duration: 0.034, gain: 0.42 });
    },
    pop(stepIdx = 0, combo = 1) {
      const semi = Math.min(18, stepIdx * 2 + Math.max(0, combo - 1) * 2);
      const base = 392 * Math.pow(2, semi / 12);
      audio.tone({ wave: "triangle", freq: base, freqEnd: base * 1.22, duration: 0.068, gain: 0.54 });
      audio.tone({ wave: "sine", freq: base * 2, duration: 0.045, gain: 0.22, delay: 0.015 });
    },
    empBlast() {
      audio.tone({ wave: "sawtooth", freq: 240, freqEnd: 54, duration: 0.26, gain: 0.62 });
      audio.tone({ wave: "square", freq: 580, freqEnd: 110, duration: 0.18, gain: 0.4, delay: 0.025 });
    },
    cryoLock() {
      [1046.5, 1318.5, 1567.98, 2093.0].forEach((f, i) => {
        audio.tone({ wave: "sine", freq: f, duration: 0.12, gain: 0.42, delay: i * 0.045 });
      });
    },
    avalancheDrop(idx = 0) {
      const semi = Math.min(14, idx);
      const f = 523.25 * Math.pow(2, semi / 12);
      audio.tone({ wave: "sine", freq: f, freqEnd: f * 1.15, duration: 0.055, gain: 0.34 });
    },
    compressorWarn() {
      audio.tone({ wave: "square", freq: 440, duration: 0.05, gain: 0.26 });
      audio.tone({ wave: "square", freq: 440, duration: 0.05, gain: 0.26, delay: 0.08 });
    },
    compressorSlam() {
      audio.tone({ wave: "sawtooth", freq: 135, freqEnd: 46, duration: 0.22, gain: 0.64 });
      audio.tone({ wave: "square", freq: 210, freqEnd: 78, duration: 0.12, gain: 0.4, delay: 0.018 });
    },
    stageClear() {
      [523.25, 659.25, 783.99, 1046.5, 1318.5].forEach((f, i) => {
        audio.tone({ wave: "triangle", freq: f, duration: 0.11, gain: 0.6, delay: i * 0.068 });
      });
    },
    freezeOver() {
      [659.25, 587.33, 493.88, 392.0, 261.63].forEach((f, i) => {
        audio.tone({ wave: "triangle", freq: f, freqEnd: f * 0.92, duration: 0.13, gain: 0.46, delay: i * 0.075 });
      });
      audio.tone({ wave: "sawtooth", freq: 140, freqEnd: 52, duration: 0.32, gain: 0.54, delay: 0.26 });
    },
  };

  const TITLE_KEYS = [
    { key: "↑/↓", label: "Row" },
    { key: "←/→", label: "Pick" },
    { key: "Space", label: "Launch" },
    { key: "M", label: "Sound", optional: true },
  ];
  const PLAY_KEYS_HACK = [
    { key: "←/→", label: "Aim" },
    { key: "↓", label: "Center" },
    { key: "Space/↑", label: "Fire" },
    { key: "Shift/E", label: "Swap" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
  ];
  const PLAY_KEYS_PURE = [
    { key: "←/→", label: "Aim" },
    { key: "↓", label: "Center" },
    { key: "Space/↑", label: "Fire" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
    { key: "M", label: "Sound", optional: true },
  ];

  const initPrefs = loadPrefs();
  const initBest = HA.storage.getBest(Logic.bestKey(initPrefs));

  const shell = HA.createShell({
    title: "PACKET PURGE",
    kpis: [
      { id: "score", label: "SCORE", short: "SCR", initial: "00000" },
      { id: "drop", label: "DROP", short: "DRP", initial: "09" },
      { id: "best", label: "BEST", short: "HI", initial: formatScore(initBest) },
    ],
    keys: TITLE_KEYS,
    onToggleMute: () => {
      audio.toggleMute();
      shell.setHud({ muted: audio.isMuted() });
    },
  });

  function drawBubbleSilhouette(ctx, shape) {
    ctx.beginPath();
    if (shape === "diamond") {
      ctx.moveTo(18, 3); ctx.lineTo(22, 3);
      ctx.lineTo(37, 18); ctx.lineTo(37, 22);
      ctx.lineTo(22, 37); ctx.lineTo(18, 37);
      ctx.lineTo(3, 22); ctx.lineTo(3, 18);
      ctx.closePath();
    } else if (shape === "triangle") {
      ctx.moveTo(20, 3.5);
      ctx.lineTo(36, 29.5);
      ctx.lineTo(33, 34.5);
      ctx.lineTo(7, 34.5);
      ctx.lineTo(4, 29.5);
      ctx.closePath();
    } else if (shape === "square") {
      drawChipPath(ctx, 4.5, 4.5, 31, 31, 4.5);
    } else if (shape === "circle") {
      ctx.arc(20, 20, 16.2, 0, Math.PI * 2);
    } else if (shape === "octagon") {
      for (let i = 0; i < 8; i += 1) {
        const a = (i * Math.PI) / 4 + Math.PI / 8;
        const r = 16.6;
        const x = 20 + Math.cos(a) * r;
        const y = 20 + Math.sin(a) * r;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.closePath();
    } else {
      for (let i = 0; i < 6; i += 1) {
        const a = (i * Math.PI) / 3;
        const x = 20 + Math.cos(a) * 16.5;
        const y = 20 + Math.sin(a) * 16.5;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.closePath();
    }
  }

  function bakeStandardBubble(scene, spec, frozen) {
    const key = frozen ? `bubble:frozen:${spec.id}` : `bubble:norm:${spec.id}`;
    const role = frozen ? theme.mix(theme.muted, theme.accentAlt, 0.48) : spec.role;
    const fillCss = frozen
      ? theme.mix(theme.surface, theme.accentAlt, theme.isLight ? 0.12 : 0.18).css
      : theme.mix(theme.surface, role, theme.isLight ? 0.22 : 0.3).css;
    const strokeW = theme.isLight ? 2.2 : 1.9;

    HA.ascii.bakeCanvasTexture(scene, key, LAYOUT.TEX_SIZE, LAYOUT.TEX_SIZE, (ctx) => {
      if (!theme.isLight && !frozen) {
        ctx.fillStyle = rgbaCss(role, 0.16);
        ctx.beginPath();
        ctx.arc(20, 20, 18.4, 0, Math.PI * 2);
        ctx.fill();
      }

      drawBubbleSilhouette(ctx, spec.shape);
      ctx.fillStyle = fillCss;
      ctx.fill();
      ctx.strokeStyle = role.css;
      ctx.lineWidth = strokeW;
      ctx.stroke();

      // Secondary per-shape internal texture for monochrome clarity
      if (!frozen) {
        if (spec.shape === "diamond") {
          ctx.fillStyle = role.css;
          ctx.font = `800 8px ${HA.FONT_STACK}`;
          for (const [cx, cy] of [[20, 7.5], [20, 33], [7.5, 20.5], [32.5, 20.5]]) ctx.fillText("·", cx, cy);
        } else if (spec.shape === "triangle") {
          ctx.strokeStyle = rgbaCss(role, 0.44);
          ctx.lineWidth = 0.9;
          ctx.beginPath();
          ctx.moveTo(20, 8); ctx.lineTo(32, 29); ctx.lineTo(8, 29); ctx.closePath();
          ctx.stroke();
        } else if (spec.shape === "square") {
          ctx.strokeStyle = rgbaCss(role, 0.48);
          ctx.lineWidth = 0.9;
          drawChipPath(ctx, 8, 8, 24, 24, 2.5);
          ctx.stroke();
          ctx.fillStyle = theme.accentAlt.css;
          for (const [sx, sy] of [[6.5, 6.5], [31.5, 6.5], [6.5, 31.5], [31.5, 31.5]]) ctx.fillRect(sx, sy, 2, 2);
        } else if (spec.shape === "circle") {
          ctx.save();
          ctx.strokeStyle = rgbaCss(role, 0.6);
          ctx.lineWidth = 1.1;
          ctx.setLineDash([3, 3]);
          ctx.beginPath();
          ctx.arc(20, 20, 12.2, 0, Math.PI * 2);
          ctx.stroke();
          ctx.setLineDash([]);
          ctx.strokeStyle = rgbaCss(theme.ink, 0.42);
          ctx.lineWidth = 1.3;
          ctx.beginPath();
          ctx.arc(20, 20, 14, -2.45, -1.75);
          ctx.stroke();
          ctx.restore();
        } else if (spec.shape === "octagon") {
          ctx.font = `800 7px ${HA.FONT_STACK}`;
          ctx.fillStyle = rgbaCss(role, 0.52);
          ctx.fillText("/", 10.5, 11);
          ctx.fillText("\\", 29.5, 11);
          ctx.fillText("\\", 10.5, 30);
          ctx.fillText("/", 29.5, 30);
        } else {
          ctx.font = `800 8px ${HA.FONT_STACK}`;
          ctx.fillStyle = role.css;
          ctx.fillText("├", 5, 20.5);
          ctx.fillText("┤", 35, 20.5);
          ctx.fillStyle = rgbaCss(role, 0.3);
          ctx.fillText("═", 20, 10.5);
          ctx.fillText("═", 20, 30.5);
        }
      } else {
        // Ice-crusted cracks + frost dusting
        ctx.strokeStyle = rgbaCss(theme.ink, 0.48);
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(8, 12); ctx.lineTo(16, 18); ctx.lineTo(13, 25);
        ctx.moveTo(24, 14); ctx.lineTo(31, 21); ctx.lineTo(26, 29);
        ctx.stroke();
        ctx.font = `700 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = rgbaCss(theme.accentAlt, 0.42);
        ctx.fillText("░", 11, 28);
        ctx.fillText("░", 29, 13);
      }

      // Bold center glyph with theme.bg backing halo for AAA contrast
      const gy = spec.shape === "triangle" ? 22.5 : 20.5;
      const fSize = spec.shape === "octagon" ? 17.5 : 15;
      ctx.font = `800 ${fSize}px ${HA.FONT_STACK}`;
      ctx.globalAlpha = frozen ? 0.78 : 1;
      ctx.strokeStyle = theme.bg.css;
      ctx.lineWidth = 3.2;
      ctx.lineJoin = "round";
      ctx.strokeText(spec.glyph, 20, gy);
      ctx.fillStyle = theme.ink.css;
      ctx.fillText(spec.glyph, 20, gy);
      ctx.globalAlpha = 1;
    });
  }

  function bakeAllTextures(scene) {
    // 1. Static outer Cyberdeck chrome (960x580)
    HA.ascii.bakeCanvasTexture(scene, "bg:chrome", C.WIDTH, C.HEIGHT, (ctx, w, h) => {
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(0, 0, w, h);

      ctx.fillStyle = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.44 : 0.42).css;
      HA.ascii.drawRoundedRect(ctx, 4, 4, w - 8, h - 8, 6);
      ctx.fill();
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      HA.ascii.drawRoundedRect(ctx, 4, 4, w - 8, h - 8, 6);
      ctx.stroke();

      for (const strip of [LAYOUT.TOP_STRIP, LAYOUT.BOT_STRIP]) {
        ctx.fillStyle = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.7 : 0.58).css;
        HA.ascii.drawRoundedRect(ctx, strip.x, strip.y, strip.w, strip.h, 4);
        ctx.fill();
        ctx.strokeStyle = theme.border.css;
        ctx.lineWidth = 1;
        HA.ascii.drawRoundedRect(ctx, strip.x, strip.y, strip.w, strip.h, 4);
        ctx.stroke();
      }

      // Flanking bays + section dividers
      const bayDivs = [
        [LAYOUT.LEFT_BAY, [28, 178, 368]],
        [LAYOUT.RIGHT_BAY, [28, 152, 294, 408]],
      ];
      for (const [bay, divs] of bayDivs) {
        ctx.fillStyle = theme.bg.css;
        HA.ascii.drawRoundedRect(ctx, bay.x, bay.y, bay.w, bay.h, 4);
        ctx.fill();
        ctx.strokeStyle = theme.border.css;
        ctx.lineWidth = 1.4;
        HA.ascii.drawRoundedRect(ctx, bay.x, bay.y, bay.w, bay.h, 4);
        ctx.stroke();
        ctx.strokeStyle = theme.border.css;
        ctx.globalAlpha = 0.55;
        ctx.lineWidth = 1;
        for (const dy of divs) {
          ctx.beginPath();
          ctx.moveTo(bay.x + 12, bay.y + dy);
          ctx.lineTo(bay.x + bay.w - 12, bay.y + dy);
          ctx.stroke();
        }
        ctx.globalAlpha = 1;
      }

      // Cyan L-brackets around chamber outer bezel
      const lx = LAYOUT.CHAMBER_OUTER_LEFT - 2;
      const rx = LAYOUT.CHAMBER_OUTER_LEFT + C.PLAY_W + LAYOUT.RAIL_W * 2 + 2;
      const ty = C.CHAMBER_TOP - 2;
      const by = C.CHAMBER_BOTTOM + 2;
      const leg = 14;
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 2.2;
      ctx.beginPath();
      ctx.moveTo(lx, ty + leg); ctx.lineTo(lx, ty); ctx.lineTo(lx + leg, ty);
      ctx.moveTo(rx - leg, ty); ctx.lineTo(rx, ty); ctx.lineTo(rx, ty + leg);
      ctx.moveTo(lx, by - leg); ctx.lineTo(lx, by); ctx.lineTo(lx + leg, by);
      ctx.moveTo(rx - leg, by); ctx.lineTo(rx, by); ctx.lineTo(rx, by - leg);
      ctx.stroke();

      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      for (const [rxp, ryp] of [
        [22, LAYOUT.TOP_STRIP.cy],
        [938, LAYOUT.TOP_STRIP.cy],
        [22, LAYOUT.BOT_STRIP.cy],
        [938, LAYOUT.BOT_STRIP.cy],
      ]) {
        ctx.fillText("◆", rxp, ryp + 0.5);
      }
    });

    // 2. Central chamber + armored side bumper rails (316x498)
    const chW = C.PLAY_W + LAYOUT.RAIL_W * 2;
    HA.ascii.bakeCanvasTexture(scene, "bg:chamber", chW, LAYOUT.CHAMBER_H, (ctx, w, h) => {
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(LAYOUT.RAIL_W, 0, C.PLAY_W, h);

      // Subtle vertical data-bus lines
      ctx.strokeStyle = theme.gridDot.css;
      ctx.globalAlpha = 0.14;
      ctx.lineWidth = 1;
      for (let col = 1; col < C.COLS_EVEN; col += 1) {
        const vx = LAYOUT.RAIL_W + col * C.BUBBLE_D;
        ctx.beginPath();
        ctx.moveTo(vx, 0);
        ctx.lineTo(vx, h);
        ctx.stroke();
      }
      ctx.globalAlpha = 1;

      // Side rails
      const railFill = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.72 : 0.65).css;
      ctx.fillStyle = railFill;
      ctx.fillRect(0, 0, LAYOUT.RAIL_W, h);
      ctx.fillRect(w - LAYOUT.RAIL_W, 0, LAYOUT.RAIL_W, h);

      // Inner bounce lips
      ctx.strokeStyle = theme.accent.css;
      ctx.lineWidth = 2;
      ctx.globalAlpha = 0.85;
      ctx.beginPath();
      ctx.moveTo(LAYOUT.RAIL_W - 0.5, 0); ctx.lineTo(LAYOUT.RAIL_W - 0.5, h);
      ctx.moveTo(w - LAYOUT.RAIL_W + 0.5, 0); ctx.lineTo(w - LAYOUT.RAIL_W + 0.5, h);
      ctx.stroke();
      ctx.globalAlpha = 1;

      // ASCII rail conduits
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.border.css;
      for (let r = 0; r < 14; r += 1) {
        const yJoint = C.COMP_H + C.BUBBLE_R + r * C.ROW_H;
        if (yJoint < h - 8) {
          ctx.fillText("╠", 7, yJoint + 0.5);
          ctx.fillText("╣", w - 7, yJoint + 0.5);
        }
        const yMid = yJoint + C.ROW_H * 0.5;
        if (yMid < h - 8) {
          ctx.fillText("║", 7, yMid + 0.5);
          ctx.fillText("║", w - 7, yMid + 0.5);
        }
      }

      // Outer chamber border
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.4;
      ctx.strokeRect(0.7, 0.7, w - 1.4, h - 1.4);
    });

    // 3. Repeating hex-center lattice dot tile (288x62)
    HA.ascii.bakeCanvasTexture(scene, "bg:hex_grid", C.PLAY_W, C.ROW_H * 2, (ctx) => {
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.gridDot.css;
      ctx.globalAlpha = theme.isLight ? 0.42 : 0.34;
      for (let c = 0; c < C.COLS_EVEN; c += 1) {
        ctx.fillText("·", C.BUBBLE_R + c * C.BUBBLE_D, C.BUBBLE_R);
      }
      for (let c = 0; c < C.COLS_ODD; c += 1) {
        ctx.fillText("·", C.BUBBLE_D + c * C.BUBBLE_D, C.BUBBLE_R + C.ROW_H);
      }
      ctx.globalAlpha = 1;
    });

    // 4. Wall bounce flashes
    for (const side of ["l", "r"]) {
      HA.ascii.bakeCanvasTexture(scene, `fx:rail_flash_${side}`, 18, 74, (ctx, w, h) => {
        ctx.fillStyle = rgbaCss(theme.accentAlt, 0.34);
        ctx.fillRect(2, 2, w - 4, h - 4);
        ctx.font = `800 12px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText("║", 9, 16);
        ctx.fillText(side === "l" ? "╠═" : "═╣", 9, 37.5);
        ctx.fillText("║", 9, 59);
      });
    }

    // 5. Compressor void, piston rod, truss (normal/warn), cryo-lock overlay
    HA.ascii.bakeCanvasTexture(scene, "bg:comp_void", C.PLAY_W, 32, (ctx, w, h) => {
      ctx.fillStyle = theme.mix(theme.bg, theme.surfaceAlt, 0.55).css;
      ctx.fillRect(0, 0, w, h);
      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.border.css;
      ctx.globalAlpha = 0.28;
      for (let x = 8; x < w; x += 18) {
        ctx.fillText("/", x, 10);
        ctx.fillText("/", x + 9, 26);
      }
      ctx.globalAlpha = 1;
    });

    HA.ascii.bakeCanvasTexture(scene, "comp:piston_rod", 24, 32, (ctx) => {
      ctx.fillStyle = theme.surfaceAlt.css;
      ctx.fillRect(6, 0, 12, 32);
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.4;
      ctx.beginPath();
      ctx.moveTo(6, 0); ctx.lineTo(6, 32);
      ctx.moveTo(18, 0); ctx.lineTo(18, 32);
      ctx.stroke();
      ctx.fillStyle = rgbaCss(theme.accentAlt, 0.45);
      ctx.fillRect(10, 0, 2, 32);
      ctx.font = `700 7.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.muted.css;
      for (let y = 5; y < 32; y += 8) ctx.fillText("═▓═", 12, y);
    });

    for (const warn of [false, true]) {
      HA.ascii.bakeCanvasTexture(scene, warn ? "comp:truss_warn" : "comp:truss", C.PLAY_W, C.COMP_H, (ctx, w, h) => {
        ctx.fillStyle = theme.surface.css;
        ctx.fillRect(0, 0, w, 19);
        ctx.strokeStyle = warn ? theme.danger.css : theme.border.css;
        ctx.lineWidth = 1.8;
        ctx.strokeRect(1, 1, w - 2, 18);

        ctx.font = `800 8.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = warn ? theme.danger.css : theme.accentAlt.css;
        ctx.fillText(warn ? "╔═╬═ [! DROP IMMINENT !] ═╬═╗" : "╔═╬═ [ HYDRAULIC // PRESS ] ═╬═╗", w * 0.5, 10.5);

        ctx.fillStyle = theme.mix(theme.bg, warn ? theme.danger : theme.warn, 0.25).css;
        ctx.fillRect(0, 19, w, h - 19);
        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = warn ? theme.danger.css : theme.warn.css;
        ctx.fillText("▓▒▓▒▓▒▓▒▓▒▓▒▓▒▓▒▓▒▓▒▓▒▓▒▓▒▓▒▓▒▓▒", w * 0.5, 24);
        ctx.fillStyle = rgbaCss(theme.ink, 0.55);
        ctx.fillRect(0, h - 2, w, 2);
      });
    }

    HA.ascii.bakeCanvasTexture(scene, "comp:cryo_lock", C.PLAY_W, C.COMP_H + 2, (ctx, w, h) => {
      ctx.fillStyle = rgbaCss(theme.accentAlt, 0.26);
      ctx.fillRect(0, 0, w, h);
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 2;
      ctx.strokeRect(1, 1, w - 2, h - 2);
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.strokeStyle = theme.bg.css;
      ctx.lineWidth = 3;
      ctx.strokeText("══╬══ ░▒ [FRZ] CRYO-LOCKED ▒░ ══╬══", w * 0.5, h * 0.5 + 0.5);
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("══╬══ ░▒ [FRZ] CRYO-LOCKED ▒░ ══╬══", w * 0.5, h * 0.5 + 0.5);
    });

    // 6. Danger / Overflow line (idle + alert)
    for (const alert of [false, true]) {
      HA.ascii.bakeCanvasTexture(scene, alert ? "fx:danger_line:alert" : "fx:danger_line:idle", C.PLAY_W, 16, (ctx, w, h) => {
        ctx.save();
        ctx.strokeStyle = theme.danger.css;
        ctx.lineWidth = alert ? 2 : 1.5;
        ctx.globalAlpha = alert ? 0.92 : 0.58;
        ctx.setLineDash([8, 6]);
        ctx.beginPath();
        ctx.moveTo(8, h * 0.5);
        ctx.lineTo(w - 8, h * 0.5);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.restore();

        ctx.font = `800 8px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.danger.css;
        ctx.fillText("►", 5, h * 0.5 + 0.5);
        ctx.fillText("◄", w - 5, h * 0.5 + 0.5);

        const label = alert ? "[!] OVERFLOW WARNING [!]" : "! OVERFLOW LINE !";
        const pillW = alert ? 148 : 114;
        ctx.fillStyle = alert ? theme.danger.css : theme.bg.css;
        HA.ascii.drawRoundedRect(ctx, (w - pillW) * 0.5, 2, pillW, 12, 2);
        ctx.fill();
        ctx.fillStyle = alert ? theme.ink.css : theme.danger.css;
        ctx.fillText(label, w * 0.5, h * 0.5 + 0.5);
      });
    }

    // 7. Turret protractor arc, base cradle, rotating railgun barrel, side hopper & pressure box
    HA.ascii.bakeCanvasTexture(scene, "turret:arc", 156, 72, (ctx) => {
      const cx = 78;
      const cy = 62;
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.4;
      ctx.globalAlpha = 0.72;
      ctx.beginPath();
      ctx.arc(cx, cy, 46, -Math.PI * 0.92, -Math.PI * 0.08);
      ctx.stroke();
      ctx.globalAlpha = 1;

      for (let deg = -75; deg <= 75; deg += 15) {
        const rad = ((deg - 90) * Math.PI) / 180;
        const major = deg % 30 === 0;
        const r0 = major ? 42 : 44;
        const r1 = major ? 51 : 48;
        ctx.strokeStyle = major ? theme.accentAlt.css : theme.muted.css;
        ctx.lineWidth = major ? 1.5 : 1;
        ctx.beginPath();
        ctx.moveTo(cx + Math.cos(rad) * r0, cy + Math.sin(rad) * r0);
        ctx.lineTo(cx + Math.cos(rad) * r1, cy + Math.sin(rad) * r1);
        ctx.stroke();
      }
      ctx.font = `800 8.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.muted.css;
      ctx.fillText("◄", 24, 54);
      ctx.fillText("►", 132, 54);
    });

    HA.ascii.bakeCanvasTexture(scene, "turret:base", 92, 42, (ctx) => {
      ctx.fillStyle = theme.surface.css;
      ctx.strokeStyle = theme.accent.css;
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.moveTo(8, 40);
      ctx.lineTo(18, 10);
      ctx.lineTo(74, 10);
      ctx.lineTo(84, 40);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.muted.css;
      ctx.fillText("╔══╩══╗", 46, 33);
      ctx.fillStyle = theme.ok.css;
      ctx.fillText("●", 23, 21);
      ctx.fillText("●", 69, 21);
    });

    HA.ascii.bakeCanvasTexture(scene, "turret:barrel", 36, 82, (ctx) => {
      ctx.fillStyle = theme.surfaceAlt.css;
      ctx.strokeStyle = theme.accent.css;
      ctx.lineWidth = 2;
      ctx.fillRect(10, 8, 16, 52);
      ctx.strokeRect(10, 8, 16, 52);

      ctx.strokeStyle = theme.accentAlt.css;
      ctx.lineWidth = 1;
      ctx.globalAlpha = 0.65;
      ctx.beginPath();
      ctx.moveTo(13, 10); ctx.lineTo(13, 56);
      ctx.moveTo(23, 10); ctx.lineTo(23, 56);
      ctx.stroke();
      ctx.globalAlpha = 1;

      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillRect(8, 5, 20, 4);
      ctx.font = `800 8px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.border.css;
      ctx.fillText("═", 18, 25);
      ctx.fillText("═", 18, 36);
      ctx.fillText("═", 18, 47);
      ctx.font = `800 9.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("▲", 18, 15.5);
    });

    HA.ascii.bakeCanvasTexture(scene, "turret:hopper", 74, 58, (ctx, w, h) => {
      ctx.fillStyle = theme.bg.css;
      HA.ascii.drawRoundedRect(ctx, 1, 1, w - 2, h - 2, 4);
      ctx.fill();
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      HA.ascii.drawRoundedRect(ctx, 1, 1, w - 2, h - 2, 4);
      ctx.stroke();
      ctx.font = `800 7.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("─ NEXT ─", w * 0.5, 9);
    });

    HA.ascii.bakeCanvasTexture(scene, "turret:pressure_box", 74, 58, (ctx, w, h) => {
      ctx.fillStyle = theme.bg.css;
      HA.ascii.drawRoundedRect(ctx, 1, 1, w - 2, h - 2, 4);
      ctx.fill();
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      HA.ascii.drawRoundedRect(ctx, 1, 1, w - 2, h - 2, 4);
      ctx.stroke();
      ctx.font = `800 7.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.warn.css;
      ctx.fillText("─ PRESS ─", w * 0.5, 9);
    });

    // 8. Six color-blind-safe bubbles (+ frozen variants)
    for (const spec of PALETTE) {
      bakeStandardBubble(scene, spec, false);
      bakeStandardBubble(scene, spec, true);
    }

    // 9. Three Exploit Bubbles ([SU], [EMP], [FRZ]) x 2 pulse frames
    const suCols = [theme.danger, theme.ok, theme.accent, theme.warn];
    for (let f = 0; f < 2; f += 1) {
      const tag = f === 0 ? "a" : "b";
      HA.ascii.bakeCanvasTexture(scene, `bubble:exp:su:${tag}`, LAYOUT.TEX_SIZE, LAYOUT.TEX_SIZE, (ctx) => {
        const pts = [];
        for (let i = 0; i < 8; i += 1) {
          const a = (i * Math.PI) / 4 + Math.PI / 8;
          pts.push([20 + Math.cos(a) * 16.8, 20 + Math.sin(a) * 16.8]);
        }
        ctx.beginPath();
        pts.forEach(([x, y], i) => (i === 0 ? ctx.moveTo(x, y) : ctx.lineTo(x, y)));
        ctx.closePath();
        ctx.fillStyle = theme.mix(theme.surface, theme.accentAlt, theme.isLight ? 0.14 : 0.24).css;
        ctx.fill();

        for (let q = 0; q < 4; q += 1) {
          ctx.strokeStyle = suCols[(q + f) % 4].css;
          ctx.lineWidth = 2.4;
          ctx.beginPath();
          const p0 = pts[q * 2];
          const p1 = pts[q * 2 + 1];
          const p2 = pts[(q * 2 + 2) % 8];
          ctx.moveTo(p0[0], p0[1]);
          ctx.lineTo(p1[0], p1[1]);
          ctx.lineTo(p2[0], p2[1]);
          ctx.stroke();
        }
        ctx.fillStyle = rgbaCss(theme.bg, 0.78);
        HA.ascii.drawRoundedRect(ctx, 7, 13, 26, 14, 3);
        ctx.fill();
        ctx.font = `800 6.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = f === 0 ? theme.accentAlt.css : theme.warn.css;
        ctx.fillText("◆", 20, 8.5);
        ctx.fillText("◆", 20, 32);
        ctx.font = `800 9.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText("[SU]", 20, 20.5);
      });

      HA.ascii.bakeCanvasTexture(scene, `bubble:exp:emp:${tag}`, LAYOUT.TEX_SIZE, LAYOUT.TEX_SIZE, (ctx) => {
        const edge = f === 0 ? theme.danger : theme.warn;
        const inner = f === 0 ? theme.warn : theme.danger;
        ctx.strokeStyle = edge.css;
        ctx.lineWidth = 2;
        for (let i = 0; i < 8; i += 1) {
          const a = (i * Math.PI) / 4;
          ctx.beginPath();
          ctx.moveTo(20 + Math.cos(a) * 14, 20 + Math.sin(a) * 14);
          ctx.lineTo(20 + Math.cos(a) * 18.2, 20 + Math.sin(a) * 18.2);
          ctx.stroke();
        }
        ctx.fillStyle = theme.fill(theme.danger).css;
        ctx.beginPath();
        ctx.arc(20, 20, 14.5, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = edge.css;
        ctx.lineWidth = 2.2;
        ctx.stroke();

        ctx.save();
        ctx.strokeStyle = inner.css;
        ctx.lineWidth = 1.2;
        ctx.setLineDash([4, 2]);
        ctx.beginPath();
        ctx.arc(20, 20, 10.6, 0, Math.PI * 2);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.restore();

        ctx.font = `800 11px ${HA.FONT_STACK}`;
        ctx.strokeStyle = theme.bg.css;
        ctx.lineWidth = 3;
        ctx.strokeText("[X]", 20, 20.5);
        ctx.fillStyle = theme.ink.css;
        ctx.fillText("[X]", 20, 20.5);
      });

      HA.ascii.bakeCanvasTexture(scene, `bubble:exp:frz:${tag}`, LAYOUT.TEX_SIZE, LAYOUT.TEX_SIZE, (ctx) => {
        ctx.beginPath();
        for (let i = 0; i < 6; i += 1) {
          const a = (i * Math.PI) / 3 + Math.PI / 6;
          const x = 20 + Math.cos(a) * 16.8;
          const y = 20 + Math.sin(a) * 16.8;
          if (i === 0) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        }
        ctx.closePath();
        ctx.fillStyle = theme.fill(theme.accentAlt).css;
        ctx.fill();
        ctx.strokeStyle = theme.accentAlt.css;
        ctx.lineWidth = 2.2;
        ctx.stroke();

        ctx.font = `700 7.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = f === 0 ? theme.accentAlt.css : theme.ink.css;
        ctx.fillText("═╬═", 20, 10);
        ctx.fillText("═╬═", 20, 31);

        ctx.fillStyle = rgbaCss(theme.bg, 0.76);
        HA.ascii.drawRoundedRect(ctx, 7, 14.5, 26, 11, 2);
        ctx.fill();
        ctx.font = `800 9px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText("FRZ", 20, 20.5);
      });
    }

    // 10. Danger-row warning bracket overlay + 3-frame per-role ASCII shatter pops
    for (let f = 0; f < 2; f += 1) {
      HA.ascii.bakeCanvasTexture(scene, `fx:bubble_warn:${f === 0 ? "a" : "b"}`, LAYOUT.TEX_SIZE, LAYOUT.TEX_SIZE, (ctx) => {
        ctx.font = `800 9px ${HA.FONT_STACK}`;
        ctx.fillStyle = f === 0 ? theme.danger.css : theme.warn.css;
        ctx.fillText("┌", 5, 6);
        ctx.fillText("┐", 35, 6);
        ctx.fillText("└", 5, 34);
        ctx.fillText("┘", 35, 34);
      });
    }

    const popRoles = [...PALETTE.map((p) => [String(p.id), p.role]), ["exp", theme.accentAlt]];
    for (const [id, role] of popRoles) {
      HA.ascii.bakeCanvasTexture(scene, `fx:bubble_pop:${id}:0`, LAYOUT.TEX_SIZE, LAYOUT.TEX_SIZE, (ctx) => {
        ctx.fillStyle = rgbaCss(role, 0.32);
        ctx.beginPath();
        ctx.arc(20, 20, 14, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = theme.ink.css;
        ctx.lineWidth = 2.8;
        ctx.beginPath();
        ctx.arc(20, 20, 15, 0, Math.PI * 2);
        ctx.stroke();
        ctx.font = `800 12px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText("◆", 20, 20.5);
      });
      HA.ascii.bakeCanvasTexture(scene, `fx:bubble_pop:${id}:1`, LAYOUT.TEX_SIZE, LAYOUT.TEX_SIZE, (ctx) => {
        ctx.font = `800 10px ${HA.FONT_STACK}`;
        ctx.fillStyle = role.css;
        ctx.fillText("┌", 6, 7);
        ctx.fillText("┐", 34, 7);
        ctx.fillText("└", 6, 33);
        ctx.fillText("┘", 34, 33);
        ctx.fillStyle = theme.ink.css;
        ctx.fillText("▒×▒", 20, 20.5);
      });
      HA.ascii.bakeCanvasTexture(scene, `fx:bubble_pop:${id}:2`, LAYOUT.TEX_SIZE, LAYOUT.TEX_SIZE, (ctx) => {
        ctx.font = `800 9.5px ${HA.FONT_STACK}`;
        ctx.fillStyle = role.css;
        ctx.fillText("*", 9, 10);
        ctx.fillText("+", 31, 11);
        ctx.fillText("/", 10, 30);
        ctx.fillText("\\", 30, 29);
        ctx.fillStyle = theme.ink.css;
        ctx.fillText("·", 20, 20.5);
      });
    }

    HA.ascii.bakeSparkBank(scene);
  }

  class FrozenBubbleScene extends Phaser.Scene {
    constructor() {
      super({ key: "FrozenBubbleScene" });
      this.state = Logic.createInitialState({
        ...initPrefs,
        unlockedStage: loadUnlockedStage(),
        bestScore: initBest,
      });
      this.titleRow = 0;
      this.lastOverlayPhase = null;
      this.syslogText = "root@cryo08 :: ready — ←/→ aim, ↓ center, SPACE/↑ fire, SHIFT/E swap";
      this.hitStopMs = 0;
      this.hudSig = "";
      this.swapQueued = false;
      this.newRunQueued = false;
      this.prevPadX = false;
      this.lastAimClickDeg = 0;
      this.visualCeilY = C.CEIL_BASE_Y;
      this.freezeSweepRow = -1;
      this.freezeSweepActive = false;
      this.recoilOffset = 0;
      this.hudWarnFlash = false;
      this.prevPreviewBounces = 0;
    }

    create() {
      bakeAllTextures(this);

      HA.fx.applyCameraAtmosphere(this, theme, { bloomStrength: 1.05, bloomBlur: 0.8, vignetteStrength: 0.14 });
      HA.fx.createScanlineOverlay(this, C.WIDTH, C.HEIGHT, theme, 40);

      // Depth 0..1.5: Chrome, chamber, hex lattice
      this.add.image(C.CENTER_X, C.CENTER_Y, "bg:chrome").setDepth(0);
      this.add.image(C.CENTER_X, C.CHAMBER_TOP + LAYOUT.CHAMBER_H * 0.5, "bg:chamber").setDepth(1);
      this.hexGridTile = this.add
        .tileSprite(C.CENTER_X, C.CEIL_BASE_Y + 190, C.PLAY_W, 380, "bg:hex_grid")
        .setDepth(1.5);

      // Depth 2: Compressed void + twin piston rods
      this.compVoid = this.add
        .tileSprite(C.CENTER_X, C.CHAMBER_TOP, C.PLAY_W, 0, "bg:comp_void")
        .setOrigin(0.5, 0)
        .setDepth(2);
      this.pistonL = this.add
        .tileSprite(LAYOUT.PISTON_LX, C.CHAMBER_TOP, 24, 0, "comp:piston_rod")
        .setOrigin(0.5, 0)
        .setDepth(2.1);
      this.pistonR = this.add
        .tileSprite(LAYOUT.PISTON_RX, C.CHAMBER_TOP, 24, 0, "comp:piston_rod")
        .setOrigin(0.5, 0)
        .setDepth(2.1);

      // Depth 2.5: Danger line
      this.dangerLine = this.add.image(C.CENTER_X, C.DANGER_Y, "fx:danger_line:idle").setDepth(2.5);

      // Depth 3: Wall bounce flashes
      this.railFlashL = this.add.image(C.WALL_LEFT - 7, 260, "fx:rail_flash_l").setDepth(3).setAlpha(0);
      this.railFlashR = this.add.image(C.WALL_RIGHT + 7, 260, "fx:rail_flash_r").setDepth(3).setAlpha(0);

      // Depth 4: Stationary hex bubble pool (ZERO postFX!)
      this.gridPool = [];
      for (let i = 0; i < 112; i += 1) {
        this.gridPool.push(this.add.image(-50, -50, "bubble:norm:0").setDepth(4).setVisible(false));
      }

      // Depth 4.5: Dotted bank-shot laser aim guide
      this.aimGfx = this.add.graphics().setDepth(4.5);

      // Depth 5: Movable hydraulic compressor truss + cryo lock overlay
      this.compTruss = this.add
        .image(C.CENTER_X, C.CEIL_BASE_Y, "comp:truss")
        .setOrigin(0.5, 1)
        .setDepth(5);
      this.cryoOverlay = this.add
        .image(C.CENTER_X, C.CEIL_BASE_Y + 1, "comp:cryo_lock")
        .setOrigin(0.5, 1)
        .setDepth(5.1)
        .setVisible(false);

      // Depth 5.5..6: Turret carriage, dial, side hopper, pressure box, rotating barrel
      this.add.image(C.TURRET_X, 480, "turret:arc").setDepth(5.5);
      this.add.image(C.TURRET_X, 519, "turret:base").setDepth(5.6);
      this.add.image(LAYOUT.HOPPER_X, LAYOUT.HOPPER_Y, "turret:hopper").setDepth(5.5);
      this.add.image(LAYOUT.PRESS_X, LAYOUT.PRESS_Y, "turret:pressure_box").setDepth(5.5);

      const textRes = Math.min(window.devicePixelRatio || 1, 2);
      this.add
        .text(426, 512, "══►", { fontFamily: HA.FONT_STACK, fontSize: "9px", fontStyle: "bold", color: theme.accentAlt.css })
        .setOrigin(0.5)
        .setDepth(5.6)
        .setResolution(textRes);
      this.hopperSwapTxt = this.add
        .text(LAYOUT.HOPPER_X, 531, "[E] SWAP", { fontFamily: HA.FONT_STACK, fontSize: "7px", fontStyle: "bold", color: theme.muted.css })
        .setOrigin(0.5)
        .setDepth(5.6)
        .setResolution(textRes);
      this.pressNumTxt = this.add
        .text(LAYOUT.PRESS_X, 506, "09", { fontFamily: HA.FONT_STACK, fontSize: "14px", fontStyle: "bold", color: theme.ink.css })
        .setOrigin(0.5)
        .setDepth(5.6)
        .setResolution(textRes);
      this.pressBarTxt = this.add
        .text(LAYOUT.PRESS_X, 524, "[██████]", { fontFamily: HA.FONT_STACK, fontSize: "7px", fontStyle: "bold", color: theme.warn.css })
        .setOrigin(0.5)
        .setDepth(5.6)
        .setResolution(textRes);

      this.turretBarrel = this.add.image(C.TURRET_X, C.TURRET_Y, "turret:barrel").setOrigin(0.5, 0.73).setDepth(6);

      // Depth 6.5..7.5: Focal postFX slots (#1 loaded, #2 flying, #3 next, #4 special shine)
      this.nextSprite = this.add.image(LAYOUT.HOPPER_X, LAYOUT.HOPPER_Y + 3, "bubble:norm:1").setScale(0.74).setDepth(6.5);
      this.nextGlow = HA.fx.applySpriteGlow(this, this.nextSprite, theme.ok.int, theme, 1.1, 5);

      this.loadedSprite = this.add.image(C.TURRET_X, C.TURRET_Y, "bubble:norm:0").setDepth(6.6);
      this.loadedGlow = HA.fx.applySpriteGlow(this, this.loadedSprite, theme.danger.int, theme, 1.6, 7);

      this.flyingSprite = this.add.image(-50, -50, "bubble:norm:0").setDepth(7).setVisible(false);
      this.flyingGlow = HA.fx.applySpriteGlow(this, this.flyingSprite, theme.danger.int, theme, 2.0, 8);

      this.specialGlint = this.add.image(-50, -50, "bubble:exp:su:a").setDepth(7.5).setVisible(false);
      HA.fx.applySpriteShine(this, this.specialGlint, theme, 0.65);

      // Gravity-arc falling avalanche pool (zero postFX!)
      this.fallPool = [];
      for (let i = 0; i < 64; i += 1) {
        const sp = this.add.image(-50, -50, "bubble:norm:0").setDepth(7).setVisible(false);
        this.fallPool.push({ sp, active: false, x: 0, y: 0, vx: 0, vy: 0, vRot: 0, roleInt: theme.ink.int, sparkMs: 0, idx: 0 });
      }
      this.fallCursor = 0;

      // Depth 8: 3-frame ASCII pop overlays & danger-row warning brackets
      this.popPool = [];
      for (let i = 0; i < 32; i += 1) {
        const sp = this.add.image(-50, -50, "fx:bubble_pop:0:0").setDepth(8).setVisible(false);
        this.popPool.push({ sp, active: false, life: 0, roleKey: "0" });
      }
      this.popCursor = 0;

      this.warnPool = [];
      for (let i = 0; i < 16; i += 1) {
        this.warnPool.push(this.add.image(-50, -50, "fx:bubble_warn:a").setDepth(8).setVisible(false));
      }

      // Depth 10: Shared Phaser 3.90 ASCII spark emitter
      this.sparkEmitter = this.add.particles(0, 0, "fx:star", {
        emitting: false,
        lifespan: { min: 180, max: 380 },
        speed: { min: 55, max: 205 },
        scale: { start: 1.0, end: 0.2 },
        alpha: { start: 1, end: 0 },
        rotate: { min: -45, max: 45 },
      });
      this.sparkEmitter.setDepth(10);
      HA.fx.applySparkBlend(this.sparkEmitter, theme);

      // Depth 12: Pooled floating ASCII callouts + READY banner
      this.popupPool = [];
      for (let i = 0; i < 16; i += 1) {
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
        this.popupPool.push({ txt, active: false, life: 0, maxLife: 760, vy: -34 });
      }
      this.popupCursor = 0;

      this.readyBanner = this.add
        .text(C.CENTER_X, 340, "", {
          fontFamily: HA.FONT_STACK,
          fontSize: "15px",
          fontStyle: "bold",
          color: theme.warn.css,
          stroke: theme.bg.css,
          strokeThickness: 6,
          align: "center",
        })
        .setOrigin(0.5)
        .setDepth(12)
        .setResolution(textRes)
        .setVisible(false);

      // Depth 13: Flanking Cyberdeck telemetry bays & strips
      this.buildTelemetryHud(textRes);

      // Dedicated keyboard listener for Shift/E (SWAP) and N (New Run) — ZERO Alt, ZERO mouse aiming!
      this.onKeyDown = (e) => {
        if (e.altKey || e.ctrlKey || e.metaKey || e.repeat) return;
        const p = this.state.phase;
        if (e.code === "KeyN" && p === "game_over") {
          this.newRunQueued = true;
          return;
        }
        if ((e.code === "ShiftLeft" || e.code === "ShiftRight" || e.code === "KeyE") && (p === "aiming" || p === "ready")) {
          audio.unlock();
          this.swapQueued = true;
        }
      };
      window.addEventListener("keydown", this.onKeyDown);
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
          .text(x, y, text, { fontFamily: HA.FONT_STACK, fontSize: `${size}px`, fontStyle: "bold", color })
          .setOrigin(ox, oy)
          .setDepth(13)
          .setResolution(res);

      // Top & Bottom strips
      this.topLeftTxt = mk(34, LAYOUT.TOP_STRIP.cy, "", 10.5, theme.accent.css, 0, 0.5);
      this.topMidTxt = mk(C.CENTER_X, LAYOUT.TOP_STRIP.cy, "", 10.5, theme.accentAlt.css, 0.5, 0.5);
      this.topRightTxt = mk(926, LAYOUT.TOP_STRIP.cy, "", 10.5, theme.ok.css, 1, 0.5);
      this.botLogTxt = mk(34, LAYOUT.BOT_STRIP.cy, "", 10, theme.text.css, 0, 0.5);

      // Left Bay: CHAMBER // SYS
      const lx = LAYOUT.LEFT_BAY.cx;
      const ly = LAYOUT.LEFT_BAY.y;
      mk(lx, ly + 14, "CHAMBER // SYS", 10.5, theme.accentAlt.css);

      mk(lx, ly + 44, "HYDRAULIC PRESS", 9.5, theme.muted.css);
      this.compCountdownTxt = mk(lx, ly + 66, "DROP IN: 09 SHOTS", 11.5, theme.ink.css);
      this.compBarTxt = mk(lx, ly + 88, "[████████]", 10.5, theme.warn.css);
      this.compDepthTxt = mk(lx, ly + 112, "STEP 00 / 12", 9.5, theme.muted.css);
      this.compCryoTxt = mk(lx, ly + 134, "CRYO LOCK: STANDBY", 9.5, theme.accentAlt.css);
      this.compPressModeTxt = mk(lx, ly + 156, "PRESSURE: CLASSIC", 8.5, theme.muted.css);

      mk(lx, ly + 194, "PACKET KEY (ALIVE)", 9.5, theme.muted.css);
      this.colorKeyRows = [];
      for (let i = 0; i < PALETTE.length; i += 1) {
        const spec = PALETTE[i];
        const colX = i % 2 === 0 ? LAYOUT.LEFT_BAY.x + 22 : LAYOUT.LEFT_BAY.x + 158;
        const rowY = ly + 224 + Math.floor(i / 2) * 34;
        const txt = mk(colX, rowY, `${spec.glyph} ${spec.code} ×00`, 11, spec.role.css, 0, 0.5);
        this.colorKeyRows.push(txt);
      }
      mk(lx, ly + 344, "EXTINCT COLORS PRUNED", 8, theme.muted.css);

      mk(lx, ly + 386, "EXPLOIT CHARGE", 9.5, theme.muted.css);
      this.expBarTxt = mk(lx, ly + 410, "[░░░░░░░░] 0%", 10.5, theme.accentAlt.css);
      this.expLegend1 = mk(lx, ly + 438, "[SU] WILD · [X] 1-RING EMP", 8.5, theme.muted.css);
      this.expLegend2 = mk(lx, ly + 458, "[FRZ] +3 SHOTS CRYO LOCK", 8.5, theme.muted.css);
      this.expSwapHint = mk(lx, ly + 480, "[SHIFT / E] SWAP NEXT", 8.5, theme.accentAlt.css);

      // Right Bay: BALLISTICS // HUD
      const rx = LAYOUT.RIGHT_BAY.cx;
      const ry = LAYOUT.RIGHT_BAY.y;
      mk(rx, ry + 14, "BALLISTICS // HUD", 10.5, theme.accentAlt.css);

      mk(rx, ry + 44, "ACTIVE PAYLOAD", 9.5, theme.muted.css);
      this.loadedLabelTxt = mk(rx, ry + 68, "◆ SIG // DIAMOND", 11.5, theme.ink.css);
      mk(rx, ry + 94, "NEXT QUEUE", 8.5, theme.muted.css);
      this.nextLabelTxt = mk(rx, ry + 114, "▲ SYN // TRIANGLE", 10.5, theme.ok.css);
      this.shotsParTxt = mk(rx, ry + 136, "SHOTS 00 / PAR 16", 8.5, theme.muted.css);

      mk(rx, ry + 168, "TARGETING BUS", 9.5, theme.muted.css);
      this.angleTxt = mk(rx, ry + 192, "ANGLE: +0.0 DEG", 11.5, theme.ink.css);
      this.pathTxt = mk(rx, ry + 216, "PATH: DIRECT LINE", 9.5, theme.muted.css);
      this.streakTxt = mk(rx, ry + 242, "CHAIN: ×1 BASE", 11, theme.warn.css);
      this.aimModeTxt = mk(rx, ry + 266, "OPTICS: BANK LASER", 8.5, theme.accentAlt.css);

      mk(rx, ry + 312, "PURGE METRICS", 9.5, theme.muted.css);
      this.remTxt = mk(rx, ry + 336, "REMAINING: 30 PKT", 11, theme.ink.css);
      this.remBarTxt = mk(rx, ry + 358, "[░░░░░░░░]", 10.5, theme.ok.css);
      this.maxDropTxt = mk(rx, ry + 382, "MAX DROP: 00 PKT", 9, theme.muted.css);

      mk(rx, ry + 424, "SYS CONTROLS", 9, theme.muted.css);
      mk(rx, ry + 446, "A/D OR ◄/► : AIM", 8.5, theme.text.css);
      mk(rx, ry + 464, "S OR ▼ : CENTER 0 DEG", 8.5, theme.text.css);
      mk(rx, ry + 482, "SPACE / ▲ : FIRE", 8.5, theme.text.css);
    }

    spawnPopup(x, y, text, colorCss) {
      const slot = this.popupPool[this.popupCursor];
      this.popupCursor = (this.popupCursor + 1) % this.popupPool.length;
      slot.active = true;
      slot.life = 0;
      slot.txt.setText(text).setColor(colorCss).setPosition(x, y).setAlpha(1).setVisible(true);
    }

    spawnPopAnim(x, y, bubble) {
      const slot = this.popPool[this.popCursor];
      this.popCursor = (this.popCursor + 1) % this.popPool.length;
      const roleKey = bubble && bubble.kind === "std" ? String(bubble.color) : "exp";
      slot.active = true;
      slot.life = 0;
      slot.roleKey = roleKey;
      slot.sp.setTexture(`fx:bubble_pop:${roleKey}:0`).setPosition(x, y).setVisible(true);
    }

    spawnFallingBubble(item, impactX, idx) {
      const slot = this.fallPool[this.fallCursor];
      this.fallCursor = (this.fallCursor + 1) % this.fallPool.length;
      const role = roleForBubble(item.bubble);
      const jitter = ((idx * 37) % 100) / 100 - 0.5;
      slot.active = true;
      slot.x = item.x;
      slot.y = item.y;
      slot.vx = Math.max(-110, Math.min(110, (item.x - impactX) * 0.45)) + jitter * 70;
      slot.vy = -90 - ((idx * 23) % 70);
      slot.vRot = jitter * 4.5;
      slot.roleInt = role.int;
      slot.sparkMs = 0;
      slot.idx = idx;
      slot.sp
        .setTexture(textureKeyForBubble(item.bubble, this.time.now, false))
        .setPosition(item.x, item.y)
        .setRotation(0)
        .setAlpha(1)
        .setVisible(true);
    }

    flashRail(side, y) {
      if (theme.reducedMotion) return;
      const sp = side === "left" ? this.railFlashL : this.railFlashR;
      this.tweens.killTweensOf(sp);
      sp.setPosition(side === "left" ? C.WALL_LEFT - 7 : C.WALL_RIGHT + 7, y).setAlpha(1).setScale(1, 1);
      this.tweens.add({ targets: sp, alpha: 0, scaleY: 1.35, duration: 220, ease: "Cubic.easeOut" });
    }

    setSyslog(msg) {
      this.syslogText = msg;
    }

    persistBest() {
      const key = Logic.bestKey(this.state.config);
      const saved = HA.storage.setBest(key, this.state.bestScore);
      this.state.bestScore = Math.max(this.state.bestScore, saved);
    }

    resetVisualsForStage() {
      this.visualCeilY = Logic.ceilingY(this.state.compressorSteps);
      this.freezeSweepActive = false;
      this.freezeSweepRow = -1;
      for (const f of this.fallPool) {
        f.active = false;
        f.sp.setVisible(false);
      }
      for (const p of this.popPool) {
        p.active = false;
        p.sp.setVisible(false);
      }
    }

    startNewRun(overrideStage = null) {
      audio.unlock();
      savePrefs(this.state.config);
      const best = HA.storage.getBest(Logic.bestKey(this.state.config));
      Logic.setConfig(this.state, { bestScore: best });
      Logic.startRun(this.state, overrideStage);
      this.resetVisualsForStage();
      this.setSyslog(
        this.state.config.mode === "nodes"
          ? `boot N${formatStage(this.state.stage)} :: ${this.state.nodeName} (${this.state.totalBubbles} pkts)`
          : `boot ENDLESS :: ${this.state.config.pressure.toUpperCase()} pressure · ${this.state.totalBubbles} pkts`
      );
      audio.uiTick();
      this.syncEntities(this.time.now);
      this.syncTelemetry();
      this.syncHud();
      this.syncOverlay(true);
    }

    continueCurrentStage() {
      audio.unlock();
      Logic.continueStage(this.state);
      this.resetVisualsForStage();
      this.setSyslog(`checkpoint N${formatStage(this.state.stage)} :: resumed at ${formatScore(this.state.score)}`);
      audio.uiTick();
      this.syncEntities(this.time.now);
      this.syncTelemetry();
      this.syncHud();
      this.syncOverlay(true);
    }

    proceedNextStage() {
      audio.unlock();
      Logic.advanceStage(this.state);
      this.resetVisualsForStage();
      this.setSyslog(`mounted N${formatStage(this.state.stage)} :: ${this.state.nodeName} (${this.state.totalBubbles} pkts)`);
      audio.uiTick();
      this.syncEntities(this.time.now);
      this.syncTelemetry();
      this.syncHud();
      this.syncOverlay(true);
    }

    mutateTitleOption(row, delta) {
      const cfg = this.state.config;
      if (row === 0) {
        const choices = [];
        for (let i = 1; i <= this.state.unlockedStage; i += 1) {
          choices.push({ mode: "nodes", startStage: i });
        }
        choices.push({ mode: "endless", startStage: cfg.startStage });
        let idx =
          cfg.mode === "endless"
            ? choices.length - 1
            : Math.max(0, Math.min(this.state.unlockedStage - 1, cfg.startStage - 1));
        idx = (idx + delta + choices.length) % choices.length;
        Logic.setConfig(this.state, choices[idx]);
      } else if (row === 1) {
        const list = ["hack", "pure"];
        Logic.setConfig(this.state, { mod: list[(list.indexOf(cfg.mod) + delta + list.length) % list.length] });
      } else if (row === 2) {
        const list = ["classic", "hard"];
        Logic.setConfig(this.state, { pressure: list[(list.indexOf(cfg.pressure) + delta + list.length) % list.length] });
      } else if (row === 3) {
        const list = ["bank", "short"];
        Logic.setConfig(this.state, { aim: list[(list.indexOf(cfg.aim) + delta + list.length) % list.length] });
      }

      savePrefs(this.state.config);
      Logic.setConfig(this.state, { bestScore: HA.storage.getBest(Logic.bestKey(this.state.config)) });
      this.resetVisualsForStage();
      this.syncEntities(this.time.now);
      this.syncTelemetry();
      this.syncHud();
      this.syncOverlay(true);
      audio.uiTick();
    }

    handleEvents(events) {
      for (const ev of events) {
        if (ev.type === "swap") {
          sfx.swap();
          this.setSyslog(`swapped queue :: loaded ${labelForBubble(ev.current)}`);
        } else if (ev.type === "launch") {
          sfx.launch(ev.isExploit);
          // Barrel recoil kickback
          if (!theme.reducedMotion) {
            this.recoilOffset = 7;
            this.tweens.add({
              targets: this,
              recoilOffset: 0,
              duration: 135,
              ease: "Back.easeOut",
            });
          }
          const deg = ev.angleDeg - 90;
          const col = roleForBubble(ev.bubble);
          HA.ascii.emitSparks(this.sparkEmitter, {
            x: C.TURRET_X + Math.sin((ev.angleDeg * Math.PI) / 180) * 28,
            y: C.TURRET_Y - Math.cos((ev.angleDeg * Math.PI) / 180) * 28,
            angleMin: deg - 26,
            angleMax: deg + 26,
            speedMin: 60,
            speedMax: 150,
            colorInt: col.int,
            count: 5,
            keys: ["fx:dot", "fx:plus"],
            reducedMotion: theme.reducedMotion,
          });
        } else if (ev.type === "wall_bounce") {
          sfx.ricochet(ev.bounces);
          this.flashRail(ev.side, ev.y);
          HA.fx.spawnRing(this, ev.x, ev.y, theme.accentAlt.int, {
            startR: 4,
            endR: 26,
            duration: 170,
            lineWidth: 1.8,
            depth: 9,
            theme,
          });
          HA.ascii.emitSparks(this.sparkEmitter, {
            x: ev.x,
            y: ev.y,
            angleMin: ev.side === "left" ? -55 : 125,
            angleMax: ev.side === "left" ? 55 : 235,
            speedMin: 65,
            speedMax: 165,
            colorInt: theme.accentAlt.int,
            count: 7,
            keys: ["fx:star", "fx:plus", "fx:dot"],
            reducedMotion: theme.reducedMotion,
          });
        } else if (ev.type === "snap") {
          sfx.snap();
          HA.ascii.emitSparks(this.sparkEmitter, {
            x: ev.x,
            y: ev.y,
            colorInt: roleForBubble(ev.bubble).int,
            count: 4,
            keys: ["fx:dot"],
            reducedMotion: theme.reducedMotion,
          });
        } else if (ev.type === "emp_blast") {
          sfx.empBlast();
          this.hitStopMs = 40;
          HA.fx.cameraPunch(this, 1.028, 130, theme);
          HA.fx.cameraFlash(this, theme.danger, 95, theme);
          HA.fx.spawnRing(this, ev.x, ev.y, theme.danger.int, {
            startR: 10,
            endR: 96,
            duration: 300,
            lineWidth: 2.6,
            depth: 9,
            theme,
          });
          this.spawnPopup(ev.x, ev.y - 14, `[EMP] PURGE ${ev.count}!`, theme.danger.css);
        } else if (ev.type === "cryo_lock") {
          sfx.cryoLock();
          HA.fx.cameraFlash(this, theme.accentAlt, 85, theme);
          HA.fx.spawnRing(this, ev.x, ev.y, theme.accentAlt.int, {
            startR: 8,
            endR: 72,
            duration: 280,
            lineWidth: 2.2,
            depth: 9,
            theme,
          });
          this.spawnPopup(ev.x, ev.y - 12, `[FRZ] LOCK ${ev.freezeShots}T`, theme.accentAlt.css);
          this.setSyslog(`cryo-lock engaged :: compressor frozen for ${ev.freezeShots} shots`);
        } else if (ev.type === "pop") {
          const totalPts = ev.popPts + ev.dropPts + ev.bankPts;
          const impactRole = ev.popped[0] ? roleForBubble(ev.popped[0].bubble) : theme.ok;

          // Staggered 35ms BFS pop wave
          ev.popped.forEach((p, idx) => {
            const delay = theme.reducedMotion ? 0 : Math.min(180, p.dist * 35);
            const runPop = () => {
              this.spawnPopAnim(p.x, p.y, p.bubble);
              HA.ascii.emitSparks(this.sparkEmitter, {
                x: p.x,
                y: p.y,
                colorInt: roleForBubble(p.bubble).int,
                count: 6,
                keys: ["fx:star", "fx:plus", "fx:chunk", "fx:dot"],
                reducedMotion: theme.reducedMotion,
              });
              if (idx < 6) sfx.pop(idx, ev.streak);
            };
            if (delay > 0) this.time.delayedCall(delay, runPop);
            else runPop();
          });

          if (!ev.isEmp) {
            HA.fx.spawnRing(this, ev.impactX, ev.impactY, impactRole.int, {
              startR: 8,
              endR: ev.popped.length >= 5 ? 64 : 46,
              duration: 220,
              lineWidth: 2.2,
              depth: 9,
              theme,
            });
          }

          if (ev.popped.length >= 5 || ev.dropped.length >= 4) {
            this.hitStopMs = 35;
            HA.fx.cameraPunch(this, 1.022, 110, theme);
          }

          // Gravity-arc avalanche drops
          ev.dropped.forEach((d, idx) => {
            this.spawnFallingBubble(d, ev.impactX, idx);
          });

          if (ev.bankPts > 0) {
            this.spawnPopup(ev.impactX, ev.impactY - 26, `BANK +${ev.bankPts}`, theme.accentAlt.css);
          }
          if (ev.dropped.length > 0) {
            this.spawnPopup(ev.impactX, ev.impactY - 8, `DROP ${ev.dropped.length} (+${ev.dropPts})`, theme.warn.css);
          } else {
            this.spawnPopup(ev.impactX, ev.impactY - 10, `+${totalPts}`, impactRole.css);
          }

          const bankTag = ev.bounces > 0 ? "BANK SHOT! " : "";
          const dropTag = ev.dropped.length > 0 ? ` + ${ev.dropped.length} avalanche` : "";
          this.setSyslog(`${bankTag}purged ${ev.popped.length} pkts${dropTag} (+${totalPts})`);
        } else if (ev.type === "exploit_ready") {
          this.setSyslog(`exploit charged :: ${labelForBubble(ev.bubble)} queued in NEXT`);
        } else if (ev.type === "compressor_warn") {
          sfx.compressorWarn();
          this.setSyslog("WARNING: hydraulic press drops on next shot!");
        } else if (ev.type === "compressor_drop") {
          sfx.compressorSlam();
          const targetY = Logic.ceilingY(ev.steps);
          if (theme.reducedMotion) {
            this.visualCeilY = targetY;
          } else {
            this.tweens.killTweensOf(this);
            this.tweens.add({ targets: this, visualCeilY: targetY, duration: 140, ease: "Cubic.easeIn" });
          }
          HA.fx.cameraShake(this, 160, 0.006, theme);
          HA.ascii.emitSparks(this.sparkEmitter, {
            x: C.WALL_LEFT + 6,
            y: targetY,
            colorInt: theme.warn.int,
            count: 6,
            keys: ["fx:shade", "fx:dot"],
            reducedMotion: theme.reducedMotion,
          });
          HA.ascii.emitSparks(this.sparkEmitter, {
            x: C.WALL_RIGHT - 6,
            y: targetY,
            colorInt: theme.warn.int,
            count: 6,
            keys: ["fx:shade", "fx:dot"],
            reducedMotion: theme.reducedMotion,
          });
          this.setSyslog(`hydraulic press slammed to depth ${String(ev.steps).padStart(2, "0")}/${C.DANGER_ROW}`);
        } else if (ev.type === "row_injected") {
          sfx.compressorSlam();
          HA.fx.cameraShake(this, 130, 0.005, theme);
          this.setSyslog(`wave ${String(ev.wave).padStart(2, "0")} injected :: new packet row at ceiling`);
        } else if (ev.type === "stage_clear") {
          sfx.stageClear();
          saveUnlockedStage(ev.unlockedStage);
          this.persistBest();
          HA.fx.cameraPunch(this, 1.03, 180, theme);
          HA.fx.cameraFlash(this, theme.ok, 130, theme);
          HA.fx.spawnRing(this, C.CENTER_X, 260, theme.ok.int, { startR: 14, endR: 120, duration: 360, lineWidth: 2.8, depth: 9, theme });
          this.time.delayedCall(90, () => {
            HA.fx.spawnRing(this, C.CENTER_X, 260, theme.accentAlt.int, { startR: 10, endR: 88, duration: 300, lineWidth: 2.2, depth: 9, theme });
          });
          HA.ascii.emitSparks(this.sparkEmitter, {
            x: C.CENTER_X,
            y: 260,
            colorInt: theme.ok.int,
            count: 26,
            keys: ["fx:star", "fx:plus", "fx:chunk"],
            reducedMotion: theme.reducedMotion,
          });
          this.setSyslog(`N${formatStage(ev.stage)} PURGED :: +${ev.bonus} bonus · unlocked N${formatStage(ev.unlockedStage)}`);
        } else if (ev.type === "danger_breach") {
          sfx.freezeOver();
          HA.fx.cameraShake(this, 190, 0.0065, theme);
          HA.fx.cameraFlash(this, theme.danger, 120, theme);
          this.freezeSweepActive = true;
          this.freezeSweepRow = C.MAX_GRID_ROWS - 1;
          this.setSyslog("OVERFLOW BREACH :: chamber cryo-locked!");
        } else if (ev.type === "game_over") {
          this.persistBest();
        }
      }
    }

    syncEntities(time) {
      const s = this.state;

      // Compressor visual geometry
      const ceilY = this.visualCeilY;
      const voidH = Math.max(0, ceilY - C.COMP_H - C.CHAMBER_TOP);
      this.compVoid.setSize(C.PLAY_W, voidH).setVisible(voidH > 0);
      this.pistonL.setSize(24, voidH).setVisible(voidH > 0);
      this.pistonR.setSize(24, voidH).setVisible(voidH > 0);
      this.hexGridTile.tilePositionY = -(ceilY - C.CEIL_BASE_Y);

      const warnPress = s.shotsUntilDrop <= 1 && s.freezeShots === 0 && s.phase !== "title";
      const trussJitter = warnPress && !theme.reducedMotion ? Math.sin(time * 0.055) * 1.4 : 0;
      this.compTruss
        .setTexture(warnPress ? "comp:truss_warn" : "comp:truss")
        .setPosition(C.CENTER_X + trussJitter, ceilY);
      this.cryoOverlay.setPosition(C.CENTER_X, ceilY + 1).setVisible(s.freezeShots > 0);

      // Render grid bubbles + danger-row warning brackets
      let used = 0;
      let warnUsed = 0;
      let highestRow = -1;
      const warnFrame = Math.floor(time / 160) % 2 === 0 ? "a" : "b";

      for (let r = 0; r < C.MAX_GRID_ROWS; r += 1) {
        const cols = Logic.rowCols(r, s.rowParityOffset);
        for (let c = 0; c < cols; c += 1) {
          const cell = s.grid[r][c];
          if (!cell) continue;
          const effRow = r + s.compressorSteps;
          if (effRow > highestRow) highestRow = effRow;

          const sp = this.gridPool[used];
          if (!sp) continue;
          used += 1;

          const px = Logic.cellCenterX(r, c, s.rowParityOffset);
          const py = ceilY + C.BUBBLE_R + r * C.ROW_H;
          const isFrozen = s.phase === "game_over" || (this.freezeSweepActive && r >= this.freezeSweepRow);
          const quiver = !theme.reducedMotion && effRow >= C.MAX_LEGAL_ROW && !isFrozen ? Math.sin(time * 0.045 + c) * 1.2 : 0;

          sp.setTexture(textureKeyForBubble(cell, time, isFrozen))
            .setPosition(px + quiver, py)
            .setVisible(true);

          if (!isFrozen && (effRow >= C.MAX_LEGAL_ROW || (effRow === C.MAX_LEGAL_ROW - 1 && warnPress))) {
            const wsp = this.warnPool[warnUsed];
            if (wsp) {
              warnUsed += 1;
              wsp.setTexture(`fx:bubble_warn:${warnFrame}`).setPosition(px + quiver, py).setVisible(true);
            }
          }
        }
      }
      for (let i = used; i < this.gridPool.length; i += 1) {
        if (this.gridPool[i].visible) this.gridPool[i].setVisible(false);
        else break;
      }
      for (let i = warnUsed; i < this.warnPool.length; i += 1) {
        if (this.warnPool[i].visible) this.warnPool[i].setVisible(false);
        else break;
      }

      // Overflow danger line alert state
      const dangerAlert = highestRow >= C.MAX_LEGAL_ROW - 1;
      this.dangerLine.setTexture(dangerAlert ? "fx:danger_line:alert" : "fx:danger_line:idle");
      this.dangerLine.setAlpha(
        dangerAlert && !theme.reducedMotion ? 0.65 + 0.35 * Math.sin(time * 0.012) : 0.9
      );

      // Rotating railgun turret + recoil
      const rad = (s.angleDeg * Math.PI) / 180;
      const rx = C.TURRET_X - Math.sin(rad) * this.recoilOffset;
      const ry = C.TURRET_Y + Math.cos(rad) * this.recoilOffset;
      this.turretBarrel.setPosition(rx, ry).setRotation(rad);

      // Loaded & Next bubbles + single special exploit shine tracker
      let exploitTrackX = -100;
      let exploitTrackY = -100;
      let exploitKey = null;

      if (s.currentBubble && s.phase !== "stage_clear") {
        const lKey = textureKeyForBubble(s.currentBubble, time, s.phase === "game_over");
        this.loadedSprite.setTexture(lKey).setPosition(C.TURRET_X, C.TURRET_Y).setVisible(true);
        if (this.loadedGlow) this.loadedGlow.color = roleForBubble(s.currentBubble).int;
        if (s.currentBubble.kind !== "std" && s.phase !== "game_over") {
          exploitTrackX = C.TURRET_X;
          exploitTrackY = C.TURRET_Y;
          exploitKey = lKey;
        }
      } else {
        this.loadedSprite.setVisible(false);
      }

      if (s.nextBubble && s.phase !== "stage_clear") {
        const nKey = textureKeyForBubble(s.nextBubble, time, s.phase === "game_over");
        this.nextSprite.setTexture(nKey).setVisible(true);
        if (this.nextGlow) this.nextGlow.color = roleForBubble(s.nextBubble).int;
      } else {
        this.nextSprite.setVisible(false);
      }

      // Flying shot bubble
      if (s.shot) {
        const fKey = textureKeyForBubble(s.shot.bubble, time, false);
        this.flyingSprite.setTexture(fKey).setPosition(s.shot.x, s.shot.y).setVisible(true);
        if (this.flyingGlow) this.flyingGlow.color = roleForBubble(s.shot.bubble).int;
        if (s.shot.bubble.kind !== "std") {
          exploitTrackX = s.shot.x;
          exploitTrackY = s.shot.y;
          exploitKey = fKey;
        }
      } else {
        this.flyingSprite.setVisible(false);
      }

      if (exploitKey) {
        this.specialGlint.setTexture(exploitKey).setPosition(exploitTrackX, exploitTrackY).setVisible(true);
      } else {
        this.specialGlint.setVisible(false);
      }

      // Dotted bank-shot aiming guide
      this.aimGfx.clear();
      if ((s.phase === "aiming" || s.phase === "ready") && s.currentBubble) {
        const preview = Logic.computeAimPreview(s);
        this.prevPreviewBounces = preview.bounces;
        const aimRole = roleForBubble(s.currentBubble);
        const phase = theme.reducedMotion ? 0 : (time * 0.042) % 12;

        for (let seg = 0; seg < preview.points.length - 1; seg += 1) {
          const p0 = preview.points[seg];
          const p1 = preview.points[seg + 1];
          const segLen = Math.hypot(p1.x - p0.x, p1.y - p0.y);
          if (segLen < 1) continue;
          const dx = (p1.x - p0.x) / segLen;
          const dy = (p1.y - p0.y) / segLen;
          const segAlpha = seg === 0 ? 0.85 : 0.6;
          this.aimGfx.fillStyle(aimRole.int, segAlpha);
          for (let d = seg === 0 ? 28 + phase : phase; d < segLen; d += 12) {
            this.aimGfx.fillRect(p0.x + dx * d - 1.5, p0.y + dy * d - 1.5, 3, 3);
          }

          if (p1.bounce) {
            // Wall reflection bounce diamond
            this.aimGfx.lineStyle(2, theme.accentAlt.int, 0.92);
            this.aimGfx.beginPath();
            this.aimGfx.moveTo(p1.x, p1.y - 7);
            this.aimGfx.lineTo(p1.x + 7, p1.y);
            this.aimGfx.lineTo(p1.x, p1.y + 7);
            this.aimGfx.lineTo(p1.x - 7, p1.y);
            this.aimGfx.closePath();
            this.aimGfx.strokePath();
            this.aimGfx.fillStyle(theme.ink.int, 0.95);
            this.aimGfx.fillRect(p1.x - 1.5, p1.y - 1.5, 3, 3);
          }
        }

        // Subtle landing snap ghost reticle in BANK mode
        if (s.config.aim === "bank" && preview.snapCell) {
          const sx = Logic.cellCenterX(preview.snapCell.r, preview.snapCell.c, s.rowParityOffset);
          const sy = ceilY + C.BUBBLE_R + preview.snapCell.r * C.ROW_H;
          this.aimGfx.lineStyle(1.6, aimRole.int, 0.55);
          this.aimGfx.strokeCircle(sx, sy, 15);
          this.aimGfx.beginPath();
          this.aimGfx.moveTo(sx - 4, sy); this.aimGfx.lineTo(sx + 4, sy);
          this.aimGfx.moveTo(sx, sy - 4); this.aimGfx.lineTo(sx, sy + 4);
          this.aimGfx.strokePath();
        }
      }

      // READY banner
      if (s.phase === "ready") {
        const msg =
          s.config.mode === "nodes"
            ? `NODE ${formatStage(s.stage)} :: ${s.nodeName}\nREADY!`
            : `ENDLESS SURVIVAL :: ${s.config.pressure.toUpperCase()}\nREADY!`;
        this.readyBanner.setText(msg).setVisible(true);
      } else {
        this.readyBanner.setVisible(false);
      }
    }

    syncTelemetry() {
      const s = this.state;

      // Top & Bottom strips
      this.topLeftTxt.setText(
        s.config.mode === "nodes"
          ? `root@cryo08 :: N${formatStage(s.stage)} [${s.nodeName}]`
          : `root@cryo08 :: ENDLESS [WAVE ${formatStage(s.endlessWaves + 1)}]`
      );
      this.topMidTxt.setText("FROZEN BUBBLE // PACKET PURGE");
      if (s.freezeShots > 0) {
        this.topRightTxt.setText(`CRYO-LOCKED ${s.freezeShots}T`).setColor(theme.accentAlt.css);
      } else if (s.shotsUntilDrop <= 1) {
        this.topRightTxt.setText("PRESSURE: CRITICAL").setColor(theme.danger.css);
      } else {
        this.topRightTxt.setText(`ALIVE: ${s.aliveColors.length} COL · ${s.totalBubbles} PKT`).setColor(theme.ok.css);
      }
      this.botLogTxt.setText(`> KERNEL_LOG: ${this.syslogText}`);

      // Chamber pressure lamp + swap tag
      this.hopperSwapTxt.setText(s.config.mod === "hack" ? "[E] SWAP" : "QUEUE");
      if (s.freezeShots > 0) {
        this.pressNumTxt.setText("FRZ").setColor(theme.accentAlt.css);
        this.pressBarTxt.setText(asciiBar(s.freezeShots / C.FREEZE_MAX_SHOTS, 6)).setColor(theme.accentAlt.css);
      } else {
        const low = s.shotsUntilDrop <= 1;
        this.pressNumTxt.setText(String(s.shotsUntilDrop).padStart(2, "0")).setColor(low ? theme.danger.css : theme.ink.css);
        this.pressBarTxt
          .setText(asciiBar(s.shotsUntilDrop / Math.max(1, s.dropInterval), 6))
          .setColor(low ? theme.danger.css : theme.warn.css);
      }

      // Left bay: Hydraulic Press + Alive Color Key + Exploit Charge
      if (s.freezeShots > 0) {
        this.compCountdownTxt.setText(`CRYO LOCK: ${s.freezeShots} SHOTS`).setColor(theme.accentAlt.css);
        this.compBarTxt.setText(asciiBar(s.freezeShots / C.FREEZE_MAX_SHOTS, 8)).setColor(theme.accentAlt.css);
        this.compCryoTxt.setText("PISTON FROZEN").setColor(theme.accentAlt.css);
      } else {
        const low = s.shotsUntilDrop <= 1;
        this.compCountdownTxt
          .setText(`DROP IN: ${String(s.shotsUntilDrop).padStart(2, "0")} SHOTS`)
          .setColor(low ? theme.danger.css : theme.ink.css);
        this.compBarTxt
          .setText(asciiBar(s.shotsUntilDrop / Math.max(1, s.dropInterval), 8))
          .setColor(low ? theme.danger.css : theme.warn.css);
        this.compCryoTxt.setText(low ? "SLAM IMMINENT!" : "CRYO LOCK: STANDBY").setColor(low ? theme.danger.css : theme.muted.css);
      }
      this.compDepthTxt.setText(
        s.config.mode === "nodes"
          ? `DEPTH: ${String(s.compressorSteps).padStart(2, "0")} / ${C.DANGER_ROW}`
          : `INJECTED WAVES: ${String(s.endlessWaves).padStart(2, "0")}`
      );
      this.compPressModeTxt.setText(`PRESSURE: ${s.config.pressure.toUpperCase()} (${s.dropInterval}T)`);

      for (let i = 0; i < PALETTE.length; i += 1) {
        const spec = PALETTE[i];
        const cnt = s.colorCounts[i] || 0;
        this.colorKeyRows[i]
          .setText(cnt > 0 ? `${spec.glyph} ${spec.code} ×${String(cnt).padStart(2, "0")}` : `${spec.glyph} ${spec.code} ···`)
          .setColor(cnt > 0 ? spec.role.css : theme.muted.css);
      }

      if (s.config.mod === "hack") {
        this.expBarTxt.setText(`${asciiBar(s.exploitCharge / 100, 8)} ${Math.round(s.exploitCharge)}%`).setColor(theme.accentAlt.css);
        this.expSwapHint.setText("[SHIFT / E] SWAP NEXT").setColor(theme.accentAlt.css);
      } else {
        this.expBarTxt.setText("[────────] PURE").setColor(theme.muted.css);
        this.expSwapHint.setText("PURE RULES (NO MODS)").setColor(theme.muted.css);
      }

      // Right bay: Ballistics & Purge Metrics
      this.loadedLabelTxt.setText(labelForBubble(s.currentBubble)).setColor(roleForBubble(s.currentBubble).css);
      this.nextLabelTxt.setText(labelForBubble(s.nextBubble)).setColor(roleForBubble(s.nextBubble).css);
      this.shotsParTxt.setText(
        s.config.mode === "nodes"
          ? `SHOTS ${String(s.stageShots).padStart(2, "0")} / PAR ${String(s.parShots).padStart(2, "0")}`
          : `TOTAL SHOTS: ${String(s.shotsTakenTotal).padStart(3, "0")}`
      );

      const sign = s.angleDeg > 0.05 ? "+" : "";
      this.angleTxt.setText(`ANGLE: ${sign}${s.angleDeg.toFixed(1)} DEG`);
      this.pathTxt
        .setText(this.prevPreviewBounces > 0 ? "PATH: 1-WALL BANK" : "PATH: DIRECT LINE")
        .setColor(this.prevPreviewBounces > 0 ? theme.accentAlt.css : theme.muted.css);
      const mult = s.config.mod === "hack" ? Math.min(5, Math.max(1, s.streak)) : 1;
      this.streakTxt
        .setText(s.config.mod === "hack" ? `CHAIN: ×${mult} STREAK` : "CHAIN: PURE ×1")
        .setColor(mult >= 3 ? theme.ok.css : s.config.mod === "hack" ? theme.warn.css : theme.muted.css);
      this.aimModeTxt.setText(s.config.aim === "bank" ? "OPTICS: BANK LASER" : "OPTICS: SHORT SIGHT");

      this.remTxt.setText(`REMAINING: ${String(s.totalBubbles).padStart(2, "0")} PKT`);
      const clearFrac =
        s.initialBubbles > 0 ? Math.max(0, 1 - s.totalBubbles / Math.max(1, s.initialBubbles)) : 0;
      this.remBarTxt.setText(asciiBar(clearFrac, 8));
      this.maxDropTxt.setText(`MAX DROP: ${String(s.maxAvalanche).padStart(2, "0")} PKT`);
    }

    syncHud() {
      const s = this.state;
      const badge = Logic.modeBadge(s.config, s.stage);
      const dropVal = s.freezeShots > 0 ? `F${s.freezeShots}` : String(s.shotsUntilDrop).padStart(2, "0");
      const rightText = `${String(s.totalBubbles).padStart(2, "0")} PKT`;
      const muted = audio.isMuted();
      const sig = `${s.phase}|${badge}|${s.score}|${dropVal}|${s.bestScore}|${rightText}|${muted}`;
      if (sig === this.hudSig) return;
      this.hudSig = sig;

      shell.setHud({
        phase: s.phase,
        stage: badge,
        values: {
          score: formatScore(s.score),
          drop: dropVal,
          best: formatScore(s.bestScore),
        },
        tones: {
          drop: s.freezeShots > 0 ? "info" : s.shotsUntilDrop <= 1 ? "danger" : "",
        },
        livesText: rightText,
        livesLow: s.shotsUntilDrop <= 1 && s.freezeShots === 0,
        muted,
      });

      if (s.phase === "title") shell.setKeys(TITLE_KEYS);
      else shell.setKeys(s.config.mod === "hack" ? PLAY_KEYS_HACK : PLAY_KEYS_PURE);
    }

    syncOverlay(force = false) {
      const s = this.state;
      if (!force && this.lastOverlayPhase === s.phase) return;
      this.lastOverlayPhase = s.phase;

      if (s.phase === "ready" || s.phase === "aiming" || s.phase === "firing" || s.phase === "resolving") {
        shell.hideOverlay();
        return;
      }

      if (s.phase === "title") {
        const cfg = s.config;
        const pickOpt = (rowIdx, partial, reset = false) => {
          this.titleRow = rowIdx;
          Logic.setConfig(s, partial);
          savePrefs(s.config);
          Logic.setConfig(s, { bestScore: HA.storage.getBest(Logic.bestKey(s.config)) });
          if (reset) this.resetVisualsForStage();
          this.syncEntities(this.time.now);
          this.syncTelemetry();
          this.syncHud();
          this.syncOverlay(true);
          audio.uiTick();
        };

        // Compact stepper pill on Row 0 so 8 unlocked nodes NEVER wrap on 640x420!
        const nodeLabel = s.unlockedStage > 1 ? `◄ N${formatStage(cfg.startStage)} ►` : "NODES";
        const modeOpts = [
          {
            label: nodeLabel,
            active: cfg.mode === "nodes",
            onClick: () => {
              if (cfg.mode === "nodes" && s.unlockedStage > 1) {
                const next = (cfg.startStage % s.unlockedStage) + 1;
                pickOpt(0, { mode: "nodes", startStage: next }, true);
              } else {
                pickOpt(0, { mode: "nodes" }, true);
              }
            },
          },
          {
            label: "ENDLESS",
            active: cfg.mode === "endless",
            onClick: () => pickOpt(0, { mode: "endless" }, true),
          },
        ];

        const launchLabel =
          cfg.mode === "nodes" ? `Launch Node ${formatStage(cfg.startStage)}` : "Launch Endless";

        shell.showOverlay({
          badge: "HAYATO // ARCADE-08",
          asciiArt: TITLE_ASCII,
          subtitle: "Bank shots, purge 3+ packets, trigger avalanches.",
          configRows: [
            { label: "MODE", focused: this.titleRow === 0, options: modeOpts },
            {
              label: "MODS",
              focused: this.titleRow === 1,
              options: [
                { label: "HACK", active: cfg.mod === "hack", onClick: () => pickOpt(1, { mod: "hack" }) },
                { label: "PURE", active: cfg.mod === "pure", onClick: () => pickOpt(1, { mod: "pure" }) },
              ],
            },
            {
              label: "PRESSURE",
              focused: this.titleRow === 2,
              options: [
                { label: "CLASSIC", active: cfg.pressure === "classic", onClick: () => pickOpt(2, { pressure: "classic" }, true) },
                { label: "HARD", active: cfg.pressure === "hard", onClick: () => pickOpt(2, { pressure: "hard" }, true) },
              ],
            },
            {
              label: "AIM",
              focused: this.titleRow === 3,
              options: [
                { label: "BANK", active: cfg.aim === "bank", onClick: () => pickOpt(3, { aim: "bank" }) },
                { label: "SHORT", active: cfg.aim === "short", onClick: () => pickOpt(3, { aim: "short" }) },
              ],
            },
          ],
          stats: [
            ["BEST", formatScore(s.bestScore), "ok"],
            ["UNLOCKED", `N${formatStage(s.unlockedStage)}`, "accent"],
            ["DROP", `${s.dropInterval} SHOTS`, ""],
          ],
          actions: [
            { key: "SPACE", label: launchLabel, primary: true, onClick: () => this.startNewRun() },
            { key: "ESC", label: "Library", onClick: () => HA.quitToLibrary(shell) },
          ],
        });
        return;
      }

      if (s.phase === "paused") {
        shell.showOverlay({
          badge: "CHAMBER SUSPENDED",
          title: "PAUSED",
          subtitle: `${Logic.modeBadge(s.config, s.stage)} · ${s.nodeName}`,
          stats: [
            ["SCORE", formatScore(s.score), ""],
            ["REMAINING", `${s.totalBubbles} PKT`, "accent"],
            ["DROP IN", s.freezeShots > 0 ? `FRZ ${s.freezeShots}T` : `${s.shotsUntilDrop} SHOTS`, "warn"],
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
                this.resetVisualsForStage();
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

      if (s.phase === "stage_clear") {
        shell.showOverlay({
          badge: `NODE ${formatStage(s.stage)} PURGED`,
          title: `${s.nodeName} CLEAR`,
          subtitle: `Checkpoint locked · Next: Node ${formatStage(s.stage + 1)}`,
          stats: [
            ["CLEAR BONUS", `+${s.stageClearBonus}`, "ok"],
            ["SHOTS / PAR", `${s.stageShots} / ${s.parShots}`, "accent"],
            ["SCORE", formatScore(s.score), ""],
          ],
          actions: [
            {
              key: "SPACE",
              label: `Enter Node ${formatStage(s.stage + 1)}`,
              primary: true,
              onClick: () => this.proceedNextStage(),
            },
            { key: "ESC", label: "Library", onClick: () => HA.quitToLibrary(shell) },
          ],
        });
        return;
      }

      if (s.phase === "game_over") {
        const isNodes = s.config.mode === "nodes";
        const actions = [];
        if (isNodes) {
          actions.push({
            key: "SPACE",
            label: `Continue N${formatStage(s.stage)}`,
            primary: true,
            onClick: () => this.continueCurrentStage(),
          });
          actions.push({
            key: "N",
            label: "New Run N01",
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
            this.resetVisualsForStage();
            this.syncEntities(this.time.now);
            this.syncTelemetry();
            this.syncOverlay(true);
            this.syncHud();
            audio.uiTick();
          },
        });
        actions.push({ key: "ESC", label: "Library", onClick: () => HA.quitToLibrary(shell) });

        shell.showOverlay({
          badge: s.isNewBest ? "NEW HIGH SCORE!" : "CHAMBER OVERFLOW",
          title: "CRYO-LOCKED // HALT",
          subtitle: `Overflow breach on ${s.nodeName}`,
          stats: [
            ["SCORE", formatScore(s.score), ""],
            ["BEST", formatScore(s.bestScore), s.isNewBest ? "ok" : ""],
            ["MAX DROP", `${s.maxAvalanche} PKT`, "warn"],
            ["MAX CHAIN", `×${Math.max(1, s.maxStreak)}`, "accent"],
          ],
          actions,
        });
      }
    }

    pollGamepadSwap() {
      if (!navigator.getGamepads) return false;
      const pads = navigator.getGamepads();
      let curX = false;
      for (let i = 0; i < pads.length; i += 1) {
        const p = pads[i];
        if (p && p.buttons && p.buttons[2] && p.buttons[2].pressed) {
          curX = true;
          break;
        }
      }
      const edge = curX && !this.prevPadX;
      this.prevPadX = curX;
      return edge;
    }

    update(time, delta) {
      const snap = input.poll();
      const j = snap.justPressed;
      const padSwap = this.pollGamepadSwap();
      const phase = this.state.phase;

      if (j.mute) {
        audio.toggleMute();
        shell.setHud({ muted: audio.isMuted() });
      }

      // Update gravity-arc avalanche drops & 3-frame pop animations even during overlays
      const dtSec = Math.min(0.05, delta / 1000);
      for (const f of this.fallPool) {
        if (!f.active) continue;
        f.vy += 940 * dtSec;
        f.x += f.vx * dtSec;
        f.y += f.vy * dtSec;
        f.sp.setPosition(f.x, f.y).setRotation(f.sp.rotation + f.vRot * dtSec);
        f.sparkMs += delta;
        if (!theme.reducedMotion && f.idx < 8 && f.sparkMs >= 65) {
          f.sparkMs = 0;
          HA.ascii.emitSparks(this.sparkEmitter, {
            x: f.x,
            y: f.y,
            speedMin: 15,
            speedMax: 45,
            colorInt: f.roleInt,
            count: 1,
            keys: ["fx:dot", "fx:shade"],
            reducedMotion: false,
          });
        }
        if (f.y >= 534) {
          f.active = false;
          f.sp.setVisible(false);
          if (f.idx < 10) sfx.avalancheDrop(f.idx);
          HA.ascii.emitSparks(this.sparkEmitter, {
            x: f.x,
            y: 530,
            angleMin: 210,
            angleMax: 330,
            speedMin: 45,
            speedMax: 120,
            colorInt: f.roleInt,
            count: 4,
            keys: ["fx:star", "fx:dot"],
            reducedMotion: theme.reducedMotion,
          });
        }
      }

      for (const p of this.popPool) {
        if (!p.active) continue;
        p.life += delta;
        const fr = Math.floor(p.life / 45);
        if (fr >= 3) {
          p.active = false;
          p.sp.setVisible(false);
        } else {
          p.sp.setTexture(`fx:bubble_pop:${p.roleKey}:${fr}`);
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

      // Freeze-over bottom-to-top row sweep on danger breach
      if (this.freezeSweepActive && this.freezeSweepRow >= 0) {
        this.freezeSweepRow -= delta / 28;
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
        if (phase === "ready" || phase === "aiming" || phase === "firing" || phase === "resolving") {
          Logic.pauseGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
          audio.uiTick();
          return;
        }
      }

      if (j.setup && (phase === "paused" || phase === "stage_clear" || phase === "game_over")) {
        Logic.returnToTitle(this.state);
        this.resetVisualsForStage();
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
          if (this.state.config.mode === "nodes") this.continueCurrentStage();
          else this.startNewRun(1);
          return;
        }
      }

      if (this.hitStopMs > 0) {
        this.hitStopMs = Math.max(0, this.hitStopMs - delta);
        return;
      }

      if (phase === "ready" || phase === "aiming" || phase === "firing" || phase === "resolving") {
        const doSwap = this.swapQueued || padSwap;
        this.swapQueued = false;

        const doFire = j.action || j.up;
        const doCenter = j.down;
        const prevAngle = this.state.angleDeg;

        const events = Logic.step(
          this.state,
          {
            aimAxis: snap.axisX,
            centerAim: doCenter,
            fire: doFire,
            swap: doSwap,
          },
          delta / 1000
        );

        // Subtle mechanical aim tick every 8 degrees
        if (Math.abs(this.state.angleDeg - this.lastAimClickDeg) >= 8) {
          this.lastAimClickDeg = this.state.angleDeg;
          sfx.aimClick();
        } else if (doCenter && Math.abs(prevAngle) > 1) {
          this.lastAimClickDeg = 0;
          sfx.aimClick();
        }

        if (events.length > 0) {
          this.handleEvents(events);
          this.syncOverlay();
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
      scene: FrozenBubbleScene,
      theme,
    });
    new Phaser.Game(config);
  });
})();
