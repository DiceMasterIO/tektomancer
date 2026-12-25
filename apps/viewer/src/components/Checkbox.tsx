import type { ReactNode } from "react";

/** A labelled checkbox; the children are its visible text. */
export function Checkbox({
  checked,
  onChange,
  title,
  name,
  disabled,
  children,
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  title?: string;
  /** Accessible name, when it should not be the visible text. */
  name?: string;
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <label title={title}>
      <input
        type="checkbox"
        aria-label={name}
        checked={checked}
        disabled={disabled}
        onChange={(e) => {
          onChange(e.target.checked);
        }}
      />{" "}
      {children}
    </label>
  );
}
