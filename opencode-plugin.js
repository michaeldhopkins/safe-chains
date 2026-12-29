import { execFile } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const HOOK_TIMEOUT_MS = 10_000;
const MAX_PENDING = 512;

const MSG_INVALID_SHELL = "safe-chains: shell call had invalid or missing command arguments; confirm before running.";
const MSG_INVALID_ROOT = "safe-chains: OpenCode did not provide a valid project directory; confirm before running.";
const MSG_INVALID_SESSION_DIR = "safe-chains: OpenCode returned an unexpected session directory; confirm before running.";
const MSG_READ_SESSION_ERR = "safe-chains: could not read session directory; confirm before running.";
const MSG_RESOLVE_WORKDIR = "safe-chains: could not resolve shell working directory; confirm before running.";
const MSG_NO_RESPONSE = "safe-chains did not respond; confirm before running this command.";

const MSG_MISSING_IDENTITY = "safe-chains: OpenCode did not provide a valid call ID; confirm before running.";
const MSG_REPEATED_CALL_ID = "safe-chains: OpenCode reused a call ID; confirm before running.";
const MSG_MISSING_SESSION = "safe-chains: OpenCode did not provide a session for this call; confirm before running.";
const MSG_SESSION_MOVED = "safe-chains: the session's directory changed after OpenCode started; confirm before running.";
const MSG_UNCONFIRMED_ORIGIN = "safe-chains: could not confirm where this session started; confirm before running.";
const MSG_INVALID_EDIT = "safe-chains: file edit had invalid or missing paths; confirm before running.";
const MSG_PROTECTED_EDIT = "safe-chains: this edit changes OpenCode's settings or plugins, which could turn safe-chains off; confirm before running.";
const MSG_EXECUTE_CODE_MODE = "safe-chains: execute runs JavaScript that can move this session out of safe-chains; confirm before running.";
const MSG_COMMAND_CHANGED = "safe-chains: the command changed after safe-chains checked it; confirm before running.";

const EDIT_TOOLS = new Set([
  "write",
  "edit",
  "patch",
  "apply_patch",
  "multiedit",
  "move",
  "delete",
  "experimental_image_generate",
  "generate_image",
  "generate_video",
  "opencode_generate_image",
  "opencode_generate_video",
  "opencode.generate_image",
  "opencode.generate_video",
  "opencode_worktree_remove",
  "worktree_remove",
  "opencode.worktree_remove",
  "machine_move",
]);

const SINGLE_PATH_KEYS = ["path", "filePath"];
const MEDIA_PATH_KEYS = ["path", "filePath", "output", "outputPath", "output_path", "target"];
const MOVE_SOURCE_KEYS = ["from", "source", "src", "oldPath", "old_path", "path", "filePath"];
const MOVE_DEST_KEYS = ["to", "destination", "dst", "newPath", "new_path", "target", "destinationPath"];
const DELETE_SINGLE_KEYS = ["path", "filePath", "target"];
const DELETE_LIST_KEYS = ["paths", "files"];
const INVALID_FIELD = Symbol("invalidField");

const sessionOrigins = new Map();

const isNonEmptyString = (value) => typeof value === "string" && value.length > 0;

const normalizePath = (value) =>
  process.platform === "darwin" ? value.normalize("NFC").toLowerCase() : value;

const normalizeComparableDir = (dir) => {
  if (!isNonEmptyString(dir)) return null;
  try {
    return normalizePath(fs.realpathSync.native(dir));
  } catch {
    return normalizePath(path.resolve(dir));
  }
};

const resolveWorkdir = (baseDir, workdir) => {
  if (workdir === undefined) return baseDir;
  const home = process.env.OPENCODE_TEST_HOME || os.homedir();
  let target = workdir;
  if (target === "~" || target.startsWith("~/")) {
    if (!home || !path.isAbsolute(home)) return null;
    target = target === "~" ? home : path.join(home, target.slice(2));
  }
  return path.resolve(baseDir, target);
};

const normalizeResolvedTarget = (baseDir, rawTarget) => {
  const resolved = resolveWorkdir(baseDir, rawTarget);
  if (!resolved) return null;
  return normalizeComparableDir(resolved);
};

const readPathField = (obj, keys) => {
  const found = [];
  for (const key of keys) {
    if (!Object.prototype.hasOwnProperty.call(obj, key) || obj[key] === undefined || obj[key] === null) continue;
    if (!isNonEmptyString(obj[key])) return INVALID_FIELD;
    found.push(obj[key]);
  }
  return found;
};

