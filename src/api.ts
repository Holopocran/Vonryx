import { invoke } from "@tauri-apps/api/core";

export type Check = {
  id: string; category: string; title: string; detail: string;
  status: "problema" | "ok" | "info"; impact: string; penalty: number; how_to: string[];
  fixable?: boolean; requires_reboot?: boolean;
};
export type TweakBackup = {
  id: string;
  title: string;
  applied_at: string;
  previous_summary: string;
  applied_summary: string;
  requires_reboot: boolean;
};
export type TweakOutcome = {
  diagnosis: Diagnosis;
  applied: TweakBackup[];
  message: string;
  requires_reboot: boolean;
};
export type SettingDiff = {
  key: string;
  label: string;
  current: string;
  target: string;
  reason: string;
  changed: boolean;
};
export type GameOptimizationPlan = {
  game_id: string;
  preset: "recommended" | "fps" | "quality" | string;
  supported: boolean;
  config_found: boolean;
  config_path: string | null;
  profile_name: string;
  summary: string;
  changes: SettingDiff[];
  pending_changes: number;
  has_backup: boolean;
  applied_preset: string | null;
  applied_at: string | null;
  recommended_preset: "recommended" | "fps" | "quality" | string;
  recommended_reason: string;
  telemetry_tips: string[];
};
export type GameOptimizeOutcome = {
  plan: GameOptimizationPlan;
  message: string;
};
export type Gpu = { name: string; vendor: string; vram_mb: number; driver_version: string; driver_date: string; resolution: string; refresh_hz: number; max_refresh_hz: number; rebar_mb?: number | null };
export type Hardware = {
  cpu: { name: string; cores: number; threads: number; max_mhz: number };
  gpus: Gpu[];
  ram: { total_gb: number; kind: string; configured_mts: number; rated_mts: number; sticks: { slot: string; capacity_gb: number; part_number: string }[] };
  motherboard: string; bios: string; os: string;
  disks: { name: string; kind: string; size_gb: number }[];
  volumes: { letter: string; size_gb: number; free_gb: number }[];
};
export type Diagnosis = { generated_at: string; score: number; hardware: Hardware; checks: Check[] };
export type Game = {
  id: string;
  name: string;
  launcher: string;
  install_dir: string;
  installed?: boolean;
  cover_url: string | null;
  hero_url?: string | null;
  square_url?: string | null;
  exe_path?: string | null;
  launch_args?: string[];
  custom?: boolean;
  genres?: string[];
  developer?: string | null;
  release_year?: string | null;
  playtime_mins?: number;
};
export type Metrics = {
  frames: number; duration_s: number; avg_fps: number; gameplay_avg_fps?: number | null;
  min_fps?: number | null; max_fps?: number | null;
  low1_fps: number; low01_fps: number;
  avg_frametime_ms: number; p99_frametime_ms: number; stutters: number; bottleneck: string;
  gpu_busy_pct: number | null; cpu_avg_pct?: number | null; vram_max_gb?: number | null; timeline: number[];
};
export type Session = { id: string; game_id: string; game_name: string; exe: string; started_at: string; ended_at: string; label: string; metrics: Metrics };
export type CaptureStatus = { active: boolean; game_name: string; exe: string; pid: number; elapsed_s: number; elevated: boolean; last_error: string; fallback_active?: boolean; ad_hoc?: boolean };
export type ThemeId = "purple-orange";

export type ThemeMeta = {
  id: ThemeId;
  name: string;
  badge: string;
  official?: boolean;
  desc: string;
  bg: string;
  panel: string;
  line: string;
  txt: string;
  mut: string;
  pri: string;
  priRgb: string;
  priTint: string;
  sec: string;
  secRgb: string;
  secTint: string;
  wingL: string;
  wingLTop: string;
  wingR: string;
  wingRTop: string;
  inner: string;
};

