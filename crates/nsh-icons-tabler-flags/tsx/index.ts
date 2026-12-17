// Generated NSH module (nshm) entry for `tabler-flags`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-tabler-flags";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "tabler-flags" as const;

export const meta = {
  prefix: "tabler-flags",
  name: "Tabler Flags",
  author: "Paweł Kuna",
  license: "MIT",
  count: 297,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
