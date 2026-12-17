// Generated NSH module (nshm) entry for `wi`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-wi";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "wi" as const;

export const meta = {
  prefix: "wi",
  name: "Weather Icons",
  author: "Erik Flowers; icon designs originally by Lukas Bischoff",
  license: "OFL-1.1",
  count: 219,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
