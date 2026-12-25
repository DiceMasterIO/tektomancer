// Submitting a run and collecting what it made: one project per asset (--parallel), or Slopify
// batches. The state file is saved around every request so nothing is paid for twice.

import { randomUUID } from "node:crypto";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { batchBody, projectBody } from "./batches.mjs";
import { rawStem } from "./lib.mjs";
import { writeManifest, writeState } from "./manifest.mjs";
import { postProject } from "./safety.mjs";
import { SlopifyError, sniff, stageReference } from "./slopify.mjs";

// What the state file keeps about a submitted asset besides its project.
function submission(asset, draft) {
  return {
    template: asset.template,
    provider: draft.images.provider,
    model: draft.images.model,
    prompt: asset.prompt,
    footprint: asset.footprint,
    structured: asset.structured === true,
  };
}

const finished = new Set(["done", "partial", "failed", "canceled"]);

async function collect(api, out, state, ids, options, log, pack, feed = async () => {}) {
  const deadline = Date.now() + options.timeout * 60_000;
  const pending = new Set(ids);
  await feed(pending);
  while (pending.size > 0) {
    for (const id of [...pending]) {
      const record = state.assets[id];
      const view = await api.get(`/api/projects/${record.projectId}`);
      const status = view.project?.status;
      if (!finished.has(status)) continue;
      pending.delete(id);
      const image = (view.outputs ?? []).find((o) => o.role === "image");
      if (image === undefined) {
        const reason = (view.stages ?? []).find((s) => s.kind === "images")?.failureReason ?? status;
        record.status = "failed";
        record.error = reason;
        log(`FAILED ${id}: ${reason}`);
        writeState(out, state);
        continue;
      }
      const asset = `image-${image.meta?.index ?? 1}`;
      const response = await api.get(`/files/${record.projectId}/${asset}`, { raw: true });
      const bytes = Buffer.from(await response.arrayBuffer());
      const ext = sniff(bytes);
      const file = `${rawStem(id)}${ext}`;
      writeFileSync(join(out, file), bytes);
      if (ext === ".webp" || ext === ".bin")
        log(`WARNING ${id}: saved ${file}, which tektomancer tactical import cannot read; convert it to PNG.`);
      Object.assign(record, {
        status: "downloaded",
        file,
        prompt: image.meta?.prompt ?? record.prompt,
        provider: image.meta?.provider ?? record.provider,
        model: image.meta?.model ?? record.model,
      });
      writeState(out, state);
      writeManifest(out, state, options, pack);
      log(`saved ${file} (${pending.size} still waiting)`);
    }
    await feed(pending);
    if (pending.size === 0) break;
    if (Date.now() > deadline) {
      log(`gave up waiting after ${options.timeout} min; run again with --resume to pick up ${pending.size} still running.`);
      return false;
    }
    await sleep(options.poll * 1000);
  }
  return true;
}

// ---------------------------------------------------------------------------------------------

// Keeps --parallel projects going until every asset of `limited` has run; the items of
// `inFlight` are collected too. Returns false when it gave up waiting.
export async function submitParallel({ api, state, options, log, pack }, { limited, inFlight, spent, stopForCap }) {
  const waiting = [...limited];
  // Items an earlier run left in Slopify's one-at-a-time batch queue: those not started yet
  // are canceled and started again as their own projects, so they run side by side.
  const collecting = [];
  for (const asset of inFlight) {
    const record = state.assets[asset.id];
    const view = record.requestId === undefined ? undefined : await api.get(`/api/projects/${record.projectId}`);
    if (view?.project?.status !== "pending") {
      collecting.push(asset.id);
      continue;
    }
    await api.post(`/api/projects/${record.projectId}/cancel`, {
      baseRevisionId: view.revisionId,
      idempotencyKey: randomUUID(),
    });
    record.status = "failed";
    record.error = "moved out of the batch queue";
    waiting.push(asset);
  }
  if (waiting.length > limited.length)
    log(`moved ${waiting.length - limited.length} waiting batch items to run ${options.parallel} at a time`);
  writeState(options.out, state);
  const feed = async (pending) => {
    while (pending.size < options.parallel && waiting.length > 0) {
      if (!spent.take(1)) {
        stopForCap(`${waiting.length} not started`);
        waiting.length = 0;
        break;
      }
      const asset = waiting.shift();
      const referenceId = await stageReference(api, options.reference);
      const body = projectBody(asset, options, { referenceId });
      const record = submission(asset, body);
      const { project } = await postProject({
        api,
        state,
        save: () => writeState(options.out, state),
        asset,
        body,
        record,
        now: () => new Date().toISOString(),
        log,
      });
      const projectId = project?.id;
      if (projectId === undefined || project.title !== asset.id)
        throw new SlopifyError(`project for ${asset.id} came back as ${JSON.stringify(project).slice(0, 200)}`);
      if (options.channelId && project.channelId !== undefined && project.channelId !== options.channelId)
        throw new SlopifyError(`project for ${asset.id} landed in channel ${project.channelId}, not "${options.channel}"; stopping.`);
      state.assets[asset.id] = { projectId, ...record, status: "submitted", at: new Date().toISOString() };
      writeState(options.out, state);
      pending.add(asset.id);
      log(`started ${asset.id} (${waiting.length} not started yet)`);
    }
  };
  return collect(api, options.out, state, collecting, options, log, pack, feed);
}

