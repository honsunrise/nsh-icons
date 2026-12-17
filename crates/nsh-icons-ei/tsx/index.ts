// Generated NSH module (nshm) entry for `ei`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-ei";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "ei" as const;

export const meta = {
  prefix: "ei",
  name: "Evil Icons",
  author: "Alexander Madyankin and Roman Shamin",
  license: "MIT",
  count: 70,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
