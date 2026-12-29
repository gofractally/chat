import type { ClientPlugin, ClientPluginState } from "@psibase/common-lib";

type RoomRequest = { user: string; app: string; owner: string; room: string; text: string };
export type ApprovalMethods = {
    room_request: { args: { id: string }; result: RoomRequest };
    decide_room_post: { args: { id: string; approve: boolean }; result: null };
};
type Plugin = Pick<ClientPlugin<ApprovalMethods, Record<string, never>>, "state" | "onState" | "onSession" | "callAs">;
type Visibility = { visible(): boolean; onVisibility(handler: (visible: boolean) => void): () => void };

// Only the request ID and expected account come from the URL. Ask Chat for
// the immutable request and send back just the decision on that ID.
export function showRoomRequest(doc: Document, plugin: Plugin, dock: Visibility, params: URLSearchParams) {
    const id = params.get("request");
    const user = params.get("user");
    const review = doc.getElementById("review")!;
    const status = doc.getElementById("status")!;
    const cancel = doc.getElementById("cancel") as HTMLButtonElement;
    const post = doc.getElementById("post") as HTMLButtonElement;
    const unavailable = "This request is no longer available. Close this sheet and try again.";
    let phase: "waiting" | "reading" | "ready" | "sending" | "done" = "waiting";
    let session: number;

    const finish = (message: string) => {
        phase = "done";
        review.hidden = true;
        cancel.disabled = post.disabled = true;
        status.textContent = message;
    };
    const current = (state: ClientPluginState) =>
        state.status === "live" && state.user === user && state.session === session;
    const decide = async (approve: boolean) => {
        if (!id || !user || phase !== "ready" || !dock.visible()) return;
        if (!current(plugin.state())) return finish(unavailable);
        phase = "sending";
        cancel.disabled = post.disabled = true;
        try {
            await plugin.callAs(user, "decide_room_post", { id, approve });
            // Home normally dismisses the sheet. The submitting app still
            // needs a receipt before it can say the post was published.
            finish(approve ? "Approved for this post." : "Post canceled.");
        } catch {
            finish(unavailable);
        }
    };
    cancel.onclick = () => void decide(false);
    post.onclick = () => void decide(true);
    dock.onVisibility(visible => {
        if (phase === "ready") cancel.disabled = post.disabled = !visible;
    });
    plugin.onSession(() => finish(unavailable));
    plugin.onState(state => {
        if (phase === "done") return;
        if (phase !== "waiting") {
            if (!current(state)) finish(unavailable);
            return;
        }
        if (state.status === "starting") return;
        session = state.session;
        if (!id || !user || !current(state)) return finish(unavailable);
        phase = "reading";
        plugin.callAs(user, "room_request", { id }).then(request => {
            if (phase !== "reading") return;
            if (!current(plugin.state()) || request.user !== user || !request.app ||
                !request.owner || !request.room || !request.text) return finish(unavailable);
            doc.getElementById("app")!.textContent = "@" + request.app;
            doc.getElementById("author")!.textContent = "@" + request.user;
            doc.getElementById("room")!.textContent = "@" + request.owner + "/" + request.room;
            doc.getElementById("preview")!.textContent = request.text;
            phase = "ready";
            status.textContent = "";
            review.hidden = false;
            cancel.disabled = post.disabled = !dock.visible();
        }).catch(() => finish(unavailable));
    });
}
