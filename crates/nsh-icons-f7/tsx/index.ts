// Generated NSH module (nshm) entry for `f7`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-f7";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "f7" as const;

export const meta = {
  prefix: "f7",
  name: "Framework7 Icons",
  author: "Vladimir Kharlampidi",
  license: "MIT",
  count: 1252,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
