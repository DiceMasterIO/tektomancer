import type { ReactNode } from "react";

/** One term and its value in an inspector's definition list. */
export function DataRow({ term, children }: { term: ReactNode; children: ReactNode }) {
  return (
    <div className="row">
      <dt>{term}</dt>
      <dd>{children}</dd>
    </div>
  );
}
