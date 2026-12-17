// Generated NSH module (nshm) entry for `memory`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-memory";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "memory" as const;

export const meta = {
  prefix: "memory",
  name: "Memory Icons",
  author: "Pictogrammers",
  license: "Apache-2.0",
  count: 652,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
