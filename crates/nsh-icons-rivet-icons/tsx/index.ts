// Generated NSH module (nshm) entry for `rivet-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-rivet-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "rivet-icons" as const;

export const meta = {
  prefix: "rivet-icons",
  name: "Rivet Icons",
  author: "Indiana University",
  license: "BSD-3-Clause",
  count: 210,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
