// PsiDE runs tests in a sandbox with an opaque origin. Give the app its own
// empty Storage objects so the seed test will catch both setItem() and
// direct property writes. No access to the developer's browser stores.
class ScratchStorage {
    get length() { return Object.keys(this).length; }
    getItem(key: string) {
        return Object.hasOwn(this, key) ? Reflect.get(this, key) : null;
    }
    key(index: number) { return Object.keys(this)[index] ?? null; }
    removeItem(key: string) { Reflect.deleteProperty(this, key); }
    clear() { for (const key of Object.keys(this)) this.removeItem(key); }
    setItem(key: string, value: unknown) {
        Object.defineProperty(this, key, {
            value: String(value), writable: true, configurable: true, enumerable: true,
        });
    }
}
for (const key of ["localStorage", "sessionStorage"]) {
    Object.defineProperty(window, key, { value: new ScratchStorage(), configurable: true });
}
