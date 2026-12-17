// Generated NSH module (nshm) entry for `eos-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-eos-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "eos-icons" as const;

export const meta = {
  prefix: "eos-icons",
  name: "EOS Icons",
  author: "SUSE UX/UI team (SUSE Software Solutions Germany GmbH)",
  license: "MIT",
  count: 253,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
