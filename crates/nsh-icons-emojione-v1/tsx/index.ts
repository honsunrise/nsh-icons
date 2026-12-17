// Generated NSH module (nshm) entry for `emojione-v1`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-emojione-v1";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "emojione-v1" as const;

export const meta = {
  prefix: "emojione-v1",
  name: "Emoji One (v1)",
  author: "Emoji One",
  license: "CC-BY-SA-4.0",
  count: 1262,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