// Sends the unconfirmed batches again, then the new ones, and collects them with `inFlight`.
// Returns false when it gave up waiting.
export async function submitBatches({ api, state, options, log, pack }, { unconfirmed, batches, inFlight, spent, stopForCap }) {
  const submitted = [];
  const sends = [
    ...unconfirmed.map(([, b]) => ({ body: b.body, batch: b.ids.map((id) => ({ id, ...pack.assets[id] })), resend: true })),
    ...batches.map((batch) => ({ batch, resend: false })),
  ];
  for (let { body, batch, resend } of sends) {
    // A new batch is cut down to what the cap still allows; a batch sent before is all or nothing.
    let cut = false;
    if (!resend && batch.length > spent.left) {
      cut = true;
      batch = batch.slice(0, Math.max(0, spent.left));
      if (batch.length === 0) {
        stopForCap("no further batch sent");
        break;
      }
    }
    if (resend && !spent.take(batch.length)) {
      stopForCap(`unconfirmed batch of ${batch.length} not re-sent`);
      break;
    }
    if (!resend) {
      spent.take(batch.length);
      const referenceId = await stageReference(api, options.reference);
      body = batchBody(batch, options, { referenceId });
    }
    // Saved before sending: Slopify treats a repeated requestId as the same batch, so a retry
    // after a dropped connection never queues it twice.
    state.batches[body.requestId] = { at: new Date().toISOString(), ids: batch.map((a) => a.id), body, confirmed: false };
    writeState(options.out, state);
    let reply;
    for (let attempt = 1; ; attempt += 1) {
      try {
        reply = await api.post("/api/projects/batch", body);
        break;
      } catch (error) {
        if (attempt >= 3 || !/cannot reach/.test(error.message)) throw error;
        await sleep(2000 * attempt);
      }
    }
    const queue = [...reply.queue].sort((a, b) => a.position - b.position);
    if (queue.length !== batch.length)
      throw new SlopifyError(`batch ${body.requestId}: sent ${batch.length} items, Slopify queued ${queue.length}`);
    batch.forEach((asset, at) => {
      state.assets[asset.id] = {
        projectId: queue[at].projectId,
        requestId: body.requestId,
        ...submission(asset, body.draft),
        status: "submitted",
        at: new Date().toISOString(),
      };
      submitted.push(asset.id);
    });
    state.batches[body.requestId].confirmed = true;
    writeState(options.out, state);
    log(`queued ${batch.length} × ${batch[0].template} (${body.requestId})`);
    if (cut) {
      stopForCap("rest of the batch not sent");
      break;
    }
  }

  // Slopify names each project after the item's title, which is the asset id: check the
  // mapping before anything is saved under that name.
  for (const id of submitted) {
    const view = await api.get(`/api/projects/${state.assets[id].projectId}`);
    if (view.project?.title !== id)
      throw new SlopifyError(`project ${state.assets[id].projectId} is titled "${view.project?.title}", expected ${id}`);
  }

  return collect(api, options.out, state, [...inFlight.map((a) => a.id), ...submitted], options, log, pack);
}
