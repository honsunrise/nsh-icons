// Generated NSH module (nshm) entry for `struq`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-struq";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "struq" as const;

export const meta = {
  prefix: "struq",
  name: "Struq Icons",
  author: "Roy Heilbron (Struq)",
  license: "MIT",
  count: 300,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
