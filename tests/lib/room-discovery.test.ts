import { suite } from "../spec";
import type { ChatPlugin } from "../../ui/src/plugin";
import { discovery, routeCheck } from "../../ui/src/rooms/discovery";
import { Kind, encodeFrame, encodeHint, decodeFrame } from "../../ui/src/rooms/wire";

const { it, expect } = suite("lib/room-discovery");
function registry() {
    const calls: string[] = [];
    const members = new Set(["alice", "bob"]);
    const api = {
        async call(method: string, args: { name: string; accounts: string[] }) {
            if (method !== "room_routes" || args.name === "unknown") throw Error("No registry");
            calls.push(args.name + "/" + args.accounts.join(","));
            return args.accounts.filter((a) => members.has(a));
        },
    } as unknown as Pick<ChatPlugin, "call">;
    return { api, calls, members };
}
it("batches a fanout but asks again for the next send, including after removal", async () => {
    const { api, calls, members } = registry();
    const red = routeCheck(api, "red"),
        blue = routeCheck(api, "blue");
    expect(await Promise.all([red("alice"), red("bob"), red("alice"), red("carol"), blue("bob")])).toEqual([true, true, true, false, true]);
    members.delete("bob");
    expect(await red("bob")).toBe(false);
    expect(calls).toEqual(["red/alice,bob,carol", "blue/bob", "red/bob"]);
    await expect(routeCheck(api, "unknown")("alice")).rejects.toThrow("No registry");
});
it("borrows only eligible live routes and unbinds the last reference", async () => {
    const { api } = registry(),
        dir = discovery(api);
    const tag = new Uint8Array(8);
    const drop = dir.bind("red", tag);
    dir.connected("red", "bob");
    dir.connected("red", "carol");
    expect(await dir.candidates("blue")).toEqual(["bob"]);
    dir.connected("blue", "bob");
    expect(await dir.candidates("blue")).toEqual([]);
    drop();
    expect(await dir.candidates("green")).toEqual(["bob"]);
    dir.release("blue", "bob");
    expect(await dir.candidates("green")).toEqual([]);
});
it("routes hints to one subscriber and refuses an ambiguous tag", () => {
    const dir = discovery(registry().api);
    const tag = Uint8Array.of(1, 2, 3, 4, 5, 6, 7, 8),
        id = new Uint8Array(16);
    const hint = encodeHint(Kind.have, tag, id);
    const drop = dir.bind("red", tag);
    expect(() => dir.bind("blue", tag.slice())).toThrow();
    expect(dir.route(hint)).toBe("red");
    expect(dir.route(encodeHint(Kind.want, new Uint8Array(8), id))).toBe(undefined);
    drop();
    expect(dir.route(hint)).toBe(undefined);
});
it("frames one referenced post without opening a history range", () => {
    const id = new Uint8Array(16);
    for (const kind of [Kind.reference, Kind.unavailable]) {
        expect(decodeFrame(encodeFrame(kind, "blue", id))?.body.length).toBe(16);
        expect(() => encodeFrame(kind, "blue", id.slice(1))).toThrow();
    }
    expect(() => encodeFrame(Kind.original, "blue", id)).toThrow();
    expect(() => encodeFrame(Kind.original, "blue", new Uint8Array(16 + 4097))).toThrow();
    expect(decodeFrame(encodeFrame(Kind.original, "blue", new Uint8Array(16 + 256)))?.room).toBe("blue");
});
