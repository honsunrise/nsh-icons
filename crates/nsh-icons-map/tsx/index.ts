// Generated NSH module (nshm) entry for `map`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-map";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "map" as const;

export const meta = {
  prefix: "map",
  name: "Map Icons",
  author: "Scott de Jonge",
  license: "MIT",
  count: 175,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
