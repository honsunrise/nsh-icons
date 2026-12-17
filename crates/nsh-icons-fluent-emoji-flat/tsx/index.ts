// Generated NSH module (nshm) entry for `fluent-emoji-flat`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-fluent-emoji-flat";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "fluent-emoji-flat" as const;

export const meta = {
  prefix: "fluent-emoji-flat",
  name: "Fluent Emoji Flat",
  author: "Microsoft Corporation",
  license: "MIT",
  count: 3145,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
