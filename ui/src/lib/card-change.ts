// Chat's own client plugin keeps the baseline. No list, local photo, private
// name or reason comes through this query. Revisions remain u64 end to end.
// @ts-ignore Pinned PSIO runtime, shared with Contacts.
import { PsszSchema } from "../../psio/pssz.js";
import type { ChatPlugin } from "../plugin";
import { accountPattern } from "./portrait";

const wire = new PsszSchema({
    u8: { Int: { bits: 8, isSigned: false } },
    u32: { Int: { bits: 32, isSigned: false } },
    u64: { Int: { bits: 64, isSigned: false } },
    bool: { Custom: { id: "bool", type: { Int: { bits: 1, isSigned: false } } } },
    text: { Custom: { id: "utf8", type: { List: "u8" } } },
});
const notice = wire.type({ Tuple: ["bool", "text", "text", "text", "u32", "u64"] });
const decision = wire.type({ Tuple: ["text", "u64", "bool"] });
const accepted = wire.type("bool");

export type CardChange = { name: string; bio: string; picture: string; block: number; revision: bigint };

export function watchChange(plugin: ChatPlugin, user: string, account: string, receive: (item: CardChange | null) => void) {
    if (!user || user !== plugin.state().user || !accountPattern.test(account) || user === account) return;
    let active = true;
    const ended = () => {
        if (active) receive(null);
        active = false;
    };
    try {
        const stop = plugin.live(new TextEncoder().encode("CN01" + account), ({ answer }) => {
            if (!active) return;
            if (plugin.state().user !== user || !(answer instanceof Uint8Array) || answer.length > 4096) return ended();
            try {
                const [changed, name, bio, picture, block, revision] = notice.decode(answer);
                // Revision zero means there was no authorized observation.
                receive(changed && revision !== 0n ? { name, bio, picture, block, revision } : null);
            } catch {
                receive(null);
            }
        }, ended);
        return () => { active = false; stop(); };
    } catch {
        // An older plugin cannot supply notifications. Messaging still works.
        ended();
    }
}

export async function keepMine(plugin: ChatPlugin, user: string, account: string, revision: bigint) {
    if (!user || user !== plugin.state().user) return false;
    const request = decision.encode([account, revision, true]);
    const reply = await plugin.callAs(user, "ack_card_change", { request });
    return user === plugin.state().user && reply instanceof Uint8Array && accepted.decode(reply) === true;
}
