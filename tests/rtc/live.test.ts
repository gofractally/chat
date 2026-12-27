import { suite } from "../spec";
const { afterEach, beforeEach, describe, expect, it, vi } = suite("rtc/live");

import { GATHER_MS, MAX_SDP, configOf, fingerprintOf, fitted, gathered, routeOf } from "../../ui/src/rtc/live";

const FP_A = Array.from({ length: 32 }, (_, i) => (i + 1).toString(16).padStart(2, "0").toUpperCase()).join(":");
const FP_B = Array.from({ length: 32 }, (_, i) => (i + 0x41).toString(16).padStart(2, "0").toUpperCase()).join(":");
const hexOf = (fp: string) => fp.replace(/:/g, "").toLowerCase();
const sdpOf = (fp: string, more = "") =>
    `v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\na=fingerprint:sha-256 ${fp}\r\nm=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\n${more}`;

class Target {
    private heard = new Map<string, Set<(event: unknown) => void>>();
    addEventListener(type: string, listener: (event: unknown) => void) {
        if (!this.heard.has(type)) this.heard.set(type, new Set());
        this.heard.get(type)!.add(listener);
    }
    removeEventListener(type: string, listener: (event: unknown) => void) {
        this.heard.get(type)?.delete(listener);
    }
    fire(type: string, event: object = {}) {
        for (const listener of [...(this.heard.get(type) ?? [])]) listener(event);
    }
    listeners(type: string) {
        return this.heard.get(type)?.size ?? 0;
    }
}

class Pc extends Target {
    iceGatheringState = "new";
    stats: Record<string, unknown>[] = [];
    constructor(public config: RTCConfiguration) {
        super();
    }
    async setLocalDescription(_d: { type: string; sdp: string }) {
        this.iceGatheringState = "gathering";
    }
    gathers() {
        this.iceGatheringState = "complete";
        this.fire("icegatheringstatechange");
    }
    async getStats() {
        return { forEach: (each: (one: Record<string, unknown>) => void) => this.stats.forEach(each) };
    }
}

const settle = async () => {
    for (let i = 0; i < 30; ++i) await Promise.resolve();
};

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

describe("what is read from a description", () => {
    it("reads the SHA-256 fingerprint as hex of 32 bytes, whatever its case and wherever it stands", () => {
        expect(fingerprintOf(sdpOf(FP_A))).toBe(hexOf(FP_A));
        expect(fingerprintOf(`v=0\nm=application 9 x\nA=FINGERPRINT:SHA-256 ${FP_A.toLowerCase()}\n`)).toBe(hexOf(FP_A));
        // The same one said twice (for the session and for the media) is one.
        expect(fingerprintOf(sdpOf(FP_A, `a=fingerprint:sha-256 ${FP_A}\r\n`))).toBe(hexOf(FP_A));
    });

    it("says nothing where there is none, where it is another hash's or size, or where two differ", () => {
        expect(fingerprintOf(undefined)).toBeNull();
        expect(fingerprintOf("v=0\r\n")).toBeNull();
        expect(fingerprintOf(`a=fingerprint:sha-1 ${FP_A.slice(0, 59)}\r\n`)).toBeNull();
        expect(fingerprintOf(`a=fingerprint:sha-256 ${FP_A.slice(0, 59)}\r\n`)).toBeNull();
        expect(fingerprintOf(`a=fingerprint:sha-256 ${FP_A.replace("01", "ZZ")}\r\n`)).toBeNull();
        expect(fingerprintOf(sdpOf(FP_A, `a=fingerprint:sha-256 ${FP_B}\r\n`))).toBeNull();
    });

    it("gives a connection the dock's servers and no others", () => {
        expect(configOf({ stun: [], turn: [] })).toEqual({ iceServers: [] });
        expect(
            configOf({
                stun: ["stun:node.example:3478"],
                turn: [{ urls: ["turn:node.example:3478"], username: "u", credential: "c", expires: 9 }],
            }),
        ).toEqual({
            iceServers: [{ urls: "stun:node.example:3478" }, { urls: ["turn:node.example:3478"], username: "u", credential: "c" }],
        });
    });

    it("says how the bytes travel by the candidate pair in use", async () => {
        const pc = new Pc({});
        expect(await routeOf(pc as unknown as RTCPeerConnection)).toBeNull();
        pc.stats = [
            { type: "transport", id: "t", selectedCandidatePairId: "p2" },
            { type: "candidate-pair", id: "p1", localCandidateId: "r", remoteCandidateId: "h2" },
            { type: "candidate-pair", id: "p2", localCandidateId: "h1", remoteCandidateId: "h2" },
            { type: "local-candidate", id: "h1", candidateType: "host" },
            { type: "local-candidate", id: "r", candidateType: "relay" },
            { type: "remote-candidate", id: "h2", candidateType: "srflx" },
        ];
        expect(await routeOf(pc as unknown as RTCPeerConnection)).toBe("direct");
        pc.stats[0].selectedCandidatePairId = "p1";
        expect(await routeOf(pc as unknown as RTCPeerConnection)).toBe("relayed");
    });
});

