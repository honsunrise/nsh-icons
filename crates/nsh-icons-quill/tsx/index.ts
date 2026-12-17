// Generated NSH module (nshm) entry for `quill`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-quill";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "quill" as const;

export const meta = {
  prefix: "quill",
  name: "Quill Icons",
  author: "Casper Lourens",
  license: "MIT",
  count: 133,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
