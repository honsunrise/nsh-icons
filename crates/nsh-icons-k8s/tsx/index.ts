// Generated NSH module (nshm) entry for `k8s`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-k8s";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "k8s" as const;

export const meta = {
  prefix: "k8s",
  name: "Kubernetes Icons",
  author: "The Kubernetes Authors",
  license: "Apache-2.0",
  count: 39,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
