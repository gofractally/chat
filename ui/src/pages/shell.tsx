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

import { CallBar } from "../components/call-bar";
import { useChat, useConversations } from "../hooks/use-chat";
import { RoomIcon } from "../components/room-icon";
import { ConversationList } from "./list";

export const Shell = () => {
    const { narrow, behind, rtc } = useChat();
    const { pathname } = useLocation();
    const list = useConversations();
    const atList = pathname === "/";
    const inRoom = pathname.startsWith("/rooms/");
    const atRooms = pathname === "/rooms" || pathname === "/new-room" || inRoom;
    const inConversation = pathname.startsWith("/c/") || inRoom;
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
                        {!narrow && rtc.rooms && (
                            <Link to="/rooms" className="room-link" data-testid="nav-rooms" aria-current={atRooms ? "page" : undefined}>
                                <RoomIcon /> Public rooms
                            </Link>
                        )}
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
                    {rtc.rooms && (
                        <Link to="/rooms" aria-current={atRooms ? "page" : undefined} aria-label="Public rooms" data-testid="nav-rooms">
                            <RoomIcon />
                            <span>Rooms</span>
                        </Link>
                    )}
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
        <p className="muted small">Direct messages and private group chats are sealed on this device. Anyone can join a public room. Only members can exchange posts.</p>
    </div>
);
