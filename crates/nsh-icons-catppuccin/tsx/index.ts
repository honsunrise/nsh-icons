// Generated NSH module (nshm) entry for `catppuccin`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-catppuccin";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "catppuccin" as const;

export const meta = {
  prefix: "catppuccin",
  name: "Catppuccin Icons",
  author: "Catppuccin",
  license: "MIT",
  count: 656,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
