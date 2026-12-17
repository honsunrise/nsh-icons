// Generated NSH module (nshm) entry for `iconmind`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-iconmind";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "iconmind" as const;

export const meta = {
  prefix: "iconmind",
  name: "IconMind",
  author: "IconMind contributors",
  license: "MIT",
  count: 31722,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
