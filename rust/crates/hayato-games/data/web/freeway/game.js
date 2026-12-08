/* Freeway — Phaser 3.90 Cyberdeck ASCII 10-Lane Highway Renderer
 *
 * Uses HayatoArcade (`_shared/hayato-arcade.js`) + FreewayLogic (`logic.js`).
 * Pre-bakes the 10-lane divided highway backdrop, 8 hitbox-safe directional
 * vehicle sprites (with headlight cones & ruby taillights), 5 emerald
 * Cyber-Courier runner sprites, 5x5 countdown digits, skid marks, and spark
 * glyphs once on boot for locked 60 FPS across all 17 dark & light themes.
 */
(() => {
  "use strict";

  const HA = window.HayatoArcade;
  const Logic = window.FreewayLogic;
  const C = Logic.CONST;

  const PREFS_KEY = "hayato.arcade.freeway.prefs";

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
    return `freeway.${cfg.duration}.${cfg.traffic}`;
  }

  function loadPrefs() {
    try {
      const raw = JSON.parse(localStorage.getItem(PREFS_KEY) || "{}");
      return {
        duration: Logic.DURATIONS.includes(raw.duration) ? raw.duration : 90,
        traffic: Logic.TRAFFIC_TIERS[raw.traffic] ? raw.traffic : "normal",
      };
    } catch (_) {
      return { duration: 90, traffic: "normal" };
    }
  }

  function savePrefs(cfg) {
    try {
      localStorage.setItem(PREFS_KEY, JSON.stringify(cfg));
    } catch (_) {
      /* ignore */
    }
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
    { key: "↑/W", label: "Forward" },
    { key: "↓/S", label: "Back" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
    { key: "M", label: "Sound", optional: true },
  ];

  const initPrefs = loadPrefs();
  const shell = HA.createShell({
    title: "FREEWAY",
    kpis: [
      { id: "cross", label: "CROSSINGS", short: "CRS", initial: "00", tone: "ok" },
      { id: "streak", label: "STREAK", short: "STR", initial: "×0", tone: "" },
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

    // 1. Static Cached 10-Lane Divided Highway Backdrop (1 quad per frame!)
    bakeCanvasTexture(scene, "bg:highway", C.WIDTH, C.HEIGHT, (ctx) => {
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(0, 0, C.WIDTH, C.HEIGHT);

      // Alternating asphalt lane bands for effortless horizontal tracking
      const altAsphalt = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.36 : 0.28).css;
      for (const spec of Logic.LANE_SPECS) {
        if (spec.index % 2 === 1) {
          ctx.fillStyle = altAsphalt;
          ctx.fillRect(C.ROAD_LEFT, spec.centerY - C.LANE_HEIGHT * 0.5, C.ROAD_RIGHT - C.ROAD_LEFT, C.LANE_HEIGHT);
        }
      }

      // North Finish Curb (y = 24..72)
      ctx.fillStyle = theme.mix(theme.bg, theme.ok, theme.isLight ? 0.12 : 0.11).css;
      ctx.fillRect(C.ROAD_LEFT, C.GOAL_TOP, C.ROAD_RIGHT - C.ROAD_LEFT, C.GOAL_BOTTOM - C.GOAL_TOP);

      ctx.font = `800 11px ${HA.FONT_STACK}`;
      ctx.globalAlpha = 0.85;
      let chk = 0;
      for (let x = 28; x <= 930; x += 8) {
        ctx.fillStyle = chk % 2 === 0 ? theme.ok.css : (theme.isLight ? theme.border.css : theme.ink.css);
        ctx.fillText(chk % 2 === 0 ? "▀" : "▄", x, 29);
        chk += 1;
      }
      ctx.globalAlpha = 0.75;
      ctx.font = `700 11px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ok.css;
      ctx.fillText("[ GOAL · +1 ]", 180, 52);
      ctx.fillText("▲  [ FINISH · +1 ]  ▲", C.CENTER_X, 52);
      ctx.fillText("[ GOAL · +1 ]", 780, 52);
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

      // South Start Curb (y = 508..556)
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
      ctx.globalAlpha = 0.78;
      ctx.fillText("[ START ]", C.CENTER_X, 548);
      ctx.fillStyle = theme.muted.css;
      ctx.globalAlpha = 0.62;
      ctx.fillText("« 10-LANE EXPRESS »", 180, 534);
      ctx.fillText("[ ↑ CROSS NORTH ]", 780, 534);
      ctx.globalAlpha = 1;

      // Dashed Lane Dividers
      ctx.font = `700 12px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.border.css;
      ctx.globalAlpha = theme.isLight ? 0.56 : 0.50;
      for (const divY of [112, 152, 192, 232, 348, 388, 428, 468]) {
        for (let x = 40; x <= 920; x += 24) {
          ctx.fillText("╌", x, divY);
        }
      }

      // Embedded Directional Chevrons & Entry Shoulder Pips
      for (const spec of Logic.LANE_SPECS) {
        const isWest = spec.dir < 0;
        const xs = spec.index % 2 === 0 ? [104, 292, 480, 668, 856] : [198, 386, 574, 762];
        ctx.font = `700 12px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.muted.css;
        ctx.globalAlpha = theme.isLight ? 0.28 : 0.22;
        for (const cx of xs) {
          ctx.fillText(isWest ? "‹ ‹" : "› ›", cx, spec.centerY + 0.5);
        }
        ctx.font = `700 10px ${HA.FONT_STACK}`;
        if (isWest) {
          ctx.fillStyle = theme.warn.css;
          ctx.globalAlpha = 0.58;
          ctx.fillText("◄", 928, spec.centerY + 0.5);
          ctx.fillStyle = theme.muted.css;
          ctx.globalAlpha = 0.32;
          ctx.fillText("‹", 32, spec.centerY + 0.5);
        } else {
          ctx.fillStyle = theme.accentAlt.css;
          ctx.globalAlpha = 0.58;
          ctx.fillText("►", 32, spec.centerY + 0.5);
          ctx.fillStyle = theme.muted.css;
          ctx.globalAlpha = 0.32;
          ctx.fillText("›", 928, spec.centerY + 0.5);
        }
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
        ctx.fillText(mx === C.CENTER_X ? "══ ◉ ══" : "══ ◆ ══", mx, C.CENTER_Y + 0.5);
      }
      ctx.globalAlpha = 1;

      // Outer Cyberdeck Bezel & Corner Rivets
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      drawRoundedRect(ctx, 10, 8, C.WIDTH - 20, C.HEIGHT - 16, 6);
      ctx.stroke();
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("◆", 20, 18);
      ctx.fillText("◆", C.WIDTH - 20, 18);
      ctx.fillText("◆", 20, C.HEIGHT - 18);
      ctx.fillText("◆", C.WIDTH - 20, C.HEIGHT - 18);
    });

    // 2. Five Emerald Cyber-Courier Runner Sprites (32x30)
    const bakeRunner = (key, spec) => {
      bakeCanvasTexture(scene, key, 32, 30, (ctx) => {
        if (!theme.isLight && spec.glow) {
          ctx.fillStyle = spec.glow.css;
          ctx.globalAlpha = 0.22;
          drawRoundedRect(ctx, 2, 1, 28, 28, 9);
          ctx.fill();
          ctx.globalAlpha = 1;
        }
        ctx.fillStyle = spec.fill.css;
        drawRoundedRect(ctx, 4, 3, 24, 24, 6);
        ctx.fill();
        ctx.strokeStyle = spec.stroke.css;
        ctx.lineWidth = theme.isLight ? 2.0 : 1.7;
        if (spec.dashed) ctx.setLineDash([4, 2]);
        drawRoundedRect(ctx, 4, 3, 24, 24, 6);
        ctx.stroke();
        ctx.setLineDash([]);

        for (const g of spec.glyphs) {
          ctx.font = `800 ${g.px}px ${HA.FONT_STACK}`;
          ctx.fillStyle = g.col.css;
          ctx.fillText(g.ch, g.x, g.y);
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

    // 3. Eight Hitbox-Safe Directional Vehicle Textures (Headlight Cones + Ruby Taillights)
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
        // Directional headlight cone ahead of nose
        const noseX = isEast ? cx0 + spec.w : cx0;
        const tipX = isEast ? noseX + BEAM_W : noseX - BEAM_W;
        const beamCol = theme.mix(theme.warn, theme.ink, 0.35);
        const grad = ctx.createLinearGradient(noseX, cy, tipX, cy);
        grad.addColorStop(0, beamCol.css);
        grad.addColorStop(1, "rgba(0,0,0,0)");

        ctx.save();
        ctx.globalAlpha = theme.isLight ? 0.22 : 0.25;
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

        // Hull geometry per vehicle class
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
          stampGlyphRow(ctx, isEast ? "║▓◆═▶" : "◀═◆▓║", cx0 + 7, cy + 0.5, 10, 12, role.css, 800);
          // Crisp ink brake-bar trim inside rear edge so front vs rear reads instantly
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
          stampGlyphRow(ctx, isEast ? "▌▒█▒═▶" : "◀═▒█▒▐", cx0 + 8, cy + 0.5, 10, 12, role.css, 800);
        } else if (kind === "sedan") {
          drawRoundedRect(ctx, cx0, topY, spec.w, spec.h, 2);
          ctx.fill();
          ctx.stroke();
          stampGlyphRow(ctx, isEast ? "═[░▓░]══▌" : "▐══[░▓░]═", cx0 + 5, cy + 0.5, 9, 12, role.css, 700);
        } else if (kind === "semi") {
          const trailerW = 102;
          const gap = 4;
          const cabW = 42;
          const trX = isEast ? cx0 : cx0 + cabW + gap;
          const cabX = isEast ? cx0 + trailerW + gap : cx0;

          // Cargo trailer with double border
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
          stampGlyphRow(ctx, "[▓▓▓═▓▓▓]", trX + 6, cy + 0.5, 10, 12, role.css, 700);

          // Hitch bar
          ctx.strokeStyle = role.css;
          ctx.lineWidth = 3;
          ctx.beginPath();
          ctx.moveTo(isEast ? trX + trailerW : cabX + cabW, cy);
          ctx.lineTo(isEast ? cabX : trX, cy);
          ctx.stroke();

          // Tractor cab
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

    // 4. FX Textures: Goal Flash, Tire Skids, Near-Miss Ring, Median Pulse, Urgent 10s Frame, Countdown Digits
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

    bakeCanvasTexture(scene, "fx:skid", 48, 14, (ctx) => {
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.muted.css;
      ctx.fillText("═══╌╌", 24, 4);
      ctx.fillText("═══╌╌", 24, 11);
    });

    bakeCanvasTexture(scene, "fx:ring_ping", 40, 38, (ctx) => {
      ctx.strokeStyle = "#ffffff";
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

    bakeCanvasTexture(scene, "fx:urgent_frame", C.WIDTH - 20, C.HEIGHT - 16, (ctx, w, h) => {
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
          stampGlyphRow(ctx, rows[r], 2, 2.5 + r * 17 + 8.5, 12, 18, "#ffffff", 800, null, 0);
        }
      });
    }

    bakeSparkBank(scene);
  }

  class FreewayScene extends Phaser.Scene {
    constructor() {
      super("FreewayScene");
      const prefs = loadPrefs();
      this.state = Logic.createInitialState({
        duration: prefs.duration,
        traffic: prefs.traffic,
        best: HA.storage.getBest(bestKey(prefs)),
        seed: (Date.now() ^ 0x465257) >>> 0,
      });

      this.titleRow = 0; // 0=TIMER, 1=TRAFFIC
      this.lastOverlayKey = "";
      this.vehicleSprites = new Map();
      this.skidPool = [];
      this.crumbPool = [];
      this.popupPool = [];
      this.hitStopMs = 0;
      this.hitPoseMs = 0;
      this.goalPoseMs = 0;
      this.pointerHoldY = null;
    }

    create() {
      activeScene = this;
      bakeAllTextures(this);

      // Static highway backdrop
      this.add.image(C.CENTER_X, C.CENTER_Y, "bg:highway").setDisplaySize(C.WIDTH, C.HEIGHT).setDepth(0);

      // Translucent final-10s median countdown digits
      this.cdTens = this.add.image(C.CENTER_X - 36, C.CENTER_Y, "digit:1").setDisplaySize(64, 90).setTint(theme.danger.int).setAlpha(0).setDepth(1);
      this.cdOnes = this.add.image(C.CENTER_X + 36, C.CENTER_Y, "digit:0").setDisplaySize(64, 90).setTint(theme.danger.int).setAlpha(0).setDepth(1);
      this.cdSingle = this.add.image(C.CENTER_X, C.CENTER_Y, "digit:9").setDisplaySize(64, 90).setTint(theme.danger.int).setAlpha(0).setDepth(1);

      // Pooled tire skid marks & sprint crumbs
      for (let i = 0; i < 4; i += 1) {
        this.skidPool.push(this.add.image(-200, -200, "fx:skid").setDisplaySize(48, 14).setAlpha(0).setDepth(2));
      }
      for (let i = 0; i < 4; i += 1) {
        this.crumbPool.push(this.add.image(-200, -200, "fx:dot").setDisplaySize(12, 12).setTint(theme.ok.int).setAlpha(0).setDepth(2));
      }
      this.skidCursor = 0;
      this.crumbCursor = 0;

      // Median traffic surge flash & goal celebration flash
      this.medianPulse = this.add.image(C.CENTER_X, C.CENTER_Y, "fx:median_pulse").setDisplaySize(C.ROAD_RIGHT - C.ROAD_LEFT, 26).setAlpha(0).setDepth(2);
      this.goalFlash = this.add.image(C.CENTER_X, 48, "fx:goal_flash").setDisplaySize(C.ROAD_RIGHT - C.ROAD_LEFT, 48).setAlpha(0).setDepth(8);

      // Near-miss ping ring & Player runner sprite
      this.ringPing = this.add.image(-200, -200, "fx:ring_ping").setDisplaySize(40, 38).setTint(theme.accentAlt.int).setAlpha(0).setDepth(7);
      this.runnerSprite = this.add.image(this.state.player.x, this.state.player.y, "runner:idle").setDisplaySize(32, 30).setDepth(7);

      // Final 10-second urgent danger corner bracket overlay
      this.urgentFrame = this.add.image(C.CENTER_X, C.CENTER_Y, "fx:urgent_frame").setDisplaySize(C.WIDTH - 20, C.HEIGHT - 16).setAlpha(0).setDepth(11);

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

      // Zero-gravity ASCII Spark Emitter
      this.sparkEmitter = this.add
        .particles(0, 0, "fx:star", {
          speed: { min: 90, max: 250 },
          angle: { min: 0, max: 360 },
          gravityY: 0,
          lifespan: { min: 220, max: 460 },
          alpha: { start: 1, end: 0 },
          scale: { start: 0.65, end: 0.25 },
          emitting: false,
        })
        .setDepth(10);

      // Optional touch/mouse vertical hold steering on canvas
      if (this.game && this.game.canvas) {
        const canvasEl = this.game.canvas;
        const mapY = (clientY) => {
          const rect = canvasEl.getBoundingClientRect();
          if (rect.height <= 0) return null;
          return Math.max(0, Math.min(C.HEIGHT, ((clientY - rect.top) / rect.height) * C.HEIGHT));
        };
        canvasEl.addEventListener("pointerdown", (e) => {
          audio.unlock();
          this.pointerHoldY = mapY(e.clientY);
        });
        canvasEl.addEventListener("pointermove", (e) => {
          if (this.pointerHoldY !== null) this.pointerHoldY = mapY(e.clientY);
        });
        const release = () => {
          this.pointerHoldY = null;
        };
        canvasEl.addEventListener("pointerup", release);
        canvasEl.addEventListener("pointercancel", release);
      }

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
      this.syncOverlay(true);
      this.syncHud();
    }

    emitSparks(x, y, angleMin, angleMax, colorInt, count, keys) {
      const n = theme.reducedMotion ? Math.min(4, count) : count;
      const list = keys || ["fx:star", "fx:plus", "fx:cross", "fx:dot", "fx:chunk", "fx:shade"];
      for (let i = 0; i < n; i += 1) {
        const key = list[i % list.length];
        this.sparkEmitter.setTexture(key);
        this.sparkEmitter.particleTint = colorInt;
        this.sparkEmitter.ops.angle.loadConfig({ angle: { min: angleMin, max: angleMax } });
        this.sparkEmitter.emitParticleAt(x, y, 1);
      }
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
        }
      }
      for (const [id, sp] of this.vehicleSprites.entries()) {
        if (!seen.has(id)) {
          sp.destroy();
          this.vehicleSprites.delete(id);
        }
      }
    }

    startFreshRun() {
      savePrefs(this.state.config);
      const savedBest = HA.storage.getBest(bestKey(this.state.config));
      Logic.setConfig(this.state, { best: savedBest });
      Logic.startRound(this.state);
      this.hitPoseMs = 0;
      this.goalPoseMs = 0;
      this.urgentFrame.setAlpha(0);
      this.syncVehicleSprites();
      shell.setKeys(PLAY_KEYS);
      this.syncOverlay(true);
      this.syncHud();
      audio.uiTick();
    }

    mutateTitleOption(row, delta) {
      const cfg = this.state.config;
      if (row === 0) {
        const idx = (Logic.DURATIONS.indexOf(cfg.duration) + delta + Logic.DURATIONS.length) % Logic.DURATIONS.length;
        Logic.setConfig(this.state, { duration: Logic.DURATIONS[idx] });
      } else if (row === 1) {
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

          case "crossing": {
            audio.freewayCross(ev.streak);
            HA.storage.setBest(bestKey(this.state.config), this.state.best);
            this.goalPoseMs = 175;
            this.goalFlash.setAlpha(theme.reducedMotion ? 0.55 : 0.86);
            this.tweens.killTweensOf(this.goalFlash);
            this.tweens.add({ targets: this.goalFlash, alpha: 0, duration: 360, ease: "Quad.easeOut" });
            this.emitSparks(ev.x, ev.y, 220, 320, theme.ok.int, 14, ["fx:star", "fx:plus", "fx:dot", "fx:chunk"]);
            const label = ev.streak >= 2 ? `+1 · STREAK ×${ev.streak}!` : "+1 CROSSING";
            this.spawnCallout(ev.x, ev.y + 18, label, ev.streak >= 2 ? theme.warn.css : theme.ok.css, "15px", 750);
            break;
          }

          case "near_miss": {
            audio.freewayHorn(ev.vehicleKind);
            this.emitSparks(ev.x, ev.y, 0, 360, theme.accentAlt.int, 4, ["fx:slash", "fx:dot"]);
            this.spawnCallout(ev.x, ev.y - 22, "CLOSE!", theme.accentAlt.css, "12px", 520);
            if (!theme.reducedMotion) {
              this.ringPing.setPosition(ev.x, ev.y).setScale(0.85).setAlpha(0.85);
              this.tweens.killTweensOf(this.ringPing);
              this.tweens.add({ targets: this.ringPing, scale: 1.38, alpha: 0, duration: 220, ease: "Quad.easeOut" });
            }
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
            this.emitSparks(ev.x, ev.y, aMin, aMax, theme.danger.int, 14);
            this.spawnCallout(ev.x, ev.y - 16, "BONK!", theme.danger.css, "14px", 600);
            if (!theme.reducedMotion) {
              this.hitStopMs = 32;
              this.cameras.main.shake(115, 0.0045);
            }
            break;
          }

          case "traffic_surge": {
            this.medianPulse.setAlpha(0.55);
            this.tweens.killTweensOf(this.medianPulse);
            this.tweens.add({ targets: this.medianPulse, alpha: 0, duration: 420, ease: "Quad.easeOut" });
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
            break;

          default:
            break;
        }
      }
    }

    syncHud() {
      const s = this.state;
      const urgent = s.phase === "playing" && s.timeRemaining <= 10;
      const streakTone = s.streak >= 5 ? "danger" : s.streak >= 2 ? "warn" : "";

      shell.setHud({
        stage: Logic.modeBadge(s.config),
        values: {
          cross: String(s.crossings).padStart(2, "0"),
          streak: `×${s.streak}`,
          best: String(s.best).padStart(2, "0"),
        },
        tones: {
          cross: "ok",
          streak: streakTone,
          best: s.isNewBest ? "ok" : "accent",
        },
        livesText: Logic.formatClock(s.timeRemaining),
        livesLow: urgent,
        muted: audio.isMuted(),
        phase: s.phase,
      });
    }

    syncOverlay(force = false) {
      const s = this.state;
      const key = `${s.phase}:${this.titleRow}:${s.config.duration}:${s.config.traffic}:${s.best}`;
      if (!force && key === this.lastOverlayKey) return;
      this.lastOverlayKey = key;

      if (s.phase === "playing") {
        shell.hideOverlay();
        return;
      }

      if (s.phase === "title") {
        shell.setKeys(TITLE_KEYS);
        shell.showOverlay({
          badge: "HAYATO // ARCADE-03",
          asciiArt: TITLE_ASCII,
          subtitle: "Dash north across 10 live highway lanes before time expires. Use the center median for cover.",
          configRows: [
            {
              label: "TIMER",
              focused: this.titleRow === 0,
              options: Logic.DURATIONS.map((sec) => ({
                label: `${sec}s`,
                active: s.config.duration === sec,
                onClick: () => {
                  this.titleRow = 0;
                  Logic.setConfig(s, { duration: sec, best: HA.storage.getBest(bestKey({ ...s.config, duration: sec })) });
                  savePrefs(s.config);
                  audio.uiTick();
                  this.syncOverlay(true);
                  this.syncHud();
                },
              })),
            },
            {
              label: "TRAFFIC",
              focused: this.titleRow === 1,
              options: ["normal", "rush"].map((tier) => ({
                label: Logic.TRAFFIC_TIERS[tier].label,
                active: s.config.traffic === tier,
                onClick: () => {
                  this.titleRow = 1;
                  Logic.setConfig(s, { traffic: tier, best: HA.storage.getBest(bestKey({ ...s.config, traffic: tier })) });
                  savePrefs(s.config);
                  audio.uiTick();
                  this.syncOverlay(true);
                  this.syncHud();
                },
              })),
            },
          ],
          stats: [[`BEST (${Logic.modeBadge(s.config)})`, `${String(s.best).padStart(2, "0")} CROSSINGS`, "accent"]],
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
          badge: "HIGHWAY HALTED",
          title: "PAUSED",
          stats: [
            ["CROSSINGS", String(s.crossings).padStart(2, "0"), "ok"],
            ["TIME LEFT", Logic.formatClock(s.timeRemaining), s.timeRemaining <= 10 ? "warn" : ""],
            ["STREAK", `×${s.streak}`, "warn"],
            ["TRAFFIC FLOW", `${flow}×`, "accent"],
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

      if (s.phase === "round_over") {
        shell.showOverlay({
          badge: s.isNewBest ? "★ NEW RECORD" : "TIME UP",
          title: "SHIFT COMPLETE",
          stats: [
            ["CROSSINGS", String(s.crossings).padStart(2, "0"), "ok"],
            [`BEST (${Logic.modeBadge(s.config)})`, String(s.best).padStart(2, "0"), "accent"],
            ["BEST STREAK", `×${s.bestStreak}`, "warn"],
            ["NEAR MISSES", String(s.nearMisses), "accent"],
            ["COLLISIONS", String(s.hits), ""],
          ],
          actions: [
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
        // Keep live attract-mode highway traffic flowing smoothly behind Title card
        Logic.step(this.state, {}, delta / 1000);
        this.syncVehicleSprites();
        this.runnerSprite.setPosition(this.state.player.x, this.state.player.y).setTexture("runner:idle").setAlpha(1);

        if (j.escape) {
          HA.quitToLibrary(shell);
          return;
        }
        if (j.up || j.down) {
          this.titleRow = this.titleRow === 0 ? 1 : 0;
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

      if (j.escape) {
        if (phase === "paused" || phase === "round_over") {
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

      if (j.setup && (phase === "paused" || phase === "round_over")) {
        Logic.returnToTitle(this.state);
        this.urgentFrame.setAlpha(0);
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
        if (phase === "round_over") {
          this.startFreshRun();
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
        if (Math.abs(snap.axisY) > 0.1) this.pointerHoldY = null;
        const events = Logic.step(
          this.state,
          { axisY: snap.axisY, pointerY: this.pointerHoldY },
          delta / 1000
        );
        if (events.length > 0) {
          this.handleEvents(events);
          this.syncOverlay();
        }
        this.syncHud();
        this.syncVehicleSprites();

        // Update runner sprite pose + invulnerability blink
        if (this.hitPoseMs > 0) this.hitPoseMs = Math.max(0, this.hitPoseMs - delta);
        if (this.goalPoseMs > 0) this.goalPoseMs = Math.max(0, this.goalPoseMs - delta);
        const p = this.state.player;
        let tex = "runner:idle";
        if (this.goalPoseMs > 0 || p.goalFreezeTimer > 0) {
          tex = "runner:goal";
        } else if (this.hitPoseMs > 0) {
          tex = "runner:hit";
        } else if (Math.abs(p.vy) > 5) {
          tex = p.strideFrame === 0 ? "runner:walk:a" : "runner:walk:b";
        }
        if (this.runnerSprite.texture.key !== tex) {
          this.runnerSprite.setTexture(tex);
        }
        const blinkAlpha = p.invulnTimer > 0 && !theme.reducedMotion && Math.floor(time / 65) % 2 === 0 ? 0.45 : 1;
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
