/* Breakout v2 — Phaser 3.90 Cyberdeck Hacker ICE-Breach Renderer & Controller
 *
 * Uses HayatoArcade (`_shared/hayato-arcade.js`) + BreakoutLogic (`logic.js`).
 * Pre-bakes all crisp DPR-aware ASCII/Unicode sprites, Logic-Bombs, Encrypted
 * Vaults, 6 chamfered Exploit Capsules, Laser/Magnet paddle rigs, Root-Pierce
 * balls, EMP shockwaves, and live bezel telemetry at boot for locked 60 FPS
 * across all 17 dark & light Hayato themes.
 */
(() => {
  "use strict";

  const HA = window.HayatoArcade;
  const Logic = window.BreakoutLogic;
  const C = Logic.CONST;

  const UNLOCKED_KEY = "hayato.arcade.breakout.unlockedStage";
  const PADDLE_TEX_H = 28;

  const TITLE_ASCII = [
    "╔══╗ ╔══╗ ╔═══ ╔══╗ ╦ ╔═ ╔══╗ ╦  ╦ ══╦══",
    "╠══╣ ╠═╦╝ ╠══  ╠══╣ ╠═╩╗ ║  ║ ║  ║   ║  ",
    "╚══╝ ╩ ╚═ ╚═══ ╩  ╩ ╩  ╩ ╚══╝ ╚══╝   ╩  ",
  ].join("\n");

  function loadUnlockedStage() {
    try {
      const n = parseInt(localStorage.getItem(UNLOCKED_KEY) || "1", 10);
      return Number.isFinite(n) && n >= 1 ? n : 1;
    } catch (_) {
      return 1;
    }
  }

  function saveUnlockedStage(stageNum) {
    try {
      const prev = loadUnlockedStage();
      const next = Math.max(prev, Math.floor(Number(stageNum) || 1));
      localStorage.setItem(UNLOCKED_KEY, String(next));
      return next;
    } catch (_) {
      return Math.max(1, Math.floor(Number(stageNum) || 1));
    }
  }

  const theme = HA.resolveTheme();
  const audio = HA.createAudio();
  const input = HA.createInput(audio);

  // Local Hacker ICE-Breach Web Audio Synth SFX (via shared compressor & mute)
  const sfx = {
    vaultBreak() {
      audio.tone({ wave: "triangle", freq: 660, duration: 0.065, gain: 0.58 });
      audio.tone({ wave: "triangle", freq: 990, duration: 0.095, gain: 0.62, delay: 0.05 });
    },
    bombExplode() {
      audio.tone({ wave: "sawtooth", freq: 190, freqEnd: 46, duration: 0.22, gain: 0.66 });
      audio.tone({ wave: "square", freq: 520, freqEnd: 180, duration: 0.08, gain: 0.3, delay: 0.02 });
    },
    laserFire() {
      audio.tone({ wave: "square", freq: 880, freqEnd: 340, duration: 0.045, gain: 0.28 });
    },
    capsuleCollect() {
      const notes = [440, 587.33, 880];
      notes.forEach((f, i) => {
        audio.tone({ wave: "triangle", freq: f, duration: 0.065, gain: 0.55, delay: i * 0.045 });
      });
    },
    magnetCatch() {
      audio.tone({ wave: "sine", freq: 320, freqEnd: 210, duration: 0.055, gain: 0.36 });
    },
    overclock() {
      const notes = [523.25, 659.25, 1046.5];
      notes.forEach((f, i) => {
        audio.tone({ wave: "triangle", freq: f, duration: 0.11, gain: 0.62, delay: i * 0.05 });
      });
    },
  };

  const TITLE_KEYS = [
    { key: "←/→", label: "Node" },
    { key: "Space", label: "Breach" },
    { key: "M", label: "Sound", optional: true },
  ];
  const PLAY_KEYS = [
    { key: "←/→ A/D", label: "Move" },
    { key: "Space", label: "Launch/Fire" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Stage 01", optional: true },
    { key: "M", label: "Sound", optional: true },
  ];

  const shell = HA.createShell({
    title: "BREAKOUT",
    kpis: [
      { id: "score", label: "SCORE", short: "SCR", initial: "000000", tone: "" },
      { id: "best", label: "BEST", short: "HI", initial: String(HA.storage.getBest("breakout")).padStart(6, "0"), tone: "accent" },
      { id: "combo", label: "COMBO", short: "×", initial: "×1", tone: "" },
    ],
    keys: TITLE_KEYS,
    onToggleMute: () => {
      audio.toggleMute();
      if (activeScene) activeScene.syncHud();
    },
  });

  let activeScene = null;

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
        return theme.border;
    }
  }

  function brickTextureKey(brick, bombFrame = "a", vaultFrame = "a") {
    switch (brick.kind) {
      case "D":
        return "brick:D";
      case "P":
        return "brick:P";
      case "F":
        return "brick:F";
      case "A":
        return brick.hp >= 2 ? "brick:A:2" : "brick:A:1";
      case "R":
        return brick.hp >= 3 ? "brick:R:3" : brick.hp === 2 ? "brick:R:2" : "brick:R:1";
      case "S":
        return "brick:S";
      case "B":
        return `brick:B:${bombFrame}`;
      case "V":
        return `brick:V:${vaultFrame}`;
      default:
        return "brick:D";
    }
  }

  function bakeAllTextures(scene) {
    const { bakeCanvasTexture, stampGlyphRow, drawRoundedRect, bakeSparkBank } = HA.ascii;
    const W = C.BRICK_W;
    const H = C.BRICK_H;
    const blur = theme.glowBlur;

    // 1. Standard ICE Brick Archetypes + Specular Sheen + HP Pips
    const bakeBrick = (key, opts) => {
      bakeCanvasTexture(scene, key, W, H, (ctx) => {
        const role = opts.color;
        const fill = opts.fill || theme.fill(role);
        ctx.fillStyle = fill.css;
        drawRoundedRect(ctx, 1.5, 1.5, W - 3, H - 3, opts.radius || 0);
        ctx.fill();

        if (opts.sheen) {
          ctx.fillStyle = theme.ink.css;
          ctx.globalAlpha = theme.isLight ? 0.12 : 0.18;
          ctx.fillRect(4, 3, W - 8, 1);
          ctx.globalAlpha = 1;
        }

        ctx.strokeStyle = opts.stroke ? opts.stroke.css : role.css;
        ctx.lineWidth = opts.lineWidth || 1.5;
        if (opts.dashed) ctx.setLineDash([6, 4]);
        drawRoundedRect(ctx, 1.5, 1.5, W - 3, H - 3, opts.radius || 0);
        ctx.stroke();
        ctx.setLineDash([]);

        if (opts.doubleBorder) {
          ctx.strokeStyle = role.css;
          ctx.globalAlpha = 0.65;
          ctx.lineWidth = 0.9;
          drawRoundedRect(ctx, 4.5, 4.5, W - 9, H - 9, 0);
          ctx.stroke();
          ctx.globalAlpha = 1;
        }

        if (opts.pips && opts.pips > 0) {
          ctx.fillStyle = theme.ink.css;
          ctx.globalAlpha = 0.85;
          for (let p = 0; p < opts.pips; p += 1) {
            ctx.fillRect(W - 7 - p * 5, 4, 3, 2);
          }
          ctx.globalAlpha = 1;
        }

        const ink = opts.ink ? opts.ink.css : role.css;
        stampGlyphRow(ctx, opts.glyph, 10, H * 0.5 + 0.5, 10, 14, ink, 700, opts.glow ? role.css : null, opts.glow ? blur : 0);
      });
    };

    bakeBrick("brick:D", { color: theme.ok, glyph: "░░░░░", radius: 4, lineWidth: 1.2, sheen: true });
    bakeBrick("brick:P", { color: theme.accent, glyph: "▒═◆═▒", lineWidth: 1.5, sheen: true });
    bakeBrick("brick:F", { color: theme.accentAlt, glyph: "◀═◉═▶", lineWidth: 1.5, glow: true, sheen: true });
    bakeBrick("brick:A:2", { color: theme.warn, glyph: "▓███▓", lineWidth: 1.5, doubleBorder: true, sheen: true, pips: 2 });
    bakeBrick("brick:A:1", { color: theme.warn, glyph: "░/\\/░", lineWidth: 1.5, dashed: true, pips: 1 });
    bakeBrick("brick:R:3", { color: theme.danger, glyph: "█▓◉▓█", lineWidth: 2.0, doubleBorder: true, glow: true, sheen: true, pips: 3 });
    bakeBrick("brick:R:2", { color: theme.danger, glyph: "▓▒◎▒▓", lineWidth: 1.8, doubleBorder: true, pips: 2 });
    bakeBrick("brick:R:1", { color: theme.danger, glyph: "░×○×░", lineWidth: 1.5, dashed: true, pips: 1 });
    bakeBrick("brick:S", {
      color: theme.border,
      fill: theme.surfaceAlt,
      stroke: theme.border,
      ink: theme.muted,
      glyph: "╬═╬═╬",
      lineWidth: 1.8,
      doubleBorder: true,
      sheen: true,
    });
    bakeBrick("brick:S:clang", {
      color: theme.accentAlt,
      fill: theme.mix(theme.surfaceAlt, theme.accentAlt, 0.25),
      stroke: theme.accentAlt,
      ink: theme.ink,
      glyph: "╬━╬━╬",
      lineWidth: 2.0,
      doubleBorder: true,
    });
    bakeBrick("brick:flash", {
      color: theme.ink,
      fill: theme.mix(theme.surface, theme.ink, theme.isLight ? 0.28 : 0.45),
      stroke: theme.ink,
      ink: theme.ink,
      glyph: "█████",
      lineWidth: 2.0,
    });

    // 2. Logic-Bomb Node (`brick:B:a`, `brick:B:b` — 70x28)
    for (const frame of ["a", "b"]) {
      bakeCanvasTexture(scene, `brick:B:${frame}`, W, H, (ctx) => {
        const primary = frame === "a" ? theme.danger : theme.warn;
        const secondary = frame === "a" ? theme.warn : theme.danger;
        ctx.fillStyle = theme.mix(theme.surface, primary, theme.isLight ? 0.2 : 0.3).css;
        ctx.fillRect(1.5, 1.5, W - 3, H - 3);

        // 4 diagonal 45-degree caution corners
        ctx.fillStyle = secondary.css;
        ctx.globalAlpha = theme.isLight ? 0.45 : 0.55;
        const tri = (x0, y0, x1, y1, x2, y2) => {
          ctx.beginPath();
          ctx.moveTo(x0, y0);
          ctx.lineTo(x1, y1);
          ctx.lineTo(x2, y2);
          ctx.closePath();
          ctx.fill();
        };
        tri(2, 2, 10, 2, 2, 10);
        tri(W - 2, 2, W - 10, 2, W - 2, 10);
        tri(2, H - 2, 10, H - 2, 2, H - 10);
        tri(W - 2, H - 2, W - 10, H - 2, W - 2, H - 10);
        ctx.globalAlpha = 1;

        ctx.strokeStyle = primary.css;
        ctx.lineWidth = 2.0;
        ctx.strokeRect(1.5, 1.5, W - 3, H - 3);

        ctx.strokeStyle = secondary.css;
        ctx.lineWidth = 1.0;
        if (frame === "b") ctx.setLineDash([5, 3]);
        ctx.strokeRect(4.5, 4.5, W - 9, H - 9);
        ctx.setLineDash([]);

        if (frame === "a") {
          const cells = [
            { ch: "[", col: theme.warn },
            { ch: "!", col: theme.danger },
            { ch: "X", col: theme.ink, glow: theme.danger },
            { ch: "!", col: theme.danger },
            { ch: "]", col: theme.warn },
          ];
          ctx.font = `800 14px ${HA.FONT_STACK}`;
          for (let i = 0; i < cells.length; i += 1) {
            const c = cells[i];
            ctx.fillStyle = c.col.css;
            ctx.shadowBlur = c.glow && blur > 0 ? blur : 0;
            if (c.glow) ctx.shadowColor = c.glow.css;
            ctx.fillText(c.ch, 15 + i * 10, H * 0.5 + 0.5);
          }
          ctx.shadowBlur = 0;
        } else {
          ctx.font = `800 9px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.warn.css;
          ctx.fillText("▪", 8, H * 0.5 + 0.5);
          ctx.fillText("▪", W - 8, H * 0.5 + 0.5);
          ctx.font = `800 15px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.danger.css;
          ctx.fillText("◄", 21, H * 0.5 + 0.5);
          ctx.fillText("►", 49, H * 0.5 + 0.5);
          if (blur > 0) {
            ctx.shadowColor = theme.warn.css;
            ctx.shadowBlur = blur;
          }
          ctx.fillStyle = theme.ink.css;
          ctx.fillText("×", 35, H * 0.5 + 0.5);
          ctx.shadowBlur = 0;
        }
      });
    }

    // 3. Encrypted Vault Node (`brick:V:a`, `brick:V:b` — 70x28)
    for (const frame of ["a", "b"]) {
      bakeCanvasTexture(scene, `brick:V:${frame}`, W, H, (ctx) => {
        const outer = frame === "a" ? theme.accentAlt : theme.ok;
        const inner = frame === "a" ? theme.ok : theme.accentAlt;
        ctx.fillStyle = theme.mix(theme.surface, outer, theme.isLight ? 0.16 : 0.25).css;
        drawRoundedRect(ctx, 1.5, 1.5, W - 3, H - 3, 2);
        ctx.fill();

        ctx.strokeStyle = outer.css;
        ctx.lineWidth = 1.8;
        drawRoundedRect(ctx, 1.5, 1.5, W - 3, H - 3, 2);
        ctx.stroke();

        ctx.strokeStyle = inner.css;
        ctx.lineWidth = 1.0;
        ctx.strokeRect(4.5, 4.5, W - 9, H - 9);

        ctx.fillStyle = (frame === "a" ? theme.ink : theme.ok).css;
        ctx.fillRect(6, 6, 2, 2);
        ctx.fillRect(W - 8, 6, 2, 2);
        ctx.fillRect(6, H - 8, 2, 2);
        ctx.fillRect(W - 8, H - 8, 2, 2);

        const cells =
          frame === "a"
            ? [
                { ch: "[", col: theme.accentAlt },
                { ch: "#", col: theme.ok },
                { ch: "◆", col: theme.ink, glow: theme.accentAlt },
                { ch: "#", col: theme.ok },
                { ch: "]", col: theme.accentAlt },
              ]
            : [
                { ch: "[", col: theme.ok },
                { ch: "═", col: theme.accentAlt },
                { ch: "◉", col: theme.ink, glow: theme.ok },
                { ch: "═", col: theme.accentAlt },
                { ch: "]", col: theme.ok },
              ];
        ctx.font = `800 14px ${HA.FONT_STACK}`;
        for (let i = 0; i < cells.length; i += 1) {
          const c = cells[i];
          ctx.fillStyle = c.col.css;
          ctx.shadowBlur = c.glow && blur > 0 ? blur : 0;
          if (c.glow) ctx.shadowColor = c.glow.css;
          ctx.fillText(c.ch, 15 + i * 10, H * 0.5 + 0.5);
        }
        ctx.shadowBlur = 0;
      });
    }

    // 4. Six Falling Exploit Capsules (`42x18` chamfered octagonal packets)
    const capDefs = [
      { code: "FRK", op: "FRK", role: theme.accentAlt },
      { code: "EXP", op: "EXP", role: theme.ok },
      { code: "LSR", op: "LSR", role: theme.danger },
      { code: "PIN", op: "PIN", role: theme.accent },
      { code: "SU", op: "$SU", role: theme.warn },
      { code: "SLW", op: "SLW", role: theme.info },
    ];
    for (const def of capDefs) {
      bakeCanvasTexture(scene, `cap:${def.code}`, C.CAPSULE_W, C.CAPSULE_H, (ctx) => {
        const traceOct = (inset) => {
          const x0 = inset;
          const y0 = inset;
          const x1 = C.CAPSULE_W - inset;
          const y1 = C.CAPSULE_H - inset;
          const b = 3.5;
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
        };

        traceOct(1);
        ctx.fillStyle = theme.mix(theme.bg, def.role, theme.isLight ? 0.16 : 0.28).css;
        ctx.fill();

        if (!theme.isLight) {
          ctx.shadowColor = def.role.css;
          ctx.shadowBlur = 4;
        }
        ctx.strokeStyle = def.role.css;
        ctx.lineWidth = 1.7;
        if (def.code === "SLW") ctx.setLineDash([4, 2]);
        traceOct(1);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.shadowBlur = 0;

        if (def.code === "SU") {
          ctx.strokeStyle = theme.danger.css;
          ctx.globalAlpha = 0.7;
          ctx.lineWidth = 0.8;
          traceOct(3);
          ctx.stroke();
          ctx.globalAlpha = 1;
        } else if (def.code === "FRK") {
          ctx.fillStyle = theme.ink.css;
          ctx.fillRect(15, 2, 2, 2);
          ctx.fillRect(25, 2, 2, 2);
        } else if (def.code === "EXP") {
          ctx.fillStyle = theme.ok.css;
          ctx.fillRect(10, 1.5, 22, 1.5);
          ctx.fillRect(10, C.CAPSULE_H - 3, 22, 1.5);
        } else if (def.code === "LSR") {
          ctx.fillStyle = theme.ink.css;
          ctx.fillRect(9, 1, 3, 2);
          ctx.fillRect(30, 1, 3, 2);
        } else if (def.code === "PIN") {
          ctx.fillStyle = theme.accentAlt.css;
          ctx.fillRect(7, 1.5, 28, 2);
        }

        // Side LED bars
        ctx.fillStyle = theme.mix(def.role, theme.ink, 0.35).css;
        ctx.fillRect(3, 6, 2, 6);
        ctx.fillRect(C.CAPSULE_W - 5, 6, 2, 6);

        const text = `[${def.op}]`;
        ctx.font = `800 10px ${HA.FONT_STACK}`;
        for (let i = 0; i < text.length; i += 1) {
          ctx.fillStyle = i === 0 || i === text.length - 1 ? def.role.css : theme.ink.css;
          ctx.fillText(text[i], 7.8 + i * 6.6, 9.5);
        }
      });
    }

    // 5. Upgraded Paddle Variants (sm/md/lg x base/laser/catch/both x idle/hit, w x 28)
    const paddleSpecs = [
      { tier: "sm", w: Logic.PADDLE_WIDTHS.sm, idle: "◀═[═◆═]═▶", hit: "◀═[▓◉▓]═▶" },
      { tier: "md", w: Logic.PADDLE_WIDTHS.md, idle: "◀══[═◆═]══▶", hit: "◀══[▓◉▓]══▶" },
      { tier: "lg", w: Logic.PADDLE_WIDTHS.lg, idle: "◀════[═◆═]════▶", hit: "◀════[▓◉▓]════▶" },
    ];
    for (const ps of paddleSpecs) {
      for (const mode of ["base", "laser", "catch", "both"]) {
        const hasLaser = mode === "laser" || mode === "both";
        const hasCatch = mode === "catch" || mode === "both";
        for (const isHit of [false, true]) {
          const key = `paddle:${ps.tier}:${mode}${isHit ? ":hit" : ""}`;
          bakeCanvasTexture(scene, key, ps.w, PADDLE_TEX_H, (ctx) => {
            const fillCol = isHit
              ? theme.mix(theme.surface, theme.accentAlt, 0.38)
              : hasLaser
                ? theme.mix(theme.surface, theme.danger, theme.isLight ? 0.1 : 0.15)
                : theme.surface;
            ctx.fillStyle = fillCol.css;
            drawRoundedRect(ctx, 0.5, 5, ps.w - 1, 18, 3);
            ctx.fill();

            ctx.strokeStyle = isHit
              ? theme.accentAlt.css
              : hasCatch
                ? (theme.isLight ? theme.accent : theme.accentAlt).css
                : theme.border.css;
            ctx.lineWidth = hasCatch ? 1.5 : 1.2;
            drawRoundedRect(ctx, 0.5, 5, ps.w - 1, 18, 3);
            ctx.stroke();

            // Top deflector rail
            if (hasLaser) {
              ctx.fillStyle = theme.danger.css;
              ctx.fillRect(2, 5.5, 16, 2);
              ctx.fillRect(ps.w - 18, 5.5, 16, 2);
              ctx.fillStyle = theme.accent.css;
              ctx.fillRect(18, 5.5, ps.w - 36, 2);
            } else {
              ctx.fillStyle = (isHit ? theme.ink : theme.accentAlt).css;
              ctx.fillRect(2, 5.5, ps.w - 4, 2);
            }

            // Twin ▲ laser emitter turrets
            if (hasLaser) {
              for (const tx of [12, ps.w - 12]) {
                ctx.fillStyle = theme.surfaceAlt.css;
                ctx.fillRect(tx - 4, 3, 8, 4);
                ctx.strokeStyle = theme.danger.css;
                ctx.lineWidth = 1;
                ctx.strokeRect(tx - 4, 3, 8, 4);
                if (blur > 0) {
                  ctx.shadowColor = theme.danger.css;
                  ctx.shadowBlur = blur;
                }
                ctx.font = `800 10px ${HA.FONT_STACK}`;
                ctx.fillStyle = (isHit ? theme.ink : theme.danger).css;
                ctx.fillText("▲", tx, 4.5);
                ctx.shadowBlur = 0;
              }
            }

            // Glowing cyan magnetic catch rail along top edge
            if (hasCatch) {
              const railL = hasLaser ? 22 : 12;
              const railR = ps.w - railL;
              const railCol = theme.isLight ? theme.accent : theme.accentAlt;
              ctx.fillStyle = railCol.css;
              ctx.globalAlpha = theme.isLight ? 0.22 : 0.3;
              drawRoundedRect(ctx, railL, 1, railR - railL, 4, 2);
              ctx.fill();
              ctx.globalAlpha = 1;

              ctx.font = `800 9px ${HA.FONT_STACK}`;
              ctx.fillStyle = railCol.css;
              for (let rx = railL + 5; rx <= railR - 5; rx += 8) {
                ctx.fillText("═", rx, 3.5);
              }
              ctx.font = `800 7px ${HA.FONT_STACK}`;
              ctx.fillStyle = theme.ink.css;
              ctx.fillText("◆", railL, 3.5);
              ctx.fillText("◆", railR, 3.5);
            }

            const str = isHit ? ps.hit : ps.idle;
            const chars = Array.from(str);
            const cellW = (ps.w - 6) / chars.length;
            ctx.font = `800 13px ${HA.FONT_STACK}`;
            for (let i = 0; i < chars.length; i += 1) {
              const ch = chars[i];
              const cx = 3 + i * cellW + cellW * 0.5;
              let color = theme.accent.css;
              let drawCh = ch;
              if (ch === "◀" || ch === "▶") color = theme.accentAlt.css;
              else if (ch === "[" || ch === "]") color = theme.ink.css;
              else if (ch === "◆" || ch === "◉") {
                if (hasLaser && !isHit) {
                  drawCh = "◉";
                  color = theme.danger.css;
                } else if (hasCatch && !isHit) {
                  color = theme.accentAlt.css;
                } else {
                  color = (isHit ? theme.ink : theme.warn).css;
                }
              } else if (ch === "▓") color = theme.accentAlt.css;
              ctx.fillStyle = color;
              ctx.fillText(drawCh, cx, 14.5);
            }
          });
        }
      }
    }

    // 6. Balls (Core, Overdrive, Sudo Pierce) + Trails + Aim + Charge + Lasers + EMP Ring
    bakeCanvasTexture(scene, "ball:core", 24, 24, (ctx) => {
      if (!theme.isLight) {
        ctx.fillStyle = theme.accentAlt.css;
        ctx.globalAlpha = 0.24;
        ctx.beginPath();
        ctx.arc(12, 12, 9, 0, Math.PI * 2);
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

    bakeCanvasTexture(scene, "ball:overdrive", 26, 26, (ctx) => {
      if (!theme.isLight) {
        ctx.fillStyle = theme.danger.css;
        ctx.globalAlpha = 0.24;
        ctx.beginPath();
        ctx.arc(13, 13, 10, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = 1;
      }
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      ctx.moveTo(13, 2);
      ctx.lineTo(24, 13);
      ctx.lineTo(13, 24);
      ctx.lineTo(2, 13);
      ctx.closePath();
      ctx.stroke();
      ctx.font = `800 16px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.isLight ? theme.danger.css : theme.ink.css;
      ctx.fillText("●", 13, 13.5);
    });

    bakeCanvasTexture(scene, "ball:pierce", 26, 26, (ctx) => {
      if (!theme.isLight) {
        ctx.fillStyle = theme.warn.css;
        ctx.globalAlpha = 0.24;
        ctx.beginPath();
        ctx.moveTo(13, 2);
        ctx.lineTo(24, 13);
        ctx.lineTo(13, 24);
        ctx.lineTo(2, 13);
        ctx.closePath();
        ctx.fill();
        ctx.globalAlpha = 1;
      }
      if (blur > 0) {
        ctx.shadowColor = theme.danger.css;
        ctx.shadowBlur = blur;
      }
      ctx.strokeStyle = theme.warn.css;
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      ctx.moveTo(13, 2);
      ctx.lineTo(24, 13);
      ctx.lineTo(13, 24);
      ctx.lineTo(2, 13);
      ctx.closePath();
      ctx.stroke();
      ctx.shadowBlur = 0;

      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(13, 5);
      ctx.lineTo(21, 13);
      ctx.lineTo(13, 21);
      ctx.lineTo(5, 13);
      ctx.closePath();
      ctx.stroke();

      ctx.font = `800 15px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("◆", 13, 13.5);
    });

    bakeCanvasTexture(scene, "fx:laser_bolt", 6, 16, (ctx) => {
      if (!theme.isLight) {
        ctx.fillStyle = theme.danger.css;
        ctx.globalAlpha = 0.34;
        drawRoundedRect(ctx, 0.5, 1, 5, 14, 2);
        ctx.fill();
        ctx.globalAlpha = 1;
      }
      ctx.font = `800 11px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.danger.css;
      ctx.fillText("┃", 3, 10.5);
      ctx.fillStyle = theme.ink.css;
      ctx.fillRect(2.5, 4, 1, 9);
      ctx.font = `800 8px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.isLight ? theme.danger.css : theme.ink.css;
      ctx.fillText("▲", 3, 3.5);
    });

    bakeCanvasTexture(scene, "fx:muzzle", 14, 10, (ctx) => {
      ctx.font = `800 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.warn.css;
      ctx.fillText("·", 2.5, 5);
      ctx.fillText("·", 11.5, 5);
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("*", 7, 5);
    });

    bakeCanvasTexture(scene, "fx:emp_ring", 140, 140, (ctx) => {
      ctx.strokeStyle = theme.danger.css;
      ctx.globalAlpha = theme.isLight ? 0.1 : 0.16;
      ctx.lineWidth = 10;
      ctx.beginPath();
      ctx.arc(70, 70, 48, 0, Math.PI * 2);
      ctx.stroke();
      ctx.globalAlpha = 1;

      ctx.save();
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 2;
      ctx.setLineDash([10, 5]);
      ctx.beginPath();
      ctx.moveTo(24, 8);
      ctx.lineTo(116, 8);
      ctx.lineTo(132, 24);
      ctx.lineTo(132, 116);
      ctx.lineTo(116, 132);
      ctx.lineTo(24, 132);
      ctx.lineTo(8, 116);
      ctx.lineTo(8, 24);
      ctx.closePath();
      ctx.stroke();
      ctx.restore();

      ctx.strokeStyle = theme.warn.css;
      ctx.globalAlpha = 0.78;
      ctx.lineWidth = 1.2;
      ctx.strokeRect(24, 24, 92, 92);
      ctx.globalAlpha = 1;

      ctx.font = `800 14px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.ink.css;
      ctx.fillText("┏━", 22, 20);
      ctx.fillText("━┓", 118, 20);
      ctx.fillText("┗━", 22, 120);
      ctx.fillText("━┛", 118, 120);

      ctx.font = `800 13px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.warn.css;
      ctx.fillText("◆", 70, 10);
      ctx.fillText("◆", 70, 130);
      ctx.fillText("◆", 10, 70);
      ctx.fillText("◆", 130, 70);

      ctx.fillStyle = theme.danger.css;
      ctx.fillText("×", 36, 36);
      ctx.fillText("×", 104, 36);
      ctx.fillText("×", 36, 104);
      ctx.fillText("×", 104, 104);

      ctx.fillStyle = theme.ink.css;
      ctx.fillText("+", 70, 32);
      ctx.fillText("+", 70, 108);
      ctx.fillText("+", 32, 70);
      ctx.fillText("+", 108, 70);
    });

    // Trail & aim glyphs (white baked -> tinted cleanly per ball state!)
    const whiteGlyphs = [
      ["trail:0", "○", 14],
      ["trail:1", ":", 14],
      ["trail:2", "·", 15],
      ["trail:3", "·", 13],
      ["trail:4", ".", 12],
    ];
    for (const [key, ch, px] of whiteGlyphs) {
      bakeCanvasTexture(scene, key, 16, 16, (ctx) => {
        ctx.font = `700 ${px}px ${HA.FONT_STACK}`;
        ctx.fillStyle = "#ffffff";
        ctx.fillText(ch, 8, 8.5);
      });
    }

    const aimGlyphs = [
      ["aim:0", "·", 15, theme.accentAlt],
      ["aim:1", ":", 14, theme.accentAlt],
      ["aim:2", "▲", 12, theme.warn],
    ];
    for (const [key, ch, px, col] of aimGlyphs) {
      bakeCanvasTexture(scene, key, 16, 16, (ctx) => {
        ctx.font = `800 ${px}px ${HA.FONT_STACK}`;
        ctx.fillStyle = col.css;
        ctx.fillText(ch, 8, 8.5);
      });
    }

    const chargeFrames = ["░▒▓▒░", "▒▓█▓▒", "▓███▓"];
    for (let i = 0; i < chargeFrames.length; i += 1) {
      bakeCanvasTexture(scene, `charge:${i}`, 54, 14, (ctx) => {
        stampGlyphRow(ctx, chargeFrames[i], 2, 7.5, 10, 11, theme.accentAlt.css, 700, null, 0);
      });
    }

    // 7. Static Upgraded Cyberdeck Backdrop (`bg:playfield`, 960x580)
    bakeCanvasTexture(scene, "bg:playfield", C.WIDTH, C.HEIGHT, (ctx) => {
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(0, 0, C.WIDTH, C.HEIGHT);

      // Subtle vertical PCB bus rails & center aim watermark
      ctx.strokeStyle = theme.gridDot.css;
      ctx.globalAlpha = theme.isLight ? 0.35 : 0.42;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(186, C.WALL_TOP);
      ctx.lineTo(186, 544);
      ctx.moveTo(774, C.WALL_TOP);
      ctx.lineTo(774, 544);
      ctx.stroke();

      ctx.globalAlpha = theme.isLight ? 0.4 : 0.48;
      ctx.beginPath();
      // Center combat bracket (420..540, 364..428)
      ctx.moveTo(420, 374);
      ctx.lineTo(420, 364);
      ctx.lineTo(430, 364);
      ctx.moveTo(530, 364);
      ctx.lineTo(540, 364);
      ctx.lineTo(540, 374);
      ctx.moveTo(420, 418);
      ctx.lineTo(420, 428);
      ctx.lineTo(430, 428);
      ctx.moveTo(530, 428);
      ctx.lineTo(540, 428);
      ctx.lineTo(540, 418);
      ctx.moveTo(476, 396);
      ctx.lineTo(484, 396);
      ctx.moveTo(480, 392);
      ctx.lineTo(480, 400);
      ctx.stroke();
      ctx.globalAlpha = 1;

      // Dot-matrix lattice
      ctx.fillStyle = theme.gridDot.css;
      for (let y = 40; y <= 538; y += 20) {
        for (let x = 44; x <= 916; x += 20) {
          ctx.fillRect(x, y, 2, 2);
        }
      }

      // Chamfered side PCB trace stubs
      ctx.strokeStyle = theme.gridDot.css;
      ctx.globalAlpha = 0.75;
      ctx.lineWidth = 1;
      for (const ty of [124, 292, 460]) {
        ctx.beginPath();
        ctx.moveTo(C.WALL_LEFT, ty);
        ctx.lineTo(C.WALL_LEFT + 12, ty);
        ctx.lineTo(C.WALL_LEFT + 20, ty + 8);
        ctx.moveTo(C.WALL_RIGHT, ty);
        ctx.lineTo(C.WALL_RIGHT - 12, ty);
        ctx.lineTo(C.WALL_RIGHT - 20, ty + 8);
        ctx.stroke();
      }
      ctx.globalAlpha = 1;

      // Top & bottom bezel telemetry strips
      ctx.fillStyle = theme.mix(theme.bg, theme.surface, theme.isLight ? 0.55 : 0.65).css;
      ctx.fillRect(7, 7, C.WIDTH - 14, C.WALL_TOP - 7);
      ctx.fillRect(7, 556, C.WIDTH - 14, 17);

      // Outer rounded Cyberdeck frame
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      drawRoundedRect(ctx, 6, 6, C.WIDTH - 12, C.HEIGHT - 12, 6);
      ctx.stroke();

      // Top ceiling & bottom tray dividers
      ctx.beginPath();
      ctx.moveTo(C.WALL_LEFT, C.WALL_TOP);
      ctx.lineTo(C.WALL_RIGHT, C.WALL_TOP);
      ctx.moveTo(C.WALL_LEFT, 556);
      ctx.lineTo(C.WALL_RIGHT, 556);
      ctx.stroke();

      // Top bezel vertical divider
      ctx.globalAlpha = 0.7;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(246, 10);
      ctx.lineTo(246, 24);
      ctx.stroke();
      ctx.globalAlpha = 1;

      // Double side arena walls
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(C.WALL_LEFT, C.WALL_TOP);
      ctx.lineTo(C.WALL_LEFT, 556);
      ctx.moveTo(C.WALL_LEFT - 3, C.WALL_TOP);
      ctx.lineTo(C.WALL_LEFT - 3, 556);
      ctx.moveTo(C.WALL_RIGHT, C.WALL_TOP);
      ctx.lineTo(C.WALL_RIGHT, 556);
      ctx.moveTo(C.WALL_RIGHT + 3, C.WALL_TOP);
      ctx.lineTo(C.WALL_RIGHT + 3, 556);
      ctx.stroke();

      // Side-bezel hex-address gutter silkscreen + bank-shot ticks
      const hexRows = ["0x00", "0x20", "0x40", "0x60", "0x80", "0xA0", "0xC0", "0xE0", "0xF0"];
      const hexRight = ["0x0F", "0x2F", "0x4F", "0x6F", "0x8F", "0xAF", "0xCF", "0xEF", "0xFF"];
      ctx.font = `600 7.5px ${HA.FONT_STACK}`;
      for (let i = 0; i < hexRows.length; i += 1) {
        const y = 68 + i * 56;
        ctx.fillStyle = theme.muted.css;
        ctx.globalAlpha = theme.isLight ? 0.36 : 0.3;
        ctx.fillText(hexRows[i], 16.5, y);
        ctx.fillText(hexRight[i], 943.5, y);

        ctx.strokeStyle = theme.accent.css;
        ctx.globalAlpha = 0.42;
        ctx.lineWidth = 1.4;
        ctx.beginPath();
        ctx.moveTo(C.WALL_LEFT, y);
        ctx.lineTo(C.WALL_LEFT + 6, y);
        ctx.moveTo(C.WALL_RIGHT - 6, y);
        ctx.lineTo(C.WALL_RIGHT, y);
        ctx.stroke();
      }
      ctx.globalAlpha = 1;

      // Static bottom tray label
      ctx.save();
      ctx.textAlign = "left";
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.muted.css;
      ctx.fillText("EXPLOITS:", 34, 565);
      ctx.restore();

      // Corner rivets
      ctx.font = `700 9px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("◆", 16.5, 17);
      ctx.fillText("◆", 943.5, 17);
      ctx.fillText("◆", 16.5, 565);
      ctx.fillText("◆", 943.5, 565);
    });

    // Dynamic danger floor strip
    bakeCanvasTexture(scene, "fx:danger_floor", C.WALL_RIGHT - C.WALL_LEFT, 14, (ctx) => {
      ctx.font = `700 11.5px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.danger.css;
      ctx.fillText("╌ ╌ ╌ ╌ ╌ ╌ ╌ ╌ ╌ [ LOSS VECTOR // 0xDEAD ] ╌ ╌ ╌ ╌ ╌ ╌ ╌ ╌ ╌", (C.WALL_RIGHT - C.WALL_LEFT) * 0.5, 7.5);
    });

    bakeSparkBank(scene);
  }

  class BreakoutScene extends Phaser.Scene {
    constructor() {
      super("BreakoutScene");
      const unlocked = loadUnlockedStage();
      this.state = Logic.createInitialState(HA.storage.getBest("breakout"), unlocked, (Date.now() ^ 0x42524b32) >>> 0);
      this.selectedStartNode = Math.min(unlocked, 1);

      this.brickSprites = new Map();
      this.ballSprites = new Map();
      this.ballTrails = new Map();
      this.capsuleSprites = new Map();
      this.laserSprites = new Map();
      this.aimNodes = [];
      this.popupPool = [];
      this.empPool = [];
      this.empCursor = 0;

      this.paddleFlashMs = 0;
      this.paddleRecoilY = 0;
      this.muzzleFlashMs = 0;
      this.hitStopMs = 0;
      this.chargeTimer = 0;
      this.lastOverlayKey = "";

      this.lastIceStr = "";
      this.lastChipsKey = "";
      this.lastThreadsStr = "";
      this.logFlashMs = 0;
      this.logText = "READY // AWAITING BREACH VECTOR";
      this.logColor = theme.muted.css;
    }

    create() {
      activeScene = this;
      bakeAllTextures(this);

      const dpr = Math.min(window.devicePixelRatio || 1, 2);

      // Static arena backdrop
      this.add.image(C.WIDTH * 0.5, C.HEIGHT * 0.5, "bg:playfield").setDisplaySize(C.WIDTH, C.HEIGHT).setDepth(0);

      // Dynamic danger floor vector
      this.dangerFloor = this.add
        .image(C.WIDTH * 0.5, C.DANGER_Y, "fx:danger_floor")
        .setDisplaySize(C.WALL_RIGHT - C.WALL_LEFT, 14)
        .setAlpha(0.34)
        .setDepth(1);

      // Top & Bottom Bezel Dirty-Checked Hacker Telemetry
      this.iceMeterText = this.add
        .text(34, 17, "", {
          fontFamily: HA.FONT_STACK,
          fontSize: "11px",
          fontStyle: "bold",
          color: theme.accent.css,
          resolution: dpr,
        })
        .setOrigin(0, 0.5)
        .setDepth(11);

      this.breachLogText = this.add
        .text(258, 17, "> BREACH_LOG: READY // AWAITING BREACH VECTOR", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10.5px",
          fontStyle: "bold",
          color: theme.muted.css,
          resolution: dpr,
        })
        .setOrigin(0, 0.5)
        .setDepth(11);

      this.exploitChipTexts = [];
      for (let i = 0; i < 6; i += 1) {
        const t = this.add
          .text(104, 565, "", {
            fontFamily: HA.FONT_STACK,
            fontSize: "10px",
            fontStyle: "bold",
            color: theme.muted.css,
            resolution: dpr,
          })
          .setOrigin(0, 0.5)
          .setDepth(11)
          .setVisible(false);
        this.exploitChipTexts.push(t);
      }

      this.threadsText = this.add
        .text(926, 565, "THREADS: 01", {
          fontFamily: HA.FONT_STACK,
          fontSize: "10px",
          fontStyle: "bold",
          color: theme.muted.css,
          resolution: dpr,
        })
        .setOrigin(1, 0.5)
        .setDepth(11);

      // Aim vector indicators (ready state)
      for (const k of ["aim:0", "aim:1", "aim:2"]) {
        this.aimNodes.push(this.add.image(-100, -100, k).setDisplaySize(16, 16).setDepth(5).setVisible(false));
      }
      this.chargeStrip = this.add
        .image(this.state.paddle.x, this.state.paddle.y + 18, "charge:0")
        .setDisplaySize(54, 14)
        .setDepth(5)
        .setVisible(false);

      // Paddle + twin laser muzzle flashes
      this.paddleSprite = this.add
        .image(this.state.paddle.x, this.state.paddle.y, `paddle:${this.state.paddle.tier}:base`)
        .setDisplaySize(this.state.paddle.w, PADDLE_TEX_H)
        .setDepth(6);
      this.muzzleLeft = this.add.image(-100, -100, "fx:muzzle").setDisplaySize(14, 10).setDepth(8).setVisible(false);
      this.muzzleRight = this.add.image(-100, -100, "fx:muzzle").setDisplaySize(14, 10).setDepth(8).setVisible(false);

      // EMP shockwave ring pool (4 sprites)
      for (let i = 0; i < 4; i += 1) {
        this.empPool.push(this.add.image(-200, -200, "fx:emp_ring").setDisplaySize(140, 140).setAlpha(0).setDepth(9));
      }

      // Floating ASCII score / exploit callout pool (16 Text objects)
      for (let i = 0; i < 16; i += 1) {
        const txt = this.add
          .text(-200, -200, "", {
            fontFamily: HA.FONT_STACK,
            fontSize: "13px",
            fontStyle: "bold",
            color: theme.ink.css,
            resolution: dpr,
          })
          .setOrigin(0.5)
          .setDepth(12)
          .setVisible(false);
        this.popupPool.push({ txt, active: false, life: 0, maxLife: 620, vy: -46 });
      }

      // Phaser 3.90 ParticleEmitter for tinted ASCII sparks
      this.sparkEmitter = HA.fx.applySparkBlend(
        this.add
          .particles(0, 0, "fx:star", {
            speed: { min: 80, max: 230 },
            angle: { min: 0, max: 360 },
            gravityY: theme.reducedMotion ? 0 : 210,
            lifespan: { min: 240, max: 460 },
            alpha: { start: 1, end: 0 },
            scale: { start: 0.62, end: 0.28 },
            emitting: false,
          })
          .setDepth(10),
        theme
      );

      HA.fx.applyCameraAtmosphere(this, theme, { bloomStrength: 1.07, vignetteStrength: 0.14 });
      HA.fx.createScanlineOverlay(this, C.WIDTH, C.HEIGHT, theme, 40);

      if (this.game && this.game.canvas) {
        input.enablePointerX(this.game.canvas, C.WIDTH);
      }

      const autoPause = () => {
        if (this.state.phase === "playing" || this.state.phase === "stage_clear") {
          Logic.pauseGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
        }
      };
      window.addEventListener("blur", autoPause);
      document.addEventListener("visibilitychange", () => {
        if (document.hidden) autoPause();
      });

      this.rebuildBrickSprites();
      this.syncDynamicSprites(0);
      this.syncTelemetry(0);
      this.syncOverlay(true);
      this.syncHud();
    }

    pushLog(msg, colorCss = theme.accentAlt.css) {
      this.logText = msg.slice(0, 56);
      this.logColor = colorCss;
      this.logFlashMs = 680;
      this.breachLogText.setText(`> BREACH_LOG: ${this.logText}`).setColor(colorCss).setAlpha(1);
    }

    emitSparks(x, y, colorInt, count = 8, keys = null) {
      HA.ascii.emitSparks(this.sparkEmitter, {
        x,
        y,
        angleMin: 0,
        angleMax: 360,
        speedMin: 80,
        speedMax: 230,
        colorInt,
        count,
        keys: keys || ["fx:star", "fx:plus", "fx:cross", "fx:dot", "fx:chunk", "fx:shade"],
        reducedMotion: theme.reducedMotion,
      });
    }

    spawnEmpRing(x, y) {
      const sp = this.empPool[this.empCursor];
      this.empCursor = (this.empCursor + 1) % this.empPool.length;
      this.tweens.killTweensOf(sp);
      const s0 = theme.reducedMotion ? 0.85 : 0.28;
      const s1 = theme.reducedMotion ? 1.05 : 1.38;
      const dur = theme.reducedMotion ? 180 : 320;
      sp.setPosition(x, y).setDisplaySize(140 * s0, 140 * s0).setAlpha(0.96);
      this.tweens.add({
        targets: sp,
        displayWidth: 140 * s1,
        displayHeight: 140 * s1,
        alpha: 0,
        duration: dur,
        ease: "Cubic.easeOut",
      });
    }

    spawnPopup(x, y, text, colorCss, fontSize = "13px", maxLife = 620) {
      const slot = this.popupPool.find((p) => !p.active) || this.popupPool[0];
      slot.active = true;
      slot.life = 0;
      slot.maxLife = maxLife;
      slot.vy = -46;
      slot.txt
        .setText(text)
        .setColor(colorCss)
        .setFontSize(fontSize)
        .setPosition(x, y)
        .setAlpha(1)
        .setVisible(true);
    }

    clearDynamicSprites() {
      for (const sp of this.ballSprites.values()) sp.destroy();
      this.ballSprites.clear();
      for (const trail of this.ballTrails.values()) {
        for (const sp of trail.sprites) sp.destroy();
      }
      this.ballTrails.clear();
      for (const sp of this.capsuleSprites.values()) sp.destroy();
      this.capsuleSprites.clear();
      for (const sp of this.laserSprites.values()) sp.destroy();
      this.laserSprites.clear();
    }

    rebuildBrickSprites() {
      for (const sp of this.brickSprites.values()) sp.destroy();
      this.brickSprites.clear();
      this.clearDynamicSprites();

      for (const b of this.state.bricks) {
        if (!b.alive) continue;
        const cx = b.x + b.w * 0.5;
        const cy = b.y + b.h * 0.5;
        const sp = this.add.image(cx, cy, brickTextureKey(b)).setDisplaySize(b.w, b.h).setDepth(3);
        if (!theme.reducedMotion && this.state.phase === "ready") {
          sp.setAlpha(0);
          this.tweens.add({
            targets: sp,
            alpha: 1,
            duration: 140,
            delay: b.row * 22,
            ease: "Quad.easeOut",
          });
        }
        this.brickSprites.set(b.id, sp);
      }
    }

    startStageRun(stageNum = 1) {
      Logic.startNewGame(this.state, stageNum);
      this.rebuildBrickSprites();
      shell.setKeys(PLAY_KEYS);
      this.pushLog(`BREACH INITIATED :: NODE ${String(this.state.stageNumber).padStart(2, "0")}`, theme.accentAlt.css);
      this.syncOverlay(true);
      this.syncHud();
      audio.uiTick();
    }

    continueCurrentStage() {
      Logic.continueStage(this.state);
      this.rebuildBrickSprites();
      shell.setKeys(PLAY_KEYS);
      this.pushLog(`CHECKPOINT RESTORED :: NODE ${String(this.state.stageNumber).padStart(2, "0")}`, theme.ok.css);
      this.syncOverlay(true);
      this.syncHud();
      audio.uiTick();
    }

    handleEvents(events) {
      for (const ev of events) {
        switch (ev.type) {
          case "launch":
            audio.launch();
            this.pushLog("PAYLOAD LAUNCHED // SCANNING ICE", theme.accentAlt.css);
            break;

          case "ball_caught":
            sfx.magnetCatch();
            this.paddleFlashMs = 70;
            this.pushLog("PACKET PINNED :: AIM & PRESS SPACE", theme.accent.css);
            break;

          case "ball_released":
            audio.launch();
            break;

          case "wall_hit":
            audio.wallHit();
            this.emitSparks(ev.x, ev.y, theme.border.int, 3, ["fx:dot", "fx:plus"]);
            break;

          case "paddle_hit":
            audio.paddleHit(ev.offset);
            this.paddleFlashMs = 75;
            this.paddleRecoilY = theme.reducedMotion ? 0 : 2.5;
            this.emitSparks(ev.x, ev.y, theme.accentAlt.int, 4, ["fx:dot", "fx:plus"]);
            break;

          case "laser_fire":
            sfx.laserFire();
            this.muzzleFlashMs = 55;
            break;

          case "steel_hit": {
            audio.steelHit();
            this.emitSparks(ev.x, ev.y, theme.accentAlt.int, 5, ["fx:slash", "fx:bslash", "fx:dot"]);
            const sp = this.brickSprites.get(ev.brickId);
            if (sp && sp.active) {
              sp.setTexture("brick:S:clang");
              this.time.delayedCall(65, () => {
                if (sp.active) sp.setTexture("brick:S");
              });
            }
            break;
          }

          case "brick_crack": {
            audio.brickCrack();
            const col = roleColor(ev.role);
            this.emitSparks(ev.x, ev.y, col.int, 6, ["fx:chunk", "fx:dot", "fx:plus"]);
            const sp = this.brickSprites.get(ev.brickId);
            const brick = this.state.bricks.find((b) => b.id === ev.brickId);
            if (sp && sp.active && brick) {
              sp.setTexture("brick:flash");
              this.time.delayedCall(45, () => {
                if (sp.active && brick.alive) sp.setTexture(brickTextureKey(brick));
              });
            }
            if (ev.points > 0) this.spawnPopup(ev.x, ev.y, `+${ev.points}`, col.css, "12px");
            break;
          }

          case "brick_break": {
            if (ev.kind === "V") {
              sfx.vaultBreak();
              this.pushLog(`0x${(ev.brickId * 17 + 160).toString(16).toUpperCase()} VAULT DECRYPTED // DROP READY`, theme.ok.css);
            } else if (!ev.fromBlast) {
              audio.brickBreak(ev.tier, ev.combo);
            }
            const col = roleColor(ev.role);
            this.emitSparks(ev.x, ev.y, col.int, ev.fromBlast ? 7 : 9 + ev.tier);
            const sp = this.brickSprites.get(ev.brickId);
            if (sp && sp.active) {
              sp.setTexture("brick:flash");
              this.time.delayedCall(40, () => {
                if (sp.active) sp.destroy();
              });
              this.brickSprites.delete(ev.brickId);
            }
            if (ev.tier >= 4 && !theme.reducedMotion && !ev.fromBlast) {
              this.hitStopMs = 24;
              this.cameras.main.shake(90, 0.003);
            }
            const label = ev.mult > 1 ? `+${ev.points} ×${ev.mult}` : `+${ev.points}`;
            this.spawnPopup(ev.x, ev.y, label, col.css, ev.mult >= 3 ? "14px" : "12px");
            break;
          }

          case "bomb_explode":
            sfx.bombExplode();
            this.spawnEmpRing(ev.x, ev.y);
            HA.fx.spawnRing(this, ev.x, ev.y, theme.warn.int, { startR: 12, endR: 96, duration: 280, theme });
            this.emitSparks(ev.x, ev.y, theme.danger.int, 16, ["fx:cross", "fx:star", "fx:plus", "fx:chunk"]);
            this.emitSparks(ev.x, ev.y, theme.warn.int, 8, ["fx:star", "fx:plus"]);
            if (!theme.reducedMotion) {
              this.hitStopMs = 40;
              HA.fx.cameraShake(this, 140, 0.0055, theme);
              HA.fx.cameraPunch(this, 1.022, 130, theme);
              HA.fx.cameraFlash(this, theme.danger, 85, theme);
            }
            this.pushLog(`EMP LOGIC-BOMB DETONATED @ [${ev.row},${ev.col}]`, theme.danger.css);
            this.spawnPopup(ev.x, ev.y - 12, "EMP BLAST!", theme.warn.css, "15px", 760);
            break;

          case "capsule_collect": {
            sfx.capsuleCollect();
            const col = roleColor(ev.role);
            this.emitSparks(ev.x, ev.y, col.int, 10, ["fx:star", "fx:plus", "fx:dot"]);
            const tag = ev.code === "FRK" ? `FORK ×${ev.ballCount}` : ev.refreshed ? `${ev.label} ++` : ev.label;
            this.spawnPopup(ev.x, ev.y - 14, `${tag} +${ev.points}`, col.css, "13px", 760);
            const logCmd =
              ev.code === "FRK"
                ? `sudo ./fork_bomb --threads=${ev.ballCount}`
                : ev.code === "LSR"
                  ? "port_scanner --twin-lasers ARMED"
                  : ev.code === "EXP"
                    ? "buffer_expand --paddle=150px"
                    : ev.code === "PIN"
                      ? "packet_pin --magnet-catch ON"
                      : ev.code === "SU"
                        ? "sudo su --root-pierce ACTIVE"
                        : "clock_throttle --speed=0.75x";
            this.pushLog(logCmd, col.css);
            break;
          }

          case "overclock_trigger":
            sfx.overclock();
            this.pushLog(`OVERCLOCK SURGE :: COMBO ×${ev.combo} ROOT PIERCE`, theme.warn.css);
            this.spawnPopup(C.WIDTH * 0.5, 360, `◆ OVERCLOCK ×${ev.combo} · ROOT PIERCE! ◆`, theme.warn.css, "16px", 960);
            break;

          case "life_lost":
            audio.lifeLost();
            if (!theme.reducedMotion) this.cameras.main.shake(150, 0.005);
            this.pushLog(`PACKET DROPPED :: ${ev.lives} THREADS REMAINING`, theme.danger.css);
            break;

          case "stage_clear":
            audio.stageClear();
            HA.storage.setBest("breakout", this.state.best);
            saveUnlockedStage(this.state.unlockedStage);
            this.pushLog(`ACCESS GRANTED :: NODE ${String(ev.stageNumber).padStart(2, "0")} OWNED`, theme.ok.css);
            break;

          case "game_over":
            audio.gameOver();
            HA.storage.setBest("breakout", this.state.best);
            saveUnlockedStage(this.state.unlockedStage);
            this.pushLog(`TRACE DETECTED :: CHECKPOINT SAVED @ NODE ${String(ev.stageNumber).padStart(2, "0")}`, theme.danger.css);
            break;

          default:
            break;
        }
      }
    }

    syncTelemetry(time) {
      const s = this.state;
      // 1. Top-left ICE Integrity bar
      const total = Math.max(1, s.totalBreakable);
      const pct = Math.max(0, Math.min(100, Math.round((s.remaining / total) * 100)));
      const filled = Math.round((pct / 100) * 10);
      const iceStr = `ICE [${"█".repeat(filled)}${"░".repeat(10 - filled)}] ${String(pct).padStart(3, " ")}%`;
      const iceCol = pct > 50 ? theme.accent.css : pct > 20 ? theme.warn.css : theme.ok.css;
      const iceKey = `${iceStr}|${iceCol}`;
      if (iceKey !== this.lastIceStr) {
        this.lastIceStr = iceKey;
        this.iceMeterText.setText(iceStr).setColor(iceCol);
      }

      // 2. Bottom Exploit Chips Tray
      const activeChips = [];
      const specs = [
        ["EXP", "EXP", 14, theme.ok.css],
        ["LSR", "LSR", 12, theme.danger.css],
        ["PIN", "PIN", 14, theme.accent.css],
        ["SU", "$SU", 8, theme.warn.css],
        ["SLW", "SLW", 10, theme.info.css],
      ];
      for (const [k, label, maxDur, col] of specs) {
        const rem = s.effects[k];
        if (rem > 0) {
          const sec = Math.ceil(rem);
          const bars = Math.max(1, Math.min(4, Math.ceil((rem / maxDur) * 4)));
          const lowFlash = rem < 3.0 && !theme.reducedMotion && Math.floor(time / 220) % 2 === 1;
          activeChips.push({
            text: `[${label} ${String(sec).padStart(2, "0")}s ${"▓".repeat(bars)}${"░".repeat(4 - bars)}]`,
            color: lowFlash ? theme.muted.css : col,
          });
        }
      }
      if (s.overclockTimer > 0) {
        activeChips.push({
          text: `[ROOT ${String(Math.ceil(s.overclockTimer)).padStart(2, "0")}s]`,
          color: theme.warn.css,
        });
      }

      const chipsKey = activeChips.map((c) => `${c.text}@${c.color}`).join("|");
      if (chipsKey !== this.lastChipsKey) {
        this.lastChipsKey = chipsKey;
        if (activeChips.length === 0) {
          this.exploitChipTexts[0]
            .setPosition(104, 565)
            .setText("[ STANDBY · BREACH #◆# VAULTS FOR EXPLOITS ]")
            .setColor(theme.muted.css)
            .setAlpha(0.68)
            .setVisible(true);
          for (let i = 1; i < this.exploitChipTexts.length; i += 1) {
            this.exploitChipTexts[i].setVisible(false);
          }
        } else {
          let cursorX = 104;
          for (let i = 0; i < this.exploitChipTexts.length; i += 1) {
            const node = this.exploitChipTexts[i];
            if (i < activeChips.length) {
              node.setPosition(cursorX, 565).setText(activeChips[i].text).setColor(activeChips[i].color).setAlpha(1).setVisible(true);
              cursorX += node.width + 10;
            } else {
              node.setVisible(false);
            }
          }
        }
      }

      // 3. Bottom-right Threads count
      const tCount = s.balls.length;
      const tStr = `THREADS: ${String(tCount).padStart(2, "0")}`;
      if (tStr !== this.lastThreadsStr) {
        this.lastThreadsStr = tStr;
        this.threadsText.setText(tStr).setColor(tCount >= 2 ? theme.accentAlt.css : theme.muted.css);
      }
    }

    syncDynamicSprites(time) {
      const s = this.state;

      // 1. Animate B (Logic-Bomb) & V (Encrypted Vault) bricks
      if (!theme.reducedMotion) {
        const bFrame = Math.floor(time / 280) % 2 === 0 ? "a" : "b";
        const vFrame = Math.floor(time / 400) % 2 === 0 ? "a" : "b";
        for (const b of s.bricks) {
          if (!b.alive) continue;
          if (b.kind === "B" || b.kind === "V") {
            const sp = this.brickSprites.get(b.id);
            if (sp && sp.active && sp.texture.key !== "brick:flash") {
              const targetKey = brickTextureKey(b, bFrame, vFrame);
              if (sp.texture.key !== targetKey) sp.setTexture(targetKey);
            }
          }
        }
      }

      // 2. Paddle variant (base / laser / catch / both + hit)
      const hasLaser = s.effects.LSR > 0;
      const hasCatch = s.effects.PIN > 0;
      const mode = hasLaser && hasCatch ? "both" : hasLaser ? "laser" : hasCatch ? "catch" : "base";
      const pKey = `paddle:${s.paddle.tier}:${mode}${this.paddleFlashMs > 0 ? ":hit" : ""}`;
      if (this.paddleSprite.texture.key !== pKey) this.paddleSprite.setTexture(pKey);
      this.paddleSprite.setDisplaySize(s.paddle.w, PADDLE_TEX_H).setPosition(s.paddle.x, s.paddle.y + this.paddleRecoilY);

      if (this.muzzleFlashMs > 0) {
        const off = Math.max(14, s.paddle.w * 0.5 - 12);
        this.muzzleLeft.setPosition(s.paddle.x - off, s.paddle.y - 14).setVisible(true);
        this.muzzleRight.setPosition(s.paddle.x + off, s.paddle.y - 14).setVisible(true);
      } else {
        this.muzzleLeft.setVisible(false);
        this.muzzleRight.setVisible(false);
      }

      // 3. Multi-Ball sprites + per-ball trails
      const pierce = Logic.isRootPierceActive(s);
      const slowed = s.effects.SLW > 0;
      const overdrive = s.combo >= 6 && !pierce;
      const seenBalls = new Set();

      for (const b of s.balls) {
        seenBalls.add(b.id);
        const bKey = pierce ? "ball:pierce" : overdrive ? "ball:overdrive" : "ball:core";
        const bSize = pierce || overdrive ? 26 : 24;
        let sp = this.ballSprites.get(b.id);
        if (!sp) {
          sp = this.add.image(b.x, b.y, bKey).setDisplaySize(bSize, bSize).setDepth(7);
          this.ballSprites.set(b.id, sp);
        } else if (sp.texture.key !== bKey) {
          sp.setTexture(bKey);
        }
        sp.setDisplaySize(bSize, bSize).setPosition(b.x, b.y);

        // Per-ball 5-node trail
        let trail = this.ballTrails.get(b.id);
        if (!trail) {
          const scales = [1.0, 0.9, 0.8, 0.72, 0.65];
          const alphas = [0.7, 0.52, 0.36, 0.22, 0.12];
          const sprites = [];
          for (let i = 0; i < 5; i += 1) {
            sprites.push(
              this.add
                .image(-100, -100, `trail:${i}`)
                .setDisplaySize(16 * scales[i], 16 * scales[i])
                .setAlpha(alphas[i])
                .setDepth(4)
                .setVisible(false)
            );
          }
          trail = { sprites, points: [] };
          this.ballTrails.set(b.id, trail);
        }

        if (s.phase === "playing" && !b.caught) {
          trail.points.unshift({ x: b.x, y: b.y });
          if (trail.points.length > 10) trail.points.pop();
          const offsets = [1, 3, 5, 7, 9];
          const headTint = pierce ? theme.warn.int : slowed ? theme.info.int : overdrive ? theme.danger.int : theme.accentAlt.int;
          const tailTint = pierce ? theme.danger.int : slowed ? theme.info.int : theme.accent.int;
          for (let i = 0; i < 5; i += 1) {
            const pt = trail.points[offsets[i]];
            if (pt) {
              trail.sprites[i].setPosition(pt.x, pt.y).setTint(i < 2 ? headTint : tailTint).setVisible(true);
            } else {
              trail.sprites[i].setVisible(false);
            }
          }
        } else {
          trail.points.length = 0;
          for (const tsp of trail.sprites) tsp.setVisible(false);
        }
      }
      for (const [id, sp] of this.ballSprites.entries()) {
        if (!seenBalls.has(id)) {
          sp.destroy();
          this.ballSprites.delete(id);
          const tr = this.ballTrails.get(id);
          if (tr) {
            for (const tsp of tr.sprites) tsp.destroy();
            this.ballTrails.delete(id);
          }
        }
      }

      // 4. Falling Exploit Capsules
      const seenCaps = new Set();
      for (const cap of s.capsules) {
        seenCaps.add(cap.id);
        let sp = this.capsuleSprites.get(cap.id);
        if (!sp) {
          sp = this.add.image(cap.x, cap.y, `cap:${cap.code}`).setDisplaySize(C.CAPSULE_W, C.CAPSULE_H).setDepth(8);
          this.capsuleSprites.set(cap.id, sp);
        }
        const bob = theme.reducedMotion ? 1 : 1 + 0.03 * Math.sin(time * 0.012 + cap.id);
        sp.setPosition(cap.x, cap.y).setDisplaySize(C.CAPSULE_W * bob, C.CAPSULE_H);
      }
      for (const [id, sp] of this.capsuleSprites.entries()) {
        if (!seenCaps.has(id)) {
          sp.destroy();
          this.capsuleSprites.delete(id);
        }
      }

      // 5. Twin Laser Bolts
      const seenLasers = new Set();
      for (const bolt of s.lasers) {
        seenLasers.add(bolt.id);
        let sp = this.laserSprites.get(bolt.id);
        if (!sp) {
          sp = this.add.image(bolt.x, bolt.y, "fx:laser_bolt").setDisplaySize(C.LASER_W, C.LASER_H).setDepth(7);
          this.laserSprites.set(bolt.id, sp);
        }
        sp.setPosition(bolt.x, bolt.y);
      }
      for (const [id, sp] of this.laserSprites.entries()) {
        if (!seenLasers.has(id)) {
          sp.destroy();
          this.laserSprites.delete(id);
        }
      }

      // 6. Ready-state launch aim & charge strip
      if (s.phase === "ready" && s.balls[0]) {
        const theta = Logic.launchAngleRad(s.aimBias);
        const dirX = Math.sin(theta);
        const dirY = -Math.cos(theta);
        const dists = [22, 42, 62];
        for (let i = 0; i < this.aimNodes.length; i += 1) {
          this.aimNodes[i].setPosition(s.balls[0].x + dirX * dists[i], s.balls[0].y + dirY * dists[i]).setVisible(true);
        }
        const cFrame = theme.reducedMotion ? 1 : Math.floor(this.chargeTimer / 180) % 3;
        this.chargeStrip.setTexture(`charge:${cFrame}`).setPosition(s.paddle.x, s.paddle.y + 18).setVisible(true);
      } else {
        for (const n of this.aimNodes) n.setVisible(false);
        this.chargeStrip.setVisible(false);
      }

      // 7. Danger floor tension pulse
      const ballLow = s.phase === "playing" && s.balls.some((b) => !b.caught && b.vy > 0 && b.y > 430);
      const targetAlpha = ballLow ? 0.94 : 0.34;
      this.dangerFloor.alpha += (targetAlpha - this.dangerFloor.alpha) * 0.16;
    }

    syncHud() {
      const s = this.state;
      const mult = Logic.comboMultiplier(s.combo, s.overclockTimer > 0);
      const livesStr = s.lives > 0 ? "♥".repeat(s.lives) : "×";
      shell.setHud({
        stage: Logic.stageLabel(s),
        values: {
          score: String(s.score).padStart(6, "0"),
          best: String(s.best).padStart(6, "0"),
          combo: `×${mult}`,
        },
        tones: {
          score: "",
          best: s.isNewBest ? "ok" : "accent",
          combo: s.overclockTimer > 0 ? "warn" : mult >= 4 ? "danger" : mult >= 2 ? "warn" : "",
        },
        livesText: livesStr,
        livesLow: s.lives <= 1 && s.phase !== "title",
        muted: audio.isMuted(),
        phase: s.phase,
      });
    }

    buildStartNodeOptions(unlocked) {
      const maxBase = Math.min(5, unlocked);
      const nodes = [];
      for (let i = 1; i <= maxBase; i += 1) nodes.push(i);
      if (unlocked > 5) nodes.push(unlocked);
      return nodes;
    }

    syncOverlay(force = false) {
      const s = this.state;
      const unlocked = Math.max(loadUnlockedStage(), s.unlockedStage);
      this.selectedStartNode = Math.max(1, Math.min(unlocked, this.selectedStartNode));
      const key = `${s.phase}:${s.stageNumber}:${s.score}:${this.selectedStartNode}:${unlocked}`;
      if (!force && key === this.lastOverlayKey) return;
      this.lastOverlayKey = key;

      if (s.phase === "ready" || s.phase === "playing") {
        shell.hideOverlay();
        return;
      }

      if (s.phase === "title") {
        shell.setKeys(TITLE_KEYS);
        const nodeChoices = this.buildStartNodeOptions(unlocked);
        shell.showOverlay({
          badge: "HAYATO // ICE-BREACH 01",
          asciiArt: TITLE_ASCII,
          subtitle: "Breach 5 mainframe ICE nodes. Detonate Logic-Bombs, crack Vaults, and deploy exploits.",
          configRows:
            nodeChoices.length > 1
              ? [
                  {
                    label: "START NODE",
                    focused: true,
                    options: nodeChoices.map((n) => ({
                      label: String(n).padStart(2, "0"),
                      active: this.selectedStartNode === n,
                      onClick: () => {
                        this.selectedStartNode = n;
                        audio.uiTick();
                        this.syncOverlay(true);
                      },
                    })),
                  },
                ]
              : [],
          stats: [
            ["HIGH SCORE", String(s.best).padStart(6, "0"), "accent"],
            ["TARGET NODE", Logic.stageNameForNumber(this.selectedStartNode), "ok"],
            ["EXPLOITS", "FRK · EXP · LSR · PIN · $SU · SLW", "warn"],
          ],
          actions: [
            {
              key: "SPACE",
              label: `Breach Node ${String(this.selectedStartNode).padStart(2, "0")}`,
              primary: true,
              onClick: () => this.startStageRun(this.selectedStartNode),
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
          badge: "INTRUSION SUSPENDED",
          title: "PAUSED",
          stats: [
            ["NODE", Logic.stageLabel(s), ""],
            ["SCORE", String(s.score).padStart(6, "0"), "ok"],
            ["BEST", String(s.best).padStart(6, "0"), "accent"],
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
              key: "",
              label: `Retry Node ${String(s.stageNumber).padStart(2, "0")}`,
              onClick: () => this.continueCurrentStage(),
            },
            {
              key: "R",
              label: "Stage 01",
              onClick: () => this.startStageRun(1),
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
        const nextStage = s.stageNumber + 1;
        const willExtraLife = (s.stageIndex + 1) % Logic.STAGES.length === 0 && s.lives < C.MAX_LIVES;
        shell.showOverlay({
          badge: `ACCESS GRANTED // NODE ${String(s.stageNumber).padStart(2, "0")} OWNED`,
          title: `NODE ${String(s.stageNumber).padStart(2, "0")} BREACHED`,
          subtitle: `Firewall neutralized. Next target: ${Logic.stageNameForNumber(nextStage)}.`,
          stats: [
            ["ZERO-DAY BONUS", `+${s.stageBonus}`, "ok"],
            ["SCORE", String(s.score).padStart(6, "0"), "accent"],
            ["MAX COMBO", `×${Logic.comboMultiplier(s.maxCombo)} (${s.maxCombo} HITS)`, "warn"],
            ["LIVES", willExtraLife ? `${s.lives} (+1 LOOP BONUS)` : String(s.lives), "ok"],
          ],
          actions: [
            {
              key: "SPACE",
              label: "Next Node",
              primary: true,
              onClick: () => {
                Logic.advanceStage(s);
                this.rebuildBrickSprites();
                this.pushLog(`BREACH INITIATED :: NODE ${String(s.stageNumber).padStart(2, "0")}`, theme.accentAlt.css);
                this.syncOverlay(true);
                this.syncHud();
                audio.uiTick();
              },
            },
          ],
        });
        return;
      }

      if (s.phase === "game_over") {
        const nodePad = String(s.stageNumber).padStart(2, "0");
        shell.showOverlay({
          badge: s.isNewBest ? "◆ NEW HIGH SCORE" : "CONNECTION TERMINATED",
          title: "TRACE DETECTED",
          subtitle:
            s.stageNumber > 1
              ? `Checkpoint locked at Node ${nodePad} (${String(s.stageStartScore).padStart(6, "0")} pts). Continue or reset to Node 01.`
              : "All threads lost. Breach again or return to library.",
          stats: [
            ["FINAL SCORE", String(s.score).padStart(6, "0"), s.isNewBest ? "ok" : "warn"],
            ["BEST SCORE", String(s.best).padStart(6, "0"), "accent"],
            ["NODE REACHED", Logic.stageLabel(s), ""],
            ["MAX COMBO", `${s.maxCombo} HITS`, "warn"],
          ],
          actions: [
            {
              key: "SPACE",
              label: s.stageNumber > 1 ? `Continue Node ${nodePad}` : "Play Again",
              primary: true,
              onClick: () => this.continueCurrentStage(),
            },
            ...(s.stageNumber > 1
              ? [
                  {
                    key: "R",
                    label: "Stage 01",
                    onClick: () => this.startStageRun(1),
                  },
                ]
              : []),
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

      // Title screen start-node selection
      if (phase === "title") {
        if (j.escape) {
          HA.quitToLibrary(shell);
          return;
        }
        if (j.left || j.right) {
          const choices = this.buildStartNodeOptions(Math.max(loadUnlockedStage(), this.state.unlockedStage));
          if (choices.length > 1) {
            const idx = Math.max(0, choices.indexOf(this.selectedStartNode));
            this.selectedStartNode = choices[(idx + (j.right ? 1 : -1) + choices.length) % choices.length];
            audio.uiTick();
            this.syncOverlay(true);
          }
        }
        if (j.action) {
          this.startStageRun(this.selectedStartNode);
        }
        return;
      }

      // Canonical Esc / P / R / Space lifecycle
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
        if (phase === "ready" || phase === "playing" || phase === "stage_clear") {
          Logic.pauseGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
          audio.uiTick();
          return;
        }
      }

      if (j.restart) {
        this.startStageRun(1);
        return;
      }

      const fireTap = j.action || j.pointerTap;
      if (fireTap) {
        if (phase === "paused") {
          Logic.resumeGame(this.state);
          this.syncOverlay(true);
          this.syncHud();
          audio.uiTick();
          return;
        }
        if (phase === "stage_clear") {
          Logic.advanceStage(this.state);
          this.rebuildBrickSprites();
          this.pushLog(`BREACH INITIATED :: NODE ${String(this.state.stageNumber).padStart(2, "0")}`, theme.accentAlt.css);
          this.syncOverlay(true);
          this.syncHud();
          audio.uiTick();
          return;
        }
        if (phase === "game_over") {
          this.continueCurrentStage();
          return;
        }
        if (phase === "ready") {
          const evs = Logic.launchBall(this.state, snap.axisX);
          this.handleEvents(evs);
          this.syncHud();
        } else if (phase === "playing") {
          if (this.state.balls.some((b) => b.caught)) {
            const evs = Logic.releaseCaughtBalls(this.state, snap.axisX);
            this.handleEvents(evs);
          } else if (this.state.effects.LSR > 0) {
            const evs = [];
            Logic.fireLasers(this.state, evs);
            if (evs.length > 0) this.handleEvents(evs);
          }
        }
      }

      // Tick floating popups & log flash even during hit-stop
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
          this.breachLogText.setColor(theme.muted.css).setAlpha(0.88);
        }
      }

      if (this.hitStopMs > 0) {
        this.hitStopMs = Math.max(0, this.hitStopMs - delta);
        return;
      }

      // Step deterministic simulation
      if (phase === "ready" || phase === "playing") {
        const events = Logic.step(this.state, snap, delta / 1000);
        if (events.length > 0) {
          this.handleEvents(events);
          this.syncOverlay();
          this.syncHud();
        }
      }

      // Paddle flash, muzzle flash, recoil & charge strip
      if (this.paddleFlashMs > 0) this.paddleFlashMs = Math.max(0, this.paddleFlashMs - delta);
      if (this.muzzleFlashMs > 0) this.muzzleFlashMs = Math.max(0, this.muzzleFlashMs - delta);
      if (this.paddleRecoilY > 0.05) this.paddleRecoilY *= 0.82;
      else this.paddleRecoilY = 0;
      this.chargeTimer += delta;

      this.syncDynamicSprites(time);
      this.syncTelemetry(time);
    }
  }

  HA.fontsReady(350).then(() => {
    const config = HA.createPhaserConfig({
      width: C.WIDTH,
      height: C.HEIGHT,
      parent: "ha-canvas-mount",
      scene: BreakoutScene,
      theme,
    });
    new Phaser.Game(config);
  });
})();
