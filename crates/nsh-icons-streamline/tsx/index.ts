// Generated NSH module (nshm) entry for `streamline`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-streamline";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "streamline" as const;

export const meta = {
  prefix: "streamline",
  name: "Streamline",
  author: "Streamline (Webalys)",
  license: "CC-BY-4.0",
  count: 3000,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
