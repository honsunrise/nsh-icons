# Standalone TSX `nshm` Example

Independent NSH 0.10 TSX application consuming `nsh-icons-core` (`<Icon />`), `nsh-icons-lucide` (`icon("search")`), `nsh-icons-kubai` (`<KubaiIcon />`), and `nsh-icons-tabler` (`icon("home")`).

## Run & Test

```sh
nsh check
nsh test
```

## Using in an External App

In your own NSH app directory, install the modules via the NSH CLI rather than local relative paths:

```sh
nsh add nsh-icons-core
nsh add nsh-icons-lucide
nsh add nsh-icons-kubai
nsh add nsh-icons-tabler
```
