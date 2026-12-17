// Generated NSH module (nshm) entry for `fluent-emoji-high-contrast`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-fluent-emoji-high-contrast";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "fluent-emoji-high-contrast" as const;

export const meta = {
  prefix: "fluent-emoji-high-contrast",
  name: "Fluent Emoji High Contrast",
  author: "Microsoft Corporation",
  license: "MIT",
  count: 1595,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
