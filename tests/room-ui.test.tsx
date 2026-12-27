import { type Root, createRoot } from "react-dom/client";
import { createMemoryRouter, RouterProvider } from "../ui/vendor/router.mjs";
import { routes, type Router } from "../ui/src/app";
import { ChatProvider } from "../ui/src/hooks/use-chat";
import type { Room, RoomPost } from "../ui/src/plugin";
import type { RoomController, RoomView } from "../ui/src/rooms/controller";
import { REACTIONS } from "../ui/src/rooms/emoji";
import { noRtc } from "../ui/src/rtc/none";
import { act, settle } from "./act";
import { suite } from "./spec";
import { FakePlugin, NOON, hex16 } from "./test/fake-plugin";

const { afterEach, describe, it, expect } = suite("room-ui");
const mark = (name: string) => document.querySelector<HTMLElement>(`[data-testid="${name}"]`);
const get = (name: string) => {
    const item = mark(name);
    if (!item) throw Error("Missing " + name);
    return item;
};
const click = async (item: string | HTMLElement) => {
    await act(async () => { (typeof item === "string" ? get(item) : item).click(); });
    await settle();
};
const edit = async (name: string, value: string) => {
    const item = get(name);
    const prototype = item instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    await act(async () => {
        Object.getOwnPropertyDescriptor(prototype, "value")!.set!.call(item, value);
        item.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await settle();
};
const choose = async (image: File) => {
    const item = get("room-file");
    Object.defineProperty(item, "files", { configurable: true, value: [image] });
    await act(async () => { item.dispatchEvent(new Event("change", { bubbles: true })); });
    await settle();
};
const room = (options: Partial<Room> = {}): Room => ({
    name: "garden", title: "Garden club", description: "Growing together", creator: "bob", admins: ["bob"],
    accent: 160, picture: "", created: 123, members: 3, bans: 0, joined: true, banned: false, images: true, slow: 0, work_target:0,work_since:0,work_revision:0, ...options,
});
const line = (n: number, text: string): RoomPost => ({
    id: hex16(n), room: "garden", author: "bob", text, at_ms: NOON + n, observed_ms:NOON+n, tick:0, parents:[],pending:false,receipt:new Uint8Array(),spent_at:0, bytes: new Uint8Array(), reply_to: null, image: null, reaction: 0, mentioned: false,
});
const photo = () => ({ ...line(4, "First bloom"), image: { cid: new Uint8Array(36), mime: "image/png", size: 2 } });
const media = window.matchMedia;
const original = { create: URL.createObjectURL, revoke: URL.revokeObjectURL };
let root: Root;
let router: Router;
const show = async (path: string, options: {
    initial?: Room; posts?: RoomPost[]; mobile?: boolean; peers?: number; noEveryone?: boolean; keepError?: string;
    fetchReply?: (post: RoomPost) => Promise<boolean>;
    react?: () => Promise<void>;
    follow?: (enabled: boolean) => Promise<void>;
} = {}) => {
    const plugin = new FakePlugin("alice").ready();
    const rtc = noRtc();
    const calls: unknown[][] = [];
    const initial = options.initial ?? room();
    let current = initial;
    let everyone = room({ name: "everyone", title: "Network room", joined: false, members: 15 });
    const kept = new Set<string>();
    const followed = new Set<string>();
    const counts = new Map<string, number>();
    const listeners = new Set<() => void>();
    let revision = 0;
    const update = () => { ++revision; listeners.forEach(f => f()); };
    const unread = (name: string, count: number) => { counts.set(name, count); update(); };
    rtc.background = async op => { calls.push(["background", op]); return "allowed"; };
    let view: RoomView = {
        posts: options.posts ?? [line(2, "Hello there")], loading: false, more: true, peers: options.peers ?? 2, bytes: 0,
        muted: [], error: "", images: current.images, slow: current.slow,
        work: {target: current.work_target, state: "off", reporting: false},
    };
    let tell: ((view: RoomView) => void) | undefined;
    const change = (values: Partial<RoomView>) => { view = { ...view, ...values }; tell?.(view); };
    const actions: RoomController = {
        async list(prefix, mine, after) {
            calls.push(["list", prefix, mine, after]);
            const entries = after ? [room({ name: "garden-east", title: "Garden East" })] : [current];
            if ((mine || after) && !options.noEveryone) entries.push(everyone);
            return {
                edges: entries.map(node => ({ node, cursor: node.name })),
                pageInfo: { hasNextPage: !after, endCursor: entries.at(-1)!.name, hasPreviousPage: false, startCursor: "" },
            };
        },
        async info(name) {
            if (name === "everyone") return options.noEveryone ? null : everyone;
            return current;
        },
        async create(name, title, description) {
            calls.push(["create", name, title, description]);
            current = room({ name, title, description, creator: "alice", admins: ["alice"] });
        },
        async join(name) {
            calls.push(["join", name]);
            if (name === "everyone") everyone = { ...everyone, joined: true, members: everyone.members + 1 };
            else current = { ...current, joined: true };
        },
        async leave(name) {
            calls.push(["leave", name]);
            kept.delete(name);
            if (name === "everyone") everyone = { ...everyone, joined: false, members: everyone.members - 1 };
            else current = { ...current, joined: false };
        },
        keep(name, enabled) {
            calls.push(["keep", name, enabled]);
            if (options.keepError) throw Error(options.keepError);
            if (enabled) kept.add(name);
            else kept.delete(name);
            change({ kept: enabled });
        },
        kept: name => kept.has(name),
        async follow(name, enabled) {
            calls.push(["follow", name, enabled]);
            await options.follow?.(enabled);
            if (enabled) followed.add(name);
            else followed.delete(name);
            update();
        },
        following: name => followed.has(name),
        unread: name => counts.get(name) ?? 0,
        revision: () => revision,
        subscribe(callback) {
            listeners.add(callback);
            return () => { listeners.delete(callback); };
        },
        async ban(name, author, banned) { calls.push(["ban", name, author, banned]); },
        async workPolicy(name, target) {
            calls.push(["workPolicy", name, target]);
            change({work: {target, state: "off", reporting: false}});
        },
        prepare(on) {
            calls.push(["prepare", on]);
            change({work: {...view.work!, state: on ? "preparing" : "off"}});
        },
        report(on) {
            calls.push(["report", on]);
            change({work: {...view.work!, reporting: on}});
        },
        async policy(name, images, slow) { calls.push(["policy", name, images, slow]); change({ images, slow }); },
        async mute(author, muted) { calls.push(["mute", author, muted]); change({ muted: muted ? [author] : [], posts: muted ? [] : [line(2, "Hello there")] }); },
        open(name, notify) {
            calls.push(["open", name]);
            tell = notify;
            change({ kept: kept.has(name) });
            return () => { calls.push(["close", name]); tell = undefined; };
        },
        async refresh() { calls.push(["find"]); },
        async latest() { calls.push(["latest"]); change({ detached: false, posts: [line(20, "Latest update")] }); },
        async older() { calls.push(["older"]); change({ posts: [line(1, "Before"), ...view.posts], more: false }); },
        async fetchReply(post) {
            calls.push(["fetchReply", post]);
            return options.fetchReply?.(post) ?? false;
        },
        async post(text, image, replyTo) {
            calls.push(replyTo ? ["post", text, image?.size, replyTo] : ["post", text, image?.size]);
            if (text === "Wait") throw Error("You can post again in 5 seconds.");
        },
        async react(post, emoji, on) {
            calls.push(["react", post.id, emoji, on]);
            await options.react?.();
        },
        async image(post) { calls.push(["image", post.id]); return new Blob(["ok"], { type: "image/png" }); },
    };
    rtc.rooms = actions;
    window.matchMedia = ((query: string) => ({ matches: !!options.mobile, media: query, addEventListener() {}, removeEventListener() {} })) as unknown as typeof window.matchMedia;
    const mount = document.createElement("div");
    document.body.replaceChildren(mount);
    root = createRoot(mount);
    router = createMemoryRouter(routes, { initialEntries: [path] });
    await act(async () => root.render(
        <ChatProvider plugin={plugin} rtc={rtc} user="alice" behind="" proceed={() => undefined}>
            <RouterProvider router={router} />
        </ChatProvider>
    ));
    await settle();
    return { calls, change, unread };
};
afterEach(async () => {
    await act(async () => root?.unmount());
    router?.dispose();
    window.matchMedia = media;
    URL.createObjectURL = original.create;
    URL.revokeObjectURL = original.revoke;
});

describe("public rooms", () => {
    it("follows only by opt-in, shows the saved choice on return and stops on leave", async () => {
        const { calls } = await show("/rooms/garden", { initial: room({joined: false}) });
        expect(get("join-follow").getAttribute("aria-checked")).toBe("false");
        expect(get("join-follow").textContent).toContain("Follow in background");
        expect(document.body.textContent).toContain("while Home is open");
        expect(document.body.textContent).toContain("Quitting Chat from Home");
        await click("join-follow");
        expect(get("join-follow").getAttribute("aria-checked")).toBe("true");
        expect(calls).toEqual([]);
        await click("join-room");
        expect(calls.slice(0, 2)).toEqual([["join", "garden"], ["follow", "garden", true]]);
        await click(get("room-details").querySelector("summary")!);
        expect(get("room-follow").getAttribute("aria-checked")).toBe("true");
        expect(get("room-keep").getAttribute("aria-checked")).toBe("false");
        await click("room-back");
        expect(get("room-following").textContent).toContain("Following");
        await click("room-row");
        expect(get("room-follow").getAttribute("aria-checked")).toBe("true");
        await click("leave-room");
        expect(document.body.textContent).toContain("stop following");
        await click("confirm-leave");
        expect(calls).toContainEqual(["follow", "garden", false]);
        expect(get("join-follow").getAttribute("aria-checked")).toBe("false");
        await click("join-room");
        expect(get("room-follow").getAttribute("aria-checked")).toBe("false");
        expect(calls.filter(([method]) => method === "follow")).toHaveLength(2);
    });

    it("preserves membership if Home declines follow and lets the member retry from settings", async () => {
        let denied = true;
        const { calls } = await show("/rooms/garden", {
            initial: room({joined: false}),
            async follow() { if (denied) throw Error("Background access denied."); },
        });
        await click("join-follow");
        await click("join-room");
        expect(get("room-text")).toBeTruthy();
        expect(document.body.textContent).toContain("Background access denied.");
        await click(get("room-details").querySelector("summary")!);
        expect(get("room-follow").getAttribute("aria-checked")).toBe("false");
        await click("room-manage-background");
        expect(calls).toContainEqual(["background", "settings"]);
        denied = false;
        await click("room-follow");
        expect(get("room-follow").getAttribute("aria-checked")).toBe("true");
        expect(document.body.textContent).not.toContain("Background access denied.");
        await click("room-follow");
        expect(get("room-follow").getAttribute("aria-checked")).toBe("false");
        expect(calls.filter(([method]) => method === "join")).toHaveLength(1);
    });

    it("refreshes only the joined room’s unread mention badge without reloading the directory", async () => {
        const { calls, unread } = await show("/rooms", {mobile: true});
        const before = calls.length;
        expect(mark("room-mentions")).toBeNull();
        await act(async () => { unread("garden", 4); unread("everyone", 12); });
        await settle();
        expect(get("room-mentions").textContent).toBe("@ 4");
        expect(get("room-mentions").getAttribute("aria-label")).toBe("4 unread mentions");
        expect(get("room-everyone").querySelector(".unread")).toBeNull();
        await act(async () => unread("garden", 0));
        await settle();
        expect(mark("room-mentions")).toBeNull();
        expect(calls).toHaveLength(before);
    });

    it("highlights only mentions identified by the plugin", async () => {
        await show("/rooms/garden", {posts: [line(1, "@alice"), {...line(2, "Hello @alice"), mentioned: true}]});
        const marked = get("room-log").querySelectorAll(".bubble[data-mentioned]");
        expect(marked).toHaveLength(1);
        expect(marked[0].textContent).toContain("Hello @alice");
        expect(marked[0].closest("article")?.getAttribute("aria-label")).toBe("Mentioned you");
    });

    it("discovers rooms by handle, pages forward, joins, leaves and detaches the live view", async () => {
        const { calls } = await show("/", { initial: room({ joined: false }) });
        expect(calls).toEqual([]);
        await click("nav-rooms");
        expect(document.querySelectorAll('[data-testid="room-everyone"]')).toHaveLength(1);
        await edit("room-search", "#Gar");
        await click("search-rooms");
        expect(calls).toContainEqual(["list", "gar", false, undefined]);
        expect(mark("room-everyone")).toBeNull();
        const more = Array.from(document.querySelectorAll("button")).find(b => b.textContent === "More rooms")!;
        await click(more);
        expect(calls).toContainEqual(["list", "gar", false, "garden"]);
        expect(document.querySelectorAll('[data-testid="room-row"]')).toHaveLength(2);
        await click("joined-rooms");
        expect(calls).toContainEqual(["list", "gar", true, undefined]);
        expect(mark("room-row")).toBeNull();
        await click(document.querySelector<HTMLElement>(".room-filters button")!);
        await click("room-row");
        expect(mark("room-text")).toBeNull();
        await click("join-room");
        expect(calls).toContainEqual(["join", "garden"]);
        expect(calls).toContainEqual(["open", "garden"]);
        await click("leave-room");
        expect(calls).not.toContainEqual(["leave", "garden"]);
        await click("confirm-leave");
        expect(calls).toContainEqual(["leave", "garden"]);
        expect(calls).toContainEqual(["close", "garden"]);
        expect(mark("room-log")).toBeNull();
    });

    it("shows no Everyone shortcut if the room is missing from the registry", async () => {
        const { calls } = await show("/rooms", { noEveryone: true });
        expect(mark("room-everyone")).toBeNull();
        expect(mark("room-row")).toBeTruthy();
        expect(calls).not.toContainEqual(["open", "everyone"]);
    });

    it("requires explicit membership in Everyone, lists actual members and allows leaving on mobile", async () => {
        const { calls } = await show("/", { mobile: true });
        await click("nav-rooms");
        expect(get("room-everyone").textContent).toContain("15 members");
        expect(document.querySelector(".room-list a")).toBe(get("room-everyone"));
        await click(Array.from(document.querySelectorAll("button")).find(b => b.textContent === "More rooms")!);
        expect(document.querySelectorAll('[data-testid="room-everyone"]')).toHaveLength(1);
        await click("joined-rooms");
        expect(mark("room-everyone")).toBeNull();
        await click(document.querySelector<HTMLElement>(".room-filters button")!);
        await click("room-everyone");
        expect(calls).not.toContainEqual(["open", "everyone"]);
        expect(mark("room-keep")).toBeNull();
        expect(get("join-room").textContent).toBe("Join room");
        await click("join-room");
        expect(calls).toContainEqual(["join", "everyone"]);
        expect(calls).toContainEqual(["open", "everyone"]);
        expect(mark("tabs")).toBeNull();
        expect(mark("leave-room")).toBeTruthy();
        await click("room-back");
        expect(mark("tabs")).toBeTruthy();
        expect(calls).toContainEqual(["close", "everyone"]);
        await click("joined-rooms");
        expect(get("room-everyone").textContent).toContain("16 members");
        await click("room-everyone");
        await click("leave-room");
        await click("confirm-leave");
        expect(calls).toContainEqual(["leave", "everyone"]);
        expect(mark("room-log")).toBeNull();
        await click("room-back");
        await click("joined-rooms");
        expect(mark("room-everyone")).toBeNull();
    });

    it("keeps only the chosen room live in this session and turns it off on leave", async () => {
        const { calls } = await show("/rooms/garden");
        await click(get("room-details").querySelector("summary")!);
        expect(get("room-keep").getAttribute("aria-checked")).toBe("false");
        expect(get("room-details").textContent).toContain("Only members can exchange posts");
        expect(get("room-details").textContent).toContain("close Chat");
        expect(calls).not.toContainEqual(["keep", "garden", true]);
        await click("room-keep");
        expect(calls).toContainEqual(["keep", "garden", true]);
        expect(get("room-keep").getAttribute("aria-checked")).toBe("true");
        await click("room-back");
        expect(get("room-row").contains(get("room-kept"))).toBe(true);
        expect(get("room-everyone").textContent).not.toContain("Kept live");
        await click("room-everyone");
        await click("join-room");
        expect(get("room-keep").getAttribute("aria-checked")).toBe("false");
        await click("room-back");
        await click("room-row");
        expect(get("room-keep").getAttribute("aria-checked")).toBe("true");
        await click(get("room-details").querySelector("summary")!);
        await click("room-keep");
        expect(calls).toContainEqual(["keep", "garden", false]);
        await click("room-keep");
        await click("leave-room");
        expect(document.body.textContent).toContain("Leaving turns off Keep live.");
        await click("confirm-leave");
        await click("room-back");
        expect(mark("room-kept")).toBeNull();
        await click("room-row");
        await click("join-room");
        expect(get("room-keep").getAttribute("aria-checked")).toBe("false");
    });

    it("leaves Keep live off when the controller declines the request", async () => {
        await show("/rooms/garden", { keepError: "No longer a member." });
        await click(get("room-details").querySelector("summary")!);
        await click("room-keep");
        expect(get("room-details").querySelector('[role="alert"]')?.textContent).toBe("No longer a member.");
        expect(get("room-keep").getAttribute("aria-checked")).toBe("false");
        await click("room-back");
        expect(mark("room-kept")).toBeNull();
    });

    it("checks handles and UTF-8 lengths and only creates a public room on confirmation", async () => {
        const { calls } = await show("/new-room");
        await edit("room-title", "Flowers");
        for (const invalid of ["everyone", "-starts", "ends-", "double--hyphen", "ab"]) {
            await edit("room-handle", invalid);
            expect((get("create-room") as HTMLButtonElement).disabled).toBe(true);
        }
        await edit("room-handle", "#Flowers");
        await edit("room-title", "🌻".repeat(17));
        expect((get("create-room") as HTMLButtonElement).disabled).toBe(true);
        await edit("room-title", "Flowers");
        await edit("room-about", "Let's grow");
        expect(calls).toEqual([]);
        await click("create-room");
        expect(calls).toContainEqual(["create", "flowers", "Flowers", "Let's grow"]);
        expect(calls).toContainEqual(["open", "flowers"]);
        expect(mark("leave-room")).toBeNull();
    });

    it("requests older history on upward scroll only, keeping the previous post in place", async () => {
        const { calls, change } = await show("/rooms/garden");
        const box = get("room-log");
        Object.defineProperties(box, {
            scrollHeight: { value: 1000, configurable: true },
            clientHeight: { value: 100, configurable: true },
            scrollTop: { value: 0, writable: true, configurable: true },
        });
        await act(async () => change({ posts: [line(2, "Live update")] }));
        await settle();
        expect(box.textContent).toContain("Live update");
        const pinned = get("room-post");
        pinned.getBoundingClientRect = () => {
            const index = Array.from(box.querySelectorAll("article")).indexOf(pinned);
            return new DOMRect(0, box.getBoundingClientRect().top + index * 500 - box.scrollTop, 300, 500);
        };
        expect(calls).toEqual([["open", "garden"]]);
        await act(async () => { box.scrollTop = 32; box.dispatchEvent(new Event("scroll")); });
        await settle();
        expect(calls).toEqual([["open", "garden"], ["older"]]);
        expect(box.scrollTop).toBe(532);
        expect(box.textContent).toContain("Before");
    });

    it("allows manual peer discovery and keyboard access to earlier messages", async () => {
        const { calls } = await show("/rooms/garden", { peers: 0 });
        await click("room-help");
        expect(get("room-help").getAttribute("aria-expanded")).toBe("true");
        expect(document.getElementById("room-help")?.textContent).toContain("WebRTC");
        await click("find-room-peers");
        await click("room-older");
        expect(calls).toEqual([["open", "garden"], ["find"], ["older"]]);
        expect(mark("room-older")).toBeNull();
    });

    it("asks for the current window when jumping back from archived history", async () => {
        const { calls, change } = await show("/rooms/garden");
        expect(mark("room-latest")).toBeNull();
        await act(async () => change({ detached: true, posts: [line(1, "In the archive")] }));
        await settle();
        expect(calls).toEqual([["open", "garden"]]);
        await click("room-latest");
        expect(calls).toEqual([["open", "garden"], ["latest"]]);
        expect(get("room-log").textContent).toContain("Latest update");
        expect(mark("room-latest")).toBeNull();
    });

    it("shows accounts on a count tap and sends only explicit add or remove actions", async () => {
        const post = {...line(4, "First bloom"), reactions: [{emoji: REACTIONS[0], by: ["bob", "carol"]}]};
        const { calls, change } = await show("/rooms/garden", {mobile: true, posts: [post]});
        const choices = () => Array.from(get("room-reaction-picker").querySelectorAll("button"));
        await edit("room-text", "Draft for later");
        expect(get("room-reaction-count").textContent).toBe(REACTIONS[0] + " 2");
        await click("room-reaction-count");
        expect(get("room-reaction-count").getAttribute("aria-expanded")).toBe("true");
        expect(Array.from(get("room-reactors").querySelectorAll("[data-account]"), el => el.textContent)).toEqual(["@bob", "@carol"]);
        await click("room-reaction-count");
        expect(mark("room-reactors")).toBeNull();
        expect(calls).toEqual([["open", "garden"]]);
        await click("room-react");
        expect(choices().map(b => b.textContent)).toEqual(REACTIONS);
        expect(choices()[0].getAttribute("aria-pressed")).toBe("false");
        await click(choices()[0]);
        expect(calls).toContainEqual(["react", post.id, REACTIONS[0], true]);
        expect(mark("room-reaction-picker")).toBeNull();
        await act(async () => change({posts: [{...post, reactions: [{emoji: REACTIONS[0], by: ["alice", "bob", "carol"]}]}]}));
        await settle();
        expect(get("room-reaction-count").textContent).toBe(REACTIONS[0] + " 3");
        await click("room-react");
        expect(choices()[0].getAttribute("aria-pressed")).toBe("true");
        expect(choices()[0].getAttribute("aria-label")).toContain("Remove");
        await click(choices()[0]);
        expect(calls).toContainEqual(["react", post.id, REACTIONS[0], false]);
        expect((get("room-text") as HTMLTextAreaElement).value).toBe("Draft for later");
    });

    it("opens large reaction lists in small pages without fetching or sending anything", async () => {
        const by = Array.from({length: 25}, (_, i) => "viewer" + i);
        const post = {...line(2, "Photo"), reactions: [{emoji: REACTIONS[1], by}, {emoji: REACTIONS[2], by: ["bob"]}]};
        const { calls } = await show("/rooms/garden", {posts: [post]});
        const chips = document.querySelectorAll<HTMLButtonElement>('[data-testid="room-reaction-count"]');
        await click(chips[0]);
        expect(get("room-reactors").querySelectorAll("[data-account]")).toHaveLength(20);
        await click(get("room-reactors").querySelector("button")!);
        expect(get("room-reactors").querySelectorAll("[data-account]")).toHaveLength(25);
        await click(chips[1]);
        expect(get("room-reactors").textContent).toBe("@bob");
        expect(calls).toEqual([["open", "garden"]]);
    });

    it("disables repeated reactions during delivery and leaves a failed reaction retryable", async () => {
        let reject!: (error: Error) => void;
        const { calls } = await show("/rooms/garden", {
            react: () => new Promise<void>((_, fail) => { reject = fail; }),
        });
        await click("room-react");
        const button = get("room-reaction-picker").querySelector("button")!;
        await click(button);
        expect(button.disabled).toBe(true);
        await click(button);
        expect(calls.filter(([name]) => name === "react")).toHaveLength(1);
        await act(async () => reject(Error("Try again later.")));
        await settle();
        expect(get("room-post").querySelector('[role="alert"]')?.textContent).toBe("Try again later.");
        expect(button.disabled).toBe(false);
    });

    it("keeps counts readable while PoWeR Play preparation gates both reactions and messages", async () => {
        const post = {...line(3, "Morning"), reactions: [{emoji: REACTIONS[1], by: ["alice"]}]};
        const { calls, change } = await show("/rooms/garden", {
            initial: room({work_target: 3, work_since: 9, work_revision: 9}), posts: [post],
        });
        await click("room-reaction-count");
        expect(get("room-reactors").textContent).toBe("@alice");
        await click("room-react");
        const choices = get("room-reaction-picker").querySelectorAll("button");
        await edit("room-text", "Message");
        expect((get("room-send") as HTMLButtonElement).disabled).toBe(true);
        expect(choices[0].disabled).toBe(true);
        expect(choices[1].disabled).toBe(true);
        await click(choices[1]);
        expect(calls).toEqual([["open", "garden"]]);
        await click("room-prepare");
        expect(calls).toContainEqual(["prepare", true]);
        expect(choices[1].disabled).toBe(true);
        await act(async () => change({work: {target: 3, state: "ready", reporting: false}}));
        await settle();
        expect(choices[0].disabled).toBe(false);
        expect(choices[1].disabled).toBe(false);
        expect((get("room-send") as HTMLButtonElement).disabled).toBe(false);
        await click(choices[1]);
        expect(calls).toContainEqual(["react", post.id, REACTIONS[1], false]);
        await click("room-stop");
        expect(calls).toContainEqual(["prepare", false]);
        expect((get("room-send") as HTMLButtonElement).disabled).toBe(true);
    });

    it("lets an administrator set a bounded room target separately from reporting", async () => {
        const { calls, change } = await show("/rooms/garden", {initial: room({admins: ["alice"]})});
        await click(get("room-details").querySelector("summary")!);
        await edit("room-target", "10001");
        expect((get("room-save") as HTMLButtonElement).disabled).toBe(true);
        await edit("room-target", "5");
        await click("room-save");
        expect(calls).toEqual([["open", "garden"], ["workPolicy", "garden", 5]]);
        expect(get("room-report").getAttribute("aria-checked")).toBe("false");
        await click("room-report");
        expect(calls).toContainEqual(["report", true]);
        expect(get("room-report").getAttribute("aria-checked")).toBe("true");
        await click("room-report");
        expect(calls).toContainEqual(["report", false]);
        await act(async () => change({peers: 0}));
        await settle();
        expect((get("room-report") as HTMLButtonElement).disabled).toBe(true);
    });

    it("replies by reference on mobile, keeps failed drafts and cancels without discarding text", async () => {
        const parent = line(1, "How is the garden?");
        const { calls } = await show("/rooms/garden", { mobile: true, posts: [parent] });
        let focused = false;
        get("room-text").focus = () => { focused = true; };
        await click("room-reply");
        expect(focused).toBe(true);
        expect(get("room-reply-preview").textContent).toContain("@bob");
        expect(get("room-reply-preview").textContent).toContain(parent.text);
        await edit("room-text", "Wait");
        await click("room-reply-cancel");
        expect(mark("room-reply-preview")).toBeNull();
        expect((get("room-text") as HTMLTextAreaElement).value).toBe("Wait");
        await click("room-reply");
        await click("room-send");
        expect(get("room-reply-preview").textContent).toContain(parent.text);
        expect(calls).toContainEqual(["post", "Wait", undefined, parent]);
        await edit("room-text", "In bloom");
        await click("room-send");
        expect(calls).toContainEqual(["post", "In bloom", undefined, parent]);
        expect(mark("room-reply-preview")).toBeNull();
        expect((get("room-text") as HTMLTextAreaElement).value).toBe("");
    });

    it("jumps to the loaded parent without requesting history or downloading its photo", async () => {
        const parent = { ...photo(), text: "" };
        const reply = { ...line(5, "Lovely"), author: "alice", reply_to: parent.id };
        const { calls } = await show("/rooms/garden", { posts: [parent, reply] });
        expect(document.querySelectorAll('[data-testid="room-reply"]')).toHaveLength(2);
        expect(get("room-quote").textContent).toContain("Photo");
        const target = get("room-post");
        let focused = false;
        target.focus = () => { focused = true; };
        let jumped = false;
        target.scrollIntoView = () => { jumped = true; };
        await click("room-quote");
        expect(jumped).toBe(true);
        expect(focused).toBe(true);
        expect(calls).toEqual([["open", "garden"]]);
    });

    it("loads only the requested original once and jumps when it becomes visible, without fetching its photo", async () => {
        const parent = photo();
        const reply = { ...line(5, "Lovely"), author: "alice", reply_to: parent.id };
        const second = { ...line(6, "Agreed"), reply_to: parent.id };
        let resolve!: (found: boolean) => void;
        const { calls, change } = await show("/rooms/garden", {
            posts: [reply, second], mobile: true,
            fetchReply: () => new Promise<boolean>(done => { resolve = done; }),
        });
        expect(calls).toEqual([["open", "garden"]]);
        const [first, other] = document.querySelectorAll<HTMLButtonElement>('[data-testid="room-load-original"]');
        await click(first!);
        expect(first!.disabled).toBe(true);
        expect(other!.disabled).toBe(true);
        await click(other!);
        expect(calls).toEqual([["open", "garden"], ["fetchReply", reply]]);
        await act(async () => resolve(true));
        await settle();
        const originalScroll = HTMLElement.prototype.scrollIntoView;
        let target: HTMLElement | undefined;
        HTMLElement.prototype.scrollIntoView = function () { target = this; };
        try {
            await act(async () => change({ posts: [parent, reply, second] }));
            await settle();
            expect(target).toBe(get("room-post"));
        } finally {
            HTMLElement.prototype.scrollIntoView = originalScroll;
        }
        expect(mark("room-load-original")).toBeNull();
        expect(get("room-quote").textContent).toContain(parent.text);
        expect(document.querySelectorAll('[data-testid="room-quote"]')).toHaveLength(2);
        expect(calls).toEqual([["open", "garden"], ["fetchReply", reply]]);
    });

    it("offers a neutral retry for unavailable, muted and failed lookups", async () => {
        const reply = { ...line(3, "Thanks"), author: "alice", reply_to: hex16(2) };
        let attempts = 0;
        const { calls } = await show("/rooms/garden", {
            posts: [reply], peers: 0,
            async fetchReply() {
                if (++attempts > 1) throw Error("Private detail from a peer");
                return false;
            },
        });
        await click("room-load-original");
        expect(get("room-quote-unavailable").textContent).toBe("Original post unavailable");
        expect((get("room-load-original") as HTMLButtonElement).disabled).toBe(false);
        await click("room-load-original");
        expect(get("room-quote-unavailable").textContent).toBe("Original post unavailable");
        expect(document.body.textContent).not.toContain("Private detail");
        expect(calls).toEqual([["open", "garden"], ["fetchReply", reply], ["fetchReply", reply]]);
    });

    it("does not reveal unavailable or muted parents in quotes or pending replies", async () => {
        const parent = line(2, "A hidden message");
        const reply = { ...line(3, "Thanks"), author: "alice", reply_to: parent.id };
        const { calls, change } = await show("/rooms/garden", { posts: [reply] });
        expect(get("room-load-original").textContent?.trim()).toBe("Load original");
        expect(mark("room-quote")).toBeNull();
        await act(async () => change({ posts: [parent, reply] }));
        await settle();
        expect(get("room-quote").textContent).toContain(parent.text);
        await click("room-reply");
        await edit("room-text", "A reply");
        await act(async () => change({ muted: ["bob"] }));
        await settle();
        expect(get("room-reply-preview").textContent).toContain("Original post unavailable");
        expect(get("room-load-original").textContent?.trim()).toBe("Load original");
        expect(document.body.textContent).not.toContain(parent.text);
        expect(get("room-log").textContent).not.toContain("@bob");
        expect(get("room-reply-preview").textContent).not.toContain("@bob");
        expect((get("room-send") as HTMLButtonElement).disabled).toBe(true);
        await click("room-reply-cancel");
        expect((get("room-send") as HTMLButtonElement).disabled).toBe(false);
        expect(calls).toEqual([["open", "garden"]]);
    });

    it("asks for an image only on demand and releases the local URL on exit", async () => {
        const released: string[] = [];
        const placeholder = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'/%3E";
        URL.createObjectURL = () => placeholder;
        URL.revokeObjectURL = src => { released.push(src); };
        const { calls } = await show("/rooms/garden", { posts: [photo()] });
        expect(calls).toEqual([["open", "garden"]]);
        expect(get("room-image").querySelector("img")).toBeNull();
        await click("load-room-image");
        expect(calls).toContainEqual(["image", hex16(4)]);
        expect(get("room-image").querySelector("img")?.getAttribute("src")).toBe(placeholder);
        await click("room-back");
        expect(released).toEqual([placeholder]);
    });

    it("refuses oversized files, previews locally, and keeps failed posts editable", async () => {
        const { calls } = await show("/rooms/garden");
        URL.createObjectURL = () => "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'/%3E";
        URL.revokeObjectURL = () => undefined;
        await choose(new File(["x"], "hi.svg", { type: "image/svg+xml" }));
        expect(document.body.textContent).toContain("JPEG, PNG or WebP");
        await choose(new File([new Uint8Array(262145)], "too-large.png", { type: "image/png" }));
        expect(document.body.textContent).toContain("256 KiB");
        await choose(new File([new Uint8Array(262144)], "flower.png", { type: "image/png" }));
        const preview = document.querySelector<HTMLImageElement>('img[alt="Image preview"]')!;
        await act(async () => { preview.dispatchEvent(new Event("load")); });
        await settle();
        expect(calls).toEqual([["open", "garden"]]);
        await edit("room-text", "Wait");
        await click("room-send");
        expect(document.body.textContent).toContain("5 seconds");
        expect((get("room-text") as HTMLTextAreaElement).value).toBe("Wait");
        await edit("room-text", "🌻".repeat(501));
        expect((get("room-send") as HTMLButtonElement).disabled).toBe(true);
        await edit("room-text", "A flower");
        await click("room-send");
        expect(calls).toContainEqual(["post", "A flower", 262144]);
        expect((get("room-text") as HTMLTextAreaElement).value).toBe("");
    });

    it("inserts a mention at the caret, retaining the reply and focusing the draft without sending", async () => {
        const { calls } = await show("/rooms/garden", { posts: [line(1, "Hi"), { ...line(2, "My post"), author: "alice" }] });
        expect(document.querySelectorAll('[data-testid="room-mention"]').length).toBe(1);
        await click("room-reply");
        await edit("room-text", "Thanks for the seeds!");
        const draft = get("room-text") as HTMLTextAreaElement;
        draft.focus();
        draft.setSelectionRange(6, 6);
        const menu = document.querySelector<HTMLDetailsElement>(".room-author")!;
        await click(menu.querySelector("summary")!);
        expect(get("room-mention").textContent).toContain("Mention @bob");
        // A hidden test frame cannot always take focus in WebKit.
        let focused = false;
        const focus = draft.focus.bind(draft);
        draft.focus = () => { focused = true; focus(); };
        await click("room-mention");
        expect(menu.open).toBe(false);
        expect(focused).toBe(true);
        expect(draft.value).toBe("Thanks @bob for the seeds!");
        expect(draft.selectionStart).toBe(11);
        expect(draft.selectionEnd).toBe(11);
        expect(get("room-reply-preview").textContent).toContain("Hi");
        expect(calls.some(([method]) => method === "post")).toBe(false);
    });

    it("replaces the selected words and completes a trailing @ without duplicating it", async () => {
        await show("/rooms/garden", { mobile: true });
        const draft = get("room-text") as HTMLTextAreaElement;
        const summary = document.querySelector<HTMLElement>(".room-author summary")!;
        await edit("room-text", "Hi friend!");
        draft.setSelectionRange(3, 9);
        await click(summary);
        await click("room-mention");
        expect(draft.value).toBe("Hi @bob!");
        await edit("room-text", "Hi @");
        draft.setSelectionRange(4, 4);
        await click(summary);
        await click("room-mention");
        expect(draft.value).toBe("Hi @bob ");
        expect(draft.selectionStart).toBe(draft.value.length);
    });

    it("mutes the author on this device and can unmute from room settings", async () => {
        const { calls } = await show("/rooms/garden");
        await click(document.querySelector<HTMLElement>(".room-author summary")!);
        expect(document.body.textContent).toContain("Muting hides their posts and stops relaying them on this device");
        await click("mute-author");
        expect(calls).toContainEqual(["mute", "bob", true]);
        expect(mark("room-post")).toBeNull();
        await click(get("room-details").querySelector("summary")!);
        await click("unmute-author");
        expect(calls).toContainEqual(["mute", "bob", false]);
        expect(mark("room-post")).toBeTruthy();
        expect(mark("room-save")).toBeNull();
    });

    it("gives administrators bounded slow mode and an image switch", async () => {
        const { calls } = await show("/rooms/garden", { initial: room({ admins: ["alice"] }) });
        await click(get("room-details").querySelector("summary")!);
        await click("toggle-room-images");
        await edit("room-slow", "86401");
        expect((get("room-save") as HTMLButtonElement).disabled).toBe(true);
        await edit("room-slow", "86400");
        await click("room-save");
        expect(calls).toContainEqual(["policy", "garden", false, 86400]);
        expect(mark("room-file")).toBeNull();
        expect(document.body.textContent).toContain("Slow mode");
        await edit("room-slow", "0");
        await click("room-save");
        expect(calls).toContainEqual(["policy", "garden", false, 0]);
    });

    it("barring a participant requires administrator permission and excludes fellow administrators", async () => {
        const { calls } = await show("/rooms/garden", { initial: room({ admins: ["alice", "bob"] }) });
        await click(get("room-details").querySelector("summary")!);
        const button = (title: string) => Array.from(get("room-details").querySelectorAll("button")).find(b => b.textContent === title)!;
        await edit("moderation-target", "bob");
        await click(button("Ban"));
        expect(calls).not.toContainEqual(["ban", "garden", "bob", true]);
        await edit("moderation-target", "@carol");
        await click(button("Ban"));
        expect(calls).toContainEqual(["ban", "garden", "carol", true]);
        await edit("moderation-target", "carol");
        await click(button("Unban"));
        expect(calls).toContainEqual(["ban", "garden", "carol", false]);
    });

    it("never starts a peer session for a banned participant", async () => {
        const { calls } = await show("/rooms/garden", { initial: room({ banned: true }) });
        expect(calls).toEqual([]);
        expect(mark("join-room")).toBeNull();
        expect(mark("room-log")).toBeNull();
        expect(mark("room-send")).toBeNull();
    });
});
