// Stand in for the AppStore's public listing asset in the offline test frame.
export async function fetch(url: string) {
    return url === "/proxy/appstore/listing/oply/profile.json"
        ? new Response('{"name":"Coinopoly"}', { headers: { "Content-Type": "application/json" } })
        : new Response(null, { status: 404 });
}

// PSSZ vectors are deliberately independent of the view's decoder. Keep
// a message ID larger than Number.MAX_SAFE_INTEGER in the sample.
export const waiting = Uint8Array.of(6,0,0,0,0,0,6,0,0,0);
export const closed = Uint8Array.of(6,0,0,0,1,1,6,0,0,0);
export const latest = Uint8Array.of(
    6,0,0,0,1,0,6,0,0,0,4,0,0,0,36,0,0,0,1,0,0,0,0,0,32,0,36,0,0,0,39,0,0,0,246,6,
    51,107,43,0,0,0,0,0,0,0,0,0,0,0,61,0,0,0,98,111,98,111,112,108,121,87,104,111,32,119,97,110,116,115,32,116,111,32,112,108,97,121,63
);
export const room = new TextDecoder().decode(Uint8Array.of(65,82,48,50,8,0,0,0,8,0,0,0,12,0,0,0,111,112,108,121,108,111,98,98,121));
