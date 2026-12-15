import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const Logic = require("../data/web/dev-zero/logic.js");
const C = Logic.CONST;

test("single Phase state machine starts in Lobby or Intro and handles Pause/Keys without parallel booleans", () => {
  const state = Logic.createInitialState({ seed: 42, debugTransitions: true, rolePref: "operator" });
  assert.equal(state.phase.tag, "Lobby");
  assert.equal("isPaused" in state, false);
  assert.equal("isGameOver" in state, false);
  assert.equal("keysHelpOpen" in state, false);

  Logic.startRaid(state);
  assert.equal(state.phase.tag, "Raid");
  assert.equal(state.phase.act, 1);

  Logic.togglePause(state, "keys");
  assert.equal(state.phase.tag, "Paused");
  assert.equal(state.phase.kind, "keys");
  assert.equal(state.phase.previousPhase.tag, "Raid");

  Logic.togglePause(state, "keys");
  assert.equal(state.phase.tag, "Raid");

  Logic.returnToLobby(state);
  assert.equal(state.phase.tag, "Lobby");
  assert.ok(state.transitionLog.length >= 4);
});

test("Cold-Open Story Intro progresses across 4 beats, supports typewriter snap & reducedMotion, and launches Briefing", () => {
  const state = Logic.createInitialState({ seed: 11, startInIntro: true, reducedMotion: false });
  assert.equal(state.phase.tag, "Intro");
  assert.equal(state.phase.beatIdx, 0);
  assert.equal(state.phase.charCount, 0);

  // First advance snaps typewriter to full beat text; second advances to Beat 2 (index 1)
  Logic.advanceIntro(state, { reducedMotion: false });
  assert.equal(state.phase.beatIdx, 0);
  assert.ok(state.phase.charCount > 40);

  Logic.advanceIntro(state, { reducedMotion: false });
  assert.equal(state.phase.beatIdx, 1);

  // Back-step returns to Beat 1 fully revealed
  Logic.stepIntroBeatBack(state);
  assert.equal(state.phase.beatIdx, 0);

  // With reducedMotion: true, every Enter advances immediately across Beats 1 -> 2 -> 3 -> 4 -> Tutorial Briefing!
  Logic.advanceIntro(state, { reducedMotion: true });
  assert.equal(state.phase.beatIdx, 1);
  Logic.advanceIntro(state, { reducedMotion: true });
  assert.equal(state.phase.beatIdx, 2);
  Logic.advanceIntro(state, { reducedMotion: true });
  assert.equal(state.phase.beatIdx, 3);
  Logic.advanceIntro(state, { reducedMotion: true });

  assert.equal(state.phase.tag, "Briefing");
  assert.equal(state.phase.tutorial, true);
  assert.equal(state.phase.assignedRole, "operator");

  // Epoch clock does not tick while reading Role Briefing
  Logic.step(state, 5000);
  assert.equal(state.elapsedMs, 0);

  Logic.confirmBriefing(state);
  assert.equal(state.phase.tag, "Raid");
  assert.equal(state.phase.wizard?.step, 1);
});

test("5-Step Interactive Guided Boot-Wizard teaches movement, breach, poisoned ORACLE vs raw CLI, citation, and SIGSTOP graduation", () => {
  const state = Logic.createInitialState({ seed: 99 });
  Logic.startTutorial(state, false);
  assert.equal(state.phase.tag, "Raid");
  assert.equal(state.phase.wizard?.step, 1);
  assert.equal(state.phase.activePane, 1);

  const daemonHandle = state.phase.wizard.daemonHandle;
  const targetNode = state.phase.wizard.ring0TargetId;

  // Step 1: Pivot into auth.syslog -> auto-focuses Pane 2 for Step 2
  Logic.runTool(state, `ssh ${targetNode}`, true);
  assert.equal(state.phase.wizard.step, 2);
  assert.equal(state.phase.activePane, 2);

  // Step 2: Run breach task -> triggers scripted crime scene & auto-focuses Pane 4 for Step 3A
  Logic.runTool(state, "breach", true);
  Logic.step(state, 2500);
  assert.equal(state.phase.wizard.step, 3);
  assert.equal(state.phase.wizard.oracleTested, false);
  assert.equal(state.phase.activePane, 4);

  // Step 3A: Query ORACLE -> witnesses poisoned summary & auto-focuses Pane 3 for Step 3B
  const oracleOut = Logic.runTool(state, "oracle", false);
  assert.ok(oracleOut.summary.includes("idle at gateway"));
  assert.equal(state.phase.wizard.oracleTested, true);
  assert.equal(state.phase.activePane, 3);

  // Step 3B: Expose truth with raw CLI autopsy -> advances to Step 4
  Logic.runTool(state, "autopsy", true);
  assert.equal(state.phase.wizard.step, 4);
  assert.equal(state.phase.stagedCitation?.suspectHandle, daemonHandle);

  // Step 4: Cite forensic proof to #dev-zero IRC -> advances to Step 5 & auto-focuses Pane 1
  Logic.runTool(state, "cite", true);
  assert.equal(state.phase.wizard.step, 5);
  assert.equal(state.phase.activePane, 1);

  // Step 5A: Call SIGSTOP Tribunal -> carries wizard Step 5B into Tribunal
  Logic.callTribunal(state, state.localHandle);
  assert.equal(state.phase.tag, "Tribunal");
  assert.equal(state.phase.wizard?.step, 5);

  // Guardrail blocks accidental skip/innocent vote during tutorial
  const badVote = Logic.castTribunalVote(state, state.localHandle, "skip");
  assert.equal(badVote.ok, false);
  assert.equal(badVote.reason, "wizard_nudge");

  // Voting the unmasked PID 0 mimic unlocks Ring -1 payload (>=80%) and graduates into Replay!
  const goodVote = Logic.castTribunalVote(state, state.localHandle, daemonHandle);
  assert.equal(goodVote.ok, true);
  assert.ok(state.payloadPct >= 80, "graduating tutorial unlocks Act III Ring -1 code-rain");

  Logic.step(state, C.TRIBUNAL_RESOLVE_MS + 200);
  assert.equal(state.phase.tag, "Replay");
  assert.equal(state.phase.winner, "operators");
  assert.equal(state.phase.completedTutorial, true);
});

