// Generated NSH module (nshm) entry for `ic`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-ic";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "ic" as const;

export const meta = {
  prefix: "ic",
  name: "Material Icons",
  author: "Google LLC (Material Design authors)",
  license: "Apache-2.0",
  count: 10751,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
