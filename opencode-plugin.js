import { execFile } from "node:child_process";
import os from "node:os";
import path from "node:path";

const HOOK_TIMEOUT_MS = 10_000;
const MAX_PENDING = 512;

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

const askSafeChains = (envelope, root) =>
  new Promise((resolve) => {
    try {
      const child = execFile(
        "safe-chains",
        ["hook", "opencode", `--root=${root}`],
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

const recordCall = (pending, key, value) => {
  if (pending.has(key)) pending.delete(key);
  while (pending.size >= MAX_PENDING) {
    const oldest = pending.keys().next().value;
    if (oldest === undefined) break;
    pending.delete(oldest);
  }
  pending.set(key, value);
};

export default {
  id: "safe-chains",
  async setup(ctx) {
    const pending = new Map();

    await ctx.tool.hook("execute.before", (event) => {
      if (!event || event.tool !== "shell") return;
      if (!event.sessionID || !event.messageID || !event.id) return;
      const key = `${event.sessionID}:${event.messageID}:${event.id}`;
      const input =
        event.input && typeof event.input === "object" && !Array.isArray(event.input)
          ? event.input
          : null;
      if (!input || typeof input.command !== "string") {
        recordCall(pending, key, { invalid: true });
        return;
      }
      const hasWorkdir = "workdir" in input && input.workdir !== undefined && input.workdir !== null;
      if (hasWorkdir && typeof input.workdir !== "string") {
        recordCall(pending, key, { invalid: true });
        return;
      }
      recordCall(pending, key, {
        command: input.command,
        workdir: hasWorkdir ? input.workdir : undefined,
      });
    });

    await ctx.permission.hook("evaluate", async (event) => {
      if (!event || event.action !== "shell") return;
      if (event.effect === "deny") return;

      const key =
        event.sessionID &&
        event.source?.type === "tool" &&
        event.source?.messageID &&
        event.source?.id
          ? `${event.sessionID}:${event.source.messageID}:${event.source.id}`
          : null;
      const captured = key ? pending.get(key) : undefined;
      if (!captured || captured.invalid || typeof captured.command !== "string") {
        event.effect = "ask";
        event.message = "safe-chains: shell call had invalid or missing command arguments; confirm before running.";
        return;
      }

      const root = ctx?.location?.directory;
      if (typeof root !== "string" || !root || !path.isAbsolute(root)) {
        event.effect = "ask";
        event.message = "safe-chains: OpenCode did not provide a valid project directory; confirm before running.";
        return;
      }

      let baseDir = root;
      if (event.sessionID && ctx?.session?.get) {
        try {
          const session = await ctx.session.get({ sessionID: event.sessionID });
          const sessionDir = session?.location?.directory;
          if (sessionDir !== undefined && sessionDir !== null) {
            if (typeof sessionDir !== "string" || !sessionDir || !path.isAbsolute(sessionDir)) {
              event.effect = "ask";
              event.message = "safe-chains: OpenCode returned an unexpected session directory; confirm before running.";
              return;
            }
            baseDir = sessionDir;
          }
        } catch {
          event.effect = "ask";
          event.message = "safe-chains: could not read session directory; confirm before running.";
          return;
        }
      }

      const cwd = resolveWorkdir(baseDir, captured.workdir);
      if (!cwd) {
        event.effect = "ask";
        event.message = "safe-chains: could not resolve shell working directory; confirm before running.";
        return;
      }

      const envelope = {
        tool: "shell",
        action: "shell",
        command: captured.command,
        cwd,
        root,
      };
      if (typeof event.sessionID === "string" && event.sessionID) {
        envelope.session_id = event.sessionID;
      }

      const decision = await askSafeChains(envelope, root);
      if (!decision) {
        event.effect = "ask";
        event.message = "safe-chains did not respond; confirm before running this command.";
        return;
      }
      event.effect = decision.effect;
      if (typeof decision.message === "string" && decision.message) {
        event.message = decision.message;
      }
    });
  },
};
