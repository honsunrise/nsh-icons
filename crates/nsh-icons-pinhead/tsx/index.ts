// Generated NSH module (nshm) entry for `pinhead`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-pinhead";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "pinhead" as const;

export const meta = {
  prefix: "pinhead",
  name: "Pinhead",
  author: "Quincy Morgan",
  license: "CC0-1.0",
  count: 2962,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
