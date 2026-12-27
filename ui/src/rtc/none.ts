// UI test fallback with no WebRTC or media. Home uses supervisedRtc.
import type { Hex } from "../plugin";

import type { CallMedia, Rtc, RtcPlugin } from "./types";

/** What a module has of the calls, and how it is given the plugin (`bind`; undefined: the page goes). */
export type CallsOnly = Pick<Rtc, "startCall" | "accept" | "decline" | "hangup" | "setMuted" | "setCamera" | "media" | "subscribe" | "attach"> & {
    bind(plugin: RtcPlugin | undefined): void;
    /** Tells the listeners: something they draw changed. */
    told(): void;
};

export const callsOnly = (): CallsOnly => {
    let plugin: RtcPlugin | undefined;
    const media = new Map<Hex, CallMedia>();
    const listeners = new Set<() => void>();
    const of = (call: Hex): CallMedia => media.get(call) ?? { muted: false, camera: false, route: null };
    const told = () => {
        for (const listener of [...listeners]) listener();
    };
    const set = (call: Hex, patch: Partial<CallMedia>) => {
        media.set(call, { ...of(call), ...patch });
        told();
    };
    const need = () => {
        if (!plugin) throw new Error("Chat is still starting.");
        return plugin;
    };
    return {
        bind(to) {
            plugin = to;
            if (!to) media.clear();
        },
        told,
        startCall: async (conv, video) => need().call("call_start", { conv, video }),
        accept: async (call) => void (await need().call("call_accept", { call })),
        decline: async (call) => void (await need().call("call_decline", { call })),
        hangup: async (call) => void (await need().call("call_hangup", { call })),
        setMuted: (call, muted) => set(call, { muted }),
        setCamera: (call, camera) => set(call, { camera }),
        media: of,
        subscribe(listener) {
            listeners.add(listener);
            return () => void listeners.delete(listener);
        },
        attach: () => () => undefined,
    };
};

export const noRtc = (): Rtc => {
    const calls = callsOnly();
    return {
        ...calls,
        start(to) {
            calls.bind(to);
            void to.call("intro_state", { up: false }).catch(() => undefined);
            const failed = ({ cid }: { cid: Uint8Array }) => void to.call("rtc_failed", { cid }).catch(() => undefined);
            const stops = [to.on("rtc_offer", failed), to.on("rtc_answer", failed)];
            return () => {
                stops.forEach((stop) => stop());
                calls.bind(undefined);
            };
        },
        route: () => null,
    };
};
