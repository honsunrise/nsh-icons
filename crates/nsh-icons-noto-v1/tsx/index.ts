// Generated NSH module (nshm) entry for `noto-v1`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-noto-v1";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "noto-v1" as const;

export const meta = {
  prefix: "noto-v1",
  name: "Noto Emoji v1",
  author: "Google Inc.",
  license: "Apache-2.0",
  count: 2115,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
