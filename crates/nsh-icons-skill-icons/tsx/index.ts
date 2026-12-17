// Generated NSH module (nshm) entry for `skill-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-skill-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "skill-icons" as const;

export const meta = {
  prefix: "skill-icons",
  name: "Skill Icons",
  author: "tandpfun",
  license: "MIT",
  count: 402,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
