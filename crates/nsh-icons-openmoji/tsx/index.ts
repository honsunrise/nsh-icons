// Generated NSH module (nshm) entry for `openmoji`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-openmoji";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "openmoji" as const;

export const meta = {
  prefix: "openmoji",
  name: "OpenMoji",
  author: "OpenMoji (HfG Schwäbisch Gmünd)",
  license: "CC-BY-SA-4.0",
  count: 9134,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
