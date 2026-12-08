/* Breakout — Phaser 3.90 Cyberdeck ASCII Renderer & Scene Controller
 *
 * Uses HayatoArcade (`_shared/hayato-arcade.js`) + BreakoutLogic (`logic.js`).
 * Pre-bakes all crisp DPR-aware ASCII/Unicode sprites into CanvasTextures on
 * boot so steady-state gameplay runs at a locked 60 FPS with zero text layout
 * allocations per frame and full 17-theme dark & light contrast safety.
 */
(() => {
  "use strict";

  const HA = window.HayatoArcade;
  const Logic = window.BreakoutLogic;
  const C = Logic.CONST;

  const TITLE_ASCII = [
    "╔══╗ ╔══╗ ╔═══ ╔══╗ ╦ ╔═ ╔══╗ ╦  ╦ ══╦══",
    "╠══╣ ╠═╦╝ ╠══  ╠══╣ ╠═╩╗ ║  ║ ║  ║   ║  ",
    "╚══╝ ╩ ╚═ ╚═══ ╩  ╩ ╩  ╩ ╚══╝ ╚══╝   ╩  ",
  ].join("\n");

  const theme = HA.resolveTheme();
  const audio = HA.createAudio();
  const input = HA.createInput(audio);

  const shell = HA.createShell({
    title: "BREAKOUT",
    kpis: [
      { id: "score", label: "SCORE", short: "SCR", initial: "000000", tone: "" },
      { id: "best", label: "BEST", short: "HI", initial: String(HA.storage.getBest("breakout")).padStart(6, "0"), tone: "accent" },
      { id: "combo", label: "COMBO", short: "×", initial: "×1", tone: "" },
    ],
    keys: [
      { key: "←/→ A/D", label: "Move" },
      { key: "Space", label: "Launch" },
      { key: "P", label: "Pause" },
      { key: "R", label: "Restart", optional: true },
      { key: "M", label: "Sound", optional: true },
    ],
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
      default:
        return theme.border;
    }
  }

  function brickTextureKey(brick) {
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
      default:
        return "brick:D";
    }
  }

  function bakeAllTextures(scene) {
    const { bakeCanvasTexture, stampGlyphRow, drawRoundedRect, bakeSparkBank } = HA.ascii;
    const W = C.BRICK_W;
    const H = C.BRICK_H;
    const blur = theme.glowBlur;

    const bakeBrick = (key, opts) => {
      bakeCanvasTexture(scene, key, W, H, (ctx) => {
        const role = opts.color;
        const fill = opts.fill || theme.fill(role);
        ctx.fillStyle = fill.css;
        drawRoundedRect(ctx, 1.5, 1.5, W - 3, H - 3, opts.radius || 0);
        ctx.fill();

        ctx.strokeStyle = opts.stroke ? opts.stroke.css : role.css;
        ctx.lineWidth = opts.lineWidth || 1.5;
        if (opts.dashed) {
          ctx.setLineDash([6, 4]);
        }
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

        const ink = opts.ink ? opts.ink.css : role.css;
        stampGlyphRow(ctx, opts.glyph, 10, H * 0.5 + 0.5, 10, 14, ink, 700, opts.glow ? role.css : null, opts.glow ? blur : 0);
      });
    };

    // 1. Six Brick Archetypes + Damaged & Clang States + Universal Hit Flash
    bakeBrick("brick:D", { color: theme.ok, glyph: "░░░░░", radius: 4, lineWidth: 1.2 });
    bakeBrick("brick:P", { color: theme.accent, glyph: "▒═◆═▒", radius: 0, lineWidth: 1.5 });
    bakeBrick("brick:F", { color: theme.accentAlt, glyph: "◀═◉═▶", radius: 0, lineWidth: 1.5, glow: true });
    bakeBrick("brick:A:2", { color: theme.warn, glyph: "▓███▓", radius: 0, lineWidth: 1.5, doubleBorder: true });
    bakeBrick("brick:A:1", { color: theme.warn, glyph: "░╲/╲░", radius: 0, lineWidth: 1.5, dashed: true });
    bakeBrick("brick:R:3", { color: theme.danger, glyph: "█▓◉▓█", radius: 0, lineWidth: 2.0, doubleBorder: true, glow: true });
    bakeBrick("brick:R:2", { color: theme.danger, glyph: "▓▒◎▒▓", radius: 0, lineWidth: 1.5, doubleBorder: true });
    bakeBrick("brick:R:1", { color: theme.danger, glyph: "░×○×░", radius: 0, lineWidth: 1.5, dashed: true });
    bakeBrick("brick:S", {
      color: theme.border,
      fill: theme.surfaceAlt,
      ink: theme.muted,
      glyph: "╬═╬═╬",
      lineWidth: 1.5,
      doubleBorder: true,
    });
    bakeBrick("brick:S:clang", {
      color: theme.ink,
      fill: theme.surfaceAlt,
      ink: theme.ink,
      glyph: "╬≡╬≡╬",
      lineWidth: 1.8,
      doubleBorder: true,
    });
    bakeCanvasTexture(scene, "brick:flash", W, H, (ctx) => {
      ctx.fillStyle = theme.ink.css;
      drawRoundedRect(ctx, 1, 1, W - 2, H - 2, 2);
      ctx.fill();
      stampGlyphRow(ctx, "▒▒▒▒▒", 10, H * 0.5 + 0.5, 10, 14, theme.bg.css, 800);
    });

    // 2. Three Cyberdeck Segmented ASCII Paddle Widths (Idle + Hit-Flash)
    const paddleSpecs = [
      { key: "sm", w: Logic.PADDLE_WIDTHS.sm, idle: "◀═[═◆═]═▶", hit: "◀═[≡◉≡]═▶" },
      { key: "md", w: Logic.PADDLE_WIDTHS.md, idle: "◀══[═◆═]══▶", hit: "◀══[≡◉≡]══▶" },
      { key: "lg", w: Logic.PADDLE_WIDTHS.lg, idle: "◀════[═◆═]════▶", hit: "◀════[≡◉≡]════▶" },
    ];
    for (const ps of paddleSpecs) {
      for (const isHit of [false, true]) {
        const texKey = isHit ? `paddle:${ps.key}:hit` : `paddle:${ps.key}`;
        const glyphs = Array.from(isHit ? ps.hit : ps.idle);
        const cellW = ps.w / glyphs.length;
        bakeCanvasTexture(scene, texKey, ps.w, C.PADDLE_H, (ctx) => {
          const chassis = isHit ? theme.mix(theme.surface, theme.accentAlt, 0.35) : theme.surface;
          ctx.fillStyle = chassis.css;
          drawRoundedRect(ctx, 0.5, 1, ps.w - 1, C.PADDLE_H - 2, 3);
          ctx.fill();

          ctx.strokeStyle = isHit ? theme.accentAlt.css : theme.border.css;
          ctx.lineWidth = 1.2;
          drawRoundedRect(ctx, 0.5, 1, ps.w - 1, C.PADDLE_H - 2, 3);
          ctx.stroke();

          // Top neon deflector rail
          ctx.strokeStyle = isHit ? theme.ink.css : theme.accent.css;
          ctx.lineWidth = 2;
          ctx.beginPath();
          ctx.moveTo(2, 2);
          ctx.lineTo(ps.w - 2, 2);
          ctx.stroke();

          ctx.font = `800 13px ${HA.FONT_STACK}`;
          for (let i = 0; i < glyphs.length; i += 1) {
            const ch = glyphs[i];
            let col = theme.accent.css;
            if (ch === "◀" || ch === "▶") col = theme.accentAlt.css;
            else if (ch === "[" || ch === "]" || isHit) col = theme.ink.css;
            else if (ch === "◆") col = theme.warn.css;
            ctx.fillStyle = col;
            ctx.fillText(ch, Math.round(i * cellW + cellW * 0.5), Math.round(C.PADDLE_H * 0.5 + 1));
          }
        });
      }
    }

    // 3. Docked Aim Reticle & Charge Strip
    const aimSpecs = [
      ["aim:dot", "·", 14],
      ["aim:colon", ":", 13],
      ["aim:tip", "▲", 11],
    ];
    for (const [key, ch, px] of aimSpecs) {
      bakeCanvasTexture(scene, key, 16, 16, (ctx) => {
        ctx.font = `700 ${px}px ${HA.FONT_STACK}`;
        ctx.fillStyle = theme.accentAlt.css;
        ctx.fillText(ch, 8, 8.5);
      });
    }

    const chargeSpecs = [
      ["charge:1", "[▓░░]", theme.ok],
      ["charge:2", "[▓▓░]", theme.accentAlt],
      ["charge:3", "[███]", theme.warn],
    ];
    for (const [key, txt, col] of chargeSpecs) {
      bakeCanvasTexture(scene, key, 54, 14, (ctx) => {
        stampGlyphRow(ctx, txt, 2, 7.5, 10, 11, col.css, 700);
      });
    }

    // 4. Ball Core, Overdrive Core & 5-Node Fading ASCII Trail
    bakeCanvasTexture(scene, "ball:core", 24, 24, (ctx) => {
      if (!theme.isLight) {
        ctx.fillStyle = theme.accentAlt.css;
        ctx.globalAlpha = 0.28;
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

    bakeCanvasTexture(scene, "ball:overdrive", 26, 26, (ctx) => {
      ctx.strokeStyle = theme.danger.css;
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.moveTo(13, 2);
      ctx.lineTo(24, 13);
      ctx.lineTo(13, 24);
      ctx.lineTo(2, 13);
      ctx.closePath();
      ctx.stroke();
      ctx.font = `800 16px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.warn.css;
      ctx.fillText("●", 13, 13.5);
    });

    const trailSpecs = [
      ["trail:0", "○", 13, theme.accentAlt],
      ["trail:1", ":", 13, theme.accent],
      ["trail:2", "·", 14, theme.accent],
      ["trail:3", "·", 12, theme.muted],
      ["trail:4", ".", 12, theme.muted],
    ];
    for (const [key, ch, px, col] of trailSpecs) {
      bakeCanvasTexture(scene, key, 16, 16, (ctx) => {
        ctx.font = `700 ${px}px ${HA.FONT_STACK}`;
        ctx.fillStyle = col.css;
        ctx.fillText(ch, 8, 8.5);
      });
    }

    // 5. Cached Playfield Frame + Dot Matrix Lattice (1 quad per frame!)
    bakeCanvasTexture(scene, "bg:playfield", C.WIDTH, C.HEIGHT, (ctx) => {
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(0, 0, C.WIDTH, C.HEIGHT);

      // Faint dot-matrix lattice
      ctx.fillStyle = theme.gridDot.css;
      for (let y = 36; y < C.DANGER_Y - 8; y += 20) {
        for (let x = C.WALL_LEFT + 14; x < C.WALL_RIGHT - 10; x += 20) {
          ctx.fillRect(x, y, 2, 2);
        }
      }

      // Outer Cyberdeck chassis border
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      drawRoundedRect(ctx, 10, 8, C.WIDTH - 20, C.HEIGHT - 16, 6);
      ctx.stroke();

      // Corner rivets
      ctx.font = `700 10px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("◆", 20, 18);
      ctx.fillText("◆", C.WIDTH - 20, 18);
      ctx.fillText("◆", 20, C.HEIGHT - 18);
      ctx.fillText("◆", C.WIDTH - 20, C.HEIGHT - 18);

      // Top ceiling rail & double side walls
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.moveTo(C.WALL_LEFT, C.WALL_TOP);
      ctx.lineTo(C.WALL_RIGHT, C.WALL_TOP);
      ctx.stroke();

      for (const wallX of [C.WALL_LEFT, C.WALL_RIGHT]) {
        const outerX = wallX === C.WALL_LEFT ? wallX - 4 : wallX + 4;
        ctx.strokeStyle = theme.border.css;
        ctx.lineWidth = 1.2;
        ctx.beginPath();
        ctx.moveTo(wallX, C.WALL_TOP);
        ctx.lineTo(wallX, C.DANGER_Y);
        ctx.moveTo(outerX, C.WALL_TOP);
        ctx.lineTo(outerX, C.DANGER_Y);
        ctx.stroke();
      }

      // Vertical spatial bank-shot telemetry ticks
      ctx.strokeStyle = theme.accent.css;
      ctx.globalAlpha = 0.45;
      ctx.lineWidth = 1.5;
      for (let y = 90; y <= 474; y += 64) {
        ctx.beginPath();
        ctx.moveTo(C.WALL_LEFT, y);
        ctx.lineTo(C.WALL_LEFT + 7, y);
        ctx.moveTo(C.WALL_RIGHT, y);
        ctx.lineTo(C.WALL_RIGHT - 7, y);
        ctx.stroke();
      }
      ctx.globalAlpha = 1;
    });

    // 6. Dynamic Danger Floor Vector (boosts alpha when ball descends low)
    bakeCanvasTexture(scene, "fx:danger_floor", C.WALL_RIGHT - C.WALL_LEFT, 16, (ctx, w) => {
      const txt = "╌ ╌ ╌ ╌ ╌ ╌ ╌ ╌ ╌ ╌ ╌ [ LOSS VECTOR ] ╌ ╌ ╌ ╌ ╌ ╌ ╌ ╌ ╌ ╌ ╌";
      ctx.font = `700 12px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.danger.css;
      ctx.fillText(txt, w * 0.5, 8.5);
    });

    // 7. Reusable ASCII Spark Glyph Bank
    bakeSparkBank(scene);
  }

  class BreakoutScene extends Phaser.Scene {
    constructor() {
      super("BreakoutScene");
      this.state = Logic.createInitialState(HA.storage.getBest("breakout"));
      this.brickSprites = new Map();
      this.trailSprites = [];
      this.trailPoints = [];
      this.popupPool = [];
      this.aimNodes = [];
      this.hitStopMs = 0;
      this.paddleFlashMs = 0;
      this.paddleRecoilY = 0;
      this.chargeTimer = 0;
      this.lastOverlayPhase = "";
    }

    create() {
      activeScene = this;
      bakeAllTextures(this);

      // Cached playfield backdrop + dynamic danger floor
      this.add.image(C.WIDTH * 0.5, C.HEIGHT * 0.5, "bg:playfield").setDisplaySize(C.WIDTH, C.HEIGHT);
      this.dangerFloor = this.add
        .image(C.WIDTH * 0.5, C.DANGER_Y, "fx:danger_floor")
        .setDisplaySize(C.WALL_RIGHT - C.WALL_LEFT, 16)
        .setAlpha(0.38);

      // Ball ASCII comet trail (5 pooled sprites)
      const trailAlphas = [0.62, 0.46, 0.32, 0.2, 0.12];
      const trailScales = [0.92, 0.86, 0.8, 0.72, 0.65];
      for (let i = 0; i < 5; i += 1) {
        const sp = this.add
          .image(-100, -100, `trail:${i}`)
          .setDisplaySize(16 * trailScales[i], 16 * trailScales[i])
          .setAlpha(trailAlphas[i])
          .setDepth(4)
          .setVisible(false);
        this.trailSprites.push(sp);
      }

      // Docked aim vector + charge strip
      const aimKeys = ["aim:dot", "aim:colon", "aim:tip"];
      for (const k of aimKeys) {
        this.aimNodes.push(this.add.image(-100, -100, k).setDisplaySize(16, 16).setDepth(5).setVisible(false));
      }
      this.chargeSprite = this.add
        .image(-100, -100, "charge:1")
        .setDisplaySize(54, 14)
        .setDepth(5)
        .setVisible(false);

      // Paddle & Ball sprites
      this.paddleSprite = this.add
        .image(this.state.paddle.x, this.state.paddle.y, `paddle:${this.state.paddle.tier}`)
        .setDisplaySize(this.state.paddle.w, C.PADDLE_H)
        .setDepth(6);

      this.ballSprite = this.add
        .image(this.state.ball.x, this.state.ball.y, "ball:core")
        .setDisplaySize(24, 24)
        .setDepth(7);

      // Pre-allocated floating score popup pool (16 Text objects, zero mid-run allocation)
      for (let i = 0; i < 16; i += 1) {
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
        this.popupPool.push({ txt, active: false, life: 0, maxLife: 620, vy: -46 });
      }

      // Phaser 3.90 ParticleEmitter for tinted ASCII sparks
      this.sparkEmitter = this.add
        .particles(0, 0, "fx:star", {
          speed: { min: 85, max: 235 },
          angle: { min: 0, max: 360 },
          gravityY: theme.reducedMotion ? 0 : 230,
          lifespan: { min: 260, max: 480 },
          alpha: { start: 1, end: 0 },
          scale: { start: 0.6, end: 0.3 },
          emitting: false,
        })
        .setDepth(10);

      // Enable optional touchscreen / pointer horizontal drag on canvas
      if (this.game && this.game.canvas) {
        input.enablePointerX(this.game.canvas, C.WIDTH);
      }

      // Auto-pause on window blur or tab hidden
      const autoPause = () => {
        if (this.state.phase === "playing" || this.state.phase === "stage_clear") {
          Logic.pauseGame(this.state);
          this.syncOverlay();
          this.syncHud();
        }
      };
      window.addEventListener("blur", autoPause);
      document.addEventListener("visibilitychange", () => {
        if (document.hidden) autoPause();
      });

      this.rebuildBrickSprites();
      this.syncOverlay();
      this.syncHud();
    }

    rebuildBrickSprites() {
      for (const sp of this.brickSprites.values()) {
        sp.destroy();
      }
      this.brickSprites.clear();

      for (const b of this.state.bricks) {
        if (!b.alive) continue;
        const cx = b.x + b.w * 0.5;
        const cy = b.y + b.h * 0.5;
        const sp = this.add
          .image(cx, cy, brickTextureKey(b))
          .setDisplaySize(b.w, b.h)
          .setDepth(3);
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

    emitSparks(x, y, colorInt, count, keys) {
      const n = theme.reducedMotion ? Math.min(3, count) : count;
      const chosenKeys = keys || ["fx:star", "fx:plus", "fx:cross", "fx:dot", "fx:shade", "fx:chunk"];
      for (let i = 0; i < n; i += 1) {
        const key = chosenKeys[i % chosenKeys.length];
        this.sparkEmitter.setTexture(key);
        this.sparkEmitter.particleTint = colorInt;
        this.sparkEmitter.emitParticleAt(x, y, 1);
      }
    }

    spawnPopup(x, y, text, colorCss, big = false) {
      const slot = this.popupPool.find((p) => !p.active) || this.popupPool[0];
      slot.active = true;
      slot.life = 0;
      slot.maxLife = big ? 760 : 580;
      slot.vy = big ? -52 : -42;
      slot.txt
        .setText(text)
        .setColor(colorCss)
        .setFontSize(big ? "15px" : "13px")
        .setPosition(x, y)
        .setScale(big ? 1.15 : 1.0)
        .setAlpha(1)
        .setVisible(true);
    }

    clearTrail() {
      this.trailPoints.length = 0;
      for (const sp of this.trailSprites) {
        sp.setVisible(false);
      }
    }

    startFreshRun() {
      Logic.startNewGame(this.state);
      this.clearTrail();
      this.rebuildBrickSprites();
      this.syncOverlay();
      this.syncHud();
      audio.uiTick();
    }

    handleEvents(events) {
      for (const ev of events) {
        switch (ev.type) {
          case "launch":
            audio.launch();
            this.emitSparks(ev.x, ev.y, theme.accentAlt.int, 6, ["fx:dot", "fx:plus"]);
            break;

          case "wall_hit":
            audio.wallHit();
            this.emitSparks(ev.x, ev.y, theme.border.int, 3, ["fx:dot", "fx:plus"]);
            break;

          case "paddle_hit":
            audio.paddleHit(ev.offset);
            this.paddleFlashMs = 75;
            this.paddleRecoilY = theme.reducedMotion ? 0 : 2.5;
            this.emitSparks(ev.x, ev.y, theme.accentAlt.int, 5, ["fx:dot", "fx:plus"]);
            break;

          case "steel_hit": {
            audio.steelHit();
            const sp = this.brickSprites.get(ev.brickId);
            if (sp) {
              sp.setTexture("brick:S:clang");
              this.time.delayedCall(90, () => {
                if (sp.active) sp.setTexture("brick:S");
              });
            }
            this.emitSparks(ev.x, ev.y, theme.ink.int, 5, ["fx:star", "fx:slash", "fx:bslash"]);
            break;
          }

          case "brick_crack": {
            audio.brickCrack();
            const sp = this.brickSprites.get(ev.brickId);
            const brick = this.state.bricks.find((b) => b.id === ev.brickId);
            if (sp && brick) {
              sp.setTexture("brick:flash");
              this.time.delayedCall(60, () => {
                if (sp.active && brick.alive) sp.setTexture(brickTextureKey(brick));
              });
            }
            const col = roleColor(ev.role);
            this.emitSparks(ev.x, ev.y, col.int, 6, ["fx:star", "fx:slash", "fx:bslash", "fx:plus"]);
            this.spawnPopup(ev.x, ev.y - 6, ev.mult > 1 ? `CRACK +${ev.points}` : "CRACK", theme.warn.css);
            break;
          }

          case "brick_break": {
            audio.brickBreak(ev.tier, ev.combo);
            const sp = this.brickSprites.get(ev.brickId);
            if (sp) {
              sp.setTexture("brick:flash");
              this.time.delayedCall(45, () => {
                sp.destroy();
              });
              this.brickSprites.delete(ev.brickId);
            }
            if (!theme.reducedMotion) {
              this.hitStopMs = ev.tier >= 4 ? 26 : 14;
            }
            const col = roleColor(ev.role);
            this.emitSparks(ev.x, ev.y, col.int, ev.tier >= 4 ? 14 : 10);
            const label =
              ev.mult >= 4
                ? `◆ +${ev.points} ×${ev.mult}!`
                : ev.mult >= 2
                  ? `+${ev.points} ×${ev.mult}`
                  : `+${ev.points}`;
            const popColor = ev.mult >= 4 ? theme.danger.css : ev.mult >= 2 ? theme.accentAlt.css : col.css;
            this.spawnPopup(ev.x, ev.y - 6, label, popColor, ev.mult >= 4);
            break;
          }

          case "life_lost":
            audio.lifeLost();
            this.clearTrail();
            if (!theme.reducedMotion) {
              this.cameras.main.shake(180, 0.006);
            }
            break;

          case "stage_clear":
            audio.stageClear();
            HA.storage.setBest("breakout", this.state.best);
            this.clearTrail();
            break;

          case "game_over":
            audio.gameOver();
            HA.storage.setBest("breakout", this.state.best);
            this.clearTrail();
            if (!theme.reducedMotion) {
              this.cameras.main.shake(220, 0.008);
            }
            break;

          default:
            break;
        }
      }
    }

    syncHud() {
      const s = this.state;
      const mult = Logic.comboMultiplier(s.combo);
      const comboTone = mult >= 5 ? "danger" : mult >= 3 ? "warn" : mult >= 2 ? "accent" : "";
      const livesIcons = s.lives > 0 ? Array(s.lives).fill("◉").join(" ") : "—";

      shell.setHud({
        stage: Logic.stageLabel(s),
        values: {
          score: String(s.score).padStart(6, "0"),
          best: String(s.best).padStart(6, "0"),
          combo: `×${mult}`,
        },
        tones: {
          score: s.isNewBest ? "ok" : "",
          best: "accent",
          combo: comboTone,
        },
        livesText: livesIcons,
        livesLow: s.lives <= 1,
        muted: audio.isMuted(),
        phase: s.phase,
      });
    }

    syncOverlay() {
      const phase = this.state.phase;
      if (phase === this.lastOverlayPhase && (phase === "ready" || phase === "playing")) {
        return;
      }
      this.lastOverlayPhase = phase;

      if (phase === "ready" || phase === "playing") {
        shell.hideOverlay();
        return;
      }

      if (phase === "title") {
        shell.showOverlay({
          badge: "HAYATO // ARCADE-01",
          asciiArt: TITLE_ASCII,
          subtitle: "Break 5 Cyberdeck ASCII stages. Deflect off paddle edges to aim steep shots and chain combos.",
          stats: [
            ["HIGH SCORE", String(this.state.best).padStart(6, "0"), "accent"],
            ["STAGES", "05 + LOOPING", ""],
            ["CONTROLS", "←/→ · SPACE · P · ESC", ""],
          ],
          actions: [
            {
              key: "SPACE",
              label: "Play",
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

      if (phase === "paused") {
        shell.showOverlay({
          badge: "SYSTEM HALTED",
          title: "PAUSED",
          stats: [
            ["STAGE", Logic.stageLabel(this.state), ""],
            ["SCORE", String(this.state.score).padStart(6, "0"), "ok"],
            ["BEST", String(this.state.best).padStart(6, "0"), "accent"],
          ],
          actions: [
            {
              key: "SPACE",
              label: "Resume",
              primary: true,
              onClick: () => {
                Logic.resumeGame(this.state);
                this.syncOverlay();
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
              key: "ESC",
              label: "Library",
              onClick: () => HA.quitToLibrary(shell),
            },
          ],
        });
        return;
      }

      if (phase === "stage_clear") {
        shell.showOverlay({
          badge: "SECTOR BREACHED",
          title: `STAGE ${String(this.state.stageNumber).padStart(2, "0")} CLEAR`,
          subtitle: "All breakable blocks neutralized. Ball speed advances on the next sector.",
          stats: [
            ["CLEAR BONUS", `+${this.state.stageBonus}`, "ok"],
            ["SCORE", String(this.state.score).padStart(6, "0"), ""],
            ["MAX COMBO", `${this.state.maxCombo} HITS`, "warn"],
          ],
          actions: [
            {
              key: "SPACE",
              label: "Next Stage",
              primary: true,
              onClick: () => {
                Logic.advanceStage(this.state);
                this.clearTrail();
                this.rebuildBrickSprites();
                this.syncOverlay();
                this.syncHud();
                audio.uiTick();
              },
            },
          ],
        });
        return;
      }

      if (phase === "game_over") {
        shell.showOverlay({
          badge: this.state.isNewBest ? "★ NEW HIGH SCORE" : "SIGNAL LOST",
          title: "GAME OVER",
          stats: [
            ["FINAL SCORE", String(this.state.score).padStart(6, "0"), this.state.isNewBest ? "ok" : ""],
            ["BEST SCORE", String(this.state.best).padStart(6, "0"), "accent"],
            ["STAGE REACHED", Logic.stageLabel(this.state), ""],
            ["MAX COMBO", `${this.state.maxCombo} HITS`, "warn"],
          ],
          actions: [
            {
              key: "SPACE",
              label: "Play Again",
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
      }
    }

    update(_time, delta) {
      const snap = input.poll();
      const j = snap.justPressed;

      if (j.mute) {
        audio.toggleMute();
        this.syncHud();
      }

      // Canonical Esc / P / R / Space Phase Lifecycle
      const phase = this.state.phase;
      if (j.escape) {
        if (phase === "title" || phase === "paused" || phase === "game_over") {
          HA.quitToLibrary(shell);
          return;
        }
        Logic.pauseGame(this.state);
        this.syncOverlay();
        this.syncHud();
        return;
      }

      if (j.pause) {
        if (phase === "paused") {
          Logic.resumeGame(this.state);
          this.syncOverlay();
          this.syncHud();
          audio.uiTick();
          return;
        }
        if (phase === "ready" || phase === "playing" || phase === "stage_clear") {
          Logic.pauseGame(this.state);
          this.syncOverlay();
          this.syncHud();
          audio.uiTick();
          return;
        }
      }

      if (j.restart && phase !== "title") {
        this.startFreshRun();
        return;
      }

      if (j.action) {
        if (phase === "title" || phase === "game_over") {
          this.startFreshRun();
          return;
        }
        if (phase === "paused") {
          Logic.resumeGame(this.state);
          this.syncOverlay();
          this.syncHud();
          audio.uiTick();
          return;
        }
        if (phase === "stage_clear") {
          Logic.advanceStage(this.state);
          this.clearTrail();
          this.rebuildBrickSprites();
          this.syncOverlay();
          this.syncHud();
          audio.uiTick();
          return;
        }
        if (phase === "ready") {
          const evs = Logic.launchBall(this.state, snap.axisX);
          this.handleEvents(evs);
          this.syncHud();
        }
      }

      // Update floating popups even during hit-stop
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

      // Step deterministic simulation
      if (this.state.phase === "ready" || this.state.phase === "playing") {
        const events = Logic.step(this.state, snap, delta / 1000);
        if (events.length > 0) {
          this.handleEvents(events);
          this.syncOverlay();
          this.syncHud();
        }
      }

      // Sync paddle visual + hit flash + recoil
      if (this.paddleFlashMs > 0) {
        this.paddleFlashMs = Math.max(0, this.paddleFlashMs - delta);
      }
      if (this.paddleRecoilY > 0.05) {
        this.paddleRecoilY *= Math.pow(0.001, delta / 1000);
      } else {
        this.paddleRecoilY = 0;
      }
      const pKey = this.paddleFlashMs > 0 ? `paddle:${this.state.paddle.tier}:hit` : `paddle:${this.state.paddle.tier}`;
      if (this.paddleSprite.texture.key !== pKey) {
        this.paddleSprite.setTexture(pKey);
      }
      this.paddleSprite.setDisplaySize(this.state.paddle.w, C.PADDLE_H);
      this.paddleSprite.setPosition(this.state.paddle.x, this.state.paddle.y + this.paddleRecoilY);

      // Sync ball core & overdrive state
      const overdrive = Logic.comboMultiplier(this.state.combo) >= 5;
      const bKey = overdrive ? "ball:overdrive" : "ball:core";
      if (this.ballSprite.texture.key !== bKey) {
        this.ballSprite.setTexture(bKey).setDisplaySize(overdrive ? 26 : 24, overdrive ? 26 : 24);
      }
      this.ballSprite.setPosition(this.state.ball.x, this.state.ball.y);

      // Update comet trail while playing
      if (this.state.phase === "playing") {
        this.trailPoints.unshift({ x: this.state.ball.x, y: this.state.ball.y });
        if (this.trailPoints.length > 6) this.trailPoints.pop();
        for (let i = 0; i < this.trailSprites.length; i += 1) {
          const pt = this.trailPoints[i + 1];
          if (pt) {
            this.trailSprites[i].setPosition(pt.x, pt.y).setVisible(true);
          } else {
            this.trailSprites[i].setVisible(false);
          }
        }
      }

      // Docked aim reticle & launch charge strip
      const showDocked = this.state.phase === "ready";
      if (showDocked) {
        const theta = Logic.launchAngleRad(this.state.aimBias);
        const dists = [26, 44, 62];
        for (let i = 0; i < this.aimNodes.length; i += 1) {
          const ax = this.state.ball.x + Math.sin(theta) * dists[i];
          const ay = this.state.ball.y - Math.cos(theta) * dists[i];
          this.aimNodes[i].setPosition(ax, ay).setVisible(true);
        }
        this.chargeTimer += delta;
        const cFrame = theme.reducedMotion ? 2 : (Math.floor(this.chargeTimer / 165) % 3) + 1;
        this.chargeSprite
          .setTexture(`charge:${cFrame}`)
          .setPosition(this.state.paddle.x, this.state.paddle.y + 18)
          .setVisible(true);
      } else {
        for (const n of this.aimNodes) n.setVisible(false);
        this.chargeSprite.setVisible(false);
      }

      // Danger floor pulse when ball descends low
      const dangerHot = this.state.phase === "playing" && this.state.ball.vy > 0 && this.state.ball.y > 430;
      const targetAlpha = dangerHot ? 0.92 : 0.36;
      this.dangerFloor.alpha += (targetAlpha - this.dangerFloor.alpha) * Math.min(1, delta / 120);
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
