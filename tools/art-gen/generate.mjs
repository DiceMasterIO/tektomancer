#!/usr/bin/env node
// Generates Tektomancer's tactical art through a local Slopify (http://127.0.0.1:6969) and writes a
// folder `tektomancer tactical import` reads. Node 26, standard library only.
//
//   node tools/art-gen/generate.mjs --only "ground.grass.*" --limit 3 --dry-run
//   node tools/art-gen/generate.mjs --only "ground.grass.*" --limit 3 --out out/art-gen/raw --yes
//
// Nothing is sent without --yes; --dry-run never contacts Slopify at all. See README.md.

import { existsSync, mkdirSync, readFileSync, renameSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { batchBody, checkValues, planBatches, reviewPromptName, select } from "./batches.mjs";
import { rawStem } from "./lib.mjs";
import { readState, writeManifest, writeState } from "./manifest.mjs";
import { licenceProblem, parseOptions, usage, UsageError } from "./options.mjs";
import { guard, priceOf, reconcileIntents, spendPlan, UnreadableListError } from "./safety.mjs";
import { checkModel, client, SlopifyError } from "./slopify.mjs";
import { submitBatches, submitParallel } from "./submit.mjs";

export { batchBody, planBatches, select } from "./batches.mjs";
export { importToml } from "./manifest.mjs";
export { licenceProblem, parseOptions } from "./options.mjs";

// What the image reviewer fails an asset for, kept as the Library review prompt
// reviewPromptName (created like the image templates). Slopify sends it the image and the brief it was
// drawn from (the full prompt), so the rules here are the ones every Tektomancer asset shares; the
// geometry comes from the brief.
const reviewInstruction = [
  "Review this tabletop battle-map asset against the brief it was drawn from. It is placed on a 5-foot square grid, seen from straight above.",
  "Fail it when any of these hold:",
  "1. View: it is not strictly top-down orthographic (any perspective, horizon, tilted, isometric or side-on view; visible vertical faces of walls or objects beyond a thin edge; a fence or railing drawn as an upright panel of pickets or planks instead of a thin line of post tops and rail tops).",
  "2. Geometry: it does not match the layout the brief states. Walls must run exactly where the brief says (which edges they touch, through the centre line, nothing extra). A door or gate must sit in a gap in the wall line, its leaf lying ALONG the wall's length between two jambs, with the wall top, parapet or crenellations stopping at the gap; fail a door drawn across the wall's thickness, a door lying on top of the wall-walk, or a door that cannot be told apart from the wall.",
  "3. Background: for a cut-out (prop, vegetation, wall piece), anything other than the subject is not transparent (a solid, white, checkerboard or coloured backdrop, a ground patch or a frame); for a ground or water tile, it does not fill the whole frame edge to edge as a texture; for an effect overlay, the backdrop is neither fully transparent nor (when the brief says light on pure black) pure black, or it contains ground, objects or creatures.",
  "4. Shading: it shows a cast shadow or drop shadow on the ground.",
  "5. Clutter: stray text, letters, numbers, grid lines, watermarks, borders, or extra objects the brief did not ask for; or several copies of the subject when the brief asks for one.",
  "6. Scale and build: parts are implausibly sized for the stated footprint (e.g. bridge planks much wider than a foot, a door wider than its wall run), or a structure has nothing holding it together.",
  "7. Malformed: broken, melted or nonsensical shapes; a creature with wrong anatomy.",
  "8. Material: the subject is not made of what the brief says (wooden logs or planks that look like polished metal, studs or cones; stone that looks like plastic).",
  "Do not fail it for painterly style, palette or small detail choices.",
].join("\n");

function loadPack(path) {
  return JSON.parse(readFileSync(path, "utf8"));
}

function downloadedFile(out, id) {
  for (const ext of [".png", ".jpg"]) {
    const path = join(out, `${rawStem(id)}${ext}`);
    if (existsSync(path)) return path;
  }
  return undefined;
}

function estimate(count, options) {
  const each = priceOf(options);
  return each === undefined
    ? { count, each: undefined, total: undefined }
    : { count, each, total: Math.round(each * count * 100) / 100 };
}

// The Library prompts the batches name: created when missing; when the text differs, replaced
// only with --update-templates, because the prompt text is the art's provenance.
async function ensureTemplates(api, pack, names, options, log) {
  const { prompts } = await api.get("/api/prompts");
  const wanted = names.map((name) => ({ kind: "image", name, body: pack.templates[name].body }));
  if (options.review) wanted.push({ kind: "review", name: reviewPromptName, body: reviewInstruction });
  for (const { kind, name, body: want } of wanted) {
    const have = prompts.find((p) => p.kind === kind && p.name === name);
    if (have === undefined) {
      await api.post("/api/prompts", { kind, name, body: want });
      log(`created Library ${kind} prompt "${name}"`);
    } else if (have.body !== want) {
      if (!options.updateTemplates)
        throw new SlopifyError(
          `Library ${kind} prompt "${name}" differs from ${kind === "review" ? "generate.mjs" : "prompts.json"}. Pass --update-templates to overwrite it, or rename yours.`,
        );
      await api.put(`/api/prompts/${have.id}`, { kind, name, body: want });
      log(`updated Library ${kind} prompt "${name}"`);
    }
  }
}

// ---------------------------------------------------------------------------------------------

// How many of `assets` share each `key`.
function tally(assets, key) {
  const counts = {};
  for (const a of assets) counts[key(a)] = (counts[key(a)] ?? 0) + 1;
  return counts;
}

export async function main(argv, io = { out: process.stdout, err: process.stderr }) {
  try {
    return await run(argv, io);
  } catch (error) {
    if (!(error instanceof UnreadableListError)) throw error;
    io.err.write(`ERROR: ${error.message}\nStopped; the state file keeps the unanswered POST, and nothing was posted twice.\n`);
    return 1;
  }
}

async function run(argv, io) {
  const log = (line) => io.err.write(`${line}\n`);
  const options = parseOptions(argv);
  if (options.help) {
    io.out.write(usage);
    return 0;
  }
  const refusal = licenceProblem(options.provider, options.model);
  if (refusal !== undefined) {
    log(`REFUSED: ${refusal}`);
    return 2;
  }
  if (options.reference !== undefined && !existsSync(options.reference))
    throw new UsageError(`--reference ${options.reference} does not exist`);

  const pack = loadPack(options.prompts);
  const state = options.dryRun ? { assets: {}, batches: {} } : readState(options.out);
  let assets = select(pack, options);
  const downloaded = assets.filter((a) => downloadedFile(options.out, a.id) !== undefined);
  if (downloaded.length && options.resume) {
    assets = assets.filter((a) => downloadedFile(options.out, a.id) === undefined);
    log(`--resume: skipping ${downloaded.length} already downloaded`);
  } else if (downloaded.length && !options.overwrite && !options.dryRun) {
    log(
      `${downloaded.length} of these are already in ${options.out} (e.g. ${downloaded[0].id}). ` +
        "Pass --resume to skip them or --overwrite to make them again.",
    );
    return 1;
  }
  // Submitted earlier and still running or done but not yet downloaded: wait for those
  // rather than paying for them again; --overwrite means make them again regardless.
  let inFlight = options.dryRun || options.overwrite
    ? []
    : assets.filter((a) => state.assets[a.id]?.projectId && !["failed", "downloaded"].includes(state.assets[a.id].status));
  // A batch sent but never confirmed (the connection dropped, or the script stopped): it is
  // sent again with its own requestId, which Slopify answers with the queue it already made.
  const unconfirmed = Object.entries(state.batches).filter(([, b]) => !b.confirmed);
  const recovering = new Set(unconfirmed.flatMap(([, b]) => b.ids));
  // A POST an earlier run started but never saw answered: whether Slopify created the project is
  // checked against its project list (once --yes is given) before the asset is posted again.
  const held = options.dryRun ? [] : assets.filter((a) => state.assets[a.id]?.status === "posting");
  const toSubmit = assets.filter((a) => !inFlight.includes(a) && !recovering.has(a.id) && !held.includes(a));
  const limited = options.limit === undefined ? toSubmit : toSubmit.slice(0, options.limit);

  const problems = checkValues(limited);
  if (problems.length) {
    log(problems.join("\n"));
    return 1;
  }
  let batches = planBatches(limited, options.batchSize);
  const cost = estimate(limited.length, options);
  const plan = spendPlan(limited, options);
  const byClass = tally(limited, (a) => a.class);
  const byTier = tally(limited, (a) => a.tier ?? 0);
  log(`Slopify ${options.server}, ${options.provider} / ${options.model}${options.reference ? `, reference ${options.reference}` : ""}`);
  log(
    `${limited.length} images in ${batches.length} batch${batches.length === 1 ? "" : "es"} (${Object.entries(byClass)
      .map(([c, n]) => `${c} ${n}`)
      .join(", ") || "nothing"}; tier ${Object.entries(byTier)
      .map(([t, n]) => `${t}: ${n}`)
      .join(", ") || "none"})${inFlight.length ? `; ${inFlight.length} submitted earlier will be collected` : ""}${
      held.length ? `; ${held.length} with an unanswered earlier POST will be checked against Slopify's project list first` : ""
    }${
      recovering.size ? `; ${recovering.size} in ${unconfirmed.length} unconfirmed earlier batch(es) will be re-sent with their original requestId` : ""
    }`,
  );
  log(
    cost.total === undefined
      ? `Estimated cost: unknown. Slopify's catalogue has no fixed price for ${options.model}; pass --price-per-image to estimate.`
      : `Estimated cost: ${limited.length} × $${cost.each} = $${cost.total} (provider list price; check your account)`,
  );
  if (plan.each !== undefined && plan.images > 0)
    log(
      `Worst case: ${plan.worstCaseImages} image${plan.worstCaseImages === 1 ? "" : "s"} × $${plan.each} = $${plan.worstCaseCost}` +
        `${options.maxImages !== undefined ? ` (capped at --max-images ${options.maxImages})` : ""}` +
        `${options.review?.mode === "redo" && options.review.retries > 0 ? `, counting up to ${options.review.retries} reviewer remake(s) per image` : ""}` +
        `${options.maxSpend !== undefined ? `; --max-spend $${options.maxSpend}` : ""}`,
    );
  if (plan.refusal !== undefined) {
    log(`REFUSED: ${plan.refusal}`);
    log(options.dryRun ? "Dry run: nothing was sent." : "Nothing was sent.");
    return 2;
  }
  for (const batch of batches) log(`  batch: ${batch.length} × ${batch[0].template} ${batch[0].format} (${batch[0].id} …)`);

  if (options.dryRun) {
    const payloads = batches.map((batch) => ({
      method: "POST",
      path: "/api/projects/batch",
      body: batchBody(batch, options, { requestId: "00000000-0000-4000-8000-000000000000" }),
    }));
    io.out.write(
      `${JSON.stringify({ templates: Object.fromEntries([...new Set(limited.map((a) => a.template))].map((n) => [n, pack.templates[n]])), payloads }, null, 2)}\n`,
    );
    log("Dry run: nothing was sent.");
    return 0;
  }
  if (!options.yes) {
    log("Nothing sent. Re-run with --yes to submit (this spends money on your provider key).");
    return 0;
  }

  const api = client(options.server);
  const health = await api.get("/api/health");
  log(`Slopify ${health.version ?? "?"} is up`);
  // Every asset run belongs in a channel; without one Slopify files it under the default.
  if (!options.channel) throw new UsageError("--channel must name a Slopify channel (default DiceMaster Assets)");
  {
    const { channels = [] } = await api.get("/api/channels");
    const found = channels.find((ch) => ch.name === options.channel);
    if (!found) throw new Error(`Slopify has no channel named "${options.channel}"; create it in Channels or pass --channel`);
    options.channelId = found.id;
    log(`runs go to channel "${found.name}"`);
  }
  mkdirSync(options.out, { recursive: true });
  if (held.length > 0) {
    let settled;
    try {
      settled = await reconcileIntents(api, state, () => writeState(options.out, state), log);
    } catch (error) {
      if (!(error instanceof UnreadableListError)) throw error;
      log(`ERROR: ${error.message}`);
      return 1;
    }
    const byId = new Map(held.map((a) => [a.id, a]));
    inFlight = [...inFlight, ...settled.adopted.map((id) => byId.get(id))];
    limited.push(...settled.released.map((id) => byId.get(id)));
    batches = planBatches(limited, options.batchSize);
  }
  if (limited.length > 0 || unconfirmed.length > 0) {
    await checkModel(api, options, log);
    await ensureTemplates(
      api,
      pack,
      [...new Set([...limited, ...[...recovering].map((id) => pack.assets[id])].map((a) => a.template))],
      options,
      log,
    );
  }

  if (options.overwrite)
    for (const a of limited) {
      const old = downloadedFile(options.out, a.id);
      if (old === undefined) continue;
      const aside = `${options.out}-replaced`;
      mkdirSync(aside, { recursive: true });
      renameSync(old, join(aside, `${basename(old)}.${Date.now()}`));
    }

  const spent = guard(options, plan.each);
  let capped = false;
  const stopForCap = (what) => {
    capped = true;
    log(`STOPPED: ${spent.reason()}; ${what}. Collecting what was already submitted; run again with --resume to continue.`);
  };

  const context = { api, state, options, log, pack };
  const complete =
    options.parallel > 0 && unconfirmed.length === 0
      ? await submitParallel(context, { limited, inFlight, spent, stopForCap })
      : await submitBatches(context, { unconfirmed, batches, inFlight, spent, stopForCap });
  writeManifest(options.out, state, options, pack);
  const failed = Object.entries(state.assets).filter(([, r]) => r.status === "failed");
  log(`import.toml written to ${join(options.out, "import.toml")}`);
  if (failed.length) log(`${failed.length} failed; run again with --resume to retry them.`);
  return capped ? 3 : complete && failed.length === 0 ? 0 : 1;
}

const invoked = process.argv[1] !== undefined && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (invoked) {
  // exitCode, not exit(): a large --dry-run payload is still flushing to a pipe when main returns.
  main(process.argv.slice(2)).then(
    (code) => {
      process.exitCode = code;
    },
    (error) => {
      process.stderr.write(`${error instanceof UsageError || error instanceof SlopifyError ? "" : "error: "}${error.message}\n`);
      if (error instanceof UsageError) process.stderr.write("Run with --help for usage.\n");
      process.exitCode = 1;
    },
  );
}
