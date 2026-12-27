// The store, plugin and peer link deal in bytes. Only the view needs stable
// primitive keys for lookup, React reconciliation and /c/:id addresses.
// Project *named* identifiers here. Never walk or convert opaque payloads.
import {fromHex, toHex, type Methods, type Events, type ChatPlugin} from "./plugin";

type IdField = "call" | "conv" | "id" | "target" | "reply_to" | "device" | "picture" | "hash" | "token";
type Wire<T> = T extends Uint8Array ? T : T extends object
    ? { [P in keyof T]: P extends IdField ? Exclude<T[P], string> | Uint8Array
        : P extends "parents" ? Uint8Array[] : Wire<T[P]> } : T;
type DirectId = "send_text" | "open_dm" | "create_group" | "call_start";
type Args<K extends keyof Methods> = Wire<Methods[K]["args"]> extends infer A extends object
    ? K extends "call_in" ? Omit<A, "token"> & {token: Uint8Array | null}
    : A : never;
type Result<K extends keyof Methods> = K extends DirectId ? Uint8Array :
    K extends "room_tips" | "room_missing" ? Uint8Array[] :
    Wire<Methods[K]["result"]>;
export type Calls = {[K in keyof Methods]: {args: Args<K>; result: Result<K>} };
export type Signals = {[K in keyof Events]: Wire<Events[K]> };

export function argumentsFor<K extends keyof Methods>(method: K, args: Methods[K]["args"]): Args<K> {
    const out: Record<string, unknown> = {...args};
    for (const key of ["call", "conv", "id", "target", "reply_to", "token"]) {
        const value = out[key];
        if (typeof value !== "string") continue;
        if (key === "token" && value === "" && method === "call_in") { out[key] = null; continue; }
        if (value.length !== 32) throw Error("Invalid Chat identifier");
        out[key] = fromHex(value);
    }
    return out as Args<K>;
}

// The codec has already validated the result against the plugin's schema.
// These records belong to this call. Preserve byte views for media, sealed
// seeds, signed posts, reservations, fingerprints, receipts and SDP.
function keys(row: object) {
    const item = row as Record<string, unknown>;
    for (const key of ["call", "conv", "id", "reply_to", "device", "picture", "hash", "token"]) {
        const value = item[key];
        if (value instanceof Uint8Array) item[key] = toHex(value);
    }
    if (Array.isArray(item.parents)) item.parents = item.parents.map(toHex);
}
export function viewResult<K extends keyof Methods>(method: K, value: Result<K>): Methods[K]["result"] {
    switch (method) {
        case "send_text": case "open_dm": case "create_group": case "call_start":
            return toHex(value as Uint8Array);
        case "room_tips": case "room_missing":
            return (value as Uint8Array[]).map(toHex);
        case "messages": case "conversations": case "rooms":
            for (const edge of (value as {edges: {node: object}[]}).edges) keys(edge.node);
            break;
        case "channels": case "room_range":
            for (const row of value as object[]) keys(row);
            break;
        default:
            if (value && typeof value === "object" && !Array.isArray(value) && !ArrayBuffer.isView(value)) keys(value);
    }
    return value as Methods[K]["result"];
}
export function viewSignal<K extends keyof Events>(value: Signals[K]): Events[K] {
    keys(value);
    return value as Events[K];
}
export function project(client: {
    call<K extends keyof Calls>(method: K, args: Calls[K]["args"]): Promise<Calls[K]["result"]>;
    on<K extends keyof Signals>(name: K, callback: (value: Signals[K]) => void): () => void;
}): Pick<ChatPlugin, "call" | "on"> {
    return {
        async call(method, args) { return viewResult(method, await client.call(method, argumentsFor(method, args))); },
        on(name, handler) { return client.on(name, value => handler(viewSignal<typeof name>(value))); },
    };
}
