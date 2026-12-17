// Generated NSH module (nshm) entry for `ph`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-ph";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "ph" as const;

export const meta = {
  prefix: "ph",
  name: "Phosphor Icons",
  author: "Phosphor Icons",
  license: "MIT",
  count: 9072,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
