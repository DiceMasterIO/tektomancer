// generate.mjs's command line: its defaults, its usage text and the checks on what was asked
// for. Node 26, standard library only.

import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const here = dirname(fileURLToPath(import.meta.url));

export const defaults = {
  server: process.env.SLOPIFY_URL ?? "http://127.0.0.1:6969",
  provider: "openai-image",
  model: "gpt-image-2",
  out: "out/art-gen/raw",
  batchSize: 50,
  poll: 10,
  timeout: 360,
  licence: "LicenseRef-AI-generated",
  libraryName: "tektomancer-ai",
  libraryVersion: "0.1.0",
  reviewer: "claude-code",
  reviewerModel: "opus",
  reviewRetries: 2,
  parallel: 5,
};

// Slopify's provider ids for image models, and friendlier spellings.
const providerAliases = {
  openai: "openai-image",
  google: "google-image",
  gemini: "google-image",
  codex: "codex-image",
};
export const imageProviders = ["openai-image", "google-image", "fal", "replicate", "codex-image"];

// Slopify's admission limits (`edge/http/planning.ts`, `slices/admission/rules.ts`).
const batchMax = 50;
export const valueMax = 200;

export const usage = `Usage: node tools/art-gen/generate.mjs [options]

Selection
  --class LIST          ground, water, wall, prop, vegetation, effect (comma-separated)
  --tier LIST           generation tiers, e.g. 1 or 1,2 (see plan.md); 0 is the first 225
  --only GLOB           asset ids, e.g. "ground.grass.*" or "wall.stone.*,prop.barrel"
  --limit N             at most N assets (after the other filters)
  --resume              skip assets already downloaded to --out
  --overwrite           regenerate assets already downloaded (the old file moves to <out>/../<out>-replaced/)

Generation
  --provider ID         ${imageProviders.join(", ")} (aliases: openai, google, codex); default ${defaults.provider}
  --model ID            default ${defaults.model}
  --reference FILE      a style reference, sent as Slopify's establishing image
  --parallel N          keep N assets generating at once, each posted as its own project;
                        default ${defaults.parallel}. 0 sends Slopify batches instead, which run one at a time
  --batch-size N        assets per Slopify batch (with --parallel 0), at most ${batchMax}; default ${defaults.batchSize}
  --price-per-image USD for the estimate when Slopify's catalogue has no price
  --max-images N        hard ceiling on images submitted this run (counts re-sent and re-posted ones);
                        stops with exit 3 when the next one would exceed it
  --max-spend USD       ceiling on images x price x (1 + reviewer remakes); refuses to start (exit 2)
                        when the worst case is over it. Default: $ART_GEN_MAX_SPEND if set

Review (on by default: a failed image is made again)
  --no-review           turn the image reviewer off
  --review-mode MODE    redo (default) or flag
  --reviewer ID         claude-code (default) or codex
  --reviewer-model ID   default ${defaults.reviewerModel}
  --reviewer-thinking L the reviewer's effort, e.g. high
  --review-retries N    remakes per image, 0 to 5; default ${defaults.reviewRetries}

Output
  --out DIR             default ${defaults.out}
  --licence SPDX        the [library] licence in import.toml; default ${defaults.licence}

Slopify
  --server URL          default ${defaults.server} (or SLOPIFY_URL)
  --update-templates    overwrite Library prompts tektomancer-* whose text differs from prompts.json
  --poll SECONDS        default ${defaults.poll}
  --timeout MINUTES     give up waiting after this long; default ${defaults.timeout}

Safety
  --dry-run             print the batch payloads as JSON on stdout; contacts nothing
  --yes                 actually submit (costs money on your provider keys); with a price unknown to
                        Slopify it needs --max-images or --price-per-image
  --prompts FILE        default tools/art-gen/prompts.json
`;

// Slopify reviews pictures only with a CLI agent that can look at them.
const reviewers = ["claude-code", "codex"];
function reviewerProvider(id) {
  if (!reviewers.includes(id)) throw new UsageError(`--reviewer must be ${reviewers.join(" or ")}; got "${id}"`);
  return id;
}
function reviewMode(mode) {
  if (mode !== "redo" && mode !== "flag") throw new UsageError(`--review-mode must be redo or flag; got "${mode}"`);
  return mode;
}

function maxSpend(flag, env) {
  const raw = flag ?? (env.ART_GEN_MAX_SPEND === "" ? undefined : env.ART_GEN_MAX_SPEND);
  if (raw === undefined) return undefined;
  const n = Number(raw);
  if (!Number.isFinite(n) || n < 0)
    throw new UsageError(`${flag === undefined ? "ART_GEN_MAX_SPEND" : "--max-spend"} must be a number of dollars, 0 or more; got "${raw}"`);
  return n;
}