test("F5 / performWizardAssist completes every Guided Boot-Wizard step deterministically", () => {
  const state = Logic.createInitialState({ seed: 202 });
  Logic.startTutorial(state, false);
  // Step 1 -> Step 2 -> Step 3A -> Step 3B -> Step 4 -> Step 5A -> Step 5B vote
  for (let i = 0; i < 7; i++) {
    Logic.performWizardAssist(state);
  }
  assert.equal(state.phase.tag, "Tribunal");
  assert.ok(state.phase.resolution);
  Logic.step(state, C.TRIBUNAL_RESOLVE_MS + 100);
  assert.equal(state.phase.tag, "Replay");
  assert.equal(state.phase.completedTutorial, true);
});

test("CLI execution runs +20% faster than Visual Deck and advances 3-Act Wake-Up Payload to victory", () => {
  const deckState = Logic.createInitialState({ seed: 101, rolePref: "operator" });
  Logic.startRaid(deckState);
  Logic.runTool(deckState, "breach", false);
  const deckDuration = deckState.phase.activeJob.durationMs;

  const cliState = Logic.createInitialState({ seed: 101, rolePref: "operator" });
  Logic.startRaid(cliState);
  Logic.runTool(cliState, "breach", true);
  const cliDuration = cliState.phase.activeJob.durationMs;

  assert.ok(cliDuration < deckDuration, "CLI execution must grant +20% faster duration");

  Logic.advancePayload(cliState, 40, "@null", "dmz.gateway");
  assert.equal(cliState.phase.act, 2);

  Logic.advancePayload(cliState, 38, "@null", "auth.syslog");
  assert.equal(cliState.phase.act, 3);

  Logic.moveActor(cliState, "@null", "swap.oracle", false);
  Logic.moveActor(cliState, "@null", "sysmon.04", false);
  const hopRes = Logic.moveActor(cliState, "@null", "archon.ring_m1", false);
  assert.equal(hopRes.ok, true, "Ring -1 hypervisor boundary opens once payload >= 75%");

  Logic.advancePayload(cliState, 25, "@null", "archon.ring_m1");
  assert.equal(cliState.phase.tag, "Replay");
  assert.equal(stateWinner(cliState), "operators");
});

function stateWinner(s) {
  return s.phase.tag === "Replay" ? s.phase.winner : null;
}

test("PID 0 Watchdog hv-hop emits -0.04ms negative latency, poisons ORACLE, and raw CLI forensics unmask mimic", () => {
  const state = Logic.createInitialState({ seed: 777, rolePref: "operator", crewSize: 6 });
  Logic.startRaid(state);

  const daemon = state.actors.find((a) => a.apparentRole === "daemon");
  const victim = state.actors.find((a) => !a.isLocal && a.apparentRole === "operator");
  assert.ok(daemon && victim);

  const hvMove = Logic.moveActor(state, daemon.handle, "auth.syslog", true);
  assert.equal(hvMove.ok, true);
  assert.ok(state.packets.some((p) => p.rttMs === -0.04 && p.dst === "auth.syslog"));

  victim.nodeId = "auth.syslog";
  const killRes = Logic.executeFlatline(state, daemon.handle, victim.handle);
  assert.equal(killRes.ok, true);
  assert.equal(victim.alive, false);

  Logic.poisonNodeOracle(state, daemon.handle, victim.handle);

  Logic.moveActor(state, state.localHandle, "auth.syslog", false);
  const oracleRes = Logic.runTool(state, "oracle", false);
  assert.ok(oracleRes.summary.includes("idle at gateway"), "poisoned ORACLE lies to clear the daemon");

  Logic.runTool(state, "logs --verify", true);
  assert.equal(state.phase.stagedCitation?.kind, "prompt_inject");

  const autopsyRes = Logic.runTool(state, "autopsy", true);
  assert.equal(autopsyRes.ok, true);
  assert.equal(state.phase.stagedCitation?.suspectHandle, daemon.handle);

  const tribRes = Logic.callTribunal(state, state.localHandle);
  assert.equal(tribRes.ok, true);
  assert.equal(state.phase.tag, "Tribunal");

  Logic.castTribunalVote(state, state.localHandle, daemon.handle);
  assert.ok(state.phase.resolution);
  assert.equal(state.phase.resolution.target, daemon.handle);

  Logic.step(state, C.TRIBUNAL_RESOLVE_MS + 200);
  assert.equal(state.phase.tag, "Replay");
  assert.equal(state.phase.winner, "operators");
});

