// Aotaka offline subset of s2-bot-lab 21cf3aa. See ../../README.md.
/**
 * `.ttrm` input log to ReplayIR, replayed through the pinned Triangle Engine.
 *
 * Ported from `fumen-mobile-fork` (`src/lib/ttrm/simulator.ts`, MIT) onto this
 * repository's own `@haelp/teto` 4.2.7 dependency.  The produced
 * `PlayerRoundIR` is the same shape `src-js/replay-lock-conformance.mjs`
 * consumes. GUI import checks three recorded aggregates; comparison against the
 * canonical Simulator is a separate, stronger validation of this object.
 *
 * Raw `.ttrm` event frames are input scheduling frames: a placement's real lock
 * frame only exists once the engine has replayed the log, which is why locks
 * are captured from engine events rather than inferred from hard-drop keys.
 */

import { buildEngineConfig } from "./engine-config.mjs";
import { Engine } from "@haelp/teto/engine";

import { convertEngineBoard } from "./board-converter.mjs";
import { PIECE, isMinoPiece, minoToPiece } from "./pieces.mjs";
import { TtrmError, validateTtrmPlayerRound, MAX_TTRM_EVENTS_PER_PLAYER, MAX_TTRM_FRAMES_PER_PLAYER } from "./ttrm-parser.mjs";
import { resolveTtrmOptions } from "./ttrm-options.mjs";

// Engine state flags ROTATION_LEFT | ROTATION_RIGHT: set by every successful
// rotation, cleared by a successful shift or a row change.
const STATE_ROTATED = 1 | 2;

/**
 * TETR.IO clears a spin on a successful shift. The pinned Engine's input and
 * DAS/ARR shift path clears its rotation flags but keeps `lastSpin`, so a
 * rotate-then-shift lock would carry the spin judged at the rotation pose.
 * Drop that stale value (recorded clear stats of real rounds agree). The
 * `stupid` spin-bonus mode keeps a spin through movement by design (the
 * Engine's own movement paths skip their reset there), so it is left alone.
 */
export function clearStaleSpin(engine) {
  if (engine.gameOptions?.spinBonuses === "stupid") return;
  if (engine.lastSpin !== null && (engine.state & STATE_ROTATED) === 0) engine.lastSpin = null;
}

export function nowMs() {
  return typeof performance !== "undefined" && typeof performance.now === "function"
    ? performance.now()
    : Date.now();
}

// Everything the engine currently holds, not the displayed count: the preview
// the viewer shows is cut on screen so no queue evidence is thrown away here.
function readQueue(engine) {
  return Array.prototype.slice.call(engine.queue).map(minoToPiece).filter(isMinoPiece);
}

// The engine spawns the next piece inside its own lock handling, so at
// `falling.lock` the current `falling` is already the piece placed next.
function readFalling(engine) {
  const symbol = engine.falling?.symbol;
  if (symbol === undefined) return null;
  const piece = minoToPiece(symbol);
  return isMinoPiece(piece) ? piece : null;
}

function readActiveFrame(engine, frame) {
  if (engine.falling === undefined) return undefined;
  const piece = minoToPiece(engine.falling.symbol);
  if (!isMinoPiece(piece)) return undefined;
  return {
    frame,
    piece,
    rotation: engine.falling.rotation,
    x: engine.falling.x,
    y: engine.falling.y,
    cells: engine.falling.absoluteBlocks.map(([x, y]) => [x, y]),
  };
}

function readQueueFrame(engine, frame) {
  return {
    frame,
    hold: engine.held !== null && engine.held !== undefined ? minoToPiece(engine.held) : null,
    current: readFalling(engine),
    next: readQueue(engine),
  };
}

function readBoardFrame(engine, frame) {
  return { frame, ...convertEngineBoard(engine.board.state) };
}

function readGarbageFrame(engine, frame) {
  return { frame, snapshot: engine.garbageQueue.snapshot() };
}

function sameNumbers(a, b) {
  return a.length === b.length && a.every((value, index) => value === b[index]);
}

function sameCells(a, b) {
  return a.length === b.length && a.every((cell, index) => cell[0] === b[index][0] && cell[1] === b[index][1]);
}