export const THEME_META: Record<ThemeId, ThemeMeta> = {
  "purple-orange": {
    id: "purple-orange",
    name: "Roxo & Laranja",
    badge: "Oficial",
    official: true,
    desc: "Grafite neutro com destaque violeta e telemetria laranja",
    bg: "#141415",
    panel: "#19191b",
    line: "#2c2c30",
    txt: "#ededed",
    mut: "#85858b",
    pri: "#a855f7",
    priRgb: "168, 85, 247",
    priTint: "#e9d5ff",
    sec: "#ff7a18",
    secRgb: "255, 122, 24",
    secTint: "#ffd7b5",
    wingL: "#3a3152",
    wingLTop: "#776b96",
    wingR: "#3e2d3b",
    wingRTop: "#df8947",
    inner: "#1d1430",
  },
};

export const normalizeTheme = (_t?: string | null): ThemeId => "purple-orange";

export type OverlayStyle = "01" | "02" | "03" | "04" | "05" | "06";
export type OverlayPosition = "top-left" | "top-right" | "bottom-left" | "bottom-right";
export type OverlayConfig = {
  enabled: boolean;
  style: OverlayStyle;
  position: OverlayPosition;
  opacity: number;
  scale?: number;
  show_gpu_details?: boolean;
  show_cpu_details?: boolean;
  show_ram?: boolean;
  show_frametime_graph?: boolean;
  show_api?: boolean;
  rtss_bridge?: boolean;
};
export type OverlayRuntime = {
  config: OverlayConfig;
  theme?: ThemeId | string;
  refresh_hz?: number;
  preview: boolean;
  visible: boolean;
};
export type CompanionStatus = {
  afterburner_running: boolean;
  rtss_running: boolean;
  rtss_other_osd_active?: boolean;
};
export type LiveTelemetry = {
  active: boolean;
  preview: boolean;
  game_name: string;
  elapsed_s: number;
  total_frames?: number;
  fps: number;
  low1_fps: number;
  low01_fps: number;
  frametime_ms: number;
  gpu_pct: number | null;
  gpu_temp_c?: number | null;
  gpu_clock_mhz?: number | null;
  gpu_power_w?: number | null;
  gpu_fan_pct?: number | null;
  cpu_pct: number | null;
  cpu_temp_c?: number | null;
  cpu_clock_mhz?: number | null;
  cpu_power_w?: number | null;
  vram_gb: number | null;
  ram_used_gb?: number | null;
  ram_total_gb?: number | null;
  graphics_api?: string | null;
  resolution?: string | null;
  fps_source?: string;
  refresh_hz?: number;
  bottleneck: string;
  stutters: number;
  stutter_ms: number | null;
  fallback_mode: boolean;
  history_ms: number[];
};
export type MetadataSourcesConfig = {
  steam: boolean;
  xbox: boolean;
  gog: boolean;
  launchbox: boolean;
  cheapshark: boolean;
  steamgriddb_key: string;
  rawg_key: string;
};
export type MetadataCandidate = {
  source: string;
  title: string;
  cover_url: string | null;
  hero_url: string | null;
  genres: string[];
  developer: string | null;
  release_year: string | null;
};
export type GameMetadataInput = {
  cover_url: string | null;
  hero_url: string | null;
  genres: string[];
  developer: string | null;
  release_year: string | null;
  source?: string | null;
  manual?: boolean;
};
export type RefreshMetadataResult = {
  updated: number;
  total: number;
  missing: number;
  games: Game[];
};
export type OptimizedGameProfile = {
  game_id: string;
  preset: string;
  applied_at: string;
};

export type DetectedLibrarySources = {
  playnite_installed: boolean;
  gog_galaxy_installed: boolean;
  steam_id: string | null;
};

export type StoreConnectorStatus = {
  store: string;
  label: string;
  connected: boolean;
  account_name: string | null;
  game_count: number;
  synced_at: string | null;
  can_silent_refresh: boolean;
};

export type StoreConnectorEvent = {
  store: string;
  ok: boolean;
  message: string;
  game_count: number;
  account_name: string | null;
};

