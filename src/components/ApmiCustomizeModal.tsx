import { useCallback, useEffect, useState } from "react";
import {
  Alert,
  App as AntdApp,
  Button,
  Modal,
  Segmented,
  Switch,
  Tabs,
  Tag,
  Typography,
} from "antd";
import {
  CloudDownloadOutlined,
  FolderOpenOutlined,
  ImportOutlined,
  ReloadOutlined,
  SaveOutlined,
} from "@ant-design/icons";

import { api } from "../lib/api";
import { toErrorMessage } from "../lib/format";
import type { ApmiInstance, ApmiOptions } from "../types";

interface ApmiCustomizeModalProps {
  open: boolean;
  onClose: () => void;
  onInstallApmi: () => void | Promise<unknown>;
  onRefreshApmi: () => void;
}

const ORIGIN_META: Record<
  ApmiInstance["origin"],
  { label: string; color: string; hint: string }
> = {
  apmanager: {
    label: "本程序安装",
    color: "success",
    hint: "运行时文件齐全，版本记录可查；可直接修改下面的配置。",
  },
  foreign: {
    label: "检测到已有安装",
    color: "warning",
    hint: "文件齐全但没有版本记录（手动解压或其他启动器部署）。接管后即可在这里管理。",
  },
  partial: {
    label: "运行时文件不完整",
    color: "error",
    hint: "缺少必需文件，建议下载官方包覆盖，或从目录导入一份完整的运行时。",
  },
  none: {
    label: "未安装",
    color: "default",
    hint: "还没有 APMI 运行时：先下载官方包，或从目录导入已有安装。",
  },
};

const HUNTING_OPTIONS = [
  { label: "关闭", value: 0 },
  { label: "开启", value: 1 },
  { label: "软开关", value: 2 },
];

type ToggleKey = Exclude<keyof ApmiOptions, "hunting">;

const TOGGLES: { key: ToggleKey; title: string; desc: string }[] = [
  {
    key: "debugLog",
    title: "详细日志",
    desc: "把警告与错误写入 d3d11_log.txt，排查 Mod 问题用",
  },
  {
    key: "logCalls",
    title: "API 调用日志",
    desc: "记录全部 D3D 调用，日志可能膨胀到数 GB，仅深度排查时打开",
  },
  {
    key: "warnings",
    title: "ini 警告",
    desc: "解析 ini 出错时在游戏内提示并响铃",
  },
  {
    key: "crashHandler",
    title: "崩溃转储",
    desc: "游戏崩溃时补写日志并生成 minidump",
  },
  {
    key: "debugger",
    title: "内置调试器",
    desc: "加载 Core\\Debugger\\Debugger.ini，可查看着色器与变量",
  },
];

