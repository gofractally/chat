import type { ChatPlugin } from "../plugin";
import { isHint, decodeFrame } from "./wire";

type Plugin = Pick<ChatPlugin, "call">;

// Reuse live routes locally. Never broadcast room lists to peers.
export function discovery(api: Plugin) {
    const links = new Map<string, Set<string>>();
    const tags = new Map<bigint, string>();
    function release(name: string, account: string) {
        const rooms = links.get(account);
        rooms?.delete(name);
        if (!rooms?.size) links.delete(account);
    }
    const key = (bytes: Uint8Array, offset = 0) => new DataView(bytes.buffer, bytes.byteOffset + offset, 8).getBigUint64(0);
    return {
        bind(name: string, tag: Uint8Array) {
            const id = key(tag);
            if (tags.has(id)) throw Error("This room conflicts with a live room. Close the other room first.");
            tags.set(id, name);
            return () => {
                tags.delete(id);
                for (const account of links.keys()) release(name, account);
            };
        },
        route(bytes: Uint8Array) {
            return isHint(bytes) ? tags.get(key(bytes, 6)) : decodeFrame(bytes)?.room;
        },
        connected(name: string, account: string) {
            let rooms = links.get(account);
            if (!rooms) links.set(account, (rooms = new Set()));
            rooms.add(name);
        },
        release,
        async candidates(name: string) {
            const accounts = Array.from(links.keys())
                .filter((a) => !links.get(a)!.has(name))
                .slice(0, 12);
            if (!accounts.length) return [];
            const members = await api.call("room_routes", { name, accounts });
            return members.filter((a) => accounts.includes(a) && links.has(a));
        },
    };
}

// One prepared registry read per synchronous fanout, never a persistent grant.
export function routeCheck(api: Plugin, name: string) {
    type Batch = { accounts: Set<string>; allowed: Promise<Set<string>> };
    let batch: Batch | undefined;
    return async (account: string) => {
        if (!batch) {
            const accounts = new Set<string>();
            batch = {
                accounts,
                allowed: Promise.resolve().then(async () => {
                    batch = undefined;
                    return new Set(await api.call("room_routes", { name, accounts: [...accounts] }));
                }),
            };
        }
        batch.accounts.add(account);
        return (await batch.allowed).has(account);
    };
}
