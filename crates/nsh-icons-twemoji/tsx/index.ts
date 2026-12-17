// Generated NSH module (nshm) entry for `twemoji`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-twemoji";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "twemoji" as const;

export const meta = {
  prefix: "twemoji",
  name: "Twitter Emoji",
  author: "Twitter, Inc. and other contributors; maintained by the jdecked project",
  license: "CC-BY-4.0",
  count: 4009,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
