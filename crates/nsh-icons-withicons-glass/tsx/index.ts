// Generated NSH module (nshm) entry for `withicons-glass`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-withicons-glass";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "withicons-glass" as const;

export const meta = {
  prefix: "withicons-glass",
  name: "Withicons Glass",
  author: "with icons contributors (Evergrow)",
  license: "MIT",
  count: 1000,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
