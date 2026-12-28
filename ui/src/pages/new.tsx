// A NEW MESSAGE (pick one person: `open_dm`; one's own account is "Notes
// to self") and A NEW GROUP (a name and its members: `create_group`, then
// the group's own sheet). THE MEMBER LIST STARTS WITH ITS MAKER ("You",
// who cannot be taken out) and "+" adds people from the same picker a new
// message has. One member is a group: it can be created as soon as it has
// a name, and people are added later from its sheet too. The cap (32) is
// said only when it is reached. ITS PICTURE is chosen at the top (the round
// one; components/picture-chooser.tsx) and can be changed later from the
// group's sheet; without one the group has its generated picture.
// The form is made of the parts the group's sheet is made of
// (components/group-sheet.tsx), and its fields are components/fields.tsx's.
import { ArrowLeft, X } from "../../vendor/icons.mjs";
import { useEffect, useMemo, useRef, useState } from "react";
import { Link, useNavigate, useParams, useLocation } from "../../vendor/router.mjs";
import { Account } from "../components/account";
import { Face } from "../components/face";
import { accountPattern } from "../lib/portrait";
import { callError } from "../lib/call-error";

import { AddRow, Card, GroupTop, PersonRow } from "../components/group-sheet";
import { PeoplePicker } from "../components/people-picker";
import { NoPicture, PictureChooser } from "../components/picture-chooser";
import { blobUrl } from "../hooks/use-blob";
import { useChat } from "../hooks/use-chat";
import type { SmallPicture } from "../lib/group-picture";
import { type Person, toHex, why } from "../plugin";

/** The most members a group has, its maker among them (../../../DESIGN.md, "Groups"). */
export const GROUP_CAP = 32;

const Head = ({ title }: { title: string }) => {
    const { narrow } = useChat();
    return (
        <header className="conv-head">
            {!narrow && (
                <Link to="/" className="icon-btn" aria-label="Close">
                    <ArrowLeft aria-hidden />
                </Link>
            )}
            <h1>{title}</h1>
        </header>
    );
};

// A deep link can be opened by any app. Never accept a request or reverse
// a decline on navigation. The user sees and confirms the exact recipient.
export const Recipient = () => {
    const { account } = useParams();
    const { search } = useLocation();
    const query = new URLSearchParams(search);
    return <RecipientCard key={`${account}${search}`} account={account} query={query} />;
};

const RecipientCard = ({ account, query }: { account?: string; query: URLSearchParams }) => {
    const { user, plugin, person, rtc } = useChat();
    const navigate = useNavigate();
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState("");
    const active = useRef(false);
    const mode = query.get("call");
    const calling = mode === "voice" || mode === "video";
    const peers = account ? [account] : query.getAll("peer");
    const group = !account;
    const wrongAccount = query.has("as") && (query.get("as") !== user || query.getAll("as").length !== 1);
    const valid = !wrongAccount && (!mode || calling) && query.getAll("call").length <= 1 &&
        (group ? calling && peers.length >= 2 && peers.length <= 3 : !query.has("peer")) &&
        new Set(peers).size === peers.length && peers.every(id => accountPattern.test(id) && (!calling || id !== user));
    const existing = useRef("");
    useEffect(() => {
        active.current = true;
        return () => { active.current = false; };
    }, []);
    const open = async () => {
        if (!valid || busy || user !== plugin.state().user) return;
        setBusy(true);
        setError("");
        const prepare = async () => {
            if (!active.current || user !== plugin.state().user) throw Error("The account changed.");
            // If signaling fails, retry the same group without creating a duplicate.
            if (!existing.current) {
                existing.current = account
                    ? await plugin.callAs(user, "open_dm", { account })
                    : await plugin.callAs(user, "create_group", { name: "Group call", members: peers, picture: null });
            }
            if (!active.current || user !== plugin.state().user) throw Error("The account changed.");
            return existing.current;
        };
        try {
            // Ask for the microphone (and camera) on this gesture. The plugin
            // opens or creates a conversation only after permission is given.
            if (calling) await rtc.startCall(prepare, mode === "video");
            else await prepare();
            if (active.current && user === plugin.state().user) navigate(`/c/${existing.current}`, { replace: true });
        } catch (e) {
            if (active.current) { setBusy(false); setError(callError(e)); }
        }
    };
    const title = mode === "voice" ? "Voice call" : mode === "video" ? "Video call" : "New message";
    return <div className="sheet" data-testid="recipient">
        <Head title={title} />
        <section className="recipient">
            {valid ? <>
                {peers.map(id => <div key={id} className={group ? "call-recipient" : "direct-recipient"}>
                    <Face account={id} avatar={person(id)?.avatar} size={group ? 44 : 88} />
                    <h2><Account name={id} /></h2>
                </div>)}
                {group ? <p>{existing.current ? "Your group is ready." : "This will create a new Chat group with these people. Everyone in the group can see who joined."}</p> :
                    account !== user && <p>Opening this chat accepts message requests from this account.{!calling && " Nothing will be sent."}</p>}
                {calling && <p>Uses your {mode === "video" ? "camera and microphone" : "microphone"}.</p>}
                <button type="button" className="btn primary" data-testid="recipient-open" disabled={busy} onClick={() => void open()}>
                    {busy ? "Opening…" : calling ? `${group && !existing.current ? "Create group and start" : "Start"} ${mode} call` :
                        account === user ? "Open notes to self" : "Open conversation"}
                </button>
                {error && <p role="alert" className="error">{error}</p>}
            </> : <p role="alert">{wrongAccount ? "This link was opened for a different account." : "This link doesn’t name valid recipients."}</p>}
            <Link to="/new" className="btn">Choose someone else</Link>
        </section>
    </div>;
};

