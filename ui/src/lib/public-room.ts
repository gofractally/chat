// Mirrors chat-client-api/src/rooms.rs. Keep all IDs as u64 through the view.
// @ts-ignore Pinned PSIO runtime.
import { PsszSchema } from "../../psio/pssz.js";
import { accountPattern } from "./portrait";

const wire = new PsszSchema({
    u8: { Int: { bits: 8, isSigned: false } },
    u32: { Int: { bits: 32, isSigned: false } },
    u64: { Int: { bits: 64, isSigned: false } },
    bool: { Custom: { id: "bool", type: { Int: { bits: 1, isSigned: false } } } },
    text: { Custom: { id: "utf8", type: { List: "u8" } } },
    reaction: { Tuple: ["text", "u8"] },
    post: { Tuple: ["u64", "text", "text", "u32", "text", "u64", { List: "reaction" }] },
});
const address = wire.type({ Tuple: ["text", "text"] });
const page = wire.type({ Tuple: ["bool", "bool", { List: "post" }] });

export type Post = [id: bigint, author: string, via: string, sent: number, text: string, replyTo: bigint, reactions: [string, number][]];
export type PublicPage = { exists: boolean; closed: boolean; messages: Post[] };

export const validRoom = (owner: string, room: string) =>
    accountPattern.test(owner) && /^[a-z][a-z0-9-]{1,30}[a-z0-9]$/.test(room) && !room.includes("--");

export function roomQuery(owner: string, room: string) {
    if (!validRoom(owner, room)) throw Error("Check the room address.");
    const body = address.encode([owner, room]);
    const query = new Uint8Array(body.length + 4);
    query.set([65, 82, 48, 50]); // AR02
    query.set(body, 4);
    return query;
}

export function roomPage(bytes: Uint8Array): PublicPage {
    if (!(bytes instanceof Uint8Array) || bytes.length > 512 * 1024) throw Error("Invalid room snapshot");
    const [exists, closed, messages] = page.decode(bytes) as [boolean, boolean, Post[]];
    if (messages.length > 64) throw Error("Invalid room history");
    for (const [id, author, via, , , reply, reactions] of messages) {
        if (!id || reply >= id || !accountPattern.test(author) || !accountPattern.test(via) || reactions.length > 128 ||
            reactions.some(([actor, emoji]) => !accountPattern.test(actor) || emoji < 1 || emoji > 6)) throw Error("Invalid post");
    }
    return { exists, closed, messages };
}

// Optional display metadata only. AppStore serves the verified listing
// folder. The canonical service account remains visible even if renamed.
export async function appTitle(owner: string, signal: AbortSignal) {
    if (!accountPattern.test(owner) || owner.startsWith("#")) return;
    const reply = await fetch("/proxy/appstore/listing/" + owner + "/profile.json", {
        signal, mode: "same-origin", redirect: "error", referrerPolicy: "no-referrer", cache: "no-cache",
    });
    const limit = 65536;
    if (!reply.ok || reply.redirected || !reply.headers.get("content-type")?.startsWith("application/json") ||
        Number(reply.headers.get("content-length")) > limit) {
        await reply.body?.cancel();
        return;
    }
    const reader = reply.body?.getReader();
    if (!reader) return;
    let size = 0, json = "";
    const decoder = new TextDecoder("utf-8", { fatal: true });
    try {
        for (;;) {
            const { value, done } = await reader.read();
            if (done) break;
            size += value.length;
            if (size > limit) return;
            json += decoder.decode(value, { stream: true });
        }
        const name = JSON.parse(json + decoder.decode())?.name;
        if (typeof name === "string" && name.length <= 40 && !/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(name))
            return name.trim();
    } finally {
        await reader.cancel();
    }
}

const notice = wire.type({ Tuple: ["u64", "u64"] });
// Include the PSSZ tuple header in the transport and admission limits.
const noticeSize = notice.encode([0n, 0n]).length;

/** A tip asks the local Chat subscription to catch up. Only the plugin supplies posts. */
export async function liveRoom(owner: string, room: string, status: (text: string) => void, newer: (id: bigint) => void) {
    const sdk = "/common/common-lib.js";
    const { openRoom }: typeof import("@psibase/common-lib") = await import(sdk);
    if (typeof openRoom !== "function") throw Error("XRooms unavailable");
    const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", roomQuery(owner, room)));
    const topic = Array.from(digest.subarray(0, 15), b => b.toString(16).padStart(2, "0")).join("");
    let high = 0n;
    const channel = openRoom({
        chain: "x-rooms",
        ref: { room: topic, protocolOwner: "chat", protocolName: "public-posts", major: 1 },
        policy: { revision: 1, keep: 4, ttl: 10, maxBytes: noticeSize, every: 1000, perSecond: 2 },
        async admit(data, { available, now }) {
            if (data.length !== noticeSize) return;
            const [id, stamp] = notice.decode(data) as [bigint, bigint];
            const issuedAt = Number(stamp);
            if (!id || !available("tip", issuedAt) || issuedAt + 10000 <= now) return;
            return { identity: "tip", issuedAt, expires: issuedAt + 10000 };
        },
        receive(data) {
            const [id] = notice.decode(data) as [bigint, bigint];
            if (id > high) newer(id);
        },
        update({ joined, peers }) {
            status(!joined ? "Connecting" : peers ? peers + (peers === 1 ? " live link" : " live links") : "Waiting for peers");
        },
        report() { status("Peer updates offline"); },
    });
    return {
        seen(id: bigint, mine: boolean) {
            if (id <= high) return;
            high = id;
            if (mine && channel.ready() && channel.connections().length)
                void channel.publish(notice.encode([id, BigInt(Date.now())]), 10000).catch(() => {});
        },
        close: () => channel.close(),
    };
}
