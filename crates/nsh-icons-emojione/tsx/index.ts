// Generated NSH module (nshm) entry for `emojione`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-emojione";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "emojione" as const;

export const meta = {
  prefix: "emojione",
  name: "Emoji One (Colored)",
  author: "Emoji One",
  license: "CC-BY-4.0",
  count: 2789,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
