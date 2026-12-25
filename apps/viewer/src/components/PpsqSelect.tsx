/** The pixels-per-square picker over the server's `ppsq_options`. */
export function PpsqSelect({ value, options, onChange }: { value: number; options: readonly number[]; onChange: (ppsq: number) => void }) {
  return (
    <label>
      px/square{" "}
      <select
        value={value}
        onChange={(e) => {
          onChange(Number(e.target.value));
        }}
      >
        {options.map((p) => (
          <option key={p} value={p}>
            {p}
          </option>
        ))}
      </select>
    </label>
  );
}
