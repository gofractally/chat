import type { ClientPluginState } from "@psibase/common-lib";
import markup from "../../site/approve.html?raw";
import { showRoomRequest, type ApprovalMethods } from "../../ui/src/lib/room-approval";
import { suite } from "../spec";
import { settle } from "../act";

const { describe, expect, it } = suite("lib/room-approval");
const user = "alice";
const id = "r1";
const message = 'Are you <b>ready</b> to play?';
const post = { user, text: message, app: "courier", owner: "oply", room: "lobby" };

function sheet(params = "request=r1&user=alice&text=another&app=other", author = user) {
    const doc = new DOMParser().parseFromString(markup, "text/html");
    const state: ClientPluginState = { service: "chat", session: 1, user, status: "live", reason: "" };
    const calls: unknown[] = [];
    let session = () => {};
    let visible = true;
    let change = (_: boolean) => {};
    showRoomRequest(doc, {
        state: () => state,
        onSession(handler) {
            session = () => handler(state);
            return () => {};
        },
        onState(handler) {
            handler(state);
            return () => {};
        },
        async callAs<K extends keyof ApprovalMethods>(as: string | null, method: K, args: ApprovalMethods[K]["args"]) {
            calls.push([as, method, args]);
            return (method === "room_request" ? { ...post, user: author } : null) as ApprovalMethods[K]["result"];
        },
    }, {
        visible: () => visible,
        onVisibility(handler) {
            change = handler;
            return () => {};
        },
    }, new URLSearchParams(params));
    const byId = (id: string) => doc.getElementById(id)!;
    return {
        calls, byId, session, state,
        show(on: boolean) { visible = on; change(on); },
        press(id: string) { byId(id).click(); },
    };
}

describe("Chat's one-time public post sheet", () => {
    it("draws only Chat's request as plain text and approves only that ID once", async () => {
        const page = sheet();
        await settle();
        expect(page.byId("review").hidden).toBe(false);
        expect(page.byId("preview").textContent).toBe(message);
        expect(page.byId("preview").childElementCount).toBe(0);
        expect(page.byId("app").textContent).toBe("@courier");
        expect(page.byId("room").textContent).toBe("@oply/lobby");
        expect(page.byId("author").textContent).toBe("@alice");
        page.press("post");
        page.press("post");
        page.press("cancel");
        expect(page.calls).toEqual([[user, "room_request", { id }], [user, "decide_room_post", { id, approve: true }]]);
    });

    it("requires a visible sheet and forwards a single refusal on Cancel", async () => {
        const page = sheet();
        await settle();
        page.show(false);
        page.press("post");
        page.show(true);
        page.press("cancel");
        page.press("post");
        expect(page.calls).toEqual([[user, "room_request", { id }], [user, "decide_room_post", { id, approve: false }]]);
    });

    it("leaves nothing actionable on missing IDs or an account or session change", async () => {
        const missing = sheet("user=alice");
        const wrong = sheet("request=r1&user=bob");
        const mismatch = sheet(undefined, "bob");
        const early = sheet();
        early.session();
        const late = sheet();
        await settle();
        late.state.session++;
        for (const page of [missing, wrong, mismatch, early, late]) {
            page.press("post");
            expect(page.byId("review").hidden).toBe(true);
            expect(page.calls).toHaveLength(page === missing || page === wrong ? 0 : 1);
        }
    });
});
