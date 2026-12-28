// The local Veil runtime ships beside this app. Never send an unchecked image.
type Veil = {
    requireUpload(image: Blob): Promise<void>;
    requireFile(bytes: Blob, name: string): Promise<void>;
};

export function veil(): Veil {
    const api = (window as Window & { Veil?: Veil }).Veil;
    if (!api) throw new Error("Veil is unavailable. Nothing was uploaded.");
    return api;
}
