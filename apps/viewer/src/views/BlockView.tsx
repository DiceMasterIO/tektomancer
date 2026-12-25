import { useEffect, useMemo, useState } from "react";
import { describeError, type TektomancerClient } from "../api/client.ts";
import { sceneGrids, sceneSquare, type TacticalScene } from "../api/scene.ts";
import { parseRules, type RulesSidecarDto, type TacticalBlockDto } from "../api/tactical.ts";
import { CacheCorner } from "../components/CacheCorner.tsx";
import { Checkbox } from "../components/Checkbox.tsx";
import { DataRow } from "../components/DataRow.tsx";
import { EdgeArrows, type Walk } from "../components/EdgeArrows.tsx";
import { SquareInfo, SquareReadout } from "../components/SquareInfo.tsx";
import { TacticalMap, type MapSource, type SquareRef, type TileLoader } from "../components/TacticalMap.tsx";
import { tacticalPyramid } from "../geo/tacticalTiles.ts";
import { loadImageUrl, loadWhileLive } from "../hooks.ts";
import { useImageLog } from "../imageLog.ts";
import { COVER_COLOURS, pointerMarks, rulesOverlay, tokenMarks, waterFill, type RulesToggles } from "../render/tacticalOverlay.ts";

/** The `ppsq` of a block's images. */
export const RENDER_PPSQ = 64;