function sameActive(a, b) {
  return a.piece === b.piece && a.rotation === b.rotation && a.x === b.x && a.y === b.y &&
    sameCells(a.cells, b.cells);
}

function sameBoard(a, b) {
  return a.sourceHeight === b.sourceHeight && a.clippedRowCount === b.clippedRowCount &&
    sameNumbers(a.field, b.field) && sameNumbers(a.fullField, b.fullField);
}

function sameQueue(a, b) {
  return a.hold === b.hold && a.current === b.current && sameNumbers(a.next, b.next);
}

function sameGarbage(a, b) {
  return JSON.stringify(a.snapshot) === JSON.stringify(b.snapshot);
}

// A frame that changes several times (hold then hard drop, for instance) is
// displayed as its final state only, so the last entry of that frame is
// replaced instead of appended, keeping the series strictly ascending.
function recordChange(points, next, equal) {
  const last = points[points.length - 1];
  if (last !== undefined && last.frame === next.frame) {
    if (!equal(last, next)) points[points.length - 1] = next;
    return;
  }
  if (last === undefined || !equal(last, next)) points.push(next);
}

// Depending on the replay version the garbage payload is either the confirm
// envelope itself or one level below it. Only that payload frame is the sender
// clock; the event frame and the IGE envelope frame belong to the receiver.
function rawConfirmSenderFrames(playerRound) {
  const frames = new Map();
  for (const event of playerRound.replay.events) {
    const ige = event.type === "ige" ? event.data : undefined;
    const envelope = ige !== undefined && ige.type === "interaction_confirm" ? ige.data : undefined;
    const payload = envelope !== undefined && typeof envelope.data === "object" ? envelope.data : undefined;
    const iid = envelope?.iid ?? payload?.iid;
    const gameid = envelope?.gameid ?? payload?.gameid;
    const senderFrame = payload?.frame ?? envelope?.frame;
    const type = payload?.type ?? envelope?.type;
    if (envelope === undefined || type !== "garbage" ||
        typeof iid !== "number" || typeof gameid !== "number" ||
        typeof senderFrame !== "number" || !Number.isFinite(senderFrame)) {
      continue;
    }
    const key = `${gameid}:${iid}`;
    const values = frames.get(key) ?? [];
    values.push(senderFrame);
    frames.set(key, values);
  }
  return frames;
}

// The round's starting position (zero placements). `Engine#falling` and
// `Engine#queue` are not optional by type, but the engine is ticked once and
// read again in case the construction left them uninitialised.
function readInitialPoint(engine) {
  const read = () => ({
    frame: 0,
    ...convertEngineBoard(engine.board.state),
    hold: engine.held !== null && engine.held !== undefined ? minoToPiece(engine.held) : null,
    current: readFalling(engine),
    next: readQueue(engine),
  });

  const initial = read();
  if (initial.current !== null && initial.next.length > 0) return initial;
  engine.tick([]);
  return read();
}

function collectOpponents(playerRound) {
  const opponents = [];
  for (const event of playerRound.replay.events) {
    const data = event.data && event.data.data;
    if (data && data.gameid !== null && data.gameid !== undefined && !opponents.includes(data.gameid)) {
      opponents.push(data.gameid);
    }
    if (data && data.targets) {
      for (const target of data.targets) {
        if (!opponents.includes(target)) opponents.push(target);
      }
    }
  }
  return opponents;
}

/**
 * Simulates one player round: ticks the engine over the input log, captures a
 * lock point per placement, then keeps ticking to `replay.frames` so that the
 * terminal state includes post-lock garbage.  The losing side's killing garbage
 * lands after its final lock and no lock point captures it.
 */
export function simulatePlayerRound(playerRound, options = {}) {
  const runtime = createInputReplaySession(playerRound, options);
  // `end` events are skipped and the engine keeps ticking to `replay.frames`.
  const events = playerRound.replay.events;
  let eventIndex = 0;
  while (eventIndex < events.length) {
    while (runtime.frame < events[eventIndex].frame) {
      runtime.tick([]);
    }
    while (eventIndex < events.length && events[eventIndex].frame < runtime.frame) eventIndex += 1;
    const toTick = [];
    while (eventIndex < events.length && events[eventIndex].frame === runtime.frame) {
      const event = events[eventIndex++];
      if (event.type === "end") continue;
      toTick.push(event);
    }
    runtime.tick(toTick);
  }
  while (runtime.frame < playerRound.replay.frames) {
    runtime.tick([]);
  }

  return runtime.finish();
}

