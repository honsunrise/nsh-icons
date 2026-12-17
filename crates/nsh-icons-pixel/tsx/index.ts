// Generated NSH module (nshm) entry for `pixel`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-pixel";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "pixel" as const;

export const meta = {
  prefix: "pixel",
  name: "Pixel Icon Library",
  author: "HackerNoon",
  license: "CC-BY-4.0",
  count: 578,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
