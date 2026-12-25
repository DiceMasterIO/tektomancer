// What a run keeps in --out: the state file and import.toml. Node 26, standard library only.

import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { defaults } from "./options.mjs";

// import.toml

function tomlString(text) {
  return `"${String(text)
    .replace(/\\/g, "\\\\")
    .replace(/"/g, '\\"')
    .replace(/\n/g, "\\n")
    .replace(/\r/g, "\\r")
    .replace(/\t/g, "\\t")
    .replace(/[\u0000-\u001f\u007f]/g, (ch) => `\\u${ch.charCodeAt(0).toString(16).padStart(4, "0")}`)}"`;
}

export function importToml(records, options) {
  const models = [...new Set(records.map((r) => r.model))];
  const lines = [
    "# Written by tools/art-gen/generate.mjs; rewritten on every run.",
    "# Use with: tektomancer tactical import <this folder> --out assets/tactical/ai --manifest <this file>",
    "",
    "[library]",
    `name = ${tomlString(defaults.libraryName)}`,
    `version = ${tomlString(defaults.libraryVersion)}`,
    `licence = ${tomlString(options.licence)}`,
    `tool = ${tomlString("Slopify")}`,
  ];
  if (models.length === 1) lines.push(`model = ${tomlString(models[0])}`);
  lines.push(`author = ${tomlString("tools/art-gen")}`);
  for (const r of records) {
    lines.push(
      "",
      `# Slopify project ${r.projectId}, Library prompt ${r.template}, ${r.at}`,
      "[[asset]]",
      `file = ${tomlString(r.file)}`,
      `prompt = ${tomlString(r.prompt)}`,
      `tool = ${tomlString(`Slopify (${r.provider})`)}`,
      `model = ${tomlString(r.model)}`,
      `footprint = [${r.footprint.join(", ")}]`,
    );
    if (r.structured) lines.push("structured = true");
    if (r.meta?.alpha) lines.push(`alpha = ${tomlString(r.meta.alpha)}`);
    const m = r.meta;
    if (m !== undefined) {
      if (m.layer) lines.push(`layer = ${tomlString(m.layer)}`);
      if (Number.isInteger(m.height_ft)) lines.push(`height_ft = ${m.height_ft}`);
      if (m.cover) lines.push(`cover = ${tomlString(m.cover)}`);
      for (const flag of ["blocks_sight", "blocks_movement", "difficult_terrain"])
        if (typeof m[flag] === "boolean") lines.push(`${flag} = ${m[flag]}`);
      if (m.tags) {
        const list = (values) => `[${values.map(tomlString).join(", ")}]`;
        const fields = ["biome", "culture", "wealth", "function", "free"].map((k) => `${k} = ${list(m.tags[k] ?? [])}`);
        lines.push(`tags = { ${fields.join(", ")} }`);
      }
    }
  }
  return `${lines.join("\n")}\n`;
}
// ---------------------------------------------------------------------------------------------
// State: what was submitted, so a crash or Ctrl-C never pays for the same image twice.

function stateFile(out) {
  return join(out, ".art-gen-state.json");
}
export function readState(out) {
  const path = stateFile(out);
  return existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : { assets: {}, batches: {} };
}
export function writeState(out, state) {
  mkdirSync(out, { recursive: true });
  const path = stateFile(out);
  writeFileSync(`${path}.tmp`, `${JSON.stringify(state, null, 2)}\n`);
  renameSync(`${path}.tmp`, path);
}

// The catalogue metadata (layer, height, cover, blocking, tags) comes from prompts.json at write
// time, so a manifest rewritten after a prompts.json update carries the current metadata.
export function writeManifest(out, state, options, pack) {
  const records = Object.entries(state.assets)
    .filter(([, r]) => r.file !== undefined && existsSync(join(out, r.file)))
    .map(([id, r]) => ({ ...r, meta: pack?.assets[id] }))
    .sort((a, b) => a.file.localeCompare(b.file));
  writeFileSync(join(out, "import.toml"), importToml(records, options));
}
