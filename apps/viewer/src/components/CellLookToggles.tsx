import { Checkbox } from "./Checkbox.tsx";

/** The Cell tab's opt-in look toggles (goal 49): the world grade and the relief hand-off view. */
export function CellLookToggles({
  grade,
  onGrade,
  handoff,
  onHandoff,
  canHandoff,
}: {
  grade: boolean;
  onGrade: (on: boolean) => void;
  handoff: boolean;
  onHandoff: (on: boolean) => void;
  canHandoff: boolean;
}) {
  return (
    <>
      <Checkbox
        title="?world_grade=1 (goal 49, opt-in): pull the ground and water toward the world map's colours at this place"
        name="world grade"
        checked={grade}
        onChange={onGrade}
      >
        world grade
      </Checkbox>
      <Checkbox
        title="The World view's relief at the zoom where it hands over to the tactical map, beside this cell's tactical map"
        name="world hand-off"
        checked={handoff}
        disabled={!canHandoff}
        onChange={onHandoff}
      >
        world hand-off
      </Checkbox>
    </>
  );
}
