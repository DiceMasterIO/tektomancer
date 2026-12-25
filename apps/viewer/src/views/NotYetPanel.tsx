import { useState } from "react";
import { describeError, type TektomancerClient } from "../api/client.ts";
import { demoBlock, type NotYetError, type TacticalBlockDto } from "../api/tactical.ts";
import { useAsync } from "../hooks.ts";

/** The Cell tab's 501 state: why there is no block, and a demo block to try the view with. */
export function NotYetPanel({
  client,
  gx,
  gy,
  notYet,
  onDemo,
}: {
  client: TektomancerClient;
  gx: number;
  gy: number;
  notYet: NotYetError;
  onDemo: (b: TacticalBlockDto) => void;
}) {
  const [busy, setBusy] = useState<string | null>(null);
  const layouts = useAsync((signal) => client.tacticalLayouts({ signal }), [client]);
  const [pick, setPick] = useState("riverside");
  const names = layouts.state === "ok" ? layouts.value.layouts.map((l) => l.name) : [];
  const preview = () => {
    setBusy("loading…");
    client.tacticalLayout(pick).then(
      (l) => {
        setBusy(null);
        onDemo(demoBlock(l, gx, gy));
      },
      (e: unknown) => {
        setBusy(describeError(e));
      },
    );
  };
  return (
    <div className="notice not-yet" data-testid="cell-not-yet">
      <h2>Not yet: no world-derived tactical block for cell {gx}, {gy}</h2>
      <p>
        The server answered <b>{notYet.error.status}</b> <code>{notYet.error.code}</code>. World-derived blocks will come from{" "}
        <b className="planned-source">{notYet.planned_source}</b>, which isn't wired into tektomancer-server yet.
      </p>
      <p className="muted">{notYet.error.message}</p>
      <p className="muted small">
        When it lands, this tab renders the Block's layout (<code>POST /v1/tactical/render?origin=X,Y</code>, anchored at
        its origin <code>[{64 * gx}, {64 * gy}]</code>) and overlays its rules sidecar: difficult terrain, water depth and cover.
      </p>
      <div className="toolbar">
        <label>
          Try the Block view with a demo block from{" "}
          <select
            value={pick}
            onChange={(e) => {
              setPick(e.target.value);
            }}
          >
            {(names.length > 0 ? names : [pick]).map((n) => (
              <option key={n} value={n}>
                {n}
              </option>
            ))}
          </select>
        </label>
        <button type="button" onClick={preview} disabled={busy === "loading…"}>
          Preview demo block
        </button>
        {busy && <span className="muted">{busy}</span>}
      </div>
    </div>
  );
}
