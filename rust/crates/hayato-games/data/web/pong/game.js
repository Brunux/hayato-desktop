/* Pong — Phaser 3.90 Cyberdeck ASCII Renderer & Match Controller
 *
 * Uses HayatoArcade (`_shared/hayato-arcade.js`) + PongLogic (`logic.js`).
 * Pre-bakes all DPR-aware ASCII court chrome, giant 5x5 block-element court
 * numerals, distinct P1/P2 vertical ASCII paddles, 3-tier Rally Heat balls,
 * comet trails, goal-zone danger vectors, and spark glyphs at boot for locked
 * 60 FPS across all 17 dark & light Hayato themes.
 */
(() => {
  "use strict";

  const HA = window.HayatoArcade;
  const Logic = window.PongLogic;
  const C = Logic.CONST;

  const PREFS_KEY = "hayato.arcade.pong.prefs";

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
        winScore: Logic.WIN_SCORES.includes(raw.winScore) ? raw.winScore : 7,
      };
    } catch (_) {
      return { mode: "1p", difficulty: "medium", winScore: 7 };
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
  const PLAY_1P_KEYS = [
    { key: "W/S ↑/↓", label: "Move" },
    { key: "Space", label: "Serve" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
    { key: "M", label: "Sound", optional: true },
  ];
  const PLAY_2P_KEYS = [
    { key: "W/S", label: "P1" },
    { key: "↑/↓", label: "P2" },
    { key: "Space", label: "Serve" },
    { key: "P", label: "Pause" },
    { key: "R", label: "Restart", optional: true },
    { key: "M", label: "Sound", optional: true },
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

  function heatColor(heat) {
    if (heat >= 2) return theme.danger;
    if (heat === 1) return theme.warn;
    return theme.accentAlt;
  }

  function bakeAllTextures(scene) {
    const { bakeCanvasTexture, stampGlyphRow, drawRoundedRect, bakeSparkBank } = HA.ascii;

    // 1. Static Cached Court Backdrop (1 quad per frame)
    bakeCanvasTexture(scene, "bg:court", C.WIDTH, C.HEIGHT, (ctx) => {
      ctx.fillStyle = theme.bg.css;
      ctx.fillRect(0, 0, C.WIDTH, C.HEIGHT);

      // Subtle dot-matrix court grid (leaving a crisp channel along the net)
      ctx.fillStyle = theme.gridDot.css;
      for (let y = 40; y <= 540; y += 20) {
        for (let x = 40; x <= 920; x += 20) {
          if (Math.abs(x - C.CENTER_X) < 12) continue;
          ctx.fillRect(x, y, 2, 2);
        }
      }

      // Outer rounded Cyberdeck bezel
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

      // Top & bottom double reflection rails
      ctx.strokeStyle = theme.border.css;
      ctx.lineWidth = 1.3;
      ctx.beginPath();
      for (const y of [24, C.WALL_TOP, C.WALL_BOTTOM, 556]) {
        ctx.moveTo(C.GOAL_LEFT, y);
        ctx.lineTo(C.GOAL_RIGHT, y);
      }
      ctx.stroke();

      // Inner corner brackets & center junctions
      ctx.font = `700 12px ${HA.FONT_STACK}`;
      ctx.fillStyle = theme.accent.css;
      ctx.fillText("╔", 26, C.WALL_TOP);
      ctx.fillText("╗", 934, C.WALL_TOP);
      ctx.fillText("╚", 26, C.WALL_BOTTOM);
      ctx.fillText("╝", 934, C.WALL_BOTTOM);

      ctx.fillStyle = theme.accentAlt.css;
      ctx.fillText("╦", C.CENTER_X, 26);
      ctx.fillText("╩", C.CENTER_X, 554);

      // Spatial bank-shot telemetry ticks along both rails
      ctx.strokeStyle = theme.accent.css;
      ctx.globalAlpha = 0.42;
      ctx.lineWidth = 1.5;
      for (const tx of [120, 200, 280, 360, 600, 680, 760, 840]) {
        ctx.beginPath();
        ctx.moveTo(tx, C.WALL_TOP);
        ctx.lineTo(tx, C.WALL_TOP + 7);
        ctx.moveTo(tx, C.WALL_BOTTOM);
        ctx.lineTo(tx, C.WALL_BOTTOM - 7);
        ctx.stroke();
      }
      ctx.globalAlpha = 1;

      // Center circle / diamond geometry at (480, 290)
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
      ctx.globalAlpha = 0.45;
      ctx.fillText("◎", C.CENTER_X, C.CENTER_Y + 0.5);
      ctx.restore();

      // Vertical dashed ASCII center net
      let rowIdx = 0;
      for (let y = 44; y <= 536; y += 16) {
        rowIdx += 1;
        if (y >= 260 && y <= 320) continue;
        if (rowIdx % 2 === 0) {
          ctx.font = `700 14px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.border.css;
          ctx.globalAlpha = 0.72;
          ctx.fillText("│", C.CENTER_X, y);
        } else {
          ctx.font = `700 10px ${HA.FONT_STACK}`;
          ctx.fillStyle = theme.muted.css;
          ctx.globalAlpha = 0.5;
          ctx.fillText("▪", C.CENTER_X, y);
        }
      }
      ctx.globalAlpha = 1;

      // Recessed goal-line tracks
      ctx.strokeStyle = theme.danger.css;
      ctx.globalAlpha = 0.22;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(C.GOAL_LEFT, 32);
      ctx.lineTo(C.GOAL_LEFT, 548);
      ctx.moveTo(C.GOAL_RIGHT, 32);
      ctx.lineTo(C.GOAL_RIGHT, 548);
      ctx.stroke();
      ctx.globalAlpha = 1;
    });

    // 2. Dynamic Goal-Zone Danger Strips & Wall Bounce Flash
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
    }

    bakeCanvasTexture(scene, "fx:wall_flash", 96, 12, (ctx) => {
      ctx.font = `800 11px ${HA.FONT_STACK}`;
      ctx.fillStyle = "#ffffff";
      ctx.fillText("═══◆═══", 48, 6.5);
    });

    for (const side of ["left", "right"]) {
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
          for (let y = 8; y <= 516; y += 14) {
            ctx.fillText(cols[c].ch, x, y);
          }
        }
        ctx.globalAlpha = 1;
      });
    }

    // 3. Giant 5x5 Pure Block-Element Court Numerals (white baked -> tinted cleanly!)
    for (const [digit, rows] of Object.entries(DIGIT_GRIDS)) {
      bakeCanvasTexture(scene, `digit:${digit}`, 64, 90, (ctx) => {
        for (let r = 0; r < rows.length; r += 1) {
          const cy = 2.5 + r * 17 + 8.5;
          stampGlyphRow(ctx, rows[r], 2, cy, 12, 18, "#ffffff", 800, null, 0);
        }
      });
    }

    // 4. Distinct Vertical ASCII Paddles: P1 (Cyber-Striker) & P2/CPU (Sentinel)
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

    const bakePaddle = (key, rows, isP1, isHit) => {
      bakeCanvasTexture(scene, key, C.PADDLE_W, C.PADDLE_H, (ctx) => {
        const teamAccent = isP1 ? theme.accentAlt : theme.warn;
        const fill = isHit ? theme.mix(theme.surface, teamAccent, 0.42) : theme.surface;
        ctx.fillStyle = fill.css;
        drawRoundedRect(ctx, 1, 1, C.PADDLE_W - 2, C.PADDLE_H - 2, isP1 ? 4 : 1);
        ctx.fill();

        ctx.strokeStyle = isHit ? teamAccent.css : theme.border.css;
        ctx.lineWidth = 1.2;
        drawRoundedRect(ctx, 1, 1, C.PADDLE_W - 2, C.PADDLE_H - 2, isP1 ? 4 : 1);
        ctx.stroke();

        // Court-facing energy deflector rail
        const railX = isP1 ? C.PADDLE_W - 1.5 : 1.5;
        ctx.strokeStyle = isHit ? theme.ink.css : teamAccent.css;
        ctx.lineWidth = 2.4;
        ctx.beginPath();
        ctx.moveTo(railX, 3);
        ctx.lineTo(railX, C.PADDLE_H - 3);
        ctx.stroke();

        // Edge-spin cut markers
        ctx.strokeStyle = isP1 ? theme.accentAlt.css : theme.danger.css;
        ctx.lineWidth = 1.4;
        const tickStart = isP1 ? 12 : 2;
        ctx.beginPath();
        ctx.moveTo(tickStart, 24);
        ctx.lineTo(tickStart + 4, 24);
        ctx.moveTo(tickStart, C.PADDLE_H - 24);
        ctx.lineTo(tickStart + 4, C.PADDLE_H - 24);
        ctx.stroke();

        for (let r = 0; r < rows.length; r += 1) {
          const item = rows[r];
          const cy = 8 + r * 11;
          ctx.font = `800 ${item.big ? 12 : 11}px ${HA.FONT_STACK}`;
          ctx.fillStyle = (isHit ? item.hitCol : item.col).css;
          ctx.fillText(isHit ? item.hitCh : item.ch, C.PADDLE_W * 0.5, cy);
        }
      });
    };

    bakePaddle("paddle:p1", p1Rows, true, false);
    bakePaddle("paddle:p1:hit", p1Rows, true, true);
    bakePaddle("paddle:p2", p2Rows, false, false);
    bakePaddle("paddle:p2:hit", p2Rows, false, true);

    // 5. 3-Tier Rally Heat Ball Cores + 6-Node Tinted Trail + Serve Arrows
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

    const whiteGlyphs = [
      ["trail:head:0", "○", 14],
      ["trail:head:1", "◎", 14],
      ["trail:head:2", "◇", 15],
      ["trail:1", ":", 14],
      ["trail:2", "·", 15],
      ["trail:3", "·", 13],
      ["trail:4", ".", 13],
      ["trail:5", ".", 11],
      ["serve:colon", ":", 14],
      ["serve:dot", "·", 15],
      ["serve:arrow_r", "▶", 13],
      ["serve:arrow_l", "◀", 13],
    ];
    for (const [key, ch, px] of whiteGlyphs) {
      bakeCanvasTexture(scene, key, 16, 16, (ctx) => {
        ctx.font = `800 ${px}px ${HA.FONT_STACK}`;
        ctx.fillStyle = "#ffffff";
        ctx.fillText(ch, 8, 8.5);
      });
    }

    // 6. Reusable ASCII Spark Bank
    bakeSparkBank(scene);
  }

  class PongScene extends Phaser.Scene {
    constructor() {
      super("PongScene");
      const prefs = loadPrefs();
      this.state = Logic.createInitialState({
        mode: prefs.mode,
        difficulty: prefs.difficulty,
        winScore: prefs.winScore,
        bestRally: HA.storage.getBest("pong"),
        seed: (Date.now() ^ 0x51a7f3) >>> 0,
      });

      this.titleRow = 0; // 0=MODE, 1=CPU TIER, 2=PLAY TO
      this.lastOverlayKey = "";

      this.p1FlashMs = 0;
      this.p2FlashMs = 0;
      this.p1RecoilX = 0;
      this.p2RecoilX = 0;
      this.hitStopMs = 0;
      this.overdriveTimer = 0;
      this.serveWaveTimer = 0;

      this.trailSprites = [];
      this.trailPoints = [];
      this.serveNodes = [];
      this.popupPool = [];
      this.digitSprites = {};
      this.scoreFlash = { p1: 0, p2: 0 };
      this.lastRenderedScores = { p1: -1, p2: -1 };
    }

    create() {
      activeScene = this;
      bakeAllTextures(this);

      // Court backdrop
      this.add.image(C.CENTER_X, C.CENTER_Y, "bg:court").setDisplaySize(C.WIDTH, C.HEIGHT).setDepth(0);

      // Side labels on court header bezel
      this.p1Label = this.add
        .text(56, 17, "[ P1 ]", { fontFamily: HA.FONT_STACK, fontSize: "9px", fontStyle: "bold", color: theme.muted.css })
        .setOrigin(0.5)
        .setDepth(1);
      this.p2Label = this.add
        .text(904, 17, "[ CPU ]", { fontFamily: HA.FONT_STACK, fontSize: "9px", fontStyle: "bold", color: theme.muted.css })
        .setOrigin(0.5)
        .setDepth(1);

      // Giant Block-ASCII On-Court Scoreboard Digits
      const restAlpha = theme.isLight ? 0.20 : 0.24;
      this.restDigitAlpha = restAlpha;
      this.digitSprites = {
        p1Tens: this.add.image(306, 112, "digit:0").setDisplaySize(64, 90).setTint(theme.accent.int).setAlpha(restAlpha).setDepth(1),
        p1Ones: this.add.image(378, 112, "digit:0").setDisplaySize(64, 90).setTint(theme.accent.int).setAlpha(restAlpha).setDepth(1),
        p2Tens: this.add.image(582, 112, "digit:0").setDisplaySize(64, 90).setTint(theme.warn.int).setAlpha(restAlpha).setDepth(1),
        p2Ones: this.add.image(654, 112, "digit:0").setDisplaySize(64, 90).setTint(theme.warn.int).setAlpha(restAlpha).setDepth(1),
      };

      // Dynamic goal-zone danger strips
      this.goalLeftStrip = this.add.image(29, C.CENTER_Y, "fx:goal_zone:left").setDisplaySize(18, 520).setAlpha(0.24).setDepth(2);
      this.goalRightStrip = this.add.image(931, C.CENTER_Y, "fx:goal_zone:right").setDisplaySize(18, 520).setAlpha(0.24).setDepth(2);

      // Wall bounce flash sprite
      this.wallFlash = this.add.image(-200, -200, "fx:wall_flash").setDisplaySize(96, 12).setAlpha(0).setDepth(2);

      // Goal-line shatter curtains
      this.goalFlashLeft = this.add.image(38, C.CENTER_Y, "fx:goal_flash:left").setDisplaySize(28, 524).setAlpha(0).setDepth(9);
      this.goalFlashRight = this.add.image(922, C.CENTER_Y, "fx:goal_flash:right").setDisplaySize(28, 524).setAlpha(0).setDepth(9);

      // Serve direction arrow wave (3 nodes) + serve prompt
      for (let i = 0; i < 3; i += 1) {
        this.serveNodes.push(this.add.image(-100, -100, "serve:dot").setDisplaySize(16, 16).setDepth(3).setVisible(false));
      }
      this.serveHint = this.add
        .text(C.CENTER_X, 356, "", {
          fontFamily: HA.FONT_STACK,
          fontSize: "11px",
          fontStyle: "bold",
          color: theme.muted.css,
        })
        .setOrigin(0.5)
        .setDepth(3)
        .setVisible(false);

      // Match Point persistent bottom banner
      this.matchPointBanner = this.add
        .text(C.CENTER_X, 534, "", {
          fontFamily: HA.FONT_STACK,
          fontSize: "11px",
          fontStyle: "bold",
          color: theme.accent.css,
        })
        .setOrigin(0.5)
        .setDepth(5)
        .setVisible(false);

      // 6-node fading ASCII comet trail
      const trailScales = [1.0, 0.92, 0.85, 0.78, 0.7, 0.62];
      const trailAlphas = [0.78, 0.6, 0.45, 0.32, 0.21, 0.12];
      for (let i = 0; i < 6; i += 1) {
        const key = i === 0 ? "trail:head:0" : `trail:${i}`;
        const sp = this.add
          .image(-100, -100, key)
          .setDisplaySize(16 * trailScales[i], 16 * trailScales[i])
          .setAlpha(trailAlphas[i])
          .setDepth(4)
          .setVisible(false);
        this.trailSprites.push(sp);
      }

      // Vertical ASCII Paddles
      this.p1Sprite = this.add.image(C.P1_X, C.CENTER_Y, "paddle:p1").setDisplaySize(C.PADDLE_W, C.PADDLE_H).setDepth(6);
      this.p2Sprite = this.add.image(C.P2_X, C.CENTER_Y, "paddle:p2").setDisplaySize(C.PADDLE_W, C.PADDLE_H).setDepth(6);

      // Ball Core
      this.ballSprite = this.add.image(C.CENTER_X, C.CENTER_Y, "ball:normal").setDisplaySize(24, 24).setDepth(7);

      // Pre-allocated floating ASCII callout pool (12 Text objects)
      for (let i = 0; i < 12; i += 1) {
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
        this.popupPool.push({ txt, active: false, life: 0, maxLife: 700, vy: -42 });
      }

      // Zero-gravity ASCII Spark Emitter
      this.sparkEmitter = this.add
        .particles(0, 0, "fx:star", {
          speed: { min: 100, max: 280 },
          angle: { min: 0, max: 360 },
          gravityY: 0,
          lifespan: { min: 220, max: 460 },
          alpha: { start: 1, end: 0 },
          scale: { start: 0.65, end: 0.25 },
          emitting: false,
        })
        .setDepth(10);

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
      this.syncOverlay(true);
      this.syncHud();
    }

    emitConeSparks(x, y, angleMin, angleMax, speedMin, speedMax, colorInt, count, keys) {
      const n = theme.reducedMotion ? Math.min(4, Math.max(2, Math.floor(count / 3))) : count;
      const list = keys || ["fx:star", "fx:plus", "fx:dot", "fx:slash", "fx:bslash"];
      for (let i = 0; i < n; i += 1) {
        const key = list[i % list.length];
        this.sparkEmitter.setTexture(key);
        this.sparkEmitter.particleTint = colorInt;
        this.sparkEmitter.ops.angle.loadConfig({ angle: { min: angleMin, max: angleMax } });
        this.sparkEmitter.ops.speed.loadConfig({ speed: { min: speedMin, max: speedMax } });
        this.sparkEmitter.emitParticleAt(x, y, 1);
      }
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
        this.digitSprites.p1Tens.setTexture(`digit:${Math.floor(p1 / 10)}`);
        this.digitSprites.p1Ones.setTexture(`digit:${p1 % 10}`);
        this.lastRenderedScores.p1 = s.p1;
      }
      if (force || s.p2 !== this.lastRenderedScores.p2) {
        const p2 = Math.min(99, Math.max(0, s.p2));
        this.digitSprites.p2Tens.setTexture(`digit:${Math.floor(p2 / 10)}`);
        this.digitSprites.p2Ones.setTexture(`digit:${p2 % 10}`);
        this.lastRenderedScores.p2 = s.p2;
      }
    }

    pulseScoreDigits(side) {
      const pair =
        side === "p1"
          ? [this.digitSprites.p1Tens, this.digitSprites.p1Ones]
          : [this.digitSprites.p2Tens, this.digitSprites.p2Ones];
      const teamTint = side === "p1" ? theme.accent.int : theme.warn.int;
      for (const sp of pair) {
        sp.setTint(theme.ink.int).setAlpha(0.92);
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
            if (sp.active) sp.setTint(teamTint);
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
      this.syncCourtDigits(true);
      this.p2Label.setText(this.state.config.mode === "2p" ? "[ P2 ]" : `[ CPU·${this.state.config.difficulty.slice(0, 3).toUpperCase()} ]`);
      shell.setKeys(this.state.config.mode === "2p" ? PLAY_2P_KEYS : PLAY_1P_KEYS);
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
        const idx = (Logic.WIN_SCORES.indexOf(cfg.winScore) + delta + Logic.WIN_SCORES.length) % Logic.WIN_SCORES.length;
        Logic.setConfig(this.state, { winScore: Logic.WIN_SCORES[idx] });
      }
      savePrefs(this.state.config);
      audio.uiTick();
      this.syncOverlay(true);
      this.syncHud();
    }

    handleEvents(events) {
      for (const ev of events) {
        switch (ev.type) {
          case "serve_launch":
            audio.serveTick(true);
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

          case "wall_hit": {
            audio.wallHit();
            const col = ev.heat >= 2 ? theme.danger : ev.heat === 1 ? theme.warn : theme.accentAlt;
            this.wallFlash.setPosition(ev.x, ev.y).setTint(col.int).setAlpha(0.95);
            this.tweens.killTweensOf(this.wallFlash);
            this.tweens.add({ targets: this.wallFlash, alpha: 0, duration: 140, ease: "Quad.easeOut" });
            const aMin = ev.side === "top" ? 35 : 215;
            const aMax = ev.side === "top" ? 145 : 325;
            this.emitConeSparks(ev.x, ev.y, aMin, aMax, 80, 190, col.int, ev.heat >= 2 ? 8 : 4, [
              "fx:dot",
              "fx:plus",
              "fx:star",
            ]);
            break;
          }

          case "paddle_hit": {
            audio.pongHit(ev.side, ev.rally, ev.isSmash);
            const isOver = ev.heat >= 2;
            const flashDur = isOver ? 110 : 80;
            const kick = theme.reducedMotion ? 0 : isOver || ev.isSmash ? 6 : 4.5;
            if (ev.side === "p1") {
              this.p1FlashMs = flashDur;
              this.p1RecoilX = -kick;
            } else {
              this.p2FlashMs = flashDur;
              this.p2RecoilX = kick;
            }
            if (!theme.reducedMotion && (ev.isSmash || isOver)) {
              this.hitStopMs = ev.isSmash ? 24 : 14;
            }
            const baseCol = isOver ? theme.danger : ev.side === "p1" ? theme.accentAlt : theme.warn;
            const aMin = ev.side === "p1" ? -60 : 120;
            const aMax = ev.side === "p1" ? 60 : 240;
            this.emitConeSparks(ev.x, ev.y, aMin, aMax, 110, 270, baseCol.int, isOver ? 14 : 7);

            // Milestone & technique ASCII callouts
            if (ev.rally === 6) {
              this.spawnCallout(C.CENTER_X, 230, "WARM RALLY ×6", theme.warn.css, "13px");
            } else if (ev.rally === 10) {
              this.spawnCallout(C.CENTER_X, 230, "RALLY ×10!", theme.warn.css, "15px");
            } else if (ev.rally === 12) {
              this.spawnCallout(C.CENTER_X, 230, "◆ OVERDRIVE ×12! ◆", theme.danger.css, "16px", 820);
            } else if (ev.rally >= 15 && ev.rally % 5 === 0) {
              this.spawnCallout(C.CENTER_X, 230, `◆ RALLY ×${ev.rally}! ◆`, theme.danger.css, "16px", 820);
            } else if (ev.isSpinCut) {
              const cx = ev.side === "p1" ? ev.x + 42 : ev.x - 42;
              this.spawnCallout(cx, ev.y - 16, "SPIN!", baseCol.css, "12px", 480);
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

            if (!theme.reducedMotion) {
              this.hitStopMs = 36;
              this.cameras.main.shake(180, 0.0055);
            }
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
            this.clearTrail();
            break;
          }

          default:
            break;
        }
      }
    }

    syncHud() {
      const s = this.state;
      const heat = Logic.heatTier(s.rally);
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
        livesText: isMatchPoint ? "★ MATCH PT" : `TO ${s.config.winScore}`,
        livesLow: isMatchPoint,
        muted: audio.isMuted(),
        phase: s.phase,
      });
    }

    syncOverlay(force = false) {
      const s = this.state;
      const cfgKey = `${s.phase}:${this.titleRow}:${s.config.mode}:${s.config.difficulty}:${s.config.winScore}`;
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
        shell.showOverlay({
          badge: "HAYATO // ARCADE-02",
          asciiArt: TITLE_ASCII,
          subtitle: "Cyberdeck paddle duel. Hit off-center or while moving to curve shots and build Rally Heat.",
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
              label: "CPU TIER",
              focused: !is2p && this.titleRow === 1,
              disabled: is2p,
              options: ["easy", "medium", "hard"].map((d) => ({
                label: Logic.DIFFICULTIES[d].label,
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
              label: "PLAY TO",
              focused: this.titleRow === 2,
              options: Logic.WIN_SCORES.map((pts) => ({
                label: String(pts),
                active: s.config.winScore === pts,
                onClick: () => {
                  this.titleRow = 2;
                  Logic.setConfig(s, { winScore: pts });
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
              label: "Start Match",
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
          badge: "MATCH HALTED",
          title: "PAUSED",
          stats: [
            ["SCORE", `${s.score.p1} — ${s.score.p2}  (TO ${s.config.winScore})`, "ok"],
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
            {
              key: "R",
              label: "Restart",
              onClick: () => this.startNewMatch(),
            },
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
            {
              key: "ESC",
              label: "Library",
              onClick: () => HA.quitToLibrary(shell),
            },
          ],
        });
        return;
      }

      if (s.phase === "match_over") {
        const is1P = s.config.mode === "1p";
        const p1Won = s.winner === "p1";
        const badge = is1P ? (p1Won ? "★ VICTORY" : "SIGNAL LOST") : p1Won ? "★ P1 VICTORY" : "★ P2 VICTORY";
        const heading = p1Won ? "PLAYER 1 WINS" : is1P ? "CPU WINS" : "PLAYER 2 WINS";
        const peakMult = (s.peakSpeed / C.BASE_SPEED).toFixed(1);
        shell.showOverlay({
          badge,
          title: heading,
          stats: [
            ["FINAL SCORE", `${s.score.p1} — ${s.score.p2}`, p1Won ? "ok" : "warn"],
            ["MODE", `${Logic.modeBadge(s.config)} · TO ${s.config.winScore}`, ""],
            ["LONGEST RALLY", `${s.longestRally} VOLLEYS`, "warn"],
            ["PEAK SPEED", `${s.peakSpeed} PX/S (${peakMult}×)`, "accent"],
            ["BEST RALLY", s.isNewBestRally ? `★ ${s.bestRally} NEW RECORD` : `${s.bestRally} VOLLEYS`, s.isNewBestRally ? "ok" : "accent"],
          ],
          actions: [
            {
              key: "SPACE",
              label: "Rematch",
              primary: true,
              onClick: () => this.startNewMatch(),
            },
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

      // Title screen inline match-config navigation
      if (phase === "title") {
        if (j.escape) {
          HA.quitToLibrary(shell);
          return;
        }
        if (j.up || j.down) {
          const rows = this.state.config.mode === "2p" ? [0, 2] : [0, 1, 2];
          const curIdx = Math.max(0, rows.indexOf(this.titleRow));
          const nextIdx = (curIdx + (j.down ? 1 : -1) + rows.length) % rows.length;
          this.titleRow = rows[nextIdx];
          audio.uiTick();
          this.syncOverlay(true);
        }
        if (j.left || j.right) {
          this.mutateTitleOption(this.titleRow, j.right ? 1 : -1);
        }
        if (j.action) {
          this.startNewMatch();
        }
        return;
      }

      // Canonical Esc / P / R / T / Space lifecycle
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
        } else if (phase === "point_scored" && this.state.pointTimer <= C.POINT_DELAY_SEC - C.POINT_SKIP_GUARD_SEC) {
          this.state.pointTimer = 0;
        }
      }

      // Update floating callouts even during hit-stop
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
      if (phase === "serve" || phase === "playing" || phase === "point_scored") {
        const events = Logic.step(this.state, snap, delta / 1000);
        if (events.length > 0) {
          this.handleEvents(events);
          this.syncOverlay();
          this.syncHud();
        }
      }

      // Update paddle visuals, flash & horizontal recoil
      const dtSec = delta / 1000;
      if (this.p1FlashMs > 0) this.p1FlashMs = Math.max(0, this.p1FlashMs - delta);
      if (this.p2FlashMs > 0) this.p2FlashMs = Math.max(0, this.p2FlashMs - delta);
      const decay = Math.pow(0.0005, dtSec);
      this.p1RecoilX = Math.abs(this.p1RecoilX) < 0.08 ? 0 : this.p1RecoilX * decay;
      this.p2RecoilX = Math.abs(this.p2RecoilX) < 0.08 ? 0 : this.p2RecoilX * decay;

      const p1Tex = this.p1FlashMs > 0 ? "paddle:p1:hit" : "paddle:p1";
      const p2Tex = this.p2FlashMs > 0 ? "paddle:p2:hit" : "paddle:p2";
      if (this.p1Sprite.texture.key !== p1Tex) this.p1Sprite.setTexture(p1Tex);
      if (this.p2Sprite.texture.key !== p2Tex) this.p2Sprite.setTexture(p2Tex);
      this.p1Sprite.setPosition(this.state.p1.x + this.p1RecoilX, this.state.p1.y);
      this.p2Sprite.setPosition(this.state.p2.x + this.p2RecoilX, this.state.p2.y);

      // Update ball visuals by 3-tier Rally Heat
      const heat = Logic.heatTier(this.state.rally);
      let bTex = "ball:normal";
      let bSize = 24;
      if (heat === 1) {
        bTex = "ball:warm";
        bSize = theme.reducedMotion ? 28 : 28 * (1.035 + 0.035 * Math.sin(time * 0.05));
      } else if (heat >= 2) {
        this.overdriveTimer += delta;
        const alt = !theme.reducedMotion && Math.floor(this.overdriveTimer / 70) % 2 === 1;
        bTex = alt ? "ball:overdrive:b" : "ball:overdrive:a";
        bSize = 32;
      }
      if (this.ballSprite.texture.key !== bTex) {
        this.ballSprite.setTexture(bTex);
      }
      this.ballSprite
        .setDisplaySize(bSize, bSize)
        .setPosition(this.state.ball.x, this.state.ball.y)
        .setVisible(this.state.phase !== "point_scored");

      // Update 6-node fading ASCII comet trail
      if (this.state.phase === "playing") {
        this.trailPoints.unshift({ x: this.state.ball.x, y: this.state.ball.y });
        if (this.trailPoints.length > 11) this.trailPoints.pop();
        const offsets = [1, 2, 4, 6, 8, 10];
        const tints =
          heat >= 2
            ? [theme.danger.int, theme.danger.int, theme.warn.int, theme.warn.int, theme.muted.int, theme.muted.int]
            : heat === 1
              ? [theme.warn.int, theme.warn.int, theme.warn.int, theme.accentAlt.int, theme.muted.int, theme.muted.int]
              : [theme.accentAlt.int, theme.accent.int, theme.accent.int, theme.muted.int, theme.muted.int, theme.muted.int];
        const headKey = `trail:head:${heat}`;
        if (this.trailSprites[0].texture.key !== headKey) {
          this.trailSprites[0].setTexture(headKey);
        }
        for (let i = 0; i < this.trailSprites.length; i += 1) {
          const pt = this.trailPoints[offsets[i]];
          if (pt) {
            this.trailSprites[i].setPosition(pt.x, pt.y).setTint(tints[i]).setVisible(true);
          } else {
            this.trailSprites[i].setVisible(false);
          }
        }
      }

      // Animated 3-node Serve Direction Arrow
      if (this.state.phase === "serve") {
        this.serveWaveTimer += delta;
        const dir = this.state.serveDir;
        const tint = (dir > 0 ? theme.accentAlt : theme.warn).int;
        const keys = dir > 0 ? ["serve:colon", "serve:dot", "serve:arrow_r"] : ["serve:colon", "serve:dot", "serve:arrow_l"];
        const stepIdx = Math.floor(this.serveWaveTimer / 180) % 3;
        const alphas = [0.95, 0.55, 0.3];
        for (let i = 0; i < 3; i += 1) {
          const dist = 24 + i * 14;
          const a = theme.reducedMotion ? 0.85 : alphas[(i - stepIdx + 3) % 3];
          this.serveNodes[i]
            .setTexture(keys[i])
            .setTint(tint)
            .setAlpha(a)
            .setPosition(this.state.ball.x + dir * dist, this.state.ball.y)
            .setVisible(true);
        }
        const serverLabel =
          dir > 0 ? "[ P1 SERVE · SPACE ]" : this.state.config.mode === "2p" ? "[ P2 SERVE · SPACE ]" : "[ CPU SERVE ]";
        this.serveHint.setText(serverLabel).setVisible(true);
      } else {
        for (const n of this.serveNodes) n.setVisible(false);
        this.serveHint.setVisible(false);
      }

      // Goal-zone danger strips pulse smoothly as ball approaches either goal
      const leftHot = this.state.phase === "playing" && this.state.ball.vx < 0 && this.state.ball.x < 220;
      const rightHot = this.state.phase === "playing" && this.state.ball.vx > 0 && this.state.ball.x > 740;
      const baseStrip = theme.isLight ? 0.30 : 0.24;
      const lerp = Math.min(1, delta / 120);
      this.goalLeftStrip.alpha += ((leftHot ? 0.88 : baseStrip) - this.goalLeftStrip.alpha) * lerp;
      this.goalRightStrip.alpha += ((rightHot ? 0.88 : baseStrip) - this.goalRightStrip.alpha) * lerp;

      // Match Point banner & subtle scoreboard breathing
      const s = this.state.score;
      const mpThreshold = this.state.config.winScore - 1;
      const p1MP = s.p1 === mpThreshold;
      const p2MP = s.p2 === mpThreshold;
      const showMP = (p1MP || p2MP) && this.state.phase !== "title" && this.state.phase !== "match_over";
      if (showMP) {
        if (p1MP && p2MP) {
          this.matchPointBanner.setText("◆ ═ [ FINAL POINT · DEUCE ] ═ ◆").setColor(theme.danger.css);
        } else if (p1MP) {
          this.matchPointBanner.setText("◆ ═ [ MATCH POINT · P1 ] ═ ◆").setColor(theme.accent.css);
        } else {
          const rightName = this.state.config.mode === "2p" ? "P2" : "CPU";
          this.matchPointBanner.setText(`◆ ═ [ MATCH POINT · ${rightName} ] ═ ◆`).setColor(theme.warn.css);
        }
        const breathe = theme.reducedMotion ? 0.85 : 0.75 + 0.2 * Math.sin(time * 0.009);
        this.matchPointBanner.setAlpha(breathe).setVisible(true);
      } else {
        this.matchPointBanner.setVisible(false);
      }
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
