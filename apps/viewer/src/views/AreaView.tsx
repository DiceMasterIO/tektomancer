import { useEffect, useRef, useState } from "react";
import type { AreaLakes, AreaRivers, CellSample, WorldInfo } from "@tektomancer";
import { BIN_LEGEND, type BinAreaColumns } from "../api/areaBin.ts";
import { describeError, type TektomancerClient } from "../api/client.ts";
import { Checkbox } from "../components/Checkbox.tsx";
import { LegendBar } from "../components/LegendBar.tsx";
import { areaToCell, areasHigh, areasWide } from "../geo/coords.ts";
import { hashQuery } from "../hash.ts";
import { useAsync } from "../hooks.ts";
import { FIELDS, paintField, type FieldName, type Legend } from "../render/heatmap.ts";
import { paintLakes, paintRivers } from "../render/water.ts";
import { CellInspector } from "./CellInspector.tsx";

interface AreaData {
  cells: BinAreaColumns;
  rivers: AreaRivers;
  lakes: AreaLakes;
}

/** Overlay resolution per cell, so river lines stay crisp when the canvas is scaled up. */
const OVERLAY_SCALE = 3;

function areaFromHash(world: WorldInfo): { ax: number; ay: number } {
  const q = hashQuery();
  const clamp = (v: string | null, max: number) => {
    const n = Number(v);
    return Number.isInteger(n) && n >= 0 && n < max ? n : 0;
  };
  return { ax: clamp(q.get("ax"), areasWide(world)), ay: clamp(q.get("ay"), areasHigh(world)) };
}

