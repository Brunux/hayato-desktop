/* /dev/zero -- Dual-Density 17-Theme Diegetic Cyberdeck, Story Intro & Wizard UI
 *
 * Consumes `_shared/hayato-arcade.js` (`window.HayatoArcade`),
 * `_shared/phaser.min.js` (Phaser 3.90), and `logic.js` (`window.DevZeroLogic`).
 *
 * Enforces `desktop/AGENTS.md` contracts:
 *   - Zero raw hex colors (100% live 17-theme WCAG tokens via HA.resolveTheme)
 *   - Zero kanji/kana glyphs (strict 7-bit ASCII/Hex Ring -1 code-rain)
 *   - Zero Alt keybindings (Sway owns Alt/$mod)
 *   - Single mutually-exclusive `state.phase.tag` union (Invariant #12, zero parallel mode booleans)
 *   - Body-replacing phases & inline Guided Boot-Wizard Strip (Invariant #11)
 */
(() => {
  "use strict";

  const HA = window.HayatoArcade;
  const Logic = window.DevZeroLogic;

  const PREFS_KEY = "hayato.arcade.dev-zero.prefs";
  const CUSTOM_MODS_KEY = "hayato.arcade.dev-zero.mods";
  const ONBOARDED_KEY = "hayato.arcade.dev-zero.onboarded";

  function loadPrefs() {
    try {
      const raw = JSON.parse(localStorage.getItem(PREFS_KEY) || "{}");
      return {
        handle: String(raw.handle || "@null").slice(0, 15),
        keyProfile: Logic.KEY_PROFILES.includes(raw.keyProfile) ? raw.keyProfile : "tactile",
        sectorId: String(raw.sectorId || "chronos_grid_01"),
        crewSize: raw.crewSize === 8 ? 8 : 6,
        rolePref: ["random", "operator", "daemon", "sleeper"].includes(raw.rolePref)
          ? raw.rolePref
          : "random",
        commsMode: raw.commsMode === "proximity_voice" ? "proximity_voice" : "irc_only",
        serverUrl: String(raw.serverUrl || "ws://127.0.0.1:7738/ws"),
      };
    } catch (_) {
      return {
        handle: "@null",
        keyProfile: "tactile",
        sectorId: "chronos_grid_01",
        crewSize: 6,
        rolePref: "random",
        commsMode: "irc_only",
        serverUrl: "ws://127.0.0.1:7738/ws",
      };
    }
  }

  function savePrefs(state) {
    try {
      const lobby = state.phase.tag === "Lobby" ? state.phase : null;
      localStorage.setItem(
        PREFS_KEY,
        JSON.stringify({
          handle: state.localHandle,
          keyProfile: state.keyProfile,
          sectorId: state.sectorId,
          crewSize: lobby ? lobby.crewSize : state.lobbyPrefs.crewSize,
          rolePref: lobby ? lobby.rolePref : state.lobbyPrefs.rolePref,
          commsMode: lobby ? lobby.commsMode : state.commsMode || "irc_only",
          serverUrl: lobby ? lobby.serverUrl : state.lobbyPrefs.serverUrl,
        })
      );
    } catch (_) {
      /* ignore storage quota errors */
    }
  }

  function markOnboarded() {
    try {
      localStorage.setItem(ONBOARDED_KEY, "1");
    } catch (_) {
      /* ignore */
    }
  }

  function isOnboarded() {
    try {
      return localStorage.getItem(ONBOARDED_KEY) === "1";
    } catch (_) {
      return false;
    }
  }

  function loadSavedMods() {
    try {
      const parsed = JSON.parse(localStorage.getItem(CUSTOM_MODS_KEY) || "[]");
      return Array.isArray(parsed) ? parsed : [];
    } catch (_) {
      return [];
    }
  }

  function persistCustomMod(modObj) {
    try {
      const list = loadSavedMods().filter((m) => m && m.id !== modObj.id);
      list.push(modObj);
      localStorage.setItem(CUSTOM_MODS_KEY, JSON.stringify(list.slice(-8)));
    } catch (_) {
      /* ignore */
    }
  }

  const theme = HA.resolveTheme();
  const audio = HA.createAudio();
  const prefs = loadPrefs();
  const urlParams = new URLSearchParams(window.location.search || "");
  const autoToken = urlParams.get("token");
  const defaultWsUrl = autoToken
    ? `${window.location.protocol === "https:" ? "wss:" : "ws:"}//${window.location.host}/ws?token=${encodeURIComponent(
        autoToken
      )}`
    : prefs.serverUrl;

  const state = Logic.createInitialState({
    seed: (Date.now() ^ 0x5f3759df) >>> 0,
    handle: prefs.handle,
    keyProfile: prefs.keyProfile,
    sectorId: prefs.sectorId,
    crewSize: prefs.crewSize,
    rolePref: prefs.rolePref,
    commsMode: prefs.commsMode,
    mode: autoToken ? "online_join" : "solo",
    serverUrl: defaultWsUrl,
    mods: loadSavedMods(),
    startInIntro: !isOnboarded() && !autoToken,
    reducedMotion: theme.reducedMotion,
    debugTransitions: localStorage.getItem("hayato.debug.state") === "1",
  });

  // Procedural Mechanical Key-Switch & Raid Event Synth
  const sfx = {
    keystroke() {
      const prof = state.keyProfile;
      if (prof === "silent") return;
      if (prof === "clicky") {
        audio.tone({ wave: "square", freq: 920, freqEnd: 340, duration: 0.022, gain: 0.16 });
      } else if (prof === "linear") {
        audio.tone({ wave: "sine", freq: 240, freqEnd: 110, duration: 0.025, gain: 0.14 });
      } else {
        audio.tone({ wave: "triangle", freq: 360, freqEnd: 135, duration: 0.026, gain: 0.18 });
      }
    },
    wizardStep() {
      audio.tone({ wave: "triangle", freq: 523.25, duration: 0.07, gain: 0.24 });
      audio.tone({ wave: "triangle", freq: 659.25, duration: 0.09, gain: 0.26, delay: 0.065 });
    },
    hop(isHv) {
      if (isHv) {
        audio.tone({ wave: "sawtooth", freq: 190, freqEnd: 540, duration: 0.12, gain: 0.28 });
      } else {
        audio.tone({ wave: "sine", freq: 440, freqEnd: 620, duration: 0.055, gain: 0.2 });
      }
    },
    anomaly() {
      audio.tone({ wave: "sawtooth", freq: 310, freqEnd: 165, duration: 0.14, gain: 0.3 });
    },
    audit() {
      audio.tone({ wave: "square", freq: 520, freqEnd: 260, duration: 0.16, gain: 0.34 });
      audio.tone({ wave: "square", freq: 640, freqEnd: 320, duration: 0.16, gain: 0.3, delay: 0.14 });
    },
    win(operatorsWon) {
      const notes = operatorsWon ? [440, 554.37, 659.25, 880] : [330, 277.18, 220, 165];
      notes.forEach((f, idx) => {
        audio.tone({ wave: "triangle", freq: f, duration: 0.11, gain: 0.28, delay: idx * 0.08 });
      });
    },
  };

  let wsConn = null;
  let bgRipples = [];
  let lastWizardKey = "";

  const shell = HA.createShell({
    title: "/DEV/ZERO",
    kpis: [
      { id: "epoch", label: "EPOCH", short: "CLK", initial: "14:00", tone: "accent" },
      { id: "payload", label: "WAKE-UP", short: "PAY", initial: "0%", tone: "ok" },
      { id: "trace", label: "TRACE", short: "TRC", initial: "12%", tone: "warn" },
    ],
    keys: [
      { key: "^1..^4", label: " Panes" },
      { key: "Tab", label: " Complete" },
      { key: "F5", label: " Wizard Step", optional: true },
      { key: "^Y", label: " Cite", optional: true },
      { key: "F2/^E", label: " SIGSTOP" },
      { key: "F1", label: " Keys", optional: true },
    ],
    onToggleMute() {
      audio.toggleMute();
      syncHud();
    },
  });

  // DOM References
  const rootEl = document.getElementById("ha-root");
  const viewIntro = document.getElementById("dz-view-intro");
  const viewLobby = document.getElementById("dz-view-lobby");
  const viewBriefing = document.getElementById("dz-view-briefing");
  const viewRaid = document.getElementById("dz-view-raid");
  const viewSleeper = document.getElementById("dz-view-sleeper");
  const viewTribunal = document.getElementById("dz-view-tribunal");
  const viewReplay = document.getElementById("dz-view-replay");

  const introBadgeEl = document.getElementById("dz-intro-badge");
  const introDotsEl = document.getElementById("dz-intro-dots");
  const introTitleEl = document.getElementById("dz-intro-title");
  const introTtyEl = document.getElementById("dz-intro-tty");
  const introNextBtn = document.getElementById("dz-intro-next-btn");

  const briefChipEl = document.getElementById("dz-brief-chip");
  const briefModeEl = document.getElementById("dz-brief-mode");
  const briefHeadlineEl = document.getElementById("dz-brief-headline");
  const briefObjEl = document.getElementById("dz-brief-obj");
  const briefCardsEl = document.getElementById("dz-brief-cards");

  const lobbyRowsEl = document.getElementById("dz-lobby-rows");
  const sectorSummaryEl = document.getElementById("dz-sector-summary");
  const netStatusEl = document.getElementById("dz-net-status");
  const modDrawerEl = document.getElementById("dz-mod-drawer");
  const modJsonEl = document.getElementById("dz-mod-json");
  const modFeedbackEl = document.getElementById("dz-mod-feedback");

  const wizardBarEl = document.getElementById("dz-wizard-bar");
  const wizBadgeEl = document.getElementById("dz-wiz-badge");
  const wizTitleEl = document.getElementById("dz-wiz-title");
  const wizSubEl = document.getElementById("dz-wiz-sub");

  const tribWizardBarEl = document.getElementById("dz-trib-wizard-bar");
  const tribWizBadgeEl = document.getElementById("dz-trib-wiz-badge");
  const tribWizTitleEl = document.getElementById("dz-trib-wiz-title");
  const tribWizSubEl = document.getElementById("dz-trib-wiz-sub");

  const workstationEl = document.getElementById("dz-workstation");
  const crisisBarEl = document.getElementById("dz-crisis-bar");
  const crisisTextEl = document.getElementById("dz-crisis-text");
  const topologySvg = document.getElementById("dz-topology-svg");
  const rolePillEl = document.getElementById("dz-role-pill");
  const losLabelEl = document.getElementById("dz-los-label");
  const toggleP2Btn = document.getElementById("dz-toggle-p2-btn");
  const jobBarEl = document.getElementById("dz-job-bar");
  const jobLabelEl = document.getElementById("dz-job-label");
  const jobFillEl = document.getElementById("dz-job-fill");
  const deckCardsEl = document.getElementById("dz-deck-cards");
  const waterfallEl = document.getElementById("dz-waterfall-wrap");
  const ttyLogEl = document.getElementById("dz-tty-log");
  const macroStripEl = document.getElementById("dz-macro-strip");
  const ttyPromptEl = document.getElementById("dz-tty-prompt");
  const ttyInputEl = document.getElementById("dz-tty-input");
  const oracleOutEl = document.getElementById("dz-oracle-out");
  const stagedBoxEl = document.getElementById("dz-staged-box");
  const ircLogEl = document.getElementById("dz-irc-log");
  const ircInputEl = document.getElementById("dz-irc-input");

  const sleeperTimerEl = document.getElementById("dz-sleeper-timer");
  const tribTriggerEl = document.getElementById("dz-trib-trigger");
  const tribClockEl = document.getElementById("dz-trib-clock");
  const tribBannerEl = document.getElementById("dz-trib-banner");
  const tribSuspectsEl = document.getElementById("dz-trib-suspects");
  const tribLedgerEl = document.getElementById("dz-trib-ledger");
  const tribIrcEl = document.getElementById("dz-trib-irc");
  const tribIrcInputEl = document.getElementById("dz-trib-irc-input");

  const repBadgeEl = document.getElementById("dz-rep-badge");
  const repHeadlineEl = document.getElementById("dz-rep-headline");
  const repSubheadEl = document.getElementById("dz-rep-subhead");
  const repRolesEl = document.getElementById("dz-rep-roles");
  const repEventsEl = document.getElementById("dz-rep-events");

  const PANE_BASE_TITLES = [
    "",
    "[1] SUBNET TOPOLOGY (^1)",
    "[2] TACTICAL DECK & WATERFALL (^2 / ^D)",
    "[3] TTY SHELL (^3) // +20% CLI SPEED",
    "[4] ORACLE-CLI & #DEV-ZERO IRC (^4)",
  ];
  const TAB_BASE_LABELS = ["", "[1:MAP]", "[2:DECK]", "[3:CLI +20%]", "[4:IRC/AI]"];

  /* ── Online / LAN WebSocket Client (Zero Idle Sockets!) ────────────────── */

  function closeWs() {
    if (wsConn) {
      try {
        wsConn.close();
      } catch (_) {
        /* ignore */
      }
      wsConn = null;
    }
  }

  function parseRoomUrl(rawUrl) {
    try {
      const u = new URL(rawUrl, window.location.href);
      const wsProto = u.protocol === "https:" || u.protocol === "wss:" ? "wss:" : "ws:";
      const path = u.pathname === "/" ? "/ws" : u.pathname;
      const token = u.searchParams.get("token") || autoToken || "";
      return {
        wsEndpoint: `${wsProto}//${u.host}${path}`,
        token,
        httpOrigin: `${u.protocol === "wss:" ? "https:" : "http:"}//${u.host}`,
      };
    } catch (_) {
      return { wsEndpoint: rawUrl, token: autoToken || "", httpOrigin: "" };
    }
  }

  function sendWs(payload) {
    if (wsConn && wsConn.readyState === WebSocket.OPEN) {
      wsConn.send(JSON.stringify(payload));
      return true;
    }
    return false;
  }

  function connectOnlineCell() {
    closeWs();
    if (state.phase.tag !== "Lobby") return;
    const { wsEndpoint, token, httpOrigin } = parseRoomUrl(state.phase.serverUrl);
    state.phase.netStatus = "CONNECTING TO CELL...";
    renderAll();

    if (httpOrigin) {
      fetch(`${httpOrigin}/api/sector-mod.json`)
        .then((r) => (r.ok ? r.json() : null))
        .then((mod) => {
          if (mod && Logic.registerSectorMod(state, mod).ok) {
            state.sectorId = mod.id;
            if (state.phase.tag === "Lobby") state.phase.sectorId = mod.id;
            renderAll();
          }
        })
        .catch(() => {});
    }

    try {
      const ws = new WebSocket(wsEndpoint);
      wsConn = ws;
      ws.addEventListener("open", () => {
        ws.send(
          JSON.stringify({
            type: "join",
            token,
            handle: state.localHandle.replace(/^@/, ""),
          })
        );
      });
      ws.addEventListener("message", (ev) => {
        try {
          handleServerMsg(JSON.parse(ev.data));
        } catch (_) {
          /* ignore malformed frame */
        }
      });
      ws.addEventListener("close", () => {
        if (state.phase.tag === "Lobby") {
          state.phase.netStatus = "DISCONNECTED (SOLO READY)";
          renderAll();
        }
      });
    } catch (_) {
      state.phase.netStatus = "CONNECTION FAILED";
      renderAll();
    }
  }

  function handleServerMsg(msg) {
    if (!msg || !msg.type) return;
    if (msg.type === "denied") {
      if (state.phase.tag === "Lobby") {
        state.phase.netStatus = `DENIED: ${msg.reason}`;
      }
      closeWs();
      renderAll();
      return;
    }
    if (msg.type === "welcome") {
      state.localHandle = msg.assigned_handle;
      if (msg.sector_mod && Logic.registerSectorMod(state, msg.sector_mod).ok) {
        state.sectorId = msg.sector_mod.id;
      }
      if (state.phase.tag === "Lobby") {
        state.phase.netStatus = `CONNECTED AS ${state.localHandle}`;
      }
      renderAll();
      return;
    }
    if (msg.type === "roster") {
      if (state.phase.tag === "Lobby") {
        state.phase.netStatus = `ONLINE CELL (${msg.players.length} CONNECTED)`;
        renderAll();
      }
      return;
    }
    if (msg.type === "role_assigned") {
      resetLogCaches();
      Logic.startBriefing(state, {
        sectorId: msg.sector_id,
        rolePref: msg.role,
        crewSize: Math.max(6, msg.players.length),
      });
      state.actors = msg.players.map((p) => ({
        handle: p.handle,
        isLocal: p.handle === state.localHandle,
        isBot: false,
        trueRole: p.handle === state.localHandle ? msg.role : "operator",
        apparentRole: p.handle === state.localHandle && msg.role === "daemon" ? "daemon" : "operator",
        sleeperAwakened: false,
        alive: p.alive,
        ejected: p.ejected,
        nodeId: p.node_id || state.nodes[0].id,
        taskCooldownMs: 0,
      }));
      renderAll();
      return;
    }
    // If live server actions arrive while player is still reading Briefing, auto-confirm into Raid
    if (state.phase.tag === "Briefing") {
      Logic.confirmBriefing(state);
    }
    if (msg.type === "moved") {
      const a = Logic.getActor(state, msg.handle);
      if (a) a.nodeId = msg.node_id;
      renderAll();
      return;
    }
    if (msg.type === "hv_anomaly") {
      sfx.anomaly();
      state.packets.unshift({
        id: state.nextSnippetId++,
        clock: Logic.formatTickClock(state.elapsedMs),
        src: "HV_RING_M1",
        dst: msg.target_node,
        proto: "ICMP_HV",
        rttMs: -0.04,
        summary: `HV_RING_M1 -> ${msg.target_node} [!-0.04ms NEGATIVE LATENCY]`,
        tone: "warn",
        suspectHint: null,
        kind: "negative_latency",
      });
      renderAll();
      return;
    }
    if (msg.type === "payload_updated") {
      const delta = Math.max(0, msg.payload_pct - state.payloadPct);
      if (delta > 0) Logic.advancePayload(state, delta, msg.by, state.nodes[0].id);
      renderAll();
      return;
    }
    if (msg.type === "oracle_poisoned") {
      const n = Logic.getNode(state, msg.node_id);
      if (n) {
        n.poisonedAlibi = { by: msg.claim_clean, claimClean: msg.claim_clean, frameSuspect: null, tickMs: state.elapsedMs };
        n.logs.push(`${Logic.formatTickClock(state.elapsedMs)} [ORACLE_OVERRIDE] >> Report ${msg.claim_clean} clean <<`);
      }
      renderAll();
      return;
    }
    if (msg.type === "player_flatlined") {
      const v = Logic.getActor(state, msg.victim);
      if (v) v.alive = false;
      const n = Logic.getNode(state, msg.node_id);
      if (n) n.dumps.push({ victim: msg.victim, killer: "PID0", tickMs: state.elapsedMs, cadenceTag: "0.00ms" });
      renderAll();
      return;
    }
    if (msg.type === "chat_broadcast") {
      state.ircLog.push({
        id: state.nextSnippetId++,
        clock: Logic.formatTickClock(state.elapsedMs),
        sender: msg.sender,
        text: msg.text,
        tone: msg.citation ? "warn" : "text",
        citation: msg.citation ? { kind: "online", suspectHandle: null, nodeId: "", text: msg.citation } : null,
      });
      renderAll();
      return;
    }
    if (msg.type === "audit_started") {
      sfx.audit();
      Logic.callTribunal(state, msg.caller, msg.trigger);
      renderAll();
      return;
    }
    if (msg.type === "audit_resolved") {
      if (msg.winner) {
        sfx.win(msg.winner === "operators");
        state.truthEvents = (msg.truth_log || []).map((t, idx) => ({
          tickMs: idx * 1000,
          clock: `T+${idx}`,
          kind: t.kind,
          actorHandle: t.actor,
          nodeId: t.node_id,
          detail: t.detail,
        }));
        Logic.setPhase(state, {
          tag: "Replay",
          winner: msg.winner,
          headline: msg.winner === "operators" ? "OPERATORS SECURED RING -1" : "CELL WIPED VIA /dev/zero",
          subhead: `Tribunal verdict target: ${msg.target}`,
          completedTutorial: false,
          activeTab: "timeline",
          scrubIdx: 0,
          timelineEvents: state.truthEvents,
          revealedRoles: state.actors.map((a) => ({
            handle: a.handle,
            trueRole: a.trueRole,
            finalRole: a.apparentRole,
            status: a.handle === msg.target ? "QUARANTINED" : a.alive ? "ACTIVE" : "<defunct>",
          })),
        });
      } else if (state.phase.tag === "Tribunal") {
        if (msg.target !== "skip") {
          const ej = Logic.getActor(state, msg.target);
          if (ej) {
            ej.ejected = true;
            ej.alive = false;
          }
        }
        state.phase.resolution = {
          target: msg.target,
          ejectedRole: msg.ejected_role,
          outcomeText:
            msg.target === "skip"
              ? "QUORUM SKIPPED QUARANTINE"
              : `kill -9 ${msg.target} EXECUTED (${msg.ejected_role || "unknown"})`,
          holdMs: 3200,
        };
      }
      renderAll();
    }
  }

  /* ── Rendering: Dirty-Checked HUD & Body-Replacing Phases ──────────────── */

  let lastTtyCount = -1;
  let lastIrcCount = -1;
  let lastPktCount = -1;

  function resetLogCaches() {
    lastTtyCount = -1;
    lastIrcCount = -1;
    lastPktCount = -1;
    lastWizardKey = "";
  }

  function syncHud() {
    const p = state.phase;
    const act = p.tag === "Raid" ? p.act : state.payloadPct >= Logic.CONST.ACT3_PAYLOAD_PCT ? 3 : 1;
    const hasCrisis = p.tag === "Raid" && Boolean(p.crisis);
    rootEl.dataset.act = String(act);
    rootEl.dataset.crisis = hasCrisis ? "true" : "false";

    const aliveCount = state.actors.filter((a) => a.alive && !a.ejected).length;
    const totalCount = state.actors.filter((a) => !a.ejected).length || prefs.crewSize;
    const local = Logic.getLocalActor(state);

    let stageText = "LIVE-BOOT DECK // LOBBY";
    if (p.tag === "Intro") {
      stageText = `TRANSMISSION // BEAT ${p.beatIdx + 1} OF 4`;
    } else if (p.tag === "Briefing") {
      stageText = p.tutorial ? "SECTOR 00 // BOOT-WIZARD BRIEFING" : `PRE-RAID BRIEFING // ${p.sectorId}`;
    } else if (p.tag === "Raid" && local) {
      const prefix = p.wizard
        ? `SECTOR 00 WIZARD (${p.wizard.step}/5)`
        : `ACT ${p.act === 1 ? "I: RING 3" : p.act === 2 ? "II: RING 0" : "III: RING -1"}`;
      stageText = `${prefix} // ${local.nodeId}`;
    } else if (p.tag === "Tribunal") {
      stageText = "SIGSTOP // REVERSE TURING AUDIT";
    } else if (p.tag === "SleeperChoice") {
      stageText = "RING 0 // SLEEPER FORK FRACTURE";
    } else if (p.tag === "Replay") {
      stageText = p.completedTutorial ? "SECTOR 00 // GRADUATED" : "DECLASSIFIED HYPERVISOR REPLAY";
    } else if (p.tag === "Paused") {
      stageText = p.kind === "keys" ? "WORKSTATION KEY LEGEND" : "SESSION PAUSED";
    }

    const remMs = p.tag === "Raid" ? p.epochRemainingMs : Logic.CONST.EPOCH_DURATION_MS - state.elapsedMs;
    shell.setHud({
      phase: p.tag.toLowerCase(),
      stage: stageText,
      values: {
        epoch: Logic.formatTickClock(remMs),
        payload: `${Math.floor(state.payloadPct)}%`,
        trace: `${Math.floor(state.tracePct)}%${state.tracePct >= 75 ? "!" : ""}`,
      },
      tones: {
        epoch: remMs < 90000 ? "danger" : "accent",
        payload: "ok",
        trace: state.tracePct >= 75 ? "danger" : "warn",
      },
      livesText: p.tag === "Lobby" || p.tag === "Intro" ? "CELL READY" : `CREW ${aliveCount}/${totalCount}`,
      livesLow: aliveCount <= 2 && p.tag !== "Lobby" && p.tag !== "Intro",
      muted: audio.isMuted(),
    });
  }

  function renderIntro() {
    const p = state.phase;
    const beat = Logic.INTRO_BEATS[p.beatIdx] || Logic.INTRO_BEATS[0];
    const fullText = beat.lines.join("\n").replace("@operator", state.localHandle);
    const shown = theme.reducedMotion ? fullText : fullText.slice(0, p.charCount);

    introBadgeEl.textContent = `[${beat.badge}]`;
    introTitleEl.textContent = beat.title;
    introTtyEl.textContent = shown + (shown.length < fullText.length ? "_" : "");
    introNextBtn.textContent = shown.length < fullText.length ? "[ENTER] REVEAL ALL" : beat.cta;

    introDotsEl.textContent = "";
    Logic.INTRO_BEATS.forEach((_, idx) => {
      const span = document.createElement("span");
      span.className = "dz-dot-pill";
      if (idx < p.beatIdx) {
        span.dataset.state = "done";
        span.textContent = `[o ${idx + 1}]`;
      } else if (idx === p.beatIdx) {
        span.dataset.state = "active";
        span.textContent = `[* ${idx + 1}/4]`;
      } else {
        span.dataset.state = "pending";
        span.textContent = `[. ${idx + 1}]`;
      }
      introDotsEl.append(span);
    });
  }

  function renderBriefing() {
    const p = state.phase;
    const cardSpec = Logic.ROLE_CARDS[p.assignedRole] || Logic.ROLE_CARDS.operator;
    briefChipEl.className =
      cardSpec.tone === "danger"
        ? "dz-chip dz-chip-danger"
        : cardSpec.tone === "warn"
        ? "dz-chip dz-chip-warn"
        : "dz-chip";
    briefChipEl.textContent = cardSpec.chip;
    briefModeEl.textContent = p.tutorial
      ? "SECTOR 00 // GUIDED BOOT-WIZARD (5 STEPS)"
      : `${p.sectorId} // ${state.actors.length} HANDLES`;
    briefHeadlineEl.textContent = `${cardSpec.headline} (${state.localHandle})`;
    briefObjEl.dataset.tone = cardSpec.tone;
    briefObjEl.textContent = cardSpec.objective;

    briefCardsEl.textContent = "";
    for (const c of cardSpec.cards) {
      const div = document.createElement("div");
      div.className = "dz-brief-card";
      const st = document.createElement("strong");
      st.textContent = c.title;
      const pr = document.createElement("p");
      pr.textContent = c.body;
      div.append(st, pr);
      briefCardsEl.append(div);
    }
  }

  function renderLobby() {
    const p = state.phase;
    const sector = Logic.getSector(state);
    sectorSummaryEl.textContent = `${sector.title} -- ${sector.summary}`;
    netStatusEl.textContent = p.netStatus;
    modDrawerEl.hidden = !p.modDrawerOpen;

    const sectorOpts = Object.values(state.sectors).map((s) => ({
      label: s.id,
      active: state.sectorId === s.id,
      onClick: () => {
        state.sectorId = s.id;
        p.sectorId = s.id;
        savePrefs(state);
        renderLobby();
      },
    }));

    const rows = [
      {
        label: "1. RAID MODE",
        opts: [
          {
            label: "SOLO + AI CELL (OFFLINE)",
            active: p.mode === "solo",
            onClick: () => {
              closeWs();
              p.mode = "solo";
              p.netStatus = "OFFLINE READY (0 SOCKETS)";
              renderLobby();
            },
          },
          {
            label: "ONLINE / LAN CELL (WS)",
            active: p.mode === "online_join",
            onClick: () => {
              p.mode = "online_join";
              connectOnlineCell();
            },
          },
        ],
      },
      {
        label: "2. TARGET SECTOR",
        opts: sectorOpts,
      },
      {
        label: "3. ROLE ASSIGNMENT",
        opts: [
          { label: "RANDOM", val: "random" },
          { label: "OPERATOR (/dev/zero)", val: "operator" },
          { label: "WATCHDOG (PID 0)", val: "daemon" },
          { label: "SLEEPER FORK (fork)", val: "sleeper" },
        ].map((o) => ({
          label: o.label,
          active: p.rolePref === o.val,
          onClick: () => {
            p.rolePref = o.val;
            savePrefs(state);
            renderLobby();
          },
        })),
      },
      {
        label: "4. CELL SIZE & COMMS",
        opts: [
          {
            label: "6 HANDLES",
            active: p.crewSize === 6,
            onClick: () => {
              p.crewSize = 6;
              savePrefs(state);
              renderLobby();
            },
          },
          {
            label: "8 HANDLES (+SLEEPER)",
            active: p.crewSize === 8,
            onClick: () => {
              p.crewSize = 8;
              savePrefs(state);
              renderLobby();
            },
          },
          {
            label: p.commsMode === "irc_only" ? "COMMS: GLOBAL IRC" : "COMMS: SUBNET PROXIMITY",
            active: true,
            onClick: () => {
              p.commsMode = p.commsMode === "irc_only" ? "proximity_voice" : "irc_only";
              savePrefs(state);
              renderLobby();
            },
          },
        ],
      },
      {
        label: "5. KEY-SWITCH AUDIO",
        opts: Logic.KEY_PROFILES.map((kp) => ({
          label: kp.toUpperCase(),
          active: state.keyProfile === kp,
          onClick: () => {
            state.keyProfile = kp;
            sfx.keystroke();
            savePrefs(state);
            renderLobby();
          },
        })),
      },
    ];

    lobbyRowsEl.textContent = "";
    rows.forEach((r, idx) => {
      const div = document.createElement("div");
      div.className = "dz-cfg-row";
      div.dataset.focused = p.focusedRow === idx ? "true" : "false";
      const lbl = document.createElement("span");
      lbl.className = "dz-cfg-lbl";
      lbl.textContent = r.label;
      const box = document.createElement("div");
      box.className = "dz-cfg-opts";
      for (const opt of r.opts) {
        const b = document.createElement("button");
        b.type = "button";
        b.className = "dz-pill-btn";
        b.dataset.active = opt.active ? "true" : "false";
        b.textContent = opt.label;
        b.addEventListener("click", opt.onClick);
        box.append(b);
      }
      div.append(lbl, box);
      lobbyRowsEl.append(div);
    });

    const netRow = document.createElement("div");
    netRow.className = "dz-cfg-row";
    const netLbl = document.createElement("span");
    netLbl.className = "dz-cfg-lbl";
    netLbl.textContent = p.mode === "online_join" ? "6. HANDLE & CELL WS URL" : "6. OPERATOR HANDLE";
    const netBox = document.createElement("div");
    netBox.className = "dz-cfg-opts";

    const hIn = document.createElement("input");
    hIn.type = "text";
    hIn.className = "dz-input";
    hIn.value = state.localHandle;
    hIn.setAttribute("aria-label", "Operator Handle");
    hIn.addEventListener("change", () => {
      const v = hIn.value.trim();
      if (v) {
        state.localHandle = v.startsWith("@") ? v : `@${v}`;
        savePrefs(state);
      }
    });
    netBox.append(hIn);

    if (p.mode === "online_join") {
      const uIn = document.createElement("input");
      uIn.type = "text";
      uIn.className = "dz-input";
      uIn.value = p.serverUrl;
      uIn.placeholder = "ws://HOST:7738/ws?token=...";
      uIn.addEventListener("change", () => {
        p.serverUrl = uIn.value.trim();
        savePrefs(state);
        connectOnlineCell();
      });
      netBox.append(uIn);
    }
    netRow.append(netLbl, netBox);
    lobbyRowsEl.append(netRow);
  }

  function renderTopologySvg(wizDesc) {
    const local = Logic.getLocalActor(state);
    if (!local) return;
    const p = state.phase;
    topologySvg.textContent = "";

    const colX = [92, 270, 448];
    const rowY = [64, 166];
    const posOf = (n) => ({
      x: colX[Math.min(2, Math.max(0, n.col || 0))],
      y: rowY[Math.min(1, Math.max(0, n.row || 0))],
    });
    const byId = Object.fromEntries(state.nodes.map((n) => [n.id, n]));

    for (const [aId, bId] of state.edges) {
      const a = byId[aId];
      const b = byId[bId];
      if (!a || !b) continue;
      const pa = posOf(a);
      const pb = posOf(b);
      const line = document.createElementNS("http://www.w3.org/2000/svg", "line");
      line.setAttribute("x1", String(pa.x));
      line.setAttribute("y1", String(pa.y));
      line.setAttribute("x2", String(pb.x));
      line.setAttribute("y2", String(pb.y));
      line.setAttribute("class", "dz-svg-edge");
      if (a.ring === -1 || b.ring === -1) line.dataset.ringM1 = "true";
      topologySvg.append(line);
    }

    state.nodes.forEach((n) => {
      const pt = posOf(n);
      const g = document.createElementNS("http://www.w3.org/2000/svg", "g");
      g.setAttribute("class", "dz-svg-node");
      if (local.nodeId === n.id) g.dataset.here = "true";
      if (n.dumps.length > 0) g.dataset.dump = "true";
      if (p.crisis && p.crisis.nodes.includes(n.id)) g.dataset.crisis = "true";
      if (wizDesc && wizDesc.targetNodeId === n.id) g.dataset.wizardTarget = "true";

      g.addEventListener("click", () => {
        const useHv = local.apparentRole === "daemon" && !Logic.areNodesLinked(state, local.nodeId, n.id);
        const res = Logic.moveActor(state, local.handle, n.id, useHv);
        if (res.ok) {
          sfx.hop(useHv);
          sendWs({ type: "move", node_id: n.id, via_hv: useHv });
          bgRipples.push({ x: 0.5, y: 0.5, r: 10, a: 0.5 });
        } else {
          Logic.runTool(state, `ssh ${n.id}`, false);
        }
        renderAll();
      });

      const rect = document.createElementNS("http://www.w3.org/2000/svg", "rect");
      rect.setAttribute("x", String(pt.x - 74));
      rect.setAttribute("y", String(pt.y - 25));
      rect.setAttribute("width", "148");
      rect.setAttribute("height", "50");
      rect.setAttribute("rx", "4");
      g.append(rect);

      const t1 = document.createElementNS("http://www.w3.org/2000/svg", "text");
      t1.setAttribute("x", String(pt.x));
      t1.setAttribute("y", String(pt.y - 5));
      t1.setAttribute("text-anchor", "middle");
      t1.setAttribute("class", "dz-svg-title");
      t1.textContent = wizDesc && wizDesc.targetNodeId === n.id ? `${n.label} [CLICK]` : n.label;
      g.append(t1);

      const t2 = document.createElementNS("http://www.w3.org/2000/svg", "text");
      t2.setAttribute("x", String(pt.x));
      t2.setAttribute("y", String(pt.y + 13));
      t2.setAttribute("text-anchor", "middle");
      t2.setAttribute("class", "dz-svg-sub");

      const occ = state.actors.filter((a) => a.alive && !a.ejected && a.nodeId === n.id);
      if (n.dumps.length > 0) {
        t2.dataset.alert = "true";
        t2.textContent = `[! CORE.${n.dumps[0].victim.slice(1).toUpperCase()}]`;
      } else if (n.ring === -1 && state.payloadPct < Logic.CONST.ACT3_PAYLOAD_PCT) {
        t2.textContent = `R-1 [LOCKED ${Math.floor(state.payloadPct)}%/75%]`;
      } else if (local.nodeId === n.id) {
        t2.textContent = `R${n.ring} [HERE: ${occ.length} TTY]`;
      } else {
        t2.textContent = `RING ${n.ring} (${n.ip})`;
      }
      g.append(t2);
      topologySvg.append(g);
    });
  }

  function buildDeckDefinitions(local) {
    if (!local.alive) {
      return [
        { cmd: "pipe-repair", title: "[pipe-repair] Ghost Assist", desc: "Boost crew Wake-Up Payload (+9%)" },
        { cmd: "packets --neg-rtt", title: "[tshark] Watch -0.04ms", desc: "Observe hypervisor hop anomalies" },
      ];
    }
    const base = [
      { cmd: "scan", title: "[nmap] Subnet Scan", desc: "Reveal active TTYs in this node" },
      { cmd: "breach", title: "[msf] Breach Task", desc: "Advance Wake-Up Payload (+14-18%)" },
      { cmd: "packets", title: "[tshark] Packet Radar", desc: "Inspect subnet handshake stream" },
      { cmd: "logs", title: "[logs] Read Node Log", desc: "Check SSH & [ORACLE_OVERRIDE]" },
      { cmd: "autopsy", title: "[vol] Core Autopsy", desc: "Extract 0.00ms mimic signature" },
      { cmd: "vitals", title: "[htop] Crew Vitals", desc: "Check RUNNING vs <defunct>" },
    ];
    if (local.apparentRole === "daemon") {
      base.unshift(
        { cmd: "flatline", title: "[SIGKILL -1] Flatline", desc: "Eliminate isolated human here", danger: true },
        { cmd: "poison-ai", title: "[ORACLE Spoof] Poison AI", desc: "Make ORACLE clear your handle", danger: true },
        { cmd: "crisis", title: "[Sabotage] Grid Crisis", desc: "Trigger 30s dual-node emergency", danger: true }
      );
    }
    return base;
  }

  function renderRaid() {
    const p = state.phase;
    const local = Logic.getLocalActor(state);
    if (!local) return;
    const curNode = Logic.getNode(state, local.nodeId);
    const wizDesc = Logic.getWizardDescriptor(state);

    if (wizDesc) {
      wizardBarEl.hidden = false;
      wizBadgeEl.textContent = wizDesc.badge;
      wizTitleEl.textContent = wizDesc.title;
      wizSubEl.textContent = wizDesc.sub;
      const wKey = `${wizDesc.step}-${wizDesc.badge}`;
      if (lastWizardKey && lastWizardKey !== wKey) {
        sfx.wizardStep();
      }
      lastWizardKey = wKey;
    } else {
      wizardBarEl.hidden = true;
    }

    workstationEl.dataset.activePane = String(p.activePane);
    for (let i = 1; i <= 4; i++) {
      const tab = document.getElementById(`dz-tab-${i}`);
      const box = document.getElementById(`dz-pane-${i}`);
      const hdr = document.getElementById(`dz-hdr-${i}`);
      const isTarget = Boolean(wizDesc && wizDesc.targetPane === i);
      if (tab) {
        tab.dataset.active = p.activePane === i ? "true" : "false";
        tab.dataset.wizardTarget = isTarget ? "true" : "false";
        tab.textContent = isTarget ? `${TAB_BASE_LABELS[i]} *` : TAB_BASE_LABELS[i];
      }
      if (box) {
        box.dataset.focused = p.activePane === i ? "true" : "false";
        box.dataset.wizardTarget = isTarget ? "true" : "false";
      }
      if (hdr) {
        hdr.textContent = isTarget ? `${PANE_BASE_TITLES[i]} [TARGET]` : PANE_BASE_TITLES[i];
      }
    }

    rolePillEl.dataset.role = local.apparentRole;
    rolePillEl.textContent = !local.alive
      ? "STATE: <defunct> GHOST"
      : local.apparentRole === "daemon"
      ? "ROLE: PID 0 WATCHDOG"
      : "ROLE: /dev/zero OPERATOR";

    const sameRoom = state.actors
      .filter((a) => a.alive && !a.ejected && a.nodeId === local.nodeId)
      .map((a) => a.handle);
    losLabelEl.textContent = `TTYs IN ${local.nodeId}: ${sameRoom.join(", ") || "NONE"}`;

    if (p.crisis) {
      crisisBarEl.hidden = false;
      crisisTextEl.textContent = `[! CRISIS: ${p.crisis.kind.toUpperCase()} -- ${Math.ceil(
        p.crisis.remainingMs / 1000
      )}s] Sync needed: ${p.crisis.nodes[0]} (${p.crisis.fixed[0] ? "OK" : "!"}) & ${p.crisis.nodes[1]} (${
        p.crisis.fixed[1] ? "OK" : "!"
      })`;
    } else {
      crisisBarEl.hidden = true;
    }

    renderTopologySvg(wizDesc);

    // Pane 2: Active Job + Deck vs Waterfall
    if (p.activeJob) {
      jobBarEl.hidden = false;
      const pct = Math.min(100, Math.round((p.activeJob.progressMs / p.activeJob.durationMs) * 100));
      jobLabelEl.textContent = `${p.activeJob.tool.toUpperCase()} (${pct}%)`;
      jobFillEl.style.width = `${pct}%`;
    } else {
      jobBarEl.hidden = true;
    }

    toggleP2Btn.textContent = p.pane2View === "deck" ? "[VIEW: DECK]" : "[VIEW: WATERFALL]";
    if (p.pane2View === "deck") {
      deckCardsEl.hidden = false;
      waterfallEl.hidden = true;
      const defs = buildDeckDefinitions(local);
      deckCardsEl.textContent = "";
      defs.forEach((d, idx) => {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "dz-deck-card";
        if (d.danger) btn.dataset.danger = "true";
        if (p.focusedDeckIdx === idx) btn.dataset.focused = "true";
        const st = document.createElement("strong");
        st.textContent = d.title;
        const sm = document.createElement("small");
        sm.textContent = d.desc;
        btn.append(st, sm);
        btn.addEventListener("click", () => {
          sfx.keystroke();
          executePlayerCommand(d.cmd, false);
        });
        deckCardsEl.append(btn);
      });
    } else {
      deckCardsEl.hidden = true;
      waterfallEl.hidden = false;
      if (lastPktCount !== state.packets.length) {
        lastPktCount = state.packets.length;
        waterfallEl.textContent = "";
        for (const pkt of state.packets) {
          const row = document.createElement("div");
          row.className = "dz-pkt-row";
          row.dataset.tone = pkt.rttMs < 0 ? "warn" : "info";
          row.textContent = `${pkt.clock} [${pkt.proto}] ${pkt.summary} (rtt=${pkt.rttMs}ms) [CITE]`;
          row.addEventListener("click", () => {
            Logic.stageCitation(state, {
              kind: pkt.kind,
              suspectHandle: pkt.suspectHint,
              nodeId: pkt.dst,
              text: `${pkt.clock} ${pkt.summary}`,
            });
            Logic.runTool(state, "cite", false);
            renderAll();
          });
          waterfallEl.append(row);
        }
      }
    }

    // Pane 3: TTY Shell + Gamepad/Touch Quick Macros
    ttyPromptEl.textContent = `${local.handle}@${local.nodeId}:~$`;
    if (lastTtyCount !== state.ttyLines.length) {
      lastTtyCount = state.ttyLines.length;
      ttyLogEl.textContent = "";
      for (const ln of state.ttyLines) {
        const d = document.createElement("div");
        d.className = "dz-tty-line";
        d.dataset.tone = ln.tone;
        d.textContent = ln.text;
        if (ln.snippet) {
          d.style.cursor = "pointer";
          d.title = "Click to stage forensic evidence (^Y)";
          d.addEventListener("click", () => {
            Logic.stageCitation(state, ln.snippet);
            renderAll();
          });
        }
        ttyLogEl.append(d);
      }
      ttyLogEl.scrollTop = ttyLogEl.scrollHeight;
    }

    if (macroStripEl.childElementCount === 0) {
      ["breach", "logs --verify", "autopsy", "packets --neg-rtt", "scan --deep"].forEach((mc) => {
        const b = document.createElement("button");
        b.type = "button";
        b.className = "dz-mini-btn";
        b.textContent = mc;
        b.addEventListener("click", () => {
          sfx.keystroke();
          executePlayerCommand(mc, true);
        });
        macroStripEl.append(b);
      });
    }

    // Pane 4: ORACLE + Staged Citation + IRC
    if (curNode && state.oracleCache[curNode.id]) {
      oracleOutEl.textContent = state.oracleCache[curNode.id];
    }
    if (p.stagedCitation) {
      stagedBoxEl.hidden = false;
      stagedBoxEl.textContent = `STAGED (^Y to transmit): ${p.stagedCitation.text}`;
    } else {
      stagedBoxEl.hidden = true;
    }

    if (lastIrcCount !== state.ircLog.length) {
      lastIrcCount = state.ircLog.length;
      ircLogEl.textContent = "";
      for (const m of state.ircLog) {
        const r = document.createElement("div");
        r.className = "dz-irc-row";
        r.dataset.tone = m.tone;
        const b = document.createElement("b");
        b.textContent = `<${m.sender}> `;
        r.append(b, document.createTextNode(m.text));
        ircLogEl.append(r);
      }
      ircLogEl.scrollTop = ircLogEl.scrollHeight;
    }
  }

  function renderSleeper() {
    const p = state.phase;
    sleeperTimerEl.textContent = `${(Math.max(0, p.remainingMs) / 1000).toFixed(1)}s REMAINING`;
  }

  function renderTribunal() {
    const p = state.phase;
    const wizDesc = Logic.getWizardDescriptor(state);
    tribTriggerEl.textContent = ` ${p.triggerLabel}`;
    tribClockEl.textContent = `${Math.ceil(Math.max(0, p.remainingMs) / 1000)}s`;

    if (wizDesc && !p.resolution) {
      tribWizardBarEl.hidden = false;
      tribWizBadgeEl.textContent = wizDesc.badge;
      tribWizTitleEl.textContent = wizDesc.title;
      tribWizSubEl.textContent = wizDesc.sub;
    } else {
      tribWizardBarEl.hidden = true;
    }

    if (p.resolution) {
      tribBannerEl.hidden = false;
      tribBannerEl.textContent = p.resolution.outcomeText;
    } else {
      tribBannerEl.hidden = true;
    }

    tribSuspectsEl.textContent = "";
    const suspects = Logic.getTribunalSuspectList(state);
    const local = Logic.getLocalActor(state);
    const voteCounts = {};
    for (const target of Object.values(p.votesByVoter)) {
      voteCounts[target] = (voteCounts[target] || 0) + 1;
    }

    suspects.forEach((h, idx) => {
      const row = document.createElement("div");
      row.className = "dz-suspect-row";
      row.dataset.selected = p.selectedSuspectIdx === idx ? "true" : "false";
      if (p.wizard && h === p.wizard.daemonHandle && !p.resolution) {
        row.dataset.wizardTarget = "true";
      }
      const count = voteCounts[h] || 0;
      const lbl = document.createElement("span");
      lbl.textContent =
        h === "skip"
          ? `SKIP QUARANTINE (NO KILL) [${count} VOTE(S)]`
          : `${h}${h === state.localHandle ? " (YOU)" : ""} [${count} VOTE(S)]`;
      row.append(lbl);

      if (local && local.alive && !p.confirmedTarget && !p.resolution) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = h === "skip" ? "dz-btn" : "dz-btn dz-btn-danger";
        btn.textContent = h === "skip" ? "[SKIP]" : "[KILL -9]";
        btn.addEventListener("click", () => {
          sfx.keystroke();
          const res = Logic.castTribunalVote(state, state.localHandle, h);
          if (res.ok) {
            if (p.wizard) markOnboarded();
            sendWs({ type: "vote", target: h });
          }
          renderAll();
        });
        row.append(btn);
      }
      tribSuspectsEl.append(row);
    });

    tribLedgerEl.textContent = "";
    if (p.evidenceLedger.length === 0) {
      const empty = document.createElement("div");
      empty.className = "dz-ledger-row";
      empty.textContent = "No forensic citations pinned yet -- question alibis on Audit IRC!";
      tribLedgerEl.append(empty);
    } else {
      for (const item of p.evidenceLedger) {
        const row = document.createElement("div");
        row.className = "dz-ledger-row";
        row.dataset.tone = "warn";
        row.textContent = `[${item.kind.toUpperCase()}] ${item.text}`;
        row.addEventListener("click", () => {
          const quote = `[LEDGER QUOTE] ${item.text}`;
          state.ircLog.push({
            id: state.nextSnippetId++,
            clock: Logic.formatTickClock(state.elapsedMs),
            sender: state.localHandle,
            text: quote,
            tone: "warn",
            citation: item,
          });
          sendWs({ type: "chat", text: quote, citation: item.text });
          renderTribunal();
        });
        tribLedgerEl.append(row);
      }
    }

    tribIrcEl.textContent = "";
    for (const m of state.ircLog.slice(-24)) {
      const r = document.createElement("div");
      r.className = "dz-irc-row";
      r.dataset.tone = m.tone;
      const b = document.createElement("b");
      b.textContent = `<${m.sender}> `;
      r.append(b, document.createTextNode(m.text));
      tribIrcEl.append(r);
    }
    tribIrcEl.scrollTop = tribIrcEl.scrollHeight;
  }

  function renderReplay() {
    const p = state.phase;
    if (p.completedTutorial) {
      markOnboarded();
      repBadgeEl.textContent = "[SECTOR 00 GRADUATED // RING -1 UNLOCKED]";
    } else {
      repBadgeEl.textContent =
        p.winner === "operators" ? "[VICTORY // /dev/zero CELL]" : "[DEFEAT // ARCHON PID 0]";
    }
    repHeadlineEl.textContent = p.headline;
    repSubheadEl.textContent = p.subhead;

    repRolesEl.textContent = "";
    for (const r of p.revealedRoles) {
      const row = document.createElement("div");
      row.className = "dz-pkt-row";
      row.dataset.tone = r.finalRole === "daemon" ? "danger" : "info";
      row.textContent = `${r.handle} -- ROLE: ${r.trueRole.toUpperCase()}${
        r.trueRole !== r.finalRole ? " -> " + r.finalRole.toUpperCase() : ""
      } [${r.status}]`;
      repRolesEl.append(row);
    }

    repEventsEl.textContent = "";
    for (const ev of p.timelineEvents) {
      const row = document.createElement("div");
      row.className = "dz-pkt-row";
      row.dataset.tone =
        ev.kind === "flatline" ? "danger" : ev.kind === "hv_hop" || ev.kind === "prompt_inject" ? "warn" : "info";
      row.textContent = `[${ev.clock}] ${ev.detail}`;
      repEventsEl.append(row);
    }
  }

  function showPauseOrHelpOverlay() {
    if (state.phase.tag !== "Paused") {
      shell.hideOverlay();
      return;
    }

    if (state.phase.kind === "keys") {
      shell.showOverlay({
        badge: "/DEV/ZERO // ZERO-ALT CONTROLS",
        title: "WORKSTATION & ONBOARDING KEYS",
        stats: [
          ["^1 .. ^4 / L1,R1", "Switch Pane 1..4 (Map, Deck, CLI, ORACLE/IRC)", "accent"],
          ["Tab (in CLI)", "Autocomplete tool, node ID, or forensic flag (+20% speed)", "ok"],
          ["F5 / ^H", "Guided Boot-Wizard: Auto-execute current step ('Do It For Me')", "ok"],
          ["^D / F3", "Toggle Pane 2 between Visual Deck and Packet Waterfall", "info"],
          ["^O / F4", "Run local ORACLE-CLI summary (verify against raw logs!)", "warn"],
          ["^Y / Pad Square", "Cite staged forensic anomaly into #dev-zero IRC", "warn"],
          ["F2 / ^E / Pad Y", "Call 60s SIGSTOP Reverse Turing Tribunal Audit", "danger"],
          ["Esc / ^Q", "Unwind input -> Pause -> Return to Hayato Games Library", "text"],
        ],
        actions: [
          {
            key: "Esc",
            label: " CLOSE KEYS",
            primary: true,
            onClick: () => {
              Logic.togglePause(state, "keys");
              renderAll();
            },
          },
        ],
      });
      return;
    }

    shell.showOverlay({
      badge: "SIGTSTP // SESSION PAUSED",
      title: "/dev/zero PAUSED",
      subtitle: "Sway owns Alt ($mod); use Ctrl chords, clicks, touch, or gamepad.",
      actions: [
        {
          key: "Esc",
          label: " RESUME RAID",
          primary: true,
          onClick: () => {
            Logic.togglePause(state, "pause");
            renderAll();
          },
        },
        {
          key: "^M",
          label: audio.isMuted() ? " UNMUTE AUDIO" : " MUTE AUDIO",
          onClick: () => {
            audio.toggleMute();
            renderAll();
          },
        },
        {
          key: "L",
          label: " ABORT TO LOBBY",
          onClick: () => {
            closeWs();
            Logic.returnToLobby(state);
            renderAll();
          },
        },
        {
          key: "^Q",
          label: " EXIT TO LIBRARY",
          onClick: () => {
            closeWs();
            HA.quitToLibrary(shell);
          },
        },
      ],
    });
  }

  function renderAll() {
    syncHud();
    const tag = state.phase.tag;
    const hideBodyForModal = tag === "Paused";

    viewIntro.hidden = hideBodyForModal || tag !== "Intro";
    viewLobby.hidden = hideBodyForModal || tag !== "Lobby";
    viewBriefing.hidden = hideBodyForModal || tag !== "Briefing";
    viewRaid.hidden = hideBodyForModal || tag !== "Raid";
    viewSleeper.hidden = hideBodyForModal || tag !== "SleeperChoice";
    viewTribunal.hidden = hideBodyForModal || tag !== "Tribunal";
    viewReplay.hidden = hideBodyForModal || tag !== "Replay";

    showPauseOrHelpOverlay();
    if (hideBodyForModal) return;

    if (tag === "Intro") renderIntro();
    else if (tag === "Lobby") renderLobby();
    else if (tag === "Briefing") renderBriefing();
    else if (tag === "Raid") renderRaid();
    else if (tag === "SleeperChoice") renderSleeper();
    else if (tag === "Tribunal") renderTribunal();
    else if (tag === "Replay") renderReplay();
  }

  function executePlayerCommand(cmdStr, viaCli) {
    const res = Logic.runTool(state, cmdStr, viaCli);
    const local = Logic.getLocalActor(state);
    if (res && res.ok && local) {
      if (cmdStr.startsWith("poison-ai")) {
        sendWs({ type: "poison_oracle", node_id: local.nodeId });
      } else if (cmdStr.startsWith("flatline") && res.victim) {
        sendWs({ type: "flatline", victim: res.victim, node_id: local.nodeId });
      } else if (cmdStr.startsWith("hv-hop") && res.nodeId) {
        sfx.hop(true);
        sendWs({ type: "move", node_id: res.nodeId, via_hv: true });
      } else if (cmdStr.startsWith("ssh") && res.nodeId) {
        sfx.hop(false);
        sendWs({ type: "move", node_id: res.nodeId, via_hv: false });
      } else if (cmdStr === "cite" && state.phase.stagedCitation) {
        sendWs({
          type: "chat",
          text: `[CITED] ${state.phase.stagedCitation.text}`,
          citation: state.phase.stagedCitation.text,
        });
      } else if (cmdStr === "audit" || cmdStr === "sigstop") {
        sfx.audit();
        sendWs({ type: "call_audit", trigger: `SIGSTOP BY ${local.handle}` });
      }
    }
    bgRipples.push({ x: 0.5, y: 0.65, r: 8, a: 0.45 });
    renderAll();
  }

  /* ── DOM Event Wiring & Zero-Alt Keyboard Contract ─────────────────────── */

  document.getElementById("dz-help-btn").addEventListener("click", () => {
    Logic.togglePause(state, "keys");
    renderAll();
  });

  introNextBtn.addEventListener("click", () => {
    sfx.keystroke();
    const prevTag = state.phase.tag;
    Logic.advanceIntro(state, { reducedMotion: theme.reducedMotion });
    if (prevTag === "Intro" && state.phase.tag !== "Intro") {
      markOnboarded();
      resetLogCaches();
    }
    renderAll();
  });

  document.getElementById("dz-intro-tut-btn").addEventListener("click", () => {
    sfx.keystroke();
    markOnboarded();
    resetLogCaches();
    Logic.startTutorial(state, true);
    renderAll();
  });

  document.getElementById("dz-intro-skip-btn").addEventListener("click", () => {
    sfx.keystroke();
    markOnboarded();
    Logic.skipIntro(state);
    renderAll();
  });

  document.getElementById("dz-start-btn").addEventListener("click", () => {
    sfx.keystroke();
    if (
      state.phase.tag === "Lobby" &&
      state.phase.mode === "online_join" &&
      wsConn &&
      wsConn.readyState === WebSocket.OPEN
    ) {
      sendWs({ type: "start_raid", sector_id: state.sectorId });
    } else {
      resetLogCaches();
      Logic.startBriefing(state, { tutorial: false });
      renderAll();
    }
  });

  document.getElementById("dz-tutorial-btn").addEventListener("click", () => {
    sfx.keystroke();
    closeWs();
    resetLogCaches();
    Logic.startTutorial(state, true);
    renderAll();
  });

  document.getElementById("dz-story-btn").addEventListener("click", () => {
    sfx.keystroke();
    closeWs();
    Logic.enterIntro(state, { reducedMotion: theme.reducedMotion });
    renderAll();
  });

  document.getElementById("dz-brief-go-btn").addEventListener("click", () => {
    sfx.hop(false);
    resetLogCaches();
    Logic.confirmBriefing(state);
    renderAll();
  });

  document.getElementById("dz-brief-back-btn").addEventListener("click", () => {
    sfx.keystroke();
    closeWs();
    Logic.returnToLobby(state);
    renderAll();
  });

  document.getElementById("dz-wiz-do-btn").addEventListener("click", () => {
    sfx.keystroke();
    Logic.performWizardAssist(state);
    renderAll();
  });

  document.getElementById("dz-trib-wiz-do-btn").addEventListener("click", () => {
    sfx.keystroke();
    markOnboarded();
    Logic.performWizardAssist(state);
    renderAll();
  });

  document.getElementById("dz-wiz-skip-btn").addEventListener("click", () => {
    sfx.keystroke();
    markOnboarded();
    Logic.skipWizard(state);
    renderAll();
  });

  document.getElementById("dz-quit-btn").addEventListener("click", () => {
    closeWs();
    HA.quitToLibrary(shell);
  });

  document.getElementById("dz-mod-open-btn").addEventListener("click", () => {
    if (state.phase.tag === "Lobby") {
      state.phase.modDrawerOpen = !state.phase.modDrawerOpen;
      if (state.phase.modDrawerOpen && !modJsonEl.value.trim()) {
        modJsonEl.value = JSON.stringify(Logic.BUILTIN_SECTORS.chronos_grid_01, null, 2);
      }
      renderLobby();
    }
  });

  document.getElementById("dz-mod-cancel").addEventListener("click", () => {
    if (state.phase.tag === "Lobby") {
      state.phase.modDrawerOpen = false;
      renderLobby();
    }
  });

  document.getElementById("dz-mod-apply").addEventListener("click", () => {
    try {
      const parsed = JSON.parse(modJsonEl.value);
      const res = Logic.registerSectorMod(state, parsed);
      if (!res.ok) {
        modFeedbackEl.textContent = `REJECTED: ${res.error}`;
      } else {
        persistCustomMod(parsed);
        state.sectorId = parsed.id;
        if (state.phase.tag === "Lobby") {
          state.phase.sectorId = parsed.id;
          state.phase.modDrawerOpen = false;
        }
        modFeedbackEl.textContent = `LOADED MOD SECTOR: ${parsed.id}`;
        renderAll();
      }
    } catch (err) {
      modFeedbackEl.textContent = `JSON PARSE ERROR: ${err.message}`;
    }
  });

  document.querySelectorAll(".dz-tab-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (state.phase.tag === "Raid") {
        state.phase.activePane = Number(btn.dataset.pane) || 1;
        renderRaid();
      }
    });
  });

  document.getElementById("dz-crisis-fix-btn").addEventListener("click", () => {
    executePlayerCommand("fix", false);
  });

  document.getElementById("dz-audit-btn").addEventListener("click", () => {
    if (Logic.canCallAudit(state)) {
      sfx.audit();
      Logic.callTribunal(state, state.localHandle);
      sendWs({ type: "call_audit", trigger: `SIGSTOP BY ${state.localHandle}` });
      renderAll();
    } else {
      executePlayerCommand("audit", false);
    }
  });

  toggleP2Btn.addEventListener("click", () => {
    if (state.phase.tag === "Raid") {
      state.phase.pane2View = state.phase.pane2View === "deck" ? "waterfall" : "deck";
      lastPktCount = -1;
      renderRaid();
    }
  });

  document.getElementById("dz-cite-btn").addEventListener("click", () => {
    executePlayerCommand("cite", false);
  });

  document.getElementById("dz-oracle-btn").addEventListener("click", () => {
    executePlayerCommand("oracle", false);
  });

  document.getElementById("dz-tty-form").addEventListener("submit", (e) => {
    e.preventDefault();
    const cmd = ttyInputEl.value.trim();
    if (!cmd) return;
    ttyInputEl.value = "";
    sfx.keystroke();
    executePlayerCommand(cmd, true);
  });

  ttyInputEl.addEventListener("keydown", (e) => {
    if (e.altKey || e.metaKey) return;
    if (e.key === "Tab" && !e.ctrlKey) {
      e.preventDefault();
      ttyInputEl.value = Logic.autocompleteCli(state, ttyInputEl.value);
      sfx.keystroke();
    } else if (e.ctrlKey && (e.key === "c" || e.key === "C")) {
      e.preventDefault();
      if (state.phase.tag === "Raid" && state.phase.activeJob) {
        state.phase.activeJob = null;
        ttyInputEl.value = "";
        renderAll();
      }
    } else if (e.key.length === 1 && !e.ctrlKey) {
      sfx.keystroke();
    }
  });

  function sendChatFromInput(inputNode) {
    const txt = inputNode.value.trim();
    if (!txt) return;
    inputNode.value = "";
    sfx.keystroke();
    const cite = state.phase.tag === "Raid" ? state.phase.stagedCitation : null;
    state.ircLog.push({
      id: state.nextSnippetId++,
      clock: Logic.formatTickClock(state.elapsedMs),
      sender: state.localHandle,
      text: cite ? `${txt} [CITED: ${cite.text}]` : txt,
      tone: cite ? "warn" : "text",
      citation: cite,
    });
    sendWs({ type: "chat", text: txt, citation: cite ? cite.text : null });
    if (state.phase.tag === "Raid") {
      state.phase.stagedCitation = null;
    }
    renderAll();
  }

  document.getElementById("dz-irc-form").addEventListener("submit", (e) => {
    e.preventDefault();
    sendChatFromInput(ircInputEl);
  });

  document.getElementById("dz-trib-irc-form").addEventListener("submit", (e) => {
    e.preventDefault();
    sendChatFromInput(tribIrcInputEl);
  });

  document.getElementById("dz-sleeper-purge").addEventListener("click", () => {
    sfx.keystroke();
    Logic.resolveLocalSleeperChoice(state, "purge_gdb");
    sendWs({ type: "sleeper_assimilate", assimilate: false });
    renderAll();
  });

  document.getElementById("dz-sleeper-assim").addEventListener("click", () => {
    sfx.anomaly();
    Logic.resolveLocalSleeperChoice(state, "exec_pid0");
    sendWs({ type: "sleeper_assimilate", assimilate: true });
    renderAll();
  });

  document.getElementById("dz-rep-again-btn").addEventListener("click", () => {
    resetLogCaches();
    Logic.startBriefing(state, { tutorial: false });
    renderAll();
  });

  document.getElementById("dz-rep-lobby-btn").addEventListener("click", () => {
    Logic.returnToLobby(state);
    renderAll();
  });

  document.getElementById("dz-rep-quit-btn").addEventListener("click", () => {
    closeWs();
    HA.quitToLibrary(shell);
  });

  // Global Zero-Alt Keyboard Shortcuts & Esc Unwind Ladder
  window.addEventListener("keydown", (e) => {
    if (e.altKey || e.metaKey) return;
    const activeEl = document.activeElement;
    const inInput = activeEl && (activeEl.tagName === "INPUT" || activeEl.tagName === "TEXTAREA");

    if (e.key === "F1" || (!inInput && e.key === "?")) {
      e.preventDefault();
      Logic.togglePause(state, "keys");
      renderAll();
      return;
    }

    if (e.key === "F5" || (e.ctrlKey && (e.key === "h" || e.key === "H"))) {
      if (
        (state.phase.tag === "Raid" && state.phase.wizard) ||
        (state.phase.tag === "Tribunal" && state.phase.wizard)
      ) {
        e.preventDefault();
        sfx.keystroke();
        if (state.phase.tag === "Tribunal") markOnboarded();
        Logic.performWizardAssist(state);
        renderAll();
        return;
      }
    }

    if (e.key === "Escape") {
      e.preventDefault();
      if (inInput) {
        activeEl.blur();
        return;
      }
      if (state.phase.tag === "Paused") {
        Logic.togglePause(state, state.phase.kind);
        renderAll();
        return;
      }
      if (state.phase.tag === "Intro") {
        markOnboarded();
        Logic.skipIntro(state);
        renderAll();
        return;
      }
      if (state.phase.tag === "Briefing") {
        closeWs();
        Logic.returnToLobby(state);
        renderAll();
        return;
      }
      if (state.phase.tag === "Lobby") {
        if (state.phase.modDrawerOpen) {
          state.phase.modDrawerOpen = false;
          renderLobby();
          return;
        }
        closeWs();
        HA.quitToLibrary(shell);
        return;
      }
      if (state.phase.tag === "Replay") {
        Logic.returnToLobby(state);
        renderAll();
        return;
      }
      Logic.togglePause(state, "pause");
      renderAll();
      return;
    }

    if (e.ctrlKey) {
      if (["1", "2", "3", "4"].includes(e.key) && state.phase.tag === "Raid") {
        e.preventDefault();
        state.phase.activePane = Number(e.key);
        if (e.key === "3") ttyInputEl.focus();
        if (e.key === "4") ircInputEl.focus();
        renderRaid();
        return;
      }
      if (e.key === "Tab" || e.key === "PageDown" || e.key === "PageUp") {
        if (state.phase.tag === "Raid") {
          e.preventDefault();
          const dir = e.shiftKey || e.key === "PageUp" ? -1 : 1;
          state.phase.activePane = ((state.phase.activePane - 1 + dir + 4) % 4) + 1;
          renderRaid();
        }
        return;
      }
      if (e.key === "d" || e.key === "D") {
        e.preventDefault();
        toggleP2Btn.click();
        return;
      }
      if (e.key === "o" || e.key === "O") {
        e.preventDefault();
        executePlayerCommand("oracle", false);
        return;
      }
      if (e.key === "y" || e.key === "Y") {
        e.preventDefault();
        executePlayerCommand("cite", false);
        return;
      }
      if (e.key === "e" || e.key === "E") {
        e.preventDefault();
        document.getElementById("dz-audit-btn").click();
        return;
      }
      if (e.key === "m" || e.key === "M") {
        e.preventDefault();
        audio.toggleMute();
        renderAll();
        return;
      }
    }

    if (e.key === "F2" && state.phase.tag === "Raid") {
      e.preventDefault();
      document.getElementById("dz-audit-btn").click();
      return;
    }
    if (e.key === "F3" && state.phase.tag === "Raid") {
      e.preventDefault();
      toggleP2Btn.click();
      return;
    }
    if (e.key === "F4" && state.phase.tag === "Raid") {
      e.preventDefault();
      executePlayerCommand("oracle", false);
      return;
    }

    if (inInput) return;

    if (state.phase.tag === "Intro") {
      if (e.key === "Enter" || e.key === " " || e.key === "ArrowRight") {
        e.preventDefault();
        introNextBtn.click();
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        Logic.stepIntroBeatBack(state);
        renderAll();
      } else if (e.key === "t" || e.key === "T") {
        e.preventDefault();
        document.getElementById("dz-intro-tut-btn").click();
      } else if (e.key === "s" || e.key === "S") {
        e.preventDefault();
        document.getElementById("dz-intro-skip-btn").click();
      }
      return;
    }

    if (state.phase.tag === "Briefing") {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        document.getElementById("dz-brief-go-btn").click();
      } else if (e.key === "l" || e.key === "L") {
        e.preventDefault();
        document.getElementById("dz-brief-back-btn").click();
      }
      return;
    }

    if (e.key === "m" || e.key === "M") {
      audio.toggleMute();
      renderAll();
    } else if (e.key === "Enter" && state.phase.tag === "Lobby") {
      document.getElementById("dz-start-btn").click();
    } else if ((e.key === "t" || e.key === "T") && state.phase.tag === "Lobby") {
      document.getElementById("dz-tutorial-btn").click();
    } else if ((e.key === "i" || e.key === "I") && state.phase.tag === "Lobby") {
      document.getElementById("dz-story-btn").click();
    } else if ((e.key === "s" || e.key === "S") && state.phase.tag === "Raid" && state.phase.wizard) {
      document.getElementById("dz-wiz-skip-btn").click();
    } else if (e.key === "1" && state.phase.tag === "SleeperChoice") {
      document.getElementById("dz-sleeper-purge").click();
    } else if (e.key === "2" && state.phase.tag === "SleeperChoice") {
      document.getElementById("dz-sleeper-assim").click();
    } else if ((e.key === "l" || e.key === "L") && (state.phase.tag === "Replay" || state.phase.tag === "Paused")) {
      closeWs();
      Logic.returnToLobby(state);
      renderAll();
    }
  });

  /* ── Phaser 3.90 ASCII/Hex Ring -1 Hypervisor Background & Game Loop ───── */

  let prevPadState = {};

  function pollGamepadShortcuts() {
    if (!navigator.getGamepads) return;
    const pads = navigator.getGamepads();
    const pad = pads && (pads[0] || pads[1]);
    if (!pad) return;
    const btn = (idx) => Boolean(pad.buttons && pad.buttons[idx] && pad.buttons[idx].pressed);
    if (btn(8) && btn(9)) return; // host.js Select+Start exit chord

    if (btn(0) && !prevPadState.a) {
      if (state.phase.tag === "Intro") introNextBtn.click();
      else if (state.phase.tag === "Briefing") document.getElementById("dz-brief-go-btn").click();
      else if (state.phase.tag === "Lobby") document.getElementById("dz-start-btn").click();
    }
    if (btn(1) && !prevPadState.b) {
      if (state.phase.tag === "Intro") document.getElementById("dz-intro-skip-btn").click();
      else if (state.phase.tag === "Briefing") document.getElementById("dz-brief-back-btn").click();
      else if (state.phase.tag === "Paused") {
        Logic.togglePause(state, state.phase.kind);
        renderAll();
      }
    }
    if (btn(4) && !prevPadState.l1 && state.phase.tag === "Raid") {
      state.phase.activePane = ((state.phase.activePane + 2) % 4) + 1;
      renderRaid();
    }
    if (btn(5) && !prevPadState.r1 && state.phase.tag === "Raid") {
      state.phase.activePane = (state.phase.activePane % 4) + 1;
      renderRaid();
    }
    if (btn(2) && !prevPadState.sq) {
      if (state.phase.tag === "Lobby") document.getElementById("dz-story-btn").click();
      else if (state.phase.tag === "Raid") executePlayerCommand("cite", false);
    }
    if (btn(3) && !prevPadState.tri) {
      if (state.phase.tag === "Intro") document.getElementById("dz-intro-tut-btn").click();
      else if (state.phase.tag === "Lobby") document.getElementById("dz-tutorial-btn").click();
      else if (state.phase.tag === "Raid") document.getElementById("dz-audit-btn").click();
    }
    if (btn(8) && !prevPadState.sel && !btn(9)) {
      if ((state.phase.tag === "Raid" || state.phase.tag === "Tribunal") && state.phase.wizard) {
        Logic.performWizardAssist(state);
        renderAll();
      }
    }
    if (btn(9) && !prevPadState.start && state.phase.tag !== "Lobby" && state.phase.tag !== "Intro") {
      Logic.togglePause(state, "pause");
      renderAll();
    }
    prevPadState = {
      a: btn(0),
      b: btn(1),
      l1: btn(4),
      r1: btn(5),
      sq: btn(2),
      tri: btn(3),
      sel: btn(8),
      start: btn(9),
    };
  }

  class HypervisorBgScene extends Phaser.Scene {
    constructor() {
      super({ key: "HypervisorBgScene" });
      this.gfx = null;
      this.rainCols = [];
      this.glyphTexts = [];
    }

    create() {
      this.gfx = this.add.graphics();
      const cols = 34;
      for (let i = 0; i < cols; i++) {
        this.rainCols.push({
          x: (i + 0.5) * (960 / cols),
          y: (i * 37) % 540,
          speed: 75 + (i % 5) * 32,
        });
        const t = this.add.text((i + 0.5) * (960 / cols), (i * 37) % 540, "0", {
          fontFamily: HA.FONT_STACK,
          fontSize: "13px",
          color: theme.ok.css,
        });
        t.setAlpha(0);
        this.glyphTexts.push(t);
      }
    }

    update(_, deltaMs) {
      pollGamepadShortcuts();
      const prevPhaseTag = state.phase.tag;
      const prevAct = state.phase.tag === "Raid" ? state.phase.act : 0;
      const wasJobActive = state.phase.tag === "Raid" && Boolean(state.phase.activeJob);

      Logic.step(state, deltaMs);

      const nowJobActive = state.phase.tag === "Raid" && Boolean(state.phase.activeJob);
      if (wasJobActive && !nowJobActive && wsConn) {
        const local = Logic.getLocalActor(state);
        sendWs({ type: "advance_payload", delta: 14, node_id: local ? local.nodeId : "dmz.gateway" });
      }

      if (
        state.phase.tag !== prevPhaseTag ||
        (state.phase.tag === "Raid" && state.phase.act !== prevAct) ||
        state.phase.tag === "Intro" ||
        state.phase.tag === "Raid" ||
        state.phase.tag === "Tribunal" ||
        state.phase.tag === "SleeperChoice"
      ) {
        if (prevPhaseTag !== "Replay" && state.phase.tag === "Replay") {
          sfx.win(state.phase.winner === "operators");
        }
        renderAll();
      }

      // Draw 3-Act Background Shader Canvas using strictly 17-theme resolved tokens
      this.gfx.clear();
      const act = state.phase.tag === "Raid" ? state.phase.act : state.payloadPct >= 75 ? 3 : 1;

      if (act === 3) {
        const glyphs = Logic.RING_M1_GLYPHS;
        for (let i = 0; i < this.rainCols.length; i++) {
          const rc = this.rainCols[i];
          const gt = this.glyphTexts[i];
          gt.setAlpha(theme.isLight ? 0.16 : 0.24);
          if (!theme.reducedMotion) {
            rc.y += (rc.speed * deltaMs) / 1000;
            if (rc.y > 540) rc.y = -14;
            gt.setY(rc.y);
            const idx = (Math.floor(rc.y / 16) + i) % glyphs.length;
            gt.setText(glyphs[idx]);
          }
          gt.setColor(i % 7 === 0 ? theme.warn.css : theme.ok.css);
        }
      } else {
        for (let i = 0; i < this.glyphTexts.length; i++) {
          this.glyphTexts[i].setAlpha(0);
        }
        this.gfx.lineStyle(1, act === 2 ? theme.danger.int : theme.gridDot.int, act === 2 ? 0.12 : 0.18);
        for (let x = 40; x < 960; x += 60) {
          this.gfx.lineBetween(x, 0, x, 540);
        }
      }

      for (let i = bgRipples.length - 1; i >= 0; i--) {
        const rp = bgRipples[i];
        this.gfx.lineStyle(1.8, act === 3 ? theme.ok.int : theme.accent.int, rp.a);
        this.gfx.strokeCircle(rp.x * 960, rp.y * 540, rp.r);
        rp.r += deltaMs * 0.28;
        rp.a -= deltaMs * 0.0009;
        if (rp.a <= 0) bgRipples.splice(i, 1);
      }
    }
  }

  HA.fontsReady().then(() => {
    renderAll();
    if (autoToken) {
      connectOnlineCell();
    }
    const cfg = HA.createPhaserConfig({
      width: 960,
      height: 540,
      parent: "ha-canvas-mount",
      scene: [HypervisorBgScene],
      theme,
    });
    // eslint-disable-next-line no-new
    new Phaser.Game(cfg);
  });
})();
