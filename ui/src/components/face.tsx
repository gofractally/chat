// A face: the picture an account's Profile has (a path of the profiles
// app's site, as the plugin had it from Profiles; asked for through this
// page's own host, `/proxy/profiles/...`, because a page may not ask
// another app's host), and where there is none, or it does not load, the
// same offline, account-bound robot and rim as Contacts. A GROUP has the
// picture its members gave it (`ConvLine.picture`: the hash of bytes the
// plugin holds and checked against the group's signed log), and until one
// is set the generated one: the first letter of its name on a colour of
// its own.
import { useEffect, useMemo, useState } from "react";

import { useChat } from "../hooks/use-chat";
import { blobUrl } from "../hooks/use-blob";
import { hueOf } from "../lib/identicon";
import { publicPhoto } from "../lib/portrait";
import { type ChatPlugin, type Hex, fromHex } from "../plugin";

declare global {
    function contactsPersonCoin(account: string, size: number, portrait: boolean): string;
}

function artwork(account: string, size: number, photo: boolean) {
    const svg = contactsPersonCoin(account, size, photo);
    const slot = photo && svg.match(/<image href="portrait" [^>]*?width="([\d.]+)"[^>]*\/>/);
    const art = slot ? svg.replace(slot[0], "") : svg;
    return {
        backgroundImage: `url("data:image/svg+xml,${encodeURIComponent(art)}")`,
        diameter: slot ? slot[1] + "%" : undefined,
    };
}

// Only our local graphic becomes CSS. The picture remains an ordinary
// image, with a circular crop, Veil's display filter, and a failure fallback.
export const Face = ({ account, avatar = "", size, online, block }: {
    account: string; avatar?: string; size: number; online?: boolean; block?: number;
}) => {
    const [broken, setBroken] = useState("");
    const src = publicPhoto(account, avatar, block);
    const photo = !!src && broken !== src;
    const { backgroundImage, diameter } = useMemo(() => artwork(account, size, photo), [account, size, photo]);
    return (
        <span className="face-box account-face" style={{ width: size, height: size, backgroundImage }} data-testid={photo ? "portrait" : "robot"}>
            {photo && diameter && <img key={src} src={src} alt="" data-testid="picture" style={{ width: diameter, height: diameter }} onError={() => setBroken(src)} />}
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
