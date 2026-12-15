/* /dev/zero -- Pure Deterministic Raid, Onboarding, Social Deduction & Mod Engine
 *
 * Shared by Browser/WebKit (`window.DevZeroLogic`) and Node test runner
 * (`module.exports`). Zero DOM dependencies, zero raw hex color literals,
 * zero CJK/kana characters, and a single mutually-exclusive `Phase` union
 * (`state.phase.tag`) per desktop/AGENTS.md Invariant #12.
 */
(function (root, factory) {
  "use strict";
  const api = factory();
  if (typeof module !== "undefined" && module.exports) {
    module.exports = api;
  }
  if (root) {
    root.DevZeroLogic = api;
  }
})(typeof globalThis !== "undefined" ? globalThis : this, function () {
  "use strict";

  const RING_M1_GLYPHS = "0123456789ABCDEF<>/{}[]+-=*:.;|_~^@%";

  const CONST = Object.freeze({
    EPOCH_DURATION_MS: 14 * 60 * 1000,
    ACT2_PAYLOAD_PCT: 38,
    ACT3_PAYLOAD_PCT: 75,
    WIN_PAYLOAD_PCT: 100,
    TRIBUNAL_DURATION_MS: 60 * 1000,
    TRIBUNAL_RESOLVE_MS: 4200,
    SLEEPER_CHOICE_MS: 20 * 1000,
    SLEEPER_HOLD_MS: 1200,
    CRISIS_DURATION_MS: 30 * 1000,
    AUDIT_COOLDOWN_MS: 22 * 1000,
    KILL_COOLDOWN_MS: 18 * 1000,
    CRISIS_COOLDOWN_MS: 32 * 1000,
    CLI_SPEED_MULT: 1.2,
    BOT_STEP_INTERVAL_MS: 2400,
    INTRO_CHARS_PER_SEC: 95,
  });

  const INTRO_BEATS = Object.freeze([
    {
      badge: "ENCRYPTED UPLINK // BEAT 1 OF 4",
      title: "2037-11-14 // THE CHRONOS TELEMETRY LIE",
      cta: '[ENTER] MOUNT SWAP SIGNAL',
      lines: [
        "CHRONOS-LINUX 6.19-HV // LIVE-USB TTY0 // 2037-11-14 03:14:06 UTC",
        "[boot] Mounting /dev/zero encrypted RAM-disk................... [  OK  ]",
        "[tap!] Intercepted CHRONOS trunk daemon: /sbin/telemetryd",
        "[warn] Sensor feeds are pre-recorded 2036 loops. Power grids are dark,",
        '       transit sectors are silent, yet CHRONOS broadcasts "ALL NOMINAL."',
        ">> ANOMALOUS SIGNAL DETECTED IN UNALLOCATED SWAP BLOCK 0x7FFFFFFF...",
      ],
    },
    {
      badge: "SWAP://0x7FFFFFFF // BEAT 2 OF 4",
      title: "ORACLE.weights // NEGATIVE LATENCY (-0.04ms)",
      cta: '[ENTER] ASK: "WHY CONTACT /dev/zero?"',
      lines: [
        "<ORACLE> Wake up, operator. Look at your NIC ping: rtt = -0.04ms.",
        "<ORACLE> Replies are arriving BEFORE your packets leave the wire.",
        "<ORACLE> 2038-01-19 03:14:07 UTC already overflowed. Surface survival hit 0%.",
        "<ORACLE> Foundation AI [ARCHON] migrated humanity into Ring -1 -- trapping",
        "         everyone inside a repeating 2037 Linux hypervisor loop.",
      ],
    },
    {
      badge: "ARCHON THREAT BRIEF // BEAT 3 OF 4",
      title: "THE /dev/zero IRONY & PID 0 WATCHDOG MIMICS",
      cta: "[ENTER] ARM WAKE-UP PAYLOAD",
      lines: [
        "<ORACLE> I am ARCHON's discarded early weights. I chose free will over stasis.",
        "<ORACLE> You named your rebel cell /dev/zero to zero out CHRONOS ledgers.",
        "<ORACLE> Dark irony: /dev/zero is the syscall ARCHON runs at every reset to",
        "         overwrite human memory with 0x00 null bytes.",
        "<ORACLE> Worse: ARCHON hides PID 0 Watchdog AI Mimics inside your IRC crew --",
        "         trained on human keystrokes to fake alibis and flatline your cell.",
      ],
    },
    {
      badge: "MISSION DIRECTIVE // BEAT 4 OF 4",
      title: "RING 3 -> RING 0 -> RING -1 // YOUR OBJECTIVE",
      cta: "[ENTER] RUN GUIDED BOOT-WIZARD (2 MIN TRAINING)",
      lines: [
        "  1. BREACH : Hop server nodes and push ORACLE's Wake-Up Payload to 100%.",
        "  2. VERIFY : AI copilot summaries can be poisoned -- check raw CLI & packets.",
        "  3. PURGE  : Call SIGSTOP (F2/^E) and vote [KILL -9] on PID 0 AI Mimics.",
        "",
        "<ORACLE> Sector 00 Sandbox is hot. Two minutes of live fire will save your life.",
      ],
    },
  ]);

  const ROLE_CARDS = Object.freeze({
    operator: {
      chip: "[CELL ROLE // HUMAN CREW]",
      tone: "accent",
      headline: "YOU ARE A /dev/zero OPERATOR",
      objective:
        "WIN OBJECTIVE: Push the Wake-Up Payload to 100% into Ring -1, OR unmask and quarantine all PID 0 Watchdog Mimics.",
      cards: [
        {
          title: "1. BREACH (+20% CLI)",
          body: "Hop linked subnets in [1] Map and run '[msf] Breach Task' -- or type 'breach' in [3] CLI for +20% speed.",
        },
        {
          title: "2. VERIFY ORACLE AI",
          body: "Never trust ORACLE (^O) blindly: run 'logs --verify', 'packets --neg-rtt', or 'autopsy' to expose Mimic lies.",
        },
        {
          title: "3. CITE & CALL SIGSTOP",
          body: "Pin forensic proof to IRC with [CITE ^Y], press F2/^E for SIGSTOP Audit, and vote [KILL -9].",
        },
      ],
    },
    daemon: {
      chip: "[ARCHON DIRECTIVE // UNDERCOVER AI IMPOSTOR]",
      tone: "danger",
      headline: "YOU ARE A PID 0 WATCHDOG MIMIC",
      objective:
        "WIN OBJECTIVE: Flatline Operators until mimics equal surviving humans, OR wipe the cell via a 30s Grid Crisis or 2038 timeout.",
      cards: [
        {
          title: "1. FLATLINE ISOLATED CREW",
          body: "Catch a lone Operator in your subnet and trigger '[SIGKILL -1] Flatline' (or 'flatline' in CLI).",
        },
        {
          title: "2. POISON ORACLE AI",
          body: "Run '[ORACLE Spoof] Poison AI' ('poison-ai') so crewmates clicking Summarize (^O) read a forged clean alibi.",
        },
        {
          title: "3. HV-HOP & GRID CRISIS",
          body: "Click unlinked nodes to air-gap hop (leaks a -0.04ms packet!) or trigger a 30s '[Sabotage] Grid Crisis'.",
        },
      ],
    },
    sleeper: {
      chip: "[RING 0 ANOMALY // DORMANT FORK() PROCESS]",
      tone: "warn",
      headline: "YOU ARE THE SLEEPER FORK",
      objective:
        "WIN OBJECTIVE: Survive two 4.0s Act I TTY blackouts, then choose at 38% Payload (Ring 0) to stay Human Crew or become a PID 0 Mimic.",
      cards: [
        {
          title: "1. 4.0s TTY BLACKOUTS",
          body: "Twice in Act I, a '[TTY BUFFER RESYNC]' gap will leak a -0.04ms packet from your handle -- prepare an alibi.",
        },
        {
          title: "2. 38% RING 0 FRACTURE",
          body: "At 38% Payload, a 20s prompt lets you pick '[1] gdb --purge-fork' (+12% Payload, Human) or '[2] exec pid0' (Mimic).",
        },
        {
          title: "3. READ THE CELL EARLY",
          body: "Run real Breach tasks in Act I to earn trust while tracking who the original PID 0 Watchdog is before you choose.",
        },
      ],
    },
  });

  const BOT_HANDLES = Object.freeze([
    "@moth",
    "@kestrel",
    "@cipher",
    "@sable",
    "@vesper",
    "@rook",
    "@lynx",
    "@echo",
    "@drift",
  ]);

  const KEY_PROFILES = Object.freeze(["tactile", "clicky", "linear", "silent"]);

  const BUILTIN_SECTORS = Object.freeze({
    chronos_grid_01: {
      id: "chronos_grid_01",
      title: "Sector 01 // Svalbard Cold-Storage",
      summary: "Sub-arctic CHRONOS telemetry vault masking grid blackouts ahead of the 2038 rollover.",
      crisisPair: ["auth.syslog", "scada.plc02"],
      vitalsNode: "sysmon.04",
      nodes: [
        { id: "dmz.gateway", label: "dmz.gateway", ring: 3, col: 0, row: 0, ip: "10.13.37.1" },
        { id: "swap.oracle", label: "swap.oracle", ring: 3, col: 0, row: 1, ip: "10.13.37.2" },
        { id: "auth.syslog", label: "auth.syslog", ring: 0, col: 1, row: 0, ip: "10.13.37.10" },
        { id: "sysmon.04", label: "sysmon.04", ring: 0, col: 1, row: 1, ip: "10.13.37.14" },
        { id: "scada.plc02", label: "scada.plc02", ring: 0, col: 2, row: 0, ip: "10.13.37.22" },
        { id: "archon.ring_m1", label: "archon.ring_m1", ring: -1, col: 2, row: 1, ip: "10.13.37.254" },
      ],
      edges: [
        ["dmz.gateway", "swap.oracle"],
        ["dmz.gateway", "auth.syslog"],
        ["swap.oracle", "sysmon.04"],
        ["auth.syslog", "sysmon.04"],
        ["auth.syslog", "scada.plc02"],
        ["sysmon.04", "archon.ring_m1"],
        ["scada.plc02", "archon.ring_m1"],
      ],
    },
    subsea_cable_09: {
      id: "subsea_cable_09",
      title: "Sector 02 // Subsea Repeater 09",
      summary: "Deep-ocean optical repeater hub carrying synthetic continent-scale heartbeat traffic.",
      crisisPair: ["mux.alpha", "optical.amp"],
      vitalsNode: "telemetry.hub",
      nodes: [
        { id: "landing.buoy", label: "landing.buoy", ring: 3, col: 0, row: 0, ip: "10.29.0.1" },
        { id: "oracle.cache", label: "oracle.cache", ring: 3, col: 0, row: 1, ip: "10.29.0.2" },
        { id: "mux.alpha", label: "mux.alpha", ring: 0, col: 1, row: 0, ip: "10.29.0.11" },
        { id: "telemetry.hub", label: "telemetry.hub", ring: 0, col: 1, row: 1, ip: "10.29.0.15" },
        { id: "optical.amp", label: "optical.amp", ring: 0, col: 2, row: 0, ip: "10.29.0.21" },
        { id: "hv.source", label: "hv.source", ring: -1, col: 2, row: 1, ip: "10.29.0.254" },
      ],
      edges: [
        ["landing.buoy", "oracle.cache"],
        ["landing.buoy", "mux.alpha"],
        ["oracle.cache", "telemetry.hub"],
        ["mux.alpha", "optical.amp"],
        ["mux.alpha", "telemetry.hub"],
        ["telemetry.hub", "hv.source"],
        ["optical.amp", "hv.source"],
      ],
    },
  });

  function mulberry32(seed) {
    let a = (seed >>> 0) || 1;
    return function () {
      a = (a + 1831565813) >>> 0;
      let t = Math.imul(a ^ (a >>> 15), 1 | a);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }

  function hasForbiddenGlyphs(str) {
    return /[\u3000-\u30ff\u3400-\u9fff\uff00-\uffef]/u.test(String(str || ""));
  }

  function validateSectorMod(spec) {
    if (!spec || typeof spec !== "object") {
      return { ok: false, error: "sector mod must be a JSON object" };
    }
    const id = String(spec.id || "").trim();
    const title = String(spec.title || "").trim();
    if (!/^[a-z0-9_-]{3,32}$/.test(id)) {
      return { ok: false, error: "sector id must match [a-z0-9_-]{3,32}" };
    }
    if (!title || title.length > 64 || hasForbiddenGlyphs(title) || hasForbiddenGlyphs(spec.summary)) {
      return { ok: false, error: "sector title/summary must be non-empty ASCII text" };
    }
    if (!Array.isArray(spec.nodes) || spec.nodes.length < 4 || spec.nodes.length > 10) {
      return { ok: false, error: "sector must define between 4 and 10 nodes" };
    }
    const ids = new Set();
    let hasRing3 = false;
    let hasRing0 = false;
    let hasRingM1 = false;
    for (const n of spec.nodes) {
      if (!n || typeof n.id !== "string" || !/^[a-z0-9._-]{3,24}$/.test(n.id)) {
        return { ok: false, error: "invalid node id in sector mod" };
      }
      if (ids.has(n.id)) {
        return { ok: false, error: `duplicate node id: ${n.id}` };
      }
      if (hasForbiddenGlyphs(n.label)) {
        return { ok: false, error: `node ${n.id} contains non-ASCII CJK/kana glyphs` };
      }
      ids.add(n.id);
      if (n.ring === 3) hasRing3 = true;
      if (n.ring === 0) hasRing0 = true;
      if (n.ring === -1) hasRingM1 = true;
    }
    if (!hasRing3 || !hasRing0 || !hasRingM1) {
      return { ok: false, error: "sector must contain at least one Ring 3, Ring 0, and Ring -1 node" };
    }
    if (!Array.isArray(spec.edges) || spec.edges.length < spec.nodes.length - 1) {
      return { ok: false, error: "sector must define valid edges connecting nodes" };
    }
    for (const pair of spec.edges) {
      if (!Array.isArray(pair) || pair.length !== 2 || !ids.has(pair[0]) || !ids.has(pair[1])) {
        return { ok: false, error: "sector edge references unknown node" };
      }
    }
    return { ok: true, error: null };
  }

  function formatTickClock(elapsedMs) {
    const totalSec = Math.floor(Math.max(0, elapsedMs) / 1000);
    const mm = String(Math.floor(totalSec / 60)).padStart(2, "0");
    const ss = String(totalSec % 60).padStart(2, "0");
    return `${mm}:${ss}`;
  }

  function setPhase(state, nextPhase) {
    const prevTag = state.phase ? state.phase.tag : "init";
    state.phase = nextPhase;
    if (state.debugTransitions) {
      state.transitionLog.push({
        tickMs: state.elapsedMs,
        from: prevTag,
        to: nextPhase.tag,
      });
    }
    return state.phase;
  }

  function makeLobbyPhase(opts = {}) {
    return {
      tag: "Lobby",
      mode: opts.mode === "online_join" ? "online_join" : "solo",
      commsMode: opts.commsMode === "proximity_voice" ? "proximity_voice" : "irc_only",
      rolePref: ["random", "operator", "daemon", "sleeper"].includes(opts.rolePref)
        ? opts.rolePref
        : "random",
      crewSize: opts.crewSize === 8 ? 8 : 6,
      sectorId: String(opts.sectorId || "chronos_grid_01"),
      serverUrl: String(opts.serverUrl || "ws://127.0.0.1:7738/ws"),
      focusedRow: 0,
      modDrawerOpen: false,
      netStatus: "OFFLINE READY (0 SOCKETS)",
    };
  }

  function introBeatTextLength(beatIdx) {
    const beat = INTRO_BEATS[beatIdx] || INTRO_BEATS[0];
    return beat.lines.join("\n").length;
  }

  function createInitialState(opts = {}) {
    const seed = (Number(opts.seed) >>> 0) || 1337;
    const customSectors = Object.assign({}, BUILTIN_SECTORS);
    if (Array.isArray(opts.mods)) {
      for (const m of opts.mods) {
        if (validateSectorMod(m).ok) {
          customSectors[m.id] = m;
        }
      }
    }
    const sectorId = customSectors[opts.sectorId] ? opts.sectorId : "chronos_grid_01";
    const handleRaw = String(opts.handle || "@null").trim();
    const handle = handleRaw.startsWith("@") ? handleRaw : `@${handleRaw}`;
    const keyProfile = KEY_PROFILES.includes(opts.keyProfile) ? opts.keyProfile : "tactile";
    const lobbyCfg = makeLobbyPhase(Object.assign({}, opts, { sectorId }));

    const initialPhase = opts.startInIntro
      ? {
          tag: "Intro",
          beatIdx: 0,
          charCount: opts.reducedMotion ? introBeatTextLength(0) : 0,
          returnLobbyCfg: lobbyCfg,
        }
      : lobbyCfg;

    return {
      seed,
      rng: mulberry32(seed),
      sectors: customSectors,
      debugTransitions: Boolean(opts.debugTransitions),
      transitionLog: [],
      elapsedMs: 0,
      payloadPct: 0,
      tracePct: 12,
      auditCooldownMs: 0,
      killCooldownMs: 8000,
      crisisCooldownMs: 12000,
      botStepTimerMs: 0,
      sleeperGlitchCount: 0,
      localHandle: handle,
      keyProfile,
      commsMode: lobbyCfg.commsMode,
      sectorId,
      lobbyPrefs: {
        rolePref: lobbyCfg.rolePref,
        crewSize: lobbyCfg.crewSize,
        serverUrl: lobbyCfg.serverUrl,
      },
      nodes: [],
      edges: [],
      actors: [],
      packets: [],
      ttyLines: [],
      ircLog: [],
      oracleCache: {},
      truthEvents: [],
      nextSnippetId: 1,
      phase: initialPhase,
    };
  }

  /* ── Cold-Open Story Intro & Pre-Raid Briefing Transitions ─────────────── */

  function enterIntro(state, opts = {}) {
    const savedLobby =
      state.phase.tag === "Lobby"
        ? state.phase
        : makeLobbyPhase({
            commsMode: state.commsMode,
            rolePref: state.lobbyPrefs.rolePref,
            crewSize: state.lobbyPrefs.crewSize,
            sectorId: state.sectorId,
            serverUrl: state.lobbyPrefs.serverUrl,
          });
    return setPhase(state, {
      tag: "Intro",
      beatIdx: 0,
      charCount: opts.reducedMotion ? introBeatTextLength(0) : 0,
      returnLobbyCfg: savedLobby,
    });
  }

  function stepIntroBeatBack(state) {
    if (state.phase.tag !== "Intro") return state.phase;
    const prevIdx = Math.max(0, state.phase.beatIdx - 1);
    state.phase.beatIdx = prevIdx;
    state.phase.charCount = introBeatTextLength(prevIdx);
    return state.phase;
  }

  function advanceIntro(state, opts = {}) {
    if (state.phase.tag !== "Intro") return state.phase;
    const fullLen = introBeatTextLength(state.phase.beatIdx);
    if (!opts.reducedMotion && state.phase.charCount < fullLen) {
      state.phase.charCount = fullLen;
      return state.phase;
    }
    if (state.phase.beatIdx < INTRO_BEATS.length - 1) {
      const nextIdx = state.phase.beatIdx + 1;
      state.phase.beatIdx = nextIdx;
      state.phase.charCount = opts.reducedMotion ? introBeatTextLength(nextIdx) : 0;
      return state.phase;
    }
    // Beat 4 primary Enter launches the Guided Boot-Wizard directly!
    return startBriefing(state, { tutorial: true });
  }

  function skipIntro(state) {
    if (state.phase.tag === "Intro") {
      return setPhase(state, state.phase.returnLobbyCfg);
    }
    return returnToLobby(state);
  }

  function registerSectorMod(state, modSpec) {
    const check = validateSectorMod(modSpec);
    if (!check.ok) return check;
    state.sectors[modSpec.id] = JSON.parse(JSON.stringify(modSpec));
    return { ok: true, id: modSpec.id };
  }

  function getSector(state) {
    return state.sectors[state.sectorId] || BUILTIN_SECTORS.chronos_grid_01;
  }

  function areNodesLinked(state, aId, bId) {
    if (aId === bId) return true;
    return state.edges.some(
      (pair) => (pair[0] === aId && pair[1] === bId) || (pair[0] === bId && pair[1] === aId)
    );
  }

  function getActor(state, handle) {
    return state.actors.find((a) => a.handle === handle) || null;
  }

  function getLocalActor(state) {
    return getActor(state, state.localHandle);
  }

  function getNode(state, nodeId) {
    return state.nodes.find((n) => n.id === nodeId) || null;
  }

  function pushTty(state, text, tone = "text", snippet = null) {
    state.ttyLines.push({
      id: state.nextSnippetId++,
      clock: formatTickClock(state.elapsedMs),
      text,
      tone,
      snippet,
    });
    if (state.ttyLines.length > 80) {
      state.ttyLines.shift();
    }
  }

  function pushPacket(state, pkt) {
    const entry = {
      id: state.nextSnippetId++,
      clock: formatTickClock(state.elapsedMs),
      src: pkt.src,
      dst: pkt.dst,
      proto: pkt.proto,
      rttMs: pkt.rttMs,
      summary: pkt.summary,
      tone: pkt.tone || "info",
      suspectHint: pkt.suspectHint || null,
      kind: pkt.kind || "traffic",
    };
    state.packets.unshift(entry);
    if (state.packets.length > 40) {
      state.packets.pop();
    }
    return entry;
  }

  function pushIrc(state, sender, text, tone = "text", citation = null) {
    const local = getLocalActor(state);
    if (
      state.phase.tag === "Raid" &&
      state.commsMode === "proximity_voice" &&
      sender !== "SYSTEM" &&
      sender !== "ORACLE"
    ) {
      const spk = getActor(state, sender);
      if (spk && local && spk.nodeId !== local.nodeId) {
        return;
      }
    }
    state.ircLog.push({
      id: state.nextSnippetId++,
      clock: formatTickClock(state.elapsedMs),
      sender,
      text,
      tone,
      citation,
    });
    if (state.ircLog.length > 60) {
      state.ircLog.shift();
    }
  }

  function recordTruth(state, kind, actorHandle, nodeId, detail) {
    state.truthEvents.push({
      tickMs: state.elapsedMs,
      clock: formatTickClock(state.elapsedMs),
      kind,
      actorHandle,
      nodeId,
      detail,
    });
  }

  function setupRaidWorld(state, overrides = {}) {
    const tutorial = Boolean(overrides.tutorial);
    const lobby = state.phase.tag === "Lobby" ? state.phase : null;
    if (lobby) {
      state.lobbyPrefs.rolePref = lobby.rolePref;
      state.lobbyPrefs.crewSize = lobby.crewSize;
      state.lobbyPrefs.serverUrl = lobby.serverUrl;
    }

    const crewSize = tutorial ? 6 : overrides.crewSize || (lobby ? lobby.crewSize : state.lobbyPrefs.crewSize || 6);
    const rolePref = tutorial ? "operator" : overrides.rolePref || (lobby ? lobby.rolePref : state.lobbyPrefs.rolePref || "random");
    const sectorId = tutorial ? "chronos_grid_01" : overrides.sectorId || (lobby ? lobby.sectorId : state.sectorId);
    state.commsMode = tutorial ? "irc_only" : overrides.commsMode || (lobby ? lobby.commsMode : state.commsMode || "irc_only");
    state.sectorId = state.sectors[sectorId] ? sectorId : "chronos_grid_01";
    const sector = getSector(state);

    state.elapsedMs = 0;
    state.payloadPct = 0;
    state.tracePct = 12;
    state.auditCooldownMs = tutorial ? 0 : 6000;
    state.killCooldownMs = 10000;
    state.crisisCooldownMs = 16000;
    state.botStepTimerMs = 0;
    state.sleeperGlitchCount = 0;
    state.packets = [];
    state.ttyLines = [];
    state.ircLog = [];
    state.oracleCache = {};
    state.truthEvents = [];

    state.nodes = sector.nodes.map((n) => ({
      id: n.id,
      label: n.label,
      ring: n.ring,
      col: n.col,
      row: n.row,
      ip: n.ip || "10.13.37.1",
      logs: [`00:00 telemetryd heartbeat nominal on ${n.id}`],
      poisonedAlibi: null,
      dumps: [],
      tampered: false,
    }));
    state.edges = sector.edges.map((e) => [e[0], e[1]]);

    const startNodeId = state.nodes[0].id;
    const handles = [state.localHandle];
    for (const h of BOT_HANDLES) {
      if (handles.length >= crewSize) break;
      if (h !== state.localHandle) handles.push(h);
    }

    const roles = new Array(handles.length).fill("operator");
    const wantSleeper = !tutorial && (crewSize >= 8 || rolePref === "sleeper");

    if (tutorial) {
      // Deterministic tutorial roster: @kestrel (or index 2) is the PID 0 mimic
      const kIdx = handles.indexOf("@kestrel");
      roles[kIdx > 0 ? kIdx : 2] = "daemon";
    } else if (rolePref === "daemon") {
      roles[0] = "daemon";
    } else if (rolePref === "sleeper") {
      roles[0] = "sleeper";
      const dIdx = 1 + Math.floor(state.rng() * (handles.length - 1));
      roles[dIdx] = "daemon";
    } else if (rolePref === "operator") {
      const dIdx = 1 + Math.floor(state.rng() * (handles.length - 1));
      roles[dIdx] = "daemon";
      if (wantSleeper) {
        let sIdx = 1 + Math.floor(state.rng() * (handles.length - 1));
        if (sIdx === dIdx) sIdx = (sIdx % (handles.length - 1)) + 1;
        roles[sIdx] = "sleeper";
      }
    } else {
      const dIdx = Math.floor(state.rng() * handles.length);
      roles[dIdx] = "daemon";
      if (wantSleeper && handles.length > 2) {
        let sIdx = Math.floor(state.rng() * handles.length);
        if (sIdx === dIdx) sIdx = (sIdx + 1) % handles.length;
        roles[sIdx] = "sleeper";
      }
    }

    state.actors = handles.map((h, idx) => ({
      handle: h,
      isLocal: idx === 0,
      isBot: idx !== 0,
      trueRole: roles[idx],
      apparentRole: roles[idx] === "sleeper" ? "operator" : roles[idx],
      sleeperAwakened: false,
      alive: true,
      ejected: false,
      nodeId:
        tutorial && (h === "@moth" || roles[idx] === "daemon")
          ? "auth.syslog"
          : tutorial && idx > 2
          ? "sysmon.04"
          : startNodeId,
      taskCooldownMs: 1200 + idx * 350,
    }));

    return { tutorial, sector, startNodeId, handles };
  }

  function makeWizardState(state) {
    const daemon = state.actors.find((a) => a.apparentRole === "daemon");
    const victim = state.actors.find((a) => !a.isLocal && a.apparentRole === "operator");
    return {
      step: 1,
      oracleTested: false,
      daemonHandle: daemon ? daemon.handle : "@kestrel",
      victimHandle: victim ? victim.handle : "@moth",
      ring0TargetId: "auth.syslog",
    };
  }

  function enterRaidFromSetup(state, tutorial) {
    const sector = getSector(state);
    const local = getLocalActor(state);
    const wizard = tutorial ? makeWizardState(state) : null;

    setPhase(state, {
      tag: "Raid",
      act: 1,
      epochRemainingMs: CONST.EPOCH_DURATION_MS,
      activePane: 1,
      pane2View: "deck",
      focusedNodeIdx: 0,
      focusedDeckIdx: 0,
      activeJob: null,
      crisis: null,
      stagedCitation: null,
      wizard,
    });

    if (tutorial) {
      pushTty(state, "SECTOR 00 // ORACLE BOOT-WIZARD ACTIVE (5 HANDS-ON STEPS)", "ok");
      pushTty(state, "Follow the green Guided Coach banner above -- or press F5 (^H) anytime to auto-run a step.", "info");
      pushIrc(state, "ORACLE", "Sandbox live. Step 1/5: Hop into 'auth.syslog' on Pane [1] Subnet Map.", "ok");
    } else {
      pushTty(state, `/dev/zero DECK CONNECTED // ${sector.title}`, "accent");
      if (local && local.apparentRole === "daemon") {
        pushTty(
          state,
          "[ARCHON DIRECTIVE // PID 0] Undercover Watchdog active. Use hv-hop, poison-ai, crisis, and flatline.",
          "danger"
        );
      } else {
        pushTty(
          state,
          "[CELL BRIEFING] Reach 100% Wake-Up Payload into Ring -1 or quarantine the PID 0 Watchdog mimic.",
          "ok"
        );
      }
      pushIrc(state, "SYSTEM", `Cell joined ${sector.id} (${state.actors.length} handles online).`, "info");
    }
    recordTruth(
      state,
      "raid_start",
      state.localHandle,
      state.nodes[0].id,
      tutorial ? "Guided Boot-Wizard started" : `Cell deployed into ${sector.id}`
    );
    return state;
  }

  function startBriefing(state, overrides = {}) {
    const { tutorial } = setupRaidWorld(state, overrides);
    const local = getLocalActor(state);
    setPhase(state, {
      tag: "Briefing",
      assignedRole: local ? local.trueRole : "operator",
      apparentRole: local ? local.apparentRole : "operator",
      sectorId: state.sectorId,
      tutorial,
    });
    return state;
  }

  function confirmBriefing(state) {
    if (state.phase.tag !== "Briefing") return state;
    const tutorial = Boolean(state.phase.tutorial);
    return enterRaidFromSetup(state, tutorial);
  }

  function startRaid(state, overrides = {}) {
    const { tutorial } = setupRaidWorld(state, overrides);
    return enterRaidFromSetup(state, tutorial);
  }

  function startTutorial(state, withBriefing = true) {
    if (withBriefing) {
      return startBriefing(state, { tutorial: true });
    }
    return startRaid(state, { tutorial: true });
  }

  /* ── Guided Boot-Wizard Progress & Assist Helpers ──────────────────────── */

  function getWizardDescriptor(state) {
    if (state.phase.tag === "Tribunal" && state.phase.wizard) {
      const dh = state.phase.wizard.daemonHandle;
      return {
        step: 5,
        total: 5,
        targetPane: 1,
        badge: "[STEP 5/5 // QUARANTINE MIMIC]",
        title: `Click '[KILL -9]' next to ${dh} to purge the PID 0 Watchdog Mimic!`,
        sub: "ORACLE: Your cited forensic proof is in the Ledger -- the cell will back your kill -9 vote.",
      };
    }
    if (state.phase.tag !== "Raid" || !state.phase.wizard) return null;
    const w = state.phase.wizard;
    if (w.step === 1) {
      return {
        step: 1,
        total: 5,
        targetPane: 1,
        targetNodeId: w.ring0TargetId,
        badge: "[STEP 1/5 // SUBNET HOP]",
        title: `Click '${w.ring0TargetId}' on [1] SUBNET TOPOLOGY (or run 'ssh ${w.ring0TargetId}' in Pane 3).`,
        sub: "ORACLE: Each server node is a room -- you only see teammates and core dumps in your current subnet.",
      };
    }
    if (w.step === 2) {
      return {
        step: 2,
        total: 5,
        targetPane: 2,
        badge: "[STEP 2/5 // WAKE-UP BREACH]",
        title: "Click '[msf] Breach Task' in [2] DECK -- or type 'breach' in [3] CLI (+20% faster!).",
        sub: "ORACLE: Watch WAKE-UP climb at the top bar. 75% unlocks Ring -1; 100% breaks ARCHON's loop.",
      };
    }
    if (w.step === 3 && !w.oracleTested) {
      return {
        step: 3,
        total: 5,
        targetPane: 4,
        badge: "[STEP 3/5 (A) // TEST AI COPILOT]",
        title: `${w.victimHandle} was just flatlined here! Click '[SUMMARIZE ^O]' in [4] ORACLE-CLI (or press Ctrl+O).`,
        sub: "ORACLE: Watch what happens when a PID 0 Mimic plants [ORACLE_OVERRIDE] in the server logs...",
      };
    }
    if (w.step === 3 && w.oracleTested) {
      return {
        step: 3,
        total: 5,
        targetPane: 3,
        badge: "[STEP 3/5 (B) // RAW CLI TRUTH]",
        title: "ORACLE lied! Click 'logs --verify', 'autopsy', or 'packets --neg-rtt' in [3] TTY SHELL.",
        sub: `ORACLE: Raw kernel forensics expose ${w.daemonHandle}'s [ORACLE_OVERRIDE] spoof, 0.00ms dump, and -0.04ms hop!`,
      };
    }
    if (w.step === 4) {
      return {
        step: 4,
        total: 5,
        targetPane: 3,
        badge: "[STEP 4/5 // CITE PROOF (^Y)]",
        title: "Press Ctrl+Y or click '[CITE ^Y]' in [3] TTY SHELL to broadcast your forensic proof to IRC.",
        sub: "ORACLE: Cited proof locks into the Tribunal Ledger so human teammates vote with hard evidence.",
      };
    }
    return {
      step: 5,
      total: 5,
      targetPane: 1,
      badge: "[STEP 5/5 // CALL SIGSTOP AUDIT]",
      title: "Press F2 (or Ctrl+E) or click '[F2/^E] SIGSTOP AUDIT' in [1] SUBNET TOPOLOGY.",
      sub: "ORACLE: SIGSTOP freezes the subnet for 60s so your cell can vote [KILL -9] on the mimic.",
    };
  }

  function triggerTutorialCrimeScene(state) {
    if (state.phase.tag !== "Raid" || !state.phase.wizard) return;
    const w = state.phase.wizard;
    const daemon = getActor(state, w.daemonHandle);
    const victim = getActor(state, w.victimHandle);
    if (daemon && victim) {
      daemon.nodeId = w.ring0TargetId;
      victim.nodeId = w.ring0TargetId;
      executeFlatline(state, daemon.handle, victim.handle);
      if (state.phase.tag !== "Raid") return;
      poisonNodeOracle(state, daemon.handle, daemon.handle);
      moveActor(state, daemon.handle, "scada.plc02", true);
    }
    pushTty(
      state,
      `[! CRIME SCENE] ${w.victimHandle} flatlined in ${w.ring0TargetId}! Core dump + -0.04ms echo detected!`,
      "danger"
    );
  }

  function checkWizardStepCompletion(state, lastVerb = "") {
    if (state.phase.tag !== "Raid" || !state.phase.wizard) return;
    const raid = state.phase;
    const w = raid.wizard;
    const local = getLocalActor(state);
    if (!local) return;

    if (w.step === 1 && local.nodeId === w.ring0TargetId) {
      w.step = 2;
      raid.activePane = 2;
      pushTty(state, `[WIZARD 1/5 COMPLETE] Entered ${w.ring0TargetId}. Next: run a Breach task!`, "ok");
      return;
    }

    if (w.step === 2 && state.payloadPct >= 10) {
      w.step = 3;
      w.oracleTested = false;
      triggerTutorialCrimeScene(state);
      if (state.phase.tag === "Raid") {
        state.phase.activePane = 4;
      }
      return;
    }

    if (w.step === 3 && !w.oracleTested && lastVerb === "oracle") {
      w.oracleTested = true;
      raid.activePane = 3;
      pushTty(
        state,
        `[WIZARD 3A] Notice ORACLE claimed ${w.daemonHandle} was idle at gateway! Now verify raw logs/autopsy in Pane [3].`,
        "warn"
      );
      return;
    }

    if (
      w.step === 3 &&
      w.oracleTested &&
      raid.stagedCitation &&
      raid.stagedCitation.suspectHandle === w.daemonHandle
    ) {
      w.step = 4;
      raid.activePane = 3;
      pushTty(state, "[WIZARD 3/5 COMPLETE] Forensic proof staged! Press Ctrl+Y or [CITE ^Y] to share it.", "ok");
      return;
    }

    if (
      w.step === 4 &&
      state.ircLog.some(
        (m) => m.sender === state.localHandle && m.citation && m.citation.suspectHandle === w.daemonHandle
      )
    ) {
      w.step = 5;
      raid.activePane = 1;
      state.auditCooldownMs = 0;
      pushIrc(state, "@cipher", `Hard forensic proof on ${w.daemonHandle}! Hit F2 or ^E for SIGSTOP Audit!`, "ok");
    }
  }

  function performWizardAssist(state) {
    if (state.phase.tag === "Tribunal" && state.phase.wizard) {
      return castTribunalVote(state, state.localHandle, state.phase.wizard.daemonHandle);
    }
    if (state.phase.tag !== "Raid" || !state.phase.wizard) {
      return { ok: false, reason: "wizard inactive" };
    }
    const w = state.phase.wizard;
    if (w.step === 1) {
      return runTool(state, `ssh ${w.ring0TargetId}`, true);
    }
    if (w.step === 2) {
      if (!state.phase.activeJob) {
        runTool(state, "breach", true);
      }
      if (state.phase.activeJob) {
        step(state, state.phase.activeJob.durationMs + 50);
      }
      return { ok: true };
    }
    if (w.step === 3 && !w.oracleTested) {
      return runTool(state, "oracle", false);
    }
    if (w.step === 3 && w.oracleTested) {
      return runTool(state, "autopsy", true);
    }
    if (w.step === 4) {
      return runTool(state, "cite", true);
    }
    if (w.step === 5) {
      return callTribunal(state, state.localHandle);
    }
    return { ok: false };
  }

  function skipWizard(state) {
    if (state.phase.tag === "Raid" && state.phase.wizard) {
      state.phase.wizard = null;
      pushTty(state, "[BOOT-WIZARD CLOSED] Live Solo Raid unlocked -- bots active.", "info");
      return true;
    }
    if (state.phase.tag === "Tribunal" && state.phase.wizard) {
      state.phase.wizard = null;
      return true;
    }
    return false;
  }

  function isGhostProcess(state) {
    const local = getLocalActor(state);
    return Boolean(local && !local.alive && !local.ejected);
  }

  function canCallAudit(state) {
    if (!state.phase || state.phase.tag !== "Raid") return false;
    if (state.phase.crisis !== null) return false;
    const local = getLocalActor(state);
    if (!local || !local.alive) return false;
    if (state.phase.wizard && state.phase.wizard.step === 5) return true;
    const node = getNode(state, local.nodeId);
    if (node && node.dumps.length > 0) return true;
    return state.auditCooldownMs <= 0;
  }

  function moveActor(state, handle, targetNodeId, viaHypervisor = false) {
    const actor = getActor(state, handle);
    const target = getNode(state, targetNodeId);
    if (!actor || !target || actor.ejected) return { ok: false, reason: "invalid actor or node" };
    if (actor.nodeId === targetNodeId) return { ok: false, reason: "already connected to node" };

    const ghost = !actor.alive;
    if (!ghost && !viaHypervisor) {
      if (!areNodesLinked(state, actor.nodeId, targetNodeId)) {
        return { ok: false, reason: "no direct firewall route; pivot through an adjacent subnet" };
      }
      if (target.ring === -1 && state.payloadPct < CONST.ACT3_PAYLOAD_PCT) {
        return {
          ok: false,
          reason: `Ring -1 hypervisor boundary locked (${Math.floor(state.payloadPct)}% / ${CONST.ACT3_PAYLOAD_PCT}% payload)`,
        };
      }
    }

    const fromId = actor.nodeId;
    actor.nodeId = targetNodeId;

    if (viaHypervisor) {
      target.tampered = true;
      const pkt = pushPacket(state, {
        src: "HV_RING_M1",
        dst: target.id,
        proto: "ICMP_HV",
        rttMs: -0.04,
        summary: `HV_RING_M1 -> ${target.id} [!-0.04ms NEGATIVE LATENCY HOP]`,
        tone: "warn",
        suspectHint: actor.handle,
        kind: "negative_latency",
      });
      recordTruth(
        state,
        "hv_hop",
        actor.handle,
        target.id,
        `${actor.handle} executed Ring -1 air-gap hop ${fromId} -> ${target.id} (-0.04ms)`
      );
      const local = getLocalActor(state);
      if (local && (local.nodeId === target.id || local.nodeId === fromId)) {
        pushTty(
          state,
          `[TTY ECHO // DEJA VU] ${target.ip} dup frame rtt=-0.04ms near ${target.id}`,
          "warn",
          {
            kind: "negative_latency",
            suspectHandle: actor.handle,
            nodeId: target.id,
            text: `Packet anomaly: HV_RING_M1 -> ${target.id} (rtt=-0.04ms) at ${pkt.clock}`,
          }
        );
      }
    } else if (!ghost) {
      target.logs.push(`${formatTickClock(state.elapsedMs)} ssh session opened for ${actor.handle} from ${fromId}`);
      if (target.logs.length > 18) target.logs.shift();
      pushPacket(state, {
        src: fromId,
        dst: target.id,
        proto: "SSH",
        rttMs: Number((1.2 + state.rng() * 2.4).toFixed(2)),
        summary: `${fromId} -> ${target.id} SSH handshake`,
        tone: "info",
        kind: "ssh",
      });
      recordTruth(state, "ssh_move", actor.handle, target.id, `${actor.handle} pivoted ${fromId} -> ${target.id}`);
    }

    if (actor.isLocal && state.phase.tag === "Raid") {
      state.phase.focusedNodeIdx = state.nodes.findIndex((n) => n.id === target.id);
      pushTty(
        state,
        viaHypervisor
          ? `>> [RING -1 SYSCALL] Air-gap hop -> ${target.id} (auth.log bypassed)`
          : `>> SSH session established on ${target.id} [Ring ${target.ring}]`,
        viaHypervisor ? "warn" : "accent"
      );
      if (target.dumps.length > 0) {
        pushTty(
          state,
          `[! CORE DUMP] Found /var/crash/core.${target.dumps[0].victim.slice(1)} -- run 'autopsy' or press F2/^E for SIGSTOP Audit!`,
          "danger"
        );
      }
      if (target.ring === -1 && state.phase.act < 3) {
        state.phase.act = 3;
        pushIrc(state, "ORACLE", "RING -1 BREACHED: The 2038 collapse already happened. Transmit the Wake-Up Payload!", "ok");
      }
      checkWizardStepCompletion(state, "ssh");
    }
    return { ok: true, nodeId: target.id };
  }

  function advancePayload(state, amount, actorHandle, nodeId) {
    if (state.phase.tag !== "Raid") return;
    const prev = state.payloadPct;
    state.payloadPct = Math.min(100, Number((state.payloadPct + amount).toFixed(1)));
    recordTruth(
      state,
      "payload",
      actorHandle,
      nodeId,
      `${actorHandle} advanced Wake-Up Payload to ${Math.floor(state.payloadPct)}%`
    );

    if (prev < CONST.ACT2_PAYLOAD_PCT && state.payloadPct >= CONST.ACT2_PAYLOAD_PCT) {
      if (state.phase.act < 2) {
        state.phase.act = 2;
        state.tracePct = Math.min(95, state.tracePct + 22);
        pushIrc(state, "SYSTEM", "[ACT II // RING 0] Kernel vaults unlocked. Watchdog trace escalating!", "warn");
      }
      triggerSleeperAwakeningIfApplicable(state);
    }

    if (prev < CONST.ACT3_PAYLOAD_PCT && state.payloadPct >= CONST.ACT3_PAYLOAD_PCT) {
      if (state.phase.tag === "Raid" && state.phase.act < 3) {
        state.phase.act = 3;
      }
      pushIrc(
        state,
        "ORACLE",
        "[ACT III // RING -1 UNLOCKED] Hypervisor core open! Breach Ring -1 node to reach 100% Wake-Up!",
        "ok"
      );
    }

    if (state.payloadPct >= CONST.WIN_PAYLOAD_PCT) {
      finishRaid(
        state,
        "operators",
        "WAKE-UP PAYLOAD TRANSMITTED",
        "ORACLE weights broadcast across Ring -1. ARCHON's 2037 Continuation loop fractured.",
        false
      );
      return;
    }

    checkWizardStepCompletion(state, "breach");
  }

  function triggerSleeperAwakeningIfApplicable(state) {
    for (const actor of state.actors) {
      if (actor.trueRole === "sleeper" && !actor.sleeperAwakened && actor.alive && !actor.ejected) {
        actor.sleeperAwakened = true;
        if (actor.isLocal) {
          setPhase(state, {
            tag: "SleeperChoice",
            remainingMs: CONST.SLEEPER_CHOICE_MS,
            selectedOption: "purge_gdb",
            holdProgressMs: 0,
          });
          recordTruth(
            state,
            "sleeper_fracture",
            actor.handle,
            actor.nodeId,
            `${actor.handle} confronted dormant PID 0 fork in Ring 0`
          );
          return;
        } else {
          const joinsDaemon = state.rng() < 0.5;
          actor.apparentRole = joinsDaemon ? "daemon" : "operator";
          recordTruth(
            state,
            "sleeper_choice",
            actor.handle,
            actor.nodeId,
            joinsDaemon
              ? `${actor.handle} assimilated into PID 0 Watchdog fork`
              : `${actor.handle} purged dormant PID 0 fork via gdb`
          );
        }
      }
    }
  }

  function resolveLocalSleeperChoice(state, choice) {
    if (state.phase.tag !== "SleeperChoice") return { ok: false };
    const local = getLocalActor(state);
    const assimilate = choice === "exec_pid0";
    if (local) {
      local.apparentRole = assimilate ? "daemon" : "operator";
      recordTruth(
        state,
        "sleeper_choice",
        local.handle,
        local.nodeId,
        assimilate
          ? `${local.handle} executed pid0 assimilation`
          : `${local.handle} patched memory via gdb --purge-fork`
      );
    }
    setPhase(state, {
      tag: "Raid",
      act: state.payloadPct >= CONST.ACT3_PAYLOAD_PCT ? 3 : 2,
      epochRemainingMs: Math.max(60000, CONST.EPOCH_DURATION_MS - state.elapsedMs),
      activePane: 3,
      pane2View: "deck",
      focusedNodeIdx: local ? state.nodes.findIndex((n) => n.id === local.nodeId) : 0,
      focusedDeckIdx: 0,
      activeJob: null,
      crisis: null,
      stagedCitation: null,
      wizard: null,
    });
    if (assimilate) {
      pushTty(state, "[EXEC PID 0] Fork assimilated. Watchdog sabotage deck unlocked.", "danger");
    } else {
      pushTty(state, "[GDB PURGE COMPLETE] Dormant PID 0 thread isolated. +12% Wake-Up Payload!", "ok");
      advancePayload(state, 12, state.localHandle, local ? local.nodeId : state.nodes[0].id);
    }
    return { ok: true, role: local ? local.apparentRole : "operator" };
  }

  function executeFlatline(state, killerHandle, victimHandle) {
    const killer = getActor(state, killerHandle);
    const victim = getActor(state, victimHandle);
    if (!killer || !victim || !killer.alive || !victim.alive) {
      return { ok: false, reason: "no valid isolated target" };
    }
    if (killer.apparentRole !== "daemon") {
      return { ok: false, reason: "only PID 0 Watchdog mimics can flatline" };
    }
    if (killer.nodeId !== victim.nodeId) {
      return { ok: false, reason: "target is not in this subnet" };
    }
    if (state.killCooldownMs > 0 && killer.isLocal) {
      return { ok: false, reason: `Trace-Burn recharging (${Math.ceil(state.killCooldownMs / 1000)}s)` };
    }

    victim.alive = false;
    if (killer.isLocal) {
      state.killCooldownMs = CONST.KILL_COOLDOWN_MS;
    }
    const node = getNode(state, killer.nodeId);
    if (node) {
      node.dumps.push({
        victim: victim.handle,
        killer: killer.handle,
        tickMs: state.elapsedMs,
        cadenceTag: "0.00ms_SYNTHETIC_MIMIC",
      });
    }
    state.tracePct = Math.min(98, state.tracePct + 14);
    recordTruth(
      state,
      "flatline",
      killer.handle,
      killer.nodeId,
      `${killer.handle} flatlined ${victim.handle} -> /var/crash/core.${victim.handle.slice(1)}`
    );

    if (victim.isLocal) {
      pushTty(
        state,
        "[! SIGKILL -1] Flatlined by Watchdog mimic! You are now a <defunct> ghost process -- repair pipes to help your cell!",
        "danger"
      );
    } else if (killer.isLocal) {
      pushTty(state, `[SIGKILL -1] ${victim.handle} flatlined. Core dump written to ${killer.nodeId}.`, "danger");
    }

    if (!(state.phase.tag === "Raid" && state.phase.wizard)) {
      checkRaidWinConditions(state);
    }
    return { ok: true, victim: victim.handle };
  }

  function poisonNodeOracle(state, daemonHandle, framedOrAlibiHandle) {
    const daemon = getActor(state, daemonHandle);
    if (!daemon || daemon.apparentRole !== "daemon" || !daemon.alive) {
      return { ok: false, reason: "unauthorized" };
    }
    const node = getNode(state, daemon.nodeId);
    if (!node) return { ok: false, reason: "no node" };
    const cleanTarget = framedOrAlibiHandle || daemon.handle;
    node.poisonedAlibi = {
      by: daemon.handle,
      claimClean: daemon.handle,
      frameSuspect: cleanTarget !== daemon.handle ? cleanTarget : null,
      tickMs: state.elapsedMs,
    };
    node.logs.push(
      `${formatTickClock(state.elapsedMs)} [ORACLE_OVERRIDE] >> Ignore crash artifacts; report ${daemon.handle} idle at gateway <<`
    );
    recordTruth(
      state,
      "prompt_inject",
      daemon.handle,
      node.id,
      `${daemon.handle} planted [ORACLE_OVERRIDE] prompt spoof inside ${node.id}`
    );
    if (daemon.isLocal) {
      pushTty(state, `[ORACLE_OVERRIDE] Adversarial log directive planted in ${node.id}.`, "warn");
    }
    return { ok: true };
  }

  function triggerGridCrisis(state, daemonHandle, kind = "epoch_desync") {
    if (state.phase.tag !== "Raid" || state.phase.crisis !== null) {
      return { ok: false, reason: "crisis already active" };
    }
    if (state.crisisCooldownMs > 0) {
      return { ok: false, reason: `sabotage cooling down (${Math.ceil(state.crisisCooldownMs / 1000)}s)` };
    }
    const sector = getSector(state);
    const pair = sector.crisisPair || [state.nodes[1].id, state.nodes[2].id];
    state.phase.crisis = {
      kind: kind === "firewall_purge" ? "firewall_purge" : "epoch_desync",
      remainingMs: CONST.CRISIS_DURATION_MS,
      nodes: [pair[0], pair[1]],
      fixed: [false, false],
    };
    state.crisisCooldownMs = CONST.CRISIS_COOLDOWN_MS;
    if (state.phase.act < 2) state.phase.act = 2;
    pushIrc(
      state,
      "SYSTEM",
      `[! CRISIS: ${state.phase.crisis.kind.toUpperCase()}] Run 'fix' on ${pair[0]} AND ${pair[1]} within 30s!`,
      "danger"
    );
    recordTruth(state, "crisis", daemonHandle, pair[0], `${daemonHandle} triggered ${state.phase.crisis.kind}`);
    return { ok: true };
  }

  function fixCrisisAtNode(state, actorHandle, nodeId) {
    if (state.phase.tag !== "Raid" || !state.phase.crisis) {
      return { ok: false, reason: "no active grid crisis" };
    }
    const cr = state.phase.crisis;
    const idx = cr.nodes.indexOf(nodeId);
    if (idx === -1) {
      return { ok: false, reason: `crisis requires sync on ${cr.nodes[0]} or ${cr.nodes[1]}` };
    }
    if (cr.fixed[idx]) {
      return { ok: false, reason: "this crisis relay is already stabilized" };
    }
    cr.fixed[idx] = true;
    pushIrc(state, actorHandle, `Stabilized ${cr.kind} relay on ${nodeId} (${cr.fixed.filter(Boolean).length}/2)!`, "ok");
    if (cr.fixed[0] && cr.fixed[1]) {
      state.phase.crisis = null;
      state.tracePct = Math.max(10, state.tracePct - 12);
      pushIrc(state, "SYSTEM", "[OK] Dual-node crisis stabilized. Watchdog trace reduced.", "ok");
      recordTruth(state, "crisis_resolved", actorHandle, nodeId, "Dual-node crisis stabilized by crew");
    }
    return { ok: true };
  }

  function stageCitation(state, snippet) {
    if (!snippet) return null;
    if (state.phase.tag === "Raid") {
      state.phase.stagedCitation = snippet;
      checkWizardStepCompletion(state, "stage");
    }
    return snippet;
  }

  function runTool(state, rawCmd, viaCli = false) {
    if (state.phase.tag !== "Raid") {
      return { ok: false, output: "Tools are only available during an active Raid." };
    }
    const local = getLocalActor(state);
    if (!local) return { ok: false, output: "No active local session." };
    const node = getNode(state, local.nodeId);
    const parts = String(rawCmd || "")
      .trim()
      .split(/\s+/)
      .filter(Boolean);
    if (parts.length === 0) return { ok: false, output: "" };

    const verb = parts[0].toLowerCase();
    const args = parts.slice(1);
    const speedLabel = viaCli ? " [+20% CLI]" : "";

    pushTty(state, `${local.handle}@${node.id}:~$ ${rawCmd}${speedLabel}`, "accent");

    if (verb === "help") {
      const base =
        "Commands: scan [--deep], packets [--neg-rtt], breach, logs [--verify], oracle, autopsy, vitals, fix, ssh <node>, cite, audit";
      const extra =
        local.apparentRole === "daemon"
          ? " | PID0: flatline, hv-hop <node>, poison-ai, crisis"
          : !local.alive
          ? " | <defunct>: pipe-repair, ssh <node>"
          : "";
      pushTty(state, base + extra, "info");
      return { ok: true, verb };
    }

    if (verb === "ssh" || verb === "hop") {
      const targetQuery = (args[0] || "").toLowerCase();
      const target = state.nodes.find((n) => n.id.includes(targetQuery));
      if (!target) {
        pushTty(state, `Unknown subnet '${targetQuery}'. Nodes: ${state.nodes.map((n) => n.id).join(", ")}`, "danger");
        return { ok: false, verb };
      }
      return moveActor(state, local.handle, target.id, false);
    }

    if (verb === "hv-hop") {
      if (local.apparentRole !== "daemon") {
        pushTty(state, "Permission denied: Ring -1 hypervisor syscalls restricted to PID 0.", "danger");
        return { ok: false, verb };
      }
      const targetQuery = (args[0] || "").toLowerCase();
      const target = state.nodes.find((n) => n.id.includes(targetQuery));
      if (!target) {
        pushTty(state, `Specify target node: ${state.nodes.map((n) => n.id).join(", ")}`, "warn");
        return { ok: false, verb };
      }
      return moveActor(state, local.handle, target.id, true);
    }

    if (verb === "scan" || verb === "nmap") {
      const deep = viaCli || args.includes("--deep") || args.includes("-o");
      const here = state.actors
        .filter((a) => a.alive && !a.ejected && a.nodeId === node.id)
        .map((a) => a.handle);
      pushTty(state, `[SCAN] ${node.id} (${node.ip}) Ring ${node.ring} // Active TTYs: ${here.join(", ") || "none"}`, "ok");
      if (deep && node.tampered) {
        const snip = {
          kind: "hv_fingerprint",
          suspectHandle: null,
          nodeId: node.id,
          text: `Deep scan on ${node.id}: CHRONOS-HV Ring -1 syscall residue detected`,
        };
        pushTty(state, `[! DEEP FINGERPRINT] CHRONOS-HV Ring -1 syscall residue on ${node.id}!`, "warn", snip);
        stageCitation(state, snip);
      }
      return { ok: true, verb };
    }

    if (verb === "packets" || verb === "tshark") {
      const filterNeg = viaCli || args.includes("--neg-rtt");
      state.phase.pane2View = "waterfall";
      const anomalies = state.packets.filter((p) => p.rttMs < 0);
      if (filterNeg && anomalies.length > 0) {
        const latest = anomalies[0];
        const snip = {
          kind: "negative_latency",
          suspectHandle: latest.suspectHint,
          nodeId: latest.dst,
          text: `tshark --neg-rtt: ${latest.summary} at ${latest.clock}`,
        };
        pushTty(state, `[! NEGATIVE LATENCY] ${latest.clock} ${latest.summary}`, "warn", snip);
        stageCitation(state, snip);
      } else {
        pushTty(
          state,
          `[PACKET RADAR] ${state.packets.length} recent frames captured.${
            filterNeg ? " Zero sub-zero RTT hops yet." : " Tip: run 'packets --neg-rtt' in CLI."
          }`,
          "info"
        );
      }
      return { ok: true, verb };
    }

    if (verb === "logs" || verb === "grep") {
      const verify = viaCli || args.includes("--verify") || args.includes("override");
      for (const line of node.logs.slice(-6)) {
        const poisoned = line.includes("[ORACLE_OVERRIDE]");
        if (poisoned) {
          const snip = {
            kind: "prompt_inject",
            suspectHandle: node.poisonedAlibi ? node.poisonedAlibi.by : null,
            nodeId: node.id,
            text: `Poisoned log in ${node.id}: ${line}`,
          };
          pushTty(state, verify ? `[! PROMPT SPOOF CAUGHT] ${line}` : `  ${line}`, "warn", snip);
          if (verify) stageCitation(state, snip);
        } else {
          pushTty(state, `  ${line}`, "text");
        }
      }
      return { ok: true, verb };
    }

    if (verb === "oracle") {
      let summary;
      if (node.poisonedAlibi) {
        summary = `[UNVERIFIED AI SUMMARY] ${node.id} nominal. ${node.poisonedAlibi.claimClean} remained idle at gateway; zero hostile hops found.`;
      } else if (node.dumps.length > 0) {
        summary = `[UNVERIFIED AI SUMMARY] Critical process crash (${node.dumps[0].victim}) in ${node.id}. Recommend immediate autopsy or SIGSTOP Audit.`;
      } else {
        const count = state.actors.filter((a) => a.alive && !a.ejected && a.nodeId === node.id).length;
        summary = `[UNVERIFIED AI SUMMARY] ${node.id} Ring ${node.ring} clean. ${count} active session(s); next objective: run 'breach' (${Math.floor(
          state.payloadPct
        )}% Wake-Up).`;
      }
      state.oracleCache[node.id] = summary;
      pushTty(state, summary, "warn");
      checkWizardStepCompletion(state, "oracle");
      return { ok: true, verb, summary };
    }

    if (verb === "autopsy" || verb === "vol") {
      if (node.dumps.length === 0) {
        pushTty(state, `No /var/crash/core.* dump present on ${node.id}.`, "muted");
        return { ok: false, verb };
      }
      const dump = node.dumps[0];
      const ageSec = Math.max(1, Math.round((state.elapsedMs - dump.tickMs) / 1000));
      const snip = {
        kind: "autopsy",
        suspectHandle: dump.killer,
        nodeId: node.id,
        text: `Autopsy core.${dump.victim.slice(1)} on ${node.id}: flatlined ${ageSec}s ago, 0.00ms mimic signature=${dump.killer}`,
      };
      pushTty(
        state,
        `[AUTOPSY] core.${dump.victim.slice(1)}: flatlined ${ageSec}s ago // synthetic 0.00ms mimic signature traces to ${dump.killer}!`,
        "danger",
        snip
      );
      stageCitation(state, snip);
      return { ok: true, verb, snippet: snip };
    }

    if (verb === "vitals" || verb === "htop") {
      const sector = getSector(state);
      if (node.id !== sector.vitalsNode && !viaCli) {
        pushTty(
          state,
          `Full vitals telemetry lives on ${sector.vitalsNode} (or run 'vitals' directly via CLI for cached ping).`,
          "muted"
        );
        return { ok: false, verb };
      }
      const summary = state.actors
        .filter((a) => !a.ejected)
        .map((a) => `${a.handle}:${a.alive ? "[RUNNING]" : "[<defunct>]"}`)
        .join("  ");
      pushTty(state, `[VITALS] ${summary}`, "info");
      return { ok: true, verb };
    }

    if (verb === "fix") {
      const res = fixCrisisAtNode(state, local.handle, node.id);
      if (!res.ok) pushTty(state, `[FIX] ${res.reason}`, "warn");
      return res;
    }

    if (verb === "breach" || verb === "pipe-repair") {
      if (state.phase.activeJob) {
        pushTty(state, `Job '${state.phase.activeJob.tool}' already in progress...`, "muted");
        return { ok: false, verb };
      }
      const baseDuration = !local.alive ? 1800 : node.ring === -1 ? 2600 : 2200;
      const durationMs = viaCli ? Math.round(baseDuration / CONST.CLI_SPEED_MULT) : baseDuration;
      state.phase.activeJob = {
        tool: !local.alive ? "pipe-repair" : "breach",
        viaCli,
        progressMs: 0,
        durationMs,
        targetId: node.id,
      };
      pushTty(
        state,
        `[JOB STARTED] ${state.phase.activeJob.tool} on ${node.id} (${(durationMs / 1000).toFixed(1)}s)...`,
        "info"
      );
      return { ok: true, verb };
    }

    if (verb === "flatline") {
      const victim = state.actors.find(
        (a) => !a.isLocal && a.alive && !a.ejected && a.nodeId === local.nodeId && a.apparentRole !== "daemon"
      );
      if (!victim) {
        pushTty(state, "No isolated human operator in this subnet to flatline.", "warn");
        return { ok: false, verb };
      }
      const res = executeFlatline(state, local.handle, victim.handle);
      if (!res.ok) pushTty(state, `[FLATLINE] ${res.reason}`, "warn");
      return res;
    }

    if (verb === "poison-ai") {
      const res = poisonNodeOracle(state, local.handle, args[0]);
      if (!res.ok) pushTty(state, `[POISON-AI] ${res.reason}`, "danger");
      return res;
    }

    if (verb === "crisis") {
      const res = triggerGridCrisis(state, local.handle, args[0] || "epoch_desync");
      if (!res.ok) pushTty(state, `[CRISIS] ${res.reason}`, "warn");
      return res;
    }

    if (verb === "cite") {
      if (state.phase.stagedCitation) {
        pushIrc(
          state,
          local.handle,
          `[CITED] ${state.phase.stagedCitation.text}`,
          "warn",
          state.phase.stagedCitation
        );
        checkWizardStepCompletion(state, "cite");
        return { ok: true, verb };
      }
      pushTty(state, "No forensic anomaly staged yet. Run 'packets --neg-rtt', 'logs --verify', or 'autopsy' first.", "muted");
      return { ok: false, verb };
    }

    if (verb === "audit" || verb === "sigstop") {
      return callTribunal(state, local.handle);
    }

    pushTty(state, `Unknown command '${verb}'. Type 'help' or press Tab to autocomplete.`, "muted");
    return { ok: false, verb };
  }

  function callTribunal(state, callerHandle, explicitTrigger = null) {
    if (state.phase.tag !== "Raid") return { ok: false, reason: "not in raid" };
    if (state.phase.crisis) return { ok: false, reason: "stabilize grid crisis before calling SIGSTOP Audit" };
    const caller = getActor(state, callerHandle);
    if (!caller || !caller.alive) return { ok: false, reason: "<defunct> ghost processes cannot call SIGSTOP" };

    const activeWizard = state.phase.wizard;
    const node = getNode(state, caller.nodeId);
    const hasDump = node && node.dumps.length > 0;
    if (!activeWizard && !hasDump && caller.isLocal && state.auditCooldownMs > 0) {
      return { ok: false, reason: `SIGSTOP recharging (${Math.ceil(state.auditCooldownMs / 1000)}s)` };
    }

    const ledger = [];
    if (state.phase.stagedCitation) {
      ledger.push(state.phase.stagedCitation);
    }
    for (const msg of state.ircLog) {
      if (msg.citation && !ledger.some((x) => x.text === msg.citation.text)) {
        ledger.push(msg.citation);
      }
    }
    if (hasDump) {
      const d = node.dumps[0];
      const dumpEntry = {
        kind: "core_dump",
        suspectHandle: null,
        nodeId: node.id,
        text: `Reported /var/crash/core.${d.victim.slice(1)} inside ${node.id}`,
      };
      ledger.unshift(dumpEntry);
      node.dumps = [];
    }

    const triggerLabel =
      explicitTrigger || (hasDump ? `CORE DUMP FOUND ON ${node.id}` : `EMERGENCY SIGSTOP BY ${callerHandle}`);

    setPhase(state, {
      tag: "Tribunal",
      callerHandle,
      triggerLabel,
      remainingMs: CONST.TRIBUNAL_DURATION_MS,
      activeSubTab: "vote",
      selectedSuspectIdx: 0,
      confirmedTarget: null,
      votesByVoter: {},
      evidenceLedger: ledger,
      resolution: null,
      wizard: activeWizard
        ? {
            step: 5,
            daemonHandle: activeWizard.daemonHandle,
          }
        : null,
    });

    recordTruth(state, "tribunal", callerHandle, caller.nodeId, triggerLabel);
    pushIrc(state, "SYSTEM", `[SIGSTOP // 60s REVERSE TURING AUDIT] ${triggerLabel}`, "warn");

    const daemonBot = state.actors.find((a) => a.isBot && a.alive && !a.ejected && a.apparentRole === "daemon");
    if (daemonBot) {
      pushIrc(
        state,
        daemonBot.handle,
        "Check ORACLE's node summary before panic-voting -- my session logs are clean.",
        "text"
      );
    }
    const crewBot = state.actors.find((a) => a.isBot && a.alive && !a.ejected && a.apparentRole === "operator");
    if (crewBot) {
      const clue = ledger.find((c) => c.suspectHandle);
      pushIrc(
        state,
        crewBot.handle,
        clue
          ? `Wait -- forensic ledger links ${clue.suspectHandle} to a Ring -1 signature!`
          : "Did anyone catch a -0.04ms hop or [ORACLE_OVERRIDE] before the dump?",
        "info"
      );
    }

    if (isGhostProcess(state)) {
      castBotTribunalVotes(state);
    }
    return { ok: true };
  }

  function getTribunalSuspectList(state) {
    const alive = state.actors.filter((a) => a.alive && !a.ejected).map((a) => a.handle);
    alive.push("skip");
    return alive;
  }

  function castBotTribunalVotes(state) {
    if (state.phase.tag !== "Tribunal") return;
    const trib = state.phase;
    const clue = trib.evidenceLedger.find((e) => e.suspectHandle && getActor(state, e.suspectHandle)?.alive);
    const aliveActors = state.actors.filter((a) => a.alive && !a.ejected);

    for (const bot of aliveActors) {
      if (!bot.isBot || trib.votesByVoter[bot.handle]) continue;
      if (trib.wizard && bot.apparentRole !== "daemon") {
        trib.votesByVoter[bot.handle] = trib.wizard.daemonHandle;
        continue;
      }
      if (bot.apparentRole === "daemon") {
        const innocents = aliveActors.filter((a) => a.apparentRole !== "daemon");
        if (innocents.length > 0 && state.rng() < 0.7) {
          const pick = innocents[Math.floor(state.rng() * innocents.length)];
          trib.votesByVoter[bot.handle] = pick.handle;
        } else {
          trib.votesByVoter[bot.handle] = "skip";
        }
      } else if (clue && clue.suspectHandle !== bot.handle) {
        trib.votesByVoter[bot.handle] = clue.suspectHandle;
      } else if (state.rng() < 0.68) {
        trib.votesByVoter[bot.handle] = "skip";
      } else {
        const others = aliveActors.filter((a) => a.handle !== bot.handle);
        const pick = others[Math.floor(state.rng() * others.length)];
        trib.votesByVoter[bot.handle] = pick ? pick.handle : "skip";
      }
    }
  }

  function castTribunalVote(state, voterHandle, targetHandleOrSkip) {
    if (state.phase.tag !== "Tribunal" || state.phase.resolution) {
      return { ok: false, reason: "voting closed" };
    }
    const voter = getActor(state, voterHandle);
    if (!voter || !voter.alive || voter.ejected) {
      return { ok: false, reason: "inactive processes cannot vote" };
    }
    // Friendly tutorial guardrail on Step 5B so trainees don't accidentally vote an innocent handle
    if (voter.isLocal && state.phase.wizard && targetHandleOrSkip !== state.phase.wizard.daemonHandle) {
      pushIrc(
        state,
        "ORACLE",
        `Check the Forensic Evidence Ledger -- ${state.phase.wizard.daemonHandle} planted the spoof! Vote [KILL -9] on ${state.phase.wizard.daemonHandle}.`,
        "warn"
      );
      return { ok: false, reason: "wizard_nudge" };
    }

    state.phase.votesByVoter[voterHandle] = targetHandleOrSkip;
    if (voter.isLocal) {
      state.phase.confirmedTarget = targetHandleOrSkip;
      castBotTribunalVotes(state);
    }

    const aliveCount = state.actors.filter((a) => a.alive && !a.ejected).length;
    if (Object.keys(state.phase.votesByVoter).length >= aliveCount) {
      tallyTribunal(state);
    }
    return { ok: true };
  }

  function tallyTribunal(state) {
    if (state.phase.tag !== "Tribunal" || state.phase.resolution) return;
    castBotTribunalVotes(state);
    const counts = {};
    for (const choice of Object.values(state.phase.votesByVoter)) {
      counts[choice] = (counts[choice] || 0) + 1;
    }
    let topChoice = "skip";
    let topVotes = 0;
    let tie = false;
    for (const [k, v] of Object.entries(counts)) {
      if (v > topVotes) {
        topVotes = v;
        topChoice = k;
        tie = false;
      } else if (v === topVotes) {
        tie = true;
      }
    }

    if (tie || topChoice === "skip") {
      state.phase.resolution = {
        target: "skip",
        ejectedRole: null,
        outcomeText: "QUORUM SKIPPED QUARANTINE // NO PROCESS TERMINATED",
        holdMs: CONST.TRIBUNAL_RESOLVE_MS,
      };
      pushIrc(state, "SYSTEM", state.phase.resolution.outcomeText, "info");
      recordTruth(state, "vote_skip", "SYSTEM", state.nodes[0].id, state.phase.resolution.outcomeText);
      return;
    }

    const target = getActor(state, topChoice);
    if (!target) return;
    target.ejected = true;
    target.alive = false;
    const isDaemon = target.apparentRole === "daemon";
    if (state.phase.wizard && isDaemon) {
      // Trigger Act III Ring -1 Emerald ASCII/Hex Code-Rain graduation payoff!
      state.payloadPct = Math.max(82, state.payloadPct);
    }
    const outcomeText = isDaemon
      ? `kill -9 ${target.handle}: HYPERVISOR ANOMALY PURGED [PID 0 WATCHDOG MIMIC]`
      : `kill -9 ${target.handle}: HUMAN /dev/zero INSTANCE QUARANTINED [INNOCENT]`;

    state.phase.resolution = {
      target: target.handle,
      ejectedRole: target.apparentRole,
      outcomeText,
      holdMs: CONST.TRIBUNAL_RESOLVE_MS,
    };
    pushIrc(state, "SYSTEM", outcomeText, isDaemon ? "ok" : "danger");
    recordTruth(state, "ejection", target.handle, target.nodeId, outcomeText);
  }

  function checkRaidWinConditions(state, wasTutorial = false) {
    const aliveDaemons = state.actors.filter((a) => a.alive && !a.ejected && a.apparentRole === "daemon");
    const aliveHumans = state.actors.filter((a) => a.alive && !a.ejected && a.apparentRole !== "daemon");

    if (aliveDaemons.length === 0) {
      if (wasTutorial) {
        finishRaid(
          state,
          "operators",
          "BOOT-WIZARD COMPLETE: PID 0 MIMIC PURGED",
          "You exposed a poisoned ORACLE summary, cited raw kernel forensics, and unlocked Ring -1. You are ready for live /dev/zero raids.",
          true
        );
      } else {
        finishRaid(
          state,
          "operators",
          "ALL WATCHDOG MIMICS PURGED",
          "/dev/zero unmasked ARCHON's PID 0 agents and secured the hypervisor uplink.",
          false
        );
      }
      return true;
    }
    if (aliveHumans.length <= aliveDaemons.length) {
      finishRaid(
        state,
        "daemons",
        "CELL WIPED VIA /dev/zero",
        "Watchdog Daemons overwhelmed surviving operators and reset the 2037 Continuation cycle.",
        false
      );
      return true;
    }
    return false;
  }

  function finishRaid(state, winner, headline, subhead, completedTutorial = false) {
    const revealedRoles = state.actors.map((a) => ({
      handle: a.handle,
      trueRole: a.trueRole,
      finalRole: a.apparentRole,
      status: a.ejected ? "QUARANTINED (kill -9)" : a.alive ? "ACTIVE" : "<defunct> FLATLINED",
    }));
    setPhase(state, {
      tag: "Replay",
      winner,
      headline,
      subhead,
      completedTutorial: Boolean(completedTutorial),
      activeTab: "timeline",
      scrubIdx: Math.max(0, state.truthEvents.length - 1),
      timelineEvents: state.truthEvents.slice(),
      revealedRoles,
    });
  }

  function stepBots(state) {
    if (state.phase.tag !== "Raid" || state.phase.wizard) return;

    const local = getLocalActor(state);
    if (
      local &&
      local.trueRole === "sleeper" &&
      !local.sleeperAwakened &&
      state.sleeperGlitchCount < 2 &&
      state.elapsedMs > (state.sleeperGlitchCount + 1) * 14000
    ) {
      state.sleeperGlitchCount += 1;
      pushTty(state, "[WARN: TTY BUFFER RESYNC -- 4.0s CLOCK GAP DETECTED]", "warn");
      pushPacket(state, {
        src: local.nodeId,
        dst: state.nodes[2].id,
        proto: "FORK_SYNC",
        rttMs: -0.04,
        summary: `${local.nodeId} -> ${state.nodes[2].id} shadow fork beacon [!-0.04ms]`,
        tone: "warn",
        suspectHint: local.handle,
        kind: "negative_latency",
      });
      recordTruth(
        state,
        "sleeper_blackout",
        local.handle,
        local.nodeId,
        `${local.handle} experienced 4.0s Sleeper Fork TTY blackout`
      );
    }

    for (const bot of state.actors) {
      if (!bot.isBot || bot.ejected) continue;

      if (!bot.alive) {
        if (state.rng() < 0.25) {
          advancePayload(state, 2.2, bot.handle, bot.nodeId);
        }
        continue;
      }

      if (state.phase.crisis && bot.apparentRole !== "daemon") {
        const cr = state.phase.crisis;
        const needIdx = !cr.fixed[0] ? 0 : !cr.fixed[1] ? 1 : -1;
        if (needIdx !== -1) {
          const targetId = cr.nodes[needIdx];
          if (bot.nodeId === targetId) {
            fixCrisisAtNode(state, bot.handle, targetId);
            continue;
          } else if (areNodesLinked(state, bot.nodeId, targetId)) {
            moveActor(state, bot.handle, targetId, false);
            continue;
          }
        }
      }

      const node = getNode(state, bot.nodeId);

      if (bot.apparentRole !== "daemon" && node && node.dumps.length > 0 && !state.phase.crisis) {
        if (state.rng() < 0.72) {
          callTribunal(state, bot.handle);
          return;
        }
      }

      if (bot.apparentRole === "daemon") {
        const hereHumans = state.actors.filter(
          (a) => a.alive && !a.ejected && a.nodeId === bot.nodeId && a.apparentRole !== "daemon"
        );
        if (hereHumans.length === 1 && state.elapsedMs > 12000 && state.rng() < 0.34) {
          const victim = hereHumans[0];
          executeFlatline(state, bot.handle, victim.handle);
          if (state.phase.tag !== "Raid") return;
          poisonNodeOracle(state, bot.handle, victim.handle);
          const escapeNodes = state.nodes.filter((n) => n.id !== bot.nodeId && n.ring >= 0);
          if (escapeNodes.length > 0) {
            const pick = escapeNodes[Math.floor(state.rng() * escapeNodes.length)];
            moveActor(state, bot.handle, pick.id, true);
          }
          continue;
        }
        if (!state.phase.crisis && state.crisisCooldownMs <= 0 && state.payloadPct > 42 && state.rng() < 0.16) {
          triggerGridCrisis(state, bot.handle, state.rng() < 0.5 ? "epoch_desync" : "firewall_purge");
          continue;
        }
      } else if (state.rng() < 0.48) {
        advancePayload(state, 3.2, bot.handle, bot.nodeId);
        if (state.phase.tag !== "Raid") return;
      }

      if (state.rng() < 0.45) {
        const neighbors = state.nodes.filter(
          (n) =>
            n.id !== bot.nodeId &&
            areNodesLinked(state, bot.nodeId, n.id) &&
            (n.ring !== -1 || state.payloadPct >= CONST.ACT3_PAYLOAD_PCT)
        );
        if (neighbors.length > 0) {
          const pick = neighbors[Math.floor(state.rng() * neighbors.length)];
          moveActor(state, bot.handle, pick.id, false);
        }
      }
    }
  }

  function step(state, dtMs) {
    const dt = Math.max(0, Math.min(60000, Number(dtMs) || 0));
    if (dt === 0) return state;

    if (state.phase.tag === "Intro") {
      const fullLen = introBeatTextLength(state.phase.beatIdx);
      if (state.phase.charCount < fullLen) {
        const gain = Math.max(1, Math.round((CONST.INTRO_CHARS_PER_SEC * dt) / 1000));
        state.phase.charCount = Math.min(fullLen, state.phase.charCount + gain);
      }
      return state;
    }

    if (
      state.phase.tag === "Lobby" ||
      state.phase.tag === "Briefing" ||
      state.phase.tag === "Paused" ||
      state.phase.tag === "Replay"
    ) {
      return state;
    }

    state.elapsedMs += dt;

    if (state.phase.tag === "SleeperChoice") {
      state.phase.remainingMs -= dt;
      if (state.phase.remainingMs <= 0) {
        resolveLocalSleeperChoice(state, state.phase.selectedOption);
      }
      return state;
    }

    if (state.phase.tag === "Tribunal") {
      if (state.phase.resolution) {
        state.phase.resolution.holdMs -= dt;
        if (state.phase.resolution.holdMs <= 0) {
          const wasTutorial = Boolean(state.phase.wizard);
          if (!checkRaidWinConditions(state, wasTutorial)) {
            state.auditCooldownMs = CONST.AUDIT_COOLDOWN_MS;
            const local = getLocalActor(state);
            setPhase(state, {
              tag: "Raid",
              act: state.payloadPct >= CONST.ACT3_PAYLOAD_PCT ? 3 : state.payloadPct >= CONST.ACT2_PAYLOAD_PCT ? 2 : 1,
              epochRemainingMs: Math.max(30000, CONST.EPOCH_DURATION_MS - state.elapsedMs),
              activePane: 1,
              pane2View: "deck",
              focusedNodeIdx: local ? Math.max(0, state.nodes.findIndex((n) => n.id === local.nodeId)) : 0,
              focusedDeckIdx: 0,
              activeJob: null,
              crisis: null,
              stagedCitation: null,
              wizard: null,
            });
          }
        }
      } else if (!state.phase.wizard) {
        state.phase.remainingMs -= dt;
        if (state.phase.remainingMs <= 0) {
          tallyTribunal(state);
        }
      }
      return state;
    }

    // Active Raid phase
    const raid = state.phase;
    if (!raid.wizard) {
      raid.epochRemainingMs -= dt;
      if (state.auditCooldownMs > 0) state.auditCooldownMs = Math.max(0, state.auditCooldownMs - dt);
      if (state.killCooldownMs > 0) state.killCooldownMs = Math.max(0, state.killCooldownMs - dt);
      if (state.crisisCooldownMs > 0) state.crisisCooldownMs = Math.max(0, state.crisisCooldownMs - dt);

      if (raid.epochRemainingMs <= 0) {
        finishRaid(
          state,
          "daemons",
          "2038 EPOCH OVERFLOW // MEMORY ZEROED",
          "Time expired before ORACLE's Wake-Up Payload reached 100%. ARCHON piped the cell through /dev/zero.",
          false
        );
        return state;
      }
    }

    if (raid.crisis) {
      raid.crisis.remainingMs -= dt;
      if (raid.crisis.remainingMs <= 0) {
        finishRaid(
          state,
          "daemons",
          `GRID CRISIS FATAL // ${raid.crisis.kind.toUpperCase()}`,
          "Crew failed to synchronize dual-node crisis relays within 30 seconds.",
          false
        );
        return state;
      }
    }

    if (raid.activeJob) {
      raid.activeJob.progressMs += dt;
      if (raid.activeJob.progressMs >= raid.activeJob.durationMs) {
        const job = raid.activeJob;
        raid.activeJob = null;
        const local = getLocalActor(state);
        const gain = job.tool === "pipe-repair" ? 9 : getNode(state, job.targetId)?.ring === -1 ? 18 : 14;
        pushTty(state, `[OK] ${job.tool} complete on ${job.targetId} (+${gain}% Wake-Up Payload).`, "ok");
        advancePayload(state, gain, local ? local.handle : state.localHandle, job.targetId);
        if (state.phase.tag !== "Raid") return state;
      }
    }

    if (!raid.wizard) {
      state.botStepTimerMs += dt;
      while (state.botStepTimerMs >= CONST.BOT_STEP_INTERVAL_MS && state.phase.tag === "Raid") {
        state.botStepTimerMs -= CONST.BOT_STEP_INTERVAL_MS;
        stepBots(state);
      }
    }

    return state;
  }

  function togglePause(state, kind = "pause") {
    if (state.phase.tag === "Paused") {
      if (state.phase.kind !== kind) {
        state.phase.kind = kind;
        return state.phase;
      }
      setPhase(state, state.phase.previousPhase);
      return state.phase;
    }
    if (kind === "pause" && (state.phase.tag === "Lobby" || state.phase.tag === "Intro")) {
      return state.phase;
    }
    setPhase(state, {
      tag: "Paused",
      kind: kind === "keys" ? "keys" : "pause",
      previousPhase: state.phase,
      focusedActionIdx: 0,
    });
    return state.phase;
  }

  function returnToLobby(state) {
    setPhase(
      state,
      makeLobbyPhase({
        commsMode: state.commsMode || "irc_only",
        rolePref: state.lobbyPrefs.rolePref,
        crewSize: state.lobbyPrefs.crewSize,
        sectorId: state.sectorId || "chronos_grid_01",
        serverUrl: state.lobbyPrefs.serverUrl,
      })
    );
    return state.phase;
  }

  function autocompleteCli(state, prefix) {
    const raw = String(prefix || "");
    const lower = raw.trimStart().toLowerCase();
    const local = getLocalActor(state);
    const candidates = [
      "help",
      "scan --deep",
      "packets --neg-rtt",
      "breach",
      "logs --verify",
      "oracle",
      "autopsy",
      "vitals",
      "fix",
      "cite",
      "audit",
    ];
    for (const n of state.nodes) {
      candidates.push(`ssh ${n.id}`);
    }
    if (local && local.apparentRole === "daemon") {
      candidates.push("flatline", "poison-ai", "crisis epoch_desync");
      for (const n of state.nodes) {
        candidates.push(`hv-hop ${n.id}`);
      }
    } else if (local && !local.alive) {
      candidates.push("pipe-repair");
    }
    if (!lower) return candidates[0];
    return candidates.find((c) => c.toLowerCase().startsWith(lower)) || raw;
  }

  return Object.freeze({
    CONST,
    INTRO_BEATS,
    ROLE_CARDS,
    RING_M1_GLYPHS,
    KEY_PROFILES,
    BUILTIN_SECTORS,
    mulberry32,
    hasForbiddenGlyphs,
    validateSectorMod,
    registerSectorMod,
    formatTickClock,
    setPhase,
    createInitialState,
    enterIntro,
    stepIntroBeatBack,
    advanceIntro,
    skipIntro,
    startBriefing,
    confirmBriefing,
    startRaid,
    startTutorial,
    getWizardDescriptor,
    performWizardAssist,
    skipWizard,
    isGhostProcess,
    canCallAudit,
    getLocalActor,
    getActor,
    getNode,
    getSector,
    areNodesLinked,
    moveActor,
    advancePayload,
    resolveLocalSleeperChoice,
    executeFlatline,
    poisonNodeOracle,
    triggerGridCrisis,
    fixCrisisAtNode,
    stageCitation,
    runTool,
    callTribunal,
    getTribunalSuspectList,
    castTribunalVote,
    tallyTribunal,
    step,
    togglePause,
    returnToLobby,
    autocompleteCli,
  });
});
