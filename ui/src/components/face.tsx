// A face: the picture an account's Profile has (a path of the profiles
// app's site, as the plugin had it from Profiles; asked for through this
// page's own host, `/proxy/profiles/...`, because a page may not ask
// another app's host), and where there is none, or it does not load, the
// picture returned by Accounts. A GROUP has the
// picture its members gave it (`ConvLine.picture`: the hash of bytes the
// plugin holds and checked against the group's signed log), and until one
// is set the generated one: the first letter of its name on a colour of
// its own.
import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState } from "react";

import { useChat } from "../hooks/use-chat";
import { blobUrl } from "../hooks/use-blob";
import { hueOf } from "../lib/identicon";
import { publicPhoto } from "../lib/portrait";
import { type ChatPlugin, type Hex, fromHex } from "../plugin";

import { picture, type Art, type Picture } from "../lib/pictures";

// Public rooms also have a Chat plugin, but never mount the private inbox.
export const Pictures = createContext<ChatPlugin | null>(null);

function usePicture(account: string, size: number, kind: Art) {
    const plugin = useContext(Pictures);
    const [shown, show] = useState<{ account: string; size: number; kind: Art; plugin: ChatPlugin; art?: Picture }>();
    useEffect(() => {
        if (!plugin || !account) return;
        let current = true;
        void picture(plugin, account, size, kind).then((art) => {
            if (current) show({ account, size, kind, plugin, art });
        });
        return () => { current = false; };
    }, [plugin, account, size, kind]);
    return shown?.account === account && shown.size === size && shown.kind === kind && shown.plugin === plugin ? shown.art : undefined;
}

// A failed or blocked photo gets the normal account image.
export const Face = ({ account, avatar = "", size, online, block }: {
    account: string; avatar?: string; size: number; online?: boolean; block?: number;
}) => {
    const [broken, setBroken] = useState("");
    const src = publicPhoto(account, avatar, block);
    const photo = !!src && broken !== src;
    const portrait = useRef<HTMLImageElement>(null);
    useLayoutEffect(() => {
        const img = portrait.current;
        if (!img) return;
        const failed = () => setBroken(src);
        img.addEventListener("veil-blocked", failed);
        return () => img.removeEventListener("veil-blocked", failed);
    }, [src, photo]);
    const { src: art, diameter = "100%" } = usePicture(account, size, photo ? "rings" : "pictures") ?? {};
    return (
        <span className="face-box account-face" style={{ width: size, height: size }} data-testid={photo ? "portrait" : "robot"}>
            {art && <img className="account-art" src={art} alt="" />}
            {photo && <img ref={portrait} key={src} src={src} alt="" data-testid="picture" style={{ width: diameter, height: diameter }} onError={() => setBroken(src)} />}
            {online && <i className="online-dot" data-testid="online" role="img" aria-label="online" />}
        </span>
    );
};

/**
 * The groups' pictures this page has drawn, BY HASH: bytes of one hash are the same picture whichever group or
 * moment asked, so each is read from the plugin once and its object URL kept for the page's life (a picture is at
 * most 8 KB).
 */
const drawn = new Map<string, Promise<string>>();

const pictureOf = (plugin: ChatPlugin, conv: Hex, hash: string): Promise<string> => {
    let url = drawn.get(hash);
    if (!url) {
        url = plugin.call("group_picture", { conv }).then((picture) => {
            // (Another picture was set between the list's answer and this one: that one is not this hash's.)
            if (picture.hash !== hash) throw new Error("the group's picture changed");
            return blobUrl(fromHex(picture.bytes), picture.mime);
        });
        drawn.set(hash, url);
        url.catch(() => drawn.delete(hash));
    }
    return url;
};

/** The address of a group's picture (`hash`: what the plugin's line says); null: there is none (yet). */
export const useGroupPicture = (conv: Hex, hash: string | null | undefined): string | null => {
    const { plugin } = useChat();
    const [got, setGot] = useState<{ hash: string; url: string } | null>(null);
    useEffect(() => {
        if (!hash) return;
        let shown = true;
        pictureOf(plugin, conv, hash).then(
            (url) => shown && setGot({ hash, url }),
            () => undefined,
        );
        return () => {
            shown = false;
        };
    }, [plugin, conv, hash]);
    return hash && got?.hash === hash ? got.url : null;
};

/** The generated picture of a group: the first letter of its name on a colour of its own. */
export const GroupLetter = ({ id, title, size }: { id: string; title: string; size: number }) => (
    <span className="face group-face" aria-hidden data-testid="group-letter" style={{ width: size, height: size, background: `hsl(${hueOf(id)} 45% 42%)`, fontSize: size * 0.45 }}>
        {Array.from(title.trim())[0]?.toUpperCase() ?? "#"}
    </span>
);

export const GroupFace = ({ id, title, size, picture }: { id: Hex; title: string; size: number; picture?: string | null }) => {
    const url = useGroupPicture(id, picture);
    return (
        <span className="face-box" style={{ width: size, height: size }}>
            {url ? <img src={url} alt="" width={size} height={size} data-testid="group-picture" data-hash={picture ?? ""} className="face group-face" /> : <GroupLetter id={id} title={title} size={size} />}
        </span>
    );
};
