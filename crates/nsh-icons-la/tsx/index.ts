// Generated NSH module (nshm) entry for `la`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-la";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "la" as const;

export const meta = {
  prefix: "la",
  name: "Line Awesome",
  author: "Icons8",
  license: "MIT",
  count: 1555,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
