// The World view's area boundaries, each labelled with its area address.

import L from "leaflet";
import type { WorldInfo } from "@tektomancer";
import { areasHigh, areasWide, cellBoundsBasePx } from "./coords.ts";
import { unitBounds } from "./leafletCrs.ts";

export function areaGridLayer(world: WorldInfo): L.LayerGroup {
  const areas = L.layerGroup();
  const aw = areasWide(world);
  const ah = areasHigh(world);
  for (let ay = 0; ay < ah; ay++) {
    for (let ax = 0; ax < aw; ax++) {
      const [x0, y0] = cellBoundsBasePx(world, ax * world.area_cells, ay * world.area_cells);
      const [, , x1, y1] = cellBoundsBasePx(
        world,
        Math.min(world.cells_wide, (ax + 1) * world.area_cells) - 1,
        Math.min(world.cells_high, (ay + 1) * world.area_cells) - 1,
      );
      L.rectangle(unitBounds(x0, y0, x1, y1), {
        color: "#ffffff",
        weight: 1,
        opacity: 0.45,
        fill: false,
        dashArray: "4 4",
        interactive: false,
      })
        .bindTooltip(`area ${ax},${ay}`, { permanent: true, direction: "center", className: "area-label" })
        .addTo(areas);
    }
  }
  return areas;
}
