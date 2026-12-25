// Which assets a run makes, and the request bodies it posts for them. Node 26, standard library only.

import { randomUUID } from "node:crypto";
import { basename } from "node:path";
import { globMatcher } from "./lib.mjs";
import { UsageError, valueMax } from "./options.mjs";

// The Library review prompt each reviewed run names; generate.mjs holds its text.
export const reviewPromptName = "tektomancer-asset-review";

// The assets to make, in prompts.json order.
export function select(pack, options) {
  const match = options.only === undefined ? () => true : globMatcher(options.only);
  const classes = options.classes;
  if (classes !== undefined) {
    const known = new Set(Object.keys(pack.classes));
    const unknown = classes.filter((c) => !known.has(c));
    if (unknown.length) throw new UsageError(`unknown --class ${unknown.join(", ")}; known: ${[...known].join(", ")}`);
  }
  const tiers = options.tiers;
  return Object.entries(pack.assets)
    .filter(
      ([id, asset]) =>
        (classes === undefined || classes.includes(asset.class)) &&
        (tiers === undefined || tiers.includes(asset.tier ?? 0)) &&
        match(id),
    )
    .map(([id, asset]) => ({ id, ...asset }));
}

// One Slopify batch per Library prompt and frame, at most `size` items each: a batch is one
// draft, and the draft names the prompt and the aspect.
export function planBatches(assets, size) {
  const groups = new Map();
  for (const asset of assets) {
    const key = `${asset.template}|${asset.format}`;
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(asset);
  }
  const batches = [];
  for (const members of groups.values()) {
    for (let at = 0; at < members.length; at += size) batches.push(members.slice(at, at + size));
  }
  return batches;
}

// The body of POST /api/projects/batch: a run draft with every stage but Images off (Article
// Off makes an image-only run), one Library image prompt drawn once, and one item per asset
// whose keyword values fill that prompt.
export function batchBody(batch, options, { requestId = randomUUID(), referenceId } = {}) {
  const { template, format } = batch[0];
  const draft = {
    title: `Tektomancer art: ${template} ${format}`,
    format,
    sources: {
      research: "off",
      article: "off",
      audio: "off",
      images: "generate",
      thumbnail: "off",
      video: "off",
      document: "off",
    },
    images: {
      provider: options.provider,
      model: options.model,
      ...(options.thinking ? { thinking: options.thinking } : {}),
    },
    ...(options.channelId ? { channelId: options.channelId } : {}),
    ...(options.review
      ? {
          reviews: {
            provider: options.review.provider,
            model: options.review.model,
            ...(options.review.thinking ? { thinking: options.review.thinking } : {}),
            retries: options.review.retries,
            stages: { images: { mode: options.review.mode, prompt: reviewPromptName } },
          },
        }
      : {}),
    imagePrompts: [{ name: template, number: 1 }],
    values: {},
    provided: {},
    silenceGapSeconds: 0,
  };
  if (options.reference !== undefined) {
    draft.reference = { source: "provide", thumbnail: false };
    draft.provided = { reference: referenceId ?? `<staged id of ${basename(options.reference)}>` };
  }
  return {
    requestId,
    draft,
    items: batch.map((asset) => ({ title: asset.id, values: { ...asset.values } })),
  };
}

// One asset as its own project. Slopify runs batch items one at a time (`pumpQueue`), while a
// project posted on its own starts at once, limited only by the provider's concurrency.
export function projectBody(asset, options, extra) {
  const { draft } = batchBody([asset], options, extra);
  return { ...draft, title: asset.id, values: { ...asset.values } };
}

export function checkValues(assets) {
  const problems = [];
  for (const asset of assets)
    for (const [name, value] of Object.entries(asset.values))
      if (value.length > valueMax || /[\n\r]/.test(value))
        problems.push(`${asset.id}: keyword ${name} must be one line of at most ${valueMax} characters`);
  return problems;
}