/** Referee-owned input runtime. The replay importer is also a production caller.
 * Session snapshots and observations are not policy input.
 */
export function createInputReplaySession(playerRound, { maxTimeMs = 10_000, signal = null, now = nowMs,
  recordVisual = true } = {}) {
  validateTtrmPlayerRound(playerRound);
  if (typeof recordVisual !== "boolean") throw new TtrmError("validate", "recordVisual must be boolean");
  if (!Number.isFinite(maxTimeMs) || maxTimeMs <= 0 || maxTimeMs > 10_000) {
    throw new TtrmError("budget", "replay time budget must be positive and at most 10000ms");
  }
  if (typeof now !== "function") throw new TtrmError("budget", "input session clock must be a function");
  const constructionStart = now();
  let processingMs = 0;
  playerRound = structuredClone(playerRound);
  const checkBudget = () => {
    if (signal?.aborted) throw new TtrmError("cancel", "replay cancelled");
    if (processingMs > maxTimeMs) throw new TtrmError("budget", "replay exceeded its processing time budget");
  };
  checkBudget();
  const { options, warnings } = resolveTtrmOptions(playerRound.replay);

  if ((options.boardwidth ?? 10) !== 10 || (options.boardheight ?? 20) !== 20) {
    throw new TtrmError("validate", "replay requires a 10 by 20 board with the fixed 20-row buffer");
  }

  const config = buildEngineConfig(options, collectOpponents(playerRound));
  // Bound work *inside* a tick too: tiny positive ARR makes the pinned Engine
  // iterate floor(elapsed / ARR) shifts before a deadline can be checked.
  for (const key of ["arr", "das", "dcd", "sdf"]) {
    const value = config.handling[key];
    if (!Number.isFinite(value) || value < 0 || value > 60 ||
        (key === "arr" && value > 0 && value < 0.01)) {
      throw new TtrmError("validate", `unsupported handling ${key}`);
    }
  }
  const engine = new Engine(config);

  // The starting position is overwritten by the first tick, so it is read here.
  const initial = readInitialPoint(engine);

  const locks = [];
  let heldSinceLock = false;
  const hold = engine.hold.bind(engine);
  engine.hold = (...args) => {
    const result = hold(...args);
    if (result) heldSinceLock = true;
    return result;
  };
  const garbageEvents = [];
  const visual = recordVisual ? { active: [], boards: [], queues: [], garbage: [] } : null;
  const confirmSenderFrames = new Map();
  const countedConfirms = new Set();
  let receivedAtConfirm = 0;
  let totalLines = 0;
  let prevAttack = 0;
  let prevGarbageCleared = 0;

  // Each reader below is a pure read of Engine state, so skipping it changes
  // nothing else the session records or returns.
  const recordActive = (frame) => {
    if (visual === null) return;
    const active = readActiveFrame(engine, frame);
    if (active !== undefined) recordChange(visual.active, active, sameActive);
  };
  const recordBoard = (frame, board) => {
    if (visual === null) return;
    recordChange(visual.boards, board !== undefined ? { frame, ...board } : readBoardFrame(engine, frame), sameBoard);
  };
  const recordQueue = (frame, queue) => {
    if (visual === null) return;
    recordChange(visual.queues, queue ?? readQueueFrame(engine, frame), sameQueue);
  };
  const recordGarbage = (frame) => {
    if (visual === null) return;
    recordChange(visual.garbage, readGarbageFrame(engine, frame), sameGarbage);
  };

  recordActive(0);
  recordBoard(0);
  recordQueue(0, { frame: 0, hold: initial.hold, current: initial.current, next: initial.next });
  recordGarbage(0);

  // Pinned Engine 4.2.7 calls Board.add exactly once per lock, before
  // line clearing and garbage. Its lock.pre event occurs after those changes.
  // Observe this instance's merge boundary so even two locks in one tick have
  // distinct true pre-states. Never modify the shared Board prototype.
  let preLock = null;
  const add = engine.board.add;
  engine.board.add = function (...args) {
    // The Engine reads lastSpin after this merge; keep it in TETR.IO parity.
    clearStaleSpin(engine);
    preLock = {
      usedHold: heldSinceLock,
      fieldBefore: readBoardFrame(engine, engine.frame),
      subframe: engine.subframe,
      piece: minoToPiece(engine.falling.symbol),
      rotation: engine.falling.rotation,
      x: engine.falling.x,
      y: engine.falling.y,
      cells: engine.falling.absoluteBlocks.map(([x, y]) => [x, y]),
    };
    return add.apply(this, args);
  };

  // A piece that spawns overlapping the stack (after a lock or a HOLD, once
  // Clutch has had its chance) is a block out, as in TETR.IO: the player has
  // topped out, and no later input of that tick runs. Otherwise a later input
  // could move the piece free before the round's end-of-tick top-out check,
  // and Engine 4.2.7, which arms its IHS flag on that spawn, would then hold
  // the next piece by itself.
  let blockedOut = false;
  // The current tick's input as Engine runs it, and the index it has reached.
  let tickInput = null;
  let tickIndex = -1;
  // HOLD and the post-lock spawn take effect on this raw frame rather than at
  // the end of the tick. Several spawns inside one frame collapse to the last.
  engine.events.on("falling.new", () => {
    if (engine.toppedOut) {
      blockedOut = true;
      if (tickInput !== null) {
        // Engine runs a tick's events in order and re-reads their count.
        tickInput.length = tickIndex + 1;
        // A key event advances the subframe (where a natural lock can happen)
        // before it reads its key: the key then does nothing.
        const current = tickInput[tickIndex];
        if (current !== undefined && (current.type === "keydown" || current.type === "keyup")) current.data.key = "blockedOut";
      }
    }
    recordActive(engine.frame);
    recordQueue(engine.frame);
  });
  engine.events.on("queue.add", () => {
    recordQueue(engine.frame);
  });

  engine.events.on("falling.lock", (res) => {
    if (preLock === null) throw new TtrmError("observe", "lock arrived without a pre-merge observation");
    const after = convertEngineBoard(engine.board.state);
    totalLines += res.lines || 0;
    const attack = Math.max(0, (res.stats.garbage.attack ?? 0) - prevAttack);
    prevAttack = res.stats.garbage.attack ?? prevAttack;
    const garbageCleared = Math.max(0, (res.stats.garbage.cleared ?? 0) - prevGarbageCleared);
    prevGarbageCleared = res.stats.garbage.cleared ?? prevGarbageCleared;
    const queue = readQueueFrame(engine, engine.frame);
    locks.push({
      attack,
      garbageCleared,
      pieceIndex: locks.length,
      usedHold: preLock.usedHold,
      frame: engine.frame,
      ordinal: locks.length > 0 && locks.at(-1).frame === engine.frame ? locks.at(-1).ordinal + 1 : 0,
      subframe: preLock?.subframe ?? 0,
      fieldBefore: preLock.fieldBefore.field,
      fullFieldBefore: preLock.fieldBefore.fullField,
      fullFieldAfter: after.fullField,
      fieldAfter: after.field,
      piece: preLock ? preLock.piece : minoToPiece(res.mino),
      rotation: preLock ? preLock.rotation : 0,
      x: preLock ? preLock.x : 0,
      y: preLock ? preLock.y : 0,
      cells: preLock ? preLock.cells : undefined,
      hold: queue.hold,
      current: queue.current,
      next: queue.next,
      clear: {
        lines: res.lines || 0,
        spin: res.spin || "none",
        b2b: res.stats.b2b ?? 0,
        ren: res.stats.combo ?? 0,
        perfectClear: (res.lines || 0) > 0 && after.fullField.every((cell) => cell === PIECE.EMPTY),
      },
      garbageGauge: engine.garbageQueue.size ?? 0,
      sourceHeight: after.sourceHeight,
      clippedRowCount: after.clippedRowCount,
    });
    recordBoard(engine.frame, after);
    recordActive(engine.frame);
    recordQueue(engine.frame, queue);
    recordGarbage(engine.frame);
    preLock = null;
    heldSinceLock = false;
  });

  // The gauge identity (receive - cancel - tank == garbageQueue.size) holds for
  // the post-passthrough amount, not for `originalAmount`.
  engine.events.on("garbage.receive", (event) => {
    garbageEvents.push({ frame: engine.frame, kind: "receive", iid: event.iid, amount: event.amount ?? 0 });
    recordGarbage(engine.frame);
  });
  engine.events.on("garbage.confirm", (event) => {
    const identity = `${event.gameid}:${event.iid}`;
    if (!countedConfirms.has(identity)) {
      receivedAtConfirm += engine.garbageQueue.snapshot().queue
        .filter(packet => packet.gameid === event.gameid && packet.cid === event.iid)
        .reduce((sum, packet) => sum + packet.amount, 0);
      countedConfirms.add(identity);
    }
    const senderFrames = confirmSenderFrames.get(`${event.gameid}:${event.iid}`);
    const senderFrame = senderFrames !== undefined && senderFrames.length > 0 ? senderFrames.shift() : undefined;
    garbageEvents.push({
      frame: engine.frame,
      kind: "confirm",
      iid: event.iid,
      amount: 0,
      gameid: event.gameid,
      senderFrame: senderFrame ?? event.frame,
    });
    recordGarbage(engine.frame);
  });
  engine.events.on("garbage.tank", (event) => {
    garbageEvents.push({
      frame: engine.frame,
      kind: "tank",
      iid: event.iid,
      amount: event.amount ?? 0,
      column: event.column,
      size: event.size,
    });
    recordBoard(engine.frame);
    recordGarbage(engine.frame);
  });
  engine.events.on("garbage.cancel", (event) => {
    garbageEvents.push({
      frame: engine.frame,
      kind: "cancel",
      iid: event.iid,
      amount: event.amount ?? 0,
      size: event.size,
    });
    recordGarbage(engine.frame);
  });

  processingMs += now() - constructionStart;
  checkBudget();
  let status = "active";
  let finished = null;
  let failure = null;
  const executedEvents = [];
  return {
    get frame() { return engine.frame; },
    get status() { return status; },
    get failure() { return failure; },
    get lockCount() { return locks.length; },
    get processingMs() { return processingMs; },
    get toppedOut() { return blockedOut || engine.toppedOut; },
    tick(events) {
      if (status !== "active") throw new TtrmError("execute", "input session is not active");
      const startedAt = now();
      try {
        checkBudget();
        // Most frames carry no input. For an empty array the validator below
        // can only reject the frame count, and the copy, confirm-frame scan and
        // tick wrappers are all empty, so that frame skips straight to the tick.
        const empty = Array.isArray(events) && events.length === 0 && engine.frame <= MAX_TTRM_FRAMES_PER_PLAYER;
        if (!empty) {
          validateTtrmPlayerRound({ id: playerRound.id, replay: {
            frames: engine.frame, events, options: {}, results: { stats: {} },
          } });
          if (events.some(event => event.frame !== engine.frame)) {
            throw new TtrmError("execute", "input event does not belong to the current frame");
          }
          if (executedEvents.length + events.length > MAX_TTRM_EVENTS_PER_PLAYER) {
            throw new TtrmError("size", "input session event budget exceeded");
          }
        }
        const consumed = empty ? [] : structuredClone(events);
        if (!empty) {
          for (const [key, frames] of rawConfirmSenderFrames({ replay: { events: consumed } })) {
            const pendingFrames = confirmSenderFrames.get(key) ?? [];
            pendingFrames.push(...frames);
            confirmSenderFrames.set(key, pendingFrames);
          }
        }
        tickInput = empty ? [] : consumed.map((event, index) => ({ ...event,
          data: event.data !== null && typeof event.data === "object" ? { ...event.data } : event.data,
          get type() { tickIndex = index; return event.type; } }));
        try { engine.tick(tickInput); } finally { tickInput = null; tickIndex = -1; }
        // Published movement (planner start states, observations) shows the
        // same spin the next merge will use.
        clearStaleSpin(engine);
        executedEvents.push(...consumed);
        recordActive(engine.frame);
        processingMs += now() - startedAt;
        checkBudget();
      } catch (error) {
        status = "invalid";
        failure = error instanceof Error ? error.message : String(error);
        throw error;
      }
    },
    finish() {
      if (status === "invalid") throw new TtrmError("execute", "invalid input session cannot be finalized");
      if (finished !== null) return structuredClone(finished);
      checkBudget();
      const terminalBoard = convertEngineBoard(engine.board.state);
      const terminalQueue = readQueueFrame(engine, engine.frame);
      recordBoard(engine.frame, terminalBoard);
      recordQueue(engine.frame, terminalQueue);
      recordGarbage(engine.frame);
      const stats = playerRound.replay.results.stats;
      const actualSent = engine.stats.garbage.sent ?? 0;
      const verification = {
        scope: "pieces-lines-sent",
        piecesplaced: { expected: stats.piecesplaced, actual: locks.length },
        lines: { expected: stats.lines, actual: totalLines },
        sent: { expected: stats.garbage.sent, actual: actualSent },
        matched: stats.piecesplaced === locks.length &&
          stats.lines === totalLines &&
          stats.garbage.sent === actualSent,
      };

      finished = {
        observedStats: structuredClone(engine.stats),
        recordedStats: { piecesplaced: locks.length, lines: totalLines, garbage: {
          attack: engine.stats.garbage.attack, sent: engine.stats.garbage.sent,
          received: receivedAtConfirm, cleared: engine.stats.garbage.cleared,
        } },
        canonicalLockVerification: null,
        initial,
        locks,
        garbageEvents,
        verification,
        visual,
        id: playerRound.id,
        username: playerRound.username,
        resolvedOptions: options,
        optionWarnings: warnings,
        terminal: {
          frame: engine.frame,
          field: terminalBoard.field,
          fullField: terminalBoard.fullField,
          sourceHeight: terminalBoard.sourceHeight,
          clippedRowCount: terminalBoard.clippedRowCount,
          garbageGauge: engine.garbageQueue.size ?? 0,
          hold: terminalQueue.hold,
          current: terminalQueue.current,
          next: terminalQueue.next,
          reason: playerRound.replay.results.gameoverreason,
          alive: playerRound.alive,
        },
      };
      status = "finished";
      return structuredClone(finished);
    },
  };
}
/** A parsed round's ReplayIR header (index, frame range, result), read from the file without replaying it. */
export function replayRoundSummary(round, index) {
  const reasons = {};
  for (const player of round) reasons[player.id] = player.replay.results.gameoverreason;
  const winner = round.find((player) => player.replay.results.gameoverreason === "winner");
  return {
    index,
    startFrame: 0,
    endFrame: Math.max(...round.map((player) => player.replay.frames)),
    result: { reasons, winnerId: winner ? winner.id : null },
  };
}

