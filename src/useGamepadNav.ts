import { useEffect, useRef, useState } from "react";

export type PadKind = "ps5" | "xbox" | "switch";
export type PadPreference = "auto" | PadKind;

export type GamepadAction =
  | "UP"
  | "DOWN"
  | "LEFT"
  | "RIGHT"
  | "ACCEPT"
  | "BACK"
  | "CARD"
  | "FAV"
  | "LB"
  | "RB"
  | "LT"
  | "RT"
  | "GUIDE";

export type GamepadState = {
  connected: boolean;
  count: number;
  deviceName: string;
  detectedKind: PadKind;
  effectiveKind: PadKind;
};

const PAD_PREF_KEY = "vonryx-console-pad-pref";

export function readPadPreference(): PadPreference {
  try {
    const v = localStorage.getItem(PAD_PREF_KEY);
    if (v === "ps5" || v === "xbox" || v === "switch" || v === "auto") return v;
  } catch {
    // ignore storage failures
  }
  return "auto";
}

export function writePadPreference(pref: PadPreference) {
  try {
    localStorage.setItem(PAD_PREF_KEY, pref);
  } catch {
    // ignore storage failures
  }
}

export function detectPadKind(idStr: string): PadKind {
  const s = (idStr || "").toLowerCase();
  if (
    s.includes("054c") ||
    s.includes("dualsense") ||
    s.includes("dualshock") ||
    s.includes("playstation") ||
    s.includes("sony") ||
    s.includes("wireless controller")
  ) {
    return "ps5";
  }
  if (
    s.includes("057e") ||
    s.includes("nintendo") ||
    s.includes("pro controller") ||
    s.includes("joy-con")
  ) {
    return "switch";
  }
  return "xbox";
}

function cleanPadLabel(idStr: string, kind: PadKind): string {
  const s = (idStr || "").toLowerCase();
  if (s.includes("dualsense")) return "PS5 DualSense";
  if (s.includes("dualshock")) return "PS4 DualShock";
  if (kind === "ps5") return "PlayStation";
  if (kind === "switch") return "Switch / Genérico";
  if (s.includes("xbox")) return "Xbox Controller";
  return "Controle XInput";
}

const STICK_DEADZONE = 0.55;
const REPEAT_INITIAL_MS = 320;
const REPEAT_STEP_MS = 135;

/**
 * Lê todos os controles conectados via W3C Gamepad API enquanto o Modo Console está ativo,
 * detecta automaticamente PS5/Xbox/Switch e traduz D-Pad, analógico esquerdo e botões em ações de navegação.
 */
export function useGamepadNav(
  active: boolean,
  preference: PadPreference,
  onAction: (action: GamepadAction) => void
): GamepadState {
  const actionRef = useRef(onAction);
  actionRef.current = onAction;

  const prefRef = useRef(preference);
  prefRef.current = preference;

  const [state, setState] = useState<GamepadState>({
    connected: false,
    count: 0,
    deviceName: "",
    detectedKind: "xbox",
    effectiveKind: preference === "auto" ? "xbox" : preference,
  });

  useEffect(() => {
    setState((prev) => ({
      ...prev,
      effectiveKind: preference === "auto" ? prev.detectedKind : preference,
    }));
  }, [preference]);

  useEffect(() => {
    if (!active) return;

    let rafId = 0;
    const prevButtons = new Map<number, boolean[]>();
    let heldDir: GamepadAction | null = null;
    let heldSince = 0;
    let lastRepeat = 0;
    let lastSig = "";

    const syncConnected = (pads: Gamepad[]) => {
      const first = pads[0];
      const detectedKind: PadKind = first ? detectPadKind(first.id) : "xbox";
      const deviceName = first ? cleanPadLabel(first.id, detectedKind) : "";
      const sig = `${pads.length}|${detectedKind}|${deviceName}|${prefRef.current}`;
      if (sig !== lastSig) {
        lastSig = sig;
        setState({
          connected: pads.length > 0,
          count: pads.length,
          deviceName,
          detectedKind,
          effectiveKind: prefRef.current === "auto" ? detectedKind : prefRef.current,
        });
      }
    };

    const tick = (now: number) => {
      const raw = navigator.getGamepads ? navigator.getGamepads() : [];
      const pads: Gamepad[] = [];
      for (let i = 0; i < raw.length; i++) {
        const gp = raw[i];
        if (gp && gp.connected) pads.push(gp);
      }
      syncConnected(pads);

      let frameDir: GamepadAction | null = null;

      for (const gp of pads) {
        const prev = prevButtons.get(gp.index) ?? [];
        const cur: boolean[] = [];

        const isDown = (idx: number) => {
          const b = gp.buttons[idx];
          return Boolean(b && (b.pressed || b.value > 0.5));
        };

        for (let b = 0; b < gp.buttons.length; b++) {
          cur[b] = isDown(b);
        }

        const edge = (idx: number) => cur[idx] && !prev[idx];

        if (edge(0)) actionRef.current("ACCEPT");
        else if (edge(1)) actionRef.current("BACK");
        else if (edge(2)) actionRef.current("CARD");
        else if (edge(3)) actionRef.current("FAV");
        else if (edge(4)) actionRef.current("LB");
        else if (edge(5)) actionRef.current("RB");
        else if (edge(6)) actionRef.current("LT");
        else if (edge(7)) actionRef.current("RT");
        else if (edge(9) || edge(16)) actionRef.current("GUIDE");

        // D-Pad + Left Stick directional input (dominant axis wins on diagonal tilt)
        const axX = gp.axes[0] ?? 0;
        const axY = gp.axes[1] ?? 0;
        if (cur[14]) frameDir = "LEFT";
        else if (cur[15]) frameDir = "RIGHT";
        else if (cur[12]) frameDir = "UP";
        else if (cur[13]) frameDir = "DOWN";
        else if (Math.abs(axX) > STICK_DEADZONE || Math.abs(axY) > STICK_DEADZONE) {
          if (Math.abs(axX) >= Math.abs(axY)) {
            frameDir = axX < 0 ? "LEFT" : "RIGHT";
          } else {
            frameDir = axY < 0 ? "UP" : "DOWN";
          }
        }

        prevButtons.set(gp.index, cur);
      }

      if (frameDir) {
        if (frameDir !== heldDir) {
          heldDir = frameDir;
          heldSince = now;
          lastRepeat = now;
          actionRef.current(frameDir);
        } else if (now - heldSince >= REPEAT_INITIAL_MS && now - lastRepeat >= REPEAT_STEP_MS) {
          lastRepeat = now;
          actionRef.current(frameDir);
        }
      } else {
        heldDir = null;
      }

      rafId = requestAnimationFrame(tick);
    };

    const onConn = () => {
      const raw = navigator.getGamepads ? navigator.getGamepads() : [];
      const pads: Gamepad[] = [];
      for (let i = 0; i < raw.length; i++) {
        const gp = raw[i];
        if (gp && gp.connected) pads.push(gp);
      }
      syncConnected(pads);
    };

    window.addEventListener("gamepadconnected", onConn);
    window.addEventListener("gamepaddisconnected", onConn);
    rafId = requestAnimationFrame(tick);

    return () => {
      cancelAnimationFrame(rafId);
      window.removeEventListener("gamepadconnected", onConn);
      window.removeEventListener("gamepaddisconnected", onConn);
    };
  }, [active]);

  return state;
}
