// Generated NSH module (nshm) entry for `withicons-halloween`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-withicons-halloween";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "withicons-halloween" as const;

export const meta = {
  prefix: "withicons-halloween",
  name: "Withicons Halloween",
  author: "with icons contributors (Evergrow)",
  license: "MIT",
  count: 1000,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
