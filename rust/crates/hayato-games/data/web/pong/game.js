/* Pong v2 — NETCAT // PACKET DUEL Phaser 3.90 Cyberdeck ASCII Renderer
 *
 * Uses HayatoArcade (`_shared/hayato-arcade.js`) + PongLogic (`logic.js`).
 * Zero hardcoded hex colors (100% live 17-theme WCAG-safe tokens), strict
 * ARM64 monospace glyph whitelist, Phaser 3.90 `HA.fx` bloom/glow/shine/
 * scanline/punch/flash/ring juice, live `LINK` & `NET_LOG` telemetry bezels,
 * rotated port gutters, timed SYN-FLOOD smashes, mid-court Kernel Nodes,
 * and 1P Daemon Gauntlet progression.
 */
(() => {
  "use strict";

  const HA = window.HayatoArcade;
  const Logic = window.PongLogic;
  const C = Logic.CONST;

  const PREFS_KEY = "hayato.arcade.pong.prefs";
  const BEATEN_KEY = "hayato.arcade.pong.beatenTiers";

  const TITLE_ASCII = [
    "╔══╗ ╔══╗ ╔╗ ╦ ╔═══",
    "╠══╝ ║  ║ ║╚╗║ ║ ═╦",
    "╩    ╚══╝ ╩ ╚╝ ╚══╝",
  ].join("\n");

  const DIGIT_GRIDS = {
    "0": ["▄███▄", "█   █", "█   █", "█   █", "▀███▀"],
    "1": [" ▄██ ", "  ██ ", "  ██ ", "  ██ ", "▄████"],
    "2": ["▄███▄", "    █", "▄███▀", "█    ", "█████"],
    "3": ["▄███▄", "    █", " ▀██▄", "    █", "▀███▀"],
    "4": ["█   █", "█   █", "█████", "    █", "    █"],
    "5": ["█████", "█    ", "████▄", "    █", "▀███▀"],
    "6": ["▄███▄", "█    ", "████▄", "█   █", "▀███▀"],
    "7": ["█████", "    █", "   █▀", "  █  ", "  █  "],
    "8": ["▄███▄", "█   █", "▄███▄", "█   █", "▀███▀"],
    "9": ["▄███▄", "█   █", "▀████", "    █", "▀███▀"],
  };

  function loadPrefs() {
    try {
      const raw = JSON.parse(localStorage.getItem(PREFS_KEY) || "{}");
      return {
        mode: raw.mode === "2p" ? "2p" : "1p",
        difficulty: Logic.DIFFICULTIES[raw.difficulty] ? raw.difficulty : "medium",
        mods: raw.mods === "pure" ? "pure" : "hack",
        winScore: Logic.WIN_SCORES.includes(raw.winScore) ? raw.winScore : 7,
      };
    } catch (_) {
      return { mode: "1p", difficulty: "medium", mods: "hack", winScore: 7 };
    }
  }

  function savePrefs(cfg) {
    try {
      localStorage.setItem(PREFS_KEY, JSON.stringify(cfg));
    } catch (_) {
      /* ignore */
    }
  }

  function loadBeaten() {
    try {
      const raw = JSON.parse(localStorage.getItem(BEATEN_KEY) || "{}");
      return { easy: Boolean(raw.easy), medium: Boolean(raw.medium), hard: Boolean(raw.hard) };
    } catch (_) {
      return { easy: false, medium: false, hard: false };
    }
  }

  function saveBeaten(beaten) {
    try {
      localStorage.setItem(BEATEN_KEY, JSON.stringify(beaten));
    } catch (_) {
      /* ignore */
    }
  }

  const theme = HA.resolveTheme();
  const audio = HA.createAudio();
  const input = HA.createInput(audio);

  // Local P2 SYN-FLOOD surge key (ShiftRight) + Next Tier key (KeyN) — zero Alt bindings
  let p2SurgeQueued = false;
  let nextTierQueued = false;
  window.addEventListener("keydown", (e) => {
    if (e.altKey || e.metaKey) return;
    if (e.code === "ShiftRight") {
      e.preventDefault();
      p2SurgeQueued = true;
    } else if (e.code === "KeyN") {
      nextTierQueued = true;
    }
  });

  // Local Netcat Web Audio SFX
  const sfx = {
    surgeArm() {
      audio.tone({ wave: "square", freq: 420, freqEnd: 720, duration: 0.04, gain: 0.3 });
    },
    synFlood() {
      audio.tone({ wave: "sawtooth", freq: 185, freqEnd: 580, duration: 0.11, gain: 0.62 });
      audio.tone({ wave: "square", freq: 640, freqEnd: 1080, duration: 0.075, gain: 0.42, delay: 0.015 });
    },
    nodeSpawn() {
      audio.tone({ wave: "sine", freq: 520, freqEnd: 780, duration: 0.065, gain: 0.28 });
    },
    nodeClaim(code) {
      if (code === "LAG") {
        audio.tone({ wave: "sawtooth", freq: 480, freqEnd: 220, duration: 0.12, gain: 0.44 });
      } else {
        const notes = code === "SYN" ? [523.25, 659.25, 1046.5] : [440, 587.33, 880];
        notes.forEach((f, i) => audio.tone({ wave: "triangle", freq: f, duration: 0.07, gain: 0.54, delay: i * 0.045 }));
      }
    },
    firewallHit() {
      audio.tone({ wave: "square", freq: 580, freqEnd: 310, duration: 0.065, gain: 0.48 });
      audio.tone({ wave: "triangle", freq: 880, freqEnd: 440, duration: 0.06, gain: 0.34, delay: 0.015 });
    },
  };

  function roleColor(role) {
    switch (role) {
      case "ok":
        return theme.ok;
      case "accent":
        return theme.accent;
      case "accentAlt":
        return theme.accentAlt;
      case "warn":
        return theme.warn;
      case "danger":
        return theme.danger;
      case "info":
        return theme.info;
      default:
        return theme.accent;
    }
  }

  const TITLE_KEYS = [
    { key: "↑/↓", label: "Row" },
    { key: "←/→", label: "Pick" },
    { key: "Space", label: "Start" },
    { key: "M", label: "Sound", optional: true },
  ];
  const PLAY_1P_KEYS = [
    { key: "W/S ↑/↓", label: "Move" },
    { key: "Space", label: "Serve/SYN" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
    { key: "M", label: "Sound", optional: true },
  ];
  const PLAY_2P_KEYS = [
    { key: "W/S", label: "P1" },
    { key: "↑/↓", label: "P2" },
    { key: "Space/RShift", label: "SYN" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
  ];

  const shell = HA.createShell({
    title: "PONG",
    kpis: [
      { id: "rally", label: "RALLY", short: "RLY", initial: "00", tone: "" },
      { id: "speed", label: "SPEED", short: "SPD", initial: "1.0×", tone: "" },
      { id: "best", label: "BEST RALLY", short: "HI", initial: String(HA.storage.getBest("pong")).padStart(2, "0"), tone: "accent" },
    ],
    keys: TITLE_KEYS,
    onToggleMute: () => {
      audio.toggleMute();
      if (activeScene) activeScene.syncHud();
    },
  });

  let activeScene = null;

  function traceChamfer(ctx, x0, y0, x1, y1, b) {
    ctx.beginPath();
    ctx.moveTo(x0 + b, y0);
    ctx.lineTo(x1 - b, y0);
    ctx.lineTo(x1, y0 + b);
    ctx.lineTo(x1, y1 - b);
    ctx.lineTo(x1 - b, y1);
    ctx.lineTo(x0 + b, y1);
    ctx.lineTo(x0, y1 - b);
    ctx.lineTo(x0, y0 + b);
    ctx.closePath();
  }

  function bakeAllTextures(scene) {
    const { bakeCanvasTexture, stampGlyphRow, drawRoundedRect, bakeSparkBank } = HA.ascii;
    const blur = theme.glowBlur;

    // 1. Static Cyberdeck Court Backdrop (`bg:court`, 960x580)
    bakeCanvasTexture(scene, "bg:court", C.WIDTH, C.HEIGHT, (ctx) => {
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(0, 0, C.WIDTH, C.HEIGHT);

      // Subtle horizontal PCB bus traces
      ctx.strokeStyle = theme.gridDot.css;
      ctx.globalAlpha = theme.isLight ? 0.32 : 0.4;
      ctx.lineWidth = 1;
      ctx.beginPath();
      for (const by of [140, 440]) {
        ctx.moveTo(C.GOAL_LEFT, by);
        ctx.lineTo(C.GOAL_RIGHT, by);
      }
      ctx.stroke();
      ctx.globalAlpha = 1;

      // Dot-matrix court grid (leaving crisp channel along center net)
      ctx.fillStyle = theme.gridDot.css;
      for (let y = 40; y <= 540; y += 20) {
        for (let x = 40; x <= 920; x += 20) {
          if (Math.abs(x - C.CENTER_X) < 12) continue;
          ctx.fillRect(x, y, 2, 2);
        }
      }

      // Top & bottom recessed bezel telemetry strips (y=6..28, y=556..574)
      ctx.fillStyle = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.55 : 0.65).css;
      ctx.fillRect(7, 7, C.WIDTH - 14, C.WALL_TOP - 7);
      ctx.fillRect(7, 556, C.WIDTH - 14, 17);

      // Outer rounded Cyberdeck bezel
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      drawRoundedRect(ctx, 6, 6, C.WIDTH - 12, C.HEIGHT - 12, 6);
      ctx.stroke();

      // Double reflection rails
      ctx.lineWidth = 1.3;
      ctx.beginPath();
      for (const y of [C.WALL_TOP, C.WALL_TOP + 3, C.WALL_BOTTOM, 556]) {
        ctx.moveTo(C.GOAL_LEFT, y);
        ctx.lineTo(C.GOAL_RIGHT, y);
      }
      ctx.stroke();

      // Bezel vertical dividers
      ctx.globalAlpha = 0.7;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(256, 10);
      ctx.lineTo(256, 24);
      ctx.moveTo(C.CENTER_X, 559);
      ctx.lineTo(C.CENTER_X, 571);
      ctx.stroke();
      ctx.globalAlpha = 1;

      // Corner rivets
      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("◆", 15, 17);
      ctx.fillText("◆", C.WIDTH - 15, 17);
      ctx.fillText("◆", 15, 565);
      ctx.fillText("◆", C.WIDTH - 15, 565);

      // Inner court rail corners & net junctions
      ctx.font = `700 12px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accent.css;
      ctx.fillText("╔", 26, C.WALL_TOP + 2);
      ctx.fillText("╗", 934, C.WALL_TOP + 2);
      ctx.fillText("╚", 26, C.WALL_BOTTOM);
      ctx.fillText("╝", 934, C.WALL_BOTTOM);
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("╦", C.CENTER_X, C.WALL_TOP + 2);
      ctx.fillText("╩", C.CENTER_X, C.WALL_BOTTOM + 1);

      // Bank-shot ticks
      ctx.strokeStyle = theme.accent.css;
      ctx.globalAlpha = 0.42;
      ctx.lineWidth = 1.5;
      for (const tx of [120, 200, 280, 360, 600, 680, 760, 840]) {
        ctx.beginPath();
        ctx.moveTo(tx, C.WALL_TOP + 3);
        ctx.lineTo(tx, C.WALL_TOP + 10);
        ctx.moveTo(tx, C.WALL_BOTTOM);
        ctx.lineTo(tx, C.WALL_BOTTOM - 7);
        ctx.stroke();
      }
      ctx.globalAlpha = 1;

      // Side-gutter rotated port silkscreen (:0022 .. :9000)
      const ports = [":0022", ":0080", ":0443", ":8080", ":9000"];
      const portYs = [86, 188, 290, 392, 494];
      ctx.font = `700 8px ${HA.FONT_STACK}`;
      for (let i = 0; i < ports.length; i += 1) {
        const py = portYs[i];
        ctx.save();
        ctx.fillStyle = theme.muted.css;
        ctx.globalAlpha = theme.isLight ? 0.44 : 0.36;
        ctx.translate(14.5, py);
        ctx.rotate(-Math.PI * 0.5);
        ctx.fillText(ports[i], 0, 0);
        ctx.restore();

        ctx.save();
        ctx.fillStyle = theme.muted.css;
        ctx.globalAlpha = theme.isLight ? 0.44 : 0.36;
        ctx.translate(C.WIDTH - 14.5, py);
        ctx.rotate(Math.PI * 0.5);
        ctx.fillText(ports[i], 0, 0);
        ctx.restore();

        ctx.strokeStyle = theme.accent.css;
        ctx.globalAlpha = 0.38;
        ctx.lineWidth = 1.3;
        ctx.beginPath();
        ctx.moveTo(C.GOAL_LEFT, py);
        ctx.lineTo(C.GOAL_LEFT + 5, py);
        ctx.moveTo(C.GOAL_RIGHT - 5, py);
        ctx.lineTo(C.GOAL_RIGHT, py);
        ctx.stroke();
      }
      ctx.globalAlpha = 1;

      // Center router ring & diamond
      ctx.save();
      ctx.strokeStyle = theme.border.css;
      ctx.globalAlpha = 0.36;
      ctx.lineWidth = 1.2;
      ctx.setLineDash([4, 6]);
      ctx.beginPath();
      ctx.arc(C.CENTER_X, C.CENTER_Y, 56, 0, Math.PI * 2);
      ctx.stroke();
      ctx.setLineDash([]);

      ctx.strokeStyle = theme.accent.css;
      ctx.globalAlpha = 0.28;
      ctx.beginPath();
      ctx.moveTo(C.CENTER_X, C.CENTER_Y - 26);
      ctx.lineTo(C.CENTER_X + 26, C.CENTER_Y);
      ctx.lineTo(C.CENTER_X, C.CENTER_Y + 26);
      ctx.lineTo(C.CENTER_X - 26, C.CENTER_Y);
      ctx.closePath();
      ctx.stroke();

      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.border.css;
      ctx.globalAlpha = 0.55;
      ctx.fillText("◆", C.CENTER_X, C.CENTER_Y - 56);
      ctx.fillText("◆", C.CENTER_X, C.CENTER_Y + 56);
      ctx.fillText("◆", C.CENTER_X - 56, C.CENTER_Y);
      ctx.fillText("◆", C.CENTER_X + 56, C.CENTER_Y);

      ctx.font = `700 16px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.muted.css;
      ctx.globalAlpha = 0.42;
      ctx.fillText("◎", C.CENTER_X, C.CENTER_Y + 0.5);
      ctx.restore();

      // Dashed ASCII center net
      let rowIdx = 0;
      for (let y = 46; y <= 536; y += 16) {
        rowIdx += 1;
        if (y >= 260 && y <= 320) continue;
        if (rowIdx % 2 === 0) {
          ctx.font = `700 14px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.border.css;
          ctx.globalAlpha = 0.7;
          ctx.fillText("│", C.CENTER_X, y);
        } else {
          ctx.font = `700 10px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.muted.css;
          ctx.globalAlpha = 0.48;
          ctx.fillText("▪", C.CENTER_X, y);
        }
      }
      ctx.globalAlpha = 1;

      // Recessed goal-line tracks
      ctx.strokeStyle = theme.danger.css;
      ctx.globalAlpha = 0.24;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(C.GOAL_LEFT, C.WALL_TOP + 4);
      ctx.lineTo(C.GOAL_LEFT, C.WALL_BOTTOM - 2);
      ctx.moveTo(C.GOAL_RIGHT, C.WALL_TOP + 4);
      ctx.lineTo(C.GOAL_RIGHT, C.WALL_BOTTOM - 2);
      ctx.stroke();
      ctx.globalAlpha = 1;
    });

    // 2. Goal-Zone Danger Strips, Wall Flashes & Goal Shatter Curtains (zero raw hex!)
    for (const side of ["left", "right"]) {
      bakeCanvasTexture(scene, `fx:goal_zone:${side}`, 18, 520, (ctx) => {
        const shadeX = side === "left" ? 5 : 13;
        const barX = side === "left" ? 13 : 5;
        let idx = 0;
        for (let y = 12; y <= 508; y += 16) {
          idx += 1;
          ctx.fillStyle = theme.danger.css;
          if (idx % 2 === 0) {
            ctx.globalAlpha = 0.55;
            ctx.font = `700 11px ${HA.FONT_STACK}`;
            ctx.fillText("░", shadeX, y);
          } else {
            ctx.globalAlpha = 0.85;
            ctx.font = `700 13px ${HA.FONT_STACK}`;
            ctx.fillText("╎", barX, y);
          }
        }
        ctx.globalAlpha = 1;
      });

      bakeCanvasTexture(scene, `fx:goal_flash:${side}`, 28, 524, (ctx) => {
        const cols = [
          { ch: "█", a: 0.9 },
          { ch: "▓", a: 0.65 },
          { ch: "▒", a: 0.4 },
          { ch: "░", a: 0.2 },
        ];
        ctx.font = `700 12px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.danger.css;
        for (let c = 0; c < cols.length; c += 1) {
          const x = side === "left" ? 4 + c * 7 : 24 - c * 7;
          ctx.globalAlpha = cols[c].a;
          for (let y = 8; y <= 516; y += 14) ctx.fillText(cols[c].ch, x, y);
        }
        ctx.globalAlpha = 1;
      });
    }

    for (const [key, col] of [
      ["fx:wall_flash:0", theme.accentAlt],
      ["fx:wall_flash:1", theme.warn],
      ["fx:wall_flash:2", theme.danger],
    ]) {
      bakeCanvasTexture(scene, key, 96, 12, (ctx) => {
        ctx.font = `800 11px ${HA.FONT_STACK}`;
        ctx.fillStyle = col.css;
        ctx.fillText("═══◆═══", 48, 6.5);
      });
    }

    // 3. Semantic Theme-Baked Giant 5x5 Block-ASCII Score Digits (p1, p2, flash)
    for (const [variant, col] of [
      ["p1", theme.accent],
      ["p2", theme.warn],
      ["flash", theme.ink],
    ]) {
      for (const [digit, rows] of Object.entries(DIGIT_GRIDS)) {
        bakeCanvasTexture(scene, `digit:${variant}:${digit}`, 64, 90, (ctx) => {
          for (let r = 0; r < rows.length; r += 1) {
            const cy = 2.5 + r * 17 + 8.5;
            stampGlyphRow(ctx, rows[r], 2, cy, 12, 18, col.css, 800, null, 0);
          }
        });
      }
    }

    // 4. Mid-Court Kernel Exploit Nodes (56x28)
    const NODE_W = 56;
    const NODE_H = 28;
    bakeCanvasTexture(scene, "node:MTU", NODE_W, NODE_H, (ctx) => {
      ctx.fillStyle = theme.mix(theme.bg, theme.ok, theme.isLight ? 0.16 : 0.26).css;
      drawRoundedRect(ctx, 1.5, 3, NODE_W - 3, NODE_H - 6, 4);
      ctx.fill();
      if (blur > 0) {
        ctx.shadowColor = theme.ok.css;
        ctx.shadowBlur = blur;
      }
      ctx.strokeStyle = theme.ok.css;
      ctx.lineWidth = 1.8;
      drawRoundedRect(ctx, 1.5, 3, NODE_W - 3, NODE_H - 6, 4);
      ctx.stroke();
      ctx.shadowBlur = 0;
      ctx.fillStyle = theme.ok.css;
      ctx.fillRect(14, 1, NODE_W - 28, 2);
      ctx.fillRect(14, NODE_H - 3, NODE_W - 28, 2);
      ctx.font = `800 8px ${HA.FONT_STACK}`;
      ctx.fillText("▲", 6.5, 10.5);
      ctx.fillText("▼", 6.5, 18.5);
      ctx.fillText("▲", NODE_W - 6.5, 10.5);
      ctx.fillText("▼", NODE_W - 6.5, 18.5);
      const tag = "[MTU]";
      ctx.font = `800 11px ${HA.FONT_STACK}`;
      for (let i = 0; i < tag.length; i += 1) {
        ctx.fillStyle = i === 0 || i === tag.length - 1 ? theme.ok.css : theme.ink.css;
        ctx.fillText(tag[i], 13.5 + i * 7.2, NODE_H * 0.5 + 0.5);
      }
    });

    bakeCanvasTexture(scene, "node:FW", NODE_W, NODE_H, (ctx) => {
      const outer = theme.isLight ? theme.accent : theme.accentAlt;
      ctx.fillStyle = theme.mix(theme.bg, outer, theme.isLight ? 0.16 : 0.26).css;
      drawRoundedRect(ctx, 1.5, 1.5, NODE_W - 3, NODE_H - 3, 1);
      ctx.fill();
      if (blur > 0) {
        ctx.shadowColor = theme.accentAlt.css;
        ctx.shadowBlur = blur;
      }
      ctx.strokeStyle = outer.css;
      ctx.lineWidth = 2.0;
      drawRoundedRect(ctx, 1.5, 1.5, NODE_W - 3, NODE_H - 3, 1);
      ctx.stroke();
      ctx.shadowBlur = 0;
      ctx.strokeStyle = theme.accent.css;
      ctx.lineWidth = 1.0;
      ctx.setLineDash([4, 2]);
      ctx.strokeRect(4.5, 4.5, NODE_W - 9, NODE_H - 9);
      ctx.setLineDash([]);
      ctx.font = `800 12px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accent.css;
      ctx.fillText("║", 8, NODE_H * 0.5 + 0.5);
      ctx.fillText("║", NODE_W - 8, NODE_H * 0.5 + 0.5);
      const tag = "[FW]";
      ctx.font = `800 11.5px ${HA.FONT_STACK}`;
      for (let i = 0; i < tag.length; i += 1) {
        ctx.fillStyle = i === 0 || i === tag.length - 1 ? outer.css : theme.ink.css;
        ctx.fillText(tag[i], 16.5 + i * 7.6, NODE_H * 0.5 + 0.5);
      }
    });

    bakeCanvasTexture(scene, "node:LAG", NODE_W, NODE_H, (ctx) => {
      traceChamfer(ctx, 1.5, 1.5, NODE_W - 1.5, NODE_H - 1.5, 5);
      ctx.fillStyle = theme.mix(theme.bg, theme.warn, theme.isLight ? 0.16 : 0.26).css;
      ctx.fill();
      if (blur > 0) {
        ctx.shadowColor = theme.warn.css;
        ctx.shadowBlur = blur;
      }
      ctx.strokeStyle = theme.warn.css;
      ctx.lineWidth = 1.8;
      ctx.setLineDash([6, 3]);
      traceChamfer(ctx, 1.5, 1.5, NODE_W - 1.5, NODE_H - 1.5, 5);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.shadowBlur = 0;
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.warn.css;
      ctx.globalAlpha = 0.68;
      ctx.fillText("░", 7, NODE_H * 0.5 + 0.5);
      ctx.fillText("░", NODE_W - 7, NODE_H * 0.5 + 0.5);
      ctx.globalAlpha = 1;
      const tag = "[LAG]";
      ctx.font = `800 11px ${HA.FONT_STACK}`;
      for (let i = 0; i < tag.length; i += 1) {
        ctx.fillStyle = i === 0 || i === tag.length - 1 ? theme.warn.css : theme.ink.css;
        ctx.fillText(tag[i], 13.5 + i * 7.2, NODE_H * 0.5 + 0.5);
      }
    });

    bakeCanvasTexture(scene, "node:SYN", NODE_W, NODE_H, (ctx) => {
      traceChamfer(ctx, 1.5, 1.5, NODE_W - 1.5, NODE_H - 1.5, 7);
      ctx.fillStyle = theme.mix(theme.bg, theme.danger, theme.isLight ? 0.18 : 0.3).css;
      ctx.fill();
      ctx.strokeStyle = theme.warn.css;
      ctx.lineWidth = 1.0;
      traceChamfer(ctx, 4.5, 4.5, NODE_W - 4.5, NODE_H - 4.5, 4.5);
      ctx.stroke();
      if (blur > 0) {
        ctx.shadowColor = theme.danger.css;
        ctx.shadowBlur = blur;
      }
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 2.0;
      traceChamfer(ctx, 1.5, 1.5, NODE_W - 1.5, NODE_H - 1.5, 7);
      ctx.stroke();
      ctx.shadowBlur = 0;
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.danger.css;
      ctx.fillText("◆", 7.5, NODE_H * 0.5 + 0.5);
      ctx.fillText("◆", NODE_W - 7.5, NODE_H * 0.5 + 0.5);
      const tag = "[SYN]";
      ctx.font = `800 11px ${HA.FONT_STACK}`;
      for (let i = 0; i < tag.length; i += 1) {
        ctx.fillStyle = i === 0 || i === tag.length - 1 ? theme.warn.css : theme.ink.css;
        ctx.fillText(tag[i], 13.5 + i * 7.2, NODE_H * 0.5 + 0.5);
      }
    });

    // 5. Center-Net Reflective Firewall Bumper (`fx:firewall:p1` / `p2`, 16x72)
    for (const owner of ["p1", "p2"]) {
      const col = owner === "p1" ? (theme.isLight ? theme.accent : theme.accentAlt) : theme.warn;
      const arrow = owner === "p1" ? "►" : "◄";
      bakeCanvasTexture(scene, `fx:firewall:${owner}`, C.FW_WIDTH, C.FW_HEIGHT, (ctx) => {
        ctx.fillStyle = theme.mix(theme.bg, col, theme.isLight ? 0.18 : 0.28).css;
        drawRoundedRect(ctx, 1, 1, C.FW_WIDTH - 2, C.FW_HEIGHT - 2, 2);
        ctx.fill();
        ctx.strokeStyle = col.css;
        ctx.lineWidth = 1.6;
        drawRoundedRect(ctx, 1, 1, C.FW_WIDTH - 2, C.FW_HEIGHT - 2, 2);
        ctx.stroke();
        ctx.font = `800 10px ${HA.FONT_STACK}`;
        ctx.fillStyle = col.css;
        ctx.fillText("║", 8, 12);
        ctx.fillText("▓", 8, 24);
        ctx.fillText("▓", 8, 48);
        ctx.fillText("║", 8, 60);
        ctx.font = `800 12px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText(arrow, 8, 36);
      });
    }

    // 6. Standard & MTU-Expanded Vertical Paddles (+ hit & surge states)
    const p1Rows = [
      { ch: "▲", hitCh: "▲", col: theme.accentAlt, hitCol: theme.ink },
      { ch: "║", hitCh: "█", col: theme.accent, hitCol: theme.accentAlt },
      { ch: "║", hitCh: "║", col: theme.accent, hitCol: theme.ink },
      { ch: "├", hitCh: "├", col: theme.ink, hitCol: theme.ink },
      { ch: "◆", hitCh: "◉", col: theme.warn, hitCol: theme.ink, big: true },
      { ch: "├", hitCh: "├", col: theme.ink, hitCol: theme.ink },
      { ch: "║", hitCh: "║", col: theme.accent, hitCol: theme.ink },
      { ch: "║", hitCh: "█", col: theme.accent, hitCol: theme.accentAlt },
      { ch: "▼", hitCh: "▼", col: theme.accentAlt, hitCol: theme.ink },
    ];
    const p1ExpRows = [
      { ch: "▲", hitCh: "▲", col: theme.ok, hitCol: theme.ink },
      { ch: "║", hitCh: "█", col: theme.ok, hitCol: theme.ok },
      { ch: "╠", hitCh: "╠", col: theme.accentAlt, hitCol: theme.ink },
      ...p1Rows.slice(1, 8),
      { ch: "╠", hitCh: "╠", col: theme.accentAlt, hitCol: theme.ink },
      { ch: "║", hitCh: "█", col: theme.ok, hitCol: theme.ok },
      { ch: "▼", hitCh: "▼", col: theme.ok, hitCol: theme.ink },
    ];
    const p2Rows = [
      { ch: "▲", hitCh: "▲", col: theme.danger, hitCol: theme.ink },
      { ch: "▓", hitCh: "█", col: theme.warn, hitCol: theme.warn },
      { ch: "▒", hitCh: "▓", col: theme.warn, hitCol: theme.ink },
      { ch: "┤", hitCh: "┤", col: theme.ink, hitCol: theme.ink },
      { ch: "◎", hitCh: "◉", col: theme.accentAlt, hitCol: theme.ink, big: true },
      { ch: "┤", hitCh: "┤", col: theme.ink, hitCol: theme.ink },
      { ch: "▒", hitCh: "▓", col: theme.warn, hitCol: theme.ink },
      { ch: "▓", hitCh: "█", col: theme.warn, hitCol: theme.warn },
      { ch: "▼", hitCh: "▼", col: theme.danger, hitCol: theme.ink },
    ];
    const p2ExpRows = [
      { ch: "▲", hitCh: "▲", col: theme.ok, hitCol: theme.ink },
      { ch: "▓", hitCh: "█", col: theme.ok, hitCol: theme.ok },
      { ch: "╣", hitCh: "╣", col: theme.danger, hitCol: theme.ink },
      ...p2Rows.slice(1, 8),
      { ch: "╣", hitCh: "╣", col: theme.danger, hitCol: theme.ink },
      { ch: "▓", hitCh: "█", col: theme.ok, hitCol: theme.ok },
      { ch: "▼", hitCh: "▼", col: theme.ok, hitCol: theme.ink },
    ];

    const bakePaddle = (key, rows, isP1, stateMode, isExp) => {
      const H = isExp ? C.PADDLE_H_MTU : C.PADDLE_H;
      const isHit = stateMode === "hit";
      const isSurge = stateMode === "surge";
      bakeCanvasTexture(scene, key, C.PADDLE_W, H, (ctx) => {
        const teamAccent = isP1 ? theme.accentAlt : theme.warn;
        const fill = isSurge
          ? theme.mix(theme.surface, theme.danger, 0.34)
          : isHit
            ? theme.mix(theme.surface, teamAccent, 0.42)
            : isExp
              ? theme.mix(theme.surface, theme.ok, theme.isLight ? 0.12 : 0.18)
              : theme.surface;
        ctx.fillStyle = fill.css;
        drawRoundedRect(ctx, 1, 1, C.PADDLE_W - 2, H - 2, isP1 ? 4 : 1);
        ctx.fill();

        if (isExp && !isHit && !isSurge) {
          ctx.fillStyle = theme.ok.css;
          ctx.globalAlpha = theme.isLight ? 0.18 : 0.24;
          ctx.fillRect(2, 2, C.PADDLE_W - 4, 24);
          ctx.fillRect(2, H - 26, C.PADDLE_W - 4, 24);
          ctx.globalAlpha = 1;
        }

        ctx.strokeStyle = isSurge ? theme.danger.css : isHit ? teamAccent.css : isExp ? theme.ok.css : theme.border.css;
        ctx.lineWidth = isSurge || isExp ? 1.5 : 1.2;
        drawRoundedRect(ctx, 1, 1, C.PADDLE_W - 2, H - 2, isP1 ? 4 : 1);
        ctx.stroke();

        const railX = isP1 ? C.PADDLE_W - 1.5 : 1.5;
        ctx.strokeStyle = isSurge ? theme.danger.css : isHit ? theme.ink.css : isExp ? theme.ok.css : teamAccent.css;
        ctx.lineWidth = 2.5;
        ctx.beginPath();
        ctx.moveTo(railX, 3);
        ctx.lineTo(railX, H - 3);
        ctx.stroke();

        for (let r = 0; r < rows.length; r += 1) {
          const item = rows[r];
          const cy = 8 + r * 11;
          ctx.font = `800 ${item.big ? 12 : 11}px ${HA.FONT_STACK}`;
          ctx.fillStyle = (isSurge ? theme.ink : isHit ? item.hitCol : item.col).css;
          ctx.fillText(isHit ? item.hitCh : item.ch, C.PADDLE_W * 0.5, cy);
        }
      });
    };

    for (const st of ["idle", "hit", "surge"]) {
      bakePaddle(`paddle:p1:std:${st}`, p1Rows, true, st, false);
      bakePaddle(`paddle:p1:exp:${st}`, p1ExpRows, true, st, true);
      bakePaddle(`paddle:p2:std:${st}`, p2Rows, false, st, false);
      bakePaddle(`paddle:p2:exp:${st}`, p2ExpRows, false, st, true);
    }

    // 7. 4-Tier Ball Cores (normal, warm, overdrive, SYN-FLOOD smash) + Shockwave
    bakeCanvasTexture(scene, "ball:normal", 24, 24, (ctx) => {
      if (!theme.isLight) {
        ctx.fillStyle = theme.accentAlt.css;
        ctx.globalAlpha = 0.26;
        ctx.beginPath();
        ctx.arc(12, 12, 9.5, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = 1;
      } else {
        ctx.strokeStyle = theme.accent.css;
        ctx.lineWidth = 1.2;
        ctx.beginPath();
        ctx.arc(12, 12, 8.2, 0, Math.PI * 2);
        ctx.stroke();
      }
      ctx.font = `800 17px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("◉", 12, 12.5);
    });

    bakeCanvasTexture(scene, "ball:warm", 28, 28, (ctx) => {
      if (!theme.isLight) {
        ctx.fillStyle = theme.warn.css;
        ctx.globalAlpha = 0.24;
        ctx.beginPath();
        ctx.arc(14, 14, 10, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = 1;
      }
      ctx.strokeStyle = theme.warn.css;
      ctx.lineWidth = 1.5;
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      ctx.arc(14, 14, 11, 0, Math.PI * 2);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.font = `800 18px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.isLight ? theme.ink.css : theme.warn.css;
      ctx.fillText("◉", 14, 14.5);
    });

    bakeCanvasTexture(scene, "ball:overdrive:a", 32, 32, (ctx) => {
      if (!theme.isLight) {
        ctx.fillStyle = theme.danger.css;
        ctx.globalAlpha = 0.22;
        ctx.beginPath();
        ctx.arc(16, 16, 11, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = 1;
      }
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      ctx.moveTo(16, 3.5);
      ctx.lineTo(28.5, 16);
      ctx.lineTo(16, 28.5);
      ctx.lineTo(3.5, 16);
      ctx.closePath();
      ctx.stroke();
      ctx.font = `800 16px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.isLight ? theme.danger.css : theme.ink.css;
      ctx.fillText("●", 16, 16.5);
    });

    bakeCanvasTexture(scene, "ball:overdrive:b", 32, 32, (ctx) => {
      ctx.strokeStyle = theme.warn.css;
      ctx.lineWidth = 1.6;
      ctx.strokeRect(7, 7, 18, 18);
      ctx.font = `800 16px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.isLight ? theme.ink.css : theme.danger.css;
      ctx.fillText("●", 16, 16.5);
    });

    bakeCanvasTexture(scene, "ball:smash:a", 36, 36, (ctx) => {
      if (!theme.isLight) {
        ctx.fillStyle = theme.danger.css;
        ctx.globalAlpha = 0.26;
        ctx.beginPath();
        ctx.arc(18, 18, 14.5, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = 1;
      }
      if (blur > 0) {
        ctx.shadowColor = theme.danger.css;
        ctx.shadowBlur = blur;
      }
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 2.2;
      ctx.beginPath();
      ctx.moveTo(18, 2);
      ctx.lineTo(34, 18);
      ctx.lineTo(18, 34);
      ctx.lineTo(2, 18);
      ctx.closePath();
      ctx.stroke();
      ctx.shadowBlur = 0;
      ctx.strokeStyle = theme.warn.css;
      ctx.lineWidth = 1.5;
      ctx.strokeRect(8, 8, 20, 20);
      ctx.font = `800 18px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.isLight ? theme.danger.css : theme.ink.css;
      ctx.fillText("◆", 18, 18.5);
    });

    bakeCanvasTexture(scene, "ball:smash:b", 36, 36, (ctx) => {
      ctx.strokeStyle = theme.warn.css;
      ctx.lineWidth = 2.0;
      ctx.beginPath();
      ctx.moveTo(18, 3);
      ctx.lineTo(33, 18);
      ctx.lineTo(18, 33);
      ctx.lineTo(3, 18);
      ctx.closePath();
      ctx.stroke();
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 1.6;
      ctx.strokeRect(7.5, 7.5, 21, 21);
      ctx.font = `800 17px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.isLight ? theme.ink.css : theme.warn.css;
      ctx.fillText("◉", 18, 18.5);
    });

    bakeCanvasTexture(scene, "fx:syn_shockwave", 128, 128, (ctx) => {
      ctx.strokeStyle = theme.danger.css;
      ctx.globalAlpha = theme.isLight ? 0.12 : 0.18;
      ctx.lineWidth = 9;
      ctx.beginPath();
      ctx.arc(64, 64, 44, 0, Math.PI * 2);
      ctx.stroke();
      ctx.globalAlpha = 1;
      ctx.save();
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 2.0;
      ctx.setLineDash([9, 5]);
      traceChamfer(ctx, 8, 8, 120, 120, 18);
      ctx.stroke();
      ctx.restore();
      ctx.strokeStyle = theme.warn.css;
      ctx.globalAlpha = 0.78;
      ctx.lineWidth = 1.2;
      ctx.strokeRect(22, 22, 84, 84);
      ctx.globalAlpha = 1;
      ctx.font = `800 13px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("┏━", 20, 18);
      ctx.fillText("━┓", 108, 18);
      ctx.fillText("┗━", 20, 110);
      ctx.fillText("━┛", 108, 110);
      ctx.fillStyle = theme.warn.css;
      ctx.fillText("◆", 64, 10);
      ctx.fillText("◆", 64, 118);
      ctx.fillText("◆", 10, 64);
      ctx.fillText("◆", 118, 64);
      ctx.fillStyle = theme.danger.css;
      ctx.fillText("×", 34, 34);
      ctx.fillText("×", 94, 34);
      ctx.fillText("×", 34, 94);
      ctx.fillText("×", 94, 94);
    });

    // 8. Theme-Baked Trail & Serve Glyphs (zero raw hex!)
    const trailPalettes = [
      { id: "0", head: "○", cols: [theme.accentAlt, theme.accent, theme.accent, theme.muted, theme.muted, theme.muted] },
      { id: "1", head: "◎", cols: [theme.warn, theme.warn, theme.warn, theme.accentAlt, theme.muted, theme.muted] },
      { id: "2", head: "◇", cols: [theme.danger, theme.danger, theme.warn, theme.warn, theme.muted, theme.muted] },
      { id: "smash", head: "◆", cols: [theme.ink, theme.danger, theme.danger, theme.warn, theme.warn, theme.muted] },
    ];
    const trailTailChars = ["", ":", "·", "·", ".", "."];
    const trailSizes = [14, 14, 15, 13, 13, 11];
    for (const tp of trailPalettes) {
      for (let i = 0; i < 6; i += 1) {
        const ch = i === 0 ? tp.head : trailTailChars[i];
        bakeCanvasTexture(scene, `trail:${tp.id}:${i}`, 16, 16, (ctx) => {
          ctx.font = `800 ${trailSizes[i]}px ${HA.FONT_STACK}`;
          ctx.fillStyle = tp.cols[i].css;
          ctx.fillText(ch, 8, 8.5);
        });
      }
    }

    for (const [side, col] of [
      ["p1", theme.accentAlt],
      ["p2", theme.warn],
    ]) {
      for (const [suffix, ch, px] of [
        ["colon", ":", 14],
        ["dot", "·", 15],
        ["arrow_r", "▶", 13],
        ["arrow_l", "◀", 13],
      ]) {
        bakeCanvasTexture(scene, `serve:${side}:${suffix}`, 16, 16, (ctx) => {
          ctx.font = `800 ${px}px ${HA.FONT_STACK}`;
          ctx.fillStyle = col.css;
          ctx.fillText(ch, 8, 8.5);
        });
      }
    }

    bakeSparkBank(scene);
  }

  class PongScene extends Phaser.Scene {
    constructor() {
      super("PongScene");
      const prefs = loadPrefs();
      this.beaten = loadBeaten();
      this.state = Logic.createInitialState({
        mode: prefs.mode,
        difficulty: prefs.difficulty,
        mods: prefs.mods,
        winScore: prefs.winScore,
        bestRally: HA.storage.getBest("pong"),
        seed: (Date.now() ^ 0x51a7f3) >>> 0,
      });

      this.titleRow = 0; // 0=MODE, 1=CPU TIER, 2=MODS, 3=PLAY TO
      this.lastOverlayKey = "";

      this.p1FlashMs = 0;
      this.p2FlashMs = 0;
      this.p1RecoilX = 0;
      this.p2RecoilX = 0;
      this.hitStopMs = 0;
      this.overdriveTimer = 0;
      this.serveWaveTimer = 0;
      this.logFlashMs = 0;

      this.trailSprites = [];
      this.trailPoints = [];
      this.serveNodes = [];
      this.popupPool = [];
      this.shockPool = [];
      this.shockCursor = 0;
      this.digitSprites = {};
      this.lastRenderedScores = { p1: -1, p2: -1 };
      this.lastLinkText = "";
      this.lastP1Bar = "";
      this.lastP2Bar = "";
      this.activeNodeId = null;
      this.ballGlow = null;
    }

    create() {
      activeScene = this;
      bakeAllTextures(this);

      const dpr = Math.min(window.devicePixelRatio || 1, 2);

      // Court backdrop
      this.add.image(C.CENTER_X, C.CENTER_Y, "bg:court").setDisplaySize(C.WIDTH, C.HEIGHT).setDepth(0);

      // Top & Bottom Hacker Bezel Telemetry
      this.linkText = this.add
        .text(28, 17, "", { fontFamily: HA.FONT_STACK, fontSize: "10.5px", fontStyle: "bold", color: theme.accentAlt.css, resolution: dpr })
        .setOrigin(0, 0.5)
        .setDepth(11);
      this.netLogText = this.add
        .text(268, 17, "> NET_LOG: SOCKET READY // AWAITING HANDSHAKE", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10.5px",
          fontStyle: "bold",
          color: theme.muted.css,
          resolution: dpr,
        })
        .setOrigin(0, 0.5)
        .setDepth(11);
      this.p1BarText = this.add
        .text(28, 565, "", { fontFamily: HA.FONT_STACK, fontSize: "10px", fontStyle: "bold", color: theme.accentAlt.css, resolution: dpr })
        .setOrigin(0, 0.5)
        .setDepth(11);
      this.p2BarText = this.add
        .text(932, 565, "", { fontFamily: HA.FONT_STACK, fontSize: "10px", fontStyle: "bold", color: theme.warn.css, resolution: dpr })
        .setOrigin(1, 0.5)
        .setDepth(11);

      // Giant Block-ASCII On-Court Scoreboard Digits
      const restAlpha = theme.isLight ? 0.2 : 0.24;
      this.restDigitAlpha = restAlpha;
      this.digitSprites = {
        p1Tens: this.add.image(306, 114, "digit:p1:0").setDisplaySize(64, 90).setAlpha(restAlpha).setDepth(1),
        p1Ones: this.add.image(378, 114, "digit:p1:0").setDisplaySize(64, 90).setAlpha(restAlpha).setDepth(1),
        p2Tens: this.add.image(582, 114, "digit:p2:0").setDisplaySize(64, 90).setAlpha(restAlpha).setDepth(1),
        p2Ones: this.add.image(654, 114, "digit:p2:0").setDisplaySize(64, 90).setAlpha(restAlpha).setDepth(1),
      };

      // Dynamic goal-zone strips, wall flash & shatter curtains
      this.goalLeftStrip = this.add.image(29, C.CENTER_Y, "fx:goal_zone:left").setDisplaySize(18, 520).setAlpha(0.24).setDepth(2);
      this.goalRightStrip = this.add.image(931, C.CENTER_Y, "fx:goal_zone:right").setDisplaySize(18, 520).setAlpha(0.24).setDepth(2);
      this.wallFlash = this.add.image(-200, -200, "fx:wall_flash:0").setDisplaySize(96, 12).setAlpha(0).setDepth(2);
      this.goalFlashLeft = this.add.image(38, C.CENTER_Y, "fx:goal_flash:left").setDisplaySize(28, 524).setAlpha(0).setDepth(9);
      this.goalFlashRight = this.add.image(922, C.CENTER_Y, "fx:goal_flash:right").setDisplaySize(28, 524).setAlpha(0).setDepth(9);

      // Serve arrow wave + prompt
      for (let i = 0; i < 3; i += 1) {
        this.serveNodes.push(this.add.image(-100, -100, "serve:p1:dot").setDisplaySize(16, 16).setDepth(3).setVisible(false));
      }
      this.serveHint = this.add
        .text(C.CENTER_X, 356, "", { fontFamily: HA.FONT_STACK, fontSize: "11px", fontStyle: "bold", color: theme.muted.css, resolution: dpr })
        .setOrigin(0.5)
        .setDepth(3)
        .setVisible(false);

      // Center-net Firewall Bumper sprite + Mid-court Kernel Node sprite
      this.firewallSprite = this.add
        .image(C.CENTER_X, C.CENTER_Y, "fx:firewall:p1")
        .setDisplaySize(C.FW_WIDTH, C.FW_HEIGHT)
        .setDepth(4)
        .setVisible(false);
      this.nodeSprite = this.add
        .image(-200, -200, "node:MTU")
        .setDisplaySize(56, 28)
        .setDepth(5)
        .setVisible(false);

      // Match Point banner
      this.matchPointBanner = this.add
        .text(C.CENTER_X, 534, "", { fontFamily: HA.FONT_STACK, fontSize: "11px", fontStyle: "bold", color: theme.accent.css, resolution: dpr })
        .setOrigin(0.5)
        .setDepth(5)
        .setVisible(false);

      // 6-node fading ASCII comet trail
      const trailScales = [1.0, 0.92, 0.85, 0.78, 0.7, 0.62];
      const trailAlphas = [0.78, 0.6, 0.45, 0.32, 0.21, 0.12];
      for (let i = 0; i < 6; i += 1) {
        this.trailSprites.push(
          this.add
            .image(-100, -100, `trail:0:${i}`)
            .setDisplaySize(16 * trailScales[i], 16 * trailScales[i])
            .setAlpha(trailAlphas[i])
            .setDepth(4)
            .setVisible(false)
        );
      }

      // Vertical ASCII Paddles & Ball
      this.p1Sprite = this.add.image(C.P1_X, C.CENTER_Y, "paddle:p1:std:idle").setDisplaySize(C.PADDLE_W, C.PADDLE_H).setDepth(6);
      this.p2Sprite = this.add.image(C.P2_X, C.CENTER_Y, "paddle:p2:std:idle").setDisplaySize(C.PADDLE_W, C.PADDLE_H).setDepth(6);
      this.ballSprite = this.add.image(C.CENTER_X, C.CENTER_Y, "ball:normal").setDisplaySize(24, 24).setDepth(7);
      this.ballGlow = HA.fx.applySpriteGlow(this, this.ballSprite, theme.accentAlt.int, theme, 1.8, 8);

      // SYN-Flood shockwave pool
      for (let i = 0; i < 3; i += 1) {
        this.shockPool.push(this.add.image(-200, -200, "fx:syn_shockwave").setDisplaySize(128, 128).setAlpha(0).setDepth(9));
      }

      // Floating ASCII callout pool (14 Text objects)
      for (let i = 0; i < 14; i += 1) {
        const txt = this.add
          .text(-200, -200, "", { fontFamily: HA.FONT_STACK, fontSize: "14px", fontStyle: "bold", color: theme.ink.css, resolution: dpr })
          .setOrigin(0.5)
          .setDepth(12)
          .setVisible(false);
        this.popupPool.push({ txt, active: false, life: 0, maxLife: 700, vy: -42 });
      }

      // Additive ASCII Spark Emitter + Phaser 3.90 Camera Bloom & Scanlines
      this.sparkEmitter = HA.fx.applySparkBlend(
        this.add
          .particles(0, 0, "fx:star", {
            speed: { min: 100, max: 280 },
            angle: { min: 0, max: 360 },
            gravityY: 0,
            lifespan: { min: 220, max: 460 },
            alpha: { start: 1, end: 0 },
            scale: { start: 0.65, end: 0.25 },
            emitting: false,
          })
          .setDepth(10),
        theme
      );

      HA.fx.applyCameraAtmosphere(this, theme, { bloomStrength: 1.07, vignetteStrength: 0.14 });
      HA.fx.createScanlineOverlay(this, C.WIDTH, C.HEIGHT, theme, 40);

      if (this.game && this.game.canvas) {
        input.enablePointerY(this.game.canvas, C.WIDTH, C.HEIGHT);
      }

      const autoPause = () => {
        if (this.state.phase === "playing" || this.state.phase === "serve" || this.state.phase === "point_scored") {
          Logic.pauseGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
        }
      };
      window.addEventListener("blur", autoPause);
      document.addEventListener("visibilitychange", () => {
        if (document.hidden) autoPause();
      });

      this.syncCourtDigits(true);
      this.syncTelemetry(0);
      this.syncOverlay(true);
      this.syncHud();
    }

    pushLog(msg, colorCss = theme.accentAlt.css) {
      this.logFlashMs = 680;
      this.netLogText.setText(`> NET_LOG: ${msg.slice(0, 56)}`).setColor(colorCss).setAlpha(1);
    }

    emitConeSparks(x, y, angleMin, angleMax, speedMin, speedMax, colorInt, count, keys) {
      HA.ascii.emitSparks(this.sparkEmitter, {
        x,
        y,
        angleMin,
        angleMax,
        speedMin,
        speedMax,
        colorInt,
        count,
        keys,
        reducedMotion: theme.reducedMotion,
      });
    }

    spawnShockwave(x, y) {
      const sp = this.shockPool[this.shockCursor];
      this.shockCursor = (this.shockCursor + 1) % this.shockPool.length;
      this.tweens.killTweensOf(sp);
      const s0 = theme.reducedMotion ? 0.7 : 0.3;
      const s1 = theme.reducedMotion ? 1.0 : 1.35;
      const dur = theme.reducedMotion ? 170 : 280;
      sp.setPosition(x, y).setDisplaySize(128 * s0, 128 * s0).setAlpha(0.95);
      this.tweens.add({
        targets: sp,
        displayWidth: 128 * s1,
        displayHeight: 128 * s1,
        alpha: 0,
        duration: dur,
        ease: "Cubic.easeOut",
      });
    }

    spawnCallout(x, y, text, colorCss, fontSize = "14px", maxLife = 680) {
      const slot = this.popupPool.find((p) => !p.active) || this.popupPool[0];
      slot.active = true;
      slot.life = 0;
      slot.maxLife = maxLife;
      slot.vy = -40;
      slot.txt
        .setText(text)
        .setColor(colorCss)
        .setFontSize(fontSize)
        .setPosition(x, y)
        .setAlpha(1)
        .setVisible(true);
    }

    clearTrail() {
      this.trailPoints.length = 0;
      for (const sp of this.trailSprites) sp.setVisible(false);
    }

    syncCourtDigits(force = false) {
      const s = this.state.score;
      if (force || s.p1 !== this.lastRenderedScores.p1) {
        const p1 = Math.min(99, Math.max(0, s.p1));
        this.digitSprites.p1Tens.setTexture(`digit:p1:${Math.floor(p1 / 10)}`);
        this.digitSprites.p1Ones.setTexture(`digit:p1:${p1 % 10}`);
        this.lastRenderedScores.p1 = s.p1;
      }
      if (force || s.p2 !== this.lastRenderedScores.p2) {
        const p2 = Math.min(99, Math.max(0, s.p2));
        this.digitSprites.p2Tens.setTexture(`digit:p2:${Math.floor(p2 / 10)}`);
        this.digitSprites.p2Ones.setTexture(`digit:p2:${p2 % 10}`);
        this.lastRenderedScores.p2 = s.p2;
      }
    }

    pulseScoreDigits(side) {
      const val = Math.min(99, Math.max(0, this.state.score[side]));
      const tens = Math.floor(val / 10);
      const ones = val % 10;
      const pair =
        side === "p1"
          ? [
              { sp: this.digitSprites.p1Tens, d: tens },
              { sp: this.digitSprites.p1Ones, d: ones },
            ]
          : [
              { sp: this.digitSprites.p2Tens, d: tens },
              { sp: this.digitSprites.p2Ones, d: ones },
            ];
      for (const { sp, d } of pair) {
        sp.setTexture(`digit:flash:${d}`).setAlpha(0.92);
        if (!theme.reducedMotion) sp.setDisplaySize(64 * 1.14, 90 * 1.14);
        this.tweens.killTweensOf(sp);
        this.tweens.add({
          targets: sp,
          alpha: this.restDigitAlpha,
          displayWidth: 64,
          displayHeight: 90,
          delay: 90,
          duration: 420,
          ease: "Quad.easeOut",
          onComplete: () => {
            if (sp.active) sp.setTexture(`digit:${side}:${d}`);
          },
        });
      }
    }

    startNewMatch() {
      savePrefs(this.state.config);
      Logic.startMatch(this.state);
      this.clearTrail();
      this.p1RecoilX = 0;
      this.p2RecoilX = 0;
      this.p1FlashMs = 0;
      this.p2FlashMs = 0;
      this.activeNodeId = null;
      this.nodeSprite.setVisible(false);
      this.firewallSprite.setVisible(false);
      this.syncCourtDigits(true);
      const link = Logic.linkBadge(this.state.config);
      this.pushLog(`CONNECTED :: ttyS0 <-> ${link.peer} (PORT ${link.port})`, theme.accentAlt.css);
      shell.setKeys(this.state.config.mode === "2p" ? PLAY_2P_KEYS : PLAY_1P_KEYS);
      this.syncTelemetry(0);
      this.syncOverlay(true);
      this.syncHud();
      audio.serveTick(false);
    }

    mutateTitleOption(row, delta) {
      const cfg = this.state.config;
      if (row === 0) {
        Logic.setConfig(this.state, { mode: cfg.mode === "1p" ? "2p" : "1p" });
      } else if (row === 1 && cfg.mode === "1p") {
        const order = ["easy", "medium", "hard"];
        const idx = (order.indexOf(cfg.difficulty) + delta + order.length) % order.length;
        Logic.setConfig(this.state, { difficulty: order[idx] });
      } else if (row === 2) {
        Logic.setConfig(this.state, { mods: cfg.mods === "hack" ? "pure" : "hack" });
      } else if (row === 3) {
        const idx = (Logic.WIN_SCORES.indexOf(cfg.winScore) + delta + Logic.WIN_SCORES.length) % Logic.WIN_SCORES.length;
        Logic.setConfig(this.state, { winScore: Logic.WIN_SCORES[idx] });
      }
      savePrefs(this.state.config);
      audio.uiTick();
      this.syncOverlay(true);
      this.syncHud();
    }

    triggerSynFx(x, y, side, speed) {
      sfx.synFlood();
      const col = theme.danger;
      this.spawnShockwave(x, y);
      HA.fx.spawnRing(this, x, y, col.int, { startR: 10, endR: 88, duration: 280, theme });
      if (!theme.reducedMotion) {
        this.hitStopMs = 34;
        HA.fx.cameraPunch(this, 1.024, 125, theme);
        HA.fx.cameraFlash(this, col, 75, theme);
        HA.fx.cameraShake(this, 120, 0.0045, theme);
      }
      const aMin = side === "p1" ? -65 : 115;
      const aMax = side === "p1" ? 65 : 245;
      this.emitConeSparks(x, y, aMin, aMax, 130, 320, col.int, 18);
      this.spawnCallout(C.CENTER_X, 232, "◆ SYN-FLOOD SMASH! ◆", col.css, "16px", 820);
      this.pushLog(`SYN-FLOOD! :: ${side.toUpperCase()} OVERDRIVE (${speed} PX/S)`, col.css);
    }

    handleEvents(events) {
      for (const ev of events) {
        switch (ev.type) {
          case "serve_launch": {
            audio.serveTick(true);
            const link = Logic.linkBadge(this.state.config);
            this.pushLog(`SYN-ACK :: SERVE -> ${ev.dir > 0 ? link.peer : "ttyS0"} (:${link.port})`, theme.accentAlt.css);
            this.emitConeSparks(
              ev.x,
              ev.y,
              ev.dir > 0 ? -35 : 145,
              ev.dir > 0 ? 35 : 215,
              100,
              210,
              (ev.dir > 0 ? theme.accentAlt : theme.warn).int,
              6,
              ["fx:dot", "fx:plus"]
            );
            break;
          }

          case "surge_armed":
            sfx.surgeArm();
            break;

          case "syn_flood":
            this.triggerSynFx(ev.x, ev.y, ev.side, ev.speed);
            break;

          case "kernel_node_spawn":
            sfx.nodeSpawn();
            this.pushLog(`NODE ONLINE :: [${ev.code}] ${ev.label}`, roleColor(ev.role).css);
            break;

          case "kernel_node_claim": {
            sfx.nodeClaim(ev.code);
            const col = roleColor(ev.role);
            HA.fx.spawnRing(this, ev.x, ev.y, col.int, { startR: 12, endR: 72, duration: 250, theme });
            this.emitConeSparks(ev.x, ev.y, 0, 360, 80, 210, col.int, 14, ["fx:star", "fx:plus", "fx:dot"]);
            const cmd =
              ev.code === "MTU"
                ? `sysctl -w net.mtu=148 :: ${ev.owner.toUpperCase()} BUFFER +42%`
                : ev.code === "FW"
                  ? `iptables -A FORWARD :: ${ev.owner.toUpperCase()} FIREWALL UP`
                  : ev.code === "LAG"
                    ? `tc qdisc netem :: ${ev.opponent.toUpperCase()} THROTTLED`
                    : `cpupower -g perf :: PACKET OVERCLOCK!`;
            this.pushLog(cmd, col.css);
            this.spawnCallout(ev.x, ev.y - 14, `[${ev.code}] ${ev.label}!`, col.css, "13px", 760);
            break;
          }

          case "firewall_hit":
            sfx.firewallHit();
            HA.fx.spawnRing(this, ev.x, ev.y, theme.accentAlt.int, { startR: 10, endR: 58, duration: 220, theme });
            HA.fx.cameraShake(this, 80, 0.0032, theme);
            if (!theme.reducedMotion) this.hitStopMs = 20;
            this.emitConeSparks(ev.x, ev.y, ev.owner === "p1" ? -70 : 110, ev.owner === "p1" ? 70 : 250, 110, 240, theme.accentAlt.int, 12);
            this.spawnCallout(ev.x, ev.y - 16, "◆ FW DEFLECT! ◆", theme.accentAlt.css, "13px", 620);
            this.pushLog("IPTABLES DROP :: CENTER FIREWALL DEFLECTED", theme.accentAlt.css);
            break;

          case "wall_hit": {
            audio.wallHit();
            const hKey = ev.heat >= 2 ? "2" : ev.heat === 1 ? "1" : "0";
            const col = ev.heat >= 2 ? theme.danger : ev.heat === 1 ? theme.warn : theme.accentAlt;
            this.wallFlash.setTexture(`fx:wall_flash:${hKey}`).setPosition(ev.x, ev.y).setAlpha(0.95);
            this.tweens.killTweensOf(this.wallFlash);
            this.tweens.add({ targets: this.wallFlash, alpha: 0, duration: 140, ease: "Quad.easeOut" });
            const aMin = ev.side === "top" ? 35 : 215;
            const aMax = ev.side === "top" ? 145 : 325;
            this.emitConeSparks(ev.x, ev.y, aMin, aMax, 80, 190, col.int, ev.heat >= 2 ? 8 : 4, ["fx:dot", "fx:plus", "fx:star"]);
            break;
          }

          case "paddle_hit": {
            audio.pongHit(ev.side, ev.rally, ev.isSmash);
            const isOver = ev.heat >= 2;
            const flashDur = isOver ? 110 : 80;
            const kick = theme.reducedMotion ? 0 : ev.isSynFlood ? 7 : isOver || ev.isSmash ? 6 : 4.5;
            if (ev.side === "p1") {
              this.p1FlashMs = flashDur;
              this.p1RecoilX = -kick;
            } else {
              this.p2FlashMs = flashDur;
              this.p2RecoilX = kick;
            }
            if (ev.isSynFlood) {
              this.triggerSynFx(ev.x, ev.y, ev.side, ev.speed);
            } else {
              if (!theme.reducedMotion && (ev.isSmash || isOver)) {
                this.hitStopMs = ev.isSmash ? 24 : 14;
              }
              const baseCol = isOver ? theme.danger : ev.side === "p1" ? theme.accentAlt : theme.warn;
              const aMin = ev.side === "p1" ? -60 : 120;
              const aMax = ev.side === "p1" ? 60 : 240;
              this.emitConeSparks(ev.x, ev.y, aMin, aMax, 110, 270, baseCol.int, isOver ? 14 : 7);
            }

            if (ev.rally === 6) {
              this.spawnCallout(C.CENTER_X, 230, "WARM RALLY ×6", theme.warn.css, "13px");
              this.pushLog("TCP STREAM :: RALLY ×06 · WARM HEAT", theme.warn.css);
            } else if (ev.rally === 10) {
              this.spawnCallout(C.CENTER_X, 230, "RALLY ×10!", theme.warn.css, "15px");
            } else if (ev.rally === 12) {
              this.spawnCallout(C.CENTER_X, 230, "◆ OVERDRIVE ×12! ◆", theme.danger.css, "16px", 820);
              this.pushLog("ICMP FLOOD :: RALLY ×12 OVERDRIVE", theme.danger.css);
            } else if (ev.rally >= 15 && ev.rally % 5 === 0) {
              this.spawnCallout(C.CENTER_X, 230, `◆ RALLY ×${ev.rally}! ◆`, theme.danger.css, "16px", 820);
            } else if (ev.isSpinCut && !ev.isSynFlood) {
              const cx = ev.side === "p1" ? ev.x + 42 : ev.x - 42;
              this.spawnCallout(cx, ev.y - 16, "SPIN!", theme.accentAlt.css, "12px", 480);
            }
            break;
          }

          case "point_scored": {
            audio.scorePoint(ev.scorer === "p1", this.state.config.mode === "1p");
            this.clearTrail();
            this.syncCourtDigits(true);
            this.pulseScoreDigits(ev.scorer);
            HA.storage.setBest("pong", this.state.bestRally);

            const curtain = ev.goalSide === "left" ? this.goalFlashLeft : this.goalFlashRight;
            curtain.setAlpha(0.88);
            this.tweens.killTweensOf(curtain);
            this.tweens.add({ targets: curtain, alpha: 0, duration: 360, ease: "Quad.easeOut" });

            const aMin = ev.goalSide === "left" ? -70 : 110;
            const aMax = ev.goalSide === "left" ? 70 : 250;
            this.emitConeSparks(ev.x, ev.y, aMin, aMax, 130, 360, theme.danger.int, 20, [
              "fx:star",
              "fx:plus",
              "fx:cross",
              "fx:dot",
              "fx:shade",
              "fx:chunk",
            ]);
            HA.fx.spawnRing(this, ev.x, ev.y, theme.danger.int, { startR: 12, endR: 96, duration: 300, theme });

            if (!theme.reducedMotion) {
              this.hitStopMs = 36;
              HA.fx.cameraShake(this, 180, 0.0055, theme);
              HA.fx.cameraFlash(this, theme.danger, 85, theme);
              if (ev.isAce) HA.fx.cameraPunch(this, 1.024, 140, theme);
            }
            const p1Str = String(ev.p1).padStart(2, "0");
            const p2Str = String(ev.p2).padStart(2, "0");
            this.pushLog(
              ev.isAce ? `ICMP UNREACHABLE :: ${ev.scorer.toUpperCase()} ACE (${p1Str}-${p2Str})` : `PACKET DELIVERED :: P1 ${p1Str}-${p2Str} P2`,
              ev.scorer === "p1" ? theme.ok.css : theme.danger.css
            );
            if (ev.isAce) {
              const ax = ev.goalSide === "left" ? 130 : C.WIDTH - 130;
              const col = ev.scorer === "p1" ? theme.accentAlt.css : theme.warn.css;
              this.spawnCallout(ax, ev.y, "◆ ACE! ◆", col, "15px", 760);
            }
            if (ev.enteredMatchPoint) {
              const deuce = ev.p1 === ev.p2;
              const mpColor = deuce ? theme.danger.css : ev.p1 > ev.p2 ? theme.accent.css : theme.warn.css;
              this.spawnCallout(C.CENTER_X, 206, deuce ? "◆ FINAL POINT ◆" : "◆ MATCH POINT ◆", mpColor, "15px", 860);
            }
            break;
          }

          case "match_over": {
            const p1Won = ev.winner === "p1";
            audio.matchWin(this.state.config.mode === "2p" ? true : p1Won);
            HA.storage.setBest("pong", this.state.bestRally);
            if (this.state.config.mode === "1p" && p1Won) {
              this.beaten[this.state.config.difficulty] = true;
              saveBeaten(this.beaten);
            }
            HA.fx.cameraPunch(this, 1.026, 170, theme);
            HA.fx.cameraFlash(this, p1Won ? theme.ok : theme.danger, 100, theme);
            HA.fx.spawnRing(this, C.CENTER_X, C.CENTER_Y, (p1Won ? theme.ok : theme.danger).int, { startR: 16, endR: 140, duration: 380, theme });
            this.clearTrail();
            break;
          }

          default:
            break;
        }
      }
    }

    syncTelemetry() {
      const s = this.state;
      const link = Logic.linkBadge(s.config);
      const mult = (s.ball.speed / C.BASE_SPEED).toFixed(1);
      const linkStr = `LINK: ttyS0 <-> ${link.peer} · ${mult}×`;
      if (linkStr !== this.lastLinkText) {
        this.lastLinkText = linkStr;
        this.linkText.setText(linkStr);
      }

      if (s.config.mods === "pure") {
        const p1Str = "P1: PURE CLASSIC · SPIN + RALLY HEAT";
        const p2Str = `${s.config.mode === "2p" ? "P2: LOCAL" : `CPU: ${link.peer}`} · :${link.port}`;
        if (p1Str !== this.lastP1Bar) {
          this.lastP1Bar = p1Str;
          this.p1BarText.setText(p1Str).setColor(theme.muted.css);
        }
        if (p2Str !== this.lastP2Bar) {
          this.lastP2Bar = p2Str;
          this.p2BarText.setText(p2Str).setColor(theme.muted.css);
        }
        return;
      }

      const formatSide = (paddle, sideLabel, extra) => {
        const parts = [];
        if (paddle.surgeWindow > 0) parts.push("[SYN ARMED!]");
        else if (paddle.surgeCooldown > 0) {
          const pct = 1 - paddle.surgeCooldown / C.SURGE_COOLDOWN_SEC;
          const fill = Math.max(0, Math.min(3, Math.floor(pct * 3)));
          parts.push(`[SYN ${"▓".repeat(fill)}${"░".repeat(3 - fill)}]`);
        } else {
          parts.push("[SYN READY]");
        }
        if (paddle.mtuTimer > 0) parts.push(`[MTU ${String(Math.ceil(paddle.mtuTimer)).padStart(2, "0")}s]`);
        if (s.firewall && s.firewall.owner === (paddle === s.p1 ? "p1" : "p2")) {
          parts.push(`[FW ${String(Math.ceil(s.firewall.ttl)).padStart(2, "0")}s]`);
        }
        if (paddle.lagTimer > 0) parts.push(`[LAG ${String(Math.ceil(paddle.lagTimer)).padStart(2, "0")}s]`);
        if (extra) parts.push(extra);
        return `${sideLabel}: ${parts.join(" ")}`;
      };

      const p1Str = formatSide(s.p1, "P1", null);
      const p2Str = formatSide(s.p2, s.config.mode === "2p" ? "P2" : link.peer.toUpperCase(), `:${link.port}`);
      if (p1Str !== this.lastP1Bar) {
        this.lastP1Bar = p1Str;
        const col = s.p1.surgeWindow > 0 ? theme.danger.css : s.p1.mtuTimer > 0 ? theme.ok.css : theme.accentAlt.css;
        this.p1BarText.setText(p1Str).setColor(col);
      }
      if (p2Str !== this.lastP2Bar) {
        this.lastP2Bar = p2Str;
        const col = s.p2.lagTimer > 0 ? theme.warn.css : s.p2.mtuTimer > 0 ? theme.ok.css : theme.warn.css;
        this.p2BarText.setText(p2Str).setColor(col);
      }
    }

    syncHud() {
      const s = this.state;
      const heat = Logic.effectiveHeat(s);
      const speedMult = (s.ball.speed / C.BASE_SPEED).toFixed(1);
      const rallyTone = heat >= 2 ? "danger" : heat === 1 ? "warn" : s.rally >= 3 ? "accent" : "";
      const maxS = Math.max(s.score.p1, s.score.p2);
      const isMatchPoint = s.phase !== "title" && s.phase !== "match_over" && maxS === s.config.winScore - 1;

      shell.setHud({
        stage: Logic.modeBadge(s.config),
        values: {
          rally: String(s.rally).padStart(2, "0"),
          speed: `${speedMult}×`,
          best: String(s.bestRally).padStart(2, "0"),
        },
        tones: {
          rally: rallyTone,
          speed: heat >= 2 ? "danger" : heat === 1 ? "warn" : "",
          best: s.isNewBestRally ? "ok" : "accent",
        },
        livesText: isMatchPoint ? "◆ MATCH PT" : `TO ${s.config.winScore}`,
        livesLow: isMatchPoint,
        muted: audio.isMuted(),
        phase: s.phase,
      });
    }

    syncOverlay(force = false) {
      const s = this.state;
      const bKey = `${this.beaten.easy ? 1 : 0}${this.beaten.medium ? 1 : 0}${this.beaten.hard ? 1 : 0}`;
      const cfgKey = `${s.phase}:${this.titleRow}:${s.config.mode}:${s.config.difficulty}:${s.config.mods}:${s.config.winScore}:${bKey}`;
      if (!force && cfgKey === this.lastOverlayKey) return;
      this.lastOverlayKey = cfgKey;

      if (s.phase === "serve" || s.phase === "playing" || s.phase === "point_scored") {
        shell.hideOverlay();
        return;
      }

      if (s.phase === "title") {
        shell.setKeys(TITLE_KEYS);
        const is2p = s.config.mode === "2p";
        if (is2p && this.titleRow === 1) this.titleRow = 0;
        const ownedCount = (this.beaten.easy ? 1 : 0) + (this.beaten.medium ? 1 : 0) + (this.beaten.hard ? 1 : 0);
        const gauntletStr = `${ownedCount}/3 · cron ${this.beaten.easy ? "[OK]" : "[..]"} · sshd ${this.beaten.medium ? "[OK]" : "[..]"} · systemd ${this.beaten.hard ? "[OK]" : "[..]"}`;

        shell.showOverlay({
          badge: "HAYATO // NETCAT 02",
          asciiArt: TITLE_ASCII,
          subtitle: "Packet duel over live TCP bus. Time Space on paddle hit for SYN-FLOOD smashes & claim Kernel Nodes.",
          configRows: [
            {
              label: "MODE",
              focused: this.titleRow === 0,
              options: [
                {
                  label: "1P vs CPU",
                  active: s.config.mode === "1p",
                  onClick: () => {
                    this.titleRow = 0;
                    Logic.setConfig(s, { mode: "1p" });
                    savePrefs(s.config);
                    audio.uiTick();
                    this.syncOverlay(true);
                    this.syncHud();
                  },
                },
                {
                  label: "2P LOCAL",
                  active: s.config.mode === "2p",
                  onClick: () => {
                    this.titleRow = 0;
                    Logic.setConfig(s, { mode: "2p" });
                    savePrefs(s.config);
                    audio.uiTick();
                    this.syncOverlay(true);
                    this.syncHud();
                  },
                },
              ],
            },
            {
              label: "DAEMON",
              focused: !is2p && this.titleRow === 1,
              disabled: is2p,
              options: ["easy", "medium", "hard"].map((d) => ({
                label: `${Logic.DIFFICULTIES[d].label}${this.beaten[d] ? " *" : ""}`,
                active: s.config.difficulty === d,
                onClick: () => {
                  this.titleRow = 1;
                  Logic.setConfig(s, { difficulty: d });
                  savePrefs(s.config);
                  audio.uiTick();
                  this.syncOverlay(true);
                  this.syncHud();
                },
              })),
            },
            {
              label: "MODS",
              focused: this.titleRow === 2,
              options: [
                {
                  label: "HACK",
                  active: s.config.mods === "hack",
                  onClick: () => {
                    this.titleRow = 2;
                    Logic.setConfig(s, { mods: "hack" });
                    savePrefs(s.config);
                    audio.uiTick();
                    this.syncOverlay(true);
                    this.syncHud();
                  },
                },
                {
                  label: "PURE",
                  active: s.config.mods === "pure",
                  onClick: () => {
                    this.titleRow = 2;
                    Logic.setConfig(s, { mods: "pure" });
                    savePrefs(s.config);
                    audio.uiTick();
                    this.syncOverlay(true);
                    this.syncHud();
                  },
                },
              ],
            },
            {
              label: "PLAY TO",
              focused: this.titleRow === 3,
              options: Logic.WIN_SCORES.map((pts) => ({
                label: String(pts),
                active: s.config.winScore === pts,
                onClick: () => {
                  this.titleRow = 3;
                  Logic.setConfig(s, { winScore: pts });
                  savePrefs(s.config);
                  audio.uiTick();
                  this.syncOverlay(true);
                  this.syncHud();
                },
              })),
            },
          ],
          stats: [
            ["GAUNTLET", gauntletStr, ownedCount === 3 ? "ok" : "accent"],
            ["BEST RALLY", `${s.bestRally} VOLLEYS`, "warn"],
          ],
          actions: [
            {
              key: "SPACE",
              label: "Open Socket",
              primary: true,
              onClick: () => this.startNewMatch(),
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
          badge: "SOCKET SUSPENDED",
          title: "PAUSED",
          stats: [
            ["SCORE", `${s.score.p1} ─ ${s.score.p2}  (TO ${s.config.winScore})`, "ok"],
            ["MODE", Logic.modeBadge(s.config), ""],
            ["LONGEST RALLY", `${s.longestRally} VOLLEYS`, "warn"],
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
            { key: "R", label: "Restart", onClick: () => this.startNewMatch() },
            {
              key: "T",
              label: "Setup",
              onClick: () => {
                Logic.returnToTitle(s);
                this.clearTrail();
                this.syncCourtDigits(true);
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

      if (s.phase === "match_over") {
        const is1P = s.config.mode === "1p";
        const p1Won = s.winner === "p1";
        const badge = is1P ? (p1Won ? "◆ DAEMON OWNED" : "CONNECTION RESET") : p1Won ? "◆ P1 VICTORY" : "◆ P2 VICTORY";
        const heading = p1Won ? "PLAYER 1 WINS" : is1P ? "DAEMON WINS" : "PLAYER 2 WINS";
        const peakMult = (s.peakSpeed / C.BASE_SPEED).toFixed(1);
        const nextTier = is1P && p1Won ? (s.config.difficulty === "easy" ? "medium" : s.config.difficulty === "medium" ? "hard" : null) : null;

        const stats = [
          ["FINAL SCORE", `${s.score.p1} ─ ${s.score.p2}`, p1Won ? "ok" : "warn"],
          ["MODE", `${Logic.modeBadge(s.config)} · TO ${s.config.winScore}`, ""],
          ["LONGEST RALLY", `${s.longestRally} VOLLEYS`, "warn"],
          ["PEAK SPEED", `${s.peakSpeed} PX/S (${peakMult}×)`, "accent"],
          ["BEST RALLY", s.isNewBestRally ? `◆ ${s.bestRally} NEW RECORD` : `${s.bestRally} VOLLEYS`, s.isNewBestRally ? "ok" : "accent"],
        ];
        if (s.config.mods === "hack") {
          stats.push(["SYN / NODES", `${s.synCount.p1} SMASHES · ${s.nodesClaimed} NODES`, "accent"]);
        }

        const actions = [];
        if (nextTier) {
          actions.push({
            key: "N",
            label: `Next: ${Logic.DIFFICULTIES[nextTier].label}`,
            primary: true,
            onClick: () => {
              Logic.setConfig(s, { difficulty: nextTier });
              this.startNewMatch();
            },
          });
        }
        actions.push({
          key: "SPACE",
          label: "Rematch",
          primary: !nextTier,
          onClick: () => this.startNewMatch(),
        });
        actions.push({
          key: "T",
          label: "Setup",
          onClick: () => {
            Logic.returnToTitle(s);
            this.clearTrail();
            this.syncCourtDigits(true);
            this.syncOverlay(true);
            this.syncHud();
            audio.uiTick();
          },
        });
        actions.push({ key: "ESC", label: "Library", onClick: () => HA.quitToLibrary(shell) });

        shell.showOverlay({ badge, title: heading, stats, actions });
      }
    }

    update(time, delta) {
      const snap = input.poll();
      const j = snap.justPressed;
      const p2Surge = p2SurgeQueued;
      const wantNextTier = nextTierQueued;
      p2SurgeQueued = false;
      nextTierQueued = false;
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
        if (j.up || j.down) {
          const rows = this.state.config.mode === "2p" ? [0, 2, 3] : [0, 1, 2, 3];
          const curIdx = Math.max(0, rows.indexOf(this.titleRow));
          const nextIdx = (curIdx + (j.down ? 1 : -1) + rows.length) % rows.length;
          this.titleRow = rows[nextIdx];
          audio.uiTick();
          this.syncOverlay(true);
        }
        if (j.left || j.right) {
          this.mutateTitleOption(this.titleRow, j.right ? 1 : -1);
        }
        if (j.action) this.startNewMatch();
        return;
      }

      if (j.escape) {
        if (phase === "paused" || phase === "match_over") {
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
        if (phase === "serve" || phase === "playing" || phase === "point_scored") {
          Logic.pauseGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
          audio.uiTick();
          return;
        }
      }

      if (j.setup && (phase === "paused" || phase === "match_over")) {
        Logic.returnToTitle(this.state);
        this.clearTrail();
        this.syncCourtDigits(true);
        this.syncOverlay(true);
        this.syncHud();
        audio.uiTick();
        return;
      }

      if (j.restart) {
        this.startNewMatch();
        return;
      }

      if (wantNextTier && phase === "match_over" && this.state.config.mode === "1p" && this.state.winner === "p1") {
        const nextTier = this.state.config.difficulty === "easy" ? "medium" : this.state.config.difficulty === "medium" ? "hard" : null;
        if (nextTier) {
          Logic.setConfig(this.state, { difficulty: nextTier });
          this.startNewMatch();
          return;
        }
      }

      let p1Surge = false;
      if (j.action) {
        if (phase === "paused") {
          Logic.resumeGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
          audio.uiTick();
          return;
        }
        if (phase === "match_over") {
          this.startNewMatch();
          return;
        }
        if (phase === "serve") {
          const evs = Logic.serveBall(this.state);
          this.handleEvents(evs);
          this.syncHud();
        } else if (phase === "playing") {
          p1Surge = true;
        } else if (phase === "point_scored" && this.state.pointTimer <= C.POINT_DELAY_SEC - C.POINT_SKIP_GUARD_SEC) {
          this.state.pointTimer = 0;
        }
      }

      // Tick floating callouts & log flash even during hit-stop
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

      if (this.logFlashMs > 0) {
        this.logFlashMs = Math.max(0, this.logFlashMs - delta);
        if (this.logFlashMs === 0) {
          this.netLogText.setColor(theme.muted.css).setAlpha(0.84);
        }
      }

      if (this.hitStopMs > 0) {
        this.hitStopMs = Math.max(0, this.hitStopMs - delta);
        return;
      }

      // Step deterministic simulation
      if (phase === "serve" || phase === "playing" || phase === "point_scored") {
        const events = Logic.step(this.state, { ...snap, p1Surge, p2Surge }, delta / 1000);
        if (events.length > 0) {
          this.handleEvents(events);
          this.syncOverlay();
          this.syncHud();
        }
      }

      // Update paddles (MTU height + surge/hit state + LAG micro-jitter)
      const dtSec = delta / 1000;
      if (this.p1FlashMs > 0) this.p1FlashMs = Math.max(0, this.p1FlashMs - delta);
      if (this.p2FlashMs > 0) this.p2FlashMs = Math.max(0, this.p2FlashMs - delta);
      const decay = Math.pow(0.0005, dtSec);
      this.p1RecoilX = Math.abs(this.p1RecoilX) < 0.08 ? 0 : this.p1RecoilX * decay;
      this.p2RecoilX = Math.abs(this.p2RecoilX) < 0.08 ? 0 : this.p2RecoilX * decay;

      const p1Size = this.state.p1.mtuTimer > 0 ? "exp" : "std";
      const p2Size = this.state.p2.mtuTimer > 0 ? "exp" : "std";
      const p1Mode = this.state.p1.surgeWindow > 0 ? "surge" : this.p1FlashMs > 0 ? "hit" : "idle";
      const p2Mode = this.state.p2.surgeWindow > 0 ? "surge" : this.p2FlashMs > 0 ? "hit" : "idle";
      const p1Tex = `paddle:p1:${p1Size}:${p1Mode}`;
      const p2Tex = `paddle:p2:${p2Size}:${p2Mode}`;
      if (this.p1Sprite.texture.key !== p1Tex) this.p1Sprite.setTexture(p1Tex);
      if (this.p2Sprite.texture.key !== p2Tex) this.p2Sprite.setTexture(p2Tex);
      const p1Jitter = !theme.reducedMotion && this.state.p1.lagTimer > 0 ? Math.sin(time * 0.09) * 1.4 : 0;
      const p2Jitter = !theme.reducedMotion && this.state.p2.lagTimer > 0 ? Math.sin(time * 0.09) * 1.4 : 0;
      this.p1Sprite.setDisplaySize(C.PADDLE_W, this.state.p1.h).setPosition(this.state.p1.x + this.p1RecoilX + p1Jitter, this.state.p1.y);
      this.p2Sprite.setDisplaySize(C.PADDLE_W, this.state.p2.h).setPosition(this.state.p2.x + this.p2RecoilX + p2Jitter, this.state.p2.y);

      // Update Mid-court Kernel Node sprite + glow/shine
      const nd = this.state.kernelNode;
      if (nd) {
        if (this.activeNodeId !== nd.id) {
          this.activeNodeId = nd.id;
          this.nodeSprite.setTexture(`node:${nd.code}`).setVisible(true).setAlpha(1);
          if (this.nodeSprite.postFX) this.nodeSprite.postFX.clear();
          HA.fx.applySpriteGlow(this, this.nodeSprite, roleColor(nd.role).int, theme, 2.0, 9);
          HA.fx.applySpriteShine(this, this.nodeSprite, theme, 0.65);
          if (!theme.reducedMotion) {
            this.nodeSprite.setDisplaySize(56 * 0.4, 28 * 0.4);
            this.tweens.add({ targets: this.nodeSprite, displayWidth: 56, displayHeight: 28, duration: 180, ease: "Back.easeOut" });
          } else {
            this.nodeSprite.setDisplaySize(56, 28);
          }
        }
        const bob = theme.reducedMotion ? 0 : Math.sin(time * 0.006) * 2.5;
        const alpha = nd.ttl < 3.0 && !theme.reducedMotion ? (Math.floor(time / 120) % 2 === 0 ? 1 : 0.45) : 1;
        this.nodeSprite.setPosition(nd.x, nd.y + bob).setAlpha(alpha);
      } else if (this.activeNodeId !== null) {
        this.activeNodeId = null;
        this.nodeSprite.setVisible(false);
      }

      // Update Center-net Firewall Bumper sprite
      const fw = this.state.firewall;
      if (fw) {
        const fKey = `fx:firewall:${fw.owner}`;
        if (this.firewallSprite.texture.key !== fKey) this.firewallSprite.setTexture(fKey);
        const alpha = fw.ttl < 2.2 && !theme.reducedMotion ? (Math.floor(time / 100) % 2 === 0 ? 0.95 : 0.4) : 0.95;
        this.firewallSprite.setPosition(fw.x, fw.y).setDisplaySize(fw.w, fw.h).setAlpha(alpha).setVisible(true);
      } else {
        this.firewallSprite.setVisible(false);
      }

      // Update Ball core + dynamic glow + trail
      const heat = Logic.effectiveHeat(this.state);
      const isSmashBall = this.state.ball.synActive;
      let bTex = "ball:normal";
      let bSize = 24;
      let glowColor = theme.accentAlt.int;
      let glowStr = 1.6;
      if (isSmashBall) {
        this.overdriveTimer += delta;
        const alt = !theme.reducedMotion && Math.floor(this.overdriveTimer / 55) % 2 === 1;
        bTex = alt ? "ball:smash:b" : "ball:smash:a";
        bSize = 36;
        glowColor = theme.danger.int;
        glowStr = 3.0;
      } else if (heat === 1) {
        bTex = "ball:warm";
        bSize = theme.reducedMotion ? 28 : 28 * (1.035 + 0.035 * Math.sin(time * 0.05));
        glowColor = theme.warn.int;
        glowStr = 2.1;
      } else if (heat >= 2) {
        this.overdriveTimer += delta;
        const alt = !theme.reducedMotion && Math.floor(this.overdriveTimer / 70) % 2 === 1;
        bTex = alt ? "ball:overdrive:b" : "ball:overdrive:a";
        bSize = 32;
        glowColor = theme.danger.int;
        glowStr = 2.6;
      }
      if (this.ballSprite.texture.key !== bTex) this.ballSprite.setTexture(bTex);
      if (this.ballGlow) {
        this.ballGlow.color = glowColor;
        this.ballGlow.outerStrength = glowStr;
      }
      this.ballSprite
        .setDisplaySize(bSize, bSize)
        .setPosition(this.state.ball.x, this.state.ball.y)
        .setVisible(this.state.phase !== "point_scored");

      if (this.state.phase === "playing") {
        this.trailPoints.unshift({ x: this.state.ball.x, y: this.state.ball.y });
        if (this.trailPoints.length > 11) this.trailPoints.pop();
        const offsets = [1, 2, 4, 6, 8, 10];
        const tId = isSmashBall ? "smash" : heat >= 2 ? "2" : heat === 1 ? "1" : "0";
        for (let i = 0; i < this.trailSprites.length; i += 1) {
          const pt = this.trailPoints[offsets[i]];
          if (pt) {
            const k = `trail:${tId}:${i}`;
            if (this.trailSprites[i].texture.key !== k) this.trailSprites[i].setTexture(k);
            this.trailSprites[i].setPosition(pt.x, pt.y).setVisible(true);
          } else {
            this.trailSprites[i].setVisible(false);
          }
        }
      }

      // Serve direction arrow wave
      if (this.state.phase === "serve") {
        this.serveWaveTimer += delta;
        const dir = this.state.serveDir;
        const side = dir > 0 ? "p1" : "p2";
        const keys = dir > 0 ? [`serve:${side}:colon`, `serve:${side}:dot`, `serve:${side}:arrow_r`] : [`serve:${side}:colon`, `serve:${side}:dot`, `serve:${side}:arrow_l`];
        const stepIdx = Math.floor(this.serveWaveTimer / 180) % 3;
        const alphas = [0.95, 0.55, 0.3];
        for (let i = 0; i < 3; i += 1) {
          const dist = 24 + i * 14;
          const a = theme.reducedMotion ? 0.85 : alphas[(i - stepIdx + 3) % 3];
          this.serveNodes[i]
            .setTexture(keys[i])
            .setAlpha(a)
            .setPosition(this.state.ball.x + dir * dist, this.state.ball.y)
            .setVisible(true);
        }
        const serverLabel =
          dir > 0 ? "[ P1 SERVE · SPACE ]" : this.state.config.mode === "2p" ? "[ P2 SERVE · SPACE ]" : "[ DAEMON SERVE ]";
        this.serveHint.setText(serverLabel).setVisible(true);
      } else {
        for (const n of this.serveNodes) n.setVisible(false);
        this.serveHint.setVisible(false);
      }

      // Goal-zone strips & Match Point banner
      const leftHot = this.state.phase === "playing" && this.state.ball.vx < 0 && this.state.ball.x < 220;
      const rightHot = this.state.phase === "playing" && this.state.ball.vx > 0 && this.state.ball.x > 740;
      const baseStrip = theme.isLight ? 0.3 : 0.24;
      const lerp = Math.min(1, delta / 120);
      this.goalLeftStrip.alpha += ((leftHot ? 0.88 : baseStrip) - this.goalLeftStrip.alpha) * lerp;
      this.goalRightStrip.alpha += ((rightHot ? 0.88 : baseStrip) - this.goalRightStrip.alpha) * lerp;

      const sc = this.state.score;
      const mpThreshold = this.state.config.winScore - 1;
      const p1MP = sc.p1 === mpThreshold;
      const p2MP = sc.p2 === mpThreshold;
      const showMP = (p1MP || p2MP) && this.state.phase !== "title" && this.state.phase !== "match_over";
      if (showMP) {
        if (p1MP && p2MP) {
          this.matchPointBanner.setText("◆ ═ [ FINAL POINT · DEUCE ] ═ ◆").setColor(theme.danger.css);
        } else if (p1MP) {
          this.matchPointBanner.setText("◆ ═ [ MATCH POINT · P1 ] ═ ◆").setColor(theme.accent.css);
        } else {
          const rightName = this.state.config.mode === "2p" ? "P2" : Logic.linkBadge(this.state.config).peer.toUpperCase();
          this.matchPointBanner.setText(`◆ ═ [ MATCH POINT · ${rightName} ] ═ ◆`).setColor(theme.warn.css);
        }
        const breathe = theme.reducedMotion ? 0.85 : 0.75 + 0.2 * Math.sin(time * 0.009);
        this.matchPointBanner.setAlpha(breathe).setVisible(true);
      } else {
        this.matchPointBanner.setVisible(false);
      }

      this.syncTelemetry();
    }
  }

  HA.fontsReady(350).then(() => {
    const config = HA.createPhaserConfig({
      width: C.WIDTH,
      height: C.HEIGHT,
      parent: "ha-canvas-mount",
      scene: PongScene,
      theme,
    });
    new Phaser.Game(config);
  });
})();
