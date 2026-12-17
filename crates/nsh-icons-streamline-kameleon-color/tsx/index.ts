// Generated NSH module (nshm) entry for `streamline-kameleon-color`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-streamline-kameleon-color";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "streamline-kameleon-color" as const;

export const meta = {
  prefix: "streamline-kameleon-color",
  name: "Streamline Kameleon Color",
  author: "Streamline (Webalys)",
  license: "CC-BY-4.0",
  count: 200,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