export type LibraryIntegrationsConfig = {
  import_uninstalled: boolean;
  steam: boolean;
  epic: boolean;
  gog: boolean;
  ea: boolean;
  ubisoft: boolean;
  xbox: boolean;
  battlenet: boolean;
  riot: boolean;
  amazon: boolean;
  itch: boolean;
  rockstar: boolean;
  minecraft: boolean;
  emulators?: boolean;
  custom_scan_dirs?: string[];
  sync_gog_galaxy: boolean;
  sync_playnite: boolean;
  steam_id: string;
  steam_api_key: string;
};

export type Config = {
  auto_monitor: boolean;
  user_name: string;
  animations: boolean;
  theme?: ThemeId | string;
  overlay?: OverlayConfig;
  metadata_sources?: MetadataSourcesConfig;
  library_integrations?: LibraryIntegrationsConfig;
};

export type LaunchOutcome = {
  game_name: string;
  started_capture: boolean;
  measure: boolean;
};

export type UpdateStatus = {
  state: "idle" | "checking" | "downloading" | "ready" | "installing" | "up_to_date" | "error";
  current_version: string;
  version: string | null;
  notes: string | null;
  downloaded: number;
  total: number | null;
  pct: number;
  error: string | null;
  last_checked: string | null;
  install_on_game_exit: boolean;
};

