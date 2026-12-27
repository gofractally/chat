import type { RoomPost } from "../plugin";
import { REACTIONS } from "./emoji";
import { compare } from "./order";

// Signed set/clear operations, never toggle deltas. Taking the latest
// clock per (target, emoji, account) makes replays idempotent.
export function messages(events: RoomPost[]) {
    const byPost = new Map<string, Map<number, Set<string>>>();
    const posts: RoomPost[] = [];
    for (const p of events.sort(compare)) {
        if (!p.reaction) {
            posts.push(p);
            continue;
        }
        const code = p.reaction & 127;
        if (!p.reply_to || !REACTIONS[code - 1]) continue;
        let groups = byPost.get(p.reply_to);
        if (!groups) byPost.set(p.reply_to, (groups = new Map()));
        let people = groups.get(code);
        if (!people) groups.set(code, (people = new Set()));
        if (p.reaction & 128) people.delete(p.author);
        else people.add(p.author);
    }
    return posts.map((p) => {
        const groups = byPost.get(p.id);
        if (!groups) return p;
        const reactions = REACTIONS.flatMap((emoji, i) => {
            const by = groups.get(i + 1);
            return by?.size ? [{ emoji, by: [...by].sort() }] : [];
        });
        return { ...p, reactions };
    });
}
