// Generated NSH module (nshm) entry for `icomoon-free`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-icomoon-free";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "icomoon-free" as const;

export const meta = {
  prefix: "icomoon-free",
  name: "IcoMoon Free",
  author: "Keyamoon (IcoMoon)",
  license: "CC-BY-4.0",
  count: 491,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
