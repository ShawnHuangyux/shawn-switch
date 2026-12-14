import { useTranslation } from "react-i18next";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { CopilotAuthSection } from "@/components/providers/forms/CopilotAuthSection";
import { CodexOAuthSection } from "@/components/providers/forms/CodexOAuthSection";
import { XaiOAuthSection } from "@/components/providers/forms/XaiOAuthSection";
import type { ManagedAuthProvider } from "@/lib/api";

interface AuthSettingsPanelProps {
  target: ManagedAuthProvider | null;
  onClose: () => void;
}

const accountPanels = {
  github_copilot: { name: "GitHub Copilot", Component: CopilotAuthSection },
  codex_oauth: { name: "ChatGPT", Component: CodexOAuthSection },
  xai_oauth: { name: "xAI (Grok)", Component: XaiOAuthSection },
} satisfies Record<
  ManagedAuthProvider,
  { name: string; Component: React.ComponentType }
>;

export function AuthSettingsPanel({ target, onClose }: AuthSettingsPanelProps) {
  const { t } = useTranslation();
  const panel = target ? accountPanels[target] : null;
  const AccountSection = panel?.Component;

  return (
    <FullScreenPanel
      isOpen={panel !== null}
      title={t("managedAuth.accountManagementTitle", {
        provider: panel?.name ?? "",
        defaultValue: "{{provider}} 账号管理",
      })}
      onClose={onClose}
      motionPreset="slide-from-right"
    >
      {AccountSection ? (
        <section className="rounded-xl border border-border/60 bg-card/60 p-6">
          <AccountSection />
        </section>
      ) : null}
    </FullScreenPanel>
  );
}
