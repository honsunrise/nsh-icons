// Generated NSH module (nshm) entry for `cryptocurrency`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-cryptocurrency";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "cryptocurrency" as const;

export const meta = {
  prefix: "cryptocurrency",
  name: "Cryptocurrency Icons",
  author: "Christopher Downer",
  license: "CC0-1.0",
  count: 483,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