export const NewMessage = () => {
    const { search } = useLocation();
    return new URLSearchParams(search).has("peer") ? <Recipient /> : <PickRecipient />;
};

const PickRecipient = () => {
    const { plugin } = useChat();
    const navigate = useNavigate();
    const [error, setError] = useState("");
    return (
        <div className="sheet" data-testid="new-message">
            <Head title="New message" />
            {error && (
                <p role="alert" className="error pad">
                    {error}
                </p>
            )}
            <PeoplePicker
                onPick={(person) => {
                    setError("");
                    plugin.call("open_dm", { account: person.account }).then(
                        (conv) => navigate(`/c/${conv}`),
                        (e) => setError(why(e)),
                    );
                }}
            />
        </div>
    );
};

export const NewGroup = () => {
    const { plugin, user, person } = useChat();
    const navigate = useNavigate();
    const [name, setName] = useState("");
    /** The others, in the order they were added (the maker is a member without being listed). */
    const [members, setMembers] = useState<Person[]>([]);
    const [adding, setAdding] = useState(false);
    const [picture, setPicture] = useState<SmallPicture | null>(null);
    const preview = useMemo(() => (picture ? blobUrl(picture.bytes, picture.mime) : null), [picture]);
    useEffect(() => () => void (preview && URL.revokeObjectURL(preview)), [preview]);
    const [error, setError] = useState("");
    const [busy, setBusy] = useState(false);
    const full = members.length + 1 >= GROUP_CAP;
    const ready = !busy && !!name.trim();
    const create = () => {
        if (!ready) return;
        setBusy(true);
        setError("");
        plugin
            .call("create_group", { name: name.trim(), members: members.map((m) => m.account), picture: picture && { mime: picture.mime, bytes: toHex(picture.bytes) } })
            .then(
                (conv) => navigate(`/c/${conv}/info`),
                (e) => setError(why(e)),
            )
            .finally(() => setBusy(false));
    };
    const drop = (account: string) => setMembers(members.filter((m) => m.account !== account));
    const me = person(user);
    return (
        <div className="sheet" data-testid="new-group">
            <Head title="New group" />
            <div className="sheet-body">
                <GroupTop picture={<PictureChooser shown={preview} placeholder={<NoPicture />} busy={busy} onPick={setPicture} onRemove={() => setPicture(null)} />} title={name} onTitle={setName} onEnter={create} />
                <Card heading="Members" data-testid="group-members">
                    <PersonRow data-testid="group-member" data-member={user} account={user} avatar={me?.avatar} words="You" />
                    {members.map((member) => (
                        <PersonRow
                            key={member.account}
                            data-testid="group-member"
                            data-member={member.account}
                            account={member.account}
                            avatar={member.avatar}
                            words={member.nickname || member.name}
                            action={
                                <button type="button" className="icon-btn" data-testid="group-member-remove" aria-label={`Remove @${member.account}`} onClick={() => drop(member.account)}>
                                    <X aria-hidden />
                                </button>
                            }
                        />
                    ))}
                    {!full && <AddRow testid="group-add" open={adding} onPress={() => setAdding(!adding)} />}
                </Card>
                {full && (
                    <p className="helper" data-testid="group-full">
                        A group has at most {GROUP_CAP} members, you included.
                    </p>
                )}
                {adding && !full && (
                    <section className="card-section" data-testid="members-adding">
                        <h2 className="section">Add people</h2>
                        <div className="card add-panel">
                            <PeoplePicker chosen={members.map((m) => m.account)} onPick={(picked) => (members.some((m) => m.account === picked.account) ? drop(picked.account) : setMembers([...members, picked]))} />
                        </div>
                    </section>
                )}
                {error && (
                    <p role="alert" className="error">
                        {error}
                    </p>
                )}
                <button type="button" className="btn primary wide-btn" data-testid="group-create" disabled={!ready} onClick={create}>
                    Create
                </button>
            </div>
        </div>
    );
};
