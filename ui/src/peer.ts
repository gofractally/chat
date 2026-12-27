// Opaque Chat envelopes for the plugin's introduction and knock protocol.
// The authenticated Supervisor port supplies both account and instance.
// The page never takes either identity from the envelope.
import { type ChatPlugin, type Hex, fromHex, toHex } from "./plugin";

/** Transport for Chat introductions. */
export interface PeerPort {
    present(): Promise<void>;
    onMessage(handler: (message: { from: string; instance: string; data: Uint8Array }) => void): () => void;
    send(account: string, bytes: Uint8Array, instance?: string): Promise<void>;
    call(account: string, bytes: Uint8Array, options?: { instance?: string; onReply?(reply: { from: string; instance: string; data: Uint8Array }): void }): { replies: Promise<unknown[]>; close(): void };
}

export const startPeer = (plugin: Pick<ChatPlugin, "call" | "on">, port: PeerPort): (() => void) => {
    let over = false;
    const quiet = () => undefined;
    const heard = (message: { from: string; instance: string; data: Uint8Array }) => void plugin.call("peer_in", { from: message.from, instance: message.instance, bytes: toHex(message.data) }).catch(quiet);
    /** The accounts a knock is on its way to. */
    const knocking = new Set<string>();
    const knock = async () => {
        let out: { to: string; instance: string; bytes: Hex }[];
        try {
            out = await plugin.call("knocks_out", {});
        } catch {
            return;
        }
        for (const one of out) {
            if (over || knocking.has(one.to)) continue;
            knocking.add(one.to);
            // (The call is over when its time is up: the dock took it then, whoever was or was not there to hear.)
            port.call(one.to, fromHex(one.bytes), { onReply: heard })
                .replies.then(() => plugin.call("knock_sent", { to: one.to }))
                .catch(quiet)
                .finally(() => knocking.delete(one.to));
        }
    };
    const stops = [
        port.onMessage(heard),
        plugin.on(
            "peer_send",
            ({ to, instance, bytes }) =>
                void port.send(to, fromHex(bytes), instance || undefined).catch((error: unknown) => {
                    const code = (error as { code?: unknown } | null)?.code;
                    if (!over && (code === "unreachable" || code === "no-instance")) void plugin.call("presence", { accounts: [{ account: to, online: false }] }).catch(quiet);
                }),
        ),
        plugin.on("knock_wanted", () => void knock()),
        // (The chat key was opened: what is held is known now.)
        plugin.on("status", () => void knock()),
    ];
    void port.present().then(knock, quiet);
    return () => {
        over = true;
        stops.forEach((stop) => stop());
    };
};
