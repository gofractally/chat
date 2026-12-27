import { type Root, createRoot } from "react-dom/client";
import { createMemoryRouter, RouterProvider } from "../ui/vendor/router.mjs";
import { routes, type Router } from "../ui/src/app";
import { ChatProvider } from "../ui/src/hooks/use-chat";
import type { Room, RoomPost } from "../ui/src/plugin";
import type { RoomController, RoomView } from "../ui/src/rooms/controller";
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
    accent: 160, picture: "", created: 123, members: 3, bans: 0, joined: true, banned: false, images: true, slow: 0, ...options,
});
const line = (n: number, text: string): RoomPost => ({
    id: hex16(n), room: "garden", author: "bob", text, at_ms: NOON + n, bytes: new Uint8Array(), reply_to: null, image: null,
});
const photo = () => ({ ...line(4, "First bloom"), image: { cid: new Uint8Array(36), mime: "image/png", size: 2 } });
const media = window.matchMedia;
const original = { create: URL.createObjectURL, revoke: URL.revokeObjectURL };
let root: Root;
let router: Router;
const show = async (path: string, options: { initial?: Room; posts?: RoomPost[]; mobile?: boolean; peers?: number } = {}) => {
    const plugin = new FakePlugin("alice").ready();
    const rtc = noRtc();
    const calls: unknown[][] = [];
    const initial = options.initial ?? room();
    let current = initial;
    let view: RoomView = {
        posts: options.posts ?? [line(2, "Hello there")], loading: false, more: true, peers: options.peers ?? 2, bytes: 0,
        muted: [], error: "", images: current.images, slow: current.slow,
    };
    let tell: ((view: RoomView) => void) | undefined;
    const change = (values: Partial<RoomView>) => { view = { ...view, ...values }; tell?.(view); };
    const actions: RoomController = {
        async list(prefix, mine, after) {
            calls.push(["list", prefix, mine, after]);
            const entries = after ? [room({ name: "garden-east", title: "Garden East" })] : [room({ name: "everyone" }), current];
            return {
                edges: entries.map(node => ({ node, cursor: node.name })),
                pageInfo: { hasNextPage: !after, endCursor: entries.at(-1)!.name, hasPreviousPage: false, startCursor: "" },
            };
        },
        async info(name) { return name === "everyone" ? room({ name, joined: false }) : current; },
        async create(name, title, description) {
            calls.push(["create", name, title, description]);
            current = room({ name, title, description, creator: "alice", admins: ["alice"] });
        },
        async join(name) { calls.push(["join", name]); current = { ...current, joined: true }; },
        async leave(name) { calls.push(["leave", name]); current = { ...current, joined: false }; },
        async ban(name, author, banned) { calls.push(["ban", name, author, banned]); },
        async policy(name, images, slow) { calls.push(["policy", name, images, slow]); change({ images, slow }); },
        async mute(author, muted) { calls.push(["mute", author, muted]); change({ muted: muted ? [author] : [], posts: muted ? [] : [line(2, "Hello there")] }); },
        open(name, notify) {
            calls.push(["open", name]);
            tell = notify;
            tell(view);
            return () => { calls.push(["close", name]); tell = undefined; };
        },
        async refresh() { calls.push(["find"]); },
        async latest() { calls.push(["latest"]); change({ detached: false, posts: [line(20, "Latest update")] }); },
        async older() { calls.push(["older"]); change({ posts: [line(1, "Before"), ...view.posts], more: false }); },
        async post(text, image) {
            calls.push(["post", text, image?.size]);
            if (text === "Wait") throw Error("You can post again in 5 seconds.");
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
    return { calls, change };
};
afterEach(async () => {
    await act(async () => root?.unmount());
    router?.dispose();
    window.matchMedia = media;
    URL.createObjectURL = original.create;
    URL.revokeObjectURL = original.revoke;
});

describe("public rooms", () => {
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

    it("requires a gesture to connect Everyone and keeps the composer clear of the mobile tabs", async () => {
        const { calls } = await show("/", { mobile: true });
        await click("nav-rooms");
        await click("room-everyone");
        expect(calls).not.toContainEqual(["open", "everyone"]);
        expect(get("join-room").textContent).toBe("Connect");
        await click("join-room");
        expect(calls).toContainEqual(["open", "everyone"]);
        expect(mark("tabs")).toBeNull();
        expect(mark("leave-room")).toBeNull();
        await click("room-back");
        expect(mark("tabs")).toBeTruthy();
        expect(calls).toContainEqual(["close", "everyone"]);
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

    it("mutes the author on this device and can unmute from room settings", async () => {
        const { calls } = await show("/rooms/garden");
        await click(document.querySelector<HTMLElement>(".room-author summary")!);
        expect(document.body.textContent).toContain("Hide their posts and stop relaying them on this device");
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
