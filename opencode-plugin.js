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

const MSG_MISSING_IDENTITY = "safe-chains: tool call lacked a valid call identity; confirm before running.";
const MSG_REPEATED_CALL_ID = "safe-chains: tool call repeated a call ID; confirm before running.";
const MSG_MISSING_SESSION = "safe-chains: OpenCode did not provide a session for this call; confirm before running.";
const MSG_SESSION_MOVED = "safe-chains: session directory changed from OpenCode's startup directory; confirm before running.";
const MSG_INVALID_EDIT = "safe-chains: file edit call had invalid or missing path arguments; confirm before running.";
const MSG_PROTECTED_EDIT = "safe-chains: editing OpenCode configuration or plugin files can weaken safe-chains; confirm before running.";

const PROTECTED_SEGMENTS = new Set([".opencode", "opencode.json", "opencode.jsonc"]);
const EDIT_TOOLS = new Set(["write", "edit", "patch", "apply_patch"]);

const STARTUP_DIR_KEY = Symbol.for("safe-chains.opencode.startupDir");

const isNonEmptyString = (value) => typeof value === "string" && value.length > 0;

const normalizeSegment = (segment) =>
  process.platform === "darwin" ? segment.normalize("NFC").toLowerCase() : segment;

const normalizePath = (value) =>
  process.platform === "darwin" ? value.normalize("NFC").toLowerCase() : value;

const hasProtectedSegment = (candidate) => {
  const parts = String(candidate).replaceAll("\\", "/").split("/").filter(Boolean);
  return parts.some((part) => PROTECTED_SEGMENTS.has(normalizeSegment(part)));
};

