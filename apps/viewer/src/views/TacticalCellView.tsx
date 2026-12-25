import { useEffect, useState } from "react";
import { describeError, type TektomancerClient } from "../api/client.ts";
import type { TacticalBlockDto } from "../api/tactical.ts";
import { CellLookToggles } from "../components/CellLookToggles.tsx";
import { Checkbox } from "../components/Checkbox.tsx";
import type { Walk } from "../components/EdgeArrows.tsx";
import { HandoffCompare } from "../components/HandoffCompare.tsx";
import { cellFromHash, cellHash, demoFromHash, gradeFromHash, neighbour, type CellExtent, type Direction } from "../geo/cellWalk.ts";
import type { ReliefGrid } from "../geo/relief.ts";
import { useAsync } from "../hooks.ts";
import { BlockView, RENDER_PPSQ } from "./BlockView.tsx";
import { NotYetPanel } from "./NotYetPanel.tsx";

/** The "cell" tab: `/v1/tactical/cell/{gx}/{gy}`, its 501 state, and the Block view. */
export function TacticalCellView({ client, world = null }: { client: TektomancerClient; world?: (CellExtent & Partial<ReliefGrid>) | null }) {
  const [cell, setCell] = useState(cellFromHash);
  const [overlays, setOverlays] = useState(demoFromHash);
  const [grade, setGrade] = useState(gradeFromHash);
  const [handoff, setHandoff] = useState(false);
  const relief = world && world.tiles && world.areas_wide !== undefined ? (world as ReliefGrid) : null;
  const [draft, setDraft] = useState(() => ({ gx: String(cell?.gx ?? 512), gy: String(cell?.gy ?? 1036) }));

  useEffect(() => {
    const onHash = () => {
      const c = cellFromHash();
      setGrade(gradeFromHash());
      if (c) {
        setCell(c);
        setDraft({ gx: String(c.gx), gy: String(c.gy) });
      }
    };
    window.addEventListener("hashchange", onHash);
    return () => {
      window.removeEventListener("hashchange", onHash);
    };
  }, []);

  const go = () => {
    const gx = Number(draft.gx);
    const gy = Number(draft.gy);
    if (!Number.isInteger(gx) || !Number.isInteger(gy) || gx < 0 || gy < 0) return;
    window.location.hash = cellHash({ gx, gy }, overlays, grade);
    setCell({ gx, gy });
  };

  // Walking off an edge opens the neighbour, which joins this cell seamlessly
  // (its image is rendered with an apron) and was prefetched when this one opened.
  const walk = (dir: Direction) => {
    const next = cell ? neighbour(cell, dir, world) : null;
    if (!next) return;
    window.location.hash = cellHash(next, overlays, grade);
    setCell(next);
    setDraft({ gx: String(next.gx), gy: String(next.gy) });
  };

  return (
    <div className="cell-view">
      <form
        className="toolbar cell-form"
        onSubmit={(e) => {
          e.preventDefault();
          go();
        }}
      >
        <strong>Tactical block at cell</strong>
        <label>
          gx{" "}
          <input
            aria-label="gx"
            inputMode="numeric"
            value={draft.gx}
            onChange={(e) => {
              setDraft((d) => ({ ...d, gx: e.target.value }));
            }}
          />
        </label>
        <label>
          gy{" "}
          <input
            aria-label="gy"
            inputMode="numeric"
            value={draft.gy}
            onChange={(e) => {
              setDraft((d) => ({ ...d, gy: e.target.value }));
            }}
          />
        </label>
        <Checkbox
          title="?demo_overlays=1: the synthetic ways, fields and town samples, composed onto the refined terrain until settlement data is integrated"
          name="demo overlays"
          checked={overlays}
          onChange={setOverlays}
        >
          demo overlays
        </Checkbox>
        <CellLookToggles grade={grade} onGrade={setGrade} handoff={handoff} onHandoff={setHandoff} canHandoff={relief !== null} />
        <button type="submit">Load</button>
        <span className="muted small">
          or pick a cell in the World view and use “Open tactical map here”. <code>GET /v1/tactical/cell/&#123;gx&#125;/&#123;gy&#125;</code>
        </span>
      </form>
      {cell && handoff && relief && <HandoffCompare client={client} world={relief} gx={cell.gx} gy={cell.gy} worldGrade={grade} />}
      {cell ? (
        <CellResult
          key={`${cell.gx},${cell.gy},${overlays ? 1 : 0},${grade ? 1 : 0}`}
          client={client}
          gx={cell.gx}
          gy={cell.gy}
          overlays={overlays}
          grade={grade}
          walk={{ onWalk: walk, can: (d) => neighbour(cell, d, world) !== null }}
        />
      ) : (
        <p className="notice">Enter a global cell.</p>
      )}
    </div>
  );
}

function CellResult({
  client,
  gx,
  gy,
  overlays,
  grade,
  walk,
}: {
  client: TektomancerClient;
  gx: number;
  gy: number;
  overlays: boolean;
  grade: boolean;
  walk: Walk;
}) {
  const res = useAsync((signal) => client.tacticalCell(gx, gy, { signal }, { ppsq: RENDER_PPSQ, demo: overlays }), [client, gx, gy, overlays]);
  const [demo, setDemo] = useState<TacticalBlockDto | null>(null);

  if (res.state === "loading") return <p className="notice">Loading /v1/tactical/cell/{gx}/{gy}…</p>;
  if (res.state === "error") {
    return (
      <div className="notice error" data-testid="cell-error">
        <h2>
          Cell {gx}, {gy}
        </h2>
        <p>{describeError(res.error)}</p>
      </div>
    );
  }
  if (res.value.kind === "block") return <BlockView client={client} block={res.value.block} demo={false} cell={{ gx, gy, overlays, grade }} walk={walk} />;
  if (demo) {
    return (
      <>
        <p className="banner warn-banner">
          Demo block built in the browser from the <code>{demo.meta["from_layout"]}</code> layout: not world data. The server still answers 501 for
          this cell.{" "}
          <button
            type="button"
            onClick={() => {
              setDemo(null);
            }}
          >
            Back
          </button>
        </p>
        <BlockView client={client} block={demo} demo />
      </>
    );
  }
  return <NotYetPanel client={client} gx={gx} gy={gy} notYet={res.value.notYet} onDemo={setDemo} />;
}