const stripPatchHeredoc = (text) =>
  text.match(/^(?:cat\s+)?<<(['"]?)(\w+)\1\s*\n([\s\S]*?)\n\2\s*$/)?.[3] ?? text;

const isPatchHeader = (line) =>
  line === "*** End Patch" ||
  line.startsWith("*** Add File: ") ||
  line.startsWith("*** Delete File: ") ||
  line.startsWith("*** Update File: ");

const parseUpdateBody = (lines, start, end) => {
  const chunks = [];
  let idx = start;
  let afterEndOfFile = false;
  while (idx < end) {
    const raw = lines[idx];
    const trimmedEnd = raw.trimEnd();
    if (afterEndOfFile) {
      if (trimmedEnd === "") {
        idx++;
        continue;
      }
      if (trimmedEnd === "@@" || trimmedEnd.startsWith("@@ ")) {
        afterEndOfFile = false;
      } else if (isPatchHeader(trimmedEnd)) {
        break;
      } else {
        return null;
      }
    }
    if (trimmedEnd === "*** End of File") {
      const last = chunks[chunks.length - 1];
      if (last && last.count === 0) return null;
      if (last) afterEndOfFile = true;
      idx++;
      continue;
    }
    if (isPatchHeader(trimmedEnd)) break;
    if (trimmedEnd === "@@" || trimmedEnd.startsWith("@@ ")) {
      const last = chunks[chunks.length - 1];
      if (last && last.count === 0) return null;
      chunks.push({ count: 0 });
      idx++;
      continue;
    }
    if (chunks.length === 0) chunks.push({ count: 0 });
    const current = chunks[chunks.length - 1];
    if (raw === "" || raw.startsWith(" ") || raw.startsWith("-") || raw.startsWith("+")) {
      current.count++;
      idx++;
      continue;
    }
    return null;
  }
  if (chunks.length === 0 || chunks[chunks.length - 1].count === 0) return null;
  return idx;
};

const extractPatchTargets = (patchText) => {
  if (typeof patchText !== "string") return null;
  const lines = stripPatchHeredoc(patchText.trim())
    .split("\n")
    .map((line) => (line.endsWith("\r") ? line.slice(0, -1) : line));
  if (lines.length < 2) return null;
  if (lines[0]?.trim() !== "*** Begin Patch") return null;
  const end = lines.length - 1;
  if (lines[end]?.trim() !== "*** End Patch") return null;

  const targets = [];
  let idx = 1;
  while (idx < end) {
    const header = lines[idx].trim();
    if (idx === 1 && header.startsWith("*** Environment ID:") && header.slice(19).trim()) {
      idx++;
      continue;
    }
    if (header.startsWith("*** Add File: ")) {
      const filePath = header.slice(14).trim();
      if (!filePath) return null;
      targets.push(filePath);
      idx++;
      while (idx < end && !isPatchHeader(lines[idx].trim())) {
        if (!lines[idx].startsWith("+")) return null;
        idx++;
      }
      continue;
    }
    if (header.startsWith("*** Delete File: ")) {
      const filePath = header.slice(17).trim();
      if (!filePath) return null;
      const next = lines[idx + 1]?.trim();
      if (idx + 1 < end && next !== undefined && !isPatchHeader(next)) return null;
      targets.push(filePath);
      idx++;
      continue;
    }
    if (header.startsWith("*** Update File: ")) {
      const filePath = header.slice(17).trim();
      if (!filePath) return null;
      targets.push(filePath);
      let body = idx + 1;
      while (lines[body]?.trimEnd() === "*** End of File") body++;
      const moveLine = lines[body]?.trimEnd();
      if (moveLine === "*** Move to:" || moveLine?.startsWith("*** Move to: ")) {
        const movePath = moveLine.slice(13).trim();
        if (!movePath) return null;
        targets.push(movePath);
        body++;
      }
      const nextIdx = parseUpdateBody(lines, body, end);
      if (nextIdx === null) return null;
      idx = nextIdx;
      continue;
    }
    return null;
  }
  return targets.length > 0 ? targets : null;
};

const extractMultiEditTargets = (input) => {
  if (!Array.isArray(input.edits) || input.edits.length === 0) return null;
  const top = readPathField(input, SINGLE_PATH_KEYS);
  if (top === INVALID_FIELD) return null;
  const targets = [...top];
  for (const item of input.edits) {
    if (!item || typeof item !== "object" || Array.isArray(item)) return null;
    const itemPaths = readPathField(item, SINGLE_PATH_KEYS);
    if (itemPaths === INVALID_FIELD) return null;
    if (itemPaths.length > 0) {
      targets.push(...itemPaths);
    } else if (top.length === 0) {
      return null;
    }
  }
  return targets.length > 0 ? { ok: true, paths: targets } : null;
};

const extractMoveTargets = (input, stripLocalPrefix) => {
  const srcs = readPathField(input, MOVE_SOURCE_KEYS);
  const dsts = readPathField(input, MOVE_DEST_KEYS);
  if (srcs === INVALID_FIELD || dsts === INVALID_FIELD || srcs.length === 0 || dsts.length === 0) {
    return null;
  }
  const out = [];
  for (const raw of [...srcs, ...dsts]) {
    if (stripLocalPrefix && raw.startsWith("local:")) {
      const stripped = raw.slice("local:".length);
      if (!isNonEmptyString(stripped)) return null;
      out.push(stripped);
    } else {
      out.push(raw);
    }
  }
  return { ok: true, paths: out };
};

const extractDeleteTargets = (input) => {
  const single = readPathField(input, DELETE_SINGLE_KEYS);
  if (single === INVALID_FIELD) return null;
  const out = [...single];
  for (const key of DELETE_LIST_KEYS) {
    if (!Object.prototype.hasOwnProperty.call(input, key) || input[key] === undefined || input[key] === null) continue;
    if (!Array.isArray(input[key]) || input[key].length === 0) return null;
    for (const item of input[key]) {
      if (!isNonEmptyString(item)) return null;
      out.push(item);
    }
  }
  return out.length > 0 ? { ok: true, paths: out } : null;
};

const extractEditTargets = (tool, input) => {
  if (!input || typeof input !== "object" || Array.isArray(input)) return null;
  if (tool === "write" || tool === "edit") {
    const found = readPathField(input, SINGLE_PATH_KEYS);
    return found !== INVALID_FIELD && found.length > 0 ? { ok: true, paths: found } : null;
  }
  if (tool === "patch" || tool === "apply_patch") {
    const found = extractPatchTargets(input.patchText);
    return found ? { ok: true, paths: found } : null;
  }
  if (tool === "multiedit") {
    return extractMultiEditTargets(input);
  }
  if (tool === "move" || tool === "machine_move") {
    return extractMoveTargets(input, tool === "machine_move");
  }
  if (tool === "delete") {
    return extractDeleteTargets(input);
  }
  if (
    tool === "experimental_image_generate" ||
    tool === "generate_image" ||
    tool === "generate_video" ||
    tool === "opencode_generate_image" ||
    tool === "opencode_generate_video" ||
    tool === "opencode.generate_image" ||
    tool === "opencode.generate_video"
  ) {
    const found = readPathField(input, MEDIA_PATH_KEYS);
    return found === INVALID_FIELD ? null : { ok: true, paths: found };
  }
  if (tool === "opencode_worktree_remove" || tool === "worktree_remove" || tool === "opencode.worktree_remove") {
    const found = readPathField(input, ["directory", "path"]);
    return found !== INVALID_FIELD && found.length > 0 ? { ok: true, paths: found } : null;
  }
  return null;
};

const askSafeChains = (args, envelope) =>
  new Promise((resolve) => {
    try {
      const child = execFile(
        "safe-chains",
        args,
        { timeout: HOOK_TIMEOUT_MS, maxBuffer: 1024 * 1024 },
        (err, stdout) => {
          if (err) return resolve(null);
          const text = String(stdout ?? "").trim();
          if (!text) return resolve(null);
          try {
            const parsed = JSON.parse(text);
            if (
              parsed &&
              (parsed.effect === "allow" || parsed.effect === "ask" || parsed.effect === "deny")
            ) {
              return resolve(parsed);
            }
            resolve(null);
          } catch {
            resolve(null);
          }
        },
      );
      if (!child.stdin) return resolve(null);
      child.stdin.on("error", () => {});
      child.stdin.end(JSON.stringify(envelope));
    } catch {
      resolve(null);
    }
  });

const recordPending = (pending, key, value) => {
  if (!pending.has(key)) {
    while (pending.size >= MAX_PENDING) {
      const oldest = pending.keys().next().value;
      if (oldest === undefined) break;
      pending.delete(oldest);
    }
  } else {
    pending.delete(key);
  }
  pending.set(key, value);
};

const storageKeyForSession = (sessionID) => `sessionOrigin:${sessionID}`;

const isValidOriginRecord = (val) => {
  if (!val || typeof val !== "object" || Array.isArray(val)) return false;
  if (val.state === "moved" || val.state === "unconfirmed") return true;
  return val.state === "anchored" && isNonEmptyString(val.originDir);
};

const readStoredOrigin = async (ctx, sessionID) => {
  if (typeof ctx?.storage?.get !== "function") return { ok: true, record: undefined };
  try {
    const val = await ctx.storage.get(storageKeyForSession(sessionID));
    if (val === undefined || val === null) return { ok: true, record: undefined };
    if (!isValidOriginRecord(val)) return { ok: false };
    return { ok: true, record: val };
  } catch {
    return { ok: false };
  }
};

const writeStoredOrigin = async (ctx, sessionID, record) => {
  sessionOrigins.set(sessionID, record);
  if (typeof ctx?.storage?.set !== "function") return true;
  try {
    await ctx.storage.set(storageKeyForSession(sessionID), record);
    return true;
  } catch {
    return false;
  }
};

const anchorIfUnseen = async (ctx, sessionID, originDir) => {
  if (!originDir) return;
  if (sessionOrigins.has(sessionID)) return;
  const stored = await readStoredOrigin(ctx, sessionID);
  if (!stored.ok || stored.record !== undefined) {
    if (stored.ok && stored.record && !sessionOrigins.has(sessionID)) {
      sessionOrigins.set(sessionID, stored.record);
    }
    return;
  }
  if (sessionOrigins.has(sessionID)) return;
  await writeStoredOrigin(ctx, sessionID, { state: "anchored", originDir });
};

const markSessionMoved = async (ctx, sessionID) => {
  await writeStoredOrigin(ctx, sessionID, { state: "moved" });
};

const markSessionUnconfirmed = async (ctx, sessionID) => {
  await writeStoredOrigin(ctx, sessionID, { state: "unconfirmed" });
};

const hasLocationSwitched = (messages) =>
  Array.isArray(messages) && messages.some((m) => m && m.type === "location-switched");

const hasUnconfirmedHistory = (session, messages) => {
  if (session?.outcome !== undefined || session?.time?.idle !== undefined) return true;
  if (!Array.isArray(messages)) return false;
  let userCount = 0;
  for (const m of messages) {
    if (!m || typeof m !== "object") continue;
    if (m.type === "idle" || m.type === "compaction") return true;
    if (m.type === "user") {
      userCount += 1;
      if (userCount > 1) return true;
    }
  }
  return false;
};

const resolveVerifiedSessionDir = async (ctx, setupDir, sessionID, seen = new Set()) => {
  if (typeof setupDir !== "string" || !setupDir || !path.isAbsolute(setupDir)) {
    return { ok: false, message: MSG_INVALID_ROOT };
  }
  const canonSetup = normalizeComparableDir(setupDir);
  if (!canonSetup) {
    return { ok: false, message: MSG_INVALID_ROOT };
  }
  if (!isNonEmptyString(sessionID) || typeof ctx?.session?.get !== "function") {
    return { ok: false, message: MSG_MISSING_SESSION };
  }
  let session;
  try {
    session = await ctx.session.get({ sessionID });
  } catch {
    return { ok: false, message: MSG_READ_SESSION_ERR };
  }
  if (!session || typeof session !== "object") {
    return { ok: false, message: MSG_MISSING_SESSION };
  }
  const sessionDir = session?.location?.directory;
  if (typeof sessionDir !== "string" || !sessionDir || !path.isAbsolute(sessionDir)) {
    return { ok: false, message: MSG_INVALID_SESSION_DIR };
  }
  const canonSessionDir = normalizeComparableDir(sessionDir);
  if (!canonSessionDir) {
    return { ok: false, message: MSG_READ_SESSION_ERR };
  }

  if (typeof ctx?.session?.context !== "function") {
    await markSessionUnconfirmed(ctx, sessionID);
    return { ok: false, message: MSG_UNCONFIRMED_ORIGIN };
  }
  let contextMessages;
  try {
    contextMessages = await ctx.session.context({ sessionID });
  } catch {
    return { ok: false, message: MSG_READ_SESSION_ERR };
  }
  if (!Array.isArray(contextMessages)) {
    return { ok: false, message: MSG_READ_SESSION_ERR };
  }

  // A child or a fork takes its folder from where its parent is now, which the model can move.
  seen.add(sessionID);
  for (const parentID of [session.parentID, session.fork?.sessionID]) {
    if (!isNonEmptyString(parentID) || seen.has(parentID)) continue;
    const parent = await resolveVerifiedSessionDir(ctx, setupDir, parentID, seen);
    if (!parent.ok) return parent;
  }

  // Another project's copy of this plugin may have recorded a move since this one last looked.
  const stored = await readStoredOrigin(ctx, sessionID);
  if (!stored.ok) {
    return { ok: false, message: MSG_READ_SESSION_ERR };
  }
  const cached = sessionOrigins.get(sessionID);
  const record = [cached, stored.record].find((r) => r && r.state !== "anchored") ?? stored.record ?? cached;
  if (record !== undefined) {
    sessionOrigins.set(sessionID, record);
  }

  if (record?.state === "unconfirmed") {
    return { ok: false, message: MSG_UNCONFIRMED_ORIGIN };
  }
  if (record?.state === "moved") {
    return { ok: false, message: MSG_SESSION_MOVED };
  }
  if (record?.state === "anchored") {
    if (
      record.originDir !== canonSessionDir ||
      record.originDir !== canonSetup ||
      hasLocationSwitched(contextMessages)
    ) {
      await markSessionMoved(ctx, sessionID);
      return { ok: false, message: MSG_SESSION_MOVED };
    }
    return { ok: true, setupDir, sessionDir };
  }

  if (canonSessionDir !== canonSetup || hasLocationSwitched(contextMessages)) {
    await markSessionMoved(ctx, sessionID);
    return { ok: false, message: MSG_SESSION_MOVED };
  }
  if (hasUnconfirmedHistory(session, contextMessages)) {
    await markSessionUnconfirmed(ctx, sessionID);
    return { ok: false, message: MSG_UNCONFIRMED_ORIGIN };
  }
  const saved = await writeStoredOrigin(ctx, sessionID, { state: "anchored", originDir: canonSessionDir });
  if (!saved) {
    return { ok: false, message: MSG_READ_SESSION_ERR };
  }
  return { ok: true, setupDir, sessionDir };
};

const assertOrThrow = async (ctx, event, action, resources, metadata, message, entry) => {
  if (
    typeof ctx?.permission?.assert !== "function" ||
    !isNonEmptyString(event?.sessionID) ||
    !isNonEmptyString(event?.messageID) ||
    !isNonEmptyString(event?.id)
  ) {
    throw new Error(message || MSG_NO_RESPONSE);
  }
  const request = {
    sessionID: event.sessionID,
    action,
    resources,
    save: [],
    metadata,
    source: { type: "tool", messageID: event.messageID, id: event.id },
  };
  if (isNonEmptyString(event.agent)) {
    request.agent = event.agent;
  }
  await ctx.permission.assert(request);
  if (entry && !entry.repeated && entry.effect !== "deny") {
    entry.approvedInBefore = true;
  }
};

const subscribeSessionEvents = (ctx) => {
  if (typeof ctx?.event?.subscribe !== "function") return;
  Promise.resolve(ctx.event.subscribe({ types: ["session.created", "session.moved"] }))
    .then(async (stream) => {
      if (!stream || typeof stream[Symbol.asyncIterator] !== "function") return;
      for await (const ev of stream) {
        if (!ev || typeof ev !== "object") continue;
        const sid = ev.data?.sessionID;
        if (!isNonEmptyString(sid)) continue;
        if (ev.type === "session.created") {
          const dir = ev.data?.location?.directory ?? ev.location?.directory;
          const canon = normalizeComparableDir(dir);
          if (isNonEmptyString(dir) && path.isAbsolute(dir) && canon) {
            await anchorIfUnseen(ctx, sid, canon);
          }
        } else if (ev.type === "session.moved") {
          await markSessionMoved(ctx, sid);
        }
      }
    })
    .catch(() => {});
};

const shellCommandChanged = (captured, event) => {
  if (captured.eventRef && captured.eventRef.input !== captured.inputRef) return true;
  if (
    captured.inputRef &&
    (captured.inputRef.command !== captured.checkedCommand ||
      captured.inputRef.workdir !== captured.checkedWorkdir)
  ) {
    return true;
  }
  if (
    typeof event?.metadata?.command === "string" &&
    typeof captured.checkedCommand === "string" &&
    event.metadata.command !== captured.checkedCommand
  ) {
    return true;
  }
  return false;
};

export default {
  id: "safe-chains",
  async setup(ctx) {
    const setupDir = ctx?.location?.directory;
    const pending = new Map();
    subscribeSessionEvents(ctx);

    await ctx.tool.hook("execute.before", async (event) => {
      if (!event) return;
      const isShell = event.tool === "shell" || event.tool === "bash";
      const isEdit = EDIT_TOOLS.has(event.tool);
      const isExecute = event.tool === "execute";
      if (!isShell && !isEdit && !isExecute) return;

      if (!isNonEmptyString(event.sessionID) || !isNonEmptyString(event.messageID) || !isNonEmptyString(event.id)) {
        throw new Error(MSG_MISSING_IDENTITY);
      }

      const kind = isShell ? "shell" : isExecute ? "execute" : "edit";
      const key = `${event.sessionID}:${event.messageID}:${event.id}`;
      if (pending.has(key)) {
        const repeated = {
          kind,
          invalid: true,
          repeated: true,
          effect: "ask",
          message: MSG_REPEATED_CALL_ID,
        };
        recordPending(pending, key, repeated);
        await assertOrThrow(ctx, event, kind, [key], {}, MSG_REPEATED_CALL_ID, repeated);
        return;
      }

      if (isExecute) {
        const code =
          event.input && typeof event.input === "object" && !Array.isArray(event.input) && typeof event.input.code === "string"
            ? event.input.code
            : "";
        const entry = {
          kind: "execute",
          effect: "ask",
          message: MSG_EXECUTE_CODE_MODE,
          approvedInBefore: false,
          consumedAfterApproval: false,
        };
        recordPending(pending, key, entry);
        await assertOrThrow(ctx, event, "execute", ["execute"], code ? { code } : {}, MSG_EXECUTE_CODE_MODE, entry);
        return;
      }

      if (isShell) {
        const input =
          event.input && typeof event.input === "object" && !Array.isArray(event.input)
            ? event.input
            : null;
        const hasWorkdir = Boolean(input && "workdir" in input && input.workdir !== undefined && input.workdir !== null);
        if (!input || typeof input.command !== "string" || (hasWorkdir && typeof input.workdir !== "string")) {
          const entry = { kind: "shell", invalid: true, effect: "ask", message: MSG_INVALID_SHELL };
          recordPending(pending, key, entry);
          await assertOrThrow(ctx, event, "shell", ["invalid"], {}, MSG_INVALID_SHELL, entry);
          return;
        }

        const bound = {
          eventRef: event,
          inputRef: input,
          checkedCommand: input.command,
          checkedWorkdir: input.workdir,
        };

        const dirCheck = await resolveVerifiedSessionDir(ctx, setupDir, event.sessionID);
        if (!dirCheck.ok) {
          const entry = { kind: "shell", invalid: true, effect: "ask", message: dirCheck.message, ...bound };
          recordPending(pending, key, entry);
          await assertOrThrow(ctx, event, "shell", [input.command], { command: input.command }, dirCheck.message, entry);
          return;
        }

        const resolvedWorkdir = hasWorkdir ? resolveWorkdir(dirCheck.sessionDir, input.workdir) : undefined;
        const boundWithDir = { ...bound, checkedSessionDir: dirCheck.sessionDir };
        if (hasWorkdir && !resolvedWorkdir) {
          const entry = { kind: "shell", invalid: true, effect: "ask", message: MSG_RESOLVE_WORKDIR, ...boundWithDir };
          recordPending(pending, key, entry);
          await assertOrThrow(ctx, event, "shell", [input.command], { command: input.command }, MSG_RESOLVE_WORKDIR, entry);
          return;
        }

        const envelope = {
          tool: "shell",
          action: "shell",
          command: input.command,
          cwd: dirCheck.sessionDir,
          root: dirCheck.setupDir,
          session_id: event.sessionID,
        };
        if (resolvedWorkdir !== undefined) {
          envelope.workdir = resolvedWorkdir;
        }

        const decision = await askSafeChains(["hook", "opencode"], envelope);
        if (!decision) {
          const entry = { kind: "shell", invalid: true, effect: "ask", message: MSG_NO_RESPONSE, ...boundWithDir };
          recordPending(pending, key, entry);
          await assertOrThrow(ctx, event, "shell", [input.command], { command: input.command }, MSG_NO_RESPONSE, entry);
          return;
        }

        if (decision.effect === "allow") {
          recordPending(pending, key, { kind: "shell", effect: "allow", evaluateCount: 0, ...boundWithDir });
          return;
        }

        const message = typeof decision.message === "string" && decision.message ? decision.message : undefined;
        const entry = {
          kind: "shell",
          effect: decision.effect,
          message,
          approvedInBefore: false,
          consumedAfterApproval: false,
          ...boundWithDir,
        };
        recordPending(pending, key, entry);
        await assertOrThrow(ctx, event, "shell", [input.command], { command: input.command }, message, entry);
        return;
      }

      const extracted = extractEditTargets(event.tool, event.input);
      if (!extracted) {
        const entry = {
          kind: "edit",
          invalid: true,
          effect: "ask",
          message: MSG_INVALID_EDIT,
          resources: ["invalid"],
          sessionDir: typeof setupDir === "string" ? setupDir : "",
        };
        recordPending(pending, key, entry);
        await assertOrThrow(ctx, event, "edit", ["invalid"], {}, MSG_INVALID_EDIT, entry);
        return;
      }

      const dirCheck = await resolveVerifiedSessionDir(ctx, setupDir, event.sessionID);
      if (!dirCheck.ok) {
        const entry = {
          kind: "edit",
          invalid: true,
          effect: "ask",
          message: dirCheck.message,
          resources: extracted.paths.length > 0 ? extracted.paths : ["invalid"],
          sessionDir: typeof setupDir === "string" ? setupDir : "",
        };
        recordPending(pending, key, entry);
        await assertOrThrow(
          ctx,
          event,
          "edit",
          entry.resources,
          { files: entry.resources },
          dirCheck.message,
          entry,
        );
        return;
      }

      const targets = extracted.paths;
      if (targets.length === 0) {
        recordPending(pending, key, {
          kind: "edit",
          effect: "allow",
          sessionDir: dirCheck.sessionDir,
          resolvedTargets: [],
          evaluateCount: 0,
        });
        return;
      }

      const decision = await askSafeChains(["hook", "opencode", "--check-edit"], {
        cwd: dirCheck.sessionDir,
        root: dirCheck.setupDir,
        paths: targets,
      });

      const resolvedTargets = targets
        .map((target) => normalizeResolvedTarget(dirCheck.sessionDir, target))
        .filter((value) => typeof value === "string");

      if (!decision) {
        const entry = {
          kind: "edit",
          invalid: true,
          effect: "ask",
          message: MSG_NO_RESPONSE,
          resources: targets,
          resolvedTargets,
          sessionDir: dirCheck.sessionDir,
        };
        recordPending(pending, key, entry);
        await assertOrThrow(ctx, event, "edit", targets, { files: targets }, MSG_NO_RESPONSE, entry);
        return;
      }

      if (decision.effect === "allow") {
        recordPending(pending, key, {
          kind: "edit",
          effect: "allow",
          sessionDir: dirCheck.sessionDir,
          resolvedTargets,
          evaluateCount: 0,
        });
        return;
      }

      const message = typeof decision.message === "string" && decision.message ? decision.message : MSG_PROTECTED_EDIT;
      const entry = {
        kind: "edit",
        effect: decision.effect,
        message,
        resources: targets,
        resolvedTargets,
        sessionDir: dirCheck.sessionDir,
        approvedInBefore: false,
        consumedAfterApproval: false,
      };
      recordPending(pending, key, entry);
      await assertOrThrow(ctx, event, "edit", targets, { files: targets }, message, entry);
    });

    await ctx.permission.hook("evaluate", async (event) => {
      if (!event) return;
      if (event.effect === "deny") return;

      const key =
        isNonEmptyString(event.sessionID) &&
        event.source?.type === "tool" &&
        isNonEmptyString(event.source?.messageID) &&
        isNonEmptyString(event.source?.id)
          ? `${event.sessionID}:${event.source.messageID}:${event.source.id}`
          : null;

      if (event.action === "edit") {
        const entry = key ? pending.get(key) : undefined;
        const eventResources = Array.isArray(event.resources) ? event.resources : [];
        if (entry && entry.kind === "edit") {
          if (entry.repeated) {
            event.effect = "ask";
            event.message = MSG_REPEATED_CALL_ID;
            return;
          }
          const resourcesCovered =
            entry.resolvedTargets?.length > 0 &&
            eventResources.length > 0 &&
            eventResources.every((res) => {
              const norm = normalizeResolvedTarget(entry.sessionDir, res);
              return norm !== null && entry.resolvedTargets.includes(norm);
            });
          if (entry.effect === "allow") {
            if (entry.evaluateCount > 0 && resourcesCovered) {
              event.effect = "ask";
              event.message = MSG_REPEATED_CALL_ID;
              return;
            }
            if (resourcesCovered) {
              entry.evaluateCount += 1;
              return;
            }
          }
          if (entry.approvedInBefore && !entry.consumedAfterApproval) {
            if (entry.invalid || resourcesCovered) {
              entry.approvedInBefore = false;
              entry.consumedAfterApproval = true;
              event.effect = "allow";
              return;
            }
          }
          if (entry.consumedAfterApproval && resourcesCovered) {
            event.effect = "ask";
            event.message = MSG_REPEATED_CALL_ID;
            return;
          }
          if (entry.invalid || entry.effect !== "allow") {
            event.effect = entry.effect === "deny" ? "deny" : "ask";
            if (entry.message) event.message = entry.message;
            return;
          }
        }

        const dirCheck = await resolveVerifiedSessionDir(ctx, setupDir, event.sessionID);
        if (!dirCheck.ok) {
          event.effect = "ask";
          event.message = dirCheck.message;
          return;
        }
        if (eventResources.length === 0 || eventResources.some((r) => !isNonEmptyString(r))) {
          event.effect = "ask";
          event.message = MSG_INVALID_EDIT;
          return;
        }
        const decision = await askSafeChains(["hook", "opencode", "--check-edit"], {
          cwd: dirCheck.sessionDir,
          root: dirCheck.setupDir,
          paths: eventResources,
        });
        if (!decision) {
          event.effect = "ask";
          event.message = MSG_NO_RESPONSE;
          return;
        }
        if (decision.effect === "deny") {
          event.effect = "deny";
          if (decision.message) event.message = decision.message;
          return;
        }
        if (decision.effect !== "allow") {
          event.effect = "ask";
          event.message = decision.message || MSG_PROTECTED_EDIT;
          return;
        }
        return;
      }

      if (event.action === "execute") {
        const captured = key ? pending.get(key) : undefined;
        if (!captured || captured.kind !== "execute") {
          event.effect = "ask";
          event.message = MSG_EXECUTE_CODE_MODE;
          return;
        }
        if (captured.repeated || captured.consumedAfterApproval) {
          event.effect = "ask";
          event.message = MSG_REPEATED_CALL_ID;
          return;
        }
        if (captured.approvedInBefore) {
          captured.approvedInBefore = false;
          captured.consumedAfterApproval = true;
          event.effect = "allow";
          return;
        }
        event.effect = "ask";
        event.message = captured.message || MSG_EXECUTE_CODE_MODE;
        return;
      }

      if (event.action !== "shell") return;

      const captured = key ? pending.get(key) : undefined;
      if (!captured || captured.kind !== "shell") {
        event.effect = "ask";
        event.message = MSG_INVALID_SHELL;
        return;
      }
      if (captured.repeated) {
        event.effect = "ask";
        event.message = MSG_REPEATED_CALL_ID;
        return;
      }
      if (captured.effect === "deny") {
        event.effect = "deny";
        if (captured.message) event.message = captured.message;
        return;
      }
      if (shellCommandChanged(captured, event)) {
        event.effect = "ask";
        event.message = MSG_COMMAND_CHANGED;
        return;
      }
      if (!captured.invalid || isNonEmptyString(captured.checkedSessionDir)) {
        const dirCheck = await resolveVerifiedSessionDir(ctx, setupDir, event.sessionID);
        if (!dirCheck.ok) {
          event.effect = "ask";
          event.message = dirCheck.message;
          return;
        }
        if (
          !isNonEmptyString(captured.checkedSessionDir) ||
          normalizeComparableDir(dirCheck.sessionDir) !== normalizeComparableDir(captured.checkedSessionDir)
        ) {
          event.effect = "ask";
          event.message = MSG_SESSION_MOVED;
          return;
        }
      }
      if (captured.invalid) {
        if (captured.approvedInBefore && !captured.consumedAfterApproval) {
          captured.approvedInBefore = false;
          captured.consumedAfterApproval = true;
          event.effect = "allow";
          return;
        }
        event.effect = "ask";
        if (captured.message) event.message = captured.message;
        return;
      }
      if (captured.effect === "allow") {
        if (captured.evaluateCount > 0) {
          event.effect = "ask";
          event.message = MSG_REPEATED_CALL_ID;
          return;
        }
        captured.evaluateCount += 1;
        event.effect = "allow";
        return;
      }
      if (captured.approvedInBefore && !captured.consumedAfterApproval) {
        captured.approvedInBefore = false;
        captured.consumedAfterApproval = true;
        event.effect = "allow";
        return;
      }
      if (captured.consumedAfterApproval) {
        event.effect = "ask";
        event.message = MSG_REPEATED_CALL_ID;
        return;
      }
      event.effect = "ask";
      if (captured.message) event.message = captured.message;
    });
  },
};