const openCodeConfigDir = () => {
  const xdg = process.env.XDG_CONFIG_HOME;
  if (typeof xdg === "string" && xdg.length > 0 && path.isAbsolute(xdg)) {
    return path.join(xdg, "opencode");
  }
  const home = process.env.OPENCODE_TEST_HOME || os.homedir();
  return path.join(home, ".config", "opencode");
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

const resolvePhysicalPath = (absPath, depth = 0) => {
  if (depth > 40) return null;
  let current = absPath;
  const suffix = [];
  while (true) {
    let meta;
    try {
      meta = fs.lstatSync(current);
    } catch (err) {
      const code = err && typeof err === "object" ? err.code : undefined;
      if (code !== "ENOENT" && code !== "ENOTDIR") {
        return null;
      }
      const parent = path.dirname(current);
      if (parent === current) {
        return null;
      }
      suffix.push(path.basename(current));
      current = parent;
      continue;
    }
    if (meta.isSymbolicLink()) {
      let target;
      try {
        target = fs.readlinkSync(current);
      } catch {
        return null;
      }
      const nextAbs = path.resolve(path.dirname(current), target);
      const resolved = resolvePhysicalPath(nextAbs, depth + 1);
      if (!resolved) return null;
      return suffix.length === 0 ? resolved : path.join(resolved, ...suffix.reverse());
    }
    try {
      const real = fs.realpathSync(current);
      return suffix.length === 0 ? real : path.join(real, ...suffix.reverse());
    } catch {
      return null;
    }
  }
};

const isWithinDir = (candidate, dir) => {
  const normCandidate = normalizePath(path.resolve(candidate));
  const normDir = normalizePath(path.resolve(dir));
  return normCandidate === normDir || normCandidate.startsWith(`${normDir}${path.sep}`);
};

const isProtectedOpenCodePath = (rawPath, sessionDir) => {
  if (typeof rawPath !== "string" || !rawPath) return true;
  if (hasProtectedSegment(rawPath)) return true;
  const resolved = resolveWorkdir(sessionDir, rawPath);
  if (!resolved || hasProtectedSegment(resolved)) return true;
  const physical = resolvePhysicalPath(resolved);
  if (!physical || hasProtectedSegment(physical)) return true;
  const cfgDir = openCodeConfigDir();
  if (isWithinDir(resolved, cfgDir) || isWithinDir(physical, cfgDir)) return true;
  const cfgReal = resolvePhysicalPath(cfgDir);
  return cfgReal !== null && isWithinDir(physical, cfgReal);
};

const extractPatchTargets = (patchText) => {
  if (typeof patchText !== "string") return null;
  const prefixes = ["*** Add File:", "*** Update File:", "*** Delete File:", "*** Move to:"];
  const targets = [];
  for (const line of patchText.split(/\r?\n/)) {
    const trimmed = line.trim();
    for (const prefix of prefixes) {
      if (trimmed === prefix) return null;
      if (trimmed.startsWith(`${prefix} `) || trimmed.startsWith(`${prefix}\t`)) {
        const target = trimmed.slice(prefix.length).trim();
        if (!target) return null;
        targets.push(target);
      }
    }
  }
  return targets.length > 0 ? targets : null;
};

const extractEditTargets = (tool, input) => {
  if (!input || typeof input !== "object" || Array.isArray(input)) return null;
  if (tool === "write" || tool === "edit") {
    const p = isNonEmptyString(input.path) ? input.path : isNonEmptyString(input.filePath) ? input.filePath : null;
    return p ? [p] : null;
  }
  if (tool === "patch" || tool === "apply_patch") {
    return extractPatchTargets(input.patchText);
  }
  return null;
};

const askSafeChains = (envelope) =>
  new Promise((resolve) => {
    try {
      const child = execFile(
        "safe-chains",
        ["hook", "opencode"],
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

const resolveVerifiedSessionDir = async (ctx, startDir, sessionID) => {
  if (typeof startDir !== "string" || !startDir || !path.isAbsolute(startDir)) {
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
  if (path.resolve(sessionDir) !== path.resolve(startDir)) {
    return { ok: false, message: MSG_SESSION_MOVED };
  }
  return { ok: true, startDir, sessionDir };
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

export default {
  id: "safe-chains",
  async setup(ctx) {
    if (!Object.prototype.hasOwnProperty.call(globalThis, STARTUP_DIR_KEY)) {
      globalThis[STARTUP_DIR_KEY] = { dir: ctx?.location?.directory };
    }
    const startDir = globalThis[STARTUP_DIR_KEY]?.dir;
    const pending = new Map();

    await ctx.tool.hook("execute.before", async (event) => {
      if (!event) return;
      const isShell = event.tool === "shell" || event.tool === "bash";
      const isEdit = EDIT_TOOLS.has(event.tool);
      if (!isShell && !isEdit) return;

      if (!isNonEmptyString(event.sessionID) || !isNonEmptyString(event.messageID) || !isNonEmptyString(event.id)) {
        throw new Error(MSG_MISSING_IDENTITY);
      }

      const key = `${event.sessionID}:${event.messageID}:${event.id}`;
      if (pending.has(key)) {
        const repeated = {
          kind: isShell ? "shell" : "edit",
          invalid: true,
          repeated: true,
          effect: "ask",
          message: MSG_REPEATED_CALL_ID,
        };
        recordPending(pending, key, repeated);
        await assertOrThrow(ctx, event, isShell ? "shell" : "edit", [key], {}, MSG_REPEATED_CALL_ID, repeated);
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

        const dirCheck = await resolveVerifiedSessionDir(ctx, startDir, event.sessionID);
        if (!dirCheck.ok) {
          const entry = { kind: "shell", invalid: true, effect: "ask", message: dirCheck.message };
          recordPending(pending, key, entry);
          await assertOrThrow(ctx, event, "shell", [input.command], { command: input.command }, dirCheck.message, entry);
          return;
        }

        const resolvedWorkdir = hasWorkdir ? resolveWorkdir(dirCheck.sessionDir, input.workdir) : undefined;
        if (hasWorkdir && !resolvedWorkdir) {
          const entry = { kind: "shell", invalid: true, effect: "ask", message: MSG_RESOLVE_WORKDIR };
          recordPending(pending, key, entry);
          await assertOrThrow(ctx, event, "shell", [input.command], { command: input.command }, MSG_RESOLVE_WORKDIR, entry);
          return;
        }

        const envelope = {
          tool: "shell",
          action: "shell",
          command: input.command,
          cwd: dirCheck.sessionDir,
          root: dirCheck.startDir,
          session_id: event.sessionID,
        };
        if (resolvedWorkdir !== undefined) {
          envelope.workdir = resolvedWorkdir;
        }

        const decision = await askSafeChains(envelope);
        if (!decision) {
          const entry = { kind: "shell", invalid: true, effect: "ask", message: MSG_NO_RESPONSE };
          recordPending(pending, key, entry);
          await assertOrThrow(ctx, event, "shell", [input.command], { command: input.command }, MSG_NO_RESPONSE, entry);
          return;
        }

        if (decision.effect === "allow") {
          recordPending(pending, key, { kind: "shell", effect: "allow", evaluateCount: 0 });
          return;
        }

        const message = typeof decision.message === "string" && decision.message ? decision.message : undefined;
        const entry = {
          kind: "shell",
          effect: decision.effect,
          message,
          approvedInBefore: false,
          consumedAfterApproval: false,
        };
        recordPending(pending, key, entry);
        await assertOrThrow(ctx, event, "shell", [input.command], { command: input.command }, message, entry);
        return;
      }

      const targets = extractEditTargets(event.tool, event.input);
      if (!targets) {
        const entry = {
          kind: "edit",
          invalid: true,
          effect: "ask",
          message: MSG_INVALID_EDIT,
          resources: ["invalid"],
          sessionDir: typeof startDir === "string" ? startDir : "",
        };
        recordPending(pending, key, entry);
        await assertOrThrow(ctx, event, "edit", ["invalid"], {}, MSG_INVALID_EDIT, entry);
        return;
      }

      const dirCheck = await resolveVerifiedSessionDir(ctx, startDir, event.sessionID);
      if (!dirCheck.ok) {
        const entry = {
          kind: "edit",
          invalid: true,
          effect: "ask",
          message: dirCheck.message,
          resources: targets,
          sessionDir: typeof startDir === "string" ? startDir : "",
        };
        recordPending(pending, key, entry);
        await assertOrThrow(ctx, event, "edit", targets, { filepath: targets.join(", ") }, dirCheck.message, entry);
        return;
      }

      const protectedTargets = targets.filter((target) => isProtectedOpenCodePath(target, dirCheck.sessionDir));
      if (protectedTargets.length === 0) {
        return;
      }

      const resolvedTargets = targets
        .map((target) => resolveWorkdir(dirCheck.sessionDir, target))
        .filter((value) => typeof value === "string")
        .map((value) => normalizePath(value));
      const entry = {
        kind: "edit",
        effect: "ask",
        message: MSG_PROTECTED_EDIT,
        resources: protectedTargets,
        resolvedTargets,
        sessionDir: dirCheck.sessionDir,
        approvedInBefore: false,
        consumedAfterApproval: false,
      };
      recordPending(pending, key, entry);
      await assertOrThrow(
        ctx,
        event,
        "edit",
        protectedTargets,
        { filepath: protectedTargets.join(", ") },
        MSG_PROTECTED_EDIT,
        entry,
      );
    });

    await ctx.permission.hook("evaluate", (event) => {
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
        if (!key) return;
        const entry = pending.get(key);
        if (!entry || entry.kind !== "edit") return;
        if (entry.repeated) {
          event.effect = "ask";
          event.message = MSG_REPEATED_CALL_ID;
          return;
        }
        if (entry.approvedInBefore && !entry.consumedAfterApproval) {
          const eventResources = Array.isArray(event.resources) ? event.resources : [];
          const covered =
            entry.invalid ||
            (eventResources.length > 0 &&
              eventResources.every((res) => {
                if (isProtectedOpenCodePath(res, entry.sessionDir)) return true;
                const resolved = resolveWorkdir(entry.sessionDir, res);
                return Boolean(
                  resolved &&
                    Array.isArray(entry.resolvedTargets) &&
                    entry.resolvedTargets.includes(normalizePath(resolved)),
                );
              }));
          if (covered) {
            entry.approvedInBefore = false;
            entry.consumedAfterApproval = true;
            event.effect = "allow";
            return;
          }
          return;
        }
        event.effect = "ask";
        if (entry.message) event.message = entry.message;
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
      if (captured.effect === "deny") {
        event.effect = "deny";
        if (captured.message) event.message = captured.message;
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
