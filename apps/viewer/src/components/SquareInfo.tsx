import type { SceneSquare } from "../api/scene.ts";
import { squareAt, wallsAround, type RulesCellDto, type TacticalLayoutDto } from "../api/tactical.ts";
import { COMPASS } from "../format.ts";
import { SQUARE_FT, squareLabel } from "../geo/coords.ts";
import { DataRow } from "./DataRow.tsx";
import type { SquareRef } from "./TacticalMap.tsx";

const SIDE_NAMES = { N: "north", E: "east", S: "south", W: "west" } as const;

/** A rules flag, or a dash when the sidecar does not set it. */
function flag(value: boolean | undefined): string {
  return value === undefined ? "—" : String(value);
}

function depth(ft: number): string {
  if (ft <= 0) return "dry";
  return `${ft} ft${ft >= 5 ? " (swimming)" : " (wading)"}`;
}

/** Ground, elevation, water depth and edge walls of one square, plus its rules and scene data when given. */
export function SquareInfo({
  layout,
  at,
  pinned,
  rules,
  scene,
}: {
  layout: TacticalLayoutDto;
  at: SquareRef;
  pinned: boolean;
  rules?: RulesCellDto | null;
  scene?: SceneSquare | null;
}) {
  const sq = squareAt(layout, at.sx, at.sy);
  if (!sq) return null;
  const walls = wallsAround(layout, at.sx, at.sy);
  return (
    <div data-testid="square-info">
      <h3>
        Square {squareLabel(at.sx, at.sy)} ({at.sx}, {at.sy}){pinned ? " · pinned" : ""}
      </h3>
      <dl>
        <DataRow term="Ground">
          <code>{sq.ground}</code>
        </DataRow>
        <DataRow term="Elevation">{sq.elevation_ft} ft</DataRow>
        <DataRow term="Water depth">{depth(sq.water_depth_ft)}</DataRow>
        <DataRow term="Walls on edges">
          {walls.length === 0 ? (
            <span className="muted">none</span>
          ) : (
            <ul className="plain">
              {walls.map(({ side, wall }) => (
                <li key={`${side}-${wall.axis}-${wall.x}-${wall.y}`}>
                  {SIDE_NAMES[side]}: <b>{wall.kind}</b> <span className="muted">({wall.kit})</span>
                </li>
              ))}
            </ul>
          )}
        </DataRow>
      </dl>
      {rules !== undefined && (
        <>
          <h3>Rules sidecar</h3>
          {rules === null ? (
            <p className="muted">No rules sidecar.</p>
          ) : (
            <dl>
              <DataRow term="Difficult terrain">
                {rules.difficult === undefined ? "—" : rules.difficult ? "yes" : "no (cleared)"}
              </DataRow>
              <DataRow term="Water depth">{rules.water_depth_ft === undefined ? "—" : depth(rules.water_depth_ft)}</DataRow>
              <DataRow term="Cover">{rules.cover?.replace("_", "-") ?? "—"}</DataRow>
              <DataRow term="Blocks sight / move">
                {flag(rules.blocks_sight)} / {flag(rules.blocks_movement)}
              </DataRow>
              <DataRow term="Deck">{flag(rules.deck)}</DataRow>
            </dl>
          )}
        </>
      )}
      {scene && (
        <>
          <h3>Scene</h3>
          <dl>
            <DataRow term="Movement">{scene.movement}</DataRow>
            <DataRow term="Cover / sight">
              {scene.cover.replace("_", "-")} / {scene.obscured}
            </DataRow>
            <DataRow term="Climb to">
              {scene.climb.length === 0 ? <span className="muted">none</span> : scene.climb.map((d) => COMPASS[d]).join(", ")}
            </DataRow>
          </dl>
        </>
      )}
    </div>
  );
}

/** Readout text for the hovered square. */
export function SquareReadout({ hover, hint }: { hover: SquareRef | null; hint: string }) {
  return (
    <div className="readout" data-testid="square-readout">
      {hover ? (
        <>
          square <b>{squareLabel(hover.sx, hover.sy)}</b> ({hover.sx}, {hover.sy}) · {hover.sx * SQUARE_FT}–{(hover.sx + 1) * SQUARE_FT} ft E,{" "}
          {hover.sy * SQUARE_FT}–{(hover.sy + 1) * SQUARE_FT} ft S
        </>
      ) : (
        <span className="muted">{hint}</span>
      )}
    </div>
  );
}
