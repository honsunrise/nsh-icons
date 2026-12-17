// Generated NSH module (nshm) entry for `emojione-monotone`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-emojione-monotone";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "emojione-monotone" as const;

export const meta = {
  prefix: "emojione-monotone",
  name: "Emoji One (Monotone)",
  author: "Emoji One",
  license: "CC-BY-4.0",
  count: 1407,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