export function parseOptions(argv, env = process.env) {
  const { values } = parseArgs({
    args: argv,
    options: {
      class: { type: "string" },
      tier: { type: "string" },
      only: { type: "string" },
      limit: { type: "string" },
      resume: { type: "boolean", default: false },
      overwrite: { type: "boolean", default: false },
      provider: { type: "string", default: defaults.provider },
      model: { type: "string", default: defaults.model },
      thinking: { type: "string" },
      "no-review": { type: "boolean", default: false },
      "review-mode": { type: "string", default: "redo" },
      reviewer: { type: "string", default: defaults.reviewer },
      "reviewer-model": { type: "string", default: defaults.reviewerModel },
      "reviewer-thinking": { type: "string" },
      "review-retries": { type: "string", default: String(defaults.reviewRetries) },
      channel: { type: "string", default: "DiceMaster Assets" },
      reference: { type: "string" },
      "batch-size": { type: "string", default: String(defaults.batchSize) },
      parallel: { type: "string", default: String(defaults.parallel) },
      "price-per-image": { type: "string" },
      "max-images": { type: "string" },
      "max-spend": { type: "string" },
      out: { type: "string", default: defaults.out },
      licence: { type: "string", default: defaults.licence },
      server: { type: "string", default: defaults.server },
      "update-templates": { type: "boolean", default: false },
      poll: { type: "string", default: String(defaults.poll) },
      timeout: { type: "string", default: String(defaults.timeout) },
      "dry-run": { type: "boolean", default: false },
      yes: { type: "boolean", default: false },
      prompts: { type: "string", default: join(here, "prompts.json") },
      help: { type: "boolean", short: "h", default: false },
    },
    strict: true,
  });
  const number = (name, min, max) => {
    const raw = values[name];
    const n = Number(raw);
    if (!Number.isFinite(n) || n < min || (max !== undefined && n > max))
      throw new UsageError(`--${name} must be a number from ${min}${max === undefined ? "" : ` to ${max}`}`);
    return n;
  };
  const provider = providerAliases[values.provider] ?? values.provider;
  return {
    classes: values.class?.split(",").map((c) => c.trim()).filter(Boolean),
    tiers: values.tier?.split(",").map((t) => {
      const n = Number(t.trim());
      if (!Number.isInteger(n) || n < 0) throw new UsageError(`--tier takes tier numbers such as 1 or 1,2; got "${values.tier}"`);
      return n;
    }),
    only: values.only,
    limit: values.limit === undefined ? undefined : Math.floor(number("limit", 1)),
    resume: values.resume,
    overwrite: values.overwrite,
    provider,
    model: values.model,
    thinking: values.thinking,
    review: values["no-review"]
      ? undefined
      : {
          provider: reviewerProvider(values.reviewer),
          model: values["reviewer-model"],
          thinking: values["reviewer-thinking"],
          mode: reviewMode(values["review-mode"]),
          retries: Math.floor(number("review-retries", 0, 5)),
        },
    channel: values.channel,
    reference: values.reference,
    batchSize: Math.floor(number("batch-size", 1, batchMax)),
    parallel: Math.floor(number("parallel", 0, 20)),
    pricePerImage: values["price-per-image"] === undefined ? undefined : number("price-per-image", 0),
    maxImages: values["max-images"] === undefined ? undefined : Math.floor(number("max-images", 0)),
    maxSpend: maxSpend(values["max-spend"], env),
    out: resolve(values.out),
    licence: values.licence,
    server: values.server.replace(/\/+$/, ""),
    updateTemplates: values["update-templates"],
    poll: number("poll", 1),
    timeout: number("timeout", 1),
    dryRun: values["dry-run"],
    yes: values.yes,
    prompts: values.prompts,
    help: values.help,
  };
}

export class UsageError extends Error {}

// FLUX.1 [dev] and its derivatives ship under a non-commercial licence; their outputs are not
// safe for a library that may be redistributed or sold.
export function licenceProblem(provider, model) {
  if (/flux[^/]*dev|flux.*[-_./]dev\b/i.test(model))
    return (
      `${model} is a FLUX.1 [dev]-family model, released under the non-commercial FLUX.1 [dev] ` +
      "licence. Its outputs are not safe for Tektomancer's art library. Pick a commercially usable model " +
      "instead, e.g. --provider openai-image --model gpt-image-2, --provider google-image " +
      "--model gemini-3.1-flash-image, or --provider replicate --model black-forest-labs/flux-1.1-pro."
    );
  if (!imageProviders.includes(provider))
    return `Unknown image provider "${provider}". Slopify's image providers are ${imageProviders.join(", ")}.`;
  return undefined;
}

