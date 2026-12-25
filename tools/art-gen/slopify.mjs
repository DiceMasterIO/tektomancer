// The Slopify client and what a run asks it before submitting. Node 26, standard library only.

import { readFileSync } from "node:fs";
import { basename } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

export class SlopifyError extends Error {}

function problemText(status, body) {
  if (body && typeof body === "object") {
    const fields = Array.isArray(body.fields)
      ? body.fields
      : Array.isArray(body.extensions?.fields)
        ? body.extensions.fields
        : [];
    const list = fields.map((f) => `\n  - ${f.field}: ${f.message}`).join("");
    return `${status} ${body.title ?? ""}: ${body.detail ?? JSON.stringify(body)}${list}`;
  }
  return `${status}: ${String(body).slice(0, 500)}`;
}

// Reads are retried through brief network drops (a busy Slopify can reset a connection
// mid-run), waiting a little longer each time; writes are not.
export const readRetryDelays = [2, 5, 10, 20, 30, 60];

export function client(server, delays = readRetryDelays) {
  async function call(method, path, body, { raw = false, form } = {}) {
    let response;
    for (let attempt = 0; ; attempt++) {
      try {
        response = await fetch(`${server}${path}`, {
          method,
          // Slopify refuses a form post without this header: it takes it for another page's form.
          headers: {
            "x-slopify-client": "script",
            ...(form || body === undefined ? {} : { "content-type": "application/json" }),
          },
          body: form ?? (body === undefined ? undefined : JSON.stringify(body)),
        });
        break;
      } catch (error) {
        if (method !== "GET" || attempt >= delays.length)
          throw Object.assign(
            new SlopifyError(`cannot reach Slopify at ${server} (${error.cause?.code ?? error.message}). Is it running?`),
            { network: true },
          );
        await sleep(delays[attempt] * 1000);
      }
    }
    if (raw && response.ok) return response;
    const text = await response.text();
    // Slopify refuses everything while it installs an update and then restarts: nothing was
    // done, so the same request is safe to send again once it is back.
    if (response.status === 409 && /is updating/i.test(text) && (call.updateWaits = (call.updateWaits ?? 0) + 1) <= 40) {
      await sleep(15_000);
      return call(method, path, body, { raw, form });
    }
    let parsed = text;
    try {
      parsed = text === "" ? undefined : JSON.parse(text);
    } catch {}
    if (!response.ok) throw new SlopifyError(`${method} ${path}: ${problemText(response.status, parsed)}`);
    return parsed;
  }
  return {
    get: (path, opts) => call("GET", path, undefined, opts),
    post: (path, body, opts) => call("POST", path, body, opts),
    put: (path, body) => call("PUT", path, body),
  };
}

export async function checkModel(api, options, log) {
  if (options.provider === "codex-image") return;
  const listed = await api.get(`/api/providers/${options.provider}/models`);
  const model = listed.models?.find((m) => m.id === options.model);
  if (model === undefined)
    throw new SlopifyError(
      `Slopify's model list has no ${options.provider} model "${options.model}". It offers: ${(listed.models ?? []).map((m) => m.id).join(", ")}`,
    );
  if (options.reference !== undefined && Array.isArray(model.keywords) && !model.keywords.includes("reference"))
    throw new SlopifyError(`${options.model} cannot take a reference image; drop --reference or pick another model.`);
  const { providers } = await api.get("/api/providers");
  const readiness = providers?.find((p) => p.id === options.provider)?.readiness;
  if (readiness?.kind === "keyed" && readiness.hasKey === false)
    throw new SlopifyError(`${options.provider} has no API key in Slopify. Add one in Settings → Providers.`);
  log(`provider ${options.provider} is ready`);
}

// Uploads a fresh staged copy of --reference, or nothing without one. Slopify consumes a staged
// file when a project or batch uses it, so each of those uploads its own just before it is posted.
export async function stageReference(api, path) {
  if (path === undefined) return undefined;
  const form = new FormData();
  form.append("file", new Blob([readFileSync(path)]), basename(path));
  const staged = await api.post("/api/staging/images", undefined, { form });
  return staged.id;
}

export function sniff(bytes) {
  if (bytes[0] === 0x89 && bytes[1] === 0x50 && bytes[2] === 0x4e && bytes[3] === 0x47) return ".png";
  if (bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) return ".jpg";
  if (bytes.subarray(0, 4).toString("latin1") === "RIFF" && bytes.subarray(8, 12).toString("latin1") === "WEBP")
    return ".webp";
  return ".bin";
}