describe("a description with its candidates", () => {
    it("is waited for until gathering is complete, and no longer", async () => {
        const pc = new Pc({});
        await pc.setLocalDescription({ type: "offer", sdp: sdpOf(FP_A) });
        let done = false;
        void gathered(pc as unknown as RTCPeerConnection).then(() => (done = true));
        await vi.advanceTimersByTimeAsync(GATHER_MS / 2);
        expect(done).toBe(false);
        pc.gathers();
        await settle();
        expect(done).toBe(true);
        expect(pc.listeners("icegatheringstatechange") + pc.listeners("icecandidate")).toBe(0);
    });

    it("is taken as it is when the time is up, and at once when the last candidate (null) is told or all are there already", async () => {
        const slow = new Pc({});
        let done = 0;
        void gathered(slow as unknown as RTCPeerConnection).then(() => done++);
        await vi.advanceTimersByTimeAsync(GATHER_MS - 1);
        expect(done).toBe(0);
        await vi.advanceTimersByTimeAsync(1);
        expect(done).toBe(1);
        const last = new Pc({});
        void gathered(last as unknown as RTCPeerConnection).then(() => done++);
        last.fire("icecandidate", { candidate: { candidate: "a" } });
        await settle();
        expect(done).toBe(1);
        last.fire("icecandidate", { candidate: null });
        await settle();
        expect(done).toBe(2);
        const ready = new Pc({});
        ready.iceGatheringState = "complete";
        await gathered(ready as unknown as RTCPeerConnection);
    });

    it("sends a large description whole, and leaves out candidates only above what the plugin takes: the last of the kind there are most of", async () => {
        const candidate = (n: number, kind: string) =>
            `a=candidate:${n} 1 udp ${2_000_000_000 - n} 10.${n % 250}.${(n >> 3) % 250}.${(n * 7) % 250} ${40_000 + n} typ ${kind}${kind === "host" ? "" : " raddr 10.0.0.1 rport 9"}\r\n`;
        const withHosts = (hosts: number) =>
            Array.from({ length: hosts }, (_, n) => candidate(n, "host")).join("") +
            candidate(900, "srflx") +
            candidate(901, "relay") +
            candidate(902, "relay") +
            "a=end-of-candidates\r\n";
        const whole = { sdp: sdpOf(FP_A, withHosts(150)) };
        expect(whole.sdp.length).toBeGreaterThan(8_000);
        const full = sdpOf(FP_A, withHosts(700));
        const cut = { sdp: fitted(full) };
        expect(full.length).toBeGreaterThan(40_000);
        expect(cut.sdp.length).toBeLessThanOrEqual(MAX_SDP);
        expect(cut.sdp.length).toBeGreaterThan(MAX_SDP - 100);
        const kept = cut.sdp.split("\r\n");
        const lines = full.split("\r\n");
        // What is left is the description's lines in their order, less some candidates ...
        expect(kept.every((line) => lines.includes(line))).toBe(true);
        expect(lines.filter((line) => !kept.includes(line)).every((line) => line.startsWith("a=candidate:") && line.endsWith("typ host"))).toBe(
            true,
        );
        // ... the FIRST hosts, with no gap; the reflexive one, both relays, the fingerprint, the end mark.
        const hosts = kept.filter((line) => line.endsWith("typ host"));
        expect(hosts).toEqual(lines.filter((line) => line.endsWith("typ host")).slice(0, hosts.length));
        expect(hosts.length).toBeGreaterThan(100);
        expect(kept.filter((line) => / typ (srflx|relay) /.test(line))).toHaveLength(3);
        expect(fingerprintOf(cut.sdp)).toBe(fingerprintOf(full));
        expect(kept).toContain("a=end-of-candidates");
        // A description that fits is not touched; one with nothing to leave out is handed on as it is (the plugin refuses it).
        expect(fitted(whole.sdp)).toBe(whole.sdp);
        expect(fitted("v=0\r\n" + "a=x:".padEnd(13_000, "y"))).toHaveLength(13_005);
    });
});
