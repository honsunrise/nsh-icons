// Generated NSH module (nshm) entry for `withicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-withicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "withicons" as const;

export const meta = {
  prefix: "withicons",
  name: "Withicons",
  author: "with icons contributors (Evergrow)",
  license: "MIT",
  count: 7000,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
