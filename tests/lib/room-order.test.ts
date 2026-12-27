import { suite } from "../spec";
import { messages } from "../../ui/src/rooms/reactions";
import type { RoomPost } from "../../ui/src/plugin";

const { describe, it, expect } = suite("lib/room-order");
function line(id: number, tick: number, author = "alice", reaction = 0): RoomPost {
    return {
        room: "garden",
        id: id.toString(16).padStart(32, "0"),
        author,
        at_ms: 60000,
        tick,
        observed_ms: 60000 - id,
        text: reaction ? "" : "text",
        parents: [],
        mentioned: false, pending: false,
        reaction,
        receipt: new Uint8Array(),
        spent_at: 0,
        image: null,
        reply_to: reaction ? "0".repeat(32) : null,
        bytes: new Uint8Array(),
    };
}
describe("Reaction projection and causal ties", () => {
    it("agrees across all 720 deliveries even when a removal arrives before its add", () => {
        const values = [line(0, 0), line(8, 1, "alice", 1), line(6, 1, "bob", 1), line(7, 1, "bob", 129), line(5, 3, "bob", 2), line(2, 2)];
        let checked = 0;
        function visit(prefix: RoomPost[], remaining: RoomPost[]) {
            if (!remaining.length) {
                const posts = messages([...prefix, values[2]!, values[1]!]);
                if (posts.length !== 2 || posts[0]!.id !== values[0]!.id || posts[1]!.id !== values[5]!.id) throw Error("Unstable post order");
                const groups = posts[0]!.reactions!;
                if (
                    groups.length !== 2 ||
                    groups[0]!.emoji !== "👍" ||
                    groups[0]!.by.join() !== "alice" ||
                    groups[1]!.emoji !== "❤️" ||
                    groups[1]!.by.join() !== "bob"
                )
                    throw Error("Unstable reactions");
                checked++;
            } else
                remaining.forEach((p, i) =>
                    visit(
                        [...prefix, p],
                        remaining.filter((_, j) => j !== i),
                    ),
                );
        }
        visit([], values);
        expect(checked).toBe(720);
    });
    it("does not promote an orphaned reaction into a chat message", () => {
        expect(messages([line(2, 3, "alice", 1)]).length).toBe(0);
    });
});
