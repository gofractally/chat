import { suite } from "../spec";
import type { ChatPlugin } from "../../ui/src/plugin";
import { roomController } from "../../ui/src/rooms/controller";
import { supervisorPeer } from "../../ui/src/supervisor-peer";

const { it, expect } = suite("lib/room-notifications");
const garden = Uint8Array.of(44, 168, 255, 232, 45, 238, 169, 58, 124, 161, 110, 186, 101, 246, 76, 86);
type Notice = { id: number; op: "mention" | "mention-clear"; group: Uint8Array; account?: string };

async function until(check: () => boolean) {
    const deadline = performance.now() + 3000;
    while (!check()) {
        if (performance.now() >= deadline) throw Error("Timed out waiting for Chat to process a room event");
        await new Promise((done) => setTimeout(done, 5));
    }
}

// Use the real controller and Home port in both directions. Only the plugin and the host are doubles.
async function scenario(run: (f: ReturnType<typeof frame>) => Promise<void>) {
    const f = frame();
    try {
        await until(() => f.rooms.following("garden") && f.rooms.following("park"));
        await run(f);
    } finally {
        f.stop();
    }
}
function frame() {
    const { port1, port2 } = new MessageChannel();
    const peer = supervisorPeer(port1);
    const notices: Notice[] = [];
    const opened: string[] = [];
    const hooks = new Map<string, (value: unknown) => void>();
    const unread = new Set<string>();
    const joined = new Set(["garden", "park"]);
    port2.onmessage = ({ data }) => {
        const { id, op } = data;
        if (op === "mention" || op === "mention-clear") notices.push(data);
        else if (op === "present") port2.postMessage({ dock: 1, type: "peer-live-result", id, value: "0000000000000001" });
        else if (data.type === "background-access")
            port2.postMessage({ dock: 1, type: "background-access-reply", id, status: "allowed", retained: op !== "release" });
    };
    const api = {
        on(name: string, fn: (value: unknown) => void) {
            hooks.set(name, fn);
            return () => hooks.delete(name);
        },
        async call(method: string, args: { room: string; name: string }) {
            if (method === "room_follows") return [...joined];
            if (method === "room_badges") return [...unread].map((room) => ({ room, count: 1 }));
            if (method === "room") return { joined: joined.has(args.name), images: false, slow: 0, bans: 0, work_target: 0 };
            if (method === "room_seen") unread.delete(args.room);
            if (method === "room_usage") return 0;
            return [];
        },
    } as unknown as ChatPlugin;
    const app = roomController(api, peer);
    const stop = app.start("alice", (room) => opened.push(room));
    return {
        rooms: app.rooms,
        notices,
        opened,
        unread,
        // A status reply is an ordering barrier for prior messages on this port.
        flush: () => peer.retention("status"),
        click: (group: unknown) => port2.postMessage({ dock: 1, type: "mention-open", group, path: "/untrusted" }),
        mention(room: string, author: string) {
            unread.add(room);
            hooks.get("room_mention")?.({ room, author });
        },
        revoke(name: string) {
            joined.delete(name);
            hooks.get("room_changed")?.({ name });
        },
        stop() {
            stop();
            peer.absent();
            port1.close();
            port2.close();
        },
    };
}

it("sends one binary group per room, with only the author for Home's privacy checks", () =>
    scenario(async ({ notices, mention, flush, click, opened, rooms }) => {
        mention("garden", "bob");
        mention("garden", "carol");
        mention("park", "bob");
        mention("elsewhere", "bob");
        await flush();
        expect(notices.length).toBe(3);
        for (const [i, account] of ["bob", "carol"].entries()) {
            const note = notices[i];
            expect(note.group instanceof Uint8Array).toBe(true);
            expect(note).toEqual({ dock: 1, type: "background-access", id: note.id, op: "mention", account, group: garden });
        }
        expect(notices[2].group.byteLength).toBe(16);
        expect(notices[2].group).not.toEqual(garden);
        click([...garden]);
        click(garden.slice(1));
        click(new Uint8Array(16));
        click(garden);
        await flush();
        expect(opened).toEqual(["garden"]);
        await rooms.follow("garden", false);
        click(garden);
        mention("garden", "bob");
        await flush();
        expect(opened).toEqual(["garden"]);
        expect(notices.length).toBe(4);
        expect(notices.at(-1)).toMatchObject({ op: "mention-clear", group: garden });
    }));

it("clears only a muted author across rooms, then dismisses each room on leave or lost membership", () =>
    scenario(async ({ notices, mention, flush, rooms, revoke }) => {
        mention("garden", "bob");
        mention("park", "bob");
        await rooms.mute("bob", true);
        await rooms.leave("park");
        revoke("garden");
        await until(() => !rooms.following("garden"));
        await flush();
        const park = notices[1].group;
        expect(notices.slice(2).map(({ op, account, group }) => [op, account, group])).toEqual([
            ["mention-clear", "bob", garden],
            ["mention-clear", "bob", park],
            ["mention-clear", undefined, park],
            ["mention-clear", undefined, garden],
        ]);
        expect("account" in notices[5]).toBe(false);
    }));

it("orders a read between two alerts and never dismisses the later alert", () =>
    scenario(async ({ notices, mention, flush, rooms, unread }) => {
        mention("garden", "bob");
        await until(() => rooms.unread("garden") === 1);
        const hide = rooms.open("garden", () => {});
        await until(() => !unread.has("garden"));
        hide();
        mention("garden", "carol");
        await flush();
        expect(notices.map(({ op, account, group }) => [op, account, group])).toEqual([
            ["mention", "bob", garden],
            ["mention-clear", undefined, garden],
            ["mention", "carol", garden],
        ]);
    }));
