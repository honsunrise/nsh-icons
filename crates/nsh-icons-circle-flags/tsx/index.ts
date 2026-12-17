// Generated NSH module (nshm) entry for `circle-flags`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-circle-flags";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "circle-flags" as const;

export const meta = {
  prefix: "circle-flags",
  name: "Circle Flags",
  author: "HatScripts",
  license: "MIT",
  count: 645,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
