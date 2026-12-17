// Generated NSH module (nshm) entry for `tabler`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-tabler";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "tabler" as const;

export const meta = {
  prefix: "tabler",
  name: "Tabler Icons",
  author: "Paweł Kuna",
  license: "MIT",
  count: 6287,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
