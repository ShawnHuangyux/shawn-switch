import { useTranslation } from "react-i18next";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { isProxyAppId } from "@/config/appConfig";
import type { AppId } from "@/lib/api/types";
import { useAppProxyConfig } from "@/lib/query/proxy";
import { providerMissesLadder } from "./modelFallbackHelpers";

interface Props {
  id: string;
  appId: AppId;
  enabled: boolean;
  onChange: (enabled: boolean) => void;
  /**
   * 表单当前的出站模型。传实时表单值而不是已保存的供应商，
   * 用户改完默认模型立刻就能看到阶梯还命不命中。
   */
  outboundModels: string[];
}

/**
 * 供应商侧的模型降级开关。
 *
 * 阶梯本身是 app 级全局配置（在代理的故障转移设置里编辑），这里只有加入 /
 * 不加入。但光有一个开关看不出加入之后到底会怎么降级，所以开启后把该供应商
 * 实际命中的那条链摊开——出站模型对不上任何首选模型时降级会完全不发生，
 * 这种静默失效必须在开关旁边就说清楚。
 */
export function ModelFallbackOptIn({
  id,
  appId,
  enabled,
  onChange,
  outboundModels,
}: Props) {
  const { t } = useTranslation();
  const { data: proxyConfig } = useAppProxyConfig(
    isProxyAppId(appId) ? appId : "",
  );
  const ladder = proxyConfig?.modelFallbackLadder;
  const chains = ladder?.chains ?? [];
  const matchedChains = chains.filter((chain) =>
    outboundModels.includes(chain.primaryModel.trim()),
  );
  const missesLadder = providerMissesLadder(outboundModels, ladder);
  const outboundLabel = outboundModels.join(", ");

  return (
    <div className="space-y-3 rounded-lg border border-white/10 bg-muted/30 p-4">
      <div className="flex items-center justify-between gap-3">
        <div>
          <Label htmlFor={id}>{t("providerForm.modelFallback.enable")}</Label>
          <p className="text-xs text-muted-foreground">
            {t("providerForm.modelFallback.optInHint")}
          </p>
        </div>
        <Switch id={id} checked={enabled} onCheckedChange={onChange} />
      </div>

      {enabled && (
        <div className="space-y-1 border-t border-white/10 pt-3 text-xs">
          {outboundModels.length > 0 && (
            <p className="text-muted-foreground">
              {t("providerForm.modelFallback.outboundModel", {
                models: outboundLabel,
              })}
            </p>
          )}
          {!ladder?.enabled ? (
            <p className="text-amber-600">
              {t("providerForm.modelFallback.ladderDisabled")}
            </p>
          ) : outboundModels.length === 0 ? (
            <p className="text-muted-foreground">
              {t("providerForm.modelFallback.unknownOutbound")}
            </p>
          ) : missesLadder ? (
            <p role="alert" className="text-amber-600">
              {t("providerForm.modelFallback.noMatchingChain", {
                models: outboundLabel,
              })}
            </p>
          ) : (
            matchedChains.map((chain) => (
              <p key={chain.primaryModel} className="font-mono">
                {[chain.primaryModel, ...(chain.fallbackModels ?? [])]
                  .map((model) => model.trim())
                  .filter(Boolean)
                  .join(" → ")}
              </p>
            ))
          )}
        </div>
      )}
    </div>
  );
}
