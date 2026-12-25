import type { CellSample } from "@tektomancer";
import { DataRow } from "../components/DataRow.tsx";
import { describeCell } from "../format.ts";
import { cellHash } from "../geo/cellWalk.ts";

export function CellInspector({ cell, onClose }: { cell: CellSample; onClose: () => void }) {
  return (
    <aside className="inspector" aria-label="Cell inspector" data-testid="inspector">
      <div className="inspector-head">
        <h2>
          Cell {cell.gx}, {cell.gy}
        </h2>
        <button type="button" onClick={onClose} aria-label="Close inspector">
          ×
        </button>
      </div>
      {describeCell(cell).map((section) => (
        <section key={section.title}>
          <h3>{section.title}</h3>
          <dl>
            {section.rows.map((r) => (
              <DataRow key={r.label} term={r.label}>
                {r.value}
              </DataRow>
            ))}
          </dl>
        </section>
      ))}
      <p className="inspector-links">
        <a href={`#/area?ax=${cell.ax}&ay=${cell.ay}`}>Open area {cell.ax},{cell.ay}</a>
        <br />
        <a href={cellHash(cell, false)} data-testid="open-tactical">
          Open tactical map here
        </a>
      </p>
      <details>
        <summary>Raw CellSample JSON</summary>
        <pre>{JSON.stringify(cell, null, 2)}</pre>
      </details>
    </aside>
  );
}