/** APMI 接管与自定义：检测已有实例、读写 d3dx.ini 开关、导入已有运行时 */
export function ApmiCustomizeModal({
  open,
  onClose,
  onInstallApmi,
  onRefreshApmi,
}: ApmiCustomizeModalProps) {
  const { message, modal } = AntdApp.useApp();

  const [instance, setInstance] = useState<ApmiInstance | null>(null);
  const [options, setOptions] = useState<ApmiOptions | null>(null);
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [adopting, setAdopting] = useState<"inplace" | "import" | null>(null);
  const [log, setLog] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const info = await api.apmiInspect();
      setInstance(info);
      if (info.installed) {
        setOptions(await api.apmiReadOptions());
      } else {
        setOptions(null);
      }
    } catch (caught) {
      setError(toErrorMessage(caught));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (open) {
      setLog([]);
      void load();
    }
  }, [open, load]);

  const save = async () => {
    if (!options) {
      return;
    }
    setSaving(true);
    try {
      const result = await api.apmiWriteOptions(options);
      setOptions(result.options);
      setLog(result.log);
      message.success("APMI 配置已保存");
      onRefreshApmi();
      void load();
    } catch (caught) {
      message.error(toErrorMessage(caught));
    } finally {
      setSaving(false);
    }
  };

  const adopt = async (source: string | null) => {
    setAdopting(source ? "import" : "inplace");
    try {
      const result = await api.apmiAdopt(source);
      setInstance(result.instance);
      setLog(result.log);
      message.success(source ? "已导入并接管 APMI 运行时" : "已接管现有 APMI");
      onRefreshApmi();
      void load();
    } catch (caught) {
      message.error(toErrorMessage(caught));
    } finally {
      setAdopting(null);
    }
  };

  const confirmImport = (source: string) => {
    modal.confirm({
      title: "导入并接管这份 APMI？",
      content:
        "会用所选目录的运行时文件覆盖当前 APMI 目录（d3dx.ini 先备份）；Mods、ShaderFixes、d3dx_user.ini 保留不动。",
      okText: "导入并接管",
      cancelText: "取消",
      onOk: () => adopt(source),
    });
  };

  const pickAndAdopt = async () => {
    try {
      const dir = await api.pickApmiDir("");
      if (dir) {
        confirmImport(dir);
      }
    } catch (caught) {
      message.error(toErrorMessage(caught));
    }
  };

  const overwrite = async () => {
    setSaving(true);
    try {
      await Promise.resolve(onInstallApmi());
      await load();
    } finally {
      setSaving(false);
    }
  };

  const meta = instance ? ORIGIN_META[instance.origin] : null;
  const version = instance?.version ?? instance?.detectedVersion ?? "未知";

  return (
    <Modal
      open={open}
      title="APMI 接管与自定义"
      width={680}
      footer={
        <div className="apmi-custom-foot">
          <Button onClick={onClose}>关闭</Button>
          <Button
            type="primary"
            icon={<SaveOutlined aria-hidden="true" />}
            loading={saving}
            disabled={!options || saving}
            onClick={() => void save()}
          >
            保存配置
          </Button>
        </div>
      }
      onCancel={onClose}
      destroyOnHidden
    >
      <div className="apmi-custom">
        {error ? (
          <Alert type="error" showIcon message="读取 APMI 状态失败" description={error} />
        ) : !instance ? (
          <Typography.Text type="secondary">正在检测 APMI 运行时…</Typography.Text>
        ) : (
          <>
            <div className="apmi-custom-state">
              <Tag color={meta?.color}>{meta?.label}</Tag>
              <span className="apmi-custom-version">版本 {version}</span>
              <Button
                className="set-actions-end"
                size="small"
                type="text"
                icon={<ReloadOutlined aria-hidden="true" />}
                loading={loading}
                onClick={() => void load()}
              >
                重新检测
              </Button>
            </div>
            <p className="apmi-custom-path">{instance.dir}</p>
            <p className="set-hint">{meta?.hint}</p>
            <div className="apmi-custom-facts">
              <span>
                Mods：{instance.modFolders} 个目录 / {instance.modFiles} 个 ini
              </span>
              <span>ShaderFixes：{instance.shaderFixes} 个文件</span>
              <span>d3dx_user.ini：{instance.userIni ? "有" : "无"}</span>
              <span>游戏目录部署：{instance.gameDirDeployed ? "有" : "无"}</span>
              {instance.backups[0] && (
                <span>最近备份：{instance.backups[0].name}</span>
              )}
            </div>

            {instance.gameDirDeployed && (
              <Alert
                type="warning"
                showIcon
                message="游戏目录里还有常驻的加载器文件"
                description="点「准备运行环境」会把 d3d11.dll / d3dx.ini 撤出游戏目录，并把 Mods / ShaderFixes 里缺失的文件复制到 APManager 侧（不覆盖已有文件）。"
              />
            )}

            <Tabs
              className="apmi-custom-tabs"
              items={[
                {
                  key: "options",
                  label: "运行时配置",
                  children: (
                    <div className="apmi-custom-pane">
                      <p className="set-hint">
                        写入 APMI 目录的 d3dx.ini；保存前自动备份原文件。
                      </p>
                      {options ? (
                        <div className="apmi-custom-options">
                          <div className="apmi-custom-option">
                            <div className="set-toggle-text">
                              <span className="set-toggle-title">狩猎模式</span>
                              <p className="set-toggle-desc">
                                开启后游戏内按 F10 重载生效；「软开关」可用小键盘 0
                                随时切换。
                              </p>
                            </div>
                            <Segmented
                              aria-label="狩猎模式"
                              value={options.hunting}
                              options={HUNTING_OPTIONS}
                              onChange={(value) =>
                                setOptions({ ...options, hunting: Number(value) })
                              }
                              disabled={saving}
                            />
                          </div>

                          {TOGGLES.map((item) => (
                            <div className="apmi-custom-option" key={item.key}>
                              <div className="set-toggle-text">
                                <span className="set-toggle-title">{item.title}</span>
                                <p className="set-toggle-desc">{item.desc}</p>
                              </div>
                              <Switch
                                aria-label={item.title}
                                checked={options[item.key]}
                                disabled={saving}
                                onChange={(checked) =>
                                  setOptions({ ...options, [item.key]: checked })
                                }
                              />
                            </div>
                          ))}
                        </div>
                      ) : (
                        <Typography.Text type="secondary">
                          运行时未就绪，读取不到 d3dx.ini。
                        </Typography.Text>
                      )}
                    </div>
                  ),
                },
                {
                  key: "adopt",
                  label: "接管与安装",
                  children: (
                    <div className="apmi-custom-pane">
                      <p className="set-hint">
                        接管只登记版本，不动任何文件；从目录导入会复制对方的运行时（d3d11.dll /
                        d3dcompiler_47.dll / d3dx.ini / Core），不会把游戏本体带进来。
                      </p>
                      <div className="set-actions">
                        {instance.installed && instance.origin !== "apmanager" && (
                          <Button
                            icon={<ImportOutlined aria-hidden="true" />}
                            loading={adopting === "inplace"}
                            disabled={saving || adopting !== null}
                            onClick={() => void adopt(null)}
                          >
                            接管现有文件
                          </Button>
                        )}
                        <Button
                          icon={<FolderOpenOutlined aria-hidden="true" />}
                          loading={adopting === "import"}
                          disabled={saving || adopting !== null}
                          onClick={() => void pickAndAdopt()}
                        >
                          从目录导入…
                        </Button>
                        <Button
                          icon={<CloudDownloadOutlined aria-hidden="true" />}
                          disabled={saving || adopting !== null}
                          onClick={() => void overwrite()}
                        >
                          下载官方包覆盖更新
                        </Button>
                      </div>
                    </div>
                  ),
                },
              ]}
            />

            {log.length > 0 && (
              <div className="apmi-custom-log" role="status">
                {log.map((line) => (
                  <p key={line}>· {line}</p>
                ))}
              </div>
            )}
          </>
        )}
      </div>
    </Modal>
  );
}
