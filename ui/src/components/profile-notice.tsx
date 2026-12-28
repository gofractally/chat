import { dock } from "@psibase/common-lib";
import { useEffect, useState } from "react";
import { useChat } from "../hooks/use-chat";
import { type CardChange, keepMine, watchChange } from "../lib/card-change";
import { Account } from "./account";
import { Face } from "./face";

export function ProfileNotice({ account }: { account: string }) {
    const { user, plugin } = useChat();
    const [notice, show] = useState<CardChange | null>(null);
    useEffect(() => watchChange(plugin, user, account, show), [plugin, user, account]);
    if (!notice) return null;
    // Reset the decision for each new revision. A late response to Keep mine
    // must never hide a newer suggestion or the next conversation's card.
    return <Suggestion key={String(notice.revision)} account={account} card={notice} />;
}

function Suggestion({ account, card }: { account: string; card: CardChange }) {
    const { user, plugin } = useChat();
    const [status, set] = useState<"ready" | "pending" | "saved" | "failed">("ready");
    const keep = async () => {
        if (status === "pending") return;
        set("pending");
        try {
            set(await keepMine(plugin, user, account, card.revision) ? "saved" : "failed");
        } catch {
            set("failed");
        }
    };
    const review = () => {
        if (user !== plugin.state().user) return;
        // Only Contacts can compare or change local fields. Merely opening it
        // must not dismiss a suggestion or accept a new name or picture.
        dock.open("contacts", "/?contact=" + encodeURIComponent(account) + "&review=photo");
    };
    if (status === "saved") return null;
    const pending = status === "pending";
    return <aside className="profile-notice" data-testid="profile-notice" aria-label="Profile update">
        <Face account={account} avatar={card.picture} size={48} block={card.block} />
        <div className="profile-summary" role="status">
            <strong><Account name={account} /> updated their profile</strong>
            {(card.name || card.bio) && <span className="profile-caption" data-civility="profile" data-civ-author={account} dir="auto">
                {[card.name, card.bio].filter(Boolean).join(" · ")}
            </span>}
            {status === "failed" && <span role="alert" className="error">Couldn’t save that choice. Try again.</span>}
        </div>
        <div className="profile-actions">
            <button type="button" data-testid="keep-card" disabled={pending} onClick={() => void keep()}>
                {pending ? "Saving…" : "Keep mine"}
            </button>
            <button type="button" data-testid="review-card" disabled={pending} onClick={review}>Update in Contacts</button>
        </div>
    </aside>;
}
