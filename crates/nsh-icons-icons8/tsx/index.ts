// Generated NSH module (nshm) entry for `icons8`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-icons8";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "icons8" as const;

export const meta = {
  prefix: "icons8",
  name: "Windows 10 Icons",
  author: "Icons8",
  license: "MIT",
  count: 234,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
