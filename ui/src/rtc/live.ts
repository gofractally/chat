// Helpers for direct media and the DTLS binding of a Supervisor channel.
import type { Hex } from "../plugin";
import type { CallRoute, IceServers } from "./types";

/** How long the candidates are gathered for before the description is sent as it is. */
export const GATHER_MS = 2000;
/** How long a connection may take from its first step to an open channel. */
export const OPEN_MS = 20_000;
/** The most bytes of one frame (chat-core `MAX_FRAME`): a larger one ends the connection. */
export const MAX_FRAME = 16 * 1024;
/** The most bytes of a description the plugin takes (`chat_core::wire::MAX_SDP`). */
export const MAX_SDP = 12_000;

/**
 * A DESCRIPTION THAT FITS. One of up to `MAX_SDP` bytes goes as it is (the plugin sends an introduction larger
 * than the introducer passes at once in parts: nothing is cut for that). A machine with very many addresses can
 * gather more candidates than that: then candidates are left out, one at a time, each time the LAST one of the
 * kind (host, srflx, prflx, relay) there are most of, until it fits. So every kind that was gathered stays, the
 * first of each longest, and what is left out is one of many alike. Nothing else of the description is touched.
 */
export const fitted = (sdp: string): string => {
    const size = (text: string) => new TextEncoder().encode(text).length;
    let over = size(sdp) - MAX_SDP;
    if (over <= 0) return sdp;
    const lines = sdp.split("\r\n");
    const kindOf = (line: string) => (line.startsWith("a=candidate:") ? (/ typ (\S+)/.exec(line)?.[1] ?? "?") : null);
    const byKind = new Map<string, number[]>();
    lines.forEach((line, at) => {
        const kind = kindOf(line);
        if (kind !== null) byKind.set(kind, [...(byKind.get(kind) ?? []), at]);
    });
    const out = new Set<number>();
    while (over > 0) {
        const most = [...byKind.values()].reduce<number[]>((most, of) => (of.length > most.length ? of : most), []);
        const at = most.pop();
        if (at === undefined) break;
        out.add(at);
        over -= size(lines[at]) + 2;
    }
    return lines.filter((_, at) => !out.has(at)).join("\r\n");
};

export const fingerprintOf = (sdp: string | undefined | null): Hex | null => {
    let found: string | null = null;
    for (const line of (sdp ?? "").split(/\r?\n/)) {
        const said = /^a=fingerprint:\s*(\S+)\s+(\S+)\s*$/i.exec(line);
        if (!said || said[1].toLowerCase() !== "sha-256") continue;
        if (!/^[0-9a-f]{2}(:[0-9a-f]{2}){31}$/i.test(said[2])) return null;
        const hex = said[2].replace(/:/g, "").toLowerCase();
        if (found !== null && found !== hex) return null;
        found = hex;
    }
    return found;
};

/** A description with its candidates: when gathering is complete, or after `ms` with what there is. */
export const gathered = (pc: RTCPeerConnection, ms = GATHER_MS): Promise<void> =>
    new Promise((resolve) => {
        if (pc.iceGatheringState === "complete") return resolve();
        const done = () => {
            clearTimeout(timer);
            pc.removeEventListener("icegatheringstatechange", changed);
            pc.removeEventListener("icecandidate", candidate);
            resolve();
        };
        const changed = () => pc.iceGatheringState === "complete" && done();
        // (The candidate that is null is the last.)
        const candidate = (event: Event) => (event as RTCPeerConnectionIceEvent).candidate === null && done();
        const timer = setTimeout(done, ms);
        pc.addEventListener("icegatheringstatechange", changed);
        pc.addEventListener("icecandidate", candidate);
    });

/** The dock's servers as a connection takes them. */
export const configOf = (ice: IceServers): RTCConfiguration => ({
    iceServers: [...ice.stun.map((urls) => ({ urls })), ...ice.turn.map((turn) => ({ urls: turn.urls, username: turn.username, credential: turn.credential }))],
});

/** How the connection's bytes travel: by the candidate pair in use. */
export const routeOf = async (pc: RTCPeerConnection): Promise<CallRoute> => {
    try {
        const stats = await pc.getStats();
        const all: Record<string, unknown>[] = [];
        stats.forEach((one: Record<string, unknown>) => all.push(one));
        const transport = all.find((s) => s.type === "transport" && typeof s.selectedCandidatePairId === "string");
        const pair = all.find((s) => s.type === "candidate-pair" && (transport ? s.id === transport.selectedCandidatePairId : s.nominated === true && s.state === "succeeded"));
        if (!pair) return null;
        const kind = (id: unknown) => all.find((s) => s.id === id)?.candidateType;
        const local = kind(pair.localCandidateId);
        const remote = kind(pair.remoteCandidateId);
        if (typeof local !== "string" || typeof remote !== "string") return null;
        return local === "relay" || remote === "relay" ? "relayed" : "direct";
    } catch {
        return null;
    }
};
