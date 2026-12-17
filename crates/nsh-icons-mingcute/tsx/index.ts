// Generated NSH module (nshm) entry for `mingcute`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-mingcute";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "mingcute" as const;

export const meta = {
  prefix: "mingcute",
  name: "MingCute Icons",
  author: "MingCute Design",
  license: "Apache-2.0",
  count: 4526,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
