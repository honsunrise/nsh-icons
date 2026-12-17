// Generated NSH module (nshm) entry for `withicons-luxe`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-withicons-luxe";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "withicons-luxe" as const;

export const meta = {
  prefix: "withicons-luxe",
  name: "Withicons Luxe",
  author: "with icons contributors (Evergrow)",
  license: "MIT",
  count: 1000,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
