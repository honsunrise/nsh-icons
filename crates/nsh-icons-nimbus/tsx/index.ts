// Generated NSH module (nshm) entry for `nimbus`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-nimbus";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "nimbus" as const;

export const meta = {
  prefix: "nimbus",
  name: "Nimbus Icons",
  author: "Tiendanube",
  license: "MIT",
  count: 216,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
