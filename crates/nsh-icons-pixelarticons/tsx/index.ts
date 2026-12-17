// Generated NSH module (nshm) entry for `pixelarticons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-pixelarticons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "pixelarticons" as const;

export const meta = {
  prefix: "pixelarticons",
  name: "Pixelarticons",
  author: "Gerrit Halfmann",
  license: "MIT",
  count: 1036,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
