import { execFile } from "node:child_process";

const HOOK_TIMEOUT_MS = 10_000;
const MAX_PENDING = 512;

const askSafeChains = (envelope) =>
  new Promise((resolve) => {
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
      const input = event.input && typeof event.input === "object" ? event.input : {};
      const command = typeof input.command === "string" ? input.command : null;
      let workdir;
      if (typeof input.workdir === "string") {
        workdir = input.workdir;
      } else if ("workdir" in input && input.workdir !== undefined && input.workdir !== null) {
        workdir = "";
      }
      recordCall(pending, key, { command, workdir });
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
      if (!captured || typeof captured.command !== "string") {
        event.effect = "ask";
        event.message = "safe-chains: shell call had no raw command to inspect; confirm before running.";
        return;
      }

      let cwd = typeof ctx?.location?.directory === "string" ? ctx.location.directory : "";
      if (event.sessionID && ctx?.session?.get) {
        try {
          const session = await ctx.session.get({ sessionID: event.sessionID });
          if (typeof session?.location?.directory === "string" && session.location.directory) {
            cwd = session.location.directory;
          }
        } catch {
        }
      }

      const envelope = {
        tool: "shell",
        action: "shell",
        command: captured.command,
      };
      if (typeof captured.workdir === "string") envelope.workdir = captured.workdir;
      if (cwd) envelope.cwd = cwd;
      if (typeof ctx?.location?.directory === "string" && ctx.location.directory) {
        envelope.root = ctx.location.directory;
      }
      if (typeof event.sessionID === "string" && event.sessionID) {
        envelope.session_id = event.sessionID;
      }

      const decision = await askSafeChains(envelope);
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
