// THE FRAME OF EVERY SCREEN.
//
// A wide frame: the list at the side, with the ways to a new message and a
// new group at its top, and the open conversation beside it. A phone
// (the dock's "narrow", 700 px or less): ONE pane at a time, and the
// navigation as a bar at the bottom of the frame, clear of the device's
// own strip; inside a conversation the bar gives way to the composer and
// the way back is the conversation's own first button (a PWA has no
// browser Back).
//
// NO BAR IS DRAWN HERE: the one bar is the dock's (the network, which app,
// the account). Chat is used in Home and nowhere else (main.tsx).
import { MessageCircle, MessageSquarePlus, UsersRound } from "../../vendor/icons.mjs";
import { Link, Outlet, useLocation } from "../../vendor/router.mjs";

import { BlockedAccounts, ChatPeople, usePeople } from "../components/people-actions";
import { CallBar } from "../components/call-bar";
import { useChat, useConversations } from "../hooks/use-chat";
import { ConversationList } from "./list";

export const Shell = () => {
    const { plugin, user } = useChat();
    return <ChatPeople plugin={plugin} user={user} key={user}><ChatShell /></ChatPeople>;
};

function ChatShell() {
    const { narrow, behind } = useChat();
    const { blocked } = usePeople();
    const { pathname } = useLocation();
    const all = useConversations();
    const list = blocked.size ? { ...all, lines: all.lines.filter(line => !line.peer || !blocked.has(line.peer)) } : all;
    const atList = pathname === "/";
    const inConversation = pathname.startsWith("/c/");
    const unread = list.lines.reduce((n, line) => n + (line.request ? 0 : line.unread), 0);
    const requests = list.lines.filter((line) => line.request).length;
    return (
        <div className="chat" data-testid="shell" data-narrow={narrow ? "1" : "0"}>
            {behind && (
                <p role="status" className="behind">
                    {behind}
                </p>
            )}
            <CallBar />
            <div className="panes">
                {(!narrow || atList) && (
                    <aside className="side" data-testid="pane-list">
                        <div className="side-top">
                            <h1>Chats</h1>
                            <BlockedAccounts />
                            {!narrow && (
                                <nav aria-label="Chat" className="side-nav">
                                    <Link to="/new" className="icon-btn" title="New message" aria-label="New message" data-testid="nav-new">
                                        <MessageSquarePlus aria-hidden />
                                    </Link>
                                    <Link to="/new-group" className="icon-btn" title="New group" aria-label="New group" data-testid="nav-new-group">
                                        <UsersRound aria-hidden />
                                    </Link>
                                </nav>
                            )}
                        </div>
                        <ConversationList list={list} />
                    </aside>
                )}
                {(!narrow || !atList) && (
                    <main className="main" data-testid="pane-main">
                        <Outlet />
                    </main>
                )}
            </div>
            {narrow && !inConversation && (
                <nav aria-label="Chat" className="tabs" data-testid="tabs">
                    <Link to="/" aria-current={atList ? "page" : undefined}>
                        <MessageCircle aria-hidden />
                        <span>Chats{unread + requests > 0 ? ` (${unread + requests})` : ""}</span>
                    </Link>
                    <Link to="/new" aria-current={pathname === "/new" ? "page" : undefined} data-testid="nav-new">
                        <MessageSquarePlus aria-hidden />
                        <span>New message</span>
                    </Link>
                    <Link to="/new-group" aria-current={pathname === "/new-group" ? "page" : undefined} data-testid="nav-new-group">
                        <UsersRound aria-hidden />
                        <span>New group</span>
                    </Link>
                </nav>
            )}
        </div>
    );
};

/** What the side of the list shows when no conversation is open (a wide frame only). */
export const Nothing = () => (
    <div className="nothing" data-testid="nothing">
        <MessageCircle aria-hidden />
        <p>Choose a conversation, or start a new one.</p>
        <p className="muted small">Messages are sealed on this device to the chat keys of the people in the conversation. No node can read them.</p>
    </div>
);
