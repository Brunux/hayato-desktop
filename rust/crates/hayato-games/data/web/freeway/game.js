/* Freeway — Phaser 3.90 Cyberdeck ASCII 10-Lane Kernel Bus Renderer (v2)
 *
 * Uses HayatoArcade (`_shared/hayato-arcade.js`) + FreewayLogic (`logic.js`).
 * Features 4-way lateral weave, `nice -20` phase dash with ghost afterimages,
 * [KEY] Root Key multiplier & [SLP] SIGSTOP traffic freeze pickups, TIMED +
 * SECTORS checkpoint continuation, live DMESG_LOG & hex bus gutters, and
 * Phaser 3.90 postFX bloom/glow/shine/scanline/ring/punch visual polish.
 */
(() => {
  "use strict";

  const HA = window.HayatoArcade;
  const Logic = window.FreewayLogic;
  const C = Logic.CONST;

  const PREFS_KEY = "hayato.arcade.freeway.prefs";
  const UNLOCKED_KEY = "hayato.arcade.freeway.unlockedSector";

  const TITLE_ASCII = [
    "╔═══ ╔══╗ ╔═══ ╔═══ ╦   ╦ ╔══╗ ╦   ╦",
    "╠══  ╠═╦╝ ╠══  ╠══  ║ ╦ ║ ╠══╣ ╚═╦═╝",
    "╩    ╩ ╚═ ╚═══ ╚═══ ╚═╩═╝ ╩  ╩   ╩  ",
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

  function bestKey(cfg) {
    if (cfg.mode === "sectors") {
      return `freeway.sectors.${cfg.traffic}`;
    }
    return `freeway.${cfg.duration}.${cfg.traffic}`;
  }

  function loadUnlockedSector() {
    try {
      const n = Number(localStorage.getItem(UNLOCKED_KEY) || "1");
      return Number.isFinite(n) ? Math.max(1, Math.min(C.MAX_SECTORS, Math.floor(n))) : 1;
    } catch (_) {
      return 1;
    }
  }

  function saveUnlockedSector(sec) {
    const clean = Math.max(1, Math.min(C.MAX_SECTORS, Math.floor(Number(sec) || 1)));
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
        mode: Logic.MODES.includes(raw.mode) ? raw.mode : "timed",
        duration: Logic.DURATIONS.includes(raw.duration) ? raw.duration : 90,
        traffic: Logic.TRAFFIC_TIERS[raw.traffic] ? raw.traffic : "normal",
        startSector: Math.max(1, Math.min(unlocked, Math.floor(Number(raw.startSector) || 1))),
      };
    } catch (_) {
      return { mode: "timed", duration: 90, traffic: "normal", startSector: 1 };
    }
  }

  function savePrefs(cfg) {
    try {
      localStorage.setItem(PREFS_KEY, JSON.stringify(cfg));
    } catch (_) {
      /* ignore */
    }
  }

  function transparentCss(col) {
    return `rgba(${col.rgb.r}, ${col.rgb.g}, ${col.rgb.b}, 0)`;
  }

  const theme = HA.resolveTheme();
  const audio = HA.createAudio();
  const input = HA.createInput(audio);

  const TITLE_KEYS = [
    { key: "↑/↓", label: "Row" },
    { key: "←/→", label: "Pick" },
    { key: "Space", label: "Start" },
    { key: "M", label: "Sound", optional: true },
  ];
  const PLAY_KEYS = [
    { key: "WASD/Arrows", label: "Move" },
    { key: "Space", label: "Phase Dash" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
    { key: "M", label: "Sound", optional: true },
  ];

  const initPrefs = loadPrefs();
  const shell = HA.createShell({
    title: "KERNEL BUS",
    kpis: [
      { id: "cross", label: "CROSSINGS", short: "CRS", initial: "00", tone: "ok" },
      { id: "score", label: "SCORE", short: "PTS", initial: "00000", tone: "" },
      { id: "best", label: "BEST", short: "HI", initial: String(HA.storage.getBest(bestKey(initPrefs))).padStart(2, "0"), tone: "accent" },
    ],
    keys: TITLE_KEYS,
    onToggleMute: () => {
      audio.toggleMute();
      if (activeScene) activeScene.syncHud();
    },
  });

  let activeScene = null;

  // Hitbox-safe texture padding: 6px rear taillight halo + 28px directional headlight cone
  const REAR_PAD = 6;
  const BEAM_W = 28;

  function vehicleOriginX(kind, dir) {
    const w = Logic.VEHICLE_SPECS[kind].w;
    const total = w + REAR_PAD + BEAM_W;
    return dir > 0 ? (REAR_PAD + w * 0.5) / total : (BEAM_W + w * 0.5) / total;
  }

  function bakeAllTextures(scene) {
    const { bakeCanvasTexture, stampGlyphRow, drawRoundedRect, bakeSparkBank } = HA.ascii;

    // 1. Static Cached 10-Lane Divided Kernel Bus Highway Backdrop
    bakeCanvasTexture(scene, "bg:highway", C.WIDTH, C.HEIGHT, (ctx) => {
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(0, 0, C.WIDTH, C.HEIGHT);

      // Top & bottom cyberdeck telemetry bezels (y=4..24 and y=556..576)
      ctx.fillStyle = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.65 : 0.55).css;
      ctx.fillRect(C.ROAD_LEFT, 4, C.ROAD_RIGHT - C.ROAD_LEFT, 20);
      ctx.fillRect(C.ROAD_LEFT, C.START_BOTTOM, C.ROAD_RIGHT - C.ROAD_LEFT, 20);

      // Alternating asphalt lane bands
      const altAsphalt = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.36 : 0.28).css;
      for (const spec of Logic.LANE_SPECS) {
        if (spec.index % 2 === 1) {
          ctx.fillStyle = altAsphalt;
          ctx.fillRect(C.ROAD_LEFT, spec.centerY - C.LANE_HEIGHT * 0.5, C.ROAD_RIGHT - C.ROAD_LEFT, C.LANE_HEIGHT);
        }
      }

      // North Finish Curb (y = 24..72) — ROOT SHELL TARGET
      ctx.fillStyle = theme.mix(theme.bg, theme.ok, theme.isLight ? 0.13 : 0.11).css;
      ctx.fillRect(C.ROAD_LEFT, C.GOAL_TOP, C.ROAD_RIGHT - C.ROAD_LEFT, C.GOAL_BOTTOM - C.GOAL_TOP);

      ctx.font = `800 11px ${HA.FONT_STACK}`;
      ctx.globalAlpha = 0.85;
      let chk = 0;
      for (let x = 28; x <= 930; x += 8) {
        ctx.fillStyle = chk % 2 === 0 ? theme.ok.css : theme.isLight ? theme.border.css : theme.ink.css;
        ctx.fillText(chk % 2 === 0 ? "▀" : "▄", x, 30);
        chk += 1;
      }
      ctx.globalAlpha = 0.78;
      ctx.font = `700 11px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ok.css;
      ctx.fillText("[ /ROOT · +1 ]", 180, 52);
      ctx.fillText("▲  [ ROOT SHELL · +1 ]  ▲", C.CENTER_X, 52);
      ctx.fillText("[ /ROOT · +1 ]", 780, 52);
      ctx.globalAlpha = 1;

      ctx.strokeStyle = theme.ok.css;
      ctx.lineWidth = 1.6;
      ctx.beginPath();
      ctx.moveTo(C.ROAD_LEFT, 69);
      ctx.lineTo(C.ROAD_RIGHT, 69);
      ctx.stroke();
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(C.ROAD_LEFT, C.GOAL_BOTTOM);
      ctx.lineTo(C.ROAD_RIGHT, C.GOAL_BOTTOM);
      ctx.stroke();

      // South Start Curb (y = 508..556) — USERLAND LAUNCH PAD
      ctx.fillStyle = theme.mix(theme.bg, theme.surface, 0.52).css;
      ctx.fillRect(C.ROAD_LEFT, C.START_TOP, C.ROAD_RIGHT - C.ROAD_LEFT, C.START_BOTTOM - C.START_TOP);
      ctx.fillStyle = theme.gridDot.css;
      for (let y = 518; y <= 550; y += 16) {
        for (let x = 36; x <= 924; x += 20) {
          ctx.fillRect(x, y, 2, 2);
        }
      }
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(C.ROAD_LEFT, C.START_TOP);
      ctx.lineTo(C.ROAD_RIGHT, C.START_TOP);
      ctx.stroke();
      ctx.strokeStyle = theme.accent.css;
      ctx.lineWidth = 1.6;
      ctx.beginPath();
      ctx.moveTo(C.ROAD_LEFT, C.START_TOP + 3);
      ctx.lineTo(C.ROAD_RIGHT, C.START_TOP + 3);
      ctx.stroke();

      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accent.css;
      ctx.globalAlpha = 0.8;
      ctx.fillText("[ /BIN/SH · LAUNCH ]", C.CENTER_X, 548);
      ctx.fillStyle = theme.muted.css;
      ctx.globalAlpha = 0.64;
      ctx.fillText("[ 10-LANE KERNEL BUS ]", 180, 534);
      ctx.fillText("[ SPACE: nice -20 DASH ]", 780, 534);
      ctx.globalAlpha = 1;

      // Dashed Lane Dividers
      ctx.font = `700 12px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.border.css;
      ctx.globalAlpha = theme.isLight ? 0.56 : 0.5;
      for (const divY of [112, 152, 192, 232, 348, 388, 428, 468]) {
        for (let x = 40; x <= 920; x += 24) {
          ctx.fillText("╌", x, divY);
        }
      }

      // Embedded Directional Chevrons & Entry Shoulder Pips (strict ARM64 glyph whitelist)
      for (const spec of Logic.LANE_SPECS) {
        const isWest = spec.dir < 0;
        const xs = spec.index % 2 === 0 ? [104, 292, 480, 668, 856] : [198, 386, 574, 762];
        ctx.font = `700 11px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.muted.css;
        ctx.globalAlpha = theme.isLight ? 0.28 : 0.22;
        for (const cx of xs) {
          ctx.fillText(isWest ? "< <" : "> >", cx, spec.centerY + 0.5);
        }
        ctx.font = `700 10px ${HA.FONT_STACK}`;
        if (isWest) {
          ctx.fillStyle = theme.warn.css;
          ctx.globalAlpha = 0.6;
          ctx.fillText("◄", 928, spec.centerY + 0.5);
          ctx.fillStyle = theme.muted.css;
          ctx.globalAlpha = 0.34;
          ctx.fillText("<", 32, spec.centerY + 0.5);
        } else {
          ctx.fillStyle = theme.accentAlt.css;
          ctx.globalAlpha = 0.6;
          ctx.fillText("►", 32, spec.centerY + 0.5);
          ctx.fillStyle = theme.muted.css;
          ctx.globalAlpha = 0.34;
          ctx.fillText(">", 928, spec.centerY + 0.5);
        }
      }
      ctx.globalAlpha = 1;

      // Side Hex Bus Gutters (x = 12 & x = 948)
      ctx.font = `700 8px ${HA.FONT_STACK}`;
      for (const spec of Logic.LANE_SPECS) {
        ctx.fillStyle = spec.dir < 0 ? theme.warn.css : theme.accentAlt.css;
        ctx.globalAlpha = theme.isLight ? 0.62 : 0.48;
        ctx.save();
        ctx.translate(12, spec.centerY);
        ctx.rotate(-Math.PI * 0.5);
        ctx.fillText(spec.hex, 0, 0);
        ctx.restore();

        ctx.save();
        ctx.translate(948, spec.centerY);
        ctx.rotate(Math.PI * 0.5);
        ctx.fillText(spec.hex, 0, 0);
        ctx.restore();
      }
      ctx.globalAlpha = 1;

      // Center Median Safe Divider (y = 272..308, exact midpoint y = 290)
      ctx.fillStyle = theme.mix(theme.bg, theme.warn, theme.isLight ? 0.09 : 0.07).css;
      ctx.fillRect(C.ROAD_LEFT, C.MEDIAN_TOP, C.ROAD_RIGHT - C.ROAD_LEFT, C.MEDIAN_BOTTOM - C.MEDIAN_TOP);
      ctx.strokeStyle = theme.warn.css;
      ctx.lineWidth = 1.6;
      ctx.globalAlpha = 0.78;
      ctx.beginPath();
      ctx.moveTo(C.ROAD_LEFT, 275);
      ctx.lineTo(C.ROAD_RIGHT, 275);
      ctx.moveTo(C.ROAD_LEFT, 305);
      ctx.lineTo(C.ROAD_RIGHT, 305);
      ctx.stroke();
      ctx.lineWidth = 1;
      ctx.globalAlpha = 0.42;
      ctx.beginPath();
      ctx.moveTo(C.ROAD_LEFT, 279);
      ctx.lineTo(C.ROAD_RIGHT, 279);
      ctx.moveTo(C.ROAD_LEFT, 301);
      ctx.lineTo(C.ROAD_RIGHT, 301);
      ctx.stroke();

      ctx.font = `700 11px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.warn.css;
      ctx.globalAlpha = 0.82;
      for (const mx of [120, 240, 360, 480, 600, 720, 840]) {
        ctx.fillText(mx === C.CENTER_X ? "══ [ DMZ ] ══" : "══ ◆ ══", mx, C.CENTER_Y + 0.5);
      }
      ctx.globalAlpha = 1;

      // Outer Cyberdeck Bezel & Corner Rivets
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      drawRoundedRect(ctx, 4, 4, C.WIDTH - 8, C.HEIGHT - 8, 6);
      ctx.stroke();
      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("◆", 14, 14);
      ctx.fillText("◆", C.WIDTH - 14, 14);
      ctx.fillText("◆", 14, C.HEIGHT - 14);
      ctx.fillText("◆", C.WIDTH - 14, C.HEIGHT - 14);
    });

    // 2. Cyber-Courier Runner Sprites (idle, walk:a, walk:b, hit, goal + dash + ghost)
    const bakeRunner = (key, spec, sizeW = 32, sizeH = 30) => {
      bakeCanvasTexture(scene, key, sizeW, sizeH, (ctx) => {
        const padX = (sizeW - 24) * 0.5;
        const padY = (sizeH - 24) * 0.5;
        if (!theme.isLight && spec.glow) {
          ctx.fillStyle = spec.glow.css;
          ctx.globalAlpha = spec.glowAlpha || 0.22;
          drawRoundedRect(ctx, padX - 2, padY - 2, 28, 28, 9);
          ctx.fill();
          ctx.globalAlpha = 1;
        }
        ctx.fillStyle = spec.fill.css;
        drawRoundedRect(ctx, padX, padY, 24, 24, 6);
        ctx.fill();
        ctx.strokeStyle = spec.stroke.css;
        ctx.lineWidth = theme.isLight ? 2.0 : 1.7;
        if (spec.dashed) ctx.setLineDash([4, 2]);
        drawRoundedRect(ctx, padX, padY, 24, 24, 6);
        ctx.stroke();
        ctx.setLineDash([]);

        const ox = sizeW * 0.5 - 16;
        const oy = sizeH * 0.5 - 15;
        for (const g of spec.glyphs) {
          ctx.font = `800 ${g.px}px ${HA.FONT_STACK}`;
          ctx.fillStyle = g.col.css;
          ctx.fillText(g.ch, g.x + ox, g.y + oy);
        }
      });
    };

    const baseFill = theme.isLight ? theme.surface : theme.bg;
    bakeRunner("runner:idle", {
      fill: baseFill,
      stroke: theme.ok,
      glow: theme.ok,
      glyphs: [
        { ch: "▲", x: 16, y: 8, px: 10, col: theme.warn },
        { ch: "◄", x: 8.5, y: 15.5, px: 10, col: theme.ok },
        { ch: "◆", x: 16, y: 15.5, px: 11, col: theme.ink },
        { ch: "►", x: 23.5, y: 15.5, px: 10, col: theme.ok },
        { ch: "/ \\", x: 16, y: 23, px: 9, col: theme.ok },
      ],
    });
    bakeRunner("runner:walk:a", {
      fill: baseFill,
      stroke: theme.ok,
      glow: theme.ok,
      glyphs: [
        { ch: "▲", x: 16, y: 7, px: 10, col: theme.warn },
        { ch: "◀", x: 8.5, y: 14.5, px: 10, col: theme.ok },
        { ch: "◉", x: 16, y: 14.5, px: 11, col: theme.ink },
        { ch: "▶", x: 23.5, y: 14.5, px: 10, col: theme.ok },
        { ch: "/|", x: 16, y: 23, px: 9, col: theme.ink },
      ],
    });
    bakeRunner("runner:walk:b", {
      fill: baseFill,
      stroke: theme.ok,
      glow: theme.ok,
      glyphs: [
        { ch: "▲", x: 16, y: 8, px: 10, col: theme.warn },
        { ch: "◄", x: 8.5, y: 15.5, px: 10, col: theme.ok },
        { ch: "◆", x: 16, y: 15.5, px: 11, col: theme.ink },
        { ch: "►", x: 23.5, y: 15.5, px: 10, col: theme.ok },
        { ch: "|\\", x: 16, y: 23, px: 9, col: theme.ink },
      ],
    });
    bakeRunner(
      "runner:dash",
      {
        fill: theme.fill(theme.accentAlt),
        stroke: theme.accentAlt,
        glow: theme.accentAlt,
        glowAlpha: 0.34,
        glyphs: [
          { ch: "▲▲", x: 16, y: 7.5, px: 9, col: theme.ink },
          { ch: "◄◉►", x: 16, y: 15.5, px: 10, col: theme.accentAlt },
          { ch: "▒░▒", x: 16, y: 23.5, px: 9, col: theme.ink },
        ],
      },
      36,
      36
    );
    bakeRunner("runner:ghost", {
      fill: theme.mix(theme.bg, theme.accentAlt, 0.24),
      stroke: theme.accentAlt,
      glow: null,
      dashed: true,
      glyphs: [
        { ch: "▲", x: 16, y: 8, px: 9, col: theme.accentAlt },
        { ch: "◇", x: 16, y: 16, px: 11, col: theme.accentAlt },
      ],
    });
    bakeRunner("runner:hit", {
      fill: theme.fill(theme.danger),
      stroke: theme.danger,
      glow: theme.danger,
      dashed: true,
      glyphs: [
        { ch: "*!*", x: 16, y: 8, px: 9, col: theme.warn },
        { ch: "\\×/", x: 16, y: 16, px: 12, col: theme.ink },
        { ch: "▀ ▀", x: 16, y: 23.5, px: 8, col: theme.warn },
      ],
    });
    bakeRunner("runner:goal", {
      fill: theme.ok,
      stroke: theme.ink,
      glow: theme.ok,
      glyphs: [
        { ch: "+▲+", x: 16, y: 7.5, px: 9, col: theme.bg },
        { ch: "◄◉►", x: 16, y: 15.5, px: 10, col: theme.bg },
        { ch: "\\ /", x: 16, y: 23, px: 9, col: theme.bg },
      ],
    });

    // 3. Tactical Kernel Pickup Chips: [KEY] (amber/gold) & [SLP] (cyan freeze)
    const bakePickup = (key, label, role) => {
      bakeCanvasTexture(scene, key, 56, 28, (ctx) => {
        if (!theme.isLight) {
          ctx.fillStyle = role.css;
          ctx.globalAlpha = 0.22;
          drawRoundedRect(ctx, 1, 1, 54, 26, 7);
          ctx.fill();
          ctx.globalAlpha = 1;
        }
        ctx.fillStyle = theme.fill(role).css;
        drawRoundedRect(ctx, 4, 3, 48, 22, 5);
        ctx.fill();
        ctx.strokeStyle = role.css;
        ctx.lineWidth = theme.isLight ? 2.0 : 1.7;
        drawRoundedRect(ctx, 4, 3, 48, 22, 5);
        ctx.stroke();

        ctx.font = `800 11px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.ink.css;
        ctx.fillText(label, 28, 14.5);
      });
    };
    bakePickup("pickup:key", "[KEY]", theme.warn);
    bakePickup("pickup:slp", "[SLP]", theme.accentAlt);

    // 4. Eight Hitbox-Safe Directional Kernel Bus Vehicles ([DMA], [SSH], [TCP], [ISO])
    const roleMap = {
      racer: theme.danger,
      coupe: theme.accentAlt,
      sedan: theme.accent,
      semi: theme.warn,
    };

    const bakeVehicle = (kind, dir) => {
      const spec = Logic.VEHICLE_SPECS[kind];
      const role = roleMap[kind];
      const fill = theme.fill(role);
      const isEast = dir > 0;
      const texW = spec.w + REAR_PAD + BEAM_W;
      const texH = spec.h + 4;
      const key = `veh:${kind}:${isEast ? "east" : "west"}`;
      const cx0 = isEast ? REAR_PAD : BEAM_W;
      const cy = texH * 0.5;
      const topY = 2;

      bakeCanvasTexture(scene, key, texW, texH, (ctx) => {
        // Directional headlight cone ahead of nose (zero hardcoded rgba!)
        const noseX = isEast ? cx0 + spec.w : cx0;
        const tipX = isEast ? noseX + BEAM_W : noseX - BEAM_W;
        const beamCol = theme.mix(theme.warn, theme.ink, 0.35);
        const grad = ctx.createLinearGradient(noseX, cy, tipX, cy);
        grad.addColorStop(0, beamCol.css);
        grad.addColorStop(1, transparentCss(beamCol));

        ctx.save();
        ctx.globalAlpha = theme.isLight ? 0.22 : 0.26;
        ctx.fillStyle = grad;
        ctx.beginPath();
        ctx.moveTo(noseX, cy - 7);
        ctx.lineTo(tipX, cy - 13);
        ctx.lineTo(tipX, cy + 13);
        ctx.lineTo(noseX, cy + 7);
        ctx.closePath();
        ctx.fill();
        if (theme.isLight) {
          ctx.strokeStyle = theme.warn.css;
          ctx.globalAlpha = 0.35;
          ctx.lineWidth = 1;
          ctx.setLineDash([3, 3]);
          ctx.beginPath();
          ctx.moveTo(noseX, cy - 7);
          ctx.lineTo(tipX, cy - 12);
          ctx.moveTo(noseX, cy + 7);
          ctx.lineTo(tipX, cy + 12);
          ctx.stroke();
          ctx.setLineDash([]);
        }
        ctx.restore();

        // ASCII headlight shimmer glyphs (▒ near, ░ far)
        ctx.font = `700 10px ${HA.FONT_STACK}`;
        for (const dy of [-6, 6]) {
          ctx.fillStyle = theme.ink.css;
          ctx.globalAlpha = theme.isLight ? 0.45 : 0.65;
          ctx.fillText("▒", noseX + dir * 7, cy + dy);
          ctx.fillStyle = theme.warn.css;
          ctx.globalAlpha = theme.isLight ? 0.38 : 0.45;
          ctx.fillText("░", noseX + dir * 17, cy + dy);
        }
        ctx.globalAlpha = 1;

        // Rear ruby taillight halo into REAR_PAD
        const rearX = isEast ? cx0 : cx0 + spec.w;
        if (!theme.isLight) {
          ctx.fillStyle = theme.danger.css;
          ctx.globalAlpha = 0.34;
          ctx.fillRect(isEast ? rearX - 4 : rearX, cy - 9, 4, 18);
          ctx.globalAlpha = 1;
        }

        // Wheel treads along top & bottom edges
        ctx.fillStyle = theme.isLight ? theme.border.css : theme.ink.css;
        ctx.globalAlpha = 0.65;
        const axles =
          kind === "semi"
            ? [cx0 + 18, cx0 + 46, cx0 + spec.w - 22]
            : [cx0 + 14, cx0 + spec.w - 14];
        for (const ax of axles) {
          ctx.fillRect(ax - 4, topY - 1.5, 8, 2.5);
          ctx.fillRect(ax - 4, topY + spec.h - 1, 8, 2.5);
        }
        ctx.globalAlpha = 1;

        // Hull geometry & Hacker Bus Stencil per vehicle class
        ctx.fillStyle = fill.css;
        ctx.strokeStyle = role.css;
        ctx.lineWidth = theme.isLight ? 1.8 : 1.6;

        if (kind === "racer") {
          ctx.beginPath();
          if (isEast) {
            ctx.moveTo(cx0, topY);
            ctx.lineTo(cx0 + spec.w - 10, topY);
            ctx.lineTo(cx0 + spec.w, cy);
            ctx.lineTo(cx0 + spec.w - 10, topY + spec.h);
            ctx.lineTo(cx0, topY + spec.h);
          } else {
            ctx.moveTo(cx0 + spec.w, topY);
            ctx.lineTo(cx0 + 10, topY);
            ctx.lineTo(cx0, cy);
            ctx.lineTo(cx0 + 10, topY + spec.h);
            ctx.lineTo(cx0 + spec.w, topY + spec.h);
          }
          ctx.closePath();
          ctx.fill();
          ctx.stroke();
          ctx.font = `800 10px ${HA.FONT_STACK}`;
          ctx.fillStyle = role.css;
          ctx.fillText(isEast ? "[DMA]▶" : "◀[DMA]", cx0 + spec.w * 0.5, cy + 0.5);
          ctx.strokeStyle = theme.ink.css;
          ctx.lineWidth = 1.1;
          ctx.beginPath();
          ctx.moveTo(rearX + dir * 4, topY + 4);
          ctx.lineTo(rearX + dir * 4, topY + spec.h - 4);
          ctx.stroke();
        } else if (kind === "coupe") {
          drawRoundedRect(ctx, cx0, topY, spec.w, spec.h, 5);
          ctx.fill();
          ctx.stroke();
          ctx.font = `800 10px ${HA.FONT_STACK}`;
          ctx.fillStyle = role.css;
          ctx.fillText(isEast ? "▌[SSH]▶" : "◀[SSH]▐", cx0 + spec.w * 0.5, cy + 0.5);
        } else if (kind === "sedan") {
          drawRoundedRect(ctx, cx0, topY, spec.w, spec.h, 2);
          ctx.fill();
          ctx.stroke();
          ctx.font = `800 10px ${HA.FONT_STACK}`;
          ctx.fillStyle = role.css;
          ctx.fillText(isEast ? "═[TCP]══▶" : "◀══[TCP]═", cx0 + spec.w * 0.5, cy + 0.5);
        } else if (kind === "semi") {
          const trailerW = 102;
          const gap = 4;
          const cabW = 42;
          const trX = isEast ? cx0 : cx0 + cabW + gap;
          const cabX = isEast ? cx0 + trailerW + gap : cx0;

          drawRoundedRect(ctx, trX, topY, trailerW, spec.h, 1);
          ctx.fill();
          ctx.stroke();
          ctx.save();
          ctx.strokeStyle = role.css;
          ctx.globalAlpha = 0.58;
          ctx.lineWidth = 0.9;
          drawRoundedRect(ctx, trX + 3, topY + 3, trailerW - 6, spec.h - 6, 0);
          ctx.stroke();
          ctx.restore();
          ctx.font = `800 10px ${HA.FONT_STACK}`;
          ctx.fillStyle = role.css;
          ctx.fillText("▓ [ISO-BUS] ▓", trX + trailerW * 0.5, cy + 0.5);

          ctx.strokeStyle = role.css;
          ctx.lineWidth = 3;
          ctx.beginPath();
          ctx.moveTo(isEast ? trX + trailerW : cabX + cabW, cy);
          ctx.lineTo(isEast ? cabX : trX, cy);
          ctx.stroke();

          ctx.lineWidth = theme.isLight ? 1.8 : 1.6;
          drawRoundedRect(ctx, cabX, topY + 1, cabW, spec.h - 2, 3);
          ctx.fill();
          ctx.stroke();
          stampGlyphRow(ctx, isEast ? "▒█▶" : "◀█▒", cabX + 6, cy + 0.5, 10, 12, theme.ink.css, 800);
        }

        // Front headlamp pips & rear twin ruby taillight pips
        ctx.font = `800 9px ${HA.FONT_STACK}`;
        for (const dy of [-6, 6]) {
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("▪", noseX - dir * 3, cy + dy);
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("▪", rearX + dir * 2.5, cy + dy);
        }
      });
    };

    for (const kind of Object.keys(Logic.VEHICLE_SPECS)) {
      bakeVehicle(kind, 1);
      bakeVehicle(kind, -1);
    }

    // 5. FX Textures (Zero raw hex colors!)
    bakeCanvasTexture(scene, "fx:goal_flash", C.ROAD_RIGHT - C.ROAD_LEFT, 48, (ctx, w, h) => {
      ctx.fillStyle = theme.ok.css;
      ctx.globalAlpha = 0.32;
      ctx.fillRect(0, 0, w, h);
      ctx.globalAlpha = 0.85;
      ctx.font = `800 13px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      for (let x = 20; x < w; x += 28) {
        ctx.fillText("▀▄", x, h * 0.5);
      }
      ctx.globalAlpha = 1;
    });

    bakeCanvasTexture(scene, "fx:slp_tint", C.ROAD_RIGHT - C.ROAD_LEFT, C.START_TOP - C.GOAL_BOTTOM, (ctx, w, h) => {
      ctx.fillStyle = theme.accentAlt.css;
      ctx.globalAlpha = theme.isLight ? 0.1 : 0.13;
      ctx.fillRect(0, 0, w, h);
      ctx.strokeStyle = theme.accentAlt.css;
      ctx.globalAlpha = 0.45;
      ctx.lineWidth = 2;
      ctx.setLineDash([8, 6]);
      ctx.strokeRect(2, 2, w - 4, h - 4);
      ctx.setLineDash([]);
      ctx.globalAlpha = 1;
    });

    bakeCanvasTexture(scene, "fx:skid", 48, 14, (ctx) => {
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.muted.css;
      ctx.fillText("═══╌╌", 24, 4);
      ctx.fillText("═══╌╌", 24, 11);
    });

    bakeCanvasTexture(scene, "fx:ring_ping", 40, 38, (ctx) => {
      ctx.strokeStyle = theme.ink.css;
      ctx.lineWidth = 1.6;
      ctx.setLineDash([4, 3]);
      drawRoundedRect(ctx, 3, 3, 34, 32, 8);
      ctx.stroke();
      ctx.setLineDash([]);
    });

    bakeCanvasTexture(scene, "fx:median_pulse", C.ROAD_RIGHT - C.ROAD_LEFT, 26, (ctx, w, h) => {
      ctx.fillStyle = theme.warn.css;
      ctx.globalAlpha = 0.28;
      ctx.fillRect(0, 0, w, h);
      ctx.globalAlpha = 1;
    });

    bakeCanvasTexture(scene, "fx:urgent_frame", C.WIDTH - 12, C.HEIGHT - 12, (ctx, w, h) => {
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 2;
      ctx.globalAlpha = 0.55;
      drawRoundedRect(ctx, 2, 2, w - 4, h - 4, 6);
      ctx.stroke();
      ctx.globalAlpha = 1;
      ctx.font = `800 18px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.danger.css;
      ctx.fillText("┏", 12, 14);
      ctx.fillText("┓", w - 12, 14);
      ctx.fillText("┗", 12, h - 12);
      ctx.fillText("┛", w - 12, h - 12);
    });

    for (const [digit, rows] of Object.entries(DIGIT_GRIDS)) {
      bakeCanvasTexture(scene, `digit:${digit}`, 64, 90, (ctx) => {
        for (let r = 0; r < rows.length; r += 1) {
          stampGlyphRow(ctx, rows[r], 2, 2.5 + r * 17 + 8.5, 12, 18, theme.ink.css, 800, null, 0);
        }
      });
    }

    bakeSparkBank(scene);
  }

  class FreewayScene extends Phaser.Scene {
    constructor() {
      super("FreewayScene");
      const prefs = loadPrefs();
      const unlocked = loadUnlockedSector();
      this.state = Logic.createInitialState({
        mode: prefs.mode,
        duration: prefs.duration,
        traffic: prefs.traffic,
        unlockedSector: unlocked,
        startSector: prefs.startSector,
        best: HA.storage.getBest(bestKey(prefs)),
        seed: (Date.now() ^ 0x465257) >>> 0,
      });

      this.titleRow = 0; // 0=MODE, 1=TIMER|START SECTOR, 2=TRAFFIC
      this.lastOverlayKey = "";
      this.dmesgLine = "READY :: 10-LANE KERNEL BUS ONLINE";
      this.vehicleSprites = new Map();
      this.pickupSprites = new Map();
      this.skidPool = [];
      this.crumbPool = [];
      this.ghostPool = [];
      this.popupPool = [];
      this.hitStopMs = 0;
      this.hitPoseMs = 0;
      this.goalPoseMs = 0;
      this.ghostSpawnMs = 0;
      this.pointerHoldX = null;
      this.pointerHoldY = null;
      this.newRunRequested = false;
    }

    create() {
      activeScene = this;
      bakeAllTextures(this);

      // Phaser 3.90 WebGL bloom + vignette atmosphere + subtle CRT scanlines
      HA.fx.applyCameraAtmosphere(this, theme, { bloomStrength: 1.06, bloomBlur: 0.85, vignetteStrength: 0.16 });

      // Static highway backdrop
      this.add.image(C.CENTER_X, C.CENTER_Y, "bg:highway").setDisplaySize(C.WIDTH, C.HEIGHT).setDepth(0);

      // [SLP] SIGSTOP road wash overlay
      this.slpTint = this.add
        .image(C.CENTER_X, (C.GOAL_BOTTOM + C.START_TOP) * 0.5, "fx:slp_tint")
        .setDisplaySize(C.ROAD_RIGHT - C.ROAD_LEFT, C.START_TOP - C.GOAL_BOTTOM)
        .setAlpha(0)
        .setDepth(1);

      // Translucent final-10s median countdown digits
      this.cdTens = this.add.image(C.CENTER_X - 36, C.CENTER_Y, "digit:1").setDisplaySize(64, 90).setTint(theme.danger.int).setAlpha(0).setDepth(1);
      this.cdOnes = this.add.image(C.CENTER_X + 36, C.CENTER_Y, "digit:0").setDisplaySize(64, 90).setTint(theme.danger.int).setAlpha(0).setDepth(1);
      this.cdSingle = this.add.image(C.CENTER_X, C.CENTER_Y, "digit:9").setDisplaySize(64, 90).setTint(theme.danger.int).setAlpha(0).setDepth(1);

      // Pooled tire skid marks, sprint crumbs, and phase-dash ghost trail
      for (let i = 0; i < 4; i += 1) {
        this.skidPool.push(this.add.image(-200, -200, "fx:skid").setDisplaySize(48, 14).setAlpha(0).setDepth(2));
      }
      for (let i = 0; i < 4; i += 1) {
        this.crumbPool.push(this.add.image(-200, -200, "fx:dot").setDisplaySize(12, 12).setTint(theme.ok.int).setAlpha(0).setDepth(2));
      }
      for (let i = 0; i < 5; i += 1) {
        this.ghostPool.push(this.add.image(-200, -200, "runner:ghost").setDisplaySize(32, 30).setAlpha(0).setDepth(6));
      }
      this.skidCursor = 0;
      this.crumbCursor = 0;
      this.ghostCursor = 0;

      // Median traffic surge flash & goal celebration flash
      this.medianPulse = this.add.image(C.CENTER_X, C.CENTER_Y, "fx:median_pulse").setDisplaySize(C.ROAD_RIGHT - C.ROAD_LEFT, 26).setAlpha(0).setDepth(2);
      this.goalFlash = this.add.image(C.CENTER_X, 48, "fx:goal_flash").setDisplaySize(C.ROAD_RIGHT - C.ROAD_LEFT, 48).setAlpha(0).setDepth(8);

      // Active lane pip in side hex gutters
      this.lanePipLeft = this.add.text(20, -40, "►", {
        fontFamily: HA.FONT_STACK,
        fontSize: "9px",
        fontStyle: "bold",
        color: theme.ok.css,
      }).setOrigin(0.5).setDepth(9);
      this.lanePipRight = this.add.text(940, -40, "◄", {
        fontFamily: HA.FONT_STACK,
        fontSize: "9px",
        fontStyle: "bold",
        color: theme.ok.css,
      }).setOrigin(0.5).setDepth(9);

      // Near-miss ping ring & Player runner sprite
      this.ringPing = this.add.image(-200, -200, "fx:ring_ping").setDisplaySize(40, 38).setTint(theme.accentAlt.int).setAlpha(0).setDepth(7);
      this.runnerSprite = this.add.image(this.state.player.x, this.state.player.y, "runner:idle").setDisplaySize(32, 30).setDepth(7);
      HA.fx.applySpriteGlow(this, this.runnerSprite, theme.ok.int, theme, 1.7, 7);

      // Top & Bottom Hacker Cyberdeck Bezel Telemetry Strips
      this.topLeftText = this.add
        .text(32, 14, "PID 1337 · ROOT_RUNNER", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.ok.css,
        })
        .setOrigin(0, 0.5)
        .setDepth(13);

      this.dmesgText = this.add
        .text(928, 14, `> DMESG_LOG: ${this.dmesgLine}`, {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.accentAlt.css,
        })
        .setOrigin(1, 0.5)
        .setDepth(13);

      this.dashBarText = this.add
        .text(32, 566, "DASH [██████] READY", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.accentAlt.css,
        })
        .setOrigin(0, 0.5)
        .setDepth(13);

      this.buffChipText = this.add
        .text(C.CENTER_X, 566, "[KEY ×1]  [SLP IDLE]", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.muted.css,
        })
        .setOrigin(0.5, 0.5)
        .setDepth(13);

      this.busStatText = this.add
        .text(928, 566, "BUS 1.00×", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.warn.css,
        })
        .setOrigin(1, 0.5)
        .setDepth(13);

      // Final 10-second urgent danger corner bracket overlay
      this.urgentFrame = this.add.image(C.CENTER_X, C.CENTER_Y, "fx:urgent_frame").setDisplaySize(C.WIDTH - 12, C.HEIGHT - 12).setAlpha(0).setDepth(11);

      // Floating ASCII callout pool (10 Text objects)
      for (let i = 0; i < 10; i += 1) {
        const txt = this.add
          .text(-200, -200, "", {
            fontFamily: HA.FONT_STACK,
            fontSize: "14px",
            fontStyle: "bold",
            color: theme.ink.css,
          })
          .setOrigin(0.5)
          .setDepth(12)
          .setVisible(false);
        this.popupPool.push({ txt, active: false, life: 0, maxLife: 700, vy: -44 });
      }

      // Zero-gravity Additive ASCII Spark Emitter
      this.sparkEmitter = this.add
        .particles(0, 0, "fx:star", {
          speed: { min: 90, max: 260 },
          angle: { min: 0, max: 360 },
          gravityY: 0,
          lifespan: { min: 220, max: 460 },
          alpha: { start: 1, end: 0 },
          scale: { start: 0.68, end: 0.24 },
          emitting: false,
        })
        .setDepth(10);
      HA.fx.applySparkBlend(this.sparkEmitter, theme);

      // Subtle CRT scanlines on top
      HA.fx.createScanlineOverlay(this, C.WIDTH, C.HEIGHT, theme, 40);

      // Optional touch/mouse 2D hold steering on canvas
      if (this.game && this.game.canvas) {
        const canvasEl = this.game.canvas;
        const mapPt = (clientX, clientY) => {
          const rect = canvasEl.getBoundingClientRect();
          if (rect.width <= 0 || rect.height <= 0) return null;
          return {
            x: Math.max(0, Math.min(C.WIDTH, ((clientX - rect.left) / rect.width) * C.WIDTH)),
            y: Math.max(0, Math.min(C.HEIGHT, ((clientY - rect.top) / rect.height) * C.HEIGHT)),
          };
        };
        canvasEl.addEventListener("pointerdown", (e) => {
          audio.unlock();
          const pt = mapPt(e.clientX, e.clientY);
          if (pt) {
            this.pointerHoldX = pt.x;
            this.pointerHoldY = pt.y;
          }
        });
        canvasEl.addEventListener("pointermove", (e) => {
          if (this.pointerHoldY !== null) {
            const pt = mapPt(e.clientX, e.clientY);
            if (pt) {
              this.pointerHoldX = pt.x;
              this.pointerHoldY = pt.y;
            }
          }
        });
        const release = () => {
          this.pointerHoldX = null;
          this.pointerHoldY = null;
        };
        canvasEl.addEventListener("pointerup", release);
        canvasEl.addEventListener("pointercancel", release);
      }

      // Dedicated `N` key listener for New Run (Sec 01) on round_over in SECTORS mode (never touches Alt)
      window.addEventListener("keydown", (e) => {
        if (e.altKey || e.metaKey || e.ctrlKey) return;
        if (e.code === "KeyN" && this.state.phase === "round_over" && this.state.config.mode === "sectors") {
          e.preventDefault();
          this.newRunRequested = true;
        }
      });

      const autoPause = () => {
        if (this.state.phase === "playing") {
          Logic.pauseGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
        }
      };
      window.addEventListener("blur", autoPause);
      document.addEventListener("visibilitychange", () => {
        if (document.hidden) autoPause();
      });

      this.syncVehicleSprites();
      this.syncPickupSprites(0);
      this.syncOverlay(true);
      this.syncHud();
    }

    setDmesg(msg) {
      this.dmesgLine = msg;
      if (this.dmesgText) {
        this.dmesgText.setText(`> DMESG_LOG: ${msg}`);
      }
    }

    emitSparks(x, y, angleMin, angleMax, colorInt, count, keys) {
      HA.ascii.emitSparks(this.sparkEmitter, {
        x,
        y,
        angleMin,
        angleMax,
        colorInt,
        count,
        keys: keys || ["fx:star", "fx:plus", "fx:cross", "fx:dot", "fx:chunk", "fx:shade"],
        reducedMotion: theme.reducedMotion,
      });
    }

    spawnCallout(x, y, text, colorCss, fontSize = "14px", maxLife = 720, vy = -44) {
      const slot = this.popupPool.find((p) => !p.active) || this.popupPool[0];
      slot.active = true;
      slot.life = 0;
      slot.maxLife = maxLife;
      slot.vy = vy;
      slot.txt
        .setText(text)
        .setColor(colorCss)
        .setFontSize(fontSize)
        .setPosition(x, y)
        .setAlpha(1)
        .setVisible(true);
    }

    syncVehicleSprites() {
      const seen = new Set();
      const slpTintInt = this.state.slpTimer > 0 ? theme.accentAlt.int : null;
      for (const lane of this.state.lanes) {
        for (const v of lane.vehicles) {
          seen.add(v.id);
          let sp = this.vehicleSprites.get(v.id);
          if (!sp) {
            const texKey = `veh:${v.kind}:${v.dir > 0 ? "east" : "west"}`;
            const spec = Logic.VEHICLE_SPECS[v.kind];
            sp = this.add
              .image(v.x, v.y, texKey)
              .setOrigin(vehicleOriginX(v.kind, v.dir), 0.5)
              .setDisplaySize(spec.w + REAR_PAD + BEAM_W, spec.h + 4)
              .setDepth(5);
            this.vehicleSprites.set(v.id, sp);
          } else {
            sp.setPosition(v.x, v.y);
          }
          if (slpTintInt !== null) sp.setTint(slpTintInt);
          else sp.clearTint();
        }
      }
      for (const [id, sp] of this.vehicleSprites.entries()) {
        if (!seen.has(id)) {
          sp.destroy();
          this.vehicleSprites.delete(id);
        }
      }
    }

    syncPickupSprites(time) {
      const seen = new Set();
      for (const pk of this.state.pickups) {
        seen.add(pk.id);
        let sp = this.pickupSprites.get(pk.id);
        if (!sp) {
          const texKey = pk.kind === "key" ? "pickup:key" : "pickup:slp";
          const glowCol = pk.kind === "key" ? theme.warn.int : theme.accentAlt.int;
          sp = this.add.image(pk.x, pk.y, texKey).setDisplaySize(56, 28).setDepth(6);
          HA.fx.applySpriteGlow(this, sp, glowCol, theme, 2.1, 8);
          HA.fx.applySpriteShine(this, sp, theme, 0.65);
          this.pickupSprites.set(pk.id, sp);
        }
        const bob = theme.reducedMotion ? 0 : Math.sin(time * 0.006 + pk.id) * 2.5;
        const blink = pk.ttl < 2.4 && !theme.reducedMotion && Math.floor(time / 90) % 2 === 0 ? 0.35 : 1;
        sp.setPosition(pk.x, pk.y + bob).setAlpha(blink);
      }
      for (const [id, sp] of this.pickupSprites.entries()) {
        if (!seen.has(id)) {
          sp.destroy();
          this.pickupSprites.delete(id);
        }
      }
    }

    startFreshRun(overrideSector = null) {
      savePrefs(this.state.config);
      const savedBest = HA.storage.getBest(bestKey(this.state.config));
      Logic.setConfig(this.state, { best: savedBest });
      Logic.startRound(this.state, overrideSector !== null ? { sector: overrideSector } : {});
      this.hitPoseMs = 0;
      this.goalPoseMs = 0;
      this.urgentFrame.setAlpha(0);
      this.slpTint.setAlpha(0);
      const tag =
        this.state.config.mode === "sectors"
          ? `SECTOR ${String(this.state.sector).padStart(2, "0")} ENGAGED :: CROSS 3×`
          : `TIMED RUN ${this.state.config.duration}s :: DASH TO /ROOT`;
      this.setDmesg(tag);
      this.syncVehicleSprites();
      this.syncPickupSprites(0);
      shell.setKeys(PLAY_KEYS);
      this.syncOverlay(true);
      this.syncHud();
      audio.uiTick();
    }

    continueCurrentSector() {
      Logic.continueSector(this.state);
      this.hitPoseMs = 0;
      this.goalPoseMs = 0;
      this.urgentFrame.setAlpha(0);
      this.slpTint.setAlpha(0);
      this.setDmesg(`CHECKPOINT RESTORED :: RETRY SECTOR ${String(this.state.sector).padStart(2, "0")}`);
      this.syncVehicleSprites();
      this.syncPickupSprites(0);
      shell.setKeys(PLAY_KEYS);
      this.syncOverlay(true);
      this.syncHud();
      audio.uiTick();
    }

    proceedNextSector() {
      Logic.advanceSector(this.state);
      this.hitPoseMs = 0;
      this.goalPoseMs = 0;
      this.urgentFrame.setAlpha(0);
      this.slpTint.setAlpha(0);
      this.setDmesg(`MOUNTED SECTOR ${String(this.state.sector).padStart(2, "0")} :: TRAFFIC ESCALATED`);
      this.syncVehicleSprites();
      this.syncPickupSprites(0);
      shell.setKeys(PLAY_KEYS);
      this.syncOverlay(true);
      this.syncHud();
      audio.uiTick();
    }

    mutateTitleOption(row, delta) {
      const cfg = this.state.config;
      if (row === 0) {
        Logic.setConfig(this.state, { mode: cfg.mode === "timed" ? "sectors" : "timed" });
      } else if (row === 1) {
        if (cfg.mode === "timed") {
          const idx = (Logic.DURATIONS.indexOf(cfg.duration) + delta + Logic.DURATIONS.length) % Logic.DURATIONS.length;
          Logic.setConfig(this.state, { duration: Logic.DURATIONS[idx] });
        } else {
          const maxSec = Math.max(1, this.state.unlockedSector);
          const nextSec = ((cfg.startSector - 1 + delta + maxSec) % maxSec) + 1;
          Logic.setConfig(this.state, { startSector: nextSec });
        }
      } else if (row === 2) {
        Logic.setConfig(this.state, { traffic: cfg.traffic === "normal" ? "rush" : "normal" });
      }
      Logic.setConfig(this.state, { best: HA.storage.getBest(bestKey(this.state.config)) });
      savePrefs(this.state.config);
      audio.uiTick();
      this.syncOverlay(true);
      this.syncHud();
    }

    flashCountdownDigit(sec) {
      for (const d of [this.cdTens, this.cdOnes, this.cdSingle]) {
        this.tweens.killTweensOf(d);
        d.setAlpha(0);
      }
      const peakAlpha = theme.isLight ? 0.28 : 0.34;
      if (sec >= 10) {
        this.cdTens.setTexture("digit:1").setAlpha(peakAlpha);
        this.cdOnes.setTexture("digit:0").setAlpha(peakAlpha);
        this.tweens.add({ targets: [this.cdTens, this.cdOnes], alpha: 0, duration: 650, ease: "Quad.easeOut" });
      } else {
        this.cdSingle.setTexture(`digit:${sec}`).setAlpha(peakAlpha);
        this.tweens.add({ targets: this.cdSingle, alpha: 0, duration: 650, ease: "Quad.easeOut" });
      }
      if (!theme.reducedMotion) {
        this.urgentFrame.setAlpha(0.62);
        this.tweens.killTweensOf(this.urgentFrame);
        this.tweens.add({ targets: this.urgentFrame, alpha: 0.16, duration: 500, ease: "Quad.easeOut" });
      } else {
        this.urgentFrame.setAlpha(0.38);
      }
    }

    handleEvents(events) {
      for (const ev of events) {
        switch (ev.type) {
          case "step": {
            audio.freewayStep(ev.parity);
            const crumb = this.crumbPool[this.crumbCursor % this.crumbPool.length];
            this.crumbCursor += 1;
            crumb.setPosition(ev.x, ev.y + 10).setAlpha(0.55);
            this.tweens.killTweensOf(crumb);
            this.tweens.add({ targets: crumb, alpha: 0, duration: 240, ease: "Quad.easeOut" });
            break;
          }

          case "phase_dash": {
            audio.paddleHit(1.3);
            this.setDmesg("execve: nice -20 :: PHASE DASH ENGAGED");
            this.emitSparks(ev.x, ev.y, 0, 360, theme.accentAlt.int, 10, ["fx:star", "fx:dot", "fx:slash"]);
            HA.fx.spawnRing(this, ev.x, ev.y, theme.accentAlt.int, {
              startR: 8,
              endR: 54,
              duration: 210,
              lineWidth: 2,
              depth: 9,
              theme,
            });
            HA.fx.cameraPunch(this, 1.016, 90, theme);
            this.spawnCallout(ev.x, ev.y - 18, "nice -20!", theme.accentAlt.css, "12px", 480);
            break;
          }

          case "pickup_spawn": {
            const label = ev.kind === "key" ? "[KEY] ROOT SHARD" : "[SLP] SIGSTOP";
            this.setDmesg(`BUS DROP :: ${label} ON ${Logic.LANE_SPECS[ev.laneIndex].hex}`);
            HA.fx.spawnRing(this, ev.x, ev.y, ev.kind === "key" ? theme.warn.int : theme.accentAlt.int, {
              startR: 6,
              endR: 42,
              duration: 260,
              depth: 7,
              theme,
            });
            break;
          }

          case "pickup_collect": {
            audio.powerup();
            if (ev.kind === "key") {
              this.setDmesg(`ROOT KEY ACQUIRED :: SCORE ×${ev.mult} (+${ev.points})`);
              this.emitSparks(ev.x, ev.y, 0, 360, theme.warn.int, 14, ["fx:star", "fx:plus", "fx:dot"]);
              HA.fx.spawnRing(this, ev.x, ev.y, theme.warn.int, { startR: 10, endR: 68, duration: 260, depth: 9, theme });
              HA.fx.cameraFlash(this, theme.warn, 85, theme);
              this.spawnCallout(ev.x, ev.y - 18, `[KEY] ×${ev.mult} +${ev.points}`, theme.warn.css, "14px", 720);
            } else {
              this.setDmesg("kill -SIGSTOP BUS :: TRAFFIC THROTTLED -32%");
              this.emitSparks(ev.x, ev.y, 0, 360, theme.accentAlt.int, 16, ["fx:star", "fx:cross", "fx:dot"]);
              HA.fx.spawnRing(this, ev.x, ev.y, theme.accentAlt.int, {
                startR: 12,
                endR: 120,
                duration: 340,
                depth: 9,
                theme,
              });
              HA.fx.cameraFlash(this, theme.accentAlt, 100, theme);
              this.spawnCallout(ev.x, ev.y - 18, "SIGSTOP 6.0s!", theme.accentAlt.css, "14px", 800);
            }
            HA.storage.setBest(bestKey(this.state.config), this.state.best);
            break;
          }

          case "slp_end": {
            this.setDmesg("kill -SIGCONT BUS :: NORMAL CLOCK RESTORED");
            break;
          }

          case "crossing": {
            audio.freewayCross(ev.streak);
            HA.storage.setBest(bestKey(this.state.config), this.state.best);
            this.goalPoseMs = 175;
            this.goalFlash.setAlpha(theme.reducedMotion ? 0.55 : 0.86);
            this.tweens.killTweensOf(this.goalFlash);
            this.tweens.add({ targets: this.goalFlash, alpha: 0, duration: 360, ease: "Quad.easeOut" });
            this.emitSparks(ev.x, ev.y, 220, 320, theme.ok.int, 16, ["fx:star", "fx:plus", "fx:dot", "fx:chunk"]);
            HA.fx.spawnRing(this, ev.x, ev.y, theme.ok.int, { startR: 10, endR: 78, duration: 280, depth: 9, theme });
            HA.fx.cameraPunch(this, 1.02, 110, theme);
            HA.fx.cameraFlash(this, theme.ok, 85, theme);
            const label = ev.streak >= 2 ? `+${ev.points} · STREAK ×${ev.streak}!` : `+${ev.points} /ROOT`;
            this.spawnCallout(ev.x, ev.y + 18, label, ev.streak >= 2 ? theme.warn.css : theme.ok.css, "15px", 760);
            this.setDmesg(`UID=0 REACHED :: CROSSING #${ev.crossings} (+${ev.points})`);
            break;
          }

          case "sector_clear": {
            audio.stageClear();
            saveUnlockedSector(ev.unlockedSector);
            HA.storage.setBest(bestKey(this.state.config), this.state.best);
            HA.fx.cameraFlash(this, theme.ok, 140, theme);
            HA.fx.cameraPunch(this, 1.03, 160, theme);
            this.setDmesg(`SECTOR ${String(ev.sector).padStart(2, "0")} CLEARED :: BONUS +${ev.bonus}`);
            break;
          }

          case "near_miss": {
            audio.freewayHorn(ev.vehicleKind);
            this.emitSparks(ev.x, ev.y, 0, 360, theme.accentAlt.int, 6, ["fx:slash", "fx:dot", "fx:star"]);
            const tag = ev.phased ? `PHASE +${ev.points}` : `GRAZE -0.6s`;
            this.spawnCallout(ev.x, ev.y - 22, tag, theme.accentAlt.css, "12px", 560);
            this.setDmesg(ev.phased ? `PHASED ${ev.vehicleKind.toUpperCase()} :: DASH -0.6s` : `IRQ GRAZE :: DASH COOLDOWN -0.6s`);
            if (!theme.reducedMotion) {
              this.ringPing.setPosition(ev.x, ev.y).setScale(0.85).setAlpha(0.85);
              this.tweens.killTweensOf(this.ringPing);
              this.tweens.add({ targets: this.ringPing, scale: 1.45, alpha: 0, duration: 220, ease: "Quad.easeOut" });
            }
            HA.storage.setBest(bestKey(this.state.config), this.state.best);
            break;
          }

          case "collision": {
            audio.freewayCrash();
            if (ev.vehicleKind === "semi" || ev.vehicleKind === "racer") {
              audio.freewayHorn(ev.vehicleKind);
            }
            this.hitPoseMs = 260;
            const skid = this.skidPool[this.skidCursor % this.skidPool.length];
            this.skidCursor += 1;
            skid.setPosition(ev.x, ev.y).setAlpha(0.65);
            this.tweens.killTweensOf(skid);
            this.tweens.add({ targets: skid, alpha: 0, duration: 2400, ease: "Linear" });

            const aMin = ev.dir > 0 ? -35 : 145;
            const aMax = ev.dir > 0 ? 35 : 215;
            this.emitSparks(ev.x, ev.y, aMin, aMax, theme.danger.int, 16);
            HA.fx.spawnRing(this, ev.x, ev.y, theme.danger.int, { startR: 10, endR: 72, duration: 240, depth: 9, theme });
            HA.fx.cameraFlash(this, theme.danger, 110, theme);
            HA.fx.cameraShake(this, 130, 0.0052, theme);
            this.spawnCallout(ev.x, ev.y - 16, "SEGFAULT!", theme.danger.css, "14px", 620);
            this.setDmesg(`SIGSEGV ON ${ev.vehicleKind.toUpperCase()} :: PID RESPAWN`);
            if (!theme.reducedMotion) {
              this.hitStopMs = 34;
            }
            break;
          }

          case "traffic_surge": {
            this.medianPulse.setAlpha(0.55);
            this.tweens.killTweensOf(this.medianPulse);
            this.tweens.add({ targets: this.medianPulse, alpha: 0, duration: 420, ease: "Quad.easeOut" });
            HA.fx.cameraPunch(this, 1.018, 120, theme);
            this.setDmesg(ev.level >= 2 ? "ALERT :: IRQ FLOOD — MAX BUS THROUGHPUT" : "NOTICE :: BUS OVERCLOCK — SPEED UP");
            this.spawnCallout(
              C.CENTER_X,
              C.CENTER_Y,
              ev.label,
              ev.level >= 2 ? theme.danger.css : theme.warn.css,
              "15px",
              1250,
              -14
            );
            break;
          }

          case "countdown_tick":
            audio.freewayCountdown(ev.secondsLeft);
            this.flashCountdownDigit(ev.secondsLeft);
            break;

          case "round_over":
            audio.freewayFinish(ev.isNewBest);
            HA.storage.setBest(bestKey(this.state.config), this.state.best);
            this.urgentFrame.setAlpha(0);
            this.setDmesg(
              ev.reason === "out_of_lives"
                ? `KERNEL PANIC :: SECTOR ${String(this.state.sector).padStart(2, "0")} HALTED`
                : `SHIFT COMPLETE :: ${ev.crossings} CROSSINGS`
            );
            break;

          default:
            break;
        }
      }
    }

    syncHud() {
      const s = this.state;
      const isSectors = s.config.mode === "sectors";
      const urgent = isSectors ? s.lives <= 1 && s.phase === "playing" : s.phase === "playing" && s.timeRemaining <= 10;

      const crossVal = isSectors
        ? `${s.sectorCrossings}/${C.SECTOR_CROSSINGS}`
        : String(s.crossings).padStart(2, "0");

      const livesDisplay = isSectors
        ? `${"◆".repeat(s.lives)}${"◇".repeat(Math.max(0, C.SECTOR_LIVES - s.lives))}`
        : Logic.formatClock(s.timeRemaining);

      shell.setHud({
        stage: Logic.modeBadge(s.config, s.sector),
        values: {
          cross: crossVal,
          score: String(s.score).padStart(5, "0"),
          best: isSectors ? String(s.best).padStart(5, "0") : String(s.best).padStart(2, "0"),
        },
        tones: {
          cross: "ok",
          score: s.keyMult > 1 ? "warn" : "",
          best: s.isNewBest ? "ok" : "accent",
        },
        livesText: livesDisplay,
        livesLow: urgent,
        muted: audio.isMuted(),
        phase: s.phase,
      });

      // Live bottom cyberdeck telemetry strip
      if (this.dashBarText) {
        const p = s.player;
        const pct = Math.max(0, Math.min(1, 1 - p.dashCooldown / C.DASH_COOLDOWN_SEC));
        const filled = Math.round(pct * 6);
        const gauge = `${"█".repeat(filled)}${"░".repeat(6 - filled)}`;
        const dashLabel =
          p.dashTimer > 0
            ? `DASH [${gauge}] PHASE!`
            : p.dashCooldown <= 0
              ? `DASH [${gauge}] READY`
              : `DASH [${gauge}] ${p.dashCooldown.toFixed(1)}s`;
        this.dashBarText
          .setText(dashLabel)
          .setColor(p.dashTimer > 0 ? theme.ok.css : p.dashCooldown <= 0 ? theme.accentAlt.css : theme.muted.css);
      }

      if (this.buffChipText) {
        const keyTxt = s.keyMult > 1 ? `[KEY ×${s.keyMult} ${s.keyMultTimer.toFixed(0)}s]` : "[KEY ×1]";
        const slpTxt = s.slpTimer > 0 ? `[SLP ${s.slpTimer.toFixed(1)}s]` : "[SLP IDLE]";
        this.buffChipText
          .setText(`${keyTxt}  ${slpTxt}`)
          .setColor(s.slpTimer > 0 ? theme.accentAlt.css : s.keyMult > 1 ? theme.warn.css : theme.muted.css);
      }

      if (this.busStatText) {
        const mult = (1 + 0.45 * s.escalation) * (s.slpTimer > 0 ? C.SLP_SPEED_MULT : 1);
        const prefix = isSectors ? `SEC ${String(s.sector).padStart(2, "0")} · ` : "";
        this.busStatText
          .setText(`${prefix}BUS ${mult.toFixed(2)}×`)
          .setColor(s.slpTimer > 0 ? theme.accentAlt.css : s.escalation >= 0.7 ? theme.danger.css : theme.warn.css);
      }
    }

    syncOverlay(force = false) {
      const s = this.state;
      const key = `${s.phase}:${this.titleRow}:${s.config.mode}:${s.config.duration}:${s.config.startSector}:${s.config.traffic}:${s.sector}:${s.unlockedSector}:${s.best}`;
      if (!force && key === this.lastOverlayKey) return;
      this.lastOverlayKey = key;

      if (s.phase === "playing") {
        shell.hideOverlay();
        return;
      }

      if (s.phase === "title") {
        shell.setKeys(TITLE_KEYS);
        const row1 =
          s.config.mode === "timed"
            ? {
                label: "TIMER",
                focused: this.titleRow === 1,
                options: Logic.DURATIONS.map((sec) => ({
                  label: `${sec}s`,
                  active: s.config.duration === sec,
                  onClick: () => {
                    this.titleRow = 1;
                    Logic.setConfig(s, {
                      duration: sec,
                      best: HA.storage.getBest(bestKey({ ...s.config, duration: sec })),
                    });
                    savePrefs(s.config);
                    audio.uiTick();
                    this.syncOverlay(true);
                    this.syncHud();
                  },
                })),
              }
            : {
                label: "SECTOR",
                focused: this.titleRow === 1,
                options: Array.from({ length: Math.min(6, Math.max(1, s.unlockedSector)) }, (_, i) => {
                  const secNum = Math.max(1, s.unlockedSector - Math.min(6, s.unlockedSector) + 1 + i);
                  return {
                    label: String(secNum).padStart(2, "0"),
                    active: s.config.startSector === secNum,
                    onClick: () => {
                      this.titleRow = 1;
                      Logic.setConfig(s, { startSector: secNum });
                      savePrefs(s.config);
                      audio.uiTick();
                      this.syncOverlay(true);
                      this.syncHud();
                    },
                  };
                }),
              };

        shell.showOverlay({
          badge: "HAYATO // ARCADE-03 // v2",
          asciiArt: TITLE_ASCII,
          subtitle:
            "Weave 4-way across 10 live Kernel Bus lanes. Space triggers nice -20 Phase Dash; grab [KEY] & [SLP] exploits.",
          configRows: [
            {
              label: "MODE",
              focused: this.titleRow === 0,
              options: [
                {
                  label: "TIMED",
                  active: s.config.mode === "timed",
                  onClick: () => {
                    this.titleRow = 0;
                    Logic.setConfig(s, {
                      mode: "timed",
                      best: HA.storage.getBest(bestKey({ ...s.config, mode: "timed" })),
                    });
                    savePrefs(s.config);
                    audio.uiTick();
                    this.syncOverlay(true);
                    this.syncHud();
                  },
                },
                {
                  label: "SECTORS",
                  active: s.config.mode === "sectors",
                  onClick: () => {
                    this.titleRow = 0;
                    Logic.setConfig(s, {
                      mode: "sectors",
                      best: HA.storage.getBest(bestKey({ ...s.config, mode: "sectors" })),
                    });
                    savePrefs(s.config);
                    audio.uiTick();
                    this.syncOverlay(true);
                    this.syncHud();
                  },
                },
              ],
            },
            row1,
            {
              label: "TRAFFIC",
              focused: this.titleRow === 2,
              options: ["normal", "rush"].map((tier) => ({
                label: Logic.TRAFFIC_TIERS[tier].label,
                active: s.config.traffic === tier,
                onClick: () => {
                  this.titleRow = 2;
                  Logic.setConfig(s, {
                    traffic: tier,
                    best: HA.storage.getBest(bestKey({ ...s.config, traffic: tier })),
                  });
                  savePrefs(s.config);
                  audio.uiTick();
                  this.syncOverlay(true);
                  this.syncHud();
                },
              })),
            },
          ],
          stats: [
            [
              `BEST (${Logic.modeBadge(s.config, s.config.startSector)})`,
              s.config.mode === "sectors" ? `${String(s.best).padStart(5, "0")} PTS` : `${String(s.best).padStart(2, "0")} CROSSINGS`,
              "accent",
            ],
            ["UNLOCKED", `SECTOR ${String(s.unlockedSector).padStart(2, "0")}`, "ok"],
          ],
          actions: [
            {
              key: "SPACE",
              label: "Start Run",
              primary: true,
              onClick: () => this.startFreshRun(),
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
        const flow = (1 + 0.45 * s.escalation).toFixed(2);
        shell.showOverlay({
          badge: "KERNEL BUS HALTED",
          title: "PAUSED",
          stats: [
            ["SCORE", String(s.score).padStart(5, "0"), "ok"],
            [
              s.config.mode === "sectors" ? "SECTOR" : "TIME LEFT",
              s.config.mode === "sectors"
                ? `${String(s.sector).padStart(2, "0")} (${s.sectorCrossings}/${C.SECTOR_CROSSINGS})`
                : Logic.formatClock(s.timeRemaining),
              "warn",
            ],
            ["STREAK", `×${s.streak}`, "warn"],
            ["BUS CLOCK", `${flow}×`, "accent"],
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
              onClick: () => this.startFreshRun(),
            },
            {
              key: "T",
              label: "Setup",
              onClick: () => {
                Logic.returnToTitle(s);
                this.urgentFrame.setAlpha(0);
                this.slpTint.setAlpha(0);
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

      if (s.phase === "sector_clear") {
        const nextSec = Math.min(C.MAX_SECTORS, s.sector + 1);
        shell.showOverlay({
          badge: "◆ ROOT ACCESS GRANTED ◆",
          title: `SECTOR ${String(s.sector).padStart(2, "0")} CLEARED`,
          subtitle: `Checkpoint saved. Next sector bus speed escalates — ready for Sector ${String(nextSec).padStart(2, "0")}?`,
          stats: [
            ["SCORE", String(s.score).padStart(5, "0"), "ok"],
            ["SECTOR BONUS", `+${300 * s.sector}`, "warn"],
            ["BEST STREAK", `×${s.bestStreak}`, "accent"],
            ["NEAR MISSES", String(s.nearMisses), "accent"],
          ],
          actions: [
            {
              key: "SPACE",
              label: `Sector ${String(nextSec).padStart(2, "0")}`,
              primary: true,
              onClick: () => this.proceedNextSector(),
            },
            {
              key: "R",
              label: "New Run",
              onClick: () => this.startFreshRun(1),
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

      if (s.phase === "round_over") {
        const isSectors = s.config.mode === "sectors";
        const actions = isSectors
          ? [
              {
                key: "SPACE",
                label: `Continue Sector ${String(s.sector).padStart(2, "0")}`,
                primary: true,
                onClick: () => this.continueCurrentSector(),
              },
              {
                key: "N",
                label: "New Run (Sec 01)",
                onClick: () => this.startFreshRun(1),
              },
              {
                key: "T",
                label: "Setup",
                onClick: () => {
                  Logic.returnToTitle(s);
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
            ]
          : [
              {
                key: "SPACE",
                label: "Play Again",
                primary: true,
                onClick: () => this.startFreshRun(),
              },
              {
                key: "T",
                label: "Setup",
                onClick: () => {
                  Logic.returnToTitle(s);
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
            ];

        shell.showOverlay({
          badge: s.isNewBest ? "◆ NEW RECORD ◆" : isSectors ? "KERNEL PANIC" : "TIME UP",
          title: isSectors ? `SECTOR ${String(s.sector).padStart(2, "0")} FAILED` : "SHIFT COMPLETE",
          subtitle: isSectors
            ? `Continue restores Sector ${String(s.sector).padStart(2, "0")} at checkpoint score ${String(s.sectorStartScore).padStart(5, "0")}.`
            : undefined,
          stats: [
            ["SCORE", String(s.score).padStart(5, "0"), "ok"],
            ["CROSSINGS", String(s.crossings).padStart(2, "0"), "ok"],
            ["BEST", isSectors ? String(s.best).padStart(5, "0") : String(s.best).padStart(2, "0"), "accent"],
            ["NEAR MISSES", String(s.nearMisses), "accent"],
            ["EXPLOITS", String(s.pickupsCollected), "warn"],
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
        this.syncHud();
      }

      if (phase === "title") {
        Logic.step(this.state, {}, delta / 1000);
        this.syncVehicleSprites();
        this.runnerSprite.setPosition(this.state.player.x, this.state.player.y).setTexture("runner:idle").setAlpha(1);
        this.lanePipLeft.setVisible(false);
        this.lanePipRight.setVisible(false);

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
          this.startFreshRun();
        }
        return;
      }

      if (this.newRunRequested) {
        this.newRunRequested = false;
        this.startFreshRun(1);
        return;
      }

      if (j.escape) {
        if (phase === "paused" || phase === "round_over" || phase === "sector_clear") {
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
        if (phase === "playing") {
          Logic.pauseGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
          audio.uiTick();
          return;
        }
      }

      if (j.setup && (phase === "paused" || phase === "round_over" || phase === "sector_clear")) {
        Logic.returnToTitle(this.state);
        this.urgentFrame.setAlpha(0);
        this.slpTint.setAlpha(0);
        this.syncOverlay(true);
        this.syncHud();
        audio.uiTick();
        return;
      }

      if (j.restart) {
        this.startFreshRun();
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
        if (phase === "round_over") {
          if (this.state.config.mode === "sectors") {
            this.continueCurrentSector();
          } else {
            this.startFreshRun();
          }
          return;
        }
      }

      // Floating callouts animate even during brief hit-stop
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

      if (this.hitStopMs > 0) {
        this.hitStopMs = Math.max(0, this.hitStopMs - delta);
        return;
      }

      if (phase === "playing") {
        if (Math.abs(snap.axisY) > 0.1 || Math.abs(snap.axisX) > 0.1) {
          this.pointerHoldX = null;
          this.pointerHoldY = null;
        }
        const events = Logic.step(
          this.state,
          {
            axisX: snap.axisX,
            axisY: snap.axisY,
            dash: j.action,
            pointerX: this.pointerHoldX,
            pointerY: this.pointerHoldY,
          },
          delta / 1000
        );
        if (events.length > 0) {
          this.handleEvents(events);
          this.syncOverlay();
        }
        this.syncHud();
        this.syncVehicleSprites();
        this.syncPickupSprites(time);

        // [SLP] SIGSTOP road wash alpha pulse
        const targetSlp =
          this.state.slpTimer > 0
            ? theme.reducedMotion
              ? 0.5
              : 0.45 + 0.15 * Math.sin(time * 0.008)
            : 0;
        this.slpTint.setAlpha(targetSlp);

        // Active lane pips in side hex gutters
        const laneIdx = Logic.activeLaneIndex(this.state.player.y);
        if (laneIdx >= 0) {
          const ly = Logic.LANE_SPECS[laneIdx].centerY;
          this.lanePipLeft.setPosition(20, ly).setVisible(true);
          this.lanePipRight.setPosition(940, ly).setVisible(true);
        } else {
          this.lanePipLeft.setVisible(false);
          this.lanePipRight.setVisible(false);
        }

        // Update runner sprite pose, ghost trail during phase dash, & invuln blink
        if (this.hitPoseMs > 0) this.hitPoseMs = Math.max(0, this.hitPoseMs - delta);
        if (this.goalPoseMs > 0) this.goalPoseMs = Math.max(0, this.goalPoseMs - delta);
        const p = this.state.player;
        let tex = "runner:idle";
        if (this.goalPoseMs > 0 || p.goalFreezeTimer > 0) {
          tex = "runner:goal";
        } else if (this.hitPoseMs > 0) {
          tex = "runner:hit";
        } else if (p.dashTimer > 0) {
          tex = "runner:dash";
          if (!theme.reducedMotion) {
            this.ghostSpawnMs -= delta;
            if (this.ghostSpawnMs <= 0) {
              this.ghostSpawnMs = 28;
              const ghost = this.ghostPool[this.ghostCursor % this.ghostPool.length];
              this.ghostCursor += 1;
              ghost.setPosition(p.x, p.y).setAlpha(0.68);
              this.tweens.killTweensOf(ghost);
              this.tweens.add({ targets: ghost, alpha: 0, duration: 220, ease: "Quad.easeOut" });
            }
          }
        } else if (Math.abs(p.vy) > 5 || Math.abs(p.vx) > 5) {
          tex = p.strideFrame === 0 ? "runner:walk:a" : "runner:walk:b";
        }

        if (this.runnerSprite.texture.key !== tex) {
          this.runnerSprite.setTexture(tex);
          if (tex === "runner:dash") {
            this.runnerSprite.setDisplaySize(36, 36);
          } else {
            this.runnerSprite.setDisplaySize(32, 30);
          }
        }
        const blinkAlpha =
          p.invulnTimer > 0 && p.dashTimer <= 0 && !theme.reducedMotion && Math.floor(time / 65) % 2 === 0 ? 0.45 : 1;
        this.runnerSprite.setPosition(p.x, p.y).setAlpha(blinkAlpha);
      }
    }
  }

  HA.fontsReady(350).then(() => {
    const config = HA.createPhaserConfig({
      width: C.WIDTH,
      height: C.HEIGHT,
      parent: "ha-canvas-mount",
      scene: FreewayScene,
      theme,
    });
    new Phaser.Game(config);
  });
})();
