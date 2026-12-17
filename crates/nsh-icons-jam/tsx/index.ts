// Generated NSH module (nshm) entry for `jam`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-jam";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "jam" as const;

export const meta = {
  prefix: "jam",
  name: "Jam Icons",
  author: "Michael Amprimo (Jam Icons)",
  license: "MIT",
  count: 896,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