/** A tactical block on its map, with its rules, scene and tokens. */
export function BlockView({
  client,
  block,
  demo,
  cell,
  walk,
}: {
  client: TektomancerClient;
  block: TacticalBlockDto;
  demo: boolean;
  /** Set for server blocks: images come from the cell's own seamless tiles. */
  cell?: { gx: number; gy: number; overlays: boolean; grade: boolean };
  /** Set for server blocks: the edge arrows open the neighbouring cell. */
  walk?: Walk;
}) {
  const { layout } = block;
  const [toggles, setToggles] = useState<RulesToggles>({ difficult: true, water: true, cover: true });
  const [grid, setGrid] = useState(true);
  const [hover, setHover] = useState<SquareRef | null>(null);
  const [picked, setPicked] = useState<SquareRef | null>(null);
  const [image, setImage] = useState<{ url: string } | { error: string } | null>(null);
  const { log, record } = useImageLog();
  const [showTokens, setShowTokens] = useState(true);
  const [scene, setScene] = useState<TacticalScene | null>(null);
  const [prefetch, setPrefetch] = useState<string | null>(null);

  // Server blocks: warm the 8 neighbours in the background (goal 67), so
  // walking off an edge finds them cached. Fire and forget: nothing waits.
  useEffect(() => {
    if (!cell) return;
    return loadWhileLive(
      (signal) => client.tacticalPrefetch(cell.gx, cell.gy, { radius: 1, ppsq: RENDER_PPSQ, demo: cell.overlays }, { signal }),
      (r) => {
        const queued = r.cells.filter((c) => c.status !== "dropped").length;
        setPrefetch(`${queued}/${r.cells.length} neighbours prefetching`);
      },
      (e) => { setPrefetch(`prefetch: ${describeError(e)}`); },
    );
  }, [client, cell]);

  // Server blocks: the block's scene and its NPC tokens (A12, A13).
  useEffect(() => {
    if (!cell) return;
    return loadWhileLive((signal) => client.tacticalScene(cell.gx, cell.gy, { signal }, { demo: cell.overlays }), setScene, () => { setScene(null); });
  }, [client, cell]);

  const tokens = useMemo(() => scene?.tokens ?? [], [scene]);
  const grids = useMemo(() => (scene ? sceneGrids(scene.scene) : null), [scene]);
  const rules = useMemo((): { ok: RulesSidecarDto | null } | { error: string } => {
    try {
      return { ok: parseRules(block.rules, layout.width, layout.height) };
    } catch (e) {
      return { error: e instanceof Error ? e.message : String(e) };
    }
  }, [block.rules, layout.width, layout.height]);
  const sidecar = "ok" in rules ? rules.ok : null;

  // Server blocks: the cell's WebP tiles, rendered with an apron from the
  // neighbouring blocks so edges join (logic/11 §seam-art).
  const loadTile = useMemo<TileLoader | null>(
    () =>
      cell ? (z, x, y, signal) => client.tacticalCellTile(cell.gx, cell.gy, z, x, y, { ppsq: RENDER_PPSQ, demo: cell.overlays, worldGrade: cell.grade }, { signal }).then((img) => {
        record(img);
        return img;
      }) : null,
    [client, cell, record],
  );

  // Viewer-built demo blocks: render the layout, anchored at its origin.
  useEffect(() => {
    if (cell) return;
    return loadImageUrl(
      (signal) => client.renderLayout(layout, { ppsq: RENDER_PPSQ, origin: block.origin }, { signal }),
      (url, img) => {
        record(img);
        setImage({ url });
      },
      (e) => { setImage({ error: describeError(e) }); },
    );
  }, [client, layout, block.origin, record, cell]);

  const geometry = useMemo(() => tacticalPyramid(layout.width, layout.height, RENDER_PPSQ), [layout.width, layout.height]);
  const overlay = useMemo(
    () => [...(sidecar ? rulesOverlay(sidecar, toggles) : []), ...(showTokens ? tokenMarks(tokens) : [])],
    [sidecar, toggles, showTokens, tokens],
  );
  const shown = picked ?? hover;
  const marks = useMemo(() => pointerMarks(layout, shown, picked), [layout, shown, picked]);
  const rulesCell = shown && sidecar ? (sidecar.squares[shown.sy * layout.width + shown.sx] ?? null) : null;

  const toggle = (k: keyof RulesToggles) => (
    <Checkbox
      key={k}
      checked={toggles[k]}
      disabled={!sidecar}
      onChange={(on) => {
        setToggles((t) => ({ ...t, [k]: on }));
      }}
    >
      {k === "difficult" ? "difficult terrain (hatch)" : k === "water" ? "water depth" : "cover"}
    </Checkbox>
  );

  return (
    <div className="split grow" data-testid="block-view">
      <div className="map-wrap">
        <TacticalMap
          width={layout.width}
          height={layout.height}
          geometry={geometry}
          source={
            loadTile && cell
              ? ({ kind: "tiles", key: `cell ${cell.gx},${cell.gy},${cell.overlays ? 1 : 0},${cell.grade ? 1 : 0}`, load: loadTile } satisfies MapSource)
              : image && "url" in image
                ? { kind: "image", key: image.url, url: image.url }
                : { kind: "none" }
          }
          grid={grid}
          overlay={overlay}
          marks={marks}
          onHover={setHover}
          onClick={setPicked}
        />
        <SquareReadout hover={hover} hint="hover for square data · click to pin" />
        {walk && <EdgeArrows walk={walk} at={cell ?? null} />}
        <CacheCorner log={log} source={cell ? "cell tiles" : "POST /render"} />
        <div className="map-tools">
          <Checkbox checked={grid} onChange={setGrid}>
            5-ft grid
          </Checkbox>
          {toggle("difficult")}
          {toggle("water")}
          {toggle("cover")}
          <Checkbox
            title="GET /v1/tactical/cell/{gx}/{gy}/scene: notables at work (red) or at home (blue)"
            name="NPC tokens"
            checked={showTokens}
            onChange={setShowTokens}
          >
            NPC tokens ({tokens.length})
          </Checkbox>
          <span className="legend">
            <span className="swatch">
              <i style={{ background: waterFill(2) ?? undefined }} /> wading
            </span>
            <span className="swatch">
              <i style={{ background: waterFill(6) ?? undefined }} /> swimming
            </span>
            {(["half", "three_quarters", "total"] as const).map((c) => (
              <span className="swatch" key={c}>
                <i style={{ borderColor: COVER_COLOURS[c], borderWidth: 2 }} /> {c.replace("_", "-")}
              </span>
            ))}
          </span>
          {prefetch && (
            <span className="muted small" data-testid="prefetch-status">
              {prefetch}
            </span>
          )}
          {!sidecar && "ok" in rules && <span className="muted">this block has no rules sidecar</span>}
          {"error" in rules && <span className="error">{rules.error}</span>}
          {image && "error" in image && <span className="error">render: {image.error}</span>}
        </div>
      </div>
      <aside className="inspector" aria-label="Block data">
        <h2>
          {demo ? "Demo block" : "Block"} · {layout.name}
        </h2>
        <dl>
          <DataRow term="Origin (squares)">
            {block.origin[0]}, {block.origin[1]}
          </DataRow>
          <DataRow term="Render seed">{block.render_seed}</DataRow>
          <DataRow term="Rules">
            {block.rules ? `format ${block.rules.format_version}, ${block.rules.edges.length} edge rules` : "none"}
          </DataRow>
          <DataRow term="Size">
            {layout.width}×{layout.height} squares
          </DataRow>
          {Object.entries(block.meta).map(([k, v]) => (
            <DataRow key={k} term={<>meta.{k}</>}>
              {v}
            </DataRow>
          ))}
        </dl>
        {shown ? (
          <SquareInfo layout={layout} at={shown} pinned={picked !== null} rules={sidecar ? rulesCell : null} scene={grids ? sceneSquare(grids, shown.sx, shown.sy) : null} />
        ) : (
          <p className="muted">Hover or click a square.</p>
        )}
      </aside>
    </div>
  );
}