export const api = {
  runDiagnosis: () => invoke<Diagnosis>("run_diagnosis"),
  getDiagnosis: () => invoke<Diagnosis | null>("get_diagnosis"),
  listAppliedTweaks: () => invoke<TweakBackup[]>("list_applied_tweaks"),
  applyTweak: (id: string) => invoke<TweakOutcome>("apply_tweak", { id }),
  applyAllSafeTweaks: () => invoke<TweakOutcome>("apply_all_safe_tweaks"),
  revertTweak: (id: string) => invoke<TweakOutcome>("revert_tweak", { id }),
  revertAllTweaks: () => invoke<TweakOutcome>("revert_all_tweaks"),
  listOptimizedGames: () => invoke<string[]>("list_optimized_games"),
  listOptimizedProfiles: () => invoke<Record<string, OptimizedGameProfile>>("list_optimized_profiles"),
  getGameOptimization: (gameId: string, preset: string) =>
    invoke<GameOptimizationPlan>("get_game_optimization", { gameId, preset }),
  applyGameOptimization: (gameId: string, preset: string) =>
    invoke<GameOptimizeOutcome>("apply_game_optimization", { gameId, preset }),
  revertGameOptimization: (gameId: string, preset: string) =>
    invoke<GameOptimizeOutcome>("revert_game_optimization", { gameId, preset }),
  listGames: (refresh = false) => invoke<Game[]>("list_games", { refresh }),
  pickGameExe: () => invoke<string | null>("pick_game_exe"),
  pickFolder: () => invoke<string | null>("pick_folder"),
  addCustomGame: (name: string, path: string) => invoke<Game[]>("add_custom_game", { name, path }),
  removeCustomGame: (id: string) => invoke<Game[]>("remove_custom_game", { id }),
  refreshMetadata: (force = false) => invoke<RefreshMetadataResult>("refresh_metadata", { force }),
  searchGameMetadata: (query: string) => invoke<MetadataCandidate[]>("search_game_metadata", { query }),
  applyGameMetadata: (gameId: string, meta: GameMetadataInput) =>
    invoke<Game[]>("apply_game_metadata", { gameId, meta }),
  captureStatus: () => invoke<CaptureStatus>("capture_status"),
  startCapture: (gameId: string) => invoke<CaptureStatus>("start_capture", { gameId }),
  stopCapture: () => invoke<Session | null>("stop_capture"),
  listSessions: () => invoke<Session[]>("list_sessions"),
  deleteSession: (id: string) => invoke<void>("delete_session", { id }),
  labelSession: (id: string, label: string) => invoke<void>("label_session", { id, label }),
  getConfig: () => invoke<Config>("get_config"),
  setConfig: (config: Config) => invoke<void>("set_config", { config }),
  overlayRuntime: () => invoke<OverlayRuntime>("overlay_runtime"),
  overlayTelemetry: () => invoke<LiveTelemetry | null>("overlay_telemetry"),
  getCompanionStatus: () => invoke<CompanionStatus>("get_companion_status"),
  setOverlayPreview: (enabled: boolean) => invoke<OverlayRuntime>("set_overlay_preview", { enabled }),
  triggerOverlayStutter: () => invoke<void>("trigger_overlay_stutter"),
  generateReport: (open = true) => invoke<string>("generate_report", { open }),
  openDataFolder: () => invoke<void>("open_data_folder"),
  openLogsFolder: () => invoke<void>("open_logs_folder"),
  getRecentLogs: (maxLines = 150) => invoke<string>("get_recent_logs", { maxLines }),
  logFrontendError: (source: string, message: string) =>
    invoke<void>("log_frontend_error", { source, message }).catch(() => {}),
  launchGame: (gameId: string, measure: boolean) => invoke<LaunchOutcome>("launch_game", { gameId, measure }),
  installGame: (gameId: string) => invoke<string>("install_game", { gameId }),
  syncLibraries: () => invoke<Game[]>("sync_libraries"),
  detectSteamAccount: () => invoke<string | null>("detect_steam_account"),
  detectLibrarySources: () => invoke<DetectedLibrarySources>("detect_library_sources"),
  listStoreConnectors: () => invoke<StoreConnectorStatus[]>("list_store_connectors"),
  connectStoreAccount: (store: string, forceLogin = false) =>
    invoke<void>("connect_store_account", { store, forceLogin }),
  disconnectStoreAccount: (store: string) => invoke<Game[]>("disconnect_store_account", { store }),
  openGameFolder: (gameId: string) => invoke<void>("open_game_folder", { gameId }),
  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (enabled: boolean) => invoke<boolean>("set_autostart", { enabled }),
  getUpdateStatus: () => invoke<UpdateStatus>("get_update_status"),
  checkForUpdates: (force = false) => invoke<UpdateStatus>("check_for_updates", { force }),
  installPendingUpdate: () => invoke<void>("install_pending_update"),
  setUpdateOnGameExit: (enabled: boolean) => invoke<UpdateStatus>("set_update_on_game_exit", { enabled }),
  setConsoleModeActive: (active: boolean) => invoke<void>("set_console_mode_active", { active }),
  saveShareCard: (filename: string, pngBytes: number[]) =>
    invoke<string>("save_share_card", { filename, pngBytes }),
};

export const fmt = (n: number, d = 0) =>
  Number(n || 0).toLocaleString("pt-BR", { minimumFractionDigits: d, maximumFractionDigits: d });

/** Exibe a versão limpa (ex.: `v0.3.2`), ocultando o sufixo interno de build (`-1`, `+...`) da UI. */
export function formatVersionBuild(ver?: string | null): string {
  const clean = (ver || "0.3.2").replace(/^v/i, "").replace(/[-+].*$/, "").trim();
  return `v${clean}`;
}

/** Rótulo claro para uma atualização disponível: destaca o build quando a versão base coincide (ex.: `v0.3.2 · build 19`). */
export function formatUpdateLabel(current?: string | null, next?: string | null): string {
  const cleanNext = (next || "0.3.2").replace(/^v/i, "").trim();
  const cleanCur = (current || "0.3.2").replace(/^v/i, "").trim();
  const [nextBase, nextPre] = cleanNext.split(/[-+]/);
  const [curBase] = cleanCur.split(/[-+]/);
  if (nextPre && nextBase === curBase && /^\d+$/.test(nextPre)) {
    return `v${nextBase} · build ${Number(nextPre)}`;
  }
  return `v${nextBase}`;
}
