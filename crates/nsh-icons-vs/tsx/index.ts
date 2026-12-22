// Generated NSH module (nshm) entry for `vs`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-vs";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "vs" as const;

export const meta = {
  prefix: "vs",
  name: "Vesper Icons",
  author: "TableCheck Inc. (formerly KK Vesper)",
  license: "OFL-1.1",
  count: 168,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
