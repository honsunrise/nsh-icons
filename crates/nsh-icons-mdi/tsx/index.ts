// Generated NSH module (nshm) entry for `mdi`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-mdi";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "mdi" as const;

export const meta = {
  prefix: "mdi",
  name: "Material Design Icons",
  author: "Pictogrammers",
  license: "Apache-2.0",
  count: 7447,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
