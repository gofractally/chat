// Supervisor owns authenticated WebRTC data channels. The page binds
// logical Chat sessions to their actual DTLS fingerprints. Only accepted
// calls create a separate media connection, verified by the same plugin.
import type { Connection, ConvLine, Hex, Page } from "../plugin";

// ------------------------------------------------ what the plugin tells the page

export type RtcEvents = {
    call_send: { to: string; instance: string; kind: string; token: string; data: Uint8Array };
    /** Make an offer to that device (non-trickle: gather ICE, at most 2 s, then `rtc_local`). */
    rtc_offer: { cid: Uint8Array; account: string; device: Hex };
    /** Take this offer and make an answer (`rtc_local`). */
    rtc_answer: { cid: Uint8Array; account: string; device: Hex; sdp: string };
    /** Take this answer. */
    rtc_accept: { cid: Uint8Array; sdp: string };
    /** Send these bytes (hex) over the connection's data channel: one frame, at most 16 KiB. */
    rtc_send: { cid: Uint8Array; bytes: Uint8Array };
    rtc_message: { cid: Uint8Array; bytes: Uint8Array };
    rtc_close: { cid: Uint8Array };
    /** Begin media negotiation or apply a description after acceptance. */
    call_sdp: { call: Hex; cid: string; kind: "start" | "offer" | "answer"; sdp: string };
};

// ------------------------------------------------ what the page tells the plugin

type In<A extends object, R = null> = { args: A; result: R };

export type RtcMethods = {
    rtc_instance: In<{ cid: Uint8Array }, string>;
    rtc_read: In<{ cid: Uint8Array; conv: Uint8Array; id: Uint8Array }>;
    call_in: In<{ from: string; instance: string; kind: string; token: string; data: Uint8Array }>;
    /** The offer or answer this page made for `cid`, ICE gathered. */
    rtc_local: In<{ cid: Uint8Array; sdp: string }>;
    /** The data channel is open; the two DTLS fingerprints (SHA-256, hex of 32 bytes) of the SDP actually applied. */
    rtc_open: In<{ cid: Uint8Array; fp_local: Uint8Array; fp_remote: Uint8Array }>;
    /** One frame that came over the channel (hex). */
    rtc_frame: In<{ cid: Uint8Array; bytes: Uint8Array }>;
    rtc_closed: In<{ cid: Uint8Array }>;
    rtc_failed: In<{ cid: Uint8Array }>;
    /**
     * Whether the introducer can be reached now (in the dock, with somebody signed in). Said at every start of the
     * page: the plugin outlives a page, and the connections of the page before went with it.
     */
    intro_state: In<{ up: boolean }>;
    /** Presence explicitly shared through Home, up to 64 accounts. */
    presence: In<{ accounts: { account: string; online: boolean }[] }>;
    /** The offer or answer this page made for a call's media on `cid`, with the fingerprints of the SDP in use. */
    call_sdp: In<{ call: Hex; cid: string; kind: "offer" | "answer" | "bind"; sdp: string; fp_local: Uint8Array; fp_remote: Uint8Array }>;
};

/** The four calls about a call that the module makes for the components (the press is its gesture for the media). */
export type CallMethods = {
    call_start: In<{ conv: Hex; video: boolean }, Hex>;
    call_accept: In<{ call: Hex }>;
    call_decline: In<{ call: Hex }>;
    call_hangup: In<{ call: Hex }>;
};

/** The one read the module makes: whose presence to ask (the accounts at the top of the list). */
export type ListMethods = {
    conversations: In<{ page: Page }, Connection<ConvLine>>;
};

/** What the module hears: its own events, and that the plugin's status changed (the chat key was opened or published). */
type Heard = RtcEvents & { status: Record<string, never> };

type Calls = RtcMethods & CallMethods & ListMethods;

/** The plugin, as the rtc module needs it: these events and methods and no others. */
export interface RtcPlugin {
    call<K extends keyof Calls>(method: K, args: Calls[K]["args"]): Promise<Calls[K]["result"]>;
    on<K extends keyof Heard>(event: K, handler: (args: Heard[K]) => void): () => void;
}

/** The STUN and TURN servers a connection may try: `dock.peer.iceServers()`, and nothing else. Empty lists today (host candidates only). */
export type IceServers = { stun: string[]; turn: { urls: string | string[]; username: string; credential: string; expires: number }[] };

// ------------------------------------------------ what the components have

/** How a connection's bytes travel, from the connection's own statistics; null: not known (yet), and nothing is said. */
export type CallRoute = "direct" | "relayed" | null;

/** What the page draws of a call's media. The call's STATE and whether it is VERIFIED are the plugin's `call` event, never this. */
export type CallMedia = {
    muted: boolean;
    /** This device's camera is being sent. */
    camera: boolean;
    route: CallRoute;
};

export interface Rtc {
    rooms?: import("../rooms/controller").RoomController;
    availability?(account: string): "online" | "away" | "hidden";
    status?(account: string): Promise<"online" | "away" | "hidden">;
    background?(op: "request" | "settings" | "status"): Promise<string>;
    seen?(account: string, conv: string, id: string): Promise<boolean>;
    /**
     * Begins: hears the plugin's `rtc_*` and `call_sdp` events and reports back, for as long as the
     * page is shown as `user`. Returns how to stop (the session ended, the page goes).
     */
    start(plugin: RtcPlugin, user: string): () => void;

    /** Begin ringing. No microphone or camera is requested. */
    startCall(conv: Hex, video: boolean): Promise<Hex>;
    /** Accept and verify the connection. Microphone and camera remain off. */
    accept(call: Hex): Promise<void>;
    /** Decline a call that rings here: `call_decline`. */
    decline(call: Hex): Promise<void>;
    /** Hang up, or stop ringing: `call_hangup`; this device's media stops. */
    hangup(call: Hex): Promise<void>;
    setMuted(call: Hex, muted: boolean): void;
    setCamera(call: Hex, on: boolean): void;

    /** The media of a call as it is now. */
    media(call: Hex): CallMedia;
    /**
     * How the data channel to `account` travels: "relayed" where a TURN server carries it (the bytes are sealed
     * all the same), "direct" where the two devices reach each other; null: there is none, or it is not known.
     * WHETHER THERE IS A VERIFIED CHANNEL is the plugin's word (`ConvInfo.direct`), never this.
     */
    route(account: string): CallRoute;
    /** Told when `media(call)` of any call or `route(account)` of any account changed. Returns how to stop. */
    subscribe(listener: () => void): () => void;
    /**
     * WHERE A CALL'S PICTURES AND SOUND GO: the call bar hands over an empty element of its own for the call
     * while it is shown, and the module puts its `<video>` / `<audio>` elements in it (and takes them out again).
     * Returns how to give the element back.
     */
    attach(call: Hex, into: HTMLElement): () => void;
}
