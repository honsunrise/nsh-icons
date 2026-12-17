// Generated NSH module (nshm) entry for `withicons-suite`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-withicons-suite";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "withicons-suite" as const;

export const meta = {
  prefix: "withicons-suite",
  name: "Withicons Suite",
  author: "with icons contributors (Evergrow)",
  license: "MIT",
  count: 1000,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
