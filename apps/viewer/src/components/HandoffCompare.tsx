import { useState, type ReactNode } from "react";
import type { TektomancerClient } from "../api/client.ts";
import { handoffCrop } from "../geo/handoff.ts";
import type { ReliefGrid } from "../geo/relief.ts";

const SIDE = 256;

/** One square window of the comparison. */
function Pane({ children }: { children: ReactNode }) {
  return (
    <div className="handoff-pane" style={{ width: SIDE, height: SIDE }}>
      {children}
    </div>
  );
}

/** The cell as the World view draws it at the hand-off level: relief tiles clipped to the cell. */
function ReliefCell({ client, world, gx, gy }: { client: TektomancerClient; world: ReliefGrid; gx: number; gy: number }) {
  const crop = handoffCrop(world, gx, gy);
  const k = SIDE / crop.size;
  const t = world.tiles.tile_px;
  return (
    <Pane>
      {crop.tiles.map(({ x, y }) => (
        <img
          key={`${x},${y}`}
          alt=""
          src={client.reliefTileUrl(crop.z, x, y)}
          style={{ left: (x * t - crop.x0) * k, top: (y * t - crop.y0) * k, width: t * k, height: t * k }}
        />
      ))}
    </Pane>
  );
}

/**
 * Goal 49: the World view's relief at the switch-over zoom next to the
 * tactical map of the same cell, with a cross-fade between them.
 */
export function HandoffCompare({ client, world, gx, gy, worldGrade }: { client: TektomancerClient; world: ReliefGrid; gx: number; gy: number; worldGrade: boolean }) {
  const [mix, setMix] = useState(0.5);
  const tactical = client.tacticalCellPngUrl(gx, gy, { ppsq: 16, worldGrade });
  const z = handoffCrop(world, gx, gy).z;
  return (
    <section className="handoff" data-testid="handoff">
      <div className="handoff-row">
        <figure>
          <ReliefCell client={client} world={world} gx={gx} gy={gy} />
          <figcaption>world relief, z{z}</figcaption>
        </figure>
        <figure>
          <Pane>
            <ReliefCell client={client} world={world} gx={gx} gy={gy} />
            <img alt="" src={tactical} style={{ left: 0, top: 0, width: SIDE, height: SIDE, opacity: mix }} />
          </Pane>
          <figcaption>
            <input
              type="range"
              aria-label="cross-fade"
              min={0}
              max={1}
              step={0.05}
              value={mix}
              onChange={(e) => {
                setMix(Number(e.target.value));
              }}
            />{" "}
            cross-fade
          </figcaption>
        </figure>
        <figure>
          <Pane>
            <img alt="" src={tactical} style={{ left: 0, top: 0, width: SIDE, height: SIDE }} />
          </Pane>
          <figcaption>tactical{worldGrade ? " · world grade" : ""}</figcaption>
        </figure>
      </div>
    </section>
  );
}
