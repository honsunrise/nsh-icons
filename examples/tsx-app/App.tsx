import { mount, signal, Text, View } from "nsh";
import { Icon } from "nsh-icons-core";
import { Folder, KubaiIcon } from "nsh-icons-kubai";
import { Folder as DuotoneFolder, KubaiDuotoneIcon } from "nsh-icons-kubai/duotone";
import { Globe as LineGlobe, KubaiLineIcon } from "nsh-icons-kubai/line";
import { icon as lucide } from "nsh-icons-lucide";
import { icon as tabler } from "nsh-icons-tabler";

function App() {
  const dark = signal(false);

  return (
    <View class="flex-1 gap-4 p-6 bg-background">
      <View class="flex-row items-center gap-2 rounded-(--radius) border border-input px-3 py-2">
        <Icon icon={lucide("search")} class="text-muted-foreground" />
        <Text class="text-sm text-muted-foreground">Search icons</Text>
      </View>

      <View class="flex-row items-center gap-4">
        <Icon icon={lucide("settings")} size={20} strokeWidth={1.5} label="Settings" class="text-foreground" />
        <Icon icon={tabler("home")} size={20} label="Tabler home" class="text-primary" />
        <KubaiIcon icon={Folder} size={28} variant="color" accent="#b84a27" animated label="Kubai folder" />
        <KubaiDuotoneIcon icon={DuotoneFolder} size={24} accent="#b84a27" animated label="Kubai duotone folder" />
        <KubaiLineIcon icon={LineGlobe} size={24} variant="line-duo" strokeWidth={1.75} color="#b84a27" animated label="Kubai line globe" />
        <View
          testID="theme"
          role="button"
          accessibilityLabel={dark() ? "Use light theme" : "Use dark theme"}
          onPress={() => dark.set(!dark())}
          class="rounded-(--radius) p-2 active:bg-accent"
        >
          <Icon icon={lucide(dark() ? "moon" : "sun")} class="text-primary" />
        </View>
      </View>
    </View>
  );
}

mount(App);
