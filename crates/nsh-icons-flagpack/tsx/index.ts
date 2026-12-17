// Generated NSH module (nshm) entry for `flagpack`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-flagpack";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "flagpack" as const;

export const meta = {
  prefix: "flagpack",
  name: "Flagpack",
  author: "Yummygum",
  license: "MIT",
  count: 255,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
