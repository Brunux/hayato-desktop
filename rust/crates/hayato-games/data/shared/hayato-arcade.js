/* Hayato Arcade — Shared Phaser 3.90 + ASCII Cyberdeck Engine
 *
 * Loaded by every built-in Hayato game via `_shared/hayato-arcade.js`.
 * Provides:
 *   - 17-theme live CSS resolver with dark/light WCAG contrast lifting
 *   - Standardized Phaser 3.90 Scale.FIT config factory
 *   - DPR-aware cell-by-cell ASCII CanvasTexture baking & spark glyph bank
 *   - Zero-asset Web Audio retro synth SFX (persistent mute toggle)
 *   - Unified Keyboard + Gamepad + Pointer input (zero Alt conflicts)
 *   - Dirty-checked Cyberdeck HUD, modal overlay shell & canonical Esc/P/R exit
 *   - Seeded PRNG (mulberry32) & safe localStorage persistence
 */
(() => {
  "use strict";

  const FONT_STACK = "'JetBrains Mono', 'DejaVu Sans Mono', monospace";
  const MUTE_KEY = "hayato.arcade.muted";

  /* ── Color & WCAG Contrast Math ───────────────────────────────────────── */

  function parseColor(css) {
    const raw = (css || "").trim();
    if (raw.startsWith("#")) {
      const hex = raw.slice(1);
      if (hex.length === 3) {
        return {
          r: parseInt(hex[0] + hex[0], 16) || 0,
          g: parseInt(hex[1] + hex[1], 16) || 0,
          b: parseInt(hex[2] + hex[2], 16) || 0,
        };
      }
      if (hex.length >= 6) {
        return {
          r: parseInt(hex.slice(0, 2), 16) || 0,
          g: parseInt(hex.slice(2, 4), 16) || 0,
          b: parseInt(hex.slice(4, 6), 16) || 0,
        };
      }
    }
    const m = raw.match(/rgba?\(\s*([\d.]+)\s*[,\s]\s*([\d.]+)\s*[,\s]\s*([\d.]+)/i);
    if (m) {
      return {
        r: Math.round(Number(m[1])) & 255,
        g: Math.round(Number(m[2])) & 255,
        b: Math.round(Number(m[3])) & 255,
      };
    }
    return { r: 26, g: 27, b: 38 };
  }

  function rgbToHex(rgb) {
    const h = (n) => Math.max(0, Math.min(255, Math.round(n))).toString(16).padStart(2, "0");
    return `#${h(rgb.r)}${h(rgb.g)}${h(rgb.b)}`;
  }

  function rgbToInt(rgb) {
    return ((rgb.r & 255) << 16) | ((rgb.g & 255) << 8) | (rgb.b & 255);
  }

  function toColor(rgb) {
    const clean = {
      r: Math.max(0, Math.min(255, Math.round(rgb.r))),
      g: Math.max(0, Math.min(255, Math.round(rgb.g))),
      b: Math.max(0, Math.min(255, Math.round(rgb.b))),
    };
    return { rgb: clean, css: rgbToHex(clean), int: rgbToInt(clean) };
  }

  function relativeLuminance(rgb) {
    const lin = (v) => {
      const s = v / 255;
      return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
    };
    return 0.2126 * lin(rgb.r) + 0.7152 * lin(rgb.g) + 0.0722 * lin(rgb.b);
  }

  function contrastRatio(a, b) {
    const la = relativeLuminance(a);
    const lb = relativeLuminance(b);
    const hi = Math.max(la, lb);
    const lo = Math.min(la, lb);
    return (hi + 0.05) / (lo + 0.05);
  }

  function mixRgb(a, b, t) {
    const u = Math.max(0, Math.min(1, t));
    return {
      r: a.r + (b.r - a.r) * u,
      g: a.g + (b.g - a.g) * u,
      b: a.b + (b.b - a.b) * u,
    };
  }

  function liftContrast(fgCss, bgRgb, targetRgb, minRatio) {
    const fgRgb = parseColor(fgCss);
    if (contrastRatio(fgRgb, bgRgb) >= minRatio) {
      return toColor(fgRgb);
    }
    let lo = 0;
    let hi = 1;
    for (let i = 0; i < 8; i += 1) {
      const mid = (lo + hi) * 0.5;
      if (contrastRatio(mixRgb(fgRgb, targetRgb, mid), bgRgb) >= minRatio) {
        hi = mid;
      } else {
        lo = mid;
      }
    }
    return toColor(mixRgb(fgRgb, targetRgb, hi));
  }

  function resolveTheme() {
    const cs = getComputedStyle(document.documentElement);
    const read = (name, fallback) => cs.getPropertyValue(name).trim() || fallback;

    const bg = toColor(parseColor(read("--bg", "#1a1b26")));
    const surface = toColor(parseColor(read("--surface", "#24283b")));
    const surfaceAlt = toColor(parseColor(read("--surface-alt", "#292e42")));
    const rawBorder = read("--border", "#3b4261");
    const rawDim = read("--dim", "#565f89");
    const rawText = read("--text", "#a9b1d6");
    const rawStrong = read("--strong", "#c0caf5");

    const isLight = relativeLuminance(bg.rgb) > 0.40;
    const liftTarget = isLight ? { r: 17, g: 17, b: 27 } : { r: 248, g: 250, b: 255 };

    // Light-theme safeguard (e.g. Catppuccin Latte where --strong is bright):
    const strongRgb = parseColor(rawStrong);
    const textRgb = parseColor(rawText);
    const inkSource = contrastRatio(strongRgb, bg.rgb) >= contrastRatio(textRgb, bg.rgb)
      ? rawStrong
      : rawText;
    const ink = liftContrast(inkSource, bg.rgb, liftTarget, 7.0);

    const border = liftContrast(rawBorder, bg.rgb, liftTarget, 3.0);
    const muted = liftContrast(rawDim, bg.rgb, liftTarget, 4.5);
    const text = liftContrast(rawText, bg.rgb, liftTarget, 4.5);
    const accent = liftContrast(read("--accent", "#7aa2f7"), bg.rgb, liftTarget, 4.5);
    const accentAlt = liftContrast(read("--accent-alt", "#7dcfff"), bg.rgb, liftTarget, 4.5);
    const ok = liftContrast(read("--ok", "#9ece6a"), bg.rgb, liftTarget, 4.5);
    const warn = liftContrast(read("--warn", "#e0af68"), bg.rgb, liftTarget, 4.5);
    const danger = liftContrast(read("--danger", "#f7768e"), bg.rgb, liftTarget, 4.5);
    const info = liftContrast(read("--info", "#7aa2f7"), bg.rgb, liftTarget, 4.5);
    const gridDot = toColor(mixRgb(bg.rgb, border.rgb, isLight ? 0.24 : 0.30));

    return {
      isLight,
      reducedMotion: Boolean(
        window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches
      ),
      bg,
      surface,
      surfaceAlt,
      border,
      muted,
      text,
      ink,
      accent,
      accentAlt,
      ok,
      warn,
      danger,
      info,
      gridDot,
      glowBlur: isLight ? 0 : 6,
      glowAlpha: isLight ? 0 : 0.34,
      mix(colorA, colorB, t) {
        return toColor(mixRgb(colorA.rgb, colorB.rgb, t));
      },
      fill(roleColor) {
        return toColor(mixRgb(surface.rgb, roleColor.rgb, isLight ? 0.14 : 0.20));
      },
    };
  }

  /* ── Phaser 3.90 Config & DPR-Aware ASCII Texture Pipeline ────────────── */

  function createPhaserConfig({ width, height, parent = "ha-canvas-mount", scene, theme }) {
    const t = theme || resolveTheme();
    return {
      type: Phaser.AUTO,
      parent,
      width,
      height,
      backgroundColor: t.bg.css,
      roundPixels: true,
      antialias: true,
      scale: {
        mode: Phaser.Scale.FIT,
        autoCenter: Phaser.Scale.CENTER_BOTH,
        width,
        height,
      },
      render: {
        antialias: true,
        roundPixels: true,
        powerPreference: "high-performance",
      },
      fps: {
        target: 60,
        smoothStep: true,
      },
      audio: {
        noAudio: true,
      },
      scene,
    };
  }

  function fontsReady(timeoutMs = 350) {
    if (!document.fonts || !document.fonts.ready) {
      return Promise.resolve();
    }
    return Promise.race([
      document.fonts.ready,
      new Promise((resolve) => setTimeout(resolve, timeoutMs)),
    ]);
  }

  function bakeCanvasTexture(scene, key, logicalW, logicalH, drawFn) {
    if (scene.textures.exists(key)) {
      scene.textures.remove(key);
    }
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const pw = Math.max(1, Math.ceil(logicalW * dpr));
    const ph = Math.max(1, Math.ceil(logicalH * dpr));
    const tex = scene.textures.createCanvas(key, pw, ph);
    const ctx = tex.getContext();
    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    drawFn(ctx, logicalW, logicalH);
    ctx.restore();
    tex.refresh();
    return tex;
  }

  function stampGlyphRow(
    ctx,
    str,
    originX,
    centerY,
    cellW,
    fontPx,
    colorCss,
    weight = 700,
    glowCss = null,
    glowBlur = 0
  ) {
    ctx.font = `${weight} ${fontPx}px ${FONT_STACK}`;
    ctx.fillStyle = colorCss;
    if (glowCss && glowBlur > 0) {
      ctx.shadowColor = glowCss;
      ctx.shadowBlur = glowBlur;
    } else {
      ctx.shadowBlur = 0;
    }
    const chars = Array.from(str);
    for (let i = 0; i < chars.length; i += 1) {
      const ch = chars[i];
      if (ch === " ") continue;
      const cx = Math.round(originX + i * cellW + cellW * 0.5);
      ctx.fillText(ch, cx, Math.round(centerY));
    }
    ctx.shadowBlur = 0;
  }

  function drawRoundedRect(ctx, x, y, w, h, r) {
    const rad = Math.min(r, w * 0.5, h * 0.5);
    ctx.beginPath();
    if (rad <= 0) {
      ctx.rect(x, y, w, h);
    } else if (ctx.roundRect) {
      ctx.roundRect(x, y, w, h, rad);
    } else {
      ctx.moveTo(x + rad, y);
      ctx.arcTo(x + w, y, x + w, y + h, rad);
      ctx.arcTo(x + w, y + h, x, y + h, rad);
      ctx.arcTo(x, y + h, x, y, rad);
      ctx.arcTo(x, y, x + w, y, rad);
    }
    ctx.closePath();
  }

  function bakeSparkBank(scene) {
    const specs = [
      ["fx:star", "*", 14],
      ["fx:plus", "+", 14],
      ["fx:cross", "×", 14],
      ["fx:dot", "·", 16],
      ["fx:shade", "░", 13],
      ["fx:chunk", "▪", 13],
      ["fx:slash", "/", 13],
      ["fx:bslash", "\\", 13],
    ];
    for (const [key, glyph, fontPx] of specs) {
      bakeCanvasTexture(scene, key, 16, 16, (ctx) => {
        ctx.font = `700 ${fontPx}px ${FONT_STACK}`;
        ctx.fillStyle = "#ffffff";
        ctx.fillText(glyph, 8, 8.5);
      });
    }
    return specs.map(([key]) => key);
  }

  function emitSparks(
    emitter,
    { x, y, angleMin = 0, angleMax = 360, speedMin = null, speedMax = null, colorInt = 0xffffff, count = 8, keys = null, reducedMotion = false }
  ) {
    if (!emitter) return;
    const n = reducedMotion ? Math.min(4, Math.max(2, Math.floor(count / 3))) : count;
    const list = keys || ["fx:star", "fx:plus", "fx:dot", "fx:slash", "fx:bslash"];
    if (emitter.ops && emitter.ops.angle) {
      emitter.ops.angle.loadConfig({ angle: { min: angleMin, max: angleMax } });
    }
    if (speedMin !== null && speedMax !== null && emitter.ops && emitter.ops.speedX) {
      emitter.ops.speedX.loadConfig({ speed: { min: speedMin, max: speedMax } }, "speed");
      if (emitter.ops.speedY) emitter.ops.speedY.active = false;
      emitter.radial = true;
    }
    emitter.particleTint = colorInt;
    for (let i = 0; i < n; i += 1) {
      emitter.setTexture(list[i % list.length]);
      emitter.emitParticleAt(x, y, 1);
    }
  }

  /* ── Shared Top-Shelf Phaser 3.90 Visual FX & Juice (WebGL + Canvas Safe) ── */

  function isWebGL(scene) {
    return Boolean(scene && scene.game && scene.game.renderer && scene.game.renderer.type === Phaser.WEBGL);
  }

  function applyCameraAtmosphere(scene, theme, opts = {}) {
    if (!scene || !scene.cameras || !scene.cameras.main || !theme) return;
    const cam = scene.cameras.main;
    if (isWebGL(scene) && cam.postFX && !theme.isLight && !theme.reducedMotion) {
      try {
        const bloomStrength = opts.bloomStrength !== undefined ? opts.bloomStrength : 1.07;
        const bloomBlur = opts.bloomBlur !== undefined ? opts.bloomBlur : 0.85;
        cam.postFX.addBloom(0xffffff, 1, 1, bloomBlur, bloomStrength, 4);
        if (opts.vignette !== false) {
          cam.postFX.addVignette(0.5, 0.5, 0.94, opts.vignetteStrength !== undefined ? opts.vignetteStrength : 0.16);
        }
      } catch (_) {
        /* graceful fallback on software / limited GL */
      }
    }
  }

  function applySpriteGlow(scene, sprite, colorInt, theme, strength = 2.0, distance = 8) {
    if (!sprite || !theme || theme.isLight || theme.reducedMotion) return null;
    if (!isWebGL(scene) || !sprite.postFX) return null;
    try {
      return sprite.postFX.addGlow(colorInt, strength, 0, false, 0.12, distance);
    } catch (_) {
      return null;
    }
  }

  function applySpriteShine(scene, sprite, theme, speed = 0.55) {
    if (!sprite || !theme || theme.reducedMotion) return null;
    if (!isWebGL(scene) || !sprite.postFX) return null;
    try {
      return sprite.postFX.addShine(speed, 0.25, 4);
    } catch (_) {
      return null;
    }
  }

  function createScanlineOverlay(scene, width, height, theme, depth = 40) {
    if (!scene || !theme) return null;
    const key = "fx:ha_scanlines";
    if (!scene.textures.exists(key)) {
      const tex = scene.textures.createCanvas(key, 4, 4);
      const ctx = tex.getContext();
      ctx.clearRect(0, 0, 4, 4);
      ctx.fillStyle = theme.isLight ? "rgba(17, 17, 27, 0.03)" : "rgba(0, 0, 0, 0.14)";
      ctx.fillRect(0, 2, 4, 1);
      tex.refresh();
    }
    const alpha = theme.reducedMotion ? 0.45 : theme.isLight ? 0.55 : 0.72;
    return scene.add.tileSprite(width * 0.5, height * 0.5, width, height, key).setAlpha(alpha).setDepth(depth);
  }

  function applySparkBlend(emitter, theme) {
    if (!emitter || !theme) return emitter;
    if (!theme.isLight && Phaser.BlendModes && Phaser.BlendModes.ADD !== undefined) {
      emitter.setBlendMode(Phaser.BlendModes.ADD);
    }
    return emitter;
  }

  function cameraShake(scene, duration = 120, intensity = 0.0045, theme = null) {
    if (!scene || !scene.cameras || !scene.cameras.main) return;
    if (theme && theme.reducedMotion) return;
    scene.cameras.main.shake(duration, intensity);
  }

  function cameraFlash(scene, color, duration = 90, theme = null) {
    if (!scene || !scene.cameras || !scene.cameras.main || !color || !color.rgb) return;
    if (theme && theme.reducedMotion) return;
    const scale = theme && theme.isLight ? 0.25 : 0.35;
    const r = Math.round(color.rgb.r * scale);
    const g = Math.round(color.rgb.g * scale);
    const b = Math.round(color.rgb.b * scale);
    scene.cameras.main.flash(duration, r, g, b, false);
  }

  function cameraPunch(scene, zoom = 1.022, duration = 110, theme = null) {
    if (!scene || !scene.cameras || !scene.cameras.main) return;
    if (theme && theme.reducedMotion) return;
    const cam = scene.cameras.main;
    scene.tweens.killTweensOf(cam);
    cam.setZoom(zoom);
    scene.tweens.add({
      targets: cam,
      zoom: 1.0,
      duration,
      ease: "Quad.easeOut",
    });
  }

  function spawnRing(scene, x, y, colorInt, { startR = 10, endR = 68, duration = 260, lineWidth = 2.2, depth = 9, theme = null } = {}) {
    if (!scene || !scene.add) return null;
    const r0 = theme && theme.reducedMotion ? startR * 1.4 : startR;
    const r1 = theme && theme.reducedMotion ? endR * 0.65 : endR;
    const dur = theme && theme.reducedMotion ? Math.round(duration * 0.65) : duration;
    const ring = scene.add.circle(x, y, r0, colorInt, 0).setStrokeStyle(lineWidth, colorInt, 0.92).setDepth(depth);
    if (theme && !theme.isLight && Phaser.BlendModes) {
      ring.setBlendMode(Phaser.BlendModes.ADD);
    }
    scene.tweens.add({
      targets: ring,
      scale: r1 / Math.max(1, r0),
      alpha: 0,
      duration: dur,
      ease: "Cubic.easeOut",
      onComplete: () => {
        if (ring && ring.active) ring.destroy();
      },
    });
    return ring;
  }

  /* ── Zero-Asset Web Audio Retro Synth ─────────────────────────────────── */

  function createAudio() {
    let ctx = null;
    let master = null;
    let muted = false;
    try {
      muted = localStorage.getItem(MUTE_KEY) === "1";
    } catch (_) {
      muted = false;
    }

    function ensure() {
      if (muted) return null;
      if (!ctx) {
        const AudioCtx = window.AudioContext || window.webkitAudioContext;
        if (!AudioCtx) return null;
        try {
          ctx = new AudioCtx();
          const comp = ctx.createDynamicsCompressor();
          master = ctx.createGain();
          master.gain.value = 0.18;
          master.connect(comp);
          comp.connect(ctx.destination);
        } catch (_) {
          return null;
        }
      }
      if (ctx.state === "suspended") {
        ctx.resume().catch(() => {});
      }
      return ctx;
    }

    function tone({ wave = "triangle", freq = 440, freqEnd = null, duration = 0.06, gain = 0.7, delay = 0 }) {
      const ac = ensure();
      if (!ac || !master) return;
      const now = ac.currentTime + delay;
      const osc = ac.createOscillator();
      const env = ac.createGain();
      osc.type = wave;
      osc.frequency.setValueAtTime(Math.max(40, freq), now);
      if (freqEnd !== null && freqEnd > 0) {
        osc.frequency.exponentialRampToValueAtTime(Math.max(40, freqEnd), now + duration);
      }
      env.gain.setValueAtTime(0.0001, now);
      env.gain.linearRampToValueAtTime(gain, now + 0.005);
      env.gain.exponentialRampToValueAtTime(0.0001, now + duration);
      osc.connect(env);
      env.connect(master);
      osc.start(now);
      osc.stop(now + duration + 0.01);
    }

    return {
      unlock() {
        ensure();
      },
      isMuted() {
        return muted;
      },
      toggleMute() {
        muted = !muted;
        try {
          localStorage.setItem(MUTE_KEY, muted ? "1" : "0");
        } catch (_) {
          /* ignore */
        }
        return muted;
      },
      tone,
      paddleHit(offsetNorm = 0) {
        const base = 240 + Math.abs(offsetNorm) * 110;
        tone({ wave: "triangle", freq: base, freqEnd: base * 1.18, duration: 0.055, gain: 0.75 });
      },
      wallHit() {
        tone({ wave: "square", freq: 175, freqEnd: 155, duration: 0.028, gain: 0.35 });
      },
      steelHit() {
        tone({ wave: "square", freq: 620, freqEnd: 410, duration: 0.045, gain: 0.42 });
      },
      brickCrack() {
        tone({ wave: "triangle", freq: 440, freqEnd: 260, duration: 0.048, gain: 0.65 });
      },
      brickBreak(tier = 1, combo = 1) {
        const semi = Math.min(12, Math.max(0, combo - 1));
        const base = (310 + tier * 48) * Math.pow(2, semi / 12);
        tone({ wave: "triangle", freq: base, freqEnd: base * 1.12, duration: 0.075, gain: 0.72 });
      },
      launch() {
        tone({ wave: "square", freq: 220, freqEnd: 520, duration: 0.09, gain: 0.45 });
      },
      lifeLost() {
        tone({ wave: "sawtooth", freq: 310, freqEnd: 105, duration: 0.28, gain: 0.65 });
      },
      stageClear() {
        const notes = [523.25, 659.25, 783.99, 1046.5];
        notes.forEach((f, idx) => {
          tone({ wave: "triangle", freq: f, duration: 0.11, gain: 0.68, delay: idx * 0.08 });
        });
      },
      gameOver() {
        const notes = [261.63, 220.0, 164.81];
        notes.forEach((f, idx) => {
          tone({ wave: "sawtooth", freq: f, duration: 0.15, gain: 0.55, delay: idx * 0.12 });
        });
      },
      uiTick() {
        tone({ wave: "sine", freq: 580, duration: 0.018, gain: 0.35 });
      },
      pongHit(side = "p1", rally = 1, isSmash = false) {
        const semi = Math.min(14, Math.max(0, rally - 1));
        const base = (side === "p1" ? 260 : 294) * Math.pow(2, semi / 16);
        tone({
          wave: isSmash ? "sawtooth" : "triangle",
          freq: base,
          freqEnd: base * (isSmash ? 1.32 : 1.14),
          duration: isSmash ? 0.085 : 0.055,
          gain: isSmash ? 0.82 : 0.72,
        });
      },
      serveTick(isLaunch = false) {
        if (isLaunch) {
          tone({ wave: "square", freq: 330, freqEnd: 620, duration: 0.085, gain: 0.48 });
        } else {
          tone({ wave: "sine", freq: 440, duration: 0.03, gain: 0.28 });
        }
      },
      scorePoint(p1Scored = true, is1P = true) {
        if (!is1P || p1Scored) {
          tone({ wave: "triangle", freq: 523.25, duration: 0.08, gain: 0.65 });
          tone({ wave: "triangle", freq: 659.25, duration: 0.12, gain: 0.68, delay: 0.07 });
        } else {
          tone({ wave: "sawtooth", freq: 293.66, freqEnd: 174.61, duration: 0.19, gain: 0.56 });
        }
      },
      matchWin(playerWon = true) {
        if (playerWon) {
          const notes = [523.25, 659.25, 783.99, 1046.5];
          notes.forEach((f, idx) => {
            tone({ wave: "triangle", freq: f, duration: 0.12, gain: 0.72, delay: idx * 0.085 });
          });
        } else {
          const notes = [329.63, 261.63, 196.0];
          notes.forEach((f, idx) => {
            tone({ wave: "sawtooth", freq: f, duration: 0.16, gain: 0.58, delay: idx * 0.12 });
          });
        }
      },
      freewayStep(parity = 0) {
        const base = parity ? 245 : 210;
        tone({ wave: "triangle", freq: base, freqEnd: base * 1.22, duration: 0.022, gain: 0.18 });
      },
      freewayHorn(vehicleClass = "sedan") {
        if (vehicleClass === "semi") {
          tone({ wave: "sawtooth", freq: 155, duration: 0.16, gain: 0.24 });
          tone({ wave: "sawtooth", freq: 195, duration: 0.16, gain: 0.22 });
        } else if (vehicleClass === "racer") {
          tone({ wave: "sawtooth", freq: 520, freqEnd: 460, duration: 0.09, gain: 0.24 });
          tone({ wave: "sawtooth", freq: 655, freqEnd: 580, duration: 0.09, gain: 0.2 });
        } else {
          tone({ wave: "sawtooth", freq: 340, duration: 0.11, gain: 0.22 });
          tone({ wave: "sawtooth", freq: 428, duration: 0.11, gain: 0.2 });
        }
      },
      freewayCrash() {
        tone({ wave: "sawtooth", freq: 760, freqEnd: 240, duration: 0.12, gain: 0.42 });
        tone({ wave: "square", freq: 150, freqEnd: 56, duration: 0.22, gain: 0.62, delay: 0.03 });
      },
      freewayCross(streak = 1) {
        const semi = Math.min(5, Math.max(0, streak - 1));
        const scale = Math.pow(2, semi / 12);
        const notes = [523.25, 659.25, 783.99];
        notes.forEach((f, idx) => {
          tone({ wave: "triangle", freq: f * scale, duration: 0.075, gain: 0.65, delay: idx * 0.055 });
        });
      },
      freewayCountdown(secLeft = 10) {
        const freq = secLeft <= 3 ? 880 : 660;
        tone({ wave: "square", freq, duration: 0.04, gain: 0.34 });
      },
      freewayFinish(isNewBest = false) {
        if (isNewBest) {
          const notes = [523.25, 659.25, 783.99, 1046.5];
          notes.forEach((f, idx) => {
            tone({ wave: "triangle", freq: f, duration: 0.12, gain: 0.72, delay: idx * 0.08 });
          });
        } else {
          tone({ wave: "square", freq: 440, duration: 0.12, gain: 0.46 });
          tone({ wave: "square", freq: 330, duration: 0.2, gain: 0.48, delay: 0.13 });
        }
      },
    };
  }

  /* ── Unified Keyboard + Gamepad + Pointer Input (Zero Alt Conflicts) ──── */

  function createInput(audio) {
    const held = new Set();
    const heldCodes = new Set();
    const pressed = new Set();
    const prevPad = new Map();
    let pointerX = null;
    let pointerActive = false;
    let pointerTap = false;
    let pointerLeftY = null;
    let pointerRightY = null;
    const activePointers = new Map();

    const codeAction = (code) => {
      switch (code) {
        case "ArrowLeft":
        case "KeyA":
          return "left";
        case "ArrowRight":
        case "KeyD":
          return "right";
        case "ArrowUp":
        case "KeyW":
          return "up";
        case "ArrowDown":
        case "KeyS":
          return "down";
        case "Space":
        case "Enter":
          return "action";
        case "KeyP":
          return "pause";
        case "KeyR":
          return "restart";
        case "KeyT":
          return "setup";
        case "KeyM":
          return "mute";
        case "Escape":
          return "escape";
        default:
          return null;
      }
    };

    const onKeyDown = (e) => {
      // Sway owns Alt ($mod): never swallow Alt chords!
      if (e.altKey || e.metaKey) return;
      if (e.ctrlKey && (e.key === "q" || e.key === "Q")) return;
      const act = codeAction(e.code);
      if (!act) return;
      e.preventDefault();
      if (audio) audio.unlock();
      if (act === "left" || act === "right" || act === "up" || act === "down") {
        pointerActive = false;
        if (e.code === "KeyW" || e.code === "KeyS") pointerLeftY = null;
        if (e.code === "ArrowUp" || e.code === "ArrowDown") pointerRightY = null;
      }
      if (!held.has(act)) {
        pressed.add(act);
      }
      held.add(act);
      heldCodes.add(e.code);
    };

    const onKeyUp = (e) => {
      const act = codeAction(e.code);
      heldCodes.delete(e.code);
      if (!act) return;
      // Keep merged action held if its alias key is still down
      if (act === "up" && (heldCodes.has("KeyW") || heldCodes.has("ArrowUp"))) return;
      if (act === "down" && (heldCodes.has("KeyS") || heldCodes.has("ArrowDown"))) return;
      if (act === "left" && (heldCodes.has("KeyA") || heldCodes.has("ArrowLeft"))) return;
      if (act === "right" && (heldCodes.has("KeyD") || heldCodes.has("ArrowRight"))) return;
      held.delete(act);
    };

    const onBlur = () => {
      held.clear();
      heldCodes.clear();
      pointerActive = false;
      pointerLeftY = null;
      pointerRightY = null;
      activePointers.clear();
    };

    window.addEventListener("keydown", onKeyDown, { passive: false });
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);

    function enablePointerX(canvasEl, logicalW) {
      const mapX = (clientX) => {
        const rect = canvasEl.getBoundingClientRect();
        if (rect.width <= 0) return null;
        const norm = (clientX - rect.left) / rect.width;
        return Math.max(0, Math.min(logicalW, norm * logicalW));
      };
      const onDown = (e) => {
        if (audio) audio.unlock();
        pointerX = mapX(e.clientX);
        pointerActive = true;
        pointerTap = true;
      };
      const onMove = (e) => {
        if (e.pointerType === "mouse" && e.buttons === 0 && !pointerActive) return;
        pointerX = mapX(e.clientX);
        pointerActive = true;
      };
      canvasEl.addEventListener("pointerdown", onDown);
      canvasEl.addEventListener("pointermove", onMove);
    }

    function enablePointerY(canvasEl, logicalW, logicalH) {
      const mapPt = (clientX, clientY) => {
        const rect = canvasEl.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) return null;
        return {
          x: Math.max(0, Math.min(logicalW, ((clientX - rect.left) / rect.width) * logicalW)),
          y: Math.max(0, Math.min(logicalH, ((clientY - rect.top) / rect.height) * logicalH)),
        };
      };
      const applyPt = (id, pt) => {
        if (!pt) return;
        const side = pt.x < logicalW * 0.5 ? "left" : "right";
        activePointers.set(id, side);
        if (side === "left") pointerLeftY = pt.y;
        else pointerRightY = pt.y;
      };
      canvasEl.addEventListener("pointerdown", (e) => {
        if (audio) audio.unlock();
        applyPt(e.pointerId, mapPt(e.clientX, e.clientY));
      });
      canvasEl.addEventListener("pointermove", (e) => {
        if (e.pointerType === "mouse" && e.buttons === 0 && !activePointers.has(e.pointerId)) return;
        const pt = mapPt(e.clientX, e.clientY);
        if (!pt) return;
        const side = activePointers.get(e.pointerId) || (pt.x < logicalW * 0.5 ? "left" : "right");
        if (side === "left") pointerLeftY = pt.y;
        else pointerRightY = pt.y;
      });
      const clearPtr = (e) => {
        activePointers.delete(e.pointerId);
      };
      canvasEl.addEventListener("pointerup", clearPtr);
      canvasEl.addEventListener("pointercancel", clearPtr);
    }

    function poll() {
      const just = {
        action: pressed.has("action"),
        pause: pressed.has("pause"),
        restart: pressed.has("restart"),
        setup: pressed.has("setup"),
        mute: pressed.has("mute"),
        escape: pressed.has("escape"),
        left: pressed.has("left"),
        right: pressed.has("right"),
        up: pressed.has("up"),
        down: pressed.has("down"),
        pointerTap,
      };
      pressed.clear();
      pointerTap = false;

      let actionHeld = held.has("action");
      let axisX = (held.has("right") ? 1 : 0) - (held.has("left") ? 1 : 0);
      let axisY = (held.has("down") ? 1 : 0) - (held.has("up") ? 1 : 0);
      let p1AxisY = (heldCodes.has("KeyS") ? 1 : 0) - (heldCodes.has("KeyW") ? 1 : 0);
      let p2AxisY = (heldCodes.has("ArrowDown") ? 1 : 0) - (heldCodes.has("ArrowUp") ? 1 : 0);

      if (navigator.getGamepads) {
        const pads = navigator.getGamepads();
        let padSlot = 0;
        for (let i = 0; i < pads.length; i += 1) {
          const pad = pads[i];
          if (!pad) continue;
          const prev = prevPad.get(i) || {};
          const btn = (idx) => Boolean(pad.buttons && pad.buttons[idx] && pad.buttons[idx].pressed);
          const selectHeld = btn(8);
          const startHeld = btn(9);
          // Guard host.js Select+Start 600ms exit combo from triggering pause flicker
          const exitChord = selectHeld && startHeld;

          const stickX = pad.axes && Math.abs(pad.axes[0] || 0) > 0.2 ? pad.axes[0] : 0;
          const stickY = pad.axes && Math.abs(pad.axes[1] || 0) > 0.2 ? pad.axes[1] : 0;
          const dpadX = (btn(15) ? 1 : 0) - (btn(14) ? 1 : 0);
          const dpadY = (btn(13) ? 1 : 0) - (btn(12) ? 1 : 0);
          const padX = dpadX !== 0 ? dpadX : stickX;
          const padY = dpadY !== 0 ? dpadY : stickY;

          if (Math.abs(padX) > 0.01) {
            axisX = padX;
            pointerActive = false;
          }
          if (Math.abs(padY) > 0.01) {
            axisY = padY;
            if (padSlot === 0) {
              p1AxisY = padY;
              pointerLeftY = null;
            } else if (padSlot === 1) {
              p2AxisY = padY;
              pointerRightY = null;
            }
            pointerActive = false;
          }

          if (!exitChord) {
            const curA = btn(0);
            const curB = btn(1);
            const curY = btn(3);
            const curUp = padY < -0.5;
            const curDown = padY > 0.5;
            const curLeft = padX < -0.5;
            const curRight = padX > 0.5;
            if (curA) {
              actionHeld = true;
            }
            if (curA && !prev.a) {
              if (audio) audio.unlock();
              just.action = true;
            }
            if (curB && !prev.b) just.escape = true;
            if (curY && !prev.y) just.restart = true;
            if (startHeld && !prev.start) just.pause = true;
            if (curUp && !prev.up) just.up = true;
            if (curDown && !prev.down) just.down = true;
            if (curLeft && !prev.left) just.left = true;
            if (curRight && !prev.right) just.right = true;
            prevPad.set(i, {
              a: curA,
              b: curB,
              y: curY,
              start: startHeld,
              up: curUp,
              down: curDown,
              left: curLeft,
              right: curRight,
            });
          } else {
            prevPad.set(i, { a: btn(0), b: btn(1), y: btn(3), start: true });
          }
          padSlot += 1;
        }
      }

      return {
        axisX,
        axisY,
        p1AxisY,
        p2AxisY,
        actionHeld,
        pointerX: pointerActive ? pointerX : null,
        pointerLeftY,
        pointerRightY,
        justPressed: just,
      };
    }

    return { poll, enablePointerX, enablePointerY };
  }

  /* ── Cyberdeck HUD & Modal Shell ──────────────────────────────────────── */

  function createShell({ title, kpis = [], keys = [], onToggleMute }) {
    const root = document.getElementById("ha-root");
    const titleEl = document.getElementById("ha-title");
    const stageEl = document.getElementById("ha-stage");
    const kpisEl = document.getElementById("ha-kpis");
    const livesEl = document.getElementById("ha-lives");
    const soundBtn = document.getElementById("ha-sound-btn");
    const overlayEl = document.getElementById("ha-overlay");
    const keysLeftEl = document.getElementById("ha-keys-left");

    if (titleEl && title) titleEl.textContent = title;

    const kpiNodes = new Map();
    if (kpisEl) {
      kpisEl.textContent = "";
      for (const spec of kpis) {
        const wrap = document.createElement("span");
        wrap.className = "ha-kpi";
        if (spec.tone) wrap.dataset.tone = spec.tone;
        const lblFull = document.createElement("span");
        lblFull.className = "ha-kpi-label ha-kpi-full";
        lblFull.textContent = spec.label;
        const lblShort = document.createElement("span");
        lblShort.className = "ha-kpi-label ha-kpi-short";
        lblShort.textContent = spec.short || spec.label;
        const val = document.createElement("span");
        val.className = "ha-kpi-val";
        val.textContent = spec.initial || "0";
        wrap.append(lblFull, lblShort, val);
        kpisEl.append(wrap);
        kpiNodes.set(spec.id, { wrap, val, last: val.textContent, tone: spec.tone || "" });
      }
    }

    function setKeys(nextKeys) {
      if (!keysLeftEl) return;
      keysLeftEl.textContent = "";
      for (const k of nextKeys) {
        const span = document.createElement("span");
        span.className = k.optional ? "ha-key ha-key-optional" : "ha-key";
        const kbd = document.createElement("kbd");
        kbd.textContent = k.key;
        const txt = document.createTextNode(k.label);
        span.append(kbd, txt);
        keysLeftEl.append(span);
      }
    }
    setKeys(keys);

    if (soundBtn && onToggleMute) {
      soundBtn.addEventListener("click", () => {
        onToggleMute();
        soundBtn.blur();
      });
    }

    let lastStage = "";
    let lastLives = "";
    let lastMuted = null;
    let lastPhase = "";

    function setHud({ stage, values = {}, tones = {}, livesText, livesLow = false, muted, phase }) {
      if (root && phase && phase !== lastPhase) {
        root.dataset.phase = phase;
        lastPhase = phase;
      }
      if (stageEl && stage !== undefined && stage !== lastStage) {
        stageEl.textContent = stage;
        lastStage = stage;
      }
      for (const [id, nextVal] of Object.entries(values)) {
        const node = kpiNodes.get(id);
        if (!node) continue;
        const s = String(nextVal);
        if (s !== node.last) {
          node.val.textContent = s;
          node.last = s;
        }
      }
      for (const [id, tone] of Object.entries(tones)) {
        const node = kpiNodes.get(id);
        if (!node || node.tone === tone) continue;
        node.tone = tone;
        if (tone) node.wrap.dataset.tone = tone;
        else delete node.wrap.dataset.tone;
      }
      if (livesEl && livesText !== undefined && livesText !== lastLives) {
        livesEl.textContent = livesText;
        livesEl.dataset.low = livesLow ? "true" : "false";
        lastLives = livesText;
      }
      if (soundBtn && muted !== undefined && muted !== lastMuted) {
        soundBtn.textContent = muted ? "× MUTE" : "♪ ON";
        soundBtn.setAttribute("aria-pressed", muted ? "true" : "false");
        lastMuted = muted;
      }
    }

    function showOverlay({ badge, asciiArt, title: heading, subtitle, configRows = [], stats = [], actions = [] }) {
      if (!overlayEl) return;
      overlayEl.textContent = "";
      const card = document.createElement("div");
      card.className = "ha-card";

      if (badge) {
        const b = document.createElement("div");
        b.className = "ha-card-badge";
        b.textContent = badge;
        card.append(b);
      }
      if (asciiArt) {
        const pre = document.createElement("pre");
        pre.className = "ha-card-ascii";
        pre.textContent = asciiArt;
        card.append(pre);
      }
      if (heading) {
        const h1 = document.createElement("h1");
        h1.className = "ha-card-title";
        h1.textContent = heading;
        card.append(h1);
      }
      if (subtitle) {
        const p = document.createElement("p");
        p.className = "ha-card-sub";
        p.textContent = subtitle;
        card.append(p);
      }
      if (configRows.length > 0) {
        const box = document.createElement("div");
        box.className = "ha-config";
        for (const row of configRows) {
          const line = document.createElement("div");
          line.className = "ha-config-row";
          if (row.focused) line.dataset.focused = "true";
          if (row.disabled) line.dataset.disabled = "true";
          const lbl = document.createElement("span");
          lbl.className = "ha-config-label";
          lbl.textContent = row.focused ? `▸ ${row.label}` : `  ${row.label}`;
          const pills = document.createElement("div");
          pills.className = "ha-config-pills";
          for (const opt of row.options) {
            const btn = document.createElement("button");
            btn.type = "button";
            btn.className = "ha-pill";
            btn.textContent = opt.label;
            if (opt.active) btn.dataset.active = "true";
            if (row.disabled) btn.disabled = true;
            if (opt.onClick && !row.disabled) {
              btn.addEventListener("click", () => {
                opt.onClick();
                btn.blur();
              });
            }
            pills.append(btn);
          }
          line.append(lbl, pills);
          box.append(line);
        }
        card.append(box);
      }
      if (stats.length > 0) {
        const grid = document.createElement("div");
        grid.className = "ha-card-stats";
        for (const [k, v, tone] of stats) {
          const dk = document.createElement("span");
          dk.className = "ha-stat-k";
          dk.textContent = k;
          const dv = document.createElement("span");
          dv.className = "ha-stat-v";
          if (tone) dv.dataset.tone = tone;
          dv.textContent = String(v);
          grid.append(dk, dv);
        }
        card.append(grid);
      }
      if (actions.length > 0) {
        const row = document.createElement("div");
        row.className = "ha-card-actions";
        for (const act of actions) {
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = act.primary ? "ha-btn ha-btn-primary" : "ha-btn";
          if (act.key) {
            const kbd = document.createElement("kbd");
            kbd.textContent = act.key;
            btn.append(kbd);
          }
          btn.append(document.createTextNode(act.label));
          if (act.onClick) {
            btn.addEventListener("click", () => {
              act.onClick();
              btn.blur();
            });
          }
          row.append(btn);
        }
        card.append(row);
      }
      overlayEl.append(card);
      overlayEl.hidden = false;
    }

    function hideOverlay() {
      if (overlayEl) {
        overlayEl.hidden = true;
      }
    }

    return { setHud, setKeys, showOverlay, hideOverlay };
  }

  /* ── Persistence, Seeded PRNG & Native Host Exit ──────────────────────── */

  function quitToLibrary(shell) {
    if (window.Hayato && typeof window.Hayato.quit === "function") {
      window.Hayato.quit();
      return;
    }
    if (shell) {
      shell.showOverlay({
        badge: "HAYATO // ARCADE",
        title: "RETURNED TO LIBRARY",
        subtitle: "Standalone preview mode — close this browser tab to exit.",
      });
    }
  }

  const storage = {
    getBest(gameId) {
      try {
        return Math.max(0, Number(localStorage.getItem(`hayato.arcade.${gameId}.best`) || "0") || 0);
      } catch (_) {
        return 0;
      }
    },
    setBest(gameId, score) {
      const clean = Math.max(0, Math.floor(Number(score) || 0));
      try {
        localStorage.setItem(`hayato.arcade.${gameId}.best`, String(clean));
      } catch (_) {
        /* ignore */
      }
      return clean;
    },
  };

  function mulberry32(seed) {
    let a = seed >>> 0;
    return () => {
      a = (a + 0x6d2b79f5) >>> 0;
      let t = Math.imul(a ^ (a >>> 15), 1 | a);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }

  const api = Object.freeze({
    FONT_STACK,
    resolveTheme,
    createPhaserConfig,
    fontsReady,
    ascii: Object.freeze({
      bakeCanvasTexture,
      stampGlyphRow,
      drawRoundedRect,
      bakeSparkBank,
      emitSparks,
    }),
    fx: Object.freeze({
      applyCameraAtmosphere,
      applySpriteGlow,
      applySpriteShine,
      createScanlineOverlay,
      applySparkBlend,
      cameraShake,
      cameraFlash,
      cameraPunch,
      spawnRing,
    }),
    createAudio,
    createInput,
    createShell,
    quitToLibrary,
    storage,
    mulberry32,
  });

  Object.defineProperty(window, "HayatoArcade", {
    value: api,
    writable: false,
    configurable: false,
  });
})();