function buildRound(round, index) {
  const base = replayRoundSummary(round, index);

  try {
    const players = round.map(simulatePlayerRound);
    const mismatched = players.find((player) => !player.verification.matched);
    if (mismatched !== undefined) {
      const v = mismatched.verification;
      return {
        ...base,
        players,
        status: "failed",
        failure: {
          stage: "verify",
          message: `${mismatched.username}: pieces ${v.piecesplaced.actual}/${v.piecesplaced.expected},` +
            ` lines ${v.lines.actual}/${v.lines.expected}, sent ${v.sent.actual}/${v.sent.expected}`,
        },
      };
    }
    // Import success means Engine replay and the three aggregate checks passed;
    // it does not assert canonical lock, garbage, or full terminal-state equality.
    return { ...base, players, status: "ok" };
  } catch (error) {
    return {
      ...base,
      players: [],
      status: "failed",
      failure: {
        stage: error instanceof TtrmError ? error.stage : "simulate",
        message: error instanceof Error ? error.message : String(error),
      },
    };
  }
}

/** Builds the whole ReplayIR. `startedAt` lets the caller include JSON parsing. */
export function buildReplayIR(file, startedAt = nowMs()) {
  const rounds = file.replay.rounds.map(buildRound);
  return {
    rounds,
    meta: {
      // Preserve the known self-declared display marker, not arbitrary metadata
      // or a claim that the file's origin has been authenticated.
      ...(file.meta?.origin === "s2-bot-lab-generated" ? { origin: file.meta.origin } : {}),
      users: (file.users ?? []).map((user) => ({ id: user.id, username: user.username })),
      gamemode: file.gamemode ?? "",
      ts: file.ts ?? "",
      version: file.version ?? 1,
      parseMs: Math.round(nowMs() - startedAt),
    },
  };
}
