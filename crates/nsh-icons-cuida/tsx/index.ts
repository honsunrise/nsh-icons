// Generated NSH module (nshm) entry for `cuida`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-cuida";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "cuida" as const;

export const meta = {
  prefix: "cuida",
  name: "Cuida Icons",
  author: "Sysvale",
  license: "Apache-2.0",
  count: 182,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