export function AreaView({ client, world }: { client: TektomancerClient; world: WorldInfo }) {
  const [{ ax, ay }, setAreaState] = useState(() => areaFromHash(world));
  const [field, setField] = useState<FieldName>("height_m");
  const [showRivers, setShowRivers] = useState(true);
  const [showLakes, setShowLakes] = useState(true);
  const [hover, setHover] = useState<{ cx: number; cy: number } | null>(null);
  const [inspect, setInspect] = useState<CellSample | null>(null);
  const [legend, setLegend] = useState<Legend | null>(null);
  const base = useRef<HTMLCanvasElement>(null);
  const overlay = useRef<HTMLCanvasElement>(null);

  const data = useAsync<AreaData>(
    async (signal) => {
      const [cells, rivers, lakes] = await Promise.all([
        client.areaCellsBin(ax, ay, { signal }),
        client.areaRivers(ax, ay, { signal }),
        client.areaLakes(ax, ay, { signal }),
      ]);
      return { cells, rivers, lakes };
    },
    [client, ax, ay],
  );

  const setArea = (next: { ax: number; ay: number }) => {
    setAreaState(next);
    setInspect(null);
    window.history.replaceState(null, "", `#/area?ax=${next.ax}&ay=${next.ay}`);
  };

  // Heatmap.
  useEffect(() => {
    const canvas = base.current;
    if (data.state !== "ok" || !canvas) return;
    const { cells } = data.value;
    canvas.width = cells.width;
    canvas.height = cells.height;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const img = ctx.createImageData(cells.width, cells.height);
    setLegend(paintField(cells, field, BIN_LEGEND.cover, img.data));
    ctx.putImageData(img, 0, 0);
  }, [data, field]);

  // Rivers and lakes.
  useEffect(() => {
    const canvas = overlay.current;
    if (data.state !== "ok" || !canvas) return;
    const { cells, rivers, lakes } = data.value;
    const s = OVERLAY_SCALE;
    canvas.width = cells.width * s;
    canvas.height = cells.height * s;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    const at = { gx0: cells.gx0, gy0: cells.gy0, scale: s };
    if (showLakes) paintLakes(ctx, lakes, at);
    if (showRivers) paintRivers(ctx, rivers, at);
  }, [data, showRivers, showLakes]);

  const cellAt = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const cx = Math.floor(((e.clientX - r.left) / r.width) * world.area_cells);
    const cy = Math.floor(((e.clientY - r.top) / r.height) * world.area_cells);
    return cx >= 0 && cy >= 0 && cx < world.area_cells && cy < world.area_cells ? { cx, cy } : null;
  };

  const hoverValue = (() => {
    if (!hover || data.state !== "ok") return null;
    const { cells } = data.value;
    const i = hover.cy * cells.width + hover.cx;
    const v = cells.columns[field]?.[i];
    const t = cells.columns.terrain?.[i];
    const terrain = t === undefined ? "" : (BIN_LEGEND.terrain[t] ?? "");
    if (v === undefined) return terrain;
    if (field === "cover") return `${BIN_LEGEND.cover[v] ?? "?"} (${terrain})`;
    const f = FIELDS[field];
    return `${f.label} ${Number.isFinite(v) ? v.toFixed(field === "height_m" ? 1 : 2) : "n/a"} ${f.unit} (${terrain})`;
  })();

  const g = hover ? areaToCell(world, ax, ay, hover.cx, hover.cy) : null;
  const areas = Array.from({ length: areasHigh(world) }, (_, y) => Array.from({ length: areasWide(world) }, (_, x) => ({ x, y }))).flat();

  return (
    <div className="split">
      <div className="area-main">
        <div className="toolbar">
          <div className="area-picker" aria-label="Area picker" style={{ gridTemplateColumns: `repeat(${areasWide(world)}, 1.6rem)` }}>
            {areas.map(({ x, y }) => (
              <button
                key={`${x},${y}`}
                type="button"
                className={x === ax && y === ay ? "active" : ""}
                title={`area ${x},${y}`}
                onClick={() => {
                  setArea({ ax: x, ay: y });
                }}
              >
                {x},{y}
              </button>
            ))}
          </div>
          <label>
            Area{" "}
            <select
              value={`${ax},${ay}`}
              onChange={(e) => {
                const [x, y] = e.target.value.split(",").map(Number);
                setArea({ ax: x ?? 0, ay: y ?? 0 });
              }}
              data-testid="area-select"
            >
              {areas.map(({ x, y }) => (
                <option key={`${x},${y}`} value={`${x},${y}`}>
                  {x},{y}
                </option>
              ))}
            </select>
          </label>
          <label>
            Field{" "}
            <select
              value={field}
              onChange={(e) => {
                setField(e.target.value as FieldName);
              }}
              data-testid="field-select"
            >
              {(Object.keys(FIELDS) as FieldName[]).map((f) => (
                <option key={f} value={f}>
                  {FIELDS[f].label}
                </option>
              ))}
            </select>
          </label>
          <Checkbox checked={showRivers} onChange={setShowRivers}>
            rivers
          </Checkbox>
          <Checkbox checked={showLakes} onChange={setShowLakes}>
            lakes
          </Checkbox>
          {data.state === "ok" && (
            <span className="muted">
              {data.value.rivers.rivers.length} river segments · {data.value.lakes.lakes.length} lakes
            </span>
          )}
        </div>
        {data.state === "loading" && <p className="notice">Loading area {ax},{ay} (binary columns, rivers, lakes)…</p>}
        {data.state === "error" && <p className="notice error">{describeError(data.error)}</p>}
        <div className="area-stage" style={{ display: data.state === "ok" ? undefined : "none" }}>
          <canvas ref={base} className="heat" />
          <canvas
            ref={overlay}
            className="heat overlay"
            data-testid="area-canvas"
            onMouseMove={(e) => {
              setHover(cellAt(e));
            }}
            onMouseLeave={() => {
              setHover(null);
            }}
            onClick={(e) => {
              const c = cellAt(e);
              if (!c) return;
              const { gx, gy } = areaToCell(world, ax, ay, c.cx, c.cy);
              client.cell(gx, gy).then(setInspect, (err: unknown) => {
                window.alert(describeError(err));
              });
            }}
          />
        </div>
        <div className="readout static" data-testid="area-readout">
          {hover && g ? (
            <>
              local <b>{hover.cx}, {hover.cy}</b> · global {g.gx}, {g.gy} · {hoverValue}
            </>
          ) : (
            <span className="muted">hover for values · click a cell to inspect it</span>
          )}
        </div>
        {legend && <LegendBar legend={legend} field={field} />}
      </div>
      {inspect && (
        <CellInspector
          cell={inspect}
          onClose={() => {
            setInspect(null);
          }}
        />
      )}
    </div>
  );
}