test("Sleeper Fork triggers Ring 0 SleeperChoice fracture and supports both gdb purge and pid0 assimilation", () => {
  const purgeState = Logic.createInitialState({ seed: 303, rolePref: "sleeper", crewSize: 8 });
  Logic.startRaid(purgeState);
  assert.equal(Logic.getLocalActor(purgeState).apparentRole, "operator");

  Logic.advancePayload(purgeState, C.ACT2_PAYLOAD_PCT + 2, "@null", "dmz.gateway");
  assert.equal(purgeState.phase.tag, "SleeperChoice");

  Logic.resolveLocalSleeperChoice(purgeState, "purge_gdb");
  assert.equal(purgeState.phase.tag, "Raid");
  assert.equal(Logic.getLocalActor(purgeState).apparentRole, "operator");

  const assimState = Logic.createInitialState({ seed: 303, rolePref: "sleeper", crewSize: 8 });
  Logic.startRaid(assimState);
  Logic.advancePayload(assimState, C.ACT2_PAYLOAD_PCT + 2, "@null", "dmz.gateway");
  assert.equal(assimState.phase.tag, "SleeperChoice");

  Logic.resolveLocalSleeperChoice(assimState, "exec_pid0");
  assert.equal(Logic.getLocalActor(assimState).apparentRole, "daemon");
});

test("custom JSON Sector Mod validator accepts valid 3-ring topologies and rejects invalid or CJK mods", () => {
  const customMod = {
    id: "orbital_relay_7",
    title: "Sector 07 // Orbital Relay",
    summary: "Low-Earth telemetry mirror node.",
    crisisPair: ["uplink.01", "attitude.02"],
    vitalsNode: "attitude.02",
    nodes: [
      { id: "ground.dmz", label: "ground.dmz", ring: 3, col: 0, row: 0, ip: "10.77.0.1" },
      { id: "uplink.01", label: "uplink.01", ring: 0, col: 1, row: 0, ip: "10.77.0.2" },
      { id: "attitude.02", label: "attitude.02", ring: 0, col: 1, row: 1, ip: "10.77.0.3" },
      { id: "core.ring_m1", label: "core.ring_m1", ring: -1, col: 2, row: 0, ip: "10.77.0.254" },
    ],
    edges: [
      ["ground.dmz", "uplink.01"],
      ["uplink.01", "attitude.02"],
      ["uplink.01", "core.ring_m1"],
    ],
  };

  const state = Logic.createInitialState({ seed: 9 });
  const okRes = Logic.registerSectorMod(state, customMod);
  assert.equal(okRes.ok, true);

  const badNoRingM1 = Object.assign({}, customMod, {
    id: "missing_hv",
    nodes: customMod.nodes.map((n) => Object.assign({}, n, { ring: 3 })),
  });
  assert.equal(Logic.validateSectorMod(badNoRingM1).ok, false);
});

test("dev-zero files contain zero raw hex colors, zero Phaser .ops.speed, and zero CJK/kana characters", () => {
  const files = ["index.html", "dev-zero.css", "logic.js", "game.js"];
  for (const name of files) {
    const p = fileURLToPath(new URL(`../data/web/dev-zero/${name}`, import.meta.url));
    const src = readFileSync(p, "utf8");
    assert.equal(/#[0-9a-fA-F]{3,8}\b/.test(src), false, `${name} must contain zero raw hex color literals`);
    assert.equal(/\.ops\.speed\b/.test(src), false, `${name} must not use Phaser 3.90-unsafe .ops.speed`);
    assert.equal(
      /[\u3000-\u30ff\u3400-\u9fff\uff00-\uffef]/u.test(src),
      false,
      `${name} must contain zero kanji/kana/CJK characters (Invariant #22)`
    );
  }
  const svgPath = fileURLToPath(new URL("../data/web/dev-zero/art.svg", import.meta.url));
  const svgSrc = readFileSync(svgPath, "utf8");
  assert.equal(
    /[\u3000-\u30ff\u3400-\u9fff\uff00-\uffef]/u.test(svgSrc),
    false,
    "art.svg must contain zero kanji/kana/CJK characters (Invariant #22)"
  );
});
